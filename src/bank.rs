use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook, XlsxError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::{collections::HashSet, io::Cursor};

pub fn routes(pool: SqlitePool) -> Router {
    Router::new()
        .route("/admin/api/library", get(library))
        .route("/admin/api/templates/{kind}", get(template))
        .route("/admin/api/imports/preview/{kind}", post(preview))
        .route("/admin/api/imports/confirm/{kind}", post(confirm))
        .route("/admin/api/questions", post(question))
        .route("/admin/api/papers", post(paper))
        .route("/admin/api/papers/{id}", get(paper_detail))
        .route("/admin/api/exams", post(create))
        .route("/admin/api/exams/{id}/edit", post(edit_plan))
        .route("/admin/api/exams/{id}/cancel", post(cancel))
        .route("/admin/api/exams/{id}/restore", post(restore))
        .route("/admin/api/exams/{id}/order", post(reorder))
        .route("/admin/api/exams/{id}/publish", post(publish))
        .route("/admin/api/exams/{id}/start", post(start))
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024))
        .with_state(pool)
}

#[derive(Debug)]
struct Error(String);
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}
impl From<sqlx::Error> for Error {
    fn from(_: sqlx::Error) -> Self {
        Self("数据库写入或读取失败，请刷新后检查记录".into())
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"message":self.0,"code":"invalid"})),
        )
            .into_response()
    }
}
type Result<T> = std::result::Result<T, Error>;
type Reply = Result<Json<Value>>;
fn encode<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string(v).map_err(|_| "保存格式错误".into())
}
fn decode<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|_| "记录格式错误".into())
}
fn label(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 64
        && !s.chars().any(char::is_control)
}

const QUESTIONS: [&str; 18] = [
    "题号",
    "课程",
    "题型",
    "题干",
    "选项A",
    "选项B",
    "选项C",
    "选项D",
    "参考答案",
    "分值",
    "解析",
    "代码形式",
    "语言",
    "版本说明",
    "初始代码",
    "输入说明",
    "输出说明",
    "公开样例",
];
const RUBRIC: [&str; 6] = ["题号", "评分项编号", "名称", "满分", "给分说明", "来源"];
const FILES: [&str; 5] = ["题号", "相对路径", "权限", "初始源码", "默认打开"];
const TESTS: [&str; 6] = [
    "题号",
    "目标合约",
    "编译器版本",
    "测试文件名",
    "评分项编号",
    "测试代码",
];
const CASES: [&str; 5] = ["题号", "评分项编号", "输入", "预期输出", "分值"];
const EXTRAS: [(&str, &[&str]); 5] = [
    ("评分项", &RUBRIC),
    ("项目文件", &FILES),
    ("合约测试", &TESTS),
    ("测试用例", &CASES),
    ("公开用例", &["题号", "输入", "预期输出"]),
];
const ROSTER: [&str; 3] = ["班级", "学号", "姓名"];
fn headers(kind: &str) -> Result<&'static [&'static str]> {
    match kind {
        "questions" => Ok(&QUESTIONS),
        "roster" => Ok(&ROSTER),
        _ => Err("未知模板".into()),
    }
}
fn workbook(cols: &[&str], kind: &str) -> std::result::Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    let heading = Format::new()
        .set_bold()
        .set_font_color(0xffffff)
        .set_background_color(0x126657);
    let text = Format::new().set_num_format("@");
    sheet.set_freeze_panes(1, 0)?.set_row_height(0, 25)?;
    for (i, name) in cols.iter().enumerate() {
        let col = i as u16;
        sheet.set_column_width(col, if *name == "题干" { 46 } else { 18 })?;
        if *name != "分值" {
            sheet.set_column_format(col, &text)?;
        }
        sheet.write_string_with_format(0, col, *name, &heading)?;
    }
    if cols.len() == 18 {
        sheet.set_name("试题")?;
        for (title, headers) in EXTRAS {
            if (kind == "programs" && matches!(title, "项目文件" | "合约测试"))
                || (kind == "solidity" && matches!(title, "测试用例" | "公开用例"))
            {
                continue;
            }
            let tab = book.add_worksheet();
            tab.set_name(title)?
                .set_freeze_panes(1, 0)?
                .set_row_height(0, 25)?;
            for (i, h) in headers.iter().enumerate() {
                if matches!(title, "测试用例" | "公开用例" | "合约测试") && *h != "分值"
                {
                    tab.set_column_format(i as u16, &text)?;
                }
                tab.set_column_width(
                    i as u16,
                    if matches!(*h, "输入" | "预期输出" | "测试代码") {
                        42
                    } else {
                        24
                    },
                )?
                .write_string_with_format(0, i as u16, *h, &heading)?;
            }
        }
    }
    book.save_to_buffer()
}
async fn template(Path(kind): Path<String>) -> Result<Response> {
    let cols = if matches!(kind.as_str(), "programs" | "solidity") {
        &QUESTIONS[..]
    } else {
        headers(&kind)?
    };
    let data = workbook(cols, &kind).map_err(|_| "模板生成失败")?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename={kind}.xlsx"),
            ),
        ],
        data,
    )
        .into_response())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Question {
    #[serde(default)]
    coding: Option<crate::coding::Code>,
    code: String,
    course: String,
    kind: String,
    prompt: String,
    options: [String; 4],
    answer: String,
    points: i64,
    analysis: String,
}
fn cents(s: &str) -> Result<i64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || frac.len() > 2
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|x| x.is_ascii_digit())
    {
        return Err("分值须为正数，最多两位小数".into());
    }
    let n = format!("{whole}{frac:0<2}").parse::<i64>().unwrap_or(0);
    if !(1..=100_000_000).contains(&n) {
        return Err("分值须大于 0 且不超过 100 万".into());
    }
    Ok(n)
}
fn parse(row: &[String]) -> Result<Question> {
    if !matches!(row.len(), 11 | 18)
        || !label(&row[0])
        || !label(&row[1])
        || row[3].trim().is_empty()
    {
        return Err("请填写题号、课程和题干".into());
    }
    let mut q = Question {
        coding: None,
        code: row[0].clone(),
        course: row[1].clone(),
        kind: row[2].clone(),
        prompt: row[3].clone(),
        options: std::array::from_fn(|i| row[4 + i].clone()),
        answer: row[8].clone(),
        points: cents(&row[9])?,
        analysis: row[10].clone(),
    };
    match q.kind.as_str() {
        "单选" | "多选" => {
            if q.options.iter().any(|s| s.trim().is_empty())
                || q.options.iter().collect::<HashSet<_>>().len() != 4
            {
                return Err("选择题需要四个非空且不同的选项".into());
            }
            let answer = q.answer.replace('，', ",").to_uppercase();
            let mut parts = answer.split(',').map(str::trim).collect::<Vec<_>>();
            parts.sort_unstable();
            if parts.iter().any(|x| !matches!(*x, "A" | "B" | "C" | "D"))
                || parts.windows(2).any(|p| p[0] == p[1])
                || (q.kind == "单选" && parts.len() != 1)
                || (q.kind == "多选" && parts.len() < 2)
            {
                return Err("参考答案无效，单选如 A，多选如 A,C".into());
            }
            q.answer = parts.join(",");
        }
        "判断" => {
            if !matches!(q.answer.as_str(), "对" | "错") {
                return Err("判断题参考答案须为对或错".into());
            }
        }
        "填空" | "简答" | "编程" => (),
        _ => return Err("未知题型，仅支持单选、多选、判断、填空、简答、编程".into()),
    }
    Ok(q)
}
#[derive(Deserialize, Serialize)]
struct Record {
    line: usize,
    cells: Vec<String>,
    #[serde(default)]
    coding: Option<crate::coding::Code>,
}
fn read_sheet(kind: &str, body: Bytes) -> Result<(Vec<Record>, Vec<String>)> {
    let cols = headers(kind)?;
    let mut file = Xlsx::new(Cursor::new(body)).map_err(|_| "请上传未加密的 XLSX 文件")?;
    let first = file.sheet_names().into_iter().next().ok_or("缺少工作表")?;
    let mut reader = file
        .worksheet_cells_reader(&first)
        .map_err(|_| "工作表读取失败")?;
    let mut lines = std::collections::BTreeMap::new();
    let mut bytes = 0;
    while let Some(cell) = reader.next_cell().map_err(|_| "工作表读取失败")? {
        let (i, j) = cell.get_position();
        let value = Data::from(cell.get_value().clone());
        if value == Data::Empty {
            continue;
        }
        if i > 2000 || j as usize >= cols.len() {
            return Err(Error(format!(
                "第 {} 行超出模板范围，最多 2000 行数据",
                i + 1
            )));
        }
        bytes += value.to_string().len();
        if bytes > 4_000_000 {
            return Err("数据过大，请分批导入".into());
        }
        lines
            .entry(i)
            .or_insert_with(|| vec![Data::Empty; cols.len()])[j as usize] = value;
    }
    let header = lines.remove(&0).ok_or("缺少表头")?;
    let legacy = kind == "questions" && header[11..].iter().all(|c| c == &Data::Empty);
    let size = if legacy { 11 } else { cols.len() };
    if !header[..size]
        .iter()
        .map(|x| x.to_string())
        .eq(cols[..size].iter().copied())
    {
        return Err("列名或顺序错误，请使用下载的模板".into());
    }
    let mut rows = vec![];
    let mut errors = vec![];
    for (i, r) in lines {
        let line = i as usize + 1;
        let cells: Vec<String> = r
            .iter()
            .enumerate()
            .map(|(col, v)| {
                let raw = v.to_string();
                if kind == "questions"
                    && (matches!(col, 3 | 10 | 14..=17)
                        || (col == 8 && r[2].to_string().trim() == "编程"))
                {
                    raw
                } else {
                    raw.trim().to_owned()
                }
            })
            .collect();
        if cells.iter().all(String::is_empty) {
            continue;
        }
        if kind == "roster" && !matches!(r[1], Data::String(_)) {
            errors.push(format!(
                "第 {line} 行：请用文本格式重新输入学号，保留前导零"
            ))
        }
        if r.iter().any(|x| matches!(x, Data::Error(_))) {
            errors.push(format!("第 {line} 行：存在 Excel 错误值"))
        }
        let coding = if kind == "questions" && cells[2] == "编程" && !cells[11].is_empty() {
            Some(crate::coding::Code {
                mode: cells[11].clone(),
                language: cells[12].clone(),
                version: cells[13].clone(),
                template: cells[14].clone(),
                input: cells[15].clone(),
                output: cells[16].clone(),
                example: cells[17].clone(),
                ..Default::default()
            })
        } else {
            None
        };
        rows.push(Record {
            line,
            cells,
            coding,
        });
    }
    if kind == "questions" {
        drop(reader);
        read_extras(&mut file, &mut rows, &mut errors)?;
    }
    if encode(&rows)?.len() > 4_000_000 {
        return Err("数据过大，请分批导入".into());
    }
    Ok((rows, errors))
}
async fn validate(db: &mut SqliteConnection, kind: &str, rows: &[Record]) -> Result<Vec<String>> {
    let cols = headers(kind)?;
    if rows.is_empty() || rows.len() > 2000 {
        return Err("每次导入 1 至 2000 行".into());
    }
    let mut seen: HashSet<String> = if kind == "questions" {
        sqlx::query_scalar("SELECT code FROM questions")
            .fetch_all(db)
            .await?
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    let mut errors = vec![];
    for r in rows {
        let row = &r.cells;
        if row.len() != cols.len() {
            return Err("列数错误".into());
        }
        let key = if kind == "questions" { 0 } else { 1 };
        if !seen.insert(row[key].clone()) {
            errors.push(format!("第 {} 行：{}重复", r.line, cols[key]))
        }
        if kind == "questions" {
            if let Err(e) = parse(row) {
                errors.push(format!("第 {} 行：{}", r.line, e.0))
            }
            if r.coding
                .as_ref()
                .is_some_and(|c| c.language == "Solidity" && c.contract_test.is_none())
            {
                errors.push(format!(
                    "第 {} 行：Solidity 编程题须在「合约测试」填写正式 JS/TS 测试代码",
                    r.line
                ));
            }
            if let Some(c) = &r.coding
                && let Err(e) = c.check(0, false)
            {
                errors.push(format!("第 {} 行：{}", r.line, e))
            }
        } else if !row.iter().all(|s| label(s) && s.chars().count() <= 32) {
            errors.push(format!(
                "第 {} 行：班级、学号、姓名应为 1 至 32 个字符",
                r.line
            ))
        }
    }
    Ok(errors)
}

async fn upload(kind: String, body: Bytes) -> Result<(Vec<Record>, Vec<String>)> {
    tokio::task::spawn_blocking(move || read_sheet(&kind, body))
        .await
        .map_err(|_| "文件无法解析")?
}
async fn preview(State(pool): State<SqlitePool>, Path(kind): Path<String>, body: Bytes) -> Reply {
    let (rows, mut errors) = upload(kind.clone(), body).await?;
    let mut db = pool.acquire().await?;
    errors.extend(validate(&mut db, &kind, &rows).await?);
    Ok(Json(
        json!({"columns":headers(&kind)?,"rows":rows,"errors":errors}),
    ))
}
async fn confirm(State(pool): State<SqlitePool>, Path(kind): Path<String>, body: Bytes) -> Reply {
    let (rows, mut errors) = upload(kind.clone(), body).await?;
    let mut tx = pool.begin().await?;
    errors.extend(validate(&mut tx, &kind, &rows).await?);
    if !errors.is_empty() {
        return Err(Error(errors.join("；")));
    }
    if kind == "questions" {
        for row in &rows {
            let mut q = parse(&row.cells)?;
            q.coding = row.coding.clone();
            sqlx::query("INSERT INTO questions(code,content) VALUES (?,?)")
                .bind(&q.code)
                .bind(encode(&q)?)
                .execute(&mut *tx)
                .await?;
        }
    } else {
        let name = format!("{} 等 · {} 人", rows[0].cells[0], rows.len());
        sqlx::query("INSERT INTO rosters(name,entries) VALUES (?,?)")
            .bind(name)
            .bind(encode(&rows)?)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"count":rows.len()})))
}

#[derive(Deserialize)]
struct Edit {
    #[serde(default)]
    revision: i64,
    coding: Option<crate::coding::Code>,
    cells: Vec<String>,
    update: bool,
    enabled: bool,
}
async fn question(State(pool): State<SqlitePool>, Json(edit): Json<Edit>) -> Reply {
    let mut q = parse(&edit.cells)?;
    if q.kind == "编程" {
        if let Some(c) = &edit.coding {
            c.check(q.points, false)?
        }
        q.coding = edit.coding;
    }
    let sql = if edit.update {
        "UPDATE questions SET content=?,enabled=?,revision=revision+1 WHERE code=? AND revision=?"
    } else {
        "INSERT OR IGNORE INTO questions(content,enabled,code) VALUES(?,?,?)"
    };
    let mut query = sqlx::query(sql)
        .bind(encode(&q)?)
        .bind(edit.enabled)
        .bind(q.code);
    if edit.update {
        query = query.bind(edit.revision);
    }
    let n = query.execute(&pool).await?;
    if n.rows_affected() != 1 {
        return Err("题号重复、题目不存在或已被修改，请刷新后核对".into());
    }
    Ok(Json(json!({"ok":true})))
}
#[derive(FromRow, Serialize)]
struct Summary {
    randomized: bool,
    count: i64,
    uses: i64,
    id: i64,
    title: String,
    total_cents: i64,
}
#[derive(FromRow, Serialize)]
struct List {
    id: i64,
    name: String,
}
#[derive(FromRow, Serialize)]
struct Exam {
    revision: i64,
    cancelled_at: Option<i64>,
    configured: bool,
    id: i64,
    title: String,
    status: String,
    minutes: i64,
    classes: String,
    ends_at: Option<i64>,
    roster_id: Option<i64>,
    paper_id: i64,
}
async fn library(State(pool): State<SqlitePool>) -> Reply {
    let mut bank = vec![];
    for (content, enabled, revision) in sqlx::query_as::<_, (String, bool, i64)>(
        "SELECT content,enabled,revision FROM questions ORDER BY rowid DESC",
    )
    .fetch_all(&pool)
    .await?
    {
        let q: Question = decode(&content)?;
        bank.push(json!({"q":q,"enabled":enabled,"revision":revision}));
    }
    let papers: Vec<Summary> =
        sqlx::query_as("SELECT id,title,total_cents,(SELECT size FROM paper_sizes WHERE id=papers.id) AS count, rules IS NOT NULL AS randomized, (SELECT count(*) FROM exams WHERE paper_id=papers.id AND cancelled_at IS NULL) AS uses FROM papers ORDER BY id DESC")
            .fetch_all(&pool)
            .await?;
    let lists: Vec<List> = sqlx::query_as("SELECT id,name FROM rosters ORDER BY id DESC")
        .fetch_all(&pool)
        .await?;
    let exams:Vec<Exam>=sqlx::query_as("SELECT id,title,plan_revision AS revision,cancelled_at,EXISTS(SELECT 1 FROM judge_versions WHERE exam_id=exams.id) AS configured,CASE WHEN cancelled_at IS NOT NULL THEN 'cancelled' WHEN ends_at<=unixepoch() THEN 'ended' ELSE status END status,minutes,classes,ends_at,roster_id,paper_id FROM exams WHERE paper_id IS NOT NULL ORDER BY id DESC").fetch_all(&pool).await?;
    Ok(Json(
        json!({"bank":bank,"papers":papers,"lists":lists,"exams":exams}),
    ))
}

async fn snapshot(db: &mut SqliteConnection, id: i64) -> Result<Vec<Question>> {
    let raw: String = sqlx::query_scalar("SELECT questions FROM papers WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or("试卷不存在")?;
    decode(&raw)
}
async fn paper_detail(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Reply {
    let mut db = pool.acquire().await?;
    let rules: Option<String> = sqlx::query_scalar("SELECT rules FROM papers WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .flatten();
    Ok(Json(
        json!({"items":snapshot(&mut db,id).await?,"rules":rules.as_deref().map(decode::<Vec<Rule>>).transpose()?}),
    ))
}

#[derive(Deserialize)]
struct Selection {
    rules: Option<Vec<Rule>>,
    source_id: Option<i64>,
    title: String,
    items: Vec<Question>,
}
// Allocate integer cents by cumulative weight, reserving one cent for each criterion.
fn scale_rubric(code: &mut crate::coding::Code, points: i64) -> Result<()> {
    let sum: i64 = code.rubric.iter().map(|r| r.points).sum();
    if sum != points {
        let n = code.rubric.len() as i64;
        if points < n || sum <= 0 {
            return Err("编程题分值不足，每个评分项至少需要 0.01 分".into());
        }
        let mut weight = 0;
        let mut allocated = 0;
        for (i, r) in code.rubric.iter_mut().enumerate() {
            weight += r.points;
            let target =
                ((weight * points + sum / 2) / sum).clamp(allocated + 1, points - n + i as i64 + 1);
            let next = target - allocated;
            let mut cases: Vec<_> = code.test_cases.iter_mut().filter(|t| t.rule == i).collect();
            let count = cases.len() as i64;
            if next < count {
                return Err("卷面分值不足，每个测试至少需要 0.01 分".into());
            }
            let (mut used, mut subtotal) = (0, 0);
            for (j, t) in cases.iter_mut().enumerate() {
                subtotal += t.points;
                let end = ((subtotal * next + r.points / 2) / r.points)
                    .clamp(used + 1, next - count + j as i64 + 1);
                t.points = end - used;
                used = end;
            }
            r.points = next;
            allocated = target;
        }
    }
    code.check(points, true)?;
    Ok(())
}

async fn paper(State(pool): State<SqlitePool>, Json(mut s): Json<Selection>) -> Reply {
    if let Some(rules) = &mut s.rules {
        // Unused pools are not part of the paper, including its test case catalog.
        s.items
            .retain(|q| !rules.iter().any(|r| r.count == 0 && r.matches(q)));
        rules.retain(|r| r.count != 0);
    }
    if !label(&s.title) || s.items.is_empty() || (s.rules.is_none() && s.items.len() > 200) {
        return Err("请输入标题并选择 1 至 200 题".into());
    }
    let mut tx = pool.begin().await?;
    let source = match s.source_id {
        Some(id) => snapshot(&mut tx, id).await?,
        None => Vec::new(),
    };
    let mut seen = HashSet::new();
    let mut total = 0;
    for q in &s.items {
        if !seen.insert(&q.code) || !(1..=100_000_000).contains(&q.points) {
            return Err("题号重复或分值无效".into());
        }
        // A copied question may match the frozen source even if the bank has changed.
        if let Some(mut old) = source.iter().find(|old| old.code == q.code).cloned() {
            old.points = q.points;
            if encode(&old)? == encode(q)? {
                total += q.points;
                continue;
            }
        }
        let text: String =
            sqlx::query_scalar("SELECT content FROM questions WHERE code=? AND enabled=1")
                .bind(&q.code)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or("题目已停用或不存在")?;
        let mut original: Question = decode(&text)?;
        original.points = q.points;
        if encode(&original)? != encode(q)? {
            return Err("题库内容已变化，请刷新后重新选题".into());
        }
        total += q.points;
    }
    if let Some(rules) = &s.rules {
        let mut covered = 0;
        let mut size = 0;
        let mut groups = HashSet::new();
        total = 0;
        for rule in rules {
            let available = s.items.iter().filter(|q| rule.matches(q)).count();
            if rule.kind != "编程" && groups.iter().any(|(kind, _)| *kind == &rule.kind) {
                return Err("同一种非编程题应使用统一分值".into());
            }
            if rule.count == 0
                || rule.count > available
                || !groups.insert((&rule.kind, rule.points))
            {
                return Err("抽题数量超出范围或规则重复".into());
            }
            size += rule.count;
            covered += available;
            total += rule.points * rule.count as i64;
        }
        if covered != s.items.len() || !(1..=200).contains(&size) {
            return Err("请为所有候选题设置抽题规则，每份试卷限 1 至 200 题".into());
        }
    }
    for q in &mut s.items {
        if let Some(c) = &mut q.coding {
            scale_rubric(c, q.points)?;
        }
    }
    let id = sqlx::query("INSERT INTO papers(title,questions,total_cents,rules) VALUES (?,?,?,?)")
        .bind(s.title)
        .bind(encode(&s.items)?)
        .bind(total)
        .bind(s.rules.as_ref().map(encode).transpose()?)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    tx.commit().await?;
    Ok(Json(json!({"id":id,"total_cents":total})))
}

#[derive(Deserialize)]
struct Plan {
    #[serde(default)]
    revision: i64,
    title: String,
    minutes: i64,
    classes: Vec<String>,
    paper_id: i64,
    roster_id: Option<i64>,
}
async fn create(State(pool): State<SqlitePool>, Json(plan): Json<Plan>) -> Reply {
    save_plan(pool, None, plan).await
}
async fn edit_plan(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(plan): Json<Plan>,
) -> Reply {
    save_plan(pool, Some(id), plan).await
}
const STALE: &str = "草稿已变化或不再可编辑，请刷新后核对";
async fn save_plan(pool: SqlitePool, existing: Option<i64>, plan: Plan) -> Reply {
    if !label(&plan.title)
        || !(1..=720).contains(&plan.minutes)
        || plan.classes.is_empty()
        || plan
            .classes
            .iter()
            .any(|c| !label(c) || c.chars().count() > 32)
        || plan.classes.iter().collect::<HashSet<_>>().len() != plan.classes.len()
    {
        return Err("请输入考试标题、不重复的班级和 1 至 720 分钟的时长".into());
    }
    let mut tx = pool.begin().await?;
    let id = if let Some(id) = existing {
        let old:i64=sqlx::query_scalar("SELECT paper_id FROM exams WHERE id=? AND status='draft' AND cancelled_at IS NULL AND paper_id IS NOT NULL AND plan_revision=?")
            .bind(id).bind(plan.revision).fetch_optional(&mut *tx).await?.ok_or(STALE)?;
        if old != plan.paper_id
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM judge_versions WHERE exam_id=?)",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
        {
            return Err("已配置判题用例，换卷请另建场次".into());
        }
        let result=sqlx::query("UPDATE exams SET title=?,minutes=?,classes=?,paper_id=?,roster_id=?,plan_revision=plan_revision+1 WHERE id=? AND status='draft' AND cancelled_at IS NULL AND plan_revision=?")
            .bind(&plan.title).bind(plan.minutes).bind(encode(&plan.classes)?).bind(plan.paper_id).bind(plan.roster_id).bind(id).bind(plan.revision).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            return Err(STALE.into());
        }
        sqlx::query("DELETE FROM roster WHERE exam_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        id
    } else {
        sqlx::query("INSERT INTO exams(title,minutes,classes,paper_id,roster_id) VALUES(?,?,?,?,?)")
            .bind(plan.title)
            .bind(plan.minutes)
            .bind(encode(&plan.classes)?)
            .bind(plan.paper_id)
            .bind(plan.roster_id)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid()
    };
    if let Some(list) = plan.roster_id {
        let data: String = sqlx::query_scalar("SELECT entries FROM rosters WHERE id=?")
            .bind(list)
            .fetch_one(&mut *tx)
            .await?;
        let rows: Vec<Record> = decode(&data)?;
        if plan
            .classes
            .iter()
            .any(|c| !rows.iter().any(|r| r.cells[0] == *c))
        {
            return Err("所选名单未覆盖全部班级".into());
        }
        for r in rows {
            if plan.classes.contains(&r.cells[0]) {
                sqlx::query(
                    "INSERT INTO roster(exam_id,class_name,student_no,name) VALUES(?,?,?,?)",
                )
                .bind(id)
                .bind(&r.cells[0])
                .bind(&r.cells[1])
                .bind(&r.cells[2])
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}

#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    revision: i64,
}
async fn cancel(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(v): Json<Version>,
) -> Reply {
    set_cancelled(pool, id, v.revision, true).await
}
async fn restore(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(v): Json<Version>,
) -> Reply {
    set_cancelled(pool, id, v.revision, false).await
}
async fn set_cancelled(pool: SqlitePool, id: i64, revision: i64, cancelled: bool) -> Reply {
    let result=sqlx::query("UPDATE exams SET cancelled_at=CASE WHEN ? THEN unixepoch() ELSE NULL END, plan_revision=plan_revision+1 WHERE id=? AND plan_revision=? AND status='draft' AND paper_id IS NOT NULL AND (cancelled_at IS NULL)=?")
        .bind(cancelled).bind(id).bind(revision).bind(cancelled).execute(&pool).await?;
    if result.rows_affected() != 1 {
        return Err(STALE.into());
    }
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
struct Order {
    revision: i64,
    kinds: Vec<String>,
}

// Only the rule order changes. Keep positional IDs stable for any configured test cases.
async fn reorder(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(order): Json<Order>,
) -> Reply {
    let mut tx = pool.begin().await?;
    let (paper, raw): (i64, String) = sqlx::query_as(
        "SELECT p.id,p.rules FROM exams e JOIN papers p ON p.id=e.paper_id
         WHERE e.id=? AND e.status='draft' AND e.cancelled_at IS NULL
         AND e.plan_revision=? AND p.rules IS NOT NULL",
    )
    .bind(id)
    .bind(order.revision)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(STALE)?;
    let mut rules: Vec<Rule> = decode(&raw)?;
    let kinds: HashSet<_> = rules.iter().map(|r| &r.kind).collect();
    if kinds.len() != order.kinds.len() || kinds != order.kinds.iter().collect() {
        return Err("题型顺序必须完整且不能重复".into());
    }
    rules.sort_by_key(|r| order.kinds.iter().position(|k| k == &r.kind));
    if encode(&rules)? == raw {
        return Ok(Json(json!({"paper_id":paper})));
    }
    let next = sqlx::query(
        "INSERT INTO papers(title,questions,total_cents,rules)
        SELECT title,questions,total_cents,? FROM papers WHERE id=?",
    )
    .bind(encode(&rules)?)
    .bind(paper)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let updated=sqlx::query("UPDATE exams SET paper_id=?,plan_revision=plan_revision+1 WHERE id=? AND status='draft' AND plan_revision=? AND cancelled_at IS NULL")
        .bind(next).bind(id).bind(order.revision).execute(&mut *tx).await?;
    if updated.rows_affected() != 1 {
        return Err(STALE.into());
    }
    tx.commit().await?;
    Ok(Json(json!({"paper_id":next})))
}

async fn publish(
    State(pool): State<SqlitePool>,
    Path(id): Path<i64>,
    Json(v): Json<Version>,
) -> Reply {
    let mut tx = pool.begin().await?;
    let data:String=sqlx::query_scalar("SELECT questions FROM papers JOIN exams ON exams.paper_id=papers.id WHERE exams.id=? AND exams.status='draft' AND cancelled_at IS NULL AND plan_revision=?").bind(id).bind(v.revision).fetch_optional(&mut *tx).await?.ok_or(STALE)?;
    let items: Vec<Question> = decode(&data)?;
    for (pos, q) in items.iter().enumerate() {
        let item_id = format!("Q{:02}", pos + 1);
        let options = match q.kind.as_str() {
            "单选" | "多选" => json!(q.options),
            "判断" => json!(["对", "错"]),
            _ => json!([]),
        };
        if let Some(c) = &q.coding {
            c.check(q.points, true)?
        }
        let public = json!({"id":item_id,"title":q.kind,"kind":q.kind,"points":q.points,"prompt":q.prompt,"options":options,"coding":q.coding.as_ref().map(|c|c.public())});
        sqlx::query("INSERT INTO exam_items(exam_id,position,item_id,kind,points,public_json,private_json) VALUES(?,?,?,?,?,?,?)")
 .bind(id).bind(pos as i64).bind(item_id).bind(&q.kind).bind(q.points).bind(encode(&public)?).bind(encode(q)?).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE exams SET status='scheduled' WHERE id=?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
async fn start(State(pool): State<SqlitePool>, Path(id): Path<i64>) -> Reply {
    let n=sqlx::query("UPDATE exams SET status='running', starts_at=unixepoch(), ends_at=unixepoch()+minutes*60 WHERE id=? AND status='scheduled' AND paper_id IS NOT NULL").bind(id).execute(&pool).await?;
    if n.rows_affected() != 1 {
        return Err("仅可开始已发布的待开考场次".into());
    }
    Ok(Json(json!({"ok":true})))
}
fn read_extras(
    file: &mut Xlsx<Cursor<Bytes>>,
    rows: &mut [Record],
    errors: &mut Vec<String>,
) -> Result<()> {
    let mut seen = HashSet::new();
    let mut automatic = HashSet::new();
    let mut rule_ids = std::collections::HashMap::<String, Vec<String>>::new();
    for (title, cols) in EXTRAS {
        if !file.sheet_names().iter().any(|s| s == title) {
            continue;
        }
        let mut reader = file
            .worksheet_cells_reader(title)
            .map_err(|_| "附表无法打开")?;
        let mut data = std::collections::BTreeMap::new();
        let mut bytes = 0;
        while let Some(cell) = reader.next_cell().map_err(|_| "附表读取失败")? {
            let (i, j) = cell.get_position();
            let value = Data::from(cell.get_value().clone());
            if matches!(value, Data::Error(_)) {
                errors.push(format!("{title} 第 {} 行：存在 Excel 错误值", i + 1));
            }
            let text = value.to_string();
            if text.is_empty() {
                continue;
            }
            bytes += text.len();
            if i > 2000 || j as usize >= cols.len() || bytes > 4_000_000 {
                return Err("附表超出范围".into());
            }
            data.entry(i)
                .or_insert_with(|| vec![String::new(); cols.len()])[j as usize] = text;
        }
        if data.remove(&0).as_deref()
            != Some(&cols.iter().map(|v| v.to_string()).collect::<Vec<_>>()[..])
        {
            return Err(Error(format!("{title} 表头不符")));
        }
        for (i, v) in data {
            let err = format!("{title} 第 {} 行", i + 1);
            let Some(c) = rows
                .iter_mut()
                .find(|r| r.cells[0] == v[0].trim())
                .and_then(|r| r.coding.as_mut())
            else {
                errors.push(format!("{err}：请核对题号和代码形式"));
                continue;
            };
            if title == "评分项" {
                if v[1].is_empty()
                    || v[1].trim() != v[1]
                    || !seen.insert((v[0].trim().to_owned(), v[1].clone()))
                    || !matches!(v[5].as_str(), "人工" | "测试" | "自动" | "")
                {
                    errors.push(format!("{err}：请核对编号，来源可填人工或测试"));
                    continue;
                }
                let Ok(points) = cents(&v[3]) else {
                    errors.push(format!("{err}：分值错误"));
                    continue;
                };
                if matches!(v[5].as_str(), "测试" | "自动") {
                    automatic.insert((v[0].trim().to_owned(), v[1].clone()));
                }
                rule_ids
                    .entry(v[0].trim().to_owned())
                    .or_default()
                    .push(v[1].clone());
                c.rubric.push(crate::coding::Criterion {
                    name: v[2].clone(),
                    guide: v[4].clone(),
                    public: false,
                    points,
                });
            } else if title == "公开用例" {
                c.samples.push(crate::coding::Sample {
                    input: v[1].clone(),
                    expected: v[2].clone(),
                });
            } else if title == "测试用例" {
                let Some(rule) = rule_ids
                    .get(v[0].trim())
                    .and_then(|ids| ids.iter().position(|id| id == v[1].trim()))
                else {
                    errors.push(format!("{err}：评分项编号不存在"));
                    continue;
                };
                let Ok(points) = cents(v[4].trim()) else {
                    errors.push(format!("{err}：分值须为正数，最多两位小数"));
                    continue;
                };
                automatic.remove(&(v[0].trim().to_owned(), v[1].trim().to_owned()));
                c.test_cases.push(crate::coding::TestCase {
                    rule,
                    input: v[2].clone(),
                    expected: v[3].clone(),
                    points,
                });
            } else if title == "合约测试" {
                let rules: Vec<_> = v[4].split(',').map(|s| s.trim().to_owned()).collect();
                if c.contract_test.is_some()
                    || c.version != v[2]
                    || rule_ids.get(v[0].trim()) != Some(&rules)
                {
                    errors.push(format!(
                        "{err}：重复测试文件、编译器版本或评分项编号顺序与题目不符"
                    ));
                    continue;
                }
                for id in &rules {
                    automatic.remove(&(v[0].trim().to_owned(), id.clone()));
                }
                c.contract_test = Some(crate::coding::ContractTest {
                    target: v[1].clone(),
                    filename: v[3].clone(),
                    rules,
                    source: v[5].clone(),
                });
            } else {
                if !matches!(v[2].as_str(), "只读" | "可编辑")
                    || !matches!(v[4].as_str(), "是" | "否" | "")
                {
                    errors.push(format!("{err}：权限填只读或可编辑，默认打开填是或否"));
                    continue;
                }
                c.files.push(crate::coding::File {
                    path: v[1].clone(),
                    source: v[3].clone(),
                    editable: v[2] == "可编辑",
                    default_open: v[4] == "是",
                });
            }
        }
    }
    for (code, id) in automatic {
        errors.push(format!("题号 {code} 评分项 {id} 缺少测试"));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Rule {
    kind: String,
    points: i64,
    count: usize,
}
impl Rule {
    fn matches(&self, q: &Question) -> bool {
        self.kind == q.kind && self.points == q.points
    }
}

fn shuffle<T>(values: &mut [T]) -> Option<()> {
    for i in (1..values.len()).rev() {
        let n = i as u64 + 1;
        let mut r = getrandom::u64().ok()?;
        while r < n.wrapping_neg() % n {
            r = getrandom::u64().ok()?;
        }
        values.swap(i, (r % n) as usize);
    }
    Some(())
}

fn shuffle_choices(q: &mut Question) -> Option<()> {
    let mut order = [0, 1, 2, 3];
    shuffle(&mut order)?;
    let labels = ["A", "B", "C", "D"];
    q.options = order.map(|i| q.options[i].clone());
    q.answer = (0..4)
        .filter(|&i| q.answer.split(',').any(|key| key == labels[order[i]]))
        .map(|i| labels[i])
        .collect::<Vec<_>>()
        .join(",");
    Some(())
}

// Freeze both sides of the paper in the registration transaction.
pub(crate) async fn draw(
    db: &mut SqliteConnection,
    exam: i64,
    attempt: i64,
) -> std::result::Result<(), sqlx::Error> {
    let Some(raw) = sqlx::query_scalar::<_, String>(
        "SELECT rules FROM papers p JOIN exams e ON e.paper_id=p.id WHERE e.id=? AND rules IS NOT NULL",
    )
    .bind(exam)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(());
    };
    let invalid = || sqlx::Error::Protocol("无法生成随机试卷".into());
    let rules: Vec<Rule> = serde_json::from_str(&raw).map_err(|_| invalid())?;
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for rule in rules {
        let mut ids: Vec<String> = sqlx::query_scalar(
            "SELECT item_id FROM exam_items WHERE exam_id=? AND kind=? AND points=?",
        )
        .bind(exam)
        .bind(&rule.kind)
        .bind(rule.points)
        .fetch_all(&mut *db)
        .await?;
        if ids.len() < rule.count {
            return Err(invalid());
        }
        shuffle(&mut ids).ok_or_else(invalid)?;
        if sections.last().is_none_or(|(kind, _)| kind != &rule.kind) {
            sections.push((rule.kind, Vec::new()));
        }
        sections
            .last_mut()
            .ok_or_else(invalid)?
            .1
            .extend(ids.into_iter().take(rule.count));
    }
    let mut position = 0;
    for (kind, mut ids) in sections {
        // Mix all point bands within a type without changing its allocated total.
        shuffle(&mut ids).ok_or_else(invalid)?;
        for id in ids {
            let (public, private): (String, String) = sqlx::query_as(
                "SELECT public_json,private_json FROM exam_items WHERE exam_id=? AND item_id=?",
            )
            .bind(exam)
            .bind(&id)
            .fetch_one(&mut *db)
            .await?;
            let (public, private) = if matches!(kind.as_str(), "单选" | "多选") {
                let mut data: Value = serde_json::from_str(&public).map_err(|_| invalid())?;
                let mut q: Question = serde_json::from_str(&private).map_err(|_| invalid())?;
                shuffle_choices(&mut q).ok_or_else(invalid)?;
                data["options"] = json!(q.options);
                (data.to_string(), json!(q).to_string())
            } else {
                (public, private)
            };
            sqlx::query("INSERT INTO drawn_items VALUES(?,?,?,?,?,?)")
                .bind(attempt)
                .bind(position)
                .bind(&id)
                .bind(&kind)
                .bind(public)
                .bind(private)
                .execute(&mut *db)
                .await?;
            if position == 0 {
                sqlx::query("UPDATE attempts SET current_item_id=? WHERE id=?")
                    .bind(id)
                    .bind(attempt)
                    .execute(&mut *db)
                    .await?;
            }
            position += 1;
        }
    }
    Ok(())
}
