//! Per-group volatile EVM. Sources and bytecode only travel through pipes.
use super::*;
use crate::coding::Code;
use std::{collections::BTreeMap, env, os::windows::fs::MetadataExt, path::PathBuf};

const BOX: &str = include_str!("../../../../judge/contract/Box.sol");
const REF: &str = include_str!("../../../../judge/contract/reference.json");
const READONLY: &str = include_str!("../../../../judge/contract/readonly.json");
const GROUPS: [&str; 6] = [
    "deploy",
    "register",
    "task",
    "permission",
    "redeem",
    "event",
];
const BOX_FILE: &str = "contracts/Box.sol";
type Sources = BTreeMap<String, String>;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Program {
    Box,
    Points,
    MissingPermission,
    Invalid,
}
fn sources(program: Program) -> Result<Sources> {
    if program == Program::Box {
        return Ok([(BOX_FILE.to_owned(), BOX.to_owned())].into());
    }
    let mut files: Sources = serde_json::from_str(REF)?;
    let student = files
        .get_mut("contracts/StudentManager.sol")
        .context("缺少积分合约")?;
    match program {
        Program::MissingPermission => {
            *student = student.replace("require(msg.sender==reward);", "")
        }
        Program::Invalid => {
            *student = "pragma solidity ^0.8.20; contract StudentManager { uint x = ; }".into()
        }
        _ => {}
    }
    Ok(files)
}
pub(crate) fn select(q: &Code, text: &str) -> Result<Option<Program>> {
    let normalized = text.replace("\r\n", "\n");
    if q.mode == "独立编程" {
        return Ok((normalized.trim_end() == BOX.trim_end()).then_some(Program::Box));
    }
    if q.mode != "多文件项目" {
        return Ok(None);
    }
    let Ok(mut proposed) = serde_json::from_str::<Sources>(&normalized) else {
        return Ok(None);
    };
    for s in proposed.values_mut() {
        *s = s.replace("\r\n", "\n");
    }
    for p in [
        Program::Box,
        Program::Points,
        Program::MissingPermission,
        Program::Invalid,
    ] {
        let edit = sources(p)?;
        if proposed != edit {
            continue;
        }
        let fixed: Sources = if p == Program::Box {
            Sources::new()
        } else {
            serde_json::from_str(READONLY)?
        };
        if q.files.len() == fixed.len() + edit.len()
            && q.files.iter().all(|f| {
                if f.editable {
                    edit.contains_key(&f.path)
                } else {
                    fixed.get(&f.path) == Some(&f.source.replace("\r\n", "\n"))
                }
            })
        {
            return Ok(Some(p));
        }
    }
    Ok(None)
}

const OWNER: &[u8] = b"ExamJudge volatile chain v1";
fn workspace() -> Result<PathBuf> {
    let base = env::current_exe()?
        .parent()
        .context("程序目录错误")?
        .join("ExamJudgeData");
    fs::create_dir_all(&base)?;
    ensure!(
        base.symlink_metadata()?.file_attributes() & 0x400 == 0,
        "工作目录不能为链接"
    );
    Ok(base.join("solidity-work-v1"))
}
fn sweep(root: &Path) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    ensure!(
        root.symlink_metadata()?.file_attributes() & 0x400 == 0,
        "合约目录不能为链接"
    );
    let owner = root.join("owner");
    if fs::read_dir(root)?.next().is_none() {
        return Ok(fs::remove_dir(root)?);
    }
    ensure!(
        owner.symlink_metadata()?.file_attributes() & 0x400 == 0 && fs::read(&owner)? == OWNER,
        "未识别的合约工作目录"
    );
    let mut dirs = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("合约工作目录异常")?;
        let meta = entry.metadata()?;
        ensure!(meta.file_attributes() & 0x400 == 0, "合约工作目录包含链接");
        if matches!(name, "owner" | "active-profile") && meta.is_file() {
            continue;
        }
        ensure!(
            meta.is_dir()
                && (name == "compile"
                    || name
                        .strip_prefix("group-")
                        .and_then(|s| s.parse::<usize>().ok())
                        .is_some_and(|n| n < 64)),
            "发现未知文件，保留现场"
        );
        dirs.push(entry.path());
    }
    isolation::recover(root)?;
    // Retain ownership and recovery information until every tool copy is gone.
    for dir in dirs {
        cleanup::remove(&dir)?;
    }
    let active = root.join("active-profile");
    if active.try_exists()? {
        fs::remove_file(active)?;
    }
    fs::remove_file(owner)?;
    fs::remove_dir(root)?;
    ensure!(!root.try_exists()?, "合约工作区仍存在");
    Ok(())
}
pub(crate) fn recover_startup() -> Result<()> {
    cleanup::CHECKS.confirm(workspace().and_then(|root| sweep(&root)))
}

pub(crate) fn run(p: Program, groups: &[String], seconds: u32, memory: u32) -> Result<Value> {
    ready()?;
    ensure!(
        !groups.is_empty()
            && groups.iter().all(|g| if p == Program::Box {
                g == "storage"
            } else {
                GROUPS.contains(&g.as_str())
            }),
        "未知合约断言组"
    );
    let root = workspace()?;
    cleanup::CHECKS.confirm(sweep(&root))?;
    fs::create_dir(&root)?;
    let result = (|| {
        fs::write(root.join("owner"), OWNER)?;
        execute_groups(&root, p, groups, seconds, memory)
    })();
    cleanup::CHECKS.confirm(sweep(&root))?;
    result
}

fn execute_groups(
    root: &Path,
    p: Program,
    groups: &[String],
    seconds: u32,
    memory: u32,
) -> Result<Value> {
    let mut files = sources(p)?;
    if p != Program::Box {
        files.extend(serde_json::from_str::<Sources>(READONLY)?)
    }
    let source: BTreeMap<_, _> = files
        .into_iter()
        .map(|(k, v)| (k, json!({"content":v})))
        .collect();
    let input = json!({"language":"Solidity","sources":source,"settings":{"evmVersion":"cancun",
        "optimizer":{"enabled":true,"runs":200},"outputSelection":{"*":{"*":["evm.bytecode.object"]}}}});
    let dir = root.join("compile");
    fs::create_dir(&dir)?;
    let mut cmd = tool(&["solc"], &dir)?;
    cmd.args(["--standard-json", "--no-import-callback"]);
    let mut build = job::run(
        cmd,
        &serde_json::to_vec(&input)?,
        Duration::from_secs(30),
        1024,
    )?;
    ensure!(
        build.isolated && build.exit == Some(0) && build.status == "正常退出",
        "合约编译器异常"
    );
    let output: Value = serde_json::from_str(&build.stdout)?;
    build.stdout.clear();
    if let Some(error) = output["errors"]
        .as_array()
        .and_then(|rows| rows.iter().find(|e| e["severity"] == "error"))
    {
        ensure!(
            p == Program::Invalid
                && error["type"] == "ParserError"
                && error["sourceLocation"]["file"] == "contracts/StudentManager.sol",
            "合约编译环境异常"
        );
        build.status = "编译错误";
        return Ok(
            json!({"build":build,"diagnostic":format!("contracts/StudentManager.sol · 语法错误，字节偏移 {}",error["sourceLocation"]["start"]),"cases":[]}),
        );
    }
    ensure!(p != Program::Invalid, "编译器未发现预期语法错误");
    let names: &[&str] = if p == Program::Box {
        &["Box"]
    } else {
        &["StudentManager", "TaskManager", "RewardManager"]
    };
    let mut code = BTreeMap::new();
    for &name in names {
        let data =
            output["contracts"][format!("contracts/{name}.sol")][name]["evm"]["bytecode"]["object"]
                .as_str()
                .context("缺少合约字节码")?;
        ensure!(
            !data.is_empty()
                && data.len().is_multiple_of(2)
                && data.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效字节码"
        );
        code.insert(name, data);
    }
    let mut cases = vec![];
    for (i, group) in groups.iter().enumerate() {
        let dir = root.join(format!("group-{i}"));
        fs::create_dir(&dir)?;
        fs::write(dir.join("chain.cjs"), include_str!("chain.cjs"))?;
        let mut cmd = tool(&["node"], &dir)?;
        cmd.args([
            "--no-global-search-paths",
            "--preserve-symlinks",
            "--preserve-symlinks-main",
            "--max-old-space-size=96",
            "chain.cjs",
        ]);
        let input = serde_json::to_vec(&json!({"group":group,"code":code}))?;
        let mut out = job::run(
            cmd,
            &input,
            Duration::from_secs(seconds.into()),
            memory as usize,
        )?;
        #[cfg(test)]
        eprintln!("{} {} {:?} {}", group, out.status, out.exit, out.stderr);
        ensure!(
            out.isolated && out.exit == Some(0) && out.status == "正常退出",
            "本地链运行失败，请检查运行库或资源限制"
        );
        let v: Value = serde_json::from_str(&out.stdout)?;
        let ok = v["ok"].as_bool().context("缺少断言结果")?;
        let detail = v["detail"].as_str().context("缺少断言说明")?;
        ensure!(detail.len() <= 512, "断言说明过长");
        out.stdout = if ok { "PASS" } else { "FAIL" }.to_owned();
        cases.push(json!({"name":group,"out":out,"expected":"PASS","status":detail,"detail":detail,"ok":ok}));
        cleanup::CHECKS.confirm(cleanup::remove(&dir))?;
    }
    Ok(
        json!({"build":build,"cases":cases,"passed":cases.iter().all(|v|v["ok"]==true),"status":"合约测试结束，内存链已销毁"}),
    )
}
pub(super) fn selftest() -> Result<Value> {
    let mut single = run(Program::Box, &["storage".into()], 10, 512)?;
    let groups = GROUPS.map(String::from);
    let project = run(Program::Points, &groups, 10, 512)?;
    let missing = run(Program::MissingPermission, &["permission".into()], 10, 512)?;
    let negative = &missing["cases"][0];
    ensure!(
        negative["ok"] == false
            && negative["detail"]
                .as_str()
                .is_some_and(|s| s.contains("应回滚却成功")),
        "权限反例未正确识别"
    );
    let rows = single["cases"].as_array_mut().unwrap();
    rows.extend(project["cases"].as_array().unwrap().clone());
    let mut row = negative.clone();
    row["name"] = json!("缺少权限检查的反例");
    row["expected"] = json!("FAIL");
    row["ok"] = json!(true);
    rows.push(row);
    let passed = rows.iter().all(|c| c["ok"] == true);
    single["passed"] = json!(passed);
    single["status"] = json!(if passed {
        "部署、断言与回滚通过，内存链已销毁"
    } else {
        "合约断言未通过"
    });
    Ok(single)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_cleanup_retries_without_deleting_foreign_files() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let parent = tempfile::tempdir()?;
        let root = parent.path().join("solidity-work-v1");
        fs::create_dir(&root)?;
        fs::write(root.join("owner"), OWNER)?;
        let foreign = root.join("marks.db");
        fs::write(&foreign, b"preserve")?;
        assert!(sweep(&root).is_err());
        assert_eq!(fs::read(&foreign)?, b"preserve");
        fs::remove_file(foreign)?;
        let dir = root.join("group-0");
        fs::create_dir(&dir)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(dir.join("edr.node"))?;
        assert!(sweep(&root).is_err());
        assert!(root.join("owner").exists());
        drop(lock);
        sweep(&root)?;
        assert!(!root.exists());
        Ok(())
    }
    #[test]
    #[ignore = "requires Windows AppContainer, solc, node and EDR"]
    fn volatile_chain() -> Result<()> {
        let v = selftest()?;
        assert_eq!(v["passed"], true, "{v}");
        let invalid = run(Program::Invalid, &["deploy".into()], 10, 512)?;
        assert_eq!(invalid["build"]["status"], "编译错误");
        assert!(!workspace()?.exists());
        Ok(())
    }
}
