//! Each request handles one queued job. SQLite remains unlocked while the sandbox runs.
use super::*;
use crate::backup::studio::{
    ENGINE_LOCK,
    engine::{chain, hardhat, local as engine},
};

enum Program {
    Submission(String),
    Ordinary(engine::Trusted),
    Contract(chain::Program),
    Script(String),
}
fn select(q: &Code, text: &str) -> Result<Option<Program>> {
    if !q.test_cases.is_empty() {
        Ok(Some(Program::Submission(text.to_owned())))
    } else if q.language == "Solidity" && q.contract_test.is_some() {
        Ok(Some(Program::Script(text.to_owned())))
    } else if q.language == "Solidity" {
        Ok(chain::select(q, text)?.map(Program::Contract))
    } else {
        Ok(engine::select(&q.language, text)?.map(Program::Ordinary))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Step {
    job: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Detect {
    version: Option<i64>,
}
pub(super) async fn detect(
    State(pool): State<SqlitePool>,
    Path(name): Path<String>,
    Json(req): Json<Detect>,
) -> Response {
    if let Some(id) = req.version {
        let check=async{
            let (answer,coding):(String,String)=sqlx::query_as("SELECT json_extract(i.private_json,'$.answer'),json_extract(i.private_json,'$.coding')
                FROM judge_versions v JOIN exam_items i ON i.exam_id=v.exam_id AND i.item_id=v.item_id
                WHERE v.id=? AND json_extract(i.private_json,'$.coding.language')=? AND v.paused=0
                AND v.id=(SELECT max(id) FROM judge_versions WHERE exam_id=v.exam_id AND item_id=v.item_id)")
                .bind(id).bind(&name).fetch_optional(&pool).await?.context("用例版本已变化或暂停，请刷新")?;
            ensure!(select(&serde_json::from_str(&coding)?,&answer)?.is_some(),"参考答案未匹配可信样例，未更改用例版本。请转人工阅卷。");
            Ok::<_,anyhow::Error>(())
        }.await;
        if let Err(e) = check {
            return reply(Err(e));
        }
    }
    reply(
        tokio::task::spawn_blocking(move || {
            let _permit = ENGINE_LOCK.try_lock().context("执行引擎正在使用")?;
            Ok(json!({"environment":engine::environment(&name)?}))
        })
        .await
        .unwrap_or_else(|e| Err(e.into())),
    )
}
pub(super) async fn step(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(req): Json<Step>,
) -> Response {
    // Finish the current item and its cleanup even if the browser disconnects.
    reply(
        tokio::spawn(process(pool, id, req.job))
            .await
            .unwrap_or_else(|e| Err(e.into())),
    )
}
fn metrics(o: &Value) -> Value {
    json!({"ms":o["elapsed_ms"],"exit":o["exit"],"isolated":o["isolated"],"processes":o["processes"],
        "memory":o["peak_bytes"],"disk":o["peak_disk_bytes"],"bytes":o["stdout_bytes"],"status":o["status"]})
}
fn assess(c: &Config, q: &Code, reference: bool, v: &Value) -> Result<Evaluation> {
    let compile = v["build"]["status"] != "正常退出";
    let mut rows = vec![];
    for i in 0..c.cases.len() {
        let out = if compile {
            &v["build"]
        } else {
            &v["cases"][i]["out"]
        };
        ensure!(out["isolated"] == true, "执行隔离未确认");
        let status = match out["status"].as_str() {
            Some("正常退出") if out["exit"] == 0 => "ok",
            Some("运行超时") => "timeout",
            Some("输出超限") => "limit",
            Some("非正常退出" | "编译错误") if compile => "compile",
            Some("非正常退出") => "runtime",
            _ => anyhow::bail!("无法确认执行状态"),
        };
        let output = if status == "ok" {
            Some(out["stdout"].as_str().context("缺少输出")?.to_owned())
        } else {
            None
        };
        let detail = if q.language == "Solidity" {
            if compile {
                v["diagnostic"].as_str().context("缺少合约诊断")?
            } else {
                v["cases"][i]["detail"].as_str().context("缺少断言说明")?
            }
        } else if compile {
            "语法错误"
        } else if output.as_deref() == Some("") {
            "无输出"
        } else {
            ""
        };
        rows.push(Output {
            status: status.into(),
            output,
            detail: detail.into(),
        });
    }
    let mut result = evaluate(c, q, &rows, reference)?;
    for (i, d) in result.details.iter_mut().enumerate() {
        d["local"] = json!(true);
        if i == 0 {
            d["build"] = metrics(&v["build"]);
            if !v["link"].is_null() {
                d["link"] = metrics(&v["link"]);
            }
        }
        if !compile {
            d["run"] = metrics(&v["cases"][i]["out"]);
        }
    }
    Ok(result)
}
async fn process(pool: SqlitePool, id: i64, job: i64) -> Result<Value> {
    let _permit = ENGINE_LOCK
        .clone()
        .try_lock_owned()
        .context("执行引擎正在使用，请稍后再试")?;
    let mut tx = pool.begin().await?;
    let (exam,item,config,attempt,verified):(i64,String,String,Option<i64>,bool)=sqlx::query_as(
        "SELECT j.exam_id,j.item_id,v.config,j.attempt,v.verified FROM judge_latest j
        JOIN judge_versions v ON v.id=j.version WHERE j.id=? AND j.version=? AND j.state='排队中' AND v.paused=0")
        .bind(job).bind(id).fetch_optional(&mut *tx).await?.context("任务已变化或队列已暂停，请刷新")?;
    let q = code(&mut tx, exam, &item).await?;
    let c: Config = serde_json::from_str(&config)?;
    validate(&c, &q)?;
    ensure!(!c.environment.is_empty(), "请新建 Windows 用例版本");
    let link = binding(&mut tx, job, &config).await?;
    let text = if let Some(a) = attempt {
        let local:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM judge_latest WHERE version=? AND attempt IS NULL AND state='已完成' AND json_extract(details,'$[0].local')=1)")
            .bind(id).fetch_one(&mut *tx).await?;
        ensure!(
            verified && local,
            "请先在同版本完成本机参考验证，外部结果不能替代本机验证"
        );
        let raw: String =
            sqlx::query_scalar("SELECT value FROM snapshots WHERE attempt_id=? AND item_id=?")
                .bind(a)
                .bind(&item)
                .fetch_one(&mut *tx)
                .await?;
        match source(&q, &raw)? {
            Value::String(s) => s,
            project if q.language == "Solidity" => serde_json::to_string(&project)?,
            _ => anyhow::bail!("不支持的题目类型"),
        }
    } else {
        sqlx::query_scalar::<_,Option<String>>("SELECT json_extract(private_json,'$.answer') FROM exam_items WHERE exam_id=? AND item_id=?")
            .bind(exam).bind(&item).fetch_one(&mut *tx).await?.context("缺少参考实现")?
    };
    tx.rollback().await?;
    let Some(program) = select(&q, &text)? else {
        ensure!(
            attempt.is_some(),
            "参考答案不在可信联调样例中，请使用合成考试包或转人工阅卷"
        );
        // Leave it queued for a future trusted executor or external dispatch.
        sqlx::query("UPDATE judge_jobs SET details=?,updated=unixepoch() WHERE id=? AND state='排队中' AND details='[]'")
          .bind(json!([{"status":"本机跳过","detail":"未匹配可信样例，请人工核对","skipped":true}]).to_string())
          .bind(job).execute(&pool).await?;
        return Ok(json!({"skipped":true,"job":job}));
    };
    let lang = q.language.clone();
    let expected = c.environment.clone();
    let (seconds, memory) = (c.seconds, c.memory);
    let inputs = c.cases.iter().map(|x| x.input.clone()).collect::<Vec<_>>();
    let frozen = q.clone();
    let output = tokio::task::spawn_blocking(move || -> Result<Value> {
        ensure!(
            engine::environment(&lang)? == expected,
            "执行环境与冻结版本不一致"
        );
        let result = match program {
            Program::Submission(text) => {
                engine::submission(&lang, &text, &inputs, seconds, memory)?
            }
            Program::Ordinary(p) => engine::run(p, &inputs, seconds, memory)?,
            Program::Contract(p) => chain::run(p, &inputs, seconds, memory)?,
            Program::Script(text) => hardhat::run(&frozen, &text, seconds, memory)?,
        };
        ensure!(
            engine::environment(&lang)? == expected,
            "运行期间环境版本发生变化"
        );
        Ok(result)
    })
    .await?;
    let reference = attempt.is_none();
    let result = output.and_then(|v| assess(&c, &q, reference, &v));
    let (evaluation, error) = match result {
        Ok(v) => (v, None),
        Err(e) => {
            let reason = if e.to_string().contains("版本") {
                "运行环境版本变化，请重新核对"
            } else if e.to_string().contains("合约执行超时") {
                "合约编译或测试超时，请检查循环和耗时操作"
            } else if e.to_string().contains("合约输出超限") {
                "合约编译或测试输出超出限制"
            } else if e.to_string().contains("测试脚本异常") {
                "测试脚本未正常完成，请核对依赖、评分项编号和合约接口"
            } else {
                "执行受阻，请检查隔离、工具链、磁盘及临时目录清理状态"
            };
            (
                Evaluation {
                    state: "待重试",
                    scores: None,
                    details: vec![json!({"status":"环境异常","detail":reason,"local":true})],
                },
                Some(reason),
            )
        }
    };
    let mut tx = pool.begin().await?;
    let current: String = sqlx::query_scalar("SELECT config FROM judge_versions WHERE id=?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    ensure!(
        binding(&mut tx, job, &current).await? == link,
        "任务在执行时已变化，未写入判题结果"
    );
    let n = sqlx::query(
        "UPDATE judge_jobs SET state=?,details=?,scores=?,updated=unixepoch()
        WHERE id=? AND version=? AND state='排队中' AND token IS NULL",
    )
    .bind(evaluation.state)
    .bind(json!(evaluation.details).to_string())
    .bind(evaluation.scores.as_ref().map(|x| json!(x).to_string()))
    .bind(job)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    ensure!(n == 1, "任务已被其他窗口处理，请刷新");
    // Only the first complete local result may initialize an untouched grade.
    // Rejudges, teacher changes, drafts and historical marks remain intact.
    if q.automated()
        && let (Some(a), Some(scores)) = (attempt, &evaluation.scores)
    {
        let total = scores
            .iter()
            .copied()
            .sum::<Option<i64>>()
            .context("脚本评分不完整")?;
        let encoded = json!(scores).to_string();
        let written=sqlx::query("UPDATE grades SET status='已确认',scores=?,total=?,version=version+1
            WHERE attempt_id=? AND item_id=? AND version=0 AND status='待阅' AND total IS NULL
            AND comment='' AND notes='[]' AND NOT EXISTS(SELECT 1 FROM json_each(grades.scores) WHERE value IS NOT NULL)")
            .bind(&encoded).bind(total).bind(a).bind(&item).execute(&mut *tx).await?;
        if written.rows_affected() == 1 {
            sqlx::query("INSERT INTO audit_log(exam_id,attempt_id,item_id,action,details) VALUES(?,?,?,?,?)")
                .bind(exam).bind(a).bind(&item).bind(if q.contract_test.is_some(){"Hardhat 判分"}else{"输入输出判分"}).bind(json!({"version":id,"job":job,"scores":scores,"total":total}).to_string())
                .execute(&mut *tx).await?;
        }
    }
    if reference && evaluation.state == "已完成" {
        sqlx::query("UPDATE judge_versions SET verified=1 WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(json!({"job":job,"state":evaluation.state,"error":error}))
}
