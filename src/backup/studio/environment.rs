use serde_json::{Value, json};
use std::{
    env,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn locate(names: &[&str]) -> Option<std::path::PathBuf> {
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| {
            p.is_absolute()
                && !p.to_string_lossy().starts_with(r"\\")
                && !p.to_string_lossy().to_lowercase().contains("windowsapps")
        })
        .flat_map(|p| names.iter().map(move |n| p.join(format!("{n}.exe"))))
        .find(|p| p.is_file())
}
#[cfg(windows)]
pub(super) fn execution_path(names: &[&str]) -> anyhow::Result<std::path::PathBuf> {
    if let Some(path) = super::engine::portable::resolve(names)? {
        return Ok(path);
    }
    locate(names)
        .ok_or_else(|| anyhow::anyhow!("未找到 {}，请检查启动环境 PATH", names.join(" / ")))
}

fn probe(names: &[&str]) -> Value {
    #[cfg(windows)]
    match super::engine::portable::resolve(names) {
        Ok(Some(path)) => {
            return json!({"state":"已检测","version":format!("便携 · {}",super::engine::versions::file_version(&path).unwrap_or_else(||"版本未知".into())),"path":path});
        }
        Err(e) => return json!({"state":e.to_string()}),
        Ok(None) => {}
    }
    let Some(path) = locate(names) else {
        return json!({"state":"未找到"});
    };
    let mut cmd = Command::new(&path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let flag = if path
        .file_stem()
        .is_some_and(|n| n.eq_ignore_ascii_case("java") || n.eq_ignore_ascii_case("javac"))
    {
        "-version"
    } else {
        "--version"
    };
    let msvc = path
        .file_stem()
        .is_some_and(|s| s.eq_ignore_ascii_case("cl"));
    if msvc {
        // An inherited CL or _CL_ can inject compile options and source paths.
        cmd.env_remove("CL").env_remove("_CL_");
    } else {
        cmd.arg(flag);
    }
    let Ok(mut child) = cmd
        .current_dir(path.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    else {
        return json!({"state":"启动失败","path":path});
    };
    let start = Instant::now();
    while matches!(child.try_wait(), Ok(None)) && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(40))
    }
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
        return json!({"state":"检测超时","path":path});
    }
    if let Ok(out) = child.wait_with_output()
        && out.status.success()
    {
        let bytes = if out.stdout.is_empty() || (msvc && !out.stderr.is_empty()) {
            out.stderr
        } else {
            out.stdout
        };
        let text = String::from_utf8_lossy(&bytes);
        let version = text
            .lines()
            .find(|s| s.chars().any(|c| c.is_ascii_digit()))
            .unwrap_or_default();
        if !version.is_empty() {
            return json!({"state":"已检测","path":path,"version":version.chars().take(140).collect::<String>()});
        }
    }
    json!({"state":"版本未知","path":path})
}
pub fn scan() -> Value {
    #[cfg(windows)]
    let portable = super::engine::portable::enabled();
    #[cfg(not(windows))]
    let portable = false;
    let targets: [(&str, &[&str]); 7] = [
        ("Java 运行时", &["java"]),
        ("Java 编译器", &["javac"]),
        ("Python", &["python", "python3"]),
        ("C", &["gcc", "clang", "cl"]),
        ("C++", &["g++", "clang++", "cl"]),
        ("Solidity", &["solc"]),
        ("Node.js", &["node"]),
    ];
    let tasks: Vec<_> = targets
        .into_iter()
        .map(|(name, cmd)| {
            std::thread::spawn(
                move || json!({"name":name,"command":cmd.join(" / "),"result":probe(cmd)}),
            )
        })
        .collect();
    json!({"portable":portable,"tools":tasks.into_iter().filter_map(|t|t.join().ok()).collect::<Vec<_>>()})
}
