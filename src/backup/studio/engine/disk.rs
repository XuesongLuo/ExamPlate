//! Soft limits for built-in fixtures. Sampling cannot prevent a burst between checks.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::Path,
    time::{Duration, Instant, SystemTime},
};

const RESERVE: u64 = 1024 * 1024 * 1024;
const LIMIT: u64 = 256 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Normal,
    Small,
    LowBefore,
    LowDuring,
    Unavailable,
}

fn check_space(free: Option<u64>, pending: u64) -> Result<()> {
    let free = free.context("无法读取临时盘剩余空间")?;
    ensure!(
        free >= RESERVE.saturating_add(pending),
        "临时盘剩余空间不足，当前 {free} 字节，需保留 1 GiB"
    );
    Ok(())
}
pub(super) fn reserve(dir: &Path, pending: u64) -> Result<()> {
    check_space(crate::backup::space(dir), pending)
}
pub(super) fn copy(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> Result<()> {
    let dst = dst.as_ref();
    reserve(
        dst.parent().context("缺少目标目录")?,
        fs::metadata(&src)?.len(),
    )?;
    fs::copy(src, dst)?;
    Ok(())
}

// Count logical bytes in the writable tree only. Bound the scan even for empty files.
fn usage(root: &Path) -> Result<u64> {
    let mut dirs = vec![root.to_owned()];
    let mut bytes = 0u64;
    let mut entries = 0;
    while let Some(dir) = dirs.pop() {
        ensure!(
            fs::symlink_metadata(&dir)?.file_attributes() & 0x400 == 0,
            "工作区出现重解析点"
        );
        for item in fs::read_dir(dir)? {
            let item = item?;
            entries += 1;
            ensure!(entries <= 4096, "工作区文件或目录过多");
            let meta = item.metadata()?;
            ensure!(meta.file_attributes() & 0x400 == 0, "工作区出现重解析点");
            if meta.is_dir() {
                dirs.push(item.path())
            } else {
                bytes = bytes.saturating_add(meta.len());
            }
        }
    }
    Ok(bytes)
}

#[derive(Default)]
pub(super) struct Watch {
    last: Option<Instant>,
    pub peak: u64,
    pub delay: Option<u128>,
    pub samples: u32,
}
impl Watch {
    pub fn sample(&mut self, dir: &Path, mode: Mode, force: bool) -> Result<()> {
        if !force && self.last.is_some_and(|t| t.elapsed() < INTERVAL) {
            return Ok(());
        }
        self.last = Some(Instant::now());
        self.samples += 1;
        let used = usage(dir).context("临时目录监控失败")?;
        self.peak = self.peak.max(used);
        let mut free = crate::backup::space(dir);
        if mode != Mode::Normal
            && used > 0
            && let Ok(m) = fs::metadata(dir.join("sample.bin"))
        {
            self.delay = SystemTime::now()
                .duration_since(m.modified()?)
                .ok()
                .map(|v| v.as_millis());
            match mode {
                Mode::LowDuring => free = Some(0),
                Mode::Unavailable => free = None,
                _ => {}
            }
        }
        check_space(free, 0)?;
        let limit = if mode == Mode::Small { 4096 } else { LIMIT };
        ensure!(
            used <= limit,
            "临时目录超限，已用 {used} 字节，上限 {limit} 字节"
        );
        Ok(())
    }
}
pub(super) fn preflight(dir: &Path, mode: Mode) -> Result<()> {
    reserve(dir, 0)?;
    if mode == Mode::LowBefore {
        check_space(Some(0), 0)?;
    }
    Ok(())
}

pub(super) fn probe(root: &Path) -> Result<Value> {
    let mut checks = vec![];
    let mut processes = 0;
    let start = Instant::now();
    for (mode, name, want) in [
        (Mode::LowBefore, "启动前空间不足", "临时盘剩余空间不足"),
        (Mode::Small, "可写目录超量", "临时目录超限"),
        (Mode::LowDuring, "运行中空间不足", "临时盘剩余空间不足"),
        (
            Mode::Unavailable,
            "运行中监控失效",
            "无法读取临时盘剩余空间",
        ),
    ] {
        let dir = root.join(checks.len().to_string());
        fs::create_dir(&dir)?;
        let mut cmd = super::tool(&["python", "python3"], &dir)?;
        cmd.args(["-I","-S","-c","import time;f=open('scratch/sample.bin','wb');f.write(b'x'*8192);f.close();time.sleep(10)"]);
        let result = super::job::controlled(cmd, b"", Duration::from_secs(4), 512, mode, None);
        if mode == Mode::LowBefore {
            let err = result.err().context("未阻止启动")?;
            ensure!(
                err.to_string().starts_with(want) && !dir.join("tools").try_exists()?,
                "启动前检查异常：{err:#}"
            );
            checks.push(json!({"name":name,"ok":true,"blocked":true}));
        } else {
            let out = result?;
            ensure!(
                out.status == "磁盘保护停止"
                    && out
                        .disk_error
                        .as_deref()
                        .is_some_and(|s| s.starts_with(want))
                    && out.peak_disk_bytes >= 8192
                    && out.exit.is_none(),
                "磁盘保护未按预期触发：{} {:?}",
                out.status,
                out.disk_error
            );
            processes += out.processes;
            checks.push(json!({"name":name,"ok":true,"delay":out.delay_ms,"bytes":out.peak_disk_bytes,"extra":if mode==Mode::Small{Some(out.peak_disk_bytes-4096)}else{None}}));
        }
    }
    Ok(
        json!({"checks":checks,"passed":true,"status":"磁盘保护通过","processes":processes,"elapsed":start.elapsed().as_millis(),"cases":[]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserve_boundary() {
        assert!(check_space(Some(RESERVE + 1), 1).is_ok());
        assert!(check_space(Some(RESERVE), 1).is_err());
        assert!(check_space(None, 0).is_err());
    }
    #[test]
    fn final_scan_catches_fast_exit() {
        let d = tempfile::tempdir().unwrap();
        let mut watch = Watch::default();
        watch.sample(d.path(), Mode::Small, false).unwrap();
        fs::write(d.path().join("burst"), [0; 4097]).unwrap();
        assert!(watch.sample(d.path(), Mode::Small, true).is_err());
        assert_eq!(watch.peak, 4097);
    }
    #[test]
    fn nested_bytes_and_missing_root() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("child");
        assert!(usage(&sub).is_err());
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("a"), b"abc").unwrap();
        fs::write(d.path().join("b"), b"de").unwrap();
        assert_eq!(usage(d.path()).unwrap(), 5);
    }
}
