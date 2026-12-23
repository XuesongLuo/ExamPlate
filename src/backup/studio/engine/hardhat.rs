//! Compiler and Hardhat Network run in separate zero-capability AppContainers.
//! Only fixed tool files touch disk. Sources, AST and test results use bounded pipes.
use super::*;
use crate::coding::Code;
use std::collections::BTreeMap;

const WORKER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hardhat-worker.cjs"));
const HELPER: &[u8] = include_bytes!("../../../../judge/contract/node_modules/solc/soljson.js");

fn sources(q: &Code, text: &str) -> Result<BTreeMap<String, Value>> {
    let mut files = BTreeMap::new();
    if q.mode == "多文件项目" {
        let mut edits: BTreeMap<String, String> = serde_json::from_str(text)?;
        for file in &q.files {
            let content = if file.editable {
                edits.remove(&file.path).context("缺少项目源码")?
            } else {
                file.source.clone()
            };
            files.insert(file.path.clone(), json!({"content":content}));
        }
        ensure!(edits.is_empty(), "额外的项目文件");
    } else {
        files.insert("contracts/Answer.sol".into(), json!({"content":text}));
    }
    Ok(files)
}

pub(crate) fn run(q: &Code, text: &str, seconds: u32, memory: u32) -> Result<Value> {
    q.check(0, false).map_err(anyhow::Error::msg)?;
    let test = q.contract_test.as_ref().context("缺少合约脚本")?;
    let input = json!({"language":"Solidity","sources":sources(q,text)?,"settings":{
        "evmVersion":"cancun","outputSelection":{"*":{"":["ast"],"*":["abi","evm.bytecode.object"]}}
    }});
    chain::with_workspace(|root| {
        let dir = root.join("compile");
        fs::create_dir(&dir)?;
        let mut cmd = tool(&["solc"], &dir)?;
        cmd.args(["--standard-json", "--no-import-callback"]);
        let mut build = job::contract(
            cmd,
            &serde_json::to_vec(&input)?,
            Duration::from_secs(30),
            1024,
            true,
        )?;
        let output: Value = serde_json::from_str(&build.stdout)?;
        build.stdout.clear();
        build.stderr.clear();
        cleanup::CHECKS.confirm(cleanup::remove(&dir))?;
        let errors = output["errors"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|e| e["severity"] == "error");
        if let Some(e) = errors {
            let kind = e["type"].as_str().unwrap_or_default();
            ensure!(
                matches!(
                    kind,
                    "ParserError"
                        | "SyntaxError"
                        | "DeclarationError"
                        | "TypeError"
                        | "CompilerError"
                        | "DocstringParsingError"
                ),
                "编译器异常"
            );
            build.status = "编译错误";
            return Ok(
                json!({"build":build,"diagnostic":format!("Solidity {kind} · 字节偏移 {}",e["sourceLocation"]["start"]),"cases":[]}),
            );
        }
        let mut targets = output["contracts"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
            .filter_map(|unit| unit.get(&test.target));
        if targets
            .next()
            .and_then(|a| a["evm"]["bytecode"]["object"].as_str())
            .is_none_or(str::is_empty)
            || targets.next().is_some()
        {
            build.status = "编译错误";
            return Ok(
                json!({"build":build,"diagnostic":"目标合约缺失、重复或不可部署","cases":[]}),
            );
        }
        let dir = root.join("group-0");
        fs::create_dir(&dir)?;
        fs::write(dir.join("worker.cjs"), WORKER)?;
        fs::write(
            dir.join("package.json"),
            include_bytes!("../../../../judge/contract/node_modules/hardhat/package.json"),
        )?;
        fs::write(dir.join("helper-solc.cjs"), HELPER)?;
        let mut cmd = tool(&["node"], &dir)?;
        cmd.args([
            "--no-global-search-paths",
            "--preserve-symlinks",
            "--preserve-symlinks-main",
            "--no-warnings",
            "--experimental-vm-modules",
            "--max-old-space-size=256",
            "worker.cjs",
        ]);
        let payload = serde_json::to_vec(&json!({"test":test,"output":output}))?;
        let mut out = job::contract(
            cmd,
            &payload,
            Duration::from_secs(seconds.into()),
            memory as usize,
            false,
        )?;
        let rows: Vec<Value> = serde_json::from_str(&out.stdout)?;
        out.stderr.clear();
        ensure!(rows.len() == test.rules.len(), "测试项数量不符");
        let mut cases = Vec::new();
        for (row, id) in rows.iter().zip(&test.rules) {
            ensure!(row["id"] == *id, "评分项不符");
            let (pass, msg) = match row["status"].as_str() {
                Some("pass") => (true, "测试通过"),
                Some("assert") => (false, "断言未通过"),
                Some("revert") => (false, "合约调用意外回滚"),
                _ => anyhow::bail!("无效的脚本结果"),
            };
            out.stdout = if pass { "PASS" } else { "FAIL" }.into();
            cases.push(json!({"out":out,"detail":format!("{id} · {msg}")}));
        }
        Ok(json!({"build":build,"cases":cases}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires Windows AppContainer, Hardhat, solc and Node"]
    fn isolated_hardhat() -> Result<()> {
        let mut q = Code {
            mode: "独立编程".into(),
            language: "Solidity".into(),
            version: "0.8.30".into(),
            ..Default::default()
        };
        let rules = vec!["R1".to_string(), "R2".to_string()];
        q.rubric = rules
            .iter()
            .map(|r| crate::coding::Criterion {
                name: r.clone(),
                points: 500,
                guide: String::new(),
                public: false,
            })
            .collect();
        q.contract_test=Some(crate::coding::ContractTest{target:"Counter".into(),filename:"Counter.test.ts".into(),rules,
            source:r#"import {ethers} from 'hardhat'
            import {expect} from 'chai'
            let c:any
            beforeEach(async()=>{c=await ethers.deployContract('Counter')})
            it('R1',async()=>{expect(await c.count()).to.equal(0n)})
            it('R2',async()=>{await (await c.increment()).wait();expect(await c.count()).to.equal(1n)})"#.into()});
        let source = include_str!("../../../../judge/contract/Counter.sol");
        for (src, expected) in [
            (source.into(), "PASS"),
            (source.replace("++count", "count += 2"), "FAIL"),
        ] {
            let v = run(&q, &src, 15, 768)?;
            assert_eq!(v["cases"][0]["out"]["stdout"], "PASS");
            assert_eq!(v["cases"][1]["out"]["stdout"], expected);
        }
        let script = &mut q.contract_test.as_mut().unwrap().source;
        *script = "it('R1',()=>{});it('R1',()=>{})".into();
        assert!(run(&q, source, 15, 768).is_err());
        q.contract_test.as_mut().unwrap().source = "while(true){}".into();
        assert!(
            run(&q, source, 2, 768)
                .unwrap_err()
                .to_string()
                .contains("超时")
        );
        Ok(())
    }
}
