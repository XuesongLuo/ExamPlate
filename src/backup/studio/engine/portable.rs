//! Resolve trusted tool snapshots from the application directory, never from the exam.
use super::*;
use crate::backup::hash;
use std::{collections::BTreeMap, env, os::windows::fs::MetadataExt, path::PathBuf};

const KEY: &str = "EXAMJUDGE_TOOLS";
// The offline build pins each manifest independently so one damaged language
// does not prevent manual grading or change the tools selected for another.
const PINS: Option<&str> = option_env!("EXAMJUDGE_MANIFEST_PINS");

fn base() -> Result<Option<PathBuf>> {
    let exe = env::current_exe()?;
    let sibling = exe.parent().context("缺少程序目录")?.join("Toolchains");
    if PINS.is_some() {
        return Ok(Some(sibling));
    }
    if let Some(path) = env::var_os(KEY) {
        return Ok(Some(path.into()));
    }
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("ExamJudge.exe"))
    {
        match fs::symlink_metadata(&sibling) {
            Ok(_) => return Ok(Some(sibling)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(None)
}

pub(in crate::backup::studio) fn enabled() -> bool {
    !matches!(base(), Ok(None))
}

fn files(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) -> Result<()> {
    ensure!(
        dir.symlink_metadata()?.file_attributes() & 0x400 == 0,
        "工具包不能包含重解析点"
    );
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let p = entry.path();
        let meta = entry.metadata()?;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "工具包不能包含重解析点"
        );
        if meta.is_dir() {
            files(root, &p, out)?;
        } else {
            let rel = p.strip_prefix(root)?;
            if rel != Path::new("manifest.json") {
                out.insert(rel.to_owned(), hash(&p)?);
            }
        }
    }
    Ok(())
}

fn inventory(root: &Path, kind: &str) -> Result<Value> {
    let mut sums = BTreeMap::new();
    files(root, root, &mut sums)?;
    let mut versions = BTreeMap::new();
    for path in sums
        .keys()
        .filter(|p| p.extension().is_some_and(|e| e == "exe"))
    {
        versions.insert(path, versions::file_version(&root.join(path)));
    }
    ensure!(!versions.is_empty(), "工具包缺少程序");
    Ok(
        json!({"schema":1,"kind":kind,"versions":versions,"sha256":sums,
        "redistribution":"未审核，仅限内部验证，勿对外分发"}),
    )
}

pub(crate) fn prepare(kind: &str, base: &Path) -> Result<()> {
    ensure!(!enabled(), "准备工具包前请移除 EXAMJUDGE_TOOLS");
    let names: &[&str] = match kind {
        "python" => &["python"],
        "java" => &["javac"],
        "msvc" => &["cl", "link"],
        "solc" => &["solc"],
        "chain" => &["node"],
        _ => anyhow::bail!("请选择 python、java、msvc、solc 或 chain"),
    };
    let root = env::current_dir()?.join(base);
    ensure!(!root.to_string_lossy().starts_with(r"\\"), "请使用本机目录");
    fs::create_dir_all(&root)?;
    let dest = root.join(kind);
    ensure!(!dest.try_exists()?, "目标语言目录已存在，请使用新目录");
    let tmp = tempfile::tempdir_in(&root)?;
    let mut plan = Vec::new();
    for name in names {
        let path = if *name == "link" {
            locate(&["cl"])
                .context("缺少 cl")?
                .with_file_name("link.exe")
        } else {
            locate(&[name]).with_context(|| format!("缺少 {name}"))?
        };
        let exe = stage::plan(&mut Command::new(path), tmp.path(), &mut plan)?;
        if kind == "java" {
            stage::jdk(
                exe.parent().and_then(Path::parent).context("缺少 JDK")?,
                tmp.path(),
                &mut plan,
            )?;
        }
    }
    plan.sort();
    plan.dedup();
    for (src, dst) in plan {
        fs::create_dir_all(dst.parent().context("缺少目标目录")?)?;
        disk::copy(src, dst)?;
    }
    let manifest = inventory(tmp.path(), kind)?;
    fs::write(
        tmp.path().join("manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    fs::rename(tmp.path(), &dest)?;
    println!("已准备 {} {}", dest.display(), manifest["versions"]);
    Ok(())
}

pub(in crate::backup::studio) fn resolve(names: &[&str]) -> Result<Option<PathBuf>> {
    let Some(base) = base()? else {
        return Ok(None);
    };
    let (kind, rel) = match names.first().copied() {
        Some("java") => ("java", "bin/java.exe"),
        Some("javac") => ("java", "bin/javac.exe"),
        Some("python") => ("python", "python.exe"),
        Some("gcc" | "g++") => ("msvc", "cl.exe"),
        Some("node") => ("chain", "node.exe"),
        Some("solc") => ("solc", "solc.exe"),
        _ => return Ok(None),
    };
    ensure!(
        base.is_absolute() && !base.to_string_lossy().starts_with(r"\\"),
        "请配置本机绝对路径 EXAMJUDGE_TOOLS"
    );
    let root = base.join(kind);
    let file = root.join("manifest.json");
    for p in [&base, &root, &file] {
        let meta = p
            .symlink_metadata()
            .with_context(|| format!("缺少 {kind} 便携工具包，请完整解压"))?;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "工具包不能包含重解析点"
        );
    }
    let data = fs::read(file)?;
    if let Some(pins) = PINS {
        let expected = format!("{kind}={}", crate::exam::digest(&data));
        ensure!(
            pins.split(';').any(|v| v == expected),
            "{kind} 工具清单与程序不匹配，请重新解压"
        );
    }
    let manifest: Value = serde_json::from_slice(&data)?;
    let actual = inventory(&root, kind)?;
    ensure!(
        ["schema", "kind", "versions", "sha256"]
            .iter()
            .all(|k| manifest[*k] == actual[*k])
            && root.join(rel).is_file(),
        "{kind} 工具包完整性核验失败"
    );
    Ok(Some(root.join(rel)))
}
