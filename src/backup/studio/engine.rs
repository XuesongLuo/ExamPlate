//! Archived submissions run only through fixed compilers and isolated case jobs.
pub(crate) mod chain;
mod cleanup;
pub(crate) mod hardhat;
pub(crate) mod local;
pub(super) fn ready() -> Result<()> {
    cleanup::CHECKS.ready()
}
mod disk;
pub(crate) mod isolation;
mod job;
pub(crate) mod portable;
mod stage;
pub(super) mod versions;
use super::environment::locate;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, time::Duration};

fn tool(names: &[&str], dir: &Path) -> Result<Command> {
    let exe = crate::backup::studio::environment::execution_path(names)?;
    let mut cmd = Command::new(exe);
    cmd.current_dir(dir);
    Ok(cmd)
}
fn compare(status: &'static str, actual: &str, expected: &str) -> &'static str {
    if status != "正常退出" {
        return status;
    }
    if crate::judge::normalized(actual) == crate::judge::normalized(expected) {
        "通过"
    } else if actual.is_empty() {
        "无输出"
    } else {
        "输出错误"
    }
}
const PY: &str = r#"import sys
a,b=map(int,sys.stdin.read().split())
print(a+b)
"#;
const JAVA: &str = r#"public class Main {
 public static void main(String[] args){
  java.util.Scanner s=new java.util.Scanner(System.in);
  System.out.println(s.nextInt()+s.nextInt());
 }
}"#;
const C: &str = r#"#include <stdio.h>
int main(void){int a,b;if(scanf("%d%d",&a,&b)!=2)return 2;printf("%d\n",a+b);return 0;}"#;
const CPP: &str = r#"#include <iostream>
int main(){int a,b;std::cin>>a>>b;std::cout<<a+b<<std::endl;}"#;
const SOL: &str = "// SPDX-License-Identifier: MIT\npragma solidity >=0.8.0 <0.9.0;\ncontract Sum {function add(uint a,uint b) external pure returns(uint){return a+b;}}";
fn python_source(fixture: usize) -> &'static str {
    match fixture {
        1 => {
            "import subprocess,sys,time\nsubprocess.Popen([sys.executable,'-I','-S','-c','import time;time.sleep(30)'])\nprint(5,flush=True)\ntime.sleep(30)"
        }
        2 => "print(4)",
        3 => "if :",
        8 => "pass",
        9 => "print(5,flush=True)\nwhile True: pass",
        _ => PY,
    }
}
const INPUTS: [(&str, &str); 2] = [("2 3\n", "5"), ("-8 3\n", "-5")];
const NATIVE_C: &[&str] = &["gcc", "clang", "cl"];
const NATIVE_CPP: &[&str] = &["g++", "clang++", "cl"];
fn builtin(lang: &str, fixture: usize) -> Result<&'static str> {
    Ok(match lang {
        "python" => python_source(fixture),
        "java" => JAVA,
        "c" => C,
        "cpp" => CPP,
        "solidity" => SOL,
        _ => anyhow::bail!("未知语言"),
    })
}

// The caller selects the source. Filenames, entry points and flags are fixed here.
fn compiler(lang: &str, dir: &Path, source: &str) -> Result<Command> {
    let mut cmd = match lang {
        "python" => {
            fs::write(dir.join("main.py"), source)?;
            let mut c = tool(&["python", "python3"], dir)?;
            c.args([
                "-I",
                "-S",
                "-c",
                "import py_compile;py_compile.compile('main.py','scratch/main.pyc',doraise=True)",
            ]);
            c
        }
        "java" => {
            fs::write(dir.join("Main.java"), source)?;
            let mut c = tool(&["javac"], dir)?;
            c.args([
                "-J-Xmx128m",
                "-J-XX:+UseSerialGC",
                "-XDrawDiagnostics",
                "-proc:none",
                "-encoding",
                "UTF-8",
                "-Xlint:-options",
                "-source",
                "17",
                "-target",
                "17",
                "-d",
                "scratch",
                "Main.java",
            ]);
            c
        }
        "c" | "cpp" => {
            let cpp = lang == "cpp";
            let file = if cpp { "main.cpp" } else { "main.c" };
            fs::write(dir.join(file), source)?;
            let mut c = tool(if cpp { NATIVE_CPP } else { NATIVE_C }, dir)?;
            if Path::new(c.get_program())
                .file_stem()
                .is_some_and(|v| v.eq_ignore_ascii_case("cl"))
            {
                c.args([
                    "/nologo",
                    "/EHsc",
                    "/utf-8",
                    if cpp { "/std:c++17" } else { "/std:c17" },
                    if cpp { "../main.cpp" } else { "../main.c" },
                    "/Fomain.obj",
                    "/c",
                ]);
            } else {
                c.args([
                    if cpp { "-std=c++17" } else { "-std=c17" },
                    file,
                    "-o",
                    "scratch/probe.exe",
                ]);
            }
            c
        }
        "solidity" => {
            let mut c = tool(&["solc"], dir)?;
            c.args(["--standard-json", "--no-import-callback"]);
            c
        }
        _ => anyhow::bail!("未知自检项目"),
    };
    cmd.current_dir(dir);
    Ok(cmd)
}
fn execute(
    lang: &str,
    dir: &Path,
    fixture: usize,
    control: Option<&super::queue::Control>,
) -> Result<Value> {
    execute_plan(
        lang,
        dir,
        builtin(lang, fixture)?,
        control,
        &Plan {
            student: false,
            cases: if fixture == 1 { &INPUTS[..1] } else { &INPUTS },
            seconds: 3,
            memory: 512,
        },
    )
}
struct Plan<'a> {
    student: bool,
    cases: &'a [(&'a str, &'a str)],
    seconds: u64,
    memory: usize,
}
// A single Main.java may emit helpers and nested classes. Never transfer
// arbitrary scratch files or follow reparse points into a case directory.
fn copy_classes(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let mut count = 0;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        if src.extension().is_some_and(|e| e == "class") {
            let meta = entry.metadata()?;
            count += 1;
            ensure!(
                count <= 256 && meta.is_file() && meta.file_attributes() & 0x400 == 0,
                "Java 编译产物异常"
            );
            disk::copy(src, to.join(entry.file_name()))?;
        }
    }
    ensure!(to.join("Main.class").is_file(), "缺少 Main.class");
    Ok(())
}

fn execute_plan(
    lang: &str,
    dir: &Path,
    source: &str,
    control: Option<&super::queue::Control>,
    plan: &Plan<'_>,
) -> Result<Value> {
    let run = |stage, cmd, input: &[u8], timeout, mib| {
        if let Some(c) = control {
            c.stage(stage)?;
        }
        if plan.student && stage >= 3 {
            job::student(cmd, input, timeout, mib)
        } else {
            job::run_with(cmd, input, timeout, mib, control)
        }
    };
    let sol = lang == "solidity";
    let build_dir = dir.join("compile");
    fs::create_dir(&build_dir)?;
    let input = if sol {
        serde_json::to_vec(
            &json!({"language":"Solidity","sources":{"Sum.sol":{"content":source}},"settings":{"outputSelection":{"*":{"*":["abi","evm.bytecode.object"]}}}}),
        )?
    } else {
        Vec::new()
    };
    let cmd = compiler(lang, &build_dir, source)?;
    let msvc = Path::new(cmd.get_program())
        .file_name()
        .is_some_and(|f| f.eq_ignore_ascii_case("cl.exe"));
    let linker = Path::new(cmd.get_program()).with_file_name("link.exe");
    let build = run(
        1,
        cmd,
        &input,
        Duration::from_secs(if sol { 30 } else { 15 }),
        if sol { 1024 } else { 512 },
    )?;
    if build.status != "正常退出" {
        return Ok(json!({"passed":false,"status":"编译自检失败","build":build,"cases":[]}));
    }
    if sol {
        let data: Value = serde_json::from_str(&build.stdout)?;
        let contract = &data["contracts"]["Sum.sol"]["Sum"];
        let abi = &contract["abi"];
        let bin = contract["evm"]["bytecode"]["object"]
            .as_str()
            .unwrap_or_default();
        ensure!(
            abi[0]["name"] == "add"
                && !bin.is_empty()
                && bin.bytes().all(|c| c.is_ascii_hexdigit()),
            "合约编译产物不完整"
        );
        return Ok(
            json!({"passed":true,"status":"ABI 与字节码通过，未部署","build":build,"cases":[]}),
        );
    }
    let mut link = None;
    let artifact_dir = if msvc {
        let out = dir.join("link");
        fs::create_dir(&out)?;
        disk::copy(build_dir.join("scratch/main.obj"), out.join("main.obj"))?;
        let mut cmd = Command::new(linker);
        cmd.current_dir(&out).args([
            "/NOLOGO",
            "/INCREMENTAL:NO",
            "/OUT:scratch/probe.exe",
            "main.obj",
        ]);
        let phase = run(2, cmd, b"", Duration::from_secs(15), 512)?;
        if phase.status != "正常退出" {
            return Ok(
                json!({"passed":false,"status":"链接自检失败","build":build,"link":phase,"cases":[]}),
            );
        }
        link = Some(phase);
        out
    } else {
        build_dir
    };
    let mut cases = vec![];
    let mut passed = true;
    for (i, &(input, expected)) in plan.cases.iter().enumerate() {
        let work = dir.join(format!("case-{i}"));
        fs::create_dir(&work)?;
        match lang {
            "java" => copy_classes(&artifact_dir.join("scratch"), &work)?,
            "python" => disk::copy(artifact_dir.join("main.py"), work.join("main.py"))?,
            _ => disk::copy(
                artifact_dir.join("scratch/probe.exe"),
                work.join("probe.exe"),
            )?,
        }
        let mut cmd = match lang {
            "java" => {
                let mut c = tool(&["java"], &work)?;
                c.args([
                    "-Xmx96m",
                    "-XX:+UseSerialGC",
                    "-Dfile.encoding=UTF-8",
                    "-Dstdout.encoding=UTF-8",
                    "-cp",
                    ".",
                    "Main",
                ]);
                c
            }
            "python" => {
                let mut c = tool(&["python", "python3"], &work)?;
                c.args(["-I", "-S", "-X", "utf8", "main.py"]);
                c
            }
            _ => Command::new(work.join("probe.exe")),
        };
        cmd.current_dir(&work);
        let out = run(
            3 + i,
            cmd,
            input.as_bytes(),
            Duration::from_secs(plan.seconds),
            plan.memory,
        )?;
        let status = compare(out.status, &out.stdout, expected);
        passed &= status == "通过";
        cases.push(json!({"name":format!("用例 {}",i+1),"expected":expected,"out":out,"status":status,"ok":status=="通过"}));
    }
    Ok(
        json!({"passed":passed,"status":if passed{"编译与运行通过"}else{"运行自检失败"},"build":build,"link":link,"cases":cases}),
    )
}
fn boundaries(dir: &Path) -> Result<Value> {
    let mut passed = true;
    let mut cases = Vec::new();
    let host = dir.join("host.txt");
    fs::write(&host, b"private")?;
    ensure!(fs::read(&host)? == b"private", "宿主文件对照失败");
    for (name, code, want, expected) in [
        (
            "解释器权限",
            r#"import os
assert 'EXAMJUDGE_SENTINEL' not in os.environ
assert open('input.txt').read()=='sample'
for name,mode in [('../host.txt','r'),('input.txt','a'),('tools/Lib/os.py','a')]:
    try:
        open(name,mode).close()
    except PermissionError:
        continue
    raise RuntimeError(name)
with open('scratch/result.txt','w') as f:
    f.write('ok')
print(5)"#,
            "通过",
            "5",
        ),
        ("语法错误", "if :", "编译错误", ""),
        (
            "内存对照",
            "print(len(bytearray(96*1024*1024)))",
            "通过",
            "100663296",
        ),
        (
            "内存限制",
            "print(len(bytearray(96*1024*1024)))",
            "内存申请被拒绝",
            "",
        ),
        (
            "延迟输出",
            "import time;time.sleep(0.15);print(5)",
            "通过",
            "5",
        ),
        (
            "输入关闭",
            "import sys;print(len(sys.stdin.read()))",
            "通过",
            "0",
        ),
        ("持续打印", "while True: print('x'*1024)", "输出超限", "5"),
        ("空输出", "pass", "无输出", "5"),
        ("允许空输出", "pass", "通过", ""),
        ("错误答案", "print(4)", "输出错误", "5"),
        (
            "标准错误分离",
            "import sys;print('note',file=sys.stderr);print(5)",
            "通过",
            "5",
        ),
        ("非零退出", "raise SystemExit(7)", "非正常退出", "5"),
        ("输出过量", "print('x'*65536)", "输出超限", "5"),
        ("无输出超时", "while True: pass", "运行超时", "5"),
        (
            "输出后不退出",
            "print(5,flush=True)\nwhile True: pass",
            "运行超时",
            "5",
        ),
        (
            "子进程清理",
            "import subprocess,sys,time;subprocess.Popen([sys.executable,'-I','-S','-c','import time;time.sleep(20)']);print(5,flush=True);time.sleep(20)",
            "运行超时",
            "5",
        ),
    ] {
        let work = dir.join(cases.len().to_string());
        fs::create_dir(&work)?;
        let mut cmd = tool(&["python", "python3"], &work)?;
        if name == "解释器权限" {
            fs::write(work.join("input.txt"), b"sample")?;
        }
        let syntax = name == "语法错误";
        let memory = name == "内存限制";
        if syntax {
            fs::write(work.join("broken.py"), code)?;
            cmd.args(["-I", "-S", "-m", "py_compile", "broken.py"]);
        } else {
            cmd.args(["-I", "-S", "-c", code]);
        }
        let out = job::run(
            cmd,
            b"",
            Duration::from_secs(if syntax {
                5
            } else if want == "运行超时" {
                1
            } else {
                3
            }),
            if memory { 64 } else { 512 },
        )?;
        // Only these fixed negative fixtures have known failure causes. Never
        // infer a student memory verdict just from text written to stderr.
        let status = if syntax && out.status == "非正常退出" && out.stderr.contains("SyntaxError")
        {
            "编译错误"
        } else if memory && out.status == "非正常退出" && out.stderr.contains("MemoryError") {
            "内存申请被拒绝"
        } else {
            compare(out.status, &out.stdout, expected)
        };
        let ok = status == want
            && match name {
                "解释器权限" => fs::read(work.join("scratch/result.txt"))? == b"ok",
                "标准错误分离" => out.stderr.contains("note"),
                "非零退出" => out.exit == Some(7),
                "输出后不退出" => out.stdout.trim() == "5",
                "子进程清理" => out.processes >= 2 && out.stdout.trim() == "5",
                "无输出超时" => out.stdout_bytes == 0,
                _ => true,
            };
        passed &= ok;
        cases.push(json!({"name":name,"status":status,"expected":want,"out":out,"ok":ok}));
    }
    Ok(
        json!({"passed":passed,"status":if passed{"边界自检通过"}else{"边界自检失败"},"cases":cases}),
    )
}
pub(super) fn recover(root: &Path) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    use std::os::windows::fs::MetadataExt;
    ensure!(
        fs::symlink_metadata(root)?.file_attributes() & 0x400 == 0,
        "演练工作目录异常"
    );
    cleanup::CHECKS.confirm(isolation::recover(root))?;
    cleanup::CHECKS.confirm(cleanup::remove(root))
}
pub(super) fn fixture(
    root: &Path,
    i: usize,
    c: &super::queue::Control,
) -> Result<(&'static str, Value)> {
    ready()?;
    recover(root)?;
    fs::create_dir(root)?;
    let lang = [
        "python", "python", "python", "python", "java", "c", "cpp", "solidity",
    ][i];
    let result = execute(lang, root, i, Some(c));
    c.phase.store(5, std::sync::atomic::Ordering::Release);
    ready()?;
    cleanup::CHECKS.confirm(cleanup::remove(root))?;
    let v = result?;
    let build = &v["build"];
    let cases = &v["cases"];
    let verdict = match i {
        1 if cases[0]["status"] == "运行超时"
            && cases[0]["out"]["processes"].as_u64().unwrap_or(0) >= 2
            && cases[0]["out"]["stdout"].as_str().unwrap_or("").trim() == "5" =>
        {
            "运行超时"
        }
        2 if cases[0]["status"] == "输出错误" && cases[1]["status"] == "输出错误" => {
            "输出错误"
        }
        3 if build["status"] == "非正常退出"
            && build["stderr"]
                .as_str()
                .unwrap_or("")
                .contains("SyntaxError") =>
        {
            "编译错误"
        }
        7 if v["passed"] == true => "编译通过",
        _ if v["passed"] == true && !(1..=3).contains(&i) => "通过",
        _ => anyhow::bail!(
            "内置样例未达到预期：{}，编译 {}，链接 {}，运行 {}",
            v["status"],
            build["status"],
            v["link"]["status"],
            cases[0]["status"]
        ),
    };
    let phase = |o: &Value| json!({"status":o["status"],"ms":o["elapsed_ms"],"exit":o["exit"],"processes":o["processes"],"isolated":o["isolated"]});
    let cases=cases.as_array().context("缺少用例记录")?.iter().map(|row|json!({"phase":phase(&row["out"]),"status":row["status"],"expected":row["expected"],"actual":row["out"]["stdout"]})).collect::<Vec<_>>();
    Ok((
        verdict,
        json!({"build":phase(build),"link":v["link"].as_object().map(|_|phase(&v["link"])),"cases":cases,"summary":v["status"]}),
    ))
}

pub(super) fn selftest(lang: &str) -> Result<Value> {
    cleanup::CHECKS.ready()?;
    if lang == "chain" {
        return chain::selftest();
    }
    let tmp = tempfile::Builder::new().prefix("ExamJudge-").tempdir()?;
    disk::reserve(tmp.path(), 0)?;
    let result = if lang == "disk" {
        disk::probe(tmp.path())
    } else if lang == "isolation" {
        isolation::probe(tmp.path())
    } else if lang == "limits" {
        boundaries(tmp.path())
    } else {
        execute(lang, tmp.path(), 0, None)
    };
    cleanup::CHECKS.confirm(
        cleanup::remove(tmp.path())
            .with_context(|| format!("请检查临时目录 {}", tmp.path().display())),
    )?;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit developer TCP connectivity control only"]
    fn external_tcp_control() -> Result<()> {
        use std::net::ToSocketAddrs;
        let target = ("www.microsoft.com", 443)
            .to_socket_addrs()?
            .find(|a| matches!(a.ip(), std::net::IpAddr::V4(ip) if external_candidate(ip)))
            .context("缺少公网 IPv4 对照地址，请检查代理或 DNS，本项未验证")?;
        network_control(target)
    }

    fn external_candidate(ip: std::net::Ipv4Addr) -> bool {
        // A proxy can map external names into the benchmarking range.
        let [a, b, c, _] = ip.octets();
        !(ip.is_private()
            || ip.is_loopback()
            || ip.is_link_local()
            || ip.is_documentation()
            || matches!(
                (a, b, c),
                (0 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (198, 18..=19, _)
                    | (192, 0, 0)
                    | (192, 88, 99)
            ))
    }

    #[test]
    fn reject_synthetic_tcp_controls() {
        for ip in [
            [198, 18, 0, 22],
            [198, 19, 255, 255],
            [100, 64, 0, 1],
            [127, 0, 0, 1],
        ] {
            assert!(!external_candidate(ip.into()));
        }
        assert!(external_candidate([20, 1, 1, 1].into()));
    }

    #[test]
    #[ignore = "requires a cooperating private IPv4 test listener on port 18080"]
    fn lan_tcp_control() -> Result<()> {
        let peer: std::net::Ipv4Addr = std::env::var("EXAMJUDGE_LAN_TEST_PEER")?.parse()?;
        ensure!(peer.is_private(), "仅允许指定专用测试机的内网地址");
        network_control((peer, 18080).into())
    }

    // Only the host resolves the name. Send no application data, credentials
    // or submissions. A missing positive control invalidates the entire test.
    fn network_control(target: std::net::SocketAddr) -> Result<()> {
        let connect = || {
            std::net::TcpStream::connect_timeout(&target, Duration::from_secs(3))
                .context("宿主对照连接失败，本项未验证")
        };
        drop(connect()?);
        let root = tempfile::tempdir()?;
        let mut cmd = tool(&["python", "python3"], root.path())?;
        cmd.args([
            "-I",
            "-S",
            "-c",
            r#"import socket,sys
with socket.socket() as s:
    s.settimeout(2)
    try:
        s.connect((sys.argv[1],int(sys.argv[2])))
    except PermissionError:
        print('denied')
    except TimeoutError:
        print('timeout')
    else:
        print('connected')"#,
        ])
        .arg(target.ip().to_string())
        .arg(target.port().to_string());
        let out = job::run(cmd, b"", Duration::from_secs(6), 512)?;
        drop(connect()?);
        root.close()?;
        println!("TCP {target} host=ok/ok container={}", out.stdout.trim());
        ensure!(
            out.exit == Some(0) && matches!(out.stdout.trim(), "denied" | "timeout"),
            "未验证隔离：{} {}",
            out.stdout,
            out.stderr
        );
        Ok(())
    }
    #[test]
    fn compare_exit_before_output() {
        assert_eq!(compare("运行超时", "5", "5"), "运行超时");
        assert_eq!(compare("正常退出", "5\r\n", "5"), "通过");
        assert_eq!(compare("正常退出", "5 ", "5"), "输出错误");
        assert_eq!(compare("正常退出", "", "5"), "无输出");
        assert_eq!(compare("正常退出", "", ""), "通过");
    }
}
