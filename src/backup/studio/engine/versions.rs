//! Resolve tools through the execution planner, without running version commands.
use super::*;
use crate::backup::{
    hash,
    studio::versions::{Manifest, Task, Tool},
};
use crate::exam::digest;
use std::{collections::BTreeMap, env, path::PathBuf};

// Read version resources without starting the selected compiler outside isolation.
pub(in crate::backup::studio) fn file_version(path: &Path) -> Option<String> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::*;
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: buffers remain live for all three synchronous calls. The root block
    // is copied before its backing storage is dropped.
    unsafe {
        let len = GetFileVersionInfoSizeW(name.as_ptr(), null_mut());
        if len == 0 || len > 16 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u32; (len as usize).div_ceil(4)];
        let buf = data.as_mut_ptr().cast();
        if GetFileVersionInfoW(name.as_ptr(), 0, len, buf) == 0 {
            return None;
        }
        let mut ptr = null_mut();
        let mut bytes = 0;
        if VerQueryValueW(buf, [92u16, 0].as_ptr(), &mut ptr, &mut bytes) == 0
            || ptr.is_null()
            || bytes < size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return None;
        }
        let info = ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (a, b) = (info.dwFileVersionMS, info.dwFileVersionLS);
        Some(format!(
            "{}.{}.{}.{}",
            a >> 16,
            a & 65535,
            b >> 16,
            b & 65535
        ))
    }
}

fn machine() -> Result<String> {
    let os = PathBuf::from(env::var_os("SystemRoot").context("缺少系统目录")?)
        .join("System32/kernel32.dll");
    Ok(digest(serde_json::to_vec(&(
        env::var("COMPUTERNAME")?,
        env::consts::ARCH,
        hash(&os)?,
    ))?))
}

fn toolchain(lang: &str, cache: &mut BTreeMap<PathBuf, String>) -> Result<Tool> {
    let groups: &[&[&str]] = match lang {
        "Python" => &[&["python", "python3"]],
        "Java" => &[&["javac"], &["java"]],
        "C" => &[NATIVE_C],
        "C++" => &[NATIVE_CPP],
        "Solidity" => &[&["solc"], &["node"]],
        _ => anyhow::bail!("未知语言"),
    };
    let mut programs = Vec::new();
    for names in groups {
        let path = crate::backup::studio::environment::execution_path(names)?;
        if path
            .file_name()
            .is_some_and(|v| v.eq_ignore_ascii_case("cl.exe"))
        {
            programs.push(path.with_file_name("link.exe"));
        }
        programs.push(path);
    }
    let mut names = vec![];
    let mut files = vec![];
    for path in programs {
        let mut cmd = Command::new(&path);
        let mut plan = vec![];
        let exe = stage::plan(&mut cmd, Path::new("tools"), &mut plan)?;
        let actual = if plan.is_empty() { &exe } else { &path };
        let name = actual.file_name().context("无效工具名")?.to_string_lossy();
        names.push(match file_version(actual) {
            Some(v) => format!("{name} {v}"),
            None => name.into_owned(),
        });
        if plan.is_empty() {
            plan.push((exe.clone(), PathBuf::from("program")));
            if lang == "Java" {
                let home = exe
                    .parent()
                    .and_then(Path::parent)
                    .context("JDK 目录异常")?;
                for rel in [
                    "release",
                    "bin/server/jvm.dll",
                    "lib/modules",
                    "jre/bin/server/jvm.dll",
                    "jre/lib/rt.jar",
                ] {
                    let p = home.join(rel);
                    if p.try_exists()? {
                        plan.push((p, PathBuf::from(rel)))
                    }
                }
            }
        }
        for (src, dst) in plan {
            let sum = if let Some(s) = cache.get(&src) {
                s.clone()
            } else {
                let s = hash(&src).with_context(|| {
                    format!(
                        "无法读取工具文件 {}",
                        src.file_name().unwrap_or_default().to_string_lossy()
                    )
                })?;
                cache.insert(src.clone(), s.clone());
                s
            };
            files.push((src, dst, sum));
        }
    }
    files.sort();
    files.dedup();
    Ok(Tool {
        names,
        files: files.len(),
        hash: digest(serde_json::to_vec(&files)?),
    })
}

pub(in crate::backup::studio) fn capture(
    languages: &[&str],
    only: Option<&str>,
) -> Result<Manifest> {
    let mut tools = BTreeMap::new();
    let mut cache = BTreeMap::new();
    let mut tasks = vec![];
    for (i, &lang) in languages.iter().enumerate() {
        let src = match lang {
            "Python" => python_source(i),
            "Java" => JAVA,
            "C" => C,
            "C++" => CPP,
            "Solidity" => SOL,
            _ => anyhow::bail!("未知语言"),
        };
        let inputs = match i {
            1 => &INPUTS[..1],
            3 | 7 => &INPUTS[..0],
            _ => &INPUTS[..],
        };
        tasks.push(Task {
            language: lang.into(),
            source: digest(src),
            cases: digest(serde_json::to_vec(&(i, inputs))?),
        });
        if only.is_none_or(|s| s == lang) && !tools.contains_key(lang) {
            tools.insert(
                lang.to_owned(),
                toolchain(lang, &mut cache).with_context(|| format!("{lang} 环境无法核验"))?,
            );
        }
    }
    static ENGINE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        digest(concat!(
            env!("CARGO_PKG_VERSION"),
            include_str!("../engine.rs"),
            include_str!("job.rs"),
            include_str!("local.rs"),
            include_str!("chain.rs"),
            include_str!("chain.cjs"),
            include_str!("hardhat.rs"),
            include_str!("../../../../judge/contract/package-lock.json"),
            include_str!("../../../../judge/contract/node_modules/solc/soljson.js"),
            include_str!("../../../../judge/contract/node_modules/hardhat/package.json"),
            include_str!(concat!(env!("OUT_DIR"), "/hardhat-worker.cjs")),
            include_str!("../../../../judge/contract/reference.json"),
            include_str!("../../../../judge/contract/readonly.json"),
            include_str!("../../../../judge/contract/Box.sol"),
            include_str!("../../../../judge/contract/Counter.sol"),
            include_str!("../../../judge/plan.rs"),
            include_str!("../../../judge/local.rs"),
            include_str!("stage.rs"),
            include_str!("portable.rs"),
            include_str!("isolation.rs"),
            include_str!("disk.rs"),
            include_str!("cleanup.rs"),
            include_str!("../environment.rs"),
            include_str!("../../../judge.rs")
        ))
    });
    Ok(Manifest {
        schema: 1,
        engine: ENGINE.clone(),
        host: machine()?,
        tasks,
        tools,
    })
}
