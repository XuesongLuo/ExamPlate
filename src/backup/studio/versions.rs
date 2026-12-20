//! Only hashes, tool names and task numbers are stored. No source, machine name or PATH.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Tool {
    pub names: Vec<String>,
    pub files: usize,
    pub hash: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Task {
    pub language: String,
    pub source: String,
    pub cases: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub schema: u32,
    pub host: String,
    pub engine: String,
    pub tasks: Vec<Task>,
    pub tools: BTreeMap<String, Tool>,
}
impl Manifest {
    pub fn id(&self) -> Result<String> {
        Ok(digest(serde_json::to_vec(self)?))
    }
    pub fn check(&self, current: &Self) -> Result<()> {
        let mut changes = vec![];
        let mut affected = vec![];
        let global = self.schema != current.schema
            || self.engine != current.engine
            || self.host != current.host;
        if self.schema != current.schema || self.engine != current.engine {
            changes.push("执行引擎或判题规则".to_owned())
        }
        if self.host != current.host {
            changes.push("电脑或系统环境".into())
        }
        for (lang, new) in &current.tools {
            if self.tools.get(lang) != Some(new) {
                changes.push(format!("{lang} 工具链"))
            }
        }
        ensure!(
            self.tasks.len() == current.tasks.len(),
            "任务清单已变化，整批需重新验证"
        );
        for (i, (a, b)) in self.tasks.iter().zip(&current.tasks).enumerate() {
            if a != b {
                changes.push(format!("第 {} 项源码或用例", i + 1));
            }
            if global
                || a != b
                || current
                    .tools
                    .get(&b.language)
                    .is_some_and(|t| self.tools.get(&b.language) != Some(t))
            {
                affected.push((i + 1).to_string())
            }
        }
        ensure!(
            changes.is_empty(),
            "版本变化：{}。受影响样例：第 {} 项。请恢复原环境后重试，或归档后重新运行整批。",
            changes.join("、"),
            affected.join("、")
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Manifest {
        let task = Task {
            language: "Python".into(),
            source: "sum".into(),
            cases: "add".into(),
        };
        Manifest {
            schema: 1,
            host: "pc1".into(),
            engine: "v1".into(),
            tasks: vec![task; 2],
            tools: BTreeMap::from([(
                "Python".into(),
                Tool {
                    names: vec!["python.exe".into()],
                    files: 2,
                    hash: "abcd".into(),
                },
            )]),
        }
    }
    #[test]
    fn changes_identify_the_affected_tasks() {
        let frozen = fixture();
        for field in ["source", "cases", "engine", "host", "tool"] {
            let mut changed = frozen.clone();
            match field {
                "source" => changed.tasks[1].source.push('2'),
                "cases" => changed.tasks[1].cases.push('2'),
                "engine" => changed.engine.push('2'),
                "host" => changed.host.push('2'),
                _ => changed.tools.get_mut("Python").unwrap().hash.push('2'),
            }
            let msg = frozen.check(&changed).unwrap_err().to_string();
            assert!(msg.contains(if matches!(field, "source" | "cases") {
                "受影响样例：第 2 项"
            } else {
                "第 1、2 项"
            }));
            assert_ne!(frozen.id().unwrap(), changed.id().unwrap());
        }
        frozen.check(&fixture()).unwrap();
    }
}
