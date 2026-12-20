//! Stage only trusted local tools for built-in fixtures. Never edit installation ACLs.
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};
type Files = Vec<(PathBuf, PathBuf)>;
fn collect(
    files: &mut Files,
    src: &Path,
    dst: &Path,
    extensions: &[&str],
    recursive: bool,
) -> Result<()> {
    for entry in fs::read_dir(src)? {
        let e = entry?;
        let meta = e.metadata()?;
        if meta.file_attributes() & 0x400 != 0 {
            continue;
        }
        let target = dst.join(e.file_name());
        if meta.is_dir()
            && recursive
            && !matches!(
                e.file_name().to_str(),
                Some(
                    "__pycache__"
                        | "site-packages"
                        | "test"
                        | "tests"
                        | "idlelib"
                        | "tkinter"
                        | "ensurepip"
                )
            )
        {
            collect(files, &e.path(), &target, extensions, true)?;
        } else if meta.is_file()
            && extensions.contains(
                &e.path()
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .as_str(),
            )
        {
            files.push((e.path(), target));
        }
    }
    Ok(())
}
// A user-writable JDK is not necessarily readable by an AppContainer.
// Copy its runtime into the same private read-only tree as the other tools.
pub(super) fn jdk(home: &Path, tools: &Path, files: &mut Files) -> Result<()> {
    for (sub, ext) in [
        ("bin", &["dll"][..]),
        (
            "lib",
            &["", "cfg", "dat", "jar", "sym", "properties", "policy"][..],
        ),
        (
            "conf",
            &["", "properties", "policy", "security", "cfg", "conf"][..],
        ),
    ] {
        collect(files, &home.join(sub), &tools.join(sub), ext, true)?;
    }
    for rel in ["release", "bin/java.exe", "bin/javac.exe"] {
        files.push((home.join(rel), tools.join(rel)));
    }
    Ok(())
}

pub(super) fn prepare(cmd: &mut Command, tools: &Path) -> Result<PathBuf> {
    let mut files = Vec::new();
    let exe = plan(cmd, tools, &mut files)?;
    for (src, target) in files {
        fs::create_dir_all(target.parent().context("缺少工具目录")?)?;
        super::disk::copy(src, target)?;
    }
    Ok(exe)
}
pub(super) fn plan(cmd: &mut Command, tools: &Path, files: &mut Files) -> Result<PathBuf> {
    let exe = PathBuf::from(cmd.get_program());
    let dir = exe.parent().context("缺少工具路径")?;
    let name = exe.file_name().context("缺少程序名")?;
    let dst = tools.join(name);
    match name.to_string_lossy().to_ascii_lowercase().as_str() {
        "java.exe" | "javac.exe" if dir.ends_with("javapath") => {
            let base = PathBuf::from(env::var_os("ProgramFiles").context("缺少 ProgramFiles")?)
                .join("Java");
            let mut jdks = fs::read_dir(base)?
                .flatten()
                .map(|e| e.path().join("bin"))
                .filter(|p| p.join("javac.exe").is_file() && p.join("java.exe").is_file());
            let bin = jdks.next().context("请将 JDK 的 bin 目录加入 PATH")?;
            ensure!(
                jdks.next().is_none(),
                "检测到多个 JDK，请把选定的 bin 放在 PATH 最前"
            );
            return Ok(bin.join(name));
        }
        "java.exe" | "javac.exe" if super::portable::enabled() => {
            jdk(dir.parent().context("缺少 JDK 目录")?, tools, files)?;
            return Ok(tools.join("bin").join(name));
        }
        "python.exe" | "python3.exe" => {
            collect(files, dir, tools, &["dll"], false)?;
            let lib = dir.join("Lib");
            let out = tools.join("Lib");
            collect(files, &lib, &out, &["py"], false)?;
            for sub in [
                "encodings",
                "re",
                "collections",
                "importlib",
                "json",
                "urllib",
            ] {
                collect(files, &lib.join(sub), &out.join(sub), &["py"], false)?;
            }
            collect(
                files,
                &dir.join("DLLs"),
                &tools.join("DLLs"),
                &["dll", "pyd"],
                false,
            )?;
            files.push((exe.clone(), dst.clone()));
        }
        "node.exe" => {
            let edr = if super::portable::enabled() {
                dir.join("edr.node")
            } else {
                env::var_os("EXAMJUDGE_EDR").map(PathBuf::from).unwrap_or(env::current_dir()?.join("judge/contract/node_modules/@nomicfoundation/edr-win32-x64-msvc/edr.win32-x64-msvc.node"))
            };
            ensure!(
                crate::backup::hash(&edr).context("缺少本地链 EDR 0.11.3")?
                    == "eacb0e1abfa34fd18df6cc6b3b339503e6e37bdf371df53d5aa17754126d3432",
                "EDR 版本不匹配"
            );
            files.push((edr, tools.join("edr.node")));
            files.push((exe.clone(), dst.clone()));
        }
        "solc.exe" => {
            files.push((exe.clone(), dst.clone()));
        }
        "cl.exe" | "link.exe" => {
            collect(files, dir, tools, &["dll"], false)?;
            files.push((exe.clone(), dst.clone()));
            // MSVC installs localized diagnostics under decimal Windows LCIDs.
            // Use the same resources for the frozen manifest and the sandbox.
            let before = files.len();
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let name = entry.file_name();
                if name.to_str().is_some_and(|s| s.parse::<u16>().is_ok())
                    && entry.file_type()?.is_dir()
                    && entry.metadata()?.file_attributes() & 0x400 == 0
                {
                    collect(files, &entry.path(), &tools.join(name), &["dll"], false)?;
                }
            }
            ensure!(files.len() > before, "缺少 MSVC 语言资源 DLL");
            let key = if name.eq_ignore_ascii_case("link.exe") {
                "LIB"
            } else {
                "INCLUDE"
            };
            let mut paths = vec![];
            let sources = if super::portable::enabled() {
                let mut paths = Vec::new();
                for entry in fs::read_dir(dir)? {
                    let path = entry?.path();
                    if let Some(i) = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .and_then(|n| n.strip_prefix(key))
                        .and_then(|i| i.parse::<usize>().ok())
                    {
                        paths.push((i, path));
                    }
                }
                paths.sort();
                paths.into_iter().map(|(_, p)| p).collect::<Vec<_>>()
            } else {
                env::split_paths(&env::var_os(key).context("请加载 MSVC 编译环境")?).collect()
            };
            for (i, src) in sources.into_iter().enumerate() {
                ensure!(
                    src.is_absolute() && !src.to_string_lossy().starts_with(r"\\"),
                    "无效的工具链路径"
                );
                let target = tools.join(format!("{key}{i}"));
                let begin = files.len();
                if key == "LIB" {
                    for file in [
                        "libcmt.lib",
                        "libcpmt.lib",
                        "libvcruntime.lib",
                        "libucrt.lib",
                        "kernel32.lib",
                        "oldnames.lib",
                        "uuid.lib",
                    ] {
                        if src.join(file).is_file() {
                            files.push((src.join(file), target.join(file)));
                        }
                    }
                } else if src.join("vcruntime.h").exists() || src.join("stdio.h").exists() {
                    collect(files, &src, &target, &["", "h", "hpp", "inl", "inc"], true)?;
                }
                if files.len() > begin {
                    paths.push(target);
                }
            }
            ensure!(!paths.is_empty(), "缺少 MSVC {key}");
            cmd.env(key, env::join_paths(paths)?);
            cmd.env("PATH", tools);
        }
        _ => return Ok(exe),
    }
    Ok(dst)
}
