use anyhow::{Context, Result, ensure};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{
    fs::{self, File},
    path::Path,
    time::Duration,
};

pub struct Storage {
    pub pool: SqlitePool,
    _lock: File,
}

impl Storage {
    pub async fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).context("无法创建数据目录")?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("exam.lock"))
            .context("请检查数据目录写入权限")?;
        lock.try_lock()
            .context("无法锁定数据目录，请检查是否已启动其他实例")?;
        let path = dir.join("exam.db");
        let fresh = lock.metadata()?.len() == 0;
        ensure!(
            fresh || path.metadata().is_ok_and(|m| m.len() > 0),
            "原数据库缺失或为空，请检查原目录或恢复备份"
        );
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(fresh)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .busy_timeout(Duration::from_secs(3));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        sqlx::migrate!()
            .run(&pool)
            .await
            .context("数据库迁移失败")?;
        if fresh {
            lock.set_len(1)?;
            lock.sync_all()?;
        }
        Ok(Self { pool, _lock: lock })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn restart_preserves_exam() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("模拟机房 01");
        let db = Storage::open(&path).await.unwrap();
        assert!(Storage::open(&path).await.is_err());
        for (pragma, expected) in [
            ("foreign_keys", "1"),
            ("journal_mode", "wal"),
            ("synchronous", "2"),
        ] {
            let sql = format!("SELECT CAST({pragma} AS TEXT) FROM pragma_{pragma}");
            assert_eq!(
                sqlx::query_scalar::<_, String>(&sql)
                    .fetch_one(&db.pool)
                    .await
                    .unwrap(),
                expected
            );
        }
        sqlx::query("INSERT INTO exams(title) VALUES ('模拟场次')")
            .execute(&db.pool)
            .await
            .unwrap();
        db.pool.close().await;
        drop(db);
        for _ in 0..2 {
            let db = Storage::open(&path).await.unwrap();
            let titles = sqlx::query_scalar::<_, String>("SELECT title FROM exams")
                .fetch_all(&db.pool)
                .await
                .unwrap();
            assert_eq!(titles, ["模拟场次"]);
            db.pool.close().await;
        }
        fs::rename(path.join("exam.db"), path.join("moved.db")).unwrap();
        assert!(Storage::open(&path).await.is_err());
        assert!(!path.join("exam.db").exists());
    }
}
