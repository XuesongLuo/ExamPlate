use super::{Paper, parse};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

pub(crate) fn component(raw: &str) -> String {
    let mut name = String::new();
    let mut length = 0;
    for ch in raw.trim().chars() {
        length += ch.len_utf16();
        if length > 64 {
            break;
        }
        name.push(
            if ch.is_control()
                || r#"<>:"/\|?*"#.contains(ch)
                || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            {
                '_'
            } else {
                ch
            },
        );
    }
    let name = name.trim_end_matches([' ', '.']);
    if name.is_empty() {
        return "未命名".into();
    }
    let base = name.split('.').next().unwrap_or("").trim().to_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (base.starts_with("COM") || base.starts_with("LPT"))
        && base.chars().count() == 4
        && base.ends_with([
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
        ])
    {
        return format!("_{name}");
    }
    name.into()
}

fn unique(used: &mut HashSet<String>, name: String) -> String {
    let mut result = name.clone();
    let mut n = 1;
    while !used.insert(result.to_uppercase()) {
        n += 1;
        result = format!("{name} ({n})");
    }
    result
}

pub(super) fn directories(papers: &[Paper], base: &str, title: &str, whole: bool) -> Vec<String> {
    let mut classes = HashMap::new();
    let mut class_paths = HashSet::new();
    let mut paths = HashSet::new();
    papers
        .iter()
        .map(|p| {
            let s = &p.student;
            let name = format!("{}_{}", component(&s.student_no), component(&s.name));
            if !whole {
                return name;
            }
            let folder = classes.entry(&s.class_name).or_insert_with(|| {
                unique(
                    &mut class_paths,
                    format!("{}_{}", component(&s.class_name), component(title)),
                )
            });
            unique(&mut paths, format!("{base}/{folder}/{name}"))
        })
        .collect()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn score(value: Option<i64>) -> String {
    value
        .map(|v| format!("{} 分", v as f64 / 100.))
        .unwrap_or_else(|| "待评分".into())
}

pub(super) fn personal_html(p: &Paper, title: &str, paper_title: &str, scored: bool) -> String {
    let s = &p.student;
    let mut html = include_str!("personal.html").to_owned();
    write!(html,"<title>{} · {} · 个人试卷</title></head><body><main><header><small>ExamPlate　/　个人试卷</small><h1>{}</h1><p>试卷　{}</p><h2>{}　{}　{}</h2><p>共 {} 题",
        escape(title),escape(&s.name),escape(title),escape(paper_title),escape(&s.class_name),escape(&s.student_no),escape(&s.name),p.items.len()).unwrap();
    if scored {
        let pending = p
            .items
            .iter()
            .filter(|i| i.grade.status != "已确认")
            .count();
        if pending == 0 {
            write!(
                html,
                "　·　已确认　·　总分 <strong>{}</strong>",
                score(p.total)
            )
            .unwrap();
        } else {
            write!(html, "　·　{pending} 题未确认").unwrap();
        }
    }
    html.push_str("</p></header>");
    for (index, item) in p.items.iter().enumerate() {
        let q = parse(&item.public_json);
        let coding = &q["coding"];
        let g = &item.grade;
        let text = |v: &serde_json::Value| escape(v.as_str().unwrap_or_default());
        write!(
            html,
            "<article><h2>第 {} 题　{} <small>· {}　{} </small></h2><pre>{}</pre>",
            index + 1,
            text(&q["kind"]),
            score(q["points"].as_i64()),
            escape(&item.item_id),
            text(&q["prompt"])
        )
        .unwrap();
        if let Some(options) = q["options"].as_array() {
            for (j, opt) in options.iter().enumerate() {
                let label = if q["kind"] == "判断" {
                    text(opt)
                } else {
                    format!("{}", (b'A' + j as u8) as char)
                };
                let selected = item.value.split(',').any(|v| v == label);
                let class = if selected { "chosen" } else { "option" };
                let content = if q["kind"] == "判断" {
                    label
                } else {
                    format!("{label}. {}", text(opt))
                };
                write!(html, "<div class='{class}'>{content}</div>").unwrap();
            }
        }
        for (label, v) in [
            ("输入", &coding["input"]),
            ("输出", &coding["output"]),
            ("示例", &coding["example"]),
            ("示例", &q["example"]),
            ("代码模板", &coding["template"]),
        ] {
            if v.as_str().is_some_and(|s| !s.is_empty()) {
                write!(html, "<h3>{label}</h3><pre>{}</pre>", text(v)).unwrap();
            }
        }
        html.push_str("<h3>学生作答</h3>");
        if !item.answered {
            html.push_str("<p>未作答</p>");
        }
        if coding["mode"] == "多文件项目" {
            if let Some(files) = parse(&item.value)["files"].as_array() {
                for f in files {
                    write!(
                        html,
                        "<b>{}　{}</b><pre class='answer'>{}</pre>",
                        text(&f["file_id"]),
                        text(&f["path"]),
                        text(&f["source"])
                    )
                    .unwrap();
                }
            }
        } else if coding["mode"] == "程序补全" {
            if let Some(blanks) = parse(&item.value).as_object() {
                for (key, value) in blanks {
                    write!(
                        html,
                        "<b>{}</b><pre class='answer'>{}</pre>",
                        escape(key),
                        text(value)
                    )
                    .unwrap();
                }
            }
        } else if !item.value.is_empty() {
            write!(html, "<pre class='answer'>{}</pre>", escape(&item.value)).unwrap();
        }
        if !scored {
            html.push_str("</article>");
            continue;
        }
        write!(
            html,
            "<h3>评分　{}　·　{}</h3>",
            score(g.total),
            escape(&g.status)
        )
        .unwrap();
        if !g.comment.is_empty() {
            write!(html, "<pre>{}</pre>", escape(&g.comment)).unwrap();
        }
        if let Some(notes) = parse(&g.notes).as_array() {
            for note in notes {
                write!(
                    html,
                    "<p>批注　{} 第 {} 行　{}</p>",
                    text(&note["file_id"]),
                    note["line"].as_u64().unwrap_or_default(),
                    text(&note["text"])
                )
                .unwrap();
            }
        }
        html.push_str("</article>");
    }
    write!(
        html,
        "<footer>答卷 #{}　·　{}　·　回执 {}</footer></main></body></html>",
        s.id,
        escape(&s.method),
        escape(&s.number)
    )
    .unwrap();
    html
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_names() {
        assert_eq!(component(".. "), "未命名");
        assert_eq!(component("CON.txt"), "_CON.txt");
        assert_eq!(component("甲/乙:丙."), "甲_乙_丙");
        let mut used = HashSet::new();
        assert_eq!(unique(&mut used, component("A/B")), "A_B");
        assert_eq!(unique(&mut used, component("a:b")), "a_b (2)");
    }
}
