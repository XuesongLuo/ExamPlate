//! Only dispatch compiled-in sources, even when a snapshot comes from an untrusted archive.
use super::*;

fn language(name: &str) -> Result<&'static str> {
    Ok(match name {
        "Python" => "python",
        "Java" => "java",
        "C" => "c",
        "C++" => "cpp",
        _ => anyhow::bail!("本机联调仅支持 Python、Java、C、C++ 标准输入输出题"),
    })
}
pub(crate) fn environment(name: &str) -> Result<String> {
    language(name)?;
    ready()?;
    versions::capture(&[name], None)?.id()
}

pub(crate) struct Trusted {
    lang: &'static str,
    fixture: usize,
}
pub(crate) fn select(name: &str, source: &str) -> Result<Option<Trusted>> {
    let lang = language(name)?;
    let normalized = source.replace("\r\n", "\n");
    let text = normalized.trim_end_matches('\n');
    let fixture = match lang {
        "python" => [0, 1, 2, 3, 8, 9]
            .into_iter()
            .find(|&i| text == python_source(i).trim_end_matches('\n')),
        "java" if text == JAVA => Some(0),
        "c" if text == C => Some(0),
        "cpp" if text == CPP => Some(0),
        _ => None,
    };
    Ok(fixture.map(|fixture| Trusted { lang, fixture }))
}
pub(crate) fn run(program: Trusted, inputs: &[String], seconds: u32, memory: u32) -> Result<Value> {
    ready()?;
    let root = tempfile::Builder::new()
        .prefix("ExamJudge-Local-")
        .tempdir()?;
    let cases: Vec<_> = inputs.iter().map(|x| (x.as_str(), "")).collect();
    let plan = Plan {
        cases: &cases,
        seconds: seconds.into(),
        memory: memory as usize,
    };
    let result = execute_plan(program.lang, root.path(), program.fixture, None, &plan);
    cleanup::CHECKS.confirm(cleanup::remove(root.path()))?;
    ready()?;
    let v = result?;
    if program.lang == "python"
        && program.fixture == 3
        && v["build"]["status"] == "非正常退出"
        && v["build"]["stderr"]
            .as_str()
            .is_some_and(|s| s.contains("SyntaxError"))
    {
        return Ok(v);
    }
    ensure!(
        v["build"]["status"] == "正常退出"
            && (v["link"].is_null() || v["link"]["status"] == "正常退出"),
        "可信样例编译或链接失败，请检查工具链"
    );
    ensure!(
        v["cases"]
            .as_array()
            .is_some_and(|c| c.len() == inputs.len()),
        "用例执行不完整"
    );
    Ok(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_programs_are_selectable() -> Result<()> {
        for (lang, src) in [("Java", JAVA), ("C", C), ("C++", CPP), ("Python", PY)] {
            assert!(select(lang, src)?.is_some());
            assert!(select(lang, &format!("{src}\n# changed"))?.is_none());
        }
        assert!(select("Solidity", SOL).is_err());
        Ok(())
    }
}
