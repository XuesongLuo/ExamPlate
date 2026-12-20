//! A failed cleanup disables later engine runs in this process. Manual review stays available.
use anyhow::{Context, Result, ensure};
use std::{
    fs, io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Gate(AtomicBool);
pub(super) static CHECKS: Gate = Gate(AtomicBool::new(false));
impl Gate {
    pub fn ready(&self) -> Result<()> {
        ensure!(
            !self.0.load(Ordering::Acquire),
            "上次清理未确认，本次启动已停用执行引擎。请检查残留进程和临时文件，处理后重新启动阅卷中心。人工阅卷仍可用。"
        );
        Ok(())
    }
    pub fn confirm<T>(&self, result: Result<T>) -> Result<T> {
        if result.is_err() {
            self.0.store(true, Ordering::Release);
        }
        result.context("清理未确认，已停止后续自检")
    }
}
pub(super) fn remove(path: &Path) -> Result<()> {
    for attempt in 0..=10 {
        match fs::remove_dir_all(path) {
            Ok(()) => break,
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) if attempt < 10 && e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(Duration::from_millis(100))
            }
            Err(e) => return Err(e).context("自检目录清理失败"),
        }
    }
    ensure!(!path.try_exists()?, "自检目录仍存在");
    Ok(())
}

pub(super) fn locked_file_control(root: &Path) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    // An independent gate keeps the intentional fault out of the live session.
    let gate = Gate::default();
    gate.ready()?;
    let dir = root.join("locked");
    fs::create_dir(&dir)?;
    let file = dir.join("control.txt");
    let lock = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&file)?;
    let failure = gate
        .confirm(remove(&dir))
        .err()
        .context("占用文件未阻止清理")?;
    ensure!(
        failure
            .downcast_ref::<io::Error>()
            .is_some_and(|e| matches!(e.raw_os_error(), Some(5 | 32)))
            && file.try_exists()?,
        "未确认文件占用：{failure:#}"
    );
    let next = root.join("unexpected.txt");
    let blocked = gate
        .ready()
        .and_then(|_| Ok(fs::write(&next, b"unexpected")?));
    ensure!(
        blocked.is_err() && !next.try_exists()?,
        "清理失败后仍启动下一项"
    );
    drop(lock);
    CHECKS.confirm(remove(&dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_file_blocks_next_step() {
        let dir = tempfile::tempdir().unwrap();
        locked_file_control(dir.path()).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
