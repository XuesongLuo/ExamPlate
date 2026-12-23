use crate::exam::digest;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub path: String,
    pub source: String,
    pub editable: bool,
    pub default_open: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Criterion {
    pub name: String,
    pub points: i64,
    #[serde(default)]
    pub guide: String,
    #[serde(default)]
    pub public: bool,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Code {
    pub mode: String,
    pub language: String,
    pub version: String,
    pub template: String,
    pub input: String,
    pub output: String,
    pub example: String,
    pub rubric: Vec<Criterion>,
    pub files: Vec<File>,
    // Teacher-only text. Never attach to editable project files or execute on import.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_test: Option<ContractTest>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub test_cases: Vec<TestCase>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<Sample>,
    // Discard retired scripts when opening old archives.
    #[serde(rename = "sample_script", skip_serializing)]
    pub legacy_sample: Option<serde::de::IgnoredAny>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub input: String,
    pub expected: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct TestCase {
    pub rule: usize,
    pub input: String,
    pub expected: String,
    pub points: i64,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ContractTest {
    pub target: String,
    pub filename: String,
    pub rules: Vec<String>,
    pub source: String,
}
pub fn safe_path(path: &str) -> bool {
    path.ends_with(".sol")
        && path.len() <= 200
        && path.split('/').all(|p| {
            let stem = p.split('.').next().unwrap_or("").to_ascii_uppercase();
            !p.is_empty()
                && !p.ends_with([' ', '.'])
                && !p.starts_with('.')
                && p.trim() == p
                && !p
                    .chars()
                    .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
                && !matches!(stem.as_str(), "AUX" | "CON" | "PRN" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
        })
}
fn resolves(file: &File, import: &str, files: &[File]) -> bool {
    let mut parts = vec![];
    if import.starts_with('.') {
        parts.extend(file.path.split('/'));
        parts.pop();
    }
    for p in import.split('/') {
        match p {
            "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return false;
                }
            }
            "" => return false,
            _ => parts.push(p),
        }
    }
    let path = parts.join("/");
    files.iter().any(|f| f.path == path)
}
impl Code {
    pub fn automated(&self) -> bool {
        self.contract_test.is_some() || !self.test_cases.is_empty()
    }
    pub fn check(&self, points: i64, finalize: bool) -> Result<(), &'static str> {
        if !matches!(
            self.mode.as_str(),
            "独立编程" | "程序改错" | "程序补全" | "多文件项目"
        ) {
            return Err("代码形式不正确");
        }
        if self.language.trim().is_empty() {
            return Err("请指定代码语言");
        }
        if !self.test_cases.is_empty() {
            if self.test_cases.len() > 64
                || !matches!(self.language.as_str(), "Python" | "Java" | "C" | "C++")
                || self.mode == "多文件项目"
            {
                return Err("测试用例仅支持 Python、Java、C、C++ 单文件题，每题最多 64 个用例");
            }
            let mut sums = vec![0i64; self.rubric.len()];
            for t in &self.test_cases {
                if t.rule >= sums.len()
                    || !(1..=100_000_000).contains(&t.points)
                    || t.input.len() > 16384
                    || t.expected.len() > 16384
                {
                    return Err("测试用例编号、分值无效或输入输出超过 16 KiB");
                }
                sums[t.rule] += t.points;
            }
            if sums
                .iter()
                .zip(&self.rubric)
                .any(|(sum, r)| *sum != r.points)
            {
                return Err("请为每个评分项配置测试用例，用例分值之和须等于该项满分");
            }
        }
        if !self.samples.is_empty() {
            if self.samples.len() != 3
                || self.test_cases.len() != 8
                || self
                    .samples
                    .iter()
                    .any(|s| s.input.len() > 16384 || s.expected.len() > 16384)
            {
                return Err("自测题须有 3 组公开用例和 8 组计分用例，输入输出各限 16 KiB");
            }
            let mut inputs = HashSet::new();
            for input in self
                .samples
                .iter()
                .map(|s| &s.input)
                .chain(self.test_cases.iter().map(|s| &s.input))
            {
                if !inputs.insert(crate::judge::normalized(input)) {
                    return Err("公开和计分用例的输入不能重复");
                }
            }
        }
        if let Some(t) = &self.contract_test {
            let safe = |s: &str| {
                !s.is_empty()
                    && s.len() <= 120
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            };
            if self.language != "Solidity"
                || !safe(&t.filename)
                || t.filename.starts_with('.')
                || t.filename.contains("..")
                || ![".js", ".cjs", ".mjs", ".ts", ".cts", ".mts"]
                    .iter()
                    .any(|ext| t.filename.ends_with(ext))
                || !safe(&t.target)
                || t.target.contains(['.', '-'])
                || t.target.starts_with(|c: char| c.is_ascii_digit())
                || t.source.trim().is_empty()
                || t.source.encode_utf16().count() > 32767
                || t.rules.is_empty()
                || t.rules.len() != self.rubric.len()
                || t.rules.iter().any(|s| s.trim().is_empty())
                || t.rules.iter().collect::<HashSet<_>>().len() != t.rules.len()
            {
                return Err("请核对合约测试的语言、合约名、JS 或 TS 文件名、评分项编号及测试代码");
            }
        }
        if (self.contract_test.is_none() && self.rubric.len() > 100)
            || self
                .rubric
                .iter()
                .any(|r| r.name.trim().is_empty() || !(1..=100_000_000).contains(&r.points))
        {
            return Err("请检查评分项名称与分值");
        }
        if finalize && self.rubric.iter().map(|r| r.points).sum::<i64>() != points {
            return Err("编程题评分项总分必须等于卷面分值");
        }
        if self.mode == "程序补全" {
            let mut seen = HashSet::new();
            for v in self.template.split("{{blank_").skip(1) {
                let (n, _) = v.split_once("}}").ok_or("补全占位符未闭合")?;
                if !n.parse::<u32>().is_ok_and(|x| x > 0 && x.to_string() == n) || !seen.insert(n) {
                    return Err("空位编号须为不重复的正整数");
                }
            }
            if seen.is_empty() {
                return Err("模板需有 {{blank_1}} 形式的空位");
            }
        }
        if self.mode != "多文件项目" {
            if !self.files.is_empty() {
                return Err("单文件题不可附带项目文件");
            }
            return Ok(());
        }
        if self.language != "Solidity"
            || self.files.len() > 64
            || !self.files.iter().any(|f| f.editable)
            || self.files.iter().filter(|f| f.default_open).count() != 1
        {
            return Err("Solidity 项目须有可编辑文件和一个默认文件，最多 64 个文件");
        }
        let mut paths = HashSet::new();
        for f in &self.files {
            if !safe_path(&f.path)
                || !paths.insert(f.path.to_lowercase())
                || f.source.len() > 256 * 1024
            {
                return Err("项目路径非法、重复或源码超过 256 KB");
            }
            if finalize {
                for line in f.source.lines() {
                    for stmt in line.split("//").next().unwrap_or("").split(';') {
                        let s = stmt.trim();
                        if s.starts_with("import ") || s.starts_with("import{") {
                            let path = s
                                .split(['\'', '"'])
                                .nth(1)
                                .ok_or("请将 import 声明写在一行")?;
                            if !resolves(f, path, &self.files) {
                                return Err("缺少项目引用，请检查 import 与相对路径");
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn public(&self) -> Value {
        let files:Vec<_>=self.files.iter().enumerate().map(|(i,f)|json!({"file_id":format!("f{}",i+1),"path":f.path,"source":f.source,"editable":f.editable,"default_open":f.default_open,"digest":digest(&f.source)})).collect();
        let dimensions: Vec<_> = self
            .rubric
            .iter()
            .filter(|r| r.public)
            .map(|r| json!({"name":r.name,"points":r.points}))
            .collect();
        let mut public = json!({"language":self.language,"version":self.version,"mode":self.mode,"template":self.template,"input":self.input,"output":self.output,"example":self.example,"files":files,"dimensions":dimensions});
        if self.language != "Solidity" && !self.samples.is_empty() {
            public["samples"] = json!(self.samples);
        }
        public
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    kind: String,
    active_file_id: String,
    open_file_ids: Vec<String>,
    files: Vec<Source>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    file_id: String,
    source: String,
}

pub fn merge(config: &Value, old: &str, incoming: &Value) -> Option<(String, bool, Vec<String>)> {
    let mut ids = vec![];
    match config["mode"].as_str()? {
        "程序补全" => {
            let map = incoming.as_object()?;
            let template = config["template"].as_str()?;
            for (k, v) in map {
                if !k.starts_with("blank_")
                    || !k[6..].bytes().all(|x| x.is_ascii_digit())
                    || !template.contains(&format!("{{{{{k}}}}}"))
                    || v.as_str()?.len() > 262144
                {
                    return None;
                }
            }
            Some((incoming.to_string(), map.values().any(|v| v != ""), ids))
        }
        "多文件项目" => {
            let delta: Delta = serde_json::from_value(incoming.clone()).ok()?;
            let files = config["files"].as_array()?;
            let by_id = |id: &str| files.iter().find(|f| f["file_id"] == id);
            let open: HashSet<_> = delta.open_file_ids.iter().collect();
            if delta.kind != "project"
                || !open.contains(&delta.active_file_id)
                || open.len() != delta.open_file_ids.len()
                || open.iter().any(|id| by_id(id).is_none())
            {
                return None;
            }
            let mut sources = HashMap::new();
            if !old.is_empty() {
                let before: Delta = serde_json::from_str(old).ok()?;
                for f in before.files {
                    sources.insert(f.file_id, f.source);
                }
            }
            for f in delta.files {
                if by_id(&f.file_id)?["editable"] != true
                    || ids.contains(&f.file_id)
                    || f.source.len() > 262144
                {
                    return None;
                }
                ids.push(f.file_id.clone());
                sources.insert(f.file_id, f.source);
            }
            let mut changed = false;
            let mut edited = vec![];
            for f in files {
                let id = f["file_id"].as_str()?;
                if let Some(source) = sources.get(id) {
                    changed |= source != f["source"].as_str()?;
                    edited.push(json!({"file_id":id,"source":source}));
                }
            }
            let value = json!({"kind":"project","active_file_id":delta.active_file_id,"open_file_ids":delta.open_file_ids,"files":edited});
            Some((value.to_string(), changed, ids))
        }
        _ => None,
    }
}
pub fn snapshot(config: &Value, raw: &str) -> String {
    if config["mode"] != "多文件项目" {
        return if raw.is_empty() && config["mode"] == "程序补全" {
            "{}".into()
        } else {
            raw.into()
        };
    }
    let mut files = config["files"].clone();
    let saved: Value = serde_json::from_str(raw).unwrap_or_default();
    for f in files.as_array_mut().into_iter().flatten() {
        if let Some(src) = saved["files"]
            .as_array()
            .and_then(|list| list.iter().find(|s| s["file_id"] == f["file_id"]))
        {
            f["source"] = src["source"].clone();
        }
        f["digest"] = json!(digest(f["source"].as_str().unwrap_or_default()));
    }
    json!({"kind":"project","files":files}).to_string()
}
