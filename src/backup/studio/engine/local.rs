//! The archived standard-I/O path is separate from legacy built-in probes.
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
    if name != "Solidity" {
        language(name)?;
    }
    ready()?;
    versions::capture(&[name], None)?.id()
}

pub(crate) struct Trusted {
    lang: &'static str,
    source: &'static str,
    syntax: bool,
}

const JAVA_WRONG: &str = r#"public class Main { static class Answer { static int value() { return 4; } } public static void main(String[] args) { System.out.println(Answer.value()); } }"#;
const JAVA_BAD: &str =
    r#"public class Main { public static void main(String[] args) { int x = ; } }"#;
const C_WRONG: &str = r#"#include <stdio.h>
int main(void){puts("4");return 0;}"#;
const CPP_WRONG: &str = r#"#include <iostream>
int main(){std::cout<<4<<std::endl;}"#;
const NATIVE_BAD: &str = r#"int main(void){int x = ; return x;}"#;

pub(crate) fn select(name: &str, source: &str) -> Result<Option<Trusted>> {
    let lang = language(name)?;
    let normalized = source.replace("\r\n", "\n");
    let text = normalized.trim_end_matches('\n');
    let (wrong, bad) = match lang {
        "python" => (python_source(2), python_source(3)),
        "java" => (JAVA_WRONG, JAVA_BAD),
        "c" => (C_WRONG, NATIVE_BAD),
        "cpp" => (CPP_WRONG, NATIVE_BAD),
        _ => anyhow::bail!("未知语言"),
    };
    let extra = if lang == "python" {
        &[1, 8, 9][..]
    } else {
        &[]
    };
    Ok([builtin(lang, 0)?, wrong, bad]
        .into_iter()
        .chain(extra.iter().copied().map(python_source))
        .find(|s| s.trim_end_matches('\n') == text)
        .map(|source| Trusted {
            lang,
            source,
            syntax: source == bad,
        }))
}

// Only a known diagnostic for a deliberately invalid fixture can earn a compile verdict.
fn syntax_error(program: &Trusted, build: &Value) -> bool {
    if !program.syntax
        || build["status"] != "非正常退出"
        || build["exit"] != 1 && build["exit"] != 2
    {
        return false;
    }
    let log = format!(
        "{}\n{}",
        build["stdout"].as_str().unwrap_or_default(),
        build["stderr"].as_str().unwrap_or_default()
    );
    match program.lang {
        "python" => log.contains("SyntaxError"),
        "java" => log.contains("Main.java:") && log.contains("compiler.err.illegal.start.of.expr"),
        "c" | "cpp" => {
            (log.contains("main.c(") || log.contains("main.cpp("))
                && (log.contains("C2059") || log.contains("C2143"))
                || (log.contains("main.c:") || log.contains("main.cpp:"))
                    && log.contains("error: expected")
        }
        _ => false,
    }
}
pub(crate) fn run(program: Trusted, inputs: &[String], seconds: u32, memory: u32) -> Result<Value> {
    ready()?;
    let root = tempfile::Builder::new()
        .prefix("ExamJudge-Local-")
        .tempdir()?;
    let cases: Vec<_> = inputs.iter().map(|x| (x.as_str(), "")).collect();
    let plan = Plan {
        student: false,
        cases: &cases,
        seconds: seconds.into(),
        memory: memory as usize,
    };
    let result = execute_plan(program.lang, root.path(), program.source, None, &plan);
    cleanup::CHECKS.confirm(cleanup::remove(root.path()))?;
    ready()?;
    let v = result?;
    if syntax_error(&program, &v["build"]) {
        return Ok(v);
    }
    ensure!(
        v["build"]["status"] == "正常退出"
            && (v["link"].is_null() || v["link"]["status"] == "正常退出"),
        "可信样例编译或链接失败，请检查工具链"
    );
    let cases = v["cases"].as_array().context("缺少运行结果")?;
    ensure!(cases.len() == inputs.len(), "用例执行不完整");
    // A launcher failure is an environment fault for these trusted programs.
    if program.lang == "java" {
        ensure!(
            !cases.iter().any(|c| c["out"]["status"] == "非正常退出"),
            "JVM 启动或执行异常"
        );
    }
    Ok(v)
}
// No filenames, compiler flags or entry points come from the archive.
pub(crate) fn submission(
    name: &str,
    source: &str,
    inputs: &[String],
    seconds: u32,
    memory: u32,
) -> Result<Value> {
    let lang = language(name)?;
    ready()?;
    let root = tempfile::Builder::new()
        .prefix("ExamJudge-Local-")
        .tempdir()?;
    let cases: Vec<_> = inputs.iter().map(|s| (s.as_str(), "")).collect();
    let plan = Plan {
        student: true,
        cases: &cases,
        seconds: seconds.into(),
        memory: memory as usize,
    };
    let result = execute_plan(lang, root.path(), source, None, &plan);
    cleanup::CHECKS.confirm(cleanup::remove(root.path()))?;
    ready()?;
    let v = result?;
    let build = &v["build"];
    ensure!(build["isolated"] == true, "编译未隔离");
    if build["status"] != "正常退出" {
        let log = format!(
            "{}\n{}",
            build["stdout"].as_str().unwrap_or_default(),
            build["stderr"].as_str().unwrap_or_default()
        );
        let known = match lang {
            "python" => ["SyntaxError", "IndentationError", "TabError"]
                .iter()
                .any(|s| log.contains(s)),
            "java" => log.contains("Main.java:") && log.contains("compiler.err."),
            _ => {
                ["main.c(", "main.cpp(", "main.c:", "main.cpp:"]
                    .iter()
                    .any(|s| log.contains(s))
                    && (log.contains("error:") || log.contains("error C") || log.contains("错误 C"))
            }
        };
        ensure!(build["status"] == "非正常退出" && known, "编译环境异常");
        return Ok(v);
    }
    ensure!(
        v["link"].is_null() || v["link"]["status"] == "正常退出",
        "链接异常"
    );
    let cases = v["cases"].as_array().context("用例执行异常")?;
    ensure!(cases.len() == inputs.len(), "缺少测试结果");
    for c in cases {
        let out = &c["out"];
        if lang == "java" && out["status"] == "非正常退出" {
            let log = out["stderr"].as_str().unwrap_or_default();
            ensure!(
                !log.contains("Could not create the Java Virtual Machine")
                    && !log.contains("Could not reserve enough space")
                    && !log.contains("Error occurred during initialization"),
                "JVM 启动异常"
            );
        }
    }
    Ok(v)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires installed JDK and native toolchains"]
    fn isolated_diagnostics() -> Result<()> {
        for (lang, source) in [("java", JAVA_BAD), ("c", NATIVE_BAD), ("cpp", NATIVE_BAD)] {
            let root = tempfile::tempdir()?;
            let result = execute_plan(
                lang,
                root.path(),
                source,
                None,
                &Plan {
                    student: false,
                    cases: &[],
                    seconds: 3,
                    memory: 512,
                },
            )?;
            let program = Trusted {
                lang,
                source,
                syntax: true,
            };
            println!("{lang} {}", result["build"]);
            assert!(syntax_error(&program, &result["build"]));
        }
        Ok(())
    }
    #[test]
    fn tool_failures_do_not_score_as_syntax() -> Result<()> {
        for (lang, src) in [
            ("Java", JAVA_BAD),
            ("C", NATIVE_BAD),
            ("C++", NATIVE_BAD),
            ("Python", "if :"),
        ] {
            let p = select(lang, src)?.unwrap();
            assert!(!syntax_error(
                &p,
                &json!({"status":"非正常退出","exit":1,"stderr":"tool unavailable"})
            ));
            assert!(!syntax_error(
                &p,
                &json!({"status":"运行超时","stderr":"SyntaxError"})
            ));
        }
        Ok(())
    }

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
