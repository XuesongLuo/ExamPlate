mod ai;
#[cfg(windows)]
mod local;
pub(crate) mod plan;
use crate::{
    coding::Code,
    exam::{digest, token},
};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, SqlitePool};

#[derive(Clone, Copy)]
struct Archive(bool);
// ExamPlate authors test cases only. Job operations belong to ExamJudge.
pub fn cases(pool: SqlitePool) -> Router {
    Router::new()
        .route("/admin/api/cases", get(list).post(create))
        .route("/admin/api/cases/{id}", get(case_detail))
        .layer(axum::Extension(Archive(false)))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .with_state(pool)
}
async fn case_detail(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Response {
    reply(
        async {
            let config: String = sqlx::query_scalar("SELECT config FROM judge_versions WHERE id=?")
                .bind(id)
                .fetch_one(&pool)
                .await?;
            Ok(json!({"config":serde_json::from_str::<Value>(&config)?,"jobs":[],"affected":[]}))
        }
        .await,
    )
}
pub fn routes(pool: SqlitePool, archive: bool) -> Router {
    let app = Router::new();
    #[cfg(windows)]
    let app = if archive {
        app.route(
            "/admin/api/judge/local/{id}",
            axum::routing::post(local::step),
        )
        .route(
            "/admin/api/judge/environment/{language}",
            axum::routing::post(local::detect),
        )
    } else {
        app
    };
    app.route("/admin/api/judge", get(list).post(create))
        .route("/admin/api/judge/batch/{exam}", get(batch))
        .route("/admin/api/judge/{id}", get(detail).post(action))
        .route("/admin/api/judge/ai/{job}", axum::routing::post(ai::review))
        .layer(axum::Extension(Archive(archive)))
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
        .with_state(pool)
}
fn reply(result: Result<Value>) -> Response {
    match result {
        Ok(data) => Json(data).into_response(),
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"message":e.to_string()})),
        )
            .into_response(),
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Case {
    rule: usize,
    input: String,
    expected: String,
    points: i64,
    public: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    image: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    environment: String,
    seconds: u32,
    memory: u32,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Create {
    exam: i64,
    item: String,
    config: Config,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    status: String,
    output: Option<String>,
    #[serde(default)]
    detail: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Returned {
    token: String,
    #[serde(default)]
    binding: Option<Value>,
    results: Vec<Output>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    #[serde(default)]
    protocol: Option<u32>,
    op: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    job: i64,
    #[serde(default)]
    rows: Vec<Returned>,
}
fn validate(c: &Config, q: &Code) -> Result<()> {
    ensure!(
        matches!(
            q.language.as_str(),
            "Java" | "Python" | "C++" | "C" | "Solidity"
        ) && if q.language == "Solidity" {
            q.contract_test.is_some() || matches!(q.mode.as_str(), "多文件项目" | "独立编程")
        } else {
            q.mode != "多文件项目"
        },
        "请选择受支持的标准输入输出题或 Solidity 项目"
    );
    ensure!(
        c.image.is_empty() != c.environment.is_empty(),
        "请选择一种运行环境"
    );
    let env = if c.image.is_empty() {
        &c.environment
    } else {
        &c.image
    };
    ensure!(
        env.len() == 64
            && env
                .bytes()
                .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase()),
        "环境摘要应为 64 位小写十六进制"
    );
    ensure!(
        (1..=60).contains(&c.seconds) && (128..=2048).contains(&c.memory),
        "单例限时 1 至 60 秒，内存 128 至 2048 MiB"
    );
    ensure!(
        q.contract_test.is_some() || (1..=64).contains(&c.cases.len()),
        "每个版本需有 1 至 64 个用例"
    );
    let mut sums = vec![0; q.rubric.len()];
    if let Some(test) = &q.contract_test {
        q.check(0, false).map_err(anyhow::Error::msg)?;
        ensure!(
            c.image.is_empty() && c.cases.len() == test.rules.len(),
            "脚本测试只能在 ExamJudge 本机验证全部评分项"
        );
    }
    if !q.test_cases.is_empty() {
        q.check(0, false).map_err(anyhow::Error::msg)?;
        ensure!(
            c.image.is_empty()
                && c.cases.len() == q.test_cases.len()
                && c.cases
                    .iter()
                    .zip(&q.test_cases)
                    .all(|(case, t)| !case.public
                        && case.rule == t.rule
                        && case.points == t.points
                        && case.input == t.input
                        && case.expected == t.expected),
            "用例与冻结的输入、预期输出或分值不符"
        );
    }
    for (index, case) in c.cases.iter().enumerate() {
        ensure!(
            case.rule < sums.len() && case.input.len() <= 16384 && case.expected.len() <= 16384,
            "评分项无效或单例文本超过 16 KiB"
        );
        ensure!(
            if case.public {
                case.points == 0
            } else {
                (1..=100_000_000).contains(&case.points)
            },
            "公开样例须为零分，计分用例须为正分"
        );
        if let Some(test) = &q.contract_test {
            ensure!(
                case.rule == index
                    && case.input == test.rules[index]
                    && case.expected == "PASS"
                    && !case.public
                    && case.points == q.rubric[index].points,
                "测试编号、顺序或分值与冻结试卷不符"
            );
        } else if q.language == "Solidity" && case.input.trim_start().starts_with('{') {
            ensure!(
                case.expected == "PASS" && !case.public && q.mode == "独立编程",
                "单合约测试必须是私有计分用例，预期为 PASS"
            );
            plan::validate(&case.input)?;
        } else if q.language == "Solidity" {
            ensure!(
                case.input.len() <= 64
                    && !case.input.is_empty()
                    && case
                        .input
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && case.expected == "PASS",
                "合约用例请填断言组编号，预期输出为 PASS"
            );
        }
        sums[case.rule] += case.points;
    }
    ensure!(
        sums.iter().any(|n| *n > 0)
            && sums
                .iter()
                .zip(&q.rubric)
                .all(|(n, r)| *n == 0 || *n == r.points),
        "每个自动评分项的用例分值之和必须等于该项满分"
    );
    Ok(())
}
pub(crate) fn normalized(s: &str) -> String {
    let mut v = s.replace("\r\n", "\n").replace('\r', "\n");
    if v.ends_with('\n') {
        v.pop();
    }
    v
}
struct Evaluation {
    state: &'static str,
    scores: Option<Vec<Option<i64>>>,
    details: Vec<Value>,
}
fn evaluate(c: &Config, q: &Code, output: &[Output], reference: bool) -> Result<Evaluation> {
    ensure!(c.cases.len() == output.len(), "返回的用例数量不符");
    let mut scores = vec![None; q.rubric.len()];
    let mut details = vec![];
    let mut fault = false;
    let mut passed = true;
    for (case, r) in c.cases.iter().zip(output) {
        ensure!(
            r.status != "ok" || r.output.is_some(),
            "成功用例缺少输出，请核对结果包或撤回重试"
        );
        let stdout = r.output.as_deref().unwrap_or_default();
        ensure!(
            stdout.len() <= 16384 && r.detail.len() <= 512,
            "判题输出超过限制"
        );
        let status = match r.status.as_str() {
            "ok" if normalized(stdout) == normalized(&case.expected) => "通过",
            "ok" if q.language == "Solidity" => "断言失败",
            "ok" => "输出错误",
            "compile" => "编译错误",
            "runtime" => "运行异常",
            "limit" => "超限",
            "timeout" => "超时",
            "system" => {
                fault = true;
                "环境异常"
            }
            _ => anyhow::bail!("未知用例状态"),
        };
        let ok = status == "通过";
        passed &= ok;
        if case.points > 0 {
            *scores[case.rule].get_or_insert(0) += if ok { case.points } else { 0 };
        }
        details.push(json!({"status":status,"detail":r.detail,"rule":case.rule,"awarded":if ok{case.points}else{0}}));
    }
    let state = if fault {
        "待重试"
    } else if reference && !passed {
        "验证失败"
    } else {
        "已完成"
    };
    Ok(Evaluation {
        state,
        scores: (!reference && !fault).then_some(scores),
        details,
    })
}
async fn list(State(pool): State<SqlitePool>) -> Response {
    reply(catalog(pool).await)
}
async fn catalog(pool: SqlitePool) -> Result<Value> {
    let rows: Vec<(i64,String,String,String)>=sqlx::query_as("SELECT i.exam_id,e.title,i.item_id,i.private_json FROM judge_questions i JOIN exams e ON e.id=i.exam_id WHERE e.cancelled_at IS NULL ORDER BY i.exam_id DESC,i.position").fetch_all(&pool).await?;
    let mut out = vec![];
    for (exam, title, item, s) in rows {
        let q: Value = serde_json::from_str(&s)?;
        out.push(json!({"exam":exam,"title":title,"item":item,"prompt":q["prompt"],"language":q["coding"]["language"],"rubric":q["coding"]["rubric"],
            "test_cases":q["coding"]["test_cases"],"contract_test":q["coding"]["contract_test"],"compiler":q["coding"]["version"]}));
    }
    let versions: Vec<(i64, i64, String, bool, bool)> = sqlx::query_as(
        "SELECT id,exam_id,item_id,verified,paused FROM judge_versions WHERE exam_id IN (SELECT id FROM exams WHERE cancelled_at IS NULL) ORDER BY id DESC",
    )
    .fetch_all(&pool)
    .await?;
    Ok(json!({"items":out,"versions":versions,"ai_ready":ai::ready(),"windows":cfg!(windows)}))
}
// Derive the batch from actual snapshots so a random paper never queues
// questions the student did not draw. Reopening needs no in-memory run state.
async fn batch(State(pool): State<SqlitePool>, Path(exam): Path<i64>) -> Response {
    reply(async {
 let rows:Vec<String>=sqlx::query_scalar(concat!(include_str!("judge/candidates.sql"),r#"
 SELECT json_object('item',s.item_id,'attempt',a.id,'student',a.student_no,'name',a.name,'group',a.class_name,
 'grade',g.status,'total',g.total,'answered',coalesce(b.answered,0),'version',g.version,
 'job',j.id,'state',j.state,'reason',json_extract(j.details,'$[0].detail'),'reference',ref.state,
 'eligible',c.id IS NOT NULL,'advice',r.job IS NOT NULL)
 FROM snapshots s JOIN attempts a ON a.id=s.attempt_id
 JOIN exam_items i ON i.exam_id=a.exam_id AND i.item_id=s.item_id
 JOIN grades g ON g.attempt_id=a.id AND g.item_id=s.item_id
 LEFT JOIN answers b ON b.attempt_id=a.id AND b.item_id=s.item_id
 LEFT JOIN judge_latest j ON j.attempt=a.id AND j.item_id=s.item_id
 LEFT JOIN judge_latest ref ON ref.exam_id=a.exam_id AND ref.item_id=s.item_id AND ref.attempt IS NULL
 LEFT JOIN candidates c ON c.id=j.id
 LEFT JOIN ai_reviews r ON r.job=j.id
 WHERE a.exam_id=? AND json_extract(i.private_json,'$.coding.language') IN ('Python','Java','C','C++','Solidity')
 ORDER BY i.position,a.class_name,a.student_no,a.id"#)).bind(exam).fetch_all(&pool).await?;
 Ok(Value::Array(rows.iter().map(|s|serde_json::from_str(s)).collect::<serde_json::Result<Vec<_>>>()?))
 }.await)
}
async fn detail(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Response {
    reply(history(pool, id).await)
}
async fn history(pool: SqlitePool, id: i64) -> Result<Value> {
    let (exam, item, s): (i64, String, String) =
        sqlx::query_as("SELECT exam_id,item_id,config FROM judge_versions WHERE id=?")
            .bind(id)
            .fetch_one(&pool)
            .await?;
    let jobs:Vec<String>=sqlx::query_scalar(concat!(include_str!("judge/candidates.sql"),"SELECT json_object('id',j.id,'eligible',EXISTS(SELECT 1 FROM candidates c WHERE c.id=j.id),'ai',json((SELECT advice FROM ai_reviews r WHERE r.job=j.id)),'attempt',j.attempt,'group',a.class_name,'student',a.student_no,'name',a.name,'grade',(SELECT status FROM grades WHERE attempt_id=j.attempt AND item_id=(SELECT item_id FROM judge_versions WHERE id=j.version)),'round',j.round,'state',j.state,'details',json(j.details),'scores',json(j.scores),'created',j.created,'updated',j.updated,'digest',j.digest) FROM judge_jobs j LEFT JOIN attempts a ON a.id=j.attempt WHERE j.version=? ORDER BY j.id DESC")).bind(id).fetch_all(&pool).await?;
    let affected:Vec<(i64,String,bool)>=sqlx::query_as("SELECT a.id,a.class_name,coalesce(b.answered,0) FROM attempts a JOIN snapshots s ON s.attempt_id=a.id LEFT JOIN answers b ON b.attempt_id=a.id AND b.item_id=s.item_id WHERE a.exam_id=? AND s.item_id=? ORDER BY a.id").bind(exam).bind(item).fetch_all(&pool).await?;
    Ok(
        json!({"config":serde_json::from_str::<Value>(&s)?,"jobs":jobs.iter().map(|j|serde_json::from_str::<Value>(j)).collect::<std::result::Result<Vec<_>,_>>()?,"affected":affected}),
    )
}
async fn code(db: &mut SqliteConnection, exam: i64, item: &str) -> Result<Code> {
    let s:String=sqlx::query_scalar("SELECT json_extract(private_json,'$.coding') FROM judge_questions WHERE exam_id=? AND item_id=? AND exam_id IN (SELECT id FROM exams WHERE cancelled_at IS NULL)").bind(exam).bind(item).fetch_one(db).await?;
    Ok(serde_json::from_str(&s)?)
}
async fn create(
    State(pool): State<SqlitePool>,
    axum::Extension(Archive(archive)): axum::Extension<Archive>,
    Json(m): Json<Create>,
) -> Response {
    reply(
        async {
            let mut tx = pool.begin().await?;
            let q = code(&mut tx, m.exam, &m.item).await?;
            ensure!(archive == m.config.image.is_empty(), "环境类型不匹配");
            validate(&m.config, &q)?;
            let data = serde_json::to_string(&m.config)?;
            let version =
                sqlx::query("INSERT INTO judge_versions(exam_id,item_id,config) VALUES(?,?,?)")
                    .bind(m.exam)
                    .bind(m.item)
                    .bind(&data)
                    .execute(&mut *tx)
                    .await?
                    .last_insert_rowid();
            if archive {
                sqlx::query("INSERT INTO judge_jobs(version,digest) VALUES(?,?)")
                    .bind(version)
                    .bind(digest(data))
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(json!({"id":version}))
        }
        .await,
    )
}
pub(crate) fn source(q: &Code, value: &str) -> Result<Value> {
    match q.mode.as_str() {
        "多文件项目" => {
            let project: Value = serde_json::from_str(value)?;
            let files = project["files"].as_array().context("缺少项目文件")?;
            ensure!(files.len() == q.files.len(), "项目文件数错误");
            let mut sources = serde_json::Map::new();
            for (f, original) in files.iter().zip(&q.files) {
                ensure!(
                    f["path"] == original.path && crate::coding::safe_path(&original.path),
                    "项目文件不匹配"
                );
                if original.editable {
                    sources.insert(original.path.clone(), f["source"].clone());
                }
            }
            Ok(Value::Object(sources))
        }
        "程序补全" => {
            let blanks: Value = serde_json::from_str(value)?;
            let mut pieces = q.template.split("{{blank_");
            let mut text = pieces.next().unwrap_or_default().to_owned();
            for piece in pieces {
                let (id, rest) = piece.split_once("}}").context("补全模板错误")?;
                text.push_str(blanks[format!("blank_{id}")].as_str().unwrap_or_default());
                text.push_str(rest);
            }
            Ok(json!(text))
        }
        _ => Ok(json!(value)),
    }
}
async fn action(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    axum::Extension(Archive(archive)): axum::Extension<Archive>,
    Json(m): Json<Action>,
) -> Response {
    reply(operate(pool, id, m, archive).await)
}
// The token is local to this working copy. Recompute the binding from frozen
// data on both preview and import, never from identifiers supplied by the file.
async fn binding(db: &mut SqliteConnection, job: i64, config: &str) -> Result<Value> {
    let (exam,item,version,round,attempt,hash,question):(i64,String,i64,i64,Option<i64>,String,String)=
        sqlx::query_as("SELECT j.exam_id,j.item_id,j.version,j.round,j.attempt,j.digest,i.private_json
        FROM judge_latest j JOIN exam_items i ON i.exam_id=j.exam_id AND i.item_id=j.item_id
        JOIN exams e ON e.id=j.exam_id WHERE j.id=? AND e.status='ended' AND e.cancelled_at IS NULL")
        .bind(job).fetch_optional(&mut *db).await?.context("档案、题目或轮次已变化")?;
    if let Some(a) = attempt {
        let (answer, snapshot): (String, String) = sqlx::query_as(
            "SELECT s.value,s.digest FROM snapshots s
            JOIN attempts a ON a.id=s.attempt_id JOIN receipts r ON r.attempt_id=a.id
            JOIN grades g ON g.attempt_id=a.id AND g.item_id=s.item_id
            WHERE a.exam_id=? AND a.id=? AND s.item_id=?",
        )
        .bind(exam)
        .bind(a)
        .bind(&item)
        .fetch_optional(&mut *db)
        .await?
        .context("找不到本场交卷或评分项")?;
        ensure!(hash == snapshot && digest(answer) == hash, "交卷内容已变化");
    } else {
        ensure!(hash == digest(config), "参考任务与冻结用例不符");
    }
    let suite = digest(config);
    let frozen: Config = serde_json::from_str(config)?;
    let environment = if frozen.image.is_empty() {
        json!({"windows":frozen.environment})
    } else {
        json!({"image":frozen.image})
    };
    let target = digest(serde_json::to_vec(&(
        exam, item, version, round, attempt, hash, question,
    ))?);
    Ok(
        json!({"version":version,"round":round,"suite":suite,"target":target,"environment":environment}),
    )
}
async fn operate(pool: SqlitePool, id: i64, m: Action, archive: bool) -> Result<Value> {
    let mut tx = pool.begin().await?;
    let db = &mut *tx;
    let (exam, item, s, verified, paused): (i64, String, String, bool, bool) = sqlx::query_as(
        "SELECT exam_id,item_id,config,verified,paused FROM judge_versions WHERE id=?",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    let q = code(db, exam, &item).await?;
    let c: Config = serde_json::from_str(&s)?;
    validate(&c, &q)?;
    ensure!(
        archive || c.environment.is_empty(),
        "Windows 任务只能在改题机内管理"
    );
    let last: i64 =
        sqlx::query_scalar("SELECT max(id) FROM judge_versions WHERE exam_id=? AND item_id=?")
            .bind(exam)
            .bind(&item)
            .fetch_one(&mut *db)
            .await?;
    ensure!(last == id, "历史版本只读，请刷新");
    let mut response = json!({"ok":true});
    ensure!(
        !q.automated() || !matches!(m.op.as_str(), "dispatch" | "import" | "preview"),
        "题库测试仅支持本机隔离判题"
    );
    match m.op.as_str() {
        "pause" | "resume" => {
            sqlx::query("UPDATE judge_versions SET paused=? WHERE id=?")
                .bind(m.op == "pause")
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
        "queue" => {
            ensure!(verified, "请先通过参考验证");
            let n=sqlx::query("INSERT INTO judge_jobs(version,attempt,digest) SELECT ?,s.attempt_id,s.digest FROM snapshots s JOIN attempts a ON a.id=s.attempt_id JOIN answers b ON b.attempt_id=a.id AND b.item_id=s.item_id WHERE a.exam_id=? AND s.item_id=? AND b.answered=1 AND (?='' OR a.class_name=?) ON CONFLICT DO NOTHING")
 .bind(id).bind(exam).bind(&item).bind(&m.group).bind(&m.group).execute(&mut *db).await?.rows_affected();
            response = json!({"added":n});
        }
        "retry" | "rejudge" => {
            let (attempt, hash, round, state): (Option<i64>, String, i64, String) = sqlx::query_as(
                "SELECT attempt,digest,round,state FROM judge_latest WHERE version=? AND id=?",
            )
            .bind(id)
            .bind(m.job)
            .fetch_optional(&mut *db)
            .await?
            .context("仅支持最新一轮")?;
            ensure!(
                if m.op == "rejudge" {
                    attempt.is_some() && state == "已完成"
                } else {
                    matches!(state.as_str(), "待重试" | "已派发" | "验证失败")
                },
                "任务状态已改变"
            );
            if state == "已派发" {
                sqlx::query("UPDATE judge_jobs SET token=NULL,state='已撤回',updated=unixepoch() WHERE id=?").bind(m.job).execute(&mut *db).await?;
            }
            sqlx::query("INSERT INTO judge_jobs(version,attempt,digest,round) VALUES(?,?,?,?)")
                .bind(id)
                .bind(attempt)
                .bind(hash)
                .bind(round + 1)
                .execute(&mut *db)
                .await?;
        }
        "dispatch" => {
            ensure!(!paused, "当前队列已暂停");
            let rows: Vec<(i64,Option<i64>,String)>=sqlx::query_as("SELECT id,attempt,digest FROM judge_latest WHERE version=? AND state='排队中' ORDER BY id LIMIT 8").bind(id).fetch_all(&mut *db).await?;
            ensure!(!rows.is_empty(), "没有等待派发的任务");
            let mut tasks = vec![];
            let mut bytes = 0;
            for (job, attempt, hash) in rows {
                let src = if let Some(a) = attempt {
                    ensure!(verified, "未通过参考验证");
                    let raw: String = sqlx::query_scalar(
                        "SELECT value FROM snapshots WHERE attempt_id=? AND item_id=?",
                    )
                    .bind(a)
                    .bind(&item)
                    .fetch_one(&mut *db)
                    .await?;
                    ensure!(digest(&raw) == hash, "交卷摘要不匹配");
                    bytes += raw.len();
                    if bytes > 8 * 1024 * 1024 && !tasks.is_empty() {
                        break;
                    }
                    source(&q, &raw)?
                } else {
                    Value::Null
                };
                let mut key = token()?;
                let mut task = json!({"source":src});
                if archive {
                    let link = binding(db, job, &s).await?;
                    key.push('.');
                    key.push_str(&digest(serde_json::to_vec(&link)?));
                    task["binding"] = link;
                }
                task["token"] = json!(key);
                sqlx::query(
                    "UPDATE judge_jobs SET token=?,state='已派发',updated=unixepoch() WHERE id=?",
                )
                .bind(&key)
                .bind(job)
                .execute(&mut *db)
                .await?;
                tasks.push(task);
            }
            let files:Vec<_>=q.files.iter().map(|f|json!({"path":f.path,"editable":f.editable,"source":if f.editable{None}else{Some(&f.source)}})).collect();
            response = json!({"protocol":1,"image":c.image,"language":q.language,"seconds":c.seconds,"memory":c.memory,"files":files,"inputs":c.cases.iter().map(|x|&x.input).collect::<Vec<_>>(),"tasks":tasks});
            if archive {
                response["protocol"] = json!(2);
                if !c.environment.is_empty() {
                    response.as_object_mut().unwrap().remove("image");
                    response["environment"] = json!(c.environment);
                }
            }
        }
        "import" | "preview" => {
            ensure!(
                if archive {
                    m.protocol == Some(2)
                } else {
                    m.op == "import" && m.protocol.unwrap_or(1) == 1
                },
                "结果包协议不匹配"
            );
            ensure!(!m.rows.is_empty() && m.rows.len() <= 8, "请导入一个结果包");
            let mut imported = vec![];
            let mut preview = vec![];
            for row in m.rows {
                let (job,reference):(i64,bool)=sqlx::query_as("SELECT id,attempt IS NULL FROM judge_latest WHERE version=? AND token=? AND state='已派发'").bind(id).bind(&row.token).fetch_optional(&mut *db).await?.context("结果已导入、已撤回或不属于此版本")?;
                if archive {
                    let link = binding(db, job, &s).await?;
                    let seal = digest(serde_json::to_vec(&link)?);
                    ensure!(
                        row.binding.as_ref() == Some(&link)
                            && row
                                .token
                                .split_once('.')
                                .is_some_and(|(_, stored)| stored == seal),
                        "任务摘要、版本或轮次不匹配"
                    );
                } else {
                    ensure!(row.binding.is_none(), "不能混用结果包协议");
                }
                let result = evaluate(&c, &q, &row.results, reference)?;
                preview.push(json!({"job":job,"state":result.state,"scores":result.scores}));
                imported.push(job);
                if reference && result.state == "已完成" {
                    sqlx::query("UPDATE judge_versions SET verified=1 WHERE id=?")
                        .bind(id)
                        .execute(&mut *db)
                        .await?;
                }
                sqlx::query("UPDATE judge_jobs SET state=?,details=?,scores=?,token=NULL,updated=unixepoch() WHERE id=?").bind(result.state).bind(json!(result.details).to_string()).bind(result.scores.map(|x|json!(x).to_string())).bind(job).execute(&mut *db).await?;
            }
            if m.op == "preview" {
                tx.rollback().await?;
                return Ok(json!({"preview":preview}));
            }
            response = json!({"imported":imported});
        }
        _ => anyhow::bail!("未知操作"),
    }
    tx.commit().await?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_comparison() {
        assert_eq!(normalized("a\r\nb\n"), "a\nb");
        assert_ne!(normalized("a\n\n"), normalized("a"));
        assert_ne!(normalized("a "), normalized("a"));
    }
    #[test]
    fn scripted_contract_count_follows_frozen_rules() {
        for n in [1, 2, 7, 65, 101] {
            let rules: Vec<_> = (0..n).map(|i| format!("R{i}")).collect();
            let q = Code {
                language: "Solidity".into(),
                mode: "独立编程".into(),
                rubric: rules
                    .iter()
                    .map(|name| crate::coding::Criterion {
                        name: name.clone(),
                        points: 100,
                        guide: String::new(),
                        public: false,
                    })
                    .collect(),
                contract_test: Some(crate::coding::ContractTest {
                    target: "X".into(),
                    filename: "X.test.js".into(),
                    source: rules
                        .iter()
                        .map(|id| format!("it('{id}',()=>{{}});"))
                        .collect(),
                    rules: rules.clone(),
                }),
                ..Default::default()
            };
            let mut c = Config {
                image: String::new(),
                environment: "a".repeat(64),
                seconds: 20,
                memory: 768,
                cases: rules
                    .into_iter()
                    .enumerate()
                    .map(|(rule, input)| Case {
                        rule,
                        input,
                        expected: "PASS".into(),
                        points: 100,
                        public: false,
                    })
                    .collect(),
            };
            validate(&c, &q).unwrap();
            c.cases.pop();
            assert!(validate(&c, &q).is_err());
        }
    }
    #[test]
    fn project_feedback_never_grades_manual_work() {
        let mut q = Code {
            language: "Solidity".into(),
            mode: "多文件项目".into(),
            ..Default::default()
        };
        let mut c = Config {
            image: "c".repeat(64),
            environment: String::new(),
            memory: 512,
            seconds: 10,
            cases: vec![],
        };
        let mut results = vec![];
        for (i, p) in [200, 300, 300, 400, 400, 200, 200].into_iter().enumerate() {
            q.rubric.push(crate::coding::Criterion {
                name: format!("r{i}"),
                points: p,
                guide: String::new(),
                public: false,
            });
            if i < 6 {
                c.cases.push(Case {
                    rule: i,
                    points: p,
                    public: false,
                    input: format!("g{i}"),
                    expected: "PASS".into(),
                });
                results.push(Output {
                    status: "ok".into(),
                    output: Some("PASS".into()),
                    detail: String::new(),
                });
            }
        }
        validate(&c, &q).unwrap();
        for (permission, n) in [("PASS", 1800), ("FAIL", 1400)] {
            results[3].output = Some(permission.into());
            let scores = evaluate(&c, &q, &results, false).unwrap().scores.unwrap();
            assert_eq!(scores[6], None);
            assert_eq!(scores.iter().flatten().sum::<i64>(), n);
        }
        results[0].status = "system".into();
        let e = evaluate(&c, &q, &results, false).unwrap();
        assert_eq!(e.state, "待重试");
        assert!(e.scores.is_none());
    }
}
