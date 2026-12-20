pub mod exchange;
pub mod studio;
use crate::exam::{digest, now};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use libsqlite3_sys as ffi;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, SqlitePool, sqlite::SqliteConnectOptions};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
struct Counts {
    exams: i64,
    attempts: i64,
    answers: i64,
    receipts: i64,
    grades: i64,
    sample: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Manifest {
    file: String,
    created: i64,
    reason: String,
    sha256: String,
    counts: Counts,
}
#[derive(Default, Serialize)]
struct Health {
    busy: bool,
    last: Option<Manifest>,
    error: Option<String>,
    write_error: Option<i64>,
}
#[derive(Clone)]
pub struct Backups {
    data: PathBuf,
    dir: PathBuf,
    health: Arc<Mutex<Health>>,
    gate: Arc<tokio::sync::Mutex<()>>,
    packing: Arc<tokio::sync::Mutex<()>>,
}

#[cfg(windows)]
fn space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let path = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let mut free = 0;
    // The input is a terminated Windows path and only the first output is requested.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}
#[cfg(not(windows))]
fn space(_: &Path) -> Option<u64> {
    None
}

fn hash(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    io::copy(&mut File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
async fn inspect(db: &mut SqliteConnection) -> Result<Counts> {
    let (exams,attempts,answers,receipts,grades)=sqlx::query_as("SELECT (SELECT count(*) FROM exams),(SELECT count(*) FROM attempts),(SELECT count(*) FROM answers),(SELECT count(*) FROM receipts),(SELECT count(*) FROM grades)").fetch_one(&mut *db).await?;
    let sample:Option<String>=sqlx::query_scalar("SELECT json_array(attempt_id,item_id,value,flagged) FROM answers ORDER BY attempt_id DESC,item_id LIMIT 1").fetch_optional(&mut *db).await?;
    Ok(Counts {
        exams,
        attempts,
        answers,
        receipts,
        grades,
        sample: sample.map(digest),
    })
}
async fn verify(path: &Path, expected: &Counts) -> Result<()> {
    let mut db = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .immutable(true)
        .connect()
        .await?;
    ensure!(
        sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
            .fetch_one(&mut db)
            .await?
            == "ok",
        "完整性检查失败"
    );
    ensure!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_optional(&mut db)
            .await?
            .is_none(),
        "外键检查失败"
    );
    ensure!(inspect(&mut db).await? == *expected, "数量或样本摘要不一致");
    db.close().await?;
    Ok(())
}

// The two handles stay exclusively locked until finish. No async suspension or
// access to the destination connection is allowed while a backup is active.
fn copy_pages(
    src: &mut sqlx::sqlite::LockedSqliteHandle<'_>,
    dst: &mut sqlx::sqlite::LockedSqliteHandle<'_>,
) -> Result<()> {
    let (step, finish) = unsafe {
        let b = ffi::sqlite3_backup_init(
            dst.as_raw_handle().as_ptr(),
            c"main".as_ptr(),
            src.as_raw_handle().as_ptr(),
            c"main".as_ptr(),
        );
        ensure!(!b.is_null(), "无法初始化 SQLite 在线备份");
        let code = loop {
            let rc = ffi::sqlite3_backup_step(b, 256);
            if rc != ffi::SQLITE_OK {
                break rc;
            }
        };
        (code, ffi::sqlite3_backup_finish(b))
    };
    ensure!(
        step == ffi::SQLITE_DONE && finish == ffi::SQLITE_OK,
        "SQLite 复制失败（{step}/{finish}），请检查空间和介质"
    );
    Ok(())
}
async fn snapshot(data: &Path, dir: &Path, reason: &str) -> Result<Manifest> {
    fs::create_dir_all(dir).context("备份目录不可写")?;
    let temp = tempfile::Builder::new()
        .prefix(".partial-")
        .tempdir_in(dir)?;
    let path = temp.path().join("snapshot.db");
    let mut src = SqliteConnectOptions::new()
        .filename(data.join("exam.db"))
        .read_only(true)
        .connect()
        .await?;
    let mut dst = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .connect()
        .await?;
    let mut tx = src.begin().await?;
    let created = now();
    let counts = inspect(&mut tx).await?;
    {
        let mut source = tx.lock_handle().await?;
        let mut target = dst.lock_handle().await?;
        copy_pages(&mut source, &mut target)?;
    }
    tx.commit().await?;
    src.close().await?;
    sqlx::query("PRAGMA journal_mode=DELETE")
        .execute(&mut dst)
        .await?;
    dst.close().await?;
    verify(&path, &counts).await?;
    let name = format!("exam-{created}-{}", &crate::exam::token()?[..12]);
    let file = format!("{name}.db");
    let info = Manifest {
        file: file.clone(),
        created,
        reason: reason.into(),
        sha256: hash(&path)?,
        counts,
    };
    let mut f = File::create_new(temp.path().join("manifest.json"))?;
    f.write_all(&serde_json::to_vec_pretty(&info)?)?;
    f.sync_all()?;
    drop(f);
    fs::rename(path, temp.path().join(file))?;
    fs::rename(temp.path(), dir.join(name))?;
    Ok(info)
}
fn manifest(dir: &Path) -> Result<Manifest> {
    let m: Manifest = serde_json::from_reader(File::open(dir.join("manifest.json"))?)?;
    ensure!(
        m.file.ends_with(".db")
            && m.file
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-.".contains(&c)),
        "备份清单文件名错误"
    );
    Ok(m)
}
fn catalog(dir: &Path) -> Result<Vec<Manifest>> {
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        if !e.file_name().to_string_lossy().starts_with("exam-") || !e.file_type()?.is_dir() {
            continue;
        }
        if let Ok(info) = manifest(&e.path())
            && e.path().join(&info.file).is_file()
            && info.file == format!("{}.db", e.file_name().to_string_lossy())
        {
            out.push(info)
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.created));
    Ok(out)
}

async fn restore(dir: &Path, target: &Path) -> Result<Manifest> {
    let m = manifest(dir)?;
    ensure!(!target.try_exists()?, "目标目录已存在，请指定全新目录");
    let parent = target.parent().context("无效目标路径")?;
    let temp = tempfile::Builder::new()
        .prefix(".restore-")
        .tempdir_in(parent)?;
    let db = temp.path().join("exam.db");
    fs::copy(dir.join(&m.file), &db)?;
    File::options().write(true).open(&db)?.sync_all()?;
    ensure!(hash(&db)? == m.sha256, "备份 SHA-256 不匹配，拒绝恢复");
    verify(&db, &m.counts).await?;
    File::create_new(temp.path().join("exam.lock"))?.set_len(1)?;
    fs::rename(temp.path(), target)?;
    Ok(m)
}
pub async fn restore_cli(dir: &Path, target: &Path) -> Result<()> {
    let target = std::path::absolute(target)?;
    let info = restore(dir, &target).await?;
    println!(
        "已校验并还原至 {}，原数据目录未更改。核对后再使用新目录启动。\n{}",
        target.display(),
        serde_json::to_string_pretty(&info)?
    );
    Ok(())
}

impl Backups {
    pub fn new(data: PathBuf, dir: PathBuf) -> Self {
        Self {
            data,
            dir,
            health: Default::default(),
            gate: Default::default(),
            packing: Default::default(),
        }
    }
    pub fn failed_write(&self) {
        self.health.lock().unwrap().write_error = Some(now())
    }
    pub fn watch(&self, app: Router) -> Router {
        app.layer(middleware::from_fn_with_state(self.clone(), track))
    }
    pub fn package_routes(&self) -> Router {
        Router::new()
            .route("/admin/api/exams/{id}/portable", post(portable))
            .route("/admin/api/exams/{id}/examzip", post(exchange::export))
            .with_state(self.clone())
    }
    pub fn routes(&self) -> Router {
        Router::new()
            .route("/admin/api/backups", get(status).post(manual))
            .route("/admin/api/backups/restore", post(recover))
            .with_state(self.clone())
    }
    async fn run(&self, reason: &'static str) -> Result<Manifest> {
        let permit = self
            .gate
            .clone()
            .try_lock_owned()
            .context("已有备份任务，请稍后重试")?;
        let ctx = self.clone();
        self.health.lock().unwrap().busy = true;
        let rt = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let r = rt.block_on(snapshot(&ctx.data, &ctx.dir, reason));
            let mut h = ctx.health.lock().unwrap();
            h.busy = false;
            match &r {
                Ok(info) => {
                    h.last = Some(info.clone());
                    h.error = None;
                    h.write_error = None
                }
                Err(e) => h.error = Some(format!("{e:#}")),
            }
            r
        })
        .await?
    }
    pub async fn schedule(self, pool: SqlitePool) {
        let mut previous = (0i64, 0i64, 0i64);
        let mut last = now();
        let mut retry = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if now() < retry {
                continue;
            }
            let Ok(current)=sqlx::query_as::<_,(i64,i64,i64)>("SELECT coalesce(max(CASE WHEN starts_at IS NOT NULL THEN id END),0),count(*) FILTER(WHERE status='ended'),count(*) FILTER(WHERE status='running') FROM exams").fetch_one(&pool).await else{self.failed_write();continue};
            let reason = if current.1 != previous.1 {
                "考试结束"
            } else if current.0 != previous.0 || current.2 != previous.2 {
                "开考或重启"
            } else if current.2 > 0 && now() - last >= 300 {
                "定时备份"
            } else {
                continue;
            };
            match self.run(reason).await {
                Ok(_) => {
                    previous = current;
                    last = now()
                }
                Err(e) => {
                    eprintln!("备份未完成：{e:#}");
                    retry = now() + 30
                }
            }
        }
    }
}
async fn track(State(ctx): State<Backups>, req: Request, next: Next) -> Response {
    let write = !req.method().is_safe() && !req.uri().path().starts_with("/admin/api/backups");
    let res = next.run(req).await;
    if write && res.status().is_server_error() {
        ctx.failed_write()
    }
    res
}
fn response(r: Result<Value>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"message":format!("{e:#}")})),
        )
            .into_response(),
    }
}
async fn status(State(ctx): State<Backups>) -> Response {
    let dir = ctx.dir.clone();
    let (list, error) = match tokio::task::spawn_blocking(move || catalog(&dir)).await {
        Ok(Ok(list)) => (list, None),
        _ => (vec![], Some("无法读取备份目录，请检查权限及设备")),
    };
    let health = ctx.health.lock().unwrap();
    Json(json!({"dir":ctx.dir,"free":space(&ctx.data),"backup_free":space(&ctx.dir),"health":*health,"list":list,"warning":error})).into_response()
}
async fn portable(
    State(ctx): State<Backups>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Response {
    let rt = tokio::runtime::Handle::current();
    response(
        tokio::task::spawn_blocking(move || rt.block_on(package(&ctx, id)))
            .await
            .unwrap_or_else(|err| Err(err.into())),
    )
}

// Build an empty migrated database. Never copy unrelated pages from the live database.
async fn package(ctx: &Backups, id: i64) -> Result<Value> {
    let _permit = ctx.packing.try_lock().context("正在打包，请稍后重试")?;
    fs::create_dir_all(&ctx.dir)?;
    let temp = tempfile::Builder::new()
        .prefix(".packing-")
        .tempdir_in(&ctx.dir)?;
    let info = extract_exam(ctx, id, temp.path()).await?;
    fs::write(
        temp.path().join("manifest.json"),
        serde_json::to_vec_pretty(&info)?,
    )?;
    tokio::fs::copy(std::env::current_exe()?, temp.path().join("ExamReview.exe")).await?;
    let target = ctx.dir.join(format!(
        "Review-{id}-{}-{}",
        info.created,
        &crate::exam::token()?[..8]
    ));
    fs::rename(temp.path(), &target)?;
    Ok(json!({"target":target,"info":info}))
}

async fn extract_exam(ctx: &Backups, id: i64, folder: &Path) -> Result<Manifest> {
    let path = folder.join("review.db");
    let mut db = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .connect()
        .await?;
    sqlx::migrate!().run(&mut db).await?;
    sqlx::query("ATTACH DATABASE ? AS src")
        .bind(ctx.data.join("exam.db").to_str().context("数据路径无效")?)
        .execute(&mut db)
        .await?;
    let mut tx = db.begin().await?;
    let title: String = sqlx::query_scalar(
        "SELECT title FROM src.exams WHERE id=? AND status='ended' AND sample=0",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .context("仅可打包已结束的正式场次")?;
    for stmt in [
        "INSERT INTO papers SELECT * FROM src.papers WHERE id=(SELECT paper_id FROM src.exams WHERE id=?)",
        "INSERT INTO exams SELECT id,title,status,starts_at,ends_at,sample,paper_id,classes,minutes,NULL,plan_revision,cancelled_at FROM src.exams WHERE id=?",
        "INSERT INTO exam_items SELECT * FROM src.exam_items WHERE exam_id=?",
        "INSERT INTO roster SELECT * FROM src.roster WHERE exam_id=?",
        "INSERT INTO attempts(id,exam_id,student_no,class_name,name,revision,current_item_id,saved_at,session_hash,heartbeat) SELECT id,exam_id,student_no,class_name,name,revision,current_item_id,saved_at,hex(randomblob(32)),heartbeat FROM src.attempts WHERE exam_id=?",
        "INSERT INTO audit_log SELECT * FROM src.audit_log WHERE exam_id=?",
        "INSERT INTO judge_versions SELECT * FROM src.judge_versions WHERE exam_id=?",
    ] {
        sqlx::query(stmt).bind(id).execute(&mut *tx).await?;
    }
    for table in ["answers", "receipts", "snapshots", "grades"] {
        sqlx::query(&format!("INSERT INTO main.{table} SELECT * FROM src.{table} WHERE attempt_id IN (SELECT id FROM main.attempts)")).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT INTO judge_jobs SELECT * FROM src.judge_jobs WHERE version IN (SELECT id FROM main.judge_versions)").execute(&mut *tx).await?;
    sqlx::query("UPDATE main.judge_jobs SET token=NULL")
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO ai_reviews SELECT * FROM src.ai_reviews WHERE job IN (SELECT id FROM main.judge_jobs)").execute(&mut *tx).await?;
    let counts = inspect(&mut tx).await?;
    let items: i64 = sqlx::query_scalar("SELECT count(*) FROM main.exam_items")
        .fetch_one(&mut *tx)
        .await?;
    ensure!(
        items > 0
            && counts.attempts > 0
            && counts.receipts == counts.attempts
            && counts.grades == items * counts.attempts,
        "没有已交答卷或收卷记录不完整"
    );
    tx.commit().await?;
    db.close().await?;
    verify(&path, &counts).await?;
    let info = Manifest {
        file: "review.db".into(),
        created: now(),
        reason: format!("单场阅卷 #{id} {title}"),
        sha256: hash(&path)?,
        counts,
    };
    Ok(info)
}

pub async fn workspace(root: &Path) -> Result<PathBuf> {
    let work = root.join("work");
    let marker = root.join("started");
    if !marker.try_exists()? {
        restore(root, &work).await?;
        File::create_new(marker)?;
    }
    ensure!(
        work.join("exam.db").is_file(),
        "阅卷工作库缺失，请从最新备份恢复，禁止覆盖原进度"
    );
    Ok(work)
}

async fn manual(State(ctx): State<Backups>) -> Response {
    response(ctx.run("手动备份").await.map(|info| json!(info)))
}
#[derive(Deserialize)]
struct RequestRestore {
    file: String,
}
async fn recover(State(ctx): State<Backups>, Json(r): Json<RequestRestore>) -> Response {
    response(
        async {
            let _permit = ctx.gate.try_lock().context("备份正在进行，请稍后再试")?;
            let info = catalog(&ctx.dir)?
                .into_iter()
                .find(|m| m.file == r.file)
                .context("找不到所选备份")?;
            let source = ctx.dir.join(info.file.trim_end_matches(".db"));
            let target = ctx.data.with_file_name(format!(
                "restored-{}-{}",
                now(),
                &crate::exam::token()?[..8]
            ));
            let result = restore(&source, &target).await?;
            Ok(json!({"target":target,"info":result}))
        }
        .await,
    )
}
use sqlx::ConnectOptions;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Storage;
    use sqlx::Executor;

    #[tokio::test]
    async fn consistent_backup_rejects_corruption_and_overwrite() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let data = temp.path().join("运行中的答卷");
        let dest = temp.path().join("快照");
        let copy = temp.path().join("还原的答卷");
        let db = Storage::open(&data).await?;
        let backup = Backups::new(data.clone(), dest.clone());
        db.pool
            .execute("INSERT INTO exams(title) VALUES('已提交事务')")
            .await?;
        let mut write = db.pool.begin().await?;
        sqlx::query("INSERT INTO exams(title) VALUES('未提交事务')")
            .execute(&mut *write)
            .await?;
        // The backup must be independent of the sole application writer.
        let info = tokio::time::timeout(Duration::from_secs(10), backup.run("写入中")).await??;
        assert_eq!(info.counts.exams, 1);
        write.commit().await?;
        let path = dest.join(info.file.trim_end_matches(".db"));
        assert!(restore(&path, &data).await.is_err());
        restore(&path, &copy).await?;
        let restored = Storage::open(&copy).await?;
        let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM exams")
            .fetch_all(&restored.pool)
            .await?;
        assert_eq!(titles, ["已提交事务"]);
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM exams")
                .fetch_one(&db.pool)
                .await?,
            2
        );
        restored.pool.close().await;
        db.pool.close().await;
        let broken = temp.path().join("拒绝发布");
        File::options()
            .append(true)
            .open(path.join(&info.file))?
            .write_all(b"damaged")?;
        assert!(restore(&path, &broken).await.is_err());
        assert!(!broken.exists());
        Ok(())
    }

    #[tokio::test]
    async fn failed_backup_leaves_writer_available_and_retryable() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("data");
        let dest = tmp.path().join("external");
        let db = Storage::open(&dir).await?;
        let service = Backups::new(dir, dest.clone());
        fs::write(&dest, "无法创建目录")?;
        assert!(service.run("不可用").await.is_err());
        assert!(service.health.lock().unwrap().error.is_some());
        db.pool
            .execute("INSERT INTO exams(title) VALUES ('不中断')")
            .await?;
        fs::rename(&dest, tmp.path().join("flag"))?;
        let lock = service.gate.lock().await;
        assert!(service.run("重复点击").await.is_err());
        drop(lock);
        let m = service.run("重试").await?;
        assert_eq!(m.counts.exams, 1);
        assert!(service.health.lock().unwrap().error.is_none());
        assert_eq!(catalog(&dest)?.len(), 1);
        db.pool.close().await;
        Ok(())
    }
}
