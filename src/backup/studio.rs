use super::*;
use crate::{routes, storage::Storage};
use axum::{extract::Path as Param, routing::any};
use http_body_util::BodyExt;
use std::collections::HashMap;
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

mod queue;
mod versions;
pub(crate) static ENGINE_LOCK: std::sync::LazyLock<Arc<AsyncMutex<()>>> =
    std::sync::LazyLock::new(Default::default);
struct Studio {
    queue: Mutex<queue::Queue>,
    testing: Arc<AsyncMutex<()>>,
    base: PathBuf,
    csrf: String,
    preview: AsyncMutex<Option<(String, exchange::Preview)>>,
    open: AsyncMutex<HashMap<String, (Storage, Router)>>,
}
type Hub = Arc<Studio>;
pub fn routes(base: PathBuf, csrf: String) -> Result<Router> {
    fs::create_dir_all(&base)?;
    let hub = Arc::new(Studio {
        testing: ENGINE_LOCK.clone(),
        queue: Mutex::new(queue::Queue::load(&base)),
        base,
        csrf: csrf.clone(),
        preview: Default::default(),
        open: Default::default(),
    });
    Ok(routes::page("teacher.html")
        .merge(
            Router::new()
                .route("/admin/api/status", get(status_home))
                .route("/studio/list", get(list))
                .route("/studio/queue", get(queue::status))
                .route(
                    "/studio/queue/review",
                    get(queue::grading::read).post(queue::grading::edit),
                )
                .route(
                    "/studio/queue/review/{id}/xlsx",
                    get(queue::grading::export),
                )
                .route("/studio/queue/{action}", post(queue::control))
                .route("/studio/preview", post(preview))
                .route("/studio/confirm/{key}", post(confirm))
                .route("/studio/cancel/{key}", post(cancel))
                .route("/studio/tools", post(tools))
                .route("/studio/selftest/{language}", post(selftest))
                .route("/w/{key}/{*path}", any(forward))
                .with_state(hub),
        )
        .layer(middleware::from_fn_with_state(csrf, routes::local_only)))
}
async fn status_home(State(h): State<Hub>) -> Json<Value> {
    Json(json!({"studio":true,"portable":true,"csrf":h.csrf,"data_dir":h.base}))
}
fn valid(k: &str) -> bool {
    k.len() == 64 && k.bytes().all(|c| c.is_ascii_hexdigit())
}
async fn stats(dir: &Path) -> Result<Value> {
    let mut db = SqliteConnectOptions::new()
        .filename(dir.join("work/exam.db"))
        .read_only(true)
        .connect()
        .await?;
    let data:String=sqlx::query_scalar("SELECT json_object('title',title,'id',id,'ended',ends_at,'papers',(SELECT count(*) FROM receipts),'questions',(SELECT count(*) FROM snapshots WHERE attempt_id=(SELECT min(id) FROM attempts)),'total',(SELECT count(*) FROM snapshots),'done',(SELECT count(*) FROM grades WHERE status='已确认'),'check',(SELECT count(*) FROM grades WHERE status='需复核'),'draft',(SELECT count(*) FROM grades WHERE status='草稿')) FROM exams WHERE status='ended'").fetch_one(&mut db).await?;
    db.close().await?;
    Ok(serde_json::from_str(&data)?)
}
async fn list(State(h): State<Hub>) -> Response {
    response(
        async {
            let mut rows = Vec::new();
            for entry in fs::read_dir(&h.base)? {
                let entry = entry?;
                let key = entry.file_name().to_string_lossy().into_owned();
                if !valid(&key) || !entry.file_type()?.is_dir() {
                    continue;
                }
                let mut v = stats(&entry.path()).await.unwrap_or_else(
                    |_| json!({"broken":true,"title":"工作库无法读取，请检查备份"}),
                );
                v["key"] = json!(key);
                rows.push(v);
            }
            Ok(json!({"rows":rows,"free":space(&h.base)}))
        }
        .await,
    )
}
async fn preview(State(h): State<Hub>, req: Request) -> Response {
    let rt = tokio::runtime::Handle::current();
    let mut body = req.into_body();
    response(
        tokio::task::spawn_blocking(move || {
            rt.block_on(async move {
                let mut slot = h.preview.try_lock().context("正在校验其他文件")?;
                let mut tmp = tempfile::NamedTempFile::new_in(&h.base)?;
                let mut size = 0;
                while let Some(frame) = body.frame().await {
                    if let Ok(bytes) = frame?.into_data() {
                        size += bytes.len();
                        ensure!(size <= 1024 * 1024 * 1024 + 131072, "考试包超过大小限制");
                        tmp.write_all(&bytes)?;
                    }
                }
                let stage = exchange::prepare(tmp.path(), &h.base)
                    .await
                    .context("无法校验考试包")?;
                let mut v = stats(stage.folder.path()).await?;
                let key = crate::exam::token()?;
                let manifest = json!(stage.manifest);
                v["existing"] = json!(
                    h.base
                        .join(manifest["snapshot"]["sha256"].as_str().unwrap())
                        .exists()
                );
                v["manifest"] = manifest;
                v["token"] = json!(key);
                *slot = Some((key, stage));
                Ok(v)
            })
        })
        .await
        .unwrap_or_else(|e| Err(e.into())),
    )
}
async fn take(h: &Hub, key: String) -> Result<exchange::Preview> {
    let mut slot = h.preview.lock().await;
    ensure!(
        slot.as_ref().is_some_and(|(id, _)| id == &key),
        "预览已失效，请重新选择文件"
    );
    Ok(slot.take().unwrap().1)
}
async fn cancel(State(h): State<Hub>, Param(key): Param<String>) -> Response {
    response(take(&h, key).await.map(|_| json!({"cancelled":true})))
}
async fn confirm(State(h): State<Hub>, Param(key): Param<String>) -> Response {
    response(
        async {
            let stage = take(&h, key).await?;
            let dir = exchange::commit(stage, &h.base)?;
            let key = dir
                .file_name()
                .and_then(|n| n.to_str())
                .context("档案编号错误")?
                .to_owned();
            let _ = workspace(&h, key.clone()).await?;
            Ok(json!({"key":key}))
        }
        .await,
    )
}
async fn workspace(h: &Hub, key: String) -> Result<Router> {
    ensure!(valid(&key), "档案编号错误");
    let mut open = h.open.lock().await;
    if let Some((_, app)) = open.get(&key) {
        return Ok(app.clone());
    }
    let root = h.base.join(&key);
    let dir = root.join("work");
    ensure!(
        root.symlink_metadata()?.is_dir() && dir.join("exam.db").metadata()?.len() > 0,
        "工作库缺失"
    );
    let db = Storage::open(&dir).await?;
    crate::marking::initialize_grades(&db.pool).await?;
    let backups = Backups::new(dir.clone(), root.join("backups"));
    let status = routes::TeacherStatus {
        data_dir: dir.display().to_string(),
        student_url: String::new(),
        exam_judge: true,
    };
    let app = backups.watch(routes::teacher(
        status,
        db.pool.clone(),
        h.csrf.clone(),
        &backups,
    ));
    open.insert(key, (db, app.clone()));
    Ok(app)
}
async fn forward(
    State(h): State<Hub>,
    Param((key, _)): Param<(String, String)>,
    req: Request,
) -> Response {
    let app = match workspace(&h, key.clone()).await {
        Ok(a) => a,
        Err(e) => return response(Err(e)),
    };
    let (parts, body) = req.into_parts();
    let Some(path) = parts.uri.path().strip_prefix(&format!("/w/{key}")) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !path.starts_with("/admin/api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut inner = Request::new(body);
    *inner.method_mut() = parts.method;
    *inner.headers_mut() = parts.headers;
    let Ok(uri) = path.parse() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    *inner.uri_mut() = uri;
    app.oneshot(inner).await.unwrap()
}
async fn tools() -> Response {
    response(
        tokio::task::spawn_blocking(environment::scan)
            .await
            .map_err(Into::into),
    )
}
mod environment;

#[cfg(windows)]
pub(crate) mod engine;

async fn selftest(State(h): State<Hub>, Param(language): Param<String>) -> Response {
    response(
        tokio::task::spawn_blocking(move || {
            let _guard = h.testing.try_lock().context("已有自检正在运行")?;
            #[cfg(windows)]
            {
                engine::selftest(&language)
            }
            #[cfg(not(windows))]
            {
                let _ = language;
                anyhow::bail!("此自检仅支持 Windows")
            }
        })
        .await
        .unwrap_or_else(|e| Err(e.into())),
    )
}
