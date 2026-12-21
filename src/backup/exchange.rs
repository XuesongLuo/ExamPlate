use super::*;
use std::io::Read;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX: u64 = 1024 * 1024 * 1024;
const FORMAT: &str = "ExamPlate.ExamZip";

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Exam {
    id: i64,
    title: String,
    ends_at: i64,
    questions: i64,
    roster: i64,
    case_versions: i64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Envelope {
    format: String,
    version: u32,
    exam: Exam,
    snapshot: Manifest,
}

async fn describe(path: &Path, info: &Manifest, legacy: bool) -> Result<Exam> {
    ensure!(
        info.counts.exams == 1
            && info.counts.receipts > 0
            && info.counts.receipts == info.counts.attempts,
        "场次数或收卷数量错误"
    );
    let mut db = SqliteConnectOptions::new()
        .filename(path)
        .immutable(true)
        .read_only(true)
        .connect()
        .await?;
    // Read fixed papers from pre-draw packages without modifying the signed-off snapshot.
    if legacy {
        sqlx::query("CREATE TEMP VIEW student_items AS SELECT a.id AS attempt_id,i.item_id FROM attempts a JOIN exam_items i ON i.exam_id=a.exam_id").execute(&mut db).await?;
    }
    let (id,title,ends_at,questions,roster,case_versions):(i64,String,i64,i64,i64,i64)=sqlx::query_as(
        "SELECT id,title,ends_at,(SELECT count(*) FROM student_items WHERE attempt_id=(SELECT min(id) FROM attempts)),(SELECT count(*) FROM roster),(SELECT count(*) FROM judge_versions) FROM exams WHERE status='ended' AND sample=0")
        .fetch_one(&mut db).await.context("需要已结束的正式场次")?;
    let valid: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM snapshots s JOIN student_items i USING(attempt_id,item_id)",
    )
    .fetch_one(&mut db)
    .await?;
    ensure!(
        questions > 0
            && (info.counts.grades == 0 || valid == info.counts.grades)
            && valid
                == questions
                    .checked_mul(info.counts.receipts)
                    .context("数量越界")?,
        "试题、答卷或历史评分记录不一致"
    );
    let mut last = 0;
    loop {
        let rows: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT rowid,value,digest FROM snapshots WHERE rowid>? ORDER BY rowid LIMIT 16",
        )
        .bind(last)
        .fetch_all(&mut db)
        .await?;
        if rows.is_empty() {
            break;
        }
        for (row, answer, expected) in rows {
            ensure!(digest(answer) == expected, "学生答案摘要不匹配");
            last = row;
        }
    }
    db.close().await?;
    Ok(Exam {
        id,
        title,
        ends_at,
        questions,
        roster,
        case_versions,
    })
}

pub(super) async fn export(
    State(ctx): State<Backups>,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Response {
    let rt = tokio::runtime::Handle::current();
    response(
        tokio::task::spawn_blocking(move || rt.block_on(write_package(ctx, id)))
            .await
            .unwrap_or_else(|e| Err(e.into())),
    )
}
async fn write_package(ctx: Backups, id: i64) -> Result<Value> {
    let _permit = ctx.packing.try_lock().context("正在打包，请稍后重试")?;
    fs::create_dir_all(&ctx.dir)?;
    let tmp = tempfile::Builder::new()
        .prefix(".exchange-")
        .tempdir_in(&ctx.dir)?;
    let snapshot = extract_exam(&ctx, id, tmp.path()).await?;
    let path = tmp.path().join("review.db");
    ensure!(path.metadata()?.len() <= MAX, "单场数据库超过 1 GiB");
    let exam = describe(&path, &snapshot, false).await?;
    let stem = format!("{}_离线评分", crate::marking::export_name(&exam.title));
    let manifest = Envelope {
        format: FORMAT.into(),
        version: 1,
        exam,
        snapshot,
    };
    let mut out = tempfile::NamedTempFile::new_in(&ctx.dir)?;
    let mut zip = ZipWriter::new(out.as_file_mut());
    let opt = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("manifest.json", opt)?;
    zip.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    zip.start_file("review.db", opt)?;
    io::copy(&mut File::open(path)?, &mut zip)?;
    zip.finish()?.sync_all()?;
    let check = unpack(out.path(), &tmp.path().join("check.db"))?;
    ensure!(
        check.snapshot.sha256 == manifest.snapshot.sha256,
        "写入后校验失败"
    );
    let mut target = ctx.dir.join(format!("{stem}.examzip"));
    let mut number = 1;
    loop {
        match out.persist_noclobber(&target) {
            Ok(_) => break,
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                target = ctx.dir.join(format!("{stem} ({number}).examzip"));
                out = e.file;
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(json!({"target":target,"manifest":manifest}))
}

fn unpack(source: &Path, target: &Path) -> Result<Envelope> {
    ensure!(source.metadata()?.len() <= MAX + 131072, "考试包过大");
    let mut zip = ZipArchive::new(File::open(source)?)?;
    ensure!(zip.len() == 2, "考试包必须恰好包含清单与数据库");
    for i in 0..2 {
        let f = zip.by_index(i)?;
        ensure!(
            matches!(f.name_raw(), b"manifest.json" | b"review.db")
                && f.compression() == CompressionMethod::Stored
                && f.is_file()
                && f.size() == f.compressed_size(),
            "不支持的文件路径或压缩方式"
        );
    }
    let mut bytes = Vec::new();
    zip.by_name("manifest.json")?
        .take(65537)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 65536, "清单过大");
    let m: Envelope = serde_json::from_slice(&bytes)?;
    ensure!(
        m.format == FORMAT && m.version == 1 && m.snapshot.file == "review.db",
        "考试包格式或版本不兼容"
    );
    let mut data = zip.by_name("review.db")?;
    ensure!(data.size() <= MAX, "考试数据库过大");
    let mut file = File::create_new(target)?;
    ensure!(
        io::copy(&mut data, &mut file)? == data.size(),
        "文件长度不符"
    );
    file.sync_all()?;
    drop(file);
    ensure!(
        hash(target)? == m.snapshot.sha256,
        "考试数据库 SHA-256 不匹配"
    );
    Ok(m)
}

async fn schema(db: &mut SqliteConnection) -> Result<Vec<String>> {
    Ok(
        sqlx::query_scalar(
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type,name",
        )
        .fetch_all(db)
        .await?,
    )
}

pub async fn import(source: &Path, base: &Path) -> Result<PathBuf> {
    commit(prepare(source, base).await?, base)
}

pub(super) struct Preview {
    pub folder: tempfile::TempDir,
    pub manifest: Envelope,
}
pub(super) async fn prepare(source: &Path, base: &Path) -> Result<Preview> {
    fs::create_dir_all(base)?;
    let tmp = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(base)?;
    let work = tmp.path().join("work");
    fs::create_dir(&work)?;
    let db = work.join("exam.db");
    let m = unpack(source, &db)?;
    let mut expected = SqliteConnection::connect("sqlite::memory:").await?;
    sqlx::migrate!().run(&mut expected).await?;
    let mut actual = SqliteConnectOptions::new()
        .filename(&db)
        .immutable(true)
        .read_only(true)
        .connect()
        .await?;
    let actual_schema = schema(&mut actual).await?;
    let legacy = actual_schema != schema(&mut expected).await?;
    if legacy {
        // Only accept the exact previous schema. Storage::open migrates the working copy.
        let mut previous = sqlx::migrate!();
        previous.migrations.to_mut().retain(|m| m.version <= 8);
        let mut old = SqliteConnection::connect("sqlite::memory:").await?;
        previous.run(&mut old).await?;
        ensure!(actual_schema == schema(&mut old).await?, "数据库结构不兼容");
    }
    actual.close().await?;
    verify(&db, &m.snapshot.counts).await?;
    ensure!(
        describe(&db, &m.snapshot, legacy).await? == m.exam,
        "场次清单与答卷数据不符"
    );
    Ok(Preview {
        folder: tmp,
        manifest: m,
    })
}

pub(super) fn commit(stage: Preview, base: &Path) -> Result<PathBuf> {
    let Preview {
        folder: tmp,
        manifest: m,
    } = stage;
    let work = tmp.path().join("work");
    let target = base.join(&m.snapshot.sha256);
    if target.try_exists()? {
        ensure!(
            target
                .join("work/exam.db")
                .metadata()
                .is_ok_and(|m| m.len() > 0),
            "已有工作库缺失，请从备份恢复"
        );
    } else {
        File::create_new(work.join("exam.lock"))?.set_len(1)?;
        fs::write(
            tmp.path().join("manifest.json"),
            serde_json::to_vec_pretty(&m)?,
        )?;
        fs::rename(tmp.path(), &target)?;
    }
    Ok(target)
}

#[cfg(test)]
#[tokio::test]
async fn fixed_paper_exchange_compatibility() -> Result<()> {
    let fixture = Path::new("reports/阅卷中心-20261220/本机判题演示.examzip");
    let tmp = tempfile::tempdir()?;
    let root = import(fixture, tmp.path()).await?;
    let db = crate::storage::Storage::open(&root.join("work")).await?;
    let size: i64 = sqlx::query_scalar("SELECT count(*) FROM student_items")
        .fetch_one(&db.pool)
        .await?;
    ensure!(size > 0, "旧试卷缺少试题");
    db.pool.close().await;
    Ok(())
}
