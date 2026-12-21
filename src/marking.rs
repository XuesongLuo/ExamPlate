mod archive_files;
use crate::exam::{digest, now};
pub(crate) use archive_files::component as export_name;
use archive_files::{component, directories, personal_html};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use rust_xlsxwriter::Workbook;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::io::{Cursor, Write};

pub fn routes(pool: SqlitePool) -> Router {
    Router::new()
        .route("/admin/api/exams/{id}/end", post(end))
        .route("/admin/api/exams/{id}/collection", get(collection))
        .route("/admin/api/exams/{id}/archive", get(archive::<false>))
        .route("/admin/api/attempts/{id}/archive", get(individual::<false>))
        .with_state(pool)
}

async fn collection(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Reply {
    let info:String=sqlx::query_scalar("SELECT json_object('status',e.status,'registered',(SELECT count(*) FROM attempts WHERE exam_id=e.id),'papers',(SELECT json_group_array(json_object('id',a.id,'name',a.name,'student_no',a.student_no,'class_name',a.class_name,'number',r.number,'method',r.method)) FROM attempts a JOIN receipts r ON r.attempt_id=a.id WHERE a.exam_id=e.id ORDER BY a.class_name,a.student_no)) FROM exams e WHERE e.id=?").bind(id).fetch_one(&pool).await?;
    Ok(Json(parse(&info)))
}
pub fn review_routes(pool: SqlitePool) -> Router {
    Router::new()
        .route("/admin/api/exams/{id}/review", get(review))
        .route("/admin/api/exams/{id}/export", get(export))
        .route("/admin/api/exams/{id}/archive", get(archive::<true>))
        .route("/admin/api/attempts/{id}/grades", put(grade))
        .route("/admin/api/attempts/{id}/archive", get(individual::<true>))
        .with_state(pool)
}

#[derive(Serialize, FromRow)]
pub struct Receipt {
    pub number: String,
    pub submitted: i64,
    pub method: String,
    pub revision: i64,
}
pub async fn receipt(db: &mut SqliteConnection, id: i64) -> sqlx::Result<Option<Receipt>> {
    sqlx::query_as("SELECT * FROM receipts WHERE attempt_id=?")
        .bind(id)
        .fetch_optional(db)
        .await
}
fn parse(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_default()
}
fn rubric(q: &Value) -> Value {
    if let Some(r) = q["coding"]["rubric"].as_array()
        && !r.is_empty()
    {
        return json!(r);
    }
    json!([{"name":"本题得分","points":q["points"],"guide":""}])
}
fn correct(kind: &str, key: &str, answer: &str) -> bool {
    if kind != "多选" {
        return key == answer;
    }
    let mut letters: Vec<_> = answer.split(',').collect();
    letters.sort_unstable();
    letters.join(",") == key
}

// The caller owns the same write transaction as the last answer update.
pub async fn collect(
    db: &mut SqliteConnection,
    id: i64,
    method: &str,
    t: i64,
) -> sqlx::Result<Receipt> {
    if let Some(r) = receipt(db, id).await? {
        return Ok(r);
    }
    let r: Receipt = sqlx::query_as(
        "INSERT INTO receipts(attempt_id,number,submitted,method,revision)
 SELECT id,upper(hex(randomblob(10))),?,?,revision FROM attempts WHERE id=? RETURNING *",
    )
    .bind(t)
    .bind(method)
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if let Some(exam) = sqlx::query_scalar::<_, i64>(
        "SELECT e.id FROM exams e JOIN attempts a ON e.id=a.exam_id WHERE a.id=? AND e.sample=1",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    {
        for (pos, kind, prompt) in [(0, "编程", "偶数求和"), (1, "简答", "边界测试")] {
            let item = format!("Q0{}", pos + 1);
            let body = json!({"id":item,"kind":kind,"prompt":prompt,"points":1000,"options":[]})
                .to_string();
            sqlx::query("INSERT OR IGNORE INTO exam_items VALUES(?,?,?,?,?,?,?)")
                .bind(exam)
                .bind(pos)
                .bind(item)
                .bind(kind)
                .bind(1000)
                .bind(&body)
                .bind(&body)
                .execute(&mut *db)
                .await?;
        }
    }
    let items:Vec<(String,String,Option<String>)>=sqlx::query_as("SELECT i.item_id,i.public_json,b.value FROM attempts a JOIN student_items i ON i.attempt_id=a.id LEFT JOIN answers b ON b.attempt_id=a.id AND b.item_id=i.item_id WHERE a.id=?").bind(id).fetch_all(&mut *db).await?;
    for (item, public, value) in items {
        let q = parse(&public);
        let raw = value
            .as_deref()
            .unwrap_or_else(|| q["coding"]["template"].as_str().unwrap_or_default());
        let raw = if value.is_none() && q["coding"]["mode"] == "程序补全" {
            ""
        } else {
            raw
        };
        let snap = crate::coding::snapshot(&parse(&public)["coding"], raw);
        sqlx::query("INSERT INTO snapshots VALUES(?,?,?,?)")
            .bind(id)
            .bind(&item)
            .bind(&snap)
            .bind(digest(&snap))
            .execute(&mut *db)
            .await?;
    }
    Ok(r)
}

// Called only on an ExamJudge working copy. Reopening an archive preserves all prior marks.
pub(crate) async fn initialize_grades(pool: &SqlitePool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let versions:Vec<(i64,String)>=sqlx::query_as("SELECT id,config FROM judge_versions v WHERE NOT EXISTS(SELECT 1 FROM judge_jobs j WHERE j.version=v.id)").fetch_all(&mut *tx).await?;
    for (version, config) in versions {
        sqlx::query("INSERT INTO judge_jobs(version,digest) VALUES(?,?)")
            .bind(version)
            .bind(digest(config))
            .execute(&mut *tx)
            .await?;
    }
    let missing: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT s.attempt_id,s.item_id,i.private_json,s.value FROM snapshots s
         JOIN student_items i USING(attempt_id,item_id)
         LEFT JOIN grades g USING(attempt_id,item_id) WHERE g.attempt_id IS NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, item, private, raw) in missing {
        let q = parse(&private);
        let kind = q["kind"].as_str().unwrap_or_default();
        let objective = matches!(kind, "判断" | "单选" | "多选");
        let total = objective.then(|| {
            if correct(kind, q["answer"].as_str().unwrap_or(""), &raw) {
                q["points"].as_i64().unwrap_or_default()
            } else {
                0
            }
        });
        let scores = if objective {
            json!([total])
        } else {
            json!(vec![Value::Null; rubric(&q).as_array().unwrap().len()])
        };
        sqlx::query("INSERT INTO grades(attempt_id,item_id,status,scores,total) VALUES(?,?,?,?,?)")
            .bind(id)
            .bind(item)
            .bind(if objective { "已确认" } else { "待阅" })
            .bind(scores.to_string())
            .bind(total)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
pub async fn close(db: &mut SqliteConnection, exam: i64, method: &str, t: i64) -> sqlx::Result<()> {
    let attempts:Vec<i64>=sqlx::query_scalar("SELECT id FROM attempts WHERE exam_id=? AND NOT EXISTS(SELECT 1 FROM receipts WHERE attempt_id=attempts.id)").bind(exam).fetch_all(&mut *db).await?;
    for id in &attempts {
        collect(db, *id, method, t).await?;
    }
    sqlx::query(
        "UPDATE exams SET status='ended',ends_at=max(starts_at+1,min(ends_at,?)) WHERE id=?",
    )
    .bind(t)
    .bind(exam)
    .execute(&mut *db)
    .await?;
    sqlx::query("INSERT INTO audit_log(exam_id,action,details) VALUES(?,?,?)")
        .bind(exam)
        .bind(method)
        .bind(json!({"count":attempts.len()}).to_string())
        .execute(&mut *db)
        .await?;
    Ok(())
}
pub async fn sweep(pool: &SqlitePool) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let due: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id,ends_at FROM exams WHERE status='running' AND ends_at<=unixepoch()",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, t) in due {
        close(&mut tx, id, "到时收卷", t).await?
    }
    tx.commit().await
}

struct Error(u16, &'static str);
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap(),
            Json(json!({"message":self.1,"code":"review"})),
        )
            .into_response()
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self(503, "读取或写入失败，请刷新后重试")
    }
}
type Result<T> = std::result::Result<T, Error>;
type Reply = Result<Json<Value>>;
const BAD: Error = Error(422, "分项缺失、超分或批注位置无效");
const CONFLICT: Error = Error(409, "记录已有变化，草稿已保留，请核对最新版本");
const EXPORT: Error = Error(503, "导出失败，请检查记录和文件大小");

#[derive(Deserialize)]
struct End {
    unsubmitted: i64,
}
async fn end(State(pool): State<SqlitePool>, Path(id): Path<i64>, Json(req): Json<End>) -> Reply {
    let mut tx = pool.begin().await?;
    let count:Option<i64>=sqlx::query_scalar("SELECT (SELECT count(*) FROM attempts a LEFT JOIN receipts r ON a.id=r.attempt_id WHERE a.exam_id=e.id AND r.number IS NULL) FROM exams e WHERE id=? AND status='running' AND ends_at>unixepoch()").bind(id).fetch_optional(&mut *tx).await?;
    if count != Some(req.unsubmitted) {
        return Err(CONFLICT);
    }
    close(&mut tx, id, "提前收卷", now()).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Serialize, Deserialize, FromRow)]
struct Grade {
    version: i64,
    status: String,
    scores: String,
    total: Option<i64>,
    comment: String,
    notes: String,
}
#[derive(Deserialize, Serialize)]
struct Note {
    file_id: String,
    line: usize,
    text: String,
}
#[derive(Deserialize)]
struct Mark {
    item_id: String,
    version: i64,
    status: String,
    scores: Vec<Option<i64>>,
    comment: String,
    notes: Vec<Note>,
    reason: String,
}
async fn grade(State(pool): State<SqlitePool>, Path(id): Path<i64>, Json(m): Json<Mark>) -> Reply {
    let mut tx = pool.begin().await?;
    let before: Grade = sqlx::query_as("SELECT * FROM grades WHERE attempt_id=? AND item_id=?")
        .bind(id)
        .bind(&m.item_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(BAD)?;
    if before.version != m.version {
        return Err(CONFLICT);
    }
    let (exam,private,source):(i64,String,String)=sqlx::query_as("SELECT i.exam_id,i.private_json,s.value FROM snapshots s JOIN attempts a ON s.attempt_id=a.id JOIN student_items i ON i.attempt_id=a.id AND i.item_id=s.item_id WHERE s.attempt_id=? AND s.item_id=?").bind(id).bind(&m.item_id).fetch_one(&mut *tx).await?;
    let question = parse(&private);
    let rules = rubric(&question);
    let rules = rules.as_array().ok_or(BAD)?;
    if !matches!(m.status.as_str(), "已确认" | "草稿" | "需复核") || m.scores.len() != rules.len()
    {
        return Err(BAD);
    }
    if before.status == "已确认" && m.reason.trim().is_empty() {
        return Err(Error(422, "修改已确认成绩必须填写原因"));
    }
    let mut sum = 0;
    for (s, r) in m.scores.iter().zip(rules) {
        if let Some(n) = s {
            if *n < 0 || *n > r["points"].as_i64().ok_or(BAD)? {
                return Err(BAD);
            }
            sum += n
        } else if m.status == "已确认" {
            return Err(BAD);
        }
    }
    let project = parse(&source);
    let mode = question["coding"]["mode"].as_str();
    let mut assembled = source.clone();
    if mode == Some("程序补全") {
        assembled = question["coding"]["template"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        for part in question["coding"]["template"]
            .as_str()
            .unwrap_or_default()
            .split("{{blank_")
            .skip(1)
        {
            if let Some((n, _)) = part.split_once("}}") {
                let k = format!("blank_{n}");
                assembled = assembled.replace(
                    &format!("{{{{{k}}}}}"),
                    project[&k].as_str().unwrap_or_default(),
                );
            }
        }
    }
    if m.comment.encode_utf16().count() > 30000
        || json!(m.notes).to_string().encode_utf16().count() > 30000
    {
        return Err(Error(422, "评语或批注太长，无法完整导出"));
    }
    for note in &m.notes {
        if (mode == Some("多文件项目")) == note.file_id.is_empty() {
            return Err(BAD);
        }
        let text = if note.file_id.is_empty() {
            assembled.as_str()
        } else {
            project["files"]
                .as_array()
                .and_then(|a| a.iter().find(|f| f["file_id"] == note.file_id))
                .and_then(|f| f["source"].as_str())
                .ok_or(BAD)?
        };
        if note.line == 0 || note.line > text.split('\n').count() || note.text.trim().is_empty() {
            return Err(BAD);
        }
    }
    let total = (m.status == "已确认").then_some(sum);
    let after:Grade=sqlx::query_as("UPDATE grades SET version=version+1,status=?,scores=?,total=?,comment=?,notes=? WHERE attempt_id=? AND item_id=? AND version=? RETURNING *")
 .bind(&m.status).bind(json!(m.scores).to_string()).bind(total).bind(&m.comment).bind(json!(m.notes).to_string()).bind(id).bind(&m.item_id).bind(m.version).fetch_optional(&mut *tx).await?.ok_or(CONFLICT)?;
    sqlx::query(
        "INSERT INTO audit_log(exam_id,attempt_id,item_id,action,details) VALUES(?,?,?,'评分',?)",
    )
    .bind(exam)
    .bind(id)
    .bind(&m.item_id)
    .bind(json!({"before":before,"after":after,"reason":m.reason}).to_string())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!(after)))
}

#[derive(FromRow, Serialize)]
struct Student {
    id: i64,
    student_no: String,
    class_name: String,
    name: String,
    number: String,
    method: String,
    submitted: i64,
    revision: i64,
}
#[derive(FromRow, Serialize)]
struct Item {
    item_id: String,
    private_json: String,
    public_json: String,
    value: String,
    digest: String,
    answered: bool,
    suggestion: Option<String>,
    judge_state: Option<String>,
    ai_advice: Option<String>,
    judge_version: Option<i64>,
    #[sqlx(flatten)]
    grade: Grade,
}
#[derive(Serialize)]
struct Paper {
    student: Student,
    items: Vec<Item>,
    total: Option<i64>,
}
#[derive(Serialize, FromRow)]
struct Event {
    attempt_id: Option<i64>,
    item_id: Option<String>,
    action: String,
    details: String,
    created: i64,
}
#[derive(Serialize, FromRow)]
struct Absent {
    class_name: String,
    student_no: String,
    name: String,
}
#[derive(Serialize)]
struct Report {
    status: String,
    #[serde(skip)]
    summary: Value,
    papers: Vec<Paper>,
    absent: Vec<Absent>,
    events: Vec<Event>,
}
async fn report(pool: &SqlitePool, exam: i64, only: Option<i64>) -> Result<Report> {
    let mut tx = pool.begin().await?;
    let summary: String = sqlx::query_scalar("SELECT json_object('exam_id',id,'title',title,'paper_title',coalesce((SELECT title FROM papers WHERE id=e.paper_id),title),'status',status,'ends_at',ends_at,'roster_count',(SELECT count(*) FROM roster WHERE exam_id=e.id),'registered',(SELECT count(*) FROM attempts WHERE exam_id=e.id),'questions',coalesce((SELECT size FROM paper_sizes WHERE id=e.paper_id),(SELECT count(*) FROM exam_items WHERE exam_id=e.id))) FROM exams e WHERE id=?").bind(exam).fetch_one(&mut *tx).await?;
    let students:Vec<Student>=sqlx::query_as("SELECT a.id,a.student_no,a.class_name,a.name,r.* FROM attempts a JOIN receipts r ON a.id=r.attempt_id WHERE a.exam_id=? AND (? IS NULL OR a.id=?) ORDER BY a.class_name,a.student_no").bind(exam).bind(only).bind(only).fetch_all(&mut *tx).await?;
    let mut papers = vec![];
    for student in students {
        let items:Vec<Item>=sqlx::query_as("SELECT i.item_id,i.private_json,i.public_json,s.value,s.digest,coalesce(b.answered,0) answered,coalesce(g.version,0) version,coalesce(g.status,'') status,coalesce(g.scores,'[]') scores,g.total,coalesce(g.comment,'') comment,coalesce(g.notes,'[]') notes,j.scores suggestion,ai.advice ai_advice,j.state judge_state,j.version judge_version FROM student_items i JOIN snapshots s ON i.attempt_id=s.attempt_id AND s.item_id=i.item_id AND s.attempt_id=? LEFT JOIN grades g ON g.attempt_id=s.attempt_id AND g.item_id=i.item_id LEFT JOIN judge_latest j ON j.attempt=s.attempt_id AND j.item_id=s.item_id LEFT JOIN ai_reviews ai ON ai.job=j.id LEFT JOIN answers b ON b.attempt_id=s.attempt_id AND b.item_id=i.item_id WHERE i.exam_id=? ORDER BY i.position").bind(student.id).bind(exam).fetch_all(&mut *tx).await?;
        let total = items.iter().map(|i| i.grade.total).sum();
        papers.push(Paper {
            student,
            items,
            total,
        });
    }
    let absent:Vec<Absent>=sqlx::query_as("SELECT r.* FROM roster r JOIN exams e ON e.id=r.exam_id LEFT JOIN attempts a ON a.exam_id=e.id AND a.student_no=r.student_no WHERE r.exam_id=? AND e.status='ended' AND a.id IS NULL").bind(exam).fetch_all(&mut *tx).await?;
    let events = sqlx::query_as("SELECT * FROM audit_log WHERE exam_id=? ORDER BY id DESC")
        .bind(exam)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Report {
        status: parse(&summary)["status"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        summary: parse(&summary),
        papers,
        absent,
        events,
    })
}
async fn review(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Reply {
    Ok(Json(json!(report(&pool, id, None).await?)))
}
fn download(data: Vec<u8>, filename: String, mime: &str) -> Response {
    // RFC 8187 keeps Chinese filenames intact without raw non-ASCII HTTP headers.
    let encoded: String = filename.bytes().map(|b| format!("%{b:02X}")).collect();
    let ext = filename.rsplit('.').next().unwrap_or("bin");
    (
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=ExamPlate.{ext}; filename*=UTF-8''{encoded}"),
            ),
        ],
        data,
    )
        .into_response()
}
fn xlsx(report: Report) -> std::result::Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet
        .set_name("成绩")?
        .set_freeze_panes(1, 0)?
        .set_column_range_width(0, 5, 22)?;
    sheet.write_row(0, 0, ["班级", "学号", "姓名", "成绩", "交卷方式", "回执"])?;
    let mut row = 1;
    for p in &report.papers {
        let s = &p.student;
        sheet
            .write_string(row, 0, &s.class_name)?
            .write_string(row, 1, &s.student_no)?
            .write_string(row, 2, &s.name)?
            .write_string(row, 4, &s.method)?
            .write_string(row, 5, &s.number)?;
        if let Some(n) = p.total {
            sheet.write_number(row, 3, n as f64 / 100.)?;
        } else {
            sheet.write_string(row, 3, "待阅")?;
        }
        row += 1;
    }
    for a in report.absent {
        sheet
            .write_string(row, 0, a.class_name)?
            .write_string(row, 1, a.student_no)?
            .write_string(row, 2, a.name)?
            .write_string(row, 3, "未参加")?;
        row += 1;
    }
    let sheet = book.add_worksheet();
    sheet
        .set_name("评分明细")?
        .set_freeze_panes(1, 0)?
        .set_column_range_width(0, 10, 18)?;
    sheet.write_row(
        0,
        0,
        [
            "学号",
            "姓名",
            "题号",
            "评分项",
            "满分",
            "分项得分",
            "状态",
            "评语",
            "行批注",
            "版本",
            "班级",
            "用例建议分",
            "判题状态",
            "用例版本",
            "AI 建议分",
            "AI 复核说明",
        ],
    )?;
    row = 1;
    for p in report.papers {
        for item in p.items {
            let g = item.grade;
            let scores = parse(&g.scores);
            for (j, r) in rubric(&parse(&item.private_json))
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                sheet
                    .write_string(row, 0, &p.student.student_no)?
                    .write_string(row, 1, &p.student.name)?
                    .write_string(row, 2, &item.item_id)?
                    .write_string(row, 3, r["name"].as_str().unwrap_or(""))?
                    .write_number(row, 4, r["points"].as_f64().unwrap_or_default() / 100.)?
                    .write_string(row, 6, &g.status)?
                    .write_string(row, 7, &g.comment)?
                    .write_string(row, 8, &g.notes)?
                    .write_number(row, 9, g.version as f64)?
                    .write_string(row, 10, &p.student.class_name)?;
                if let Some(v) = item.judge_version {
                    sheet.write_number(row, 13, v as f64)?.write_string(
                        row,
                        12,
                        item.judge_state.as_deref().unwrap_or(""),
                    )?;
                    if let Some(n) = parse(item.suggestion.as_deref().unwrap_or("null"))[j].as_i64()
                    {
                        sheet.write_number(row, 11, n as f64 / 100.)?;
                    }
                }
                if let Some(ai) = item.ai_advice.as_deref()
                    && let Some(a) = parse(ai)
                        .as_array()
                        .and_then(|v| v.iter().find(|r| r["rule"] == j))
                    && let Some(cents) = a["cents"].as_i64()
                {
                    sheet
                        .write_number(row, 14, cents as f64 / 100.)?
                        .write_string(row, 15, a["reason"].as_str().unwrap_or_default())?;
                }
                if let Some(n) = scores[j].as_f64() {
                    sheet.write_number(row, 5, n / 100.)?;
                } else {
                    sheet.write_string(row, 5, "待阅")?;
                }
                row += 1;
            }
        }
    }
    book.save_to_buffer()
}
async fn export(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Result<Response> {
    let r = report(&pool, id, None).await?;
    if r.papers.is_empty()
        || r.papers.iter().any(|p| {
            p.items.is_empty()
                || p.items
                    .iter()
                    .any(|i| i.grade.status != "已确认" || i.grade.total.is_none())
        })
    {
        return Err(Error(409, "请先确认全部评分再导出成绩"));
    }
    let name = format!(
        "{}_成绩明细.xlsx",
        component(r.summary["title"].as_str().unwrap_or_default())
    );
    let bytes = tokio::task::spawn_blocking(move || xlsx(r))
        .await
        .map_err(|_| EXPORT)?
        .map_err(|_| EXPORT)?;
    Ok(download(
        bytes,
        name,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ))
}
fn zip_report(mut r: Report, whole: bool, scored: bool) -> anyhow::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let title = r.summary["title"].as_str().unwrap_or_default().to_owned();
    let paper_title = r.summary["paper_title"]
        .as_str()
        .unwrap_or(&title)
        .to_owned();
    let base = component(&title);
    let paths = directories(&r.papers, &base, &paper_title, whole);
    if whole {
        let n = r.papers.len();
        let complete = r.summary["status"] == "ended"
            && r.summary["registered"] == n
            && r.papers
                .iter()
                .all(|p| r.summary["questions"] == p.items.len());
        r.summary["complete"] = json!(complete);
        r.summary["submitted"] = json!(n);
        r.summary["absent"] = json!(r.absent);
        r.summary["receipts"] = json!(r.papers.iter().map(|p| &p.student).collect::<Vec<_>>());
        for (receipt, path) in r.summary["receipts"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(&paths)
        {
            receipt["directory"] = json!(path);
        }
        zip.start_file(format!("{base}/manifest.json"), opts)?;
        zip.write_all(&serde_json::to_vec_pretty(&r.summary)?)?;
        let mut text = format!(
            "收卷清单　#{} {}\r\n{}　登记 {} 人　已收 {} 份　每份 {} 题\r\n",
            r.summary["exam_id"],
            r.summary["title"].as_str().unwrap_or_default(),
            if complete {
                "已结束，登记答卷齐全"
            } else {
                "非最终结果，请勿据此重置电脑"
            },
            r.summary["registered"],
            n,
            r.summary["questions"]
        );
        if r.summary["roster_count"] == 0 {
            text.push_str("自由登记，无法推算缺考人数。\r\n")
        } else if complete {
            text.push_str(&format!("缺考 {} 人\r\n", r.absent.len()));
            for a in &r.absent {
                text.push_str(&format!(
                    "缺考　{}　{}　{}\r\n",
                    a.class_name, a.student_no, a.name
                ));
            }
        }
        for (p, path) in r.papers.iter().zip(&paths) {
            let s = &p.student;
            text.push_str(&format!(
                "{path}　答卷 #{}　{}　{}　{}　{}　回执 {}\r\n",
                s.id, s.class_name, s.student_no, s.name, s.method, s.number
            ));
        }
        zip.start_file(format!("{base}/收卷清单.txt"), opts)?;
        zip.write_all(text.as_bytes())?;
    }
    for (p, root) in r.papers.into_iter().zip(paths) {
        zip.start_file(format!("{root}/个人试卷.html"), opts)?;
        zip.write_all(personal_html(&p, &title, &paper_title, scored).as_bytes())?;
        zip.start_file(format!("{root}/receipt.json"), opts)?;
        zip.write_all(
            (if scored {
                json!({"student":p.student,"total_cents":p.total})
            } else {
                json!({"student":p.student})
            })
            .to_string()
            .as_bytes(),
        )?;
        for i in p.items {
            let path = format!("{root}/{}", i.item_id);
            let public = parse(&i.public_json);
            let source = parse(&i.value);
            if public["coding"]["mode"] == "多文件项目" {
                for file in source["files"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("项目缺失"))?
                {
                    let name = file["path"].as_str().unwrap_or("");
                    anyhow::ensure!(crate::coding::safe_path(name), "路径错误");
                    zip.start_file(format!("{path}/{name}"), opts)?;
                    zip.write_all(file["source"].as_str().unwrap_or("").as_bytes())?;
                }
            } else {
                zip.start_file(format!("{path}/answer.txt"), opts)?;
                zip.write_all(i.value.as_bytes())?;
            }
            if !scored {
                zip.start_file(format!("{path}/result.json"), opts)?;
                zip.write_all(
                    json!({"item":public,"answered":i.answered,"digest":i.digest,"value":i.value})
                        .to_string()
                        .as_bytes(),
                )?;
                continue;
            }
            let rules = rubric(&parse(&i.private_json));
            let details:Vec<_>=rules.as_array().unwrap().iter().enumerate().map(|(j,r)|json!({"name":r["name"],"max":r["points"],"score":parse(&i.grade.scores)[j]})).collect();
            zip.start_file(format!("{path}/result.json"), opts)?;
            zip.write_all(json!({"item":public,"answered":i.answered,"digest":i.digest,"value":i.value,"status":i.grade.status,"scores_cents":details,"total_cents":i.grade.total,"notes":parse(&i.grade.notes),"comment":i.grade.comment}).to_string().as_bytes())?;
        }
    }
    Ok(zip.finish()?.into_inner())
}
async fn make_archive(
    pool: &SqlitePool,
    id: i64,
    only: Option<i64>,
    scored: bool,
) -> Result<Response> {
    let r = report(pool, id, only).await?;
    let title = component(r.summary["title"].as_str().unwrap_or_default());
    if scored
        && only.is_none()
        && r.papers.iter().any(|p| {
            p.items
                .iter()
                .any(|i| i.grade.status != "已确认" || i.grade.total.is_none())
        })
    {
        return Err(Error(409, "请先确认全部评分再导出已评分答卷"));
    }
    let name = if only.is_some() {
        let student = &r.papers.first().ok_or(EXPORT)?.student;
        format!(
            "{title}_{}_{}_个人答卷.zip",
            component(&student.student_no),
            component(&student.name)
        )
    } else {
        if scored {
            format!("{title}_已评分答卷.zip")
        } else {
            format!("{title}_学生答卷.zip")
        }
    };
    let data = tokio::task::spawn_blocking(move || zip_report(r, only.is_none(), scored))
        .await
        .map_err(|_| EXPORT)?
        .map_err(|_| EXPORT)?;
    Ok(download(data, name, "application/zip"))
}
async fn archive<const SCORED: bool>(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
) -> Result<Response> {
    make_archive(&pool, id, None, SCORED).await
}
async fn individual<const SCORED: bool>(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let exam = sqlx::query_scalar("SELECT exam_id FROM attempts WHERE id=?")
        .bind(id)
        .fetch_one(&pool)
        .await?;
    make_archive(&pool, exam, Some(id), SCORED).await
}
