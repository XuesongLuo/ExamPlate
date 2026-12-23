use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, Failure>;
pub(crate) struct Failure(u16, &'static str, &'static str);
const DATABASE: Failure = Failure(503, "storage", "教师机暂时无法保存，请联系老师");
const INVALID: Failure = Failure(422, "invalid", "数据不符合要求，请检查输入");
const AUTH: Failure = Failure(401, "session", "会话已失效，请重新登记");
const CLOSED: Failure = Failure(403, "closed", "答卷已关闭，无法继续保存");
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        DATABASE
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap(),
            Json(json!({"code":self.1,"message":self.2})),
        )
            .into_response()
    }
}

pub fn token() -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("随机数生成失败"))?;
    Ok(digest(bytes))
}
pub fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn cookie(h: &HeaderMap) -> String {
    h.get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .find_map(|p| p.trim().strip_prefix("exam_session="))
        })
        .map(digest)
        .unwrap_or_default()
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn student(pool: SqlitePool) -> Router {
    Router::new()
        .route("/api/exams", get(open_exams))
        .route("/api/join", post(join))
        .route("/api/receipt", post(lookup))
        .route("/api/attempt", get(attempt))
        .route("/api/heartbeat", post(heartbeat))
        .route("/api/answers", patch(save))
        .route("/api/submit", post(save))
        .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024))
        .with_state(pool)
}
pub fn teacher(pool: SqlitePool) -> Router {
    Router::new()
        .route("/admin/api/sample/monitor", get(monitor))
        .route("/admin/api/self-test", post(toggle_local))
        .route("/admin/api/autosave", axum::routing::put(set_autosave))
        .route("/admin/api/attempts/{id}/approve", post(approve))
        .with_state(pool)
}

#[derive(Deserialize)]
struct SavePolicy {
    seconds: i64,
}

async fn set_autosave(
    State(pool): State<SqlitePool>,
    Json(policy): Json<SavePolicy>,
) -> Result<Json<Value>> {
    if !matches!(policy.seconds, 5 | 10 | 15 | 20 | 30) {
        return Err(INVALID);
    }
    sqlx::query("UPDATE save_policy SET seconds=? WHERE id=1")
        .bind(policy.seconds)
        .execute(&pool)
        .await?;
    Ok(Json(json!({"seconds": policy.seconds})))
}

#[derive(Deserialize)]
struct Identity {
    #[serde(default)]
    exam_id: i64,
    class_name: String,
    student_no: String,
    name: String,
}

#[derive(FromRow, Serialize)]
struct Attempt {
    title: String,
    sample: bool,
    id: i64,
    exam_id: i64,
    class_name: String,
    student_no: String,
    name: String,
    revision: i64,
    current_item_id: String,
    saved_at: Option<i64>,
    session_epoch: i64,
    ends_at: i64,
}
async fn active(db: &mut SqliteConnection, key: &str) -> Result<Attempt> {
    sqlx::query_as("SELECT a.*,e.ends_at,e.title,e.sample FROM attempts a JOIN exams e ON e.id=a.exam_id WHERE session_hash=?")
 .bind(key).fetch_optional(db).await?.ok_or(AUTH)
}

async fn join(
    State(pool): State<SqlitePool>,
    h: HeaderMap,
    Json(who): Json<Identity>,
) -> Result<Response> {
    let (class, no, name) = (
        who.class_name.trim(),
        who.student_no.trim(),
        who.name.trim(),
    );
    if [class, no, name]
        .iter()
        .any(|v| v.is_empty() || v.len() > 128 || v.chars().any(char::is_control))
    {
        return Err(INVALID);
    }
    let mut tx = pool.begin().await?;
    let t = now();
    let exam = if who.exam_id == 0 {
        if let Some((id, deadline)) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT id,ends_at FROM exams WHERE sample=1 AND status='running' AND ends_at<=?",
        )
        .bind(t)
        .fetch_optional(&mut *tx)
        .await?
        {
            crate::marking::close(&mut tx, id, "到时收卷", deadline).await?;
        }
        sqlx::query("INSERT INTO exams(title,status,starts_at,ends_at,sample) SELECT 'Java 基础样卷','running',?,?,1 WHERE NOT EXISTS(SELECT 1 FROM exams WHERE sample=1 AND status='running')")
 .bind(t).bind(t+5400).execute(&mut *tx).await?;
        sqlx::query_scalar::<_, i64>("SELECT id FROM exams WHERE sample=1 AND status='running'")
            .fetch_one(&mut *tx)
            .await?
    } else {
        let denied = Failure(403, "access", "考试未开放或登记信息不匹配，请联系教师");
        let allowed:i64=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM exams e
          WHERE e.id=? AND e.paper_id IS NOT NULL AND e.starts_at<=? AND ((e.status='running' AND e.ends_at>?) OR EXISTS(SELECT 1 FROM attempts a JOIN receipts r ON r.attempt_id=a.id WHERE a.exam_id=e.id AND a.student_no=?))
          AND EXISTS(SELECT 1 FROM json_each(e.classes) WHERE value=?)
          AND (e.roster_id IS NULL OR EXISTS(SELECT 1 FROM roster r WHERE r.exam_id=e.id AND r.student_no=? AND r.class_name=? AND r.name=?)))")
          .bind(who.exam_id).bind(t).bind(t).bind(no).bind(class).bind(no).bind(class).bind(name).fetch_one(&mut *tx).await?;
        if allowed == 0 {
            return Err(denied);
        }
        who.exam_id
    };
    let old:Option<(i64,String,String,String,i64)>=sqlx::query_as("SELECT id,class_name,name,session_hash,heartbeat FROM attempts WHERE exam_id=? AND student_no=?").bind(exam).bind(no).fetch_optional(&mut *tx).await?;
    let raw = token().map_err(|_| DATABASE)?;
    let hash = digest(&raw);
    let mut pending = false;
    if let Some((id, c, n, key, last)) = old {
        if c != class || n != name {
            return Err(Failure(403, "identity", "登记信息不一致，请联系教师"));
        }
        if key == cookie(&h) {
            tx.commit().await?;
            return Ok(Json(json!({"pending":false})).into_response());
        }
        if last > t - 30 && crate::marking::receipt(&mut tx, id).await?.is_none() {
            sqlx::query("INSERT INTO takeovers(attempt_id,session_hash,requested) VALUES (?,?,?)")
                .bind(id)
                .bind(&hash)
                .bind(t)
                .execute(&mut *tx)
                .await?;
            pending = true;
        } else {
            replace_session(&mut tx, id, &hash, t).await?
        }
    } else {
        let inserted=sqlx::query("INSERT INTO attempts(exam_id,student_no,class_name,name,session_hash,heartbeat) VALUES(?,?,?,?,?,?)")
 .bind(exam).bind(no).bind(class).bind(name).bind(&hash).bind(t).execute(&mut *tx).await?;
        crate::bank::draw(&mut tx, exam, inserted.last_insert_rowid()).await?;
    }
    // The browser holds one student cookie. Retire the previous exam session
    // atomically when issuing a replacement for another exam.
    sqlx::query("UPDATE attempts SET heartbeat=0,session_epoch=session_epoch+1,session_hash=lower(hex(randomblob(32))) WHERE session_hash=? AND exam_id<>?")
        .bind(cookie(&h)).bind(exam).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok((
        [(
            header::SET_COOKIE,
            format!("exam_session={raw}; Path=/api; HttpOnly; SameSite=Strict"),
        )],
        Json(json!({"pending":pending})),
    )
        .into_response())
}

async fn replace_session(db: &mut SqliteConnection, id: i64, key: &str, t: i64) -> Result<()> {
    sqlx::query(
        "UPDATE attempts SET session_hash=?,session_epoch=session_epoch+1,heartbeat=? WHERE id=?",
    )
    .bind(key)
    .bind(t)
    .bind(id)
    .execute(&mut *db)
    .await?;
    sqlx::query("DELETE FROM takeovers WHERE attempt_id=?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

#[derive(FromRow, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    item_id: String,
    value: String,
    flagged: bool,
}

async fn attempt(State(pool): State<SqlitePool>, h: HeaderMap) -> Result<Response> {
    let mut tx = pool.begin().await?;
    let key = cookie(&h);
    let t = now();
    let pending: Option<i64> =
        sqlx::query_scalar("SELECT id FROM takeovers WHERE session_hash=? AND requested>?")
            .bind(&key)
            .bind(t - 300)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(id) = pending {
        return Ok((StatusCode::ACCEPTED, Json(json!({"pending":id}))).into_response());
    }
    let a = active(&mut tx, &key).await?;
    if let Some(receipt) = crate::marking::receipt(&mut tx, a.id).await? {
        return Ok(Json(json!({"receipt":receipt})).into_response());
    }
    let answers: Vec<Change> = sqlx::query_as("SELECT * FROM answers WHERE attempt_id=?")
        .bind(a.id)
        .fetch_all(&mut *tx)
        .await?;
    let items = if a.sample {
        json!([
        {"id":"Q01","title":"偶数求和","prompt":"用 Java 编写程序，读入一行以空格分隔的整数，输出所有偶数的和。没有偶数时输出 0。","example":"输入　1 2 3 4　　输出　6"},
        {"id":"Q02","title":"边界测试","prompt":"给出一组包含负数的测试数据，写出预期输出，并说明原因。","example":""}
        ])
    } else {
        let data: Vec<String> = sqlx::query_scalar(
            "SELECT public_json FROM student_items WHERE attempt_id=? ORDER BY position",
        )
        .bind(a.id)
        .fetch_all(&mut *tx)
        .await?;
        Value::Array(
            data.iter()
                .map(|s| serde_json::from_str(s).map_err(|_| DATABASE))
                .collect::<Result<Vec<Value>>>()?,
        )
    };
    let seconds: i64 = sqlx::query_scalar("SELECT seconds FROM save_policy")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"self_test":local_enabled(),"autosave":seconds,"session_tag":digest(&key),"attempt":a,"answers":answers,"server_time":t,"items":items})).into_response())
}

async fn heartbeat(State(pool): State<SqlitePool>, h: HeaderMap) -> Result<Json<Value>> {
    check_tag(&h)?;
    let mut db = pool.acquire().await?;
    let t = now();
    let (id,end,seconds):(i64,i64,i64)=sqlx::query_as("UPDATE attempts SET heartbeat=? WHERE session_hash=? RETURNING id,(SELECT ends_at FROM exams WHERE id=attempts.exam_id),(SELECT seconds FROM save_policy)").bind(t).bind(cookie(&h)).fetch_optional(&mut *db).await?.ok_or(AUTH)?;
    Ok(Json(
        json!({"self_test":local_enabled(),"autosave":seconds,"server_time":t,"ends_at":end,"receipt":crate::marking::receipt(&mut db,id).await?}),
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Input {
    Text(String),
    Choices(Vec<String>),
    Structured(serde_json::Map<String, Value>),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    item_id: String,
    value: Input,
    flagged: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    request_id: String,
    base_revision: i64,
    current_item_id: String,
    changes: Vec<Edit>,
}

async fn save(
    uri: axum::extract::OriginalUri,
    State(pool): State<SqlitePool>,
    h: HeaderMap,
    Json(b): Json<Batch>,
) -> Result<Response> {
    let submit = uri.path() == "/api/submit";
    let mut ids = std::collections::HashSet::new();
    if !(1..=80).contains(&b.request_id.len())
        || b.changes.iter().any(|c| {
            !ids.insert(&c.item_id)
                || match &c.value {
                    Input::Structured(_) => false,
                    Input::Text(s) => s.len() > 256 * 1024,
                    Input::Choices(v) => v.len() > 4 || v.iter().any(|s| s.len() != 1),
                }
        })
    {
        return Err(INVALID);
    }
    let hash = if submit {
        digest(serde_json::to_vec(&(true, &b)).map_err(|_| INVALID)?)
    } else {
        digest(serde_json::to_vec(&b).map_err(|_| INVALID)?)
    };
    let mut tx = pool.begin().await?;
    check_tag(&h)?;
    let a = active(&mut tx, &cookie(&h)).await?;
    if let Some(receipt) = crate::marking::receipt(&mut tx, a.id).await? {
        if submit {
            let prior: Option<String> = sqlx::query_scalar(
                "SELECT digest FROM mutations WHERE attempt_id=? AND request_id=?",
            )
            .bind(a.id)
            .bind(&b.request_id)
            .fetch_optional(&mut *tx)
            .await?;
            if prior.is_some_and(|v| v != hash) {
                return Err(Failure(409, "duplicate", "同一请求编号的内容不同"));
            }
            return Ok(Json(json!({"receipt":receipt})).into_response());
        }
        return Err(CLOSED);
    }
    let mut confirmed = serde_json::Map::new();
    let mut normalized = Vec::new();
    if a.sample {
        if !matches!(b.current_item_id.as_str(), "Q01" | "Q02")
            || ids.iter().any(|id| !matches!(id.as_str(), "Q01" | "Q02"))
        {
            return Err(INVALID);
        }
        for c in &b.changes {
            let Input::Text(value) = &c.value else {
                return Err(INVALID);
            };
            normalized.push((value.clone(), !value.is_empty()));
        }
    } else {
        let kinds: Vec<(String, String, String)> =
            sqlx::query_as("SELECT item_id,kind,public_json FROM student_items WHERE attempt_id=?")
                .bind(a.id)
                .fetch_all(&mut *tx)
                .await?;
        if !kinds.iter().any(|(id, ..)| *id == b.current_item_id) {
            return Err(INVALID);
        }
        for c in &b.changes {
            let (_, kind, public) = kinds
                .iter()
                .find(|(id, ..)| *id == c.item_id)
                .ok_or(INVALID)?;
            let info: Value = serde_json::from_str(public).map_err(|_| DATABASE)?;
            let coding = &info["coding"];
            if matches!(coding["mode"].as_str(), Some("多文件项目" | "程序补全")) {
                let Input::Structured(map) = &c.value else {
                    return Err(INVALID);
                };
                let old: Option<String> = sqlx::query_scalar(
                    "SELECT value FROM answers WHERE attempt_id=? AND item_id=?",
                )
                .bind(a.id)
                .bind(&c.item_id)
                .fetch_optional(&mut *tx)
                .await?;
                let (value, answered, files) = crate::coding::merge(
                    coding,
                    old.as_deref().unwrap_or(""),
                    &Value::Object(map.clone()),
                )
                .ok_or(INVALID)?;
                confirmed.insert(c.item_id.clone(), json!(files));
                normalized.push((value, answered));
                continue;
            }
            let value = match &c.value {
                Input::Text(s) => s.clone(),
                Input::Choices(v) if kind == "多选" => {
                    let mut sorted = v.clone();
                    sorted.sort_unstable();
                    sorted.join(",")
                }
                _ => return Err(INVALID),
            };
            if !valid_answer(kind, &value) {
                return Err(INVALID);
            }
            let answered = if coding.is_object() {
                coding["template"] != value
            } else {
                !value.is_empty()
            };
            normalized.push((value, answered));
        }
    }
    let ack = |revision: i64, saved_at: i64| {
        Json(
            json!({"request_id":b.request_id,"revision":revision,"saved_at":saved_at,"confirmed_files":confirmed}),
        )
    };
    let prior: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT digest,revision,saved_at FROM mutations WHERE attempt_id=? AND request_id=?",
    )
    .bind(a.id)
    .bind(&b.request_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((d, r, t)) = prior {
        if hash != d {
            return Err(Failure(409, "duplicate", "同一请求编号的内容不同"));
        }
        return Ok(ack(r, t).into_response());
    }
    let t = now();
    if t >= a.ends_at {
        return Err(CLOSED);
    }
    if a.revision != b.base_revision {
        return Ok((
            StatusCode::CONFLICT,
            Json(json!({"code":"revision","message":"答卷版本冲突","revision":a.revision})),
        )
            .into_response());
    }
    for (c, (value, answered)) in b.changes.iter().zip(normalized) {
        sqlx::query("INSERT INTO answers(attempt_id,item_id,value,flagged,answered) VALUES (?,?,?,?,?) ON CONFLICT(attempt_id,item_id) DO UPDATE SET value=excluded.value,flagged=excluded.flagged,answered=excluded.answered")
  .bind(a.id).bind(&c.item_id).bind(value).bind(c.flagged).bind(answered).execute(&mut *tx).await?;
    }
    let revision = a.revision + 1;
    sqlx::query(
        "UPDATE attempts SET revision=?,current_item_id=?,saved_at=?,heartbeat=? WHERE id=?",
    )
    .bind(revision)
    .bind(&b.current_item_id)
    .bind(t)
    .bind(t)
    .bind(a.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO mutations VALUES(?,?,?,?,?)")
        .bind(a.id)
        .bind(&b.request_id)
        .bind(hash)
        .bind(revision)
        .bind(t)
        .execute(&mut *tx)
        .await?;
    if submit {
        let receipt = crate::marking::collect(&mut tx, a.id, "主动交卷", t).await?;
        tx.commit().await?;
        return Ok(Json(json!({"receipt":receipt})).into_response());
    }
    tx.commit().await?;
    Ok(ack(revision, t).into_response())
}

#[derive(FromRow, Serialize)]
struct Row {
    answered: i64,
    method: Option<String>,
    title: String,
    exam_id: i64,
    id: i64,
    class_name: String,
    student_no: String,
    name: String,
    heartbeat: i64,
    saved_at: Option<i64>,
    request_id: Option<i64>,
}
pub(crate) async fn monitor(State(pool): State<SqlitePool>) -> Result<Json<Value>> {
    let t = now();
    let rows:Vec<Row>=sqlx::query_as("SELECT a.*,e.title,r.id AS request_id,s.method,(SELECT count(*) FROM answers b WHERE b.attempt_id=a.id AND b.answered=1) answered FROM attempts a JOIN exams e ON e.id=a.exam_id LEFT JOIN receipts s ON s.attempt_id=a.id LEFT JOIN takeovers r ON r.attempt_id=a.id AND r.requested>? AND s.number IS NULL WHERE e.status IN ('running','ended') ORDER BY a.id,r.id")
 .bind(t-300).fetch_all(&pool).await?;
    let exams: Vec<(i64, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT id,title,status,ends_at FROM exams WHERE status IN ('running','ended') ORDER BY id DESC",
    )
    .fetch_all(&pool)
    .await?;
    let exams: Vec<_> = exams
        .iter()
        .map(
            |(id, title, status, end)| json!({"id":id,"title":title,"status":status,"ends_at":end}),
        )
        .collect();
    let seconds: i64 = sqlx::query_scalar("SELECT seconds FROM save_policy")
        .fetch_one(&pool)
        .await?;
    Ok(Json(
        json!({"self_test":local_enabled(),"autosave":seconds,"rows":rows,"server_time":t,"exams":exams}),
    ))
}
#[derive(Deserialize)]
struct Approval {
    request_id: i64,
}
async fn approve(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(req): Json<Approval>,
) -> Result<Json<Value>> {
    let mut tx = pool.begin().await?;
    let t = now();
    let key:String=sqlx::query_scalar("SELECT r.session_hash FROM takeovers r JOIN attempts a ON a.id=r.attempt_id JOIN exams e ON e.id=a.exam_id WHERE r.attempt_id=? AND r.id=? AND r.requested>? AND e.ends_at>?")
 .bind(id).bind(req.request_id).bind(t-300).bind(t).fetch_optional(&mut *tx).await?.ok_or(Failure(409,"expired","申请已失效"))?;
    replace_session(&mut tx, id, &key, t).await?;
    sqlx::query("INSERT INTO audit_log(exam_id,attempt_id,action,details) SELECT exam_id,id,'批准换机',? FROM attempts WHERE id=?").bind(json!({"request_id":req.request_id}).to_string()).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"approved":true})))
}
static LOCAL_TESTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn local_enabled() -> bool {
    LOCAL_TESTS.load(std::sync::atomic::Ordering::Relaxed)
}
async fn toggle_local(Json(on): Json<bool>) -> Json<Value> {
    LOCAL_TESTS.store(on, std::sync::atomic::Ordering::Relaxed);
    Json(json!({"enabled":on}))
}
fn check_tag(h: &HeaderMap) -> Result<()> {
    if h.get("x-session-tag")
        .is_none_or(|v| v != digest(cookie(h)).as_str())
    {
        return Err(AUTH);
    }
    Ok(())
}
fn valid_answer(kind: &str, value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let choice = |x: &str| matches!(x, "A" | "B" | "C" | "D");
    match kind {
        "单选" => choice(value),
        "多选" => {
            let mut seen = std::collections::HashSet::new();
            value.split(',').all(|s| choice(s) && seen.insert(s))
        }
        "判断" => matches!(value, "对" | "错"),
        "填空" | "简答" | "编程" => true,
        _ => false,
    }
}
async fn open_exams(State(pool): State<SqlitePool>) -> Result<Json<Value>> {
    let rows:Vec<(i64,String,String,i64)>=sqlx::query_as("SELECT id,title,classes,ends_at FROM exams WHERE paper_id IS NOT NULL AND status='running' AND starts_at<=unixepoch() AND ends_at>unixepoch() ORDER BY id DESC").fetch_all(&pool).await?;
    let mut exams = vec![];
    for (id, title, classes, ends_at) in rows {
        let classes: Vec<String> = serde_json::from_str(&classes).map_err(|_| DATABASE)?;
        exams.push(json!({"id":id,"title":title,"classes":classes,"ends_at":ends_at}));
    }
    Ok(Json(json!(exams)))
}
async fn lookup(State(pool): State<SqlitePool>, Json(who): Json<Identity>) -> Result<Json<Value>> {
    let r:crate::marking::Receipt=sqlx::query_as("SELECT r.* FROM receipts r JOIN attempts a ON a.id=r.attempt_id WHERE a.exam_id=? AND a.student_no=? AND a.name=? AND a.class_name=?")
 .bind(who.exam_id).bind(who.student_no.trim()).bind(who.name.trim()).bind(who.class_name.trim()).fetch_optional(&pool).await?.ok_or(Failure(404,"missing","未查到匹配的回执，请向教师核对场次和身份"))?;
    Ok(Json(json!({"receipt":r})))
}
