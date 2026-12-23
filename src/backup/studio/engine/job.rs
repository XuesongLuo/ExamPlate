//! Resource controls for trusted probes. A Job is not a filesystem/network sandbox.
use super::disk::{self, Mode};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    io::{Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Command,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    JobObjects::*,
    Threading::{GetExitCodeProcess, WaitForSingleObject},
};

const LIMIT: usize = 16 * 1024;
pub(super) struct Job(pub(super) OwnedHandle);

fn check(ok: i32) -> Result<()> {
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
impl Job {
    pub(super) fn new(mib: usize) -> Result<Self> {
        Self::limited(mib, 16)
    }
    fn limited(mib: usize, processes: u32) -> Result<Self> {
        // SAFETY: unnamed, non-inheritable handle. OwnedHandle is its only owner.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let job = Self(unsafe { OwnedHandle::from_raw_handle(raw) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_JOB_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        limits.BasicLimitInformation.ActiveProcessLimit = processes;
        limits.JobMemoryLimit = mib * 1024 * 1024;
        // SAFETY: the class, buffer type and length match and the handle is live.
        check(unsafe {
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        })?;
        Ok(job)
    }
    pub(super) fn finish(&self) -> Result<(usize, u32, usize)> {
        super::cleanup::CHECKS.confirm(self.terminate_and_verify())
    }
    fn terminate_and_verify(&self) -> Result<(usize, u32, usize)> {
        let handle = self.0.as_raw_handle();
        // SAFETY: class-specific output buffers live through each synchronous call.
        unsafe {
            check(TerminateJobObject(handle, 1))?;
            let end = Instant::now() + Duration::from_secs(3);
            let processes = loop {
                let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
                check(QueryInformationJobObject(
                    handle,
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size_of_val(&info) as u32,
                    null_mut(),
                ))?;
                if info.ActiveProcesses == 0 {
                    break info.TotalProcesses;
                }
                ensure!(Instant::now() < end, "未能确认进程树已清理");
                thread::sleep(Duration::from_millis(5));
            };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            check(QueryInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw mut limits).cast(),
                size_of_val(&limits) as u32,
                null_mut(),
            ))?;
            ensure!(
                limits.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_JOB_MEMORY != 0,
                "未启用作业内存限制"
            );
            Ok((limits.PeakJobMemoryUsed, processes, limits.JobMemoryLimit))
        }
    }
}

#[derive(Serialize)]
pub(super) struct Outcome {
    pub disk_error: Option<String>,
    pub peak_disk_bytes: u64,
    pub delay_ms: Option<u128>,
    pub disk_samples: u32,
    pub isolated: bool,
    pub status: &'static str,
    pub elapsed_ms: u128,
    pub exit: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_bytes: usize,
    pub stderr_bytes: usize,
    pub processes: u32,
    pub memory_mib: usize,
    pub peak_bytes: Option<usize>,
    pub truncated: bool,
}
fn capture(
    mut stream: impl Read,
    flag: Arc<AtomicBool>,
    limit: usize,
) -> std::io::Result<(Vec<u8>, usize)> {
    let mut buf = [0; 4096];
    let mut data = Vec::new();
    let mut count = 0usize;
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok((data, count));
        }
        count = count.saturating_add(n);
        data.extend_from_slice(&buf[..n.min(limit - data.len())]);
        if count > limit {
            flag.store(true, Ordering::Release)
        }
    }
}
pub(super) fn run(cmd: Command, input: &[u8], timeout: Duration, mib: usize) -> Result<Outcome> {
    run_with(cmd, input, timeout, mib, None)
}
pub(super) fn student(
    cmd: Command,
    input: &[u8],
    timeout: Duration,
    mib: usize,
) -> Result<Outcome> {
    let out = execute(
        cmd,
        input,
        timeout,
        mib,
        Mode::Normal,
        None,
        Limits {
            input: LIMIT,
            output: LIMIT,
            processes: 1,
        },
    )?;
    ensure!(
        out.disk_error.is_none() && out.isolated,
        "学生程序执行环境异常"
    );
    Ok(out)
}
pub(super) fn run_with(
    cmd: Command,
    input: &[u8],
    timeout: Duration,
    mib: usize,
    control: Option<&super::super::queue::Control>,
) -> Result<Outcome> {
    let out = controlled(cmd, input, timeout, mib, Mode::Normal, control)?;
    if let Some(reason) = &out.disk_error {
        anyhow::bail!("磁盘保护已停止自检，未启动后续用例：{reason}");
    }
    Ok(out)
}
pub(super) fn controlled(
    cmd: Command,
    input: &[u8],
    timeout: Duration,
    mib: usize,
    mode: Mode,
    control: Option<&super::super::queue::Control>,
) -> Result<Outcome> {
    execute(
        cmd,
        input,
        timeout,
        mib,
        mode,
        control,
        Limits {
            input: LIMIT,
            output: LIMIT,
            processes: 16,
        },
    )
}
// The compiler emits ABI, bytecode and the Solidity AST. Keep these off disk.
pub(super) fn contract(
    cmd: Command,
    input: &[u8],
    timeout: Duration,
    mib: usize,
    compiler: bool,
) -> Result<Outcome> {
    let limits = if compiler {
        Limits {
            input: 1024 * 1024,
            output: 4 * 1024 * 1024,
            processes: 1,
        }
    } else {
        Limits {
            input: 5 * 1024 * 1024,
            output: LIMIT,
            processes: 1,
        }
    };
    let out = execute(cmd, input, timeout, mib, Mode::Normal, None, limits)?;
    ensure!(out.status != "运行超时", "合约执行超时");
    ensure!(out.status != "输出超限", "合约输出超限");
    if !compiler && out.exit == Some(1) {
        anyhow::bail!("测试脚本异常")
    }
    ensure!(
        out.disk_error.is_none()
            && out.isolated
            && out.status == "正常退出"
            && out.exit == Some(0)
            && !out.truncated,
        "合约执行受阻"
    );
    Ok(out)
}
struct Limits {
    input: usize,
    output: usize,
    processes: u32,
}
fn execute(
    cmd: Command,
    input: &[u8],
    timeout: Duration,
    mib: usize,
    mode: Mode,
    control: Option<&super::super::queue::Control>,
    limits: Limits,
) -> Result<Outcome> {
    let dir = cmd.get_current_dir().context("缺少自检目录")?;
    disk::preflight(dir, mode)?;
    let work = dir.join("scratch");
    ensure!(input.len() <= limits.input, "用例输入超限");
    let job = Job::limited(mib, limits.processes).context("无法创建 Windows 作业对象")?;
    super::isolation::run(cmd, &job, control, |child| {
        if let Some(c) = control {
            c.running.store(true, Ordering::Release);
        }
        let process = child.process.as_raw_handle();
        let start = Instant::now();
        let flag = Arc::new(AtomicBool::new(false));
        let out = child.stdout;
        let err = child.stderr;
        let a = flag.clone();
        let b = flag.clone();
        let stdout = thread::spawn(move || capture(out, a, limits.output));
        let stderr = thread::spawn(move || capture(err, b, LIMIT));
        let mut stdin = child.stdin;
        let bytes = input.to_owned();
        let writer = thread::spawn(move || stdin.write_all(&bytes));
        let mut timed = false;
        let mut watch = disk::Watch::default();
        let mut disk_error = None;
        loop {
            // SAFETY: child owns this process handle throughout monitoring.
            let wait = unsafe { WaitForSingleObject(process, 0) };
            ensure!(
                wait != windows_sys::Win32::Foundation::WAIT_FAILED,
                "无法等待工具退出"
            );
            if let Err(e) = watch.sample(&work, mode, false) {
                disk_error = Some(format!("{e:#}"));
                break;
            }
            if control.is_some_and(|c| c.cancelled()) || wait == 0 || flag.load(Ordering::Acquire) {
                break;
            }
            if start.elapsed() >= timeout {
                timed = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        if let Some(c) = control {
            c.running.store(false, Ordering::Release);
        }
        let elapsed_ms = start.elapsed().as_millis();
        let (peak, processes, limit) = job.finish().context("清理进程树失败")?;
        ensure!(limit == mib * 1024 * 1024, "作业内存配置不一致");
        if disk_error.is_none() {
            disk_error = watch
                .sample(&work, mode, true)
                .err()
                .map(|e| format!("{e:#}"));
        }
        let mut exit = 0;
        // SAFETY: the job has no active processes and the handle remains open.
        check(unsafe { GetExitCodeProcess(process, &mut exit) })?;
        let (out, stdout_bytes) = stdout
            .join()
            .map_err(|_| anyhow::anyhow!("读取输出失败"))??;
        let (err, stderr_bytes) = stderr
            .join()
            .map_err(|_| anyhow::anyhow!("读取诊断失败"))??;
        let write = writer.join().map_err(|_| anyhow::anyhow!("写入输入失败"))?;
        let truncated = flag.load(Ordering::Acquire);
        ensure!(!control.is_some_and(|c| c.cancelled()), "已停止");
        let status = if disk_error.is_some() {
            "磁盘保护停止"
        } else if truncated {
            "输出超限"
        } else if timed {
            "运行超时"
        } else if exit != 0 {
            "非正常退出"
        } else {
            write?;
            "正常退出"
        };
        Ok(Outcome {
            peak_disk_bytes: watch.peak,
            delay_ms: watch.delay,
            disk_samples: watch.samples,
            isolated: true,
            status,
            elapsed_ms,
            exit: if timed || truncated || disk_error.is_some() {
                None
            } else {
                Some(exit as i32)
            },
            disk_error,
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
            stdout_bytes,
            stderr_bytes,
            processes,
            memory_mib: mib,
            peak_bytes: (peak > 0).then_some(peak),
            truncated,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_output_limit() {
        for n in [0, LIMIT, LIMIT + 1] {
            let flag = Arc::new(AtomicBool::new(false));
            let data = vec![b'a'; n];
            let (bytes, count) = capture(data.as_slice(), flag.clone(), LIMIT).unwrap();
            assert_eq!(count, n);
            assert_eq!(bytes.len(), n.min(LIMIT));
            assert_eq!(flag.load(Ordering::Acquire), n > LIMIT);
        }
    }
}
