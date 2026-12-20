//! Local rehearsal only. A file can repeat evidence but never supply a mark.
use super::*;
use rust_xlsxwriter::Workbook;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Review {
    accepted: bool,
    generation: u32,
    changes: Vec<Mark>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Mark {
    index: usize,
    cents: u32,
    reason: String,
    time: i64,
}
impl Review {
    pub(super) fn validate(&self, b: &Batch) -> Result<()> {
        package(b)?;
        ensure!(
            self.accepted || self.changes.is_empty(),
            "未导入的批次存在评分"
        );
        for m in &self.changes {
            ensure!(
                m.index < FIXTURES.len() && m.cents <= 500 && !m.reason.trim().is_empty(),
                "复核记录异常"
            );
        }
        Ok(())
    }
    fn score(&self, i: usize) -> Option<u32> {
        self.changes
            .iter()
            .rev()
            .find(|m| m.index == i)
            .map(|m| m.cents)
    }
}
fn normal(p: &Value) -> bool {
    p["isolated"] == true && p["status"] == "正常退出" && p["exit"] == 0
}
fn suggest(i: usize, e: &Value) -> Result<Option<u32>> {
    let cases = e["cases"].as_array().context("缺少运行记录")?;
    let build = &e["build"];
    if i == 3 {
        ensure!(
            cases.is_empty()
                && build["isolated"] == true
                && build["status"] == "非正常退出"
                && build["exit"].as_i64().is_some_and(|x| x != 0),
            "缺少编译错误证据"
        );
        return Ok(Some(0));
    }
    ensure!(
        normal(build) && (e["link"].is_null() || normal(&e["link"])),
        "编译或链接证据异常"
    );
    if i == 7 {
        ensure!(cases.is_empty(), "合约样例无运行用例");
        return Ok(None);
    }
    let weights: &[u32] = if i == 1 { &[500] } else { &[200, 300] };
    ensure!(cases.len() == weights.len(), "用例不完整");
    let mut score = 0;
    for (j, c) in cases.iter().enumerate() {
        let actual = c["actual"].as_str().context("缺少实际输出")?;
        let expected = ["5", "-5"][j];
        ensure!(c["expected"] == expected, "预期输出不匹配");
        let phase = &c["phase"];
        if i == 1 {
            ensure!(
                phase["isolated"] == true
                    && phase["status"] == "运行超时"
                    && c["status"] == "运行超时",
                "超时记录异常"
            );
            continue;
        }
        ensure!(normal(phase), "运行证据异常");
        let pass = crate::judge::normalized(actual) == expected;
        ensure!(
            c["status"] == if pass { "通过" } else { "输出错误" },
            "输出和结论冲突"
        );
        if pass {
            score += weights[j]
        }
    }
    Ok(Some(score))
}
fn package(b: &Batch) -> Result<Value> {
    ensure!(b.real && b.state == State::Done, "仅支持已完成的内置实测");
    let version = b.manifest.as_ref().context("缺少版本")?.id()?;
    let mut items = vec![];
    for a in &b.history {
        if !matches!(
            a.result.as_str(),
            "通过" | "编译通过" | "输出错误" | "运行超时" | "编译错误"
        ) {
            continue;
        }
        let e = a.evidence.as_ref().context("缺少执行证据")?;
        ensure!(
            a.index == items.len() && a.index < FIXTURES.len() && e["version"] == version,
            "任务或版本不一致"
        );
        suggest(a.index, e)?;
        items.push(
            json!({"index":a.index,"language":FIXTURES[a.index],"result":a.result,"evidence":e}),
        );
    }
    ensure!(items.len() == FIXTURES.len(), "缺少任务");
    Ok(
        json!({"schema":"examjudge-fixtures-v1","id":b.id,"version":version,"generation":b.review.as_ref().map_or(0,|r|r.generation),"items":items}),
    )
}
fn view(b: &Batch) -> Result<Value> {
    let pkg = package(b)?;
    let accepted = b.review.as_ref().is_some_and(|r| r.accepted);
    let mut rows = vec![];
    if accepted {
        for (i, item) in pkg["items"]
            .as_array()
            .context("缺少任务")?
            .iter()
            .enumerate()
        {
            rows.push(json!({"suggestion":suggest(i,&item["evidence"])?,"confirmed":b.review.as_ref().and_then(|r|r.score(i))}));
        }
    }
    Ok(json!({"package":pkg,"rows":rows,"changes":b.review.as_ref().map(|r|&r.changes)}))
}
pub(in crate::backup::studio) async fn read(
    axum::extract::State(h): axum::extract::State<Hub>,
) -> Response {
    response(lock(&h).and_then(|q| view(&q.batch)))
}
#[derive(Deserialize)]
#[serde(tag = "action", deny_unknown_fields)]
pub(in crate::backup::studio) enum Edit {
    Import {
        package: Value,
    },
    Withdraw {
        id: String,
        generation: u32,
    },
    Confirm {
        id: String,
        generation: u32,
        revision: usize,
        index: usize,
        cents: u32,
        reason: String,
    },
}
fn change_review(b: &mut Batch, cmd: Edit) -> Result<()> {
    let pkg = package(b)?;
    let r = b.review.get_or_insert_with(|| Review {
        accepted: false,
        generation: 0,
        changes: vec![],
    });
    match cmd {
        Edit::Import { package } => {
            ensure!(
                package == pkg,
                "结果包与本批原始记录不一致，或已撤回。未写入任何分数"
            );
            r.accepted = true;
        }
        Edit::Withdraw { id, generation } => {
            ensure!(
                id == b.id && generation == r.generation && r.accepted && r.changes.is_empty(),
                "批次已变化或已有确认分，不能撤回"
            );
            r.accepted = false;
            r.generation = r.generation.checked_add(1).context("撤回次数超限")?;
        }
        Edit::Confirm {
            id,
            generation,
            revision,
            index,
            cents,
            reason,
        } => {
            ensure!(
                id == b.id
                    && generation == r.generation
                    && r.accepted
                    && revision == r.changes.len(),
                "复核记录已变化，请刷新"
            );
            ensure!(
                index < FIXTURES.len() && cents <= 500,
                "分数须在 0 至 5 分之间"
            );
            let reason = reason.trim();
            ensure!(
                !reason.is_empty() && reason.chars().count() <= 200,
                "请填写 1 至 200 字复核说明"
            );
            ensure!(r.score(index) != Some(cents), "分数未变化");
            r.changes.push(Mark {
                index,
                cents,
                reason: reason.into(),
                time: now(),
            });
        }
    }
    Ok(())
}
pub(in crate::backup::studio) async fn edit(
    axum::extract::State(h): axum::extract::State<Hub>,
    Json(cmd): Json<Edit>,
) -> Response {
    response(
        tokio::task::spawn_blocking(move || {
            let mut q = lock(&h)?;
            let mut b = q.batch.clone();
            change_review(&mut b, cmd)?;
            let v = view(&b)?;
            q.commit(&h.base, b)?;
            Ok(v)
        })
        .await
        .unwrap_or_else(|e| Err(e.into())),
    )
}
fn sheet(b: &Batch, id: &str) -> Result<Vec<u8>> {
    let v = view(b)?;
    ensure!(
        id == b.id && !v["rows"].as_array().context("无数据")?.is_empty(),
        "请先核验本批结果"
    );
    let mut book = Workbook::new();
    let ws = book.add_worksheet();
    ws.set_name("内置演练分数")?;
    ws.write_row(
        0,
        0,
        [
            "样例",
            "语言",
            "执行结果",
            "建议分",
            "教师确认分",
            "状态",
            "批次",
            "版本",
        ],
    )?;
    for (i, row) in v["rows"].as_array().context("无数据")?.iter().enumerate() {
        let n = i as u32 + 1;
        let item = &v["package"]["items"][i];
        ws.write_number(n, 0, n)?
            .write_string(n, 1, FIXTURES[i])?
            .write_string(n, 2, item["result"].as_str().context("无结论")?)?;
        for (col, key) in [(3, "suggestion"), (4, "confirmed")] {
            if let Some(c) = row[key].as_u64() {
                ws.write_number(n, col, c as f64 / 100.)?;
            }
        }
        ws.write_string(
            n,
            5,
            if row["confirmed"].is_null() {
                "待阅"
            } else {
                "已确认"
            },
        )?
        .write_string(n, 6, id)?
        .write_string(n, 7, v["package"]["version"].as_str().context("无版本")?)?;
    }
    ws.autofit();
    Ok(book.save_to_buffer()?)
}
pub(in crate::backup::studio) async fn export(
    axum::extract::State(h): axum::extract::State<Hub>,
    Param(id): Param<String>,
) -> Response {
    match lock(&h)
        .map(|q| q.batch.clone())
        .and_then(|b| sheet(&b, &id))
    {
        Ok(bytes) => (
            [
                (
                    "content-type",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
                (
                    "content-disposition",
                    "attachment; filename=fixture-review.xlsx",
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => response(Err(e)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_credit_requires_complete_evidence() -> Result<()> {
        let p = json!({"isolated":true,"status":"正常退出","exit":0});
        let mut e = json!({"build":p,"cases":[{"actual":"4","expected":"5","phase":p,"status":"输出错误"},{"actual":"-5\r\n","expected":"-5","phase":p,"status":"通过"}]});
        assert_eq!(suggest(0, &e)?, Some(300));
        e["cases"][0]["actual"] = Value::Null;
        assert!(suggest(0, &e).is_err());
        Ok(())
    }
}
