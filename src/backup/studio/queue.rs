//! Fixed simulations and trusted compiler fixtures, deliberately independent of exam archives and grading tables.
use super::*;
pub(super) mod grading;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
const FIXTURES: [&str; 8] = [
    "Python", "Python", "Python", "Python", "Java", "C", "C++", "Solidity",
];
#[derive(Default)]
pub(super) struct Control {
    pub phase: AtomicUsize,
    pub running: AtomicBool,
    cancel: AtomicBool,
}
impl Control {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    pub fn stage(&self, phase: usize) -> Result<()> {
        ensure!(!self.cancelled(), "已停止");
        self.phase.store(phase, Ordering::Release);
        Ok(())
    }
}
const TOTAL: usize = 80;
const FILE: &str = "simulation-v1.json";
const LANG: [&str; 5] = ["Python", "Java", "C", "C++", "Solidity"];

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum State {
    #[default]
    Idle,
    Running,
    Pausing,
    Stopping,
    Paused,
    Stopped,
    Retry,
    Done,
}
#[derive(Clone, Serialize, Deserialize)]
struct Attempt {
    index: usize,
    start: u64,
    end: Option<u64>,
    result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<Value>,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Batch {
    id: String,
    state: State,
    done: usize,
    history: Vec<Attempt>,
    fault: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    real: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest: Option<versions::Manifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review: Option<grading::Review>,
}
#[derive(Default)]
pub(super) struct Queue {
    batch: Batch,
    epoch: u64,
    control: Arc<Control>,
    error: Option<String>,
    invalid: bool,
}
fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
impl Batch {
    fn total(&self) -> usize {
        if self.real { FIXTURES.len() } else { TOTAL }
    }
    fn root(&self, base: &Path) -> PathBuf {
        base.join(format!("batch-{}", &digest(self.id.as_bytes())[..24]))
    }
    fn active(&self) -> bool {
        matches!(
            self.state,
            State::Running | State::Pausing | State::Stopping
        )
    }
    fn close(&mut self, reason: &str) {
        if let Some(a) = self.history.last_mut().filter(|a| a.end.is_none()) {
            a.end = Some(clock().max(a.start));
            a.result = reason.into();
        }
        self.fault = None;
    }
    fn interrupt(&mut self, reason: &str) {
        self.close(reason);
        self.state = State::Retry;
    }
    fn validate(&self) -> Result<()> {
        if let Some(r) = &self.review {
            r.validate(self)?;
        }
        if self.state == State::Idle {
            ensure!(
                self.id.is_empty()
                    && self.history.is_empty()
                    && self.done == 0
                    && !self.real
                    && self.fault.is_none(),
                "空队列异常"
            );
            return Ok(());
        }
        ensure!(!self.id.is_empty(), "批次标识异常");
        let version = self
            .manifest
            .as_ref()
            .map(versions::Manifest::id)
            .transpose()?;
        if let Some(m) = &self.manifest {
            ensure!(
                self.real
                    && m.tasks.len() == self.total()
                    && m.tasks.iter().all(|t| m.tools.contains_key(&t.language)),
                "版本清单不完整"
            );
        }
        let mut n = 0;
        for (i, a) in self.history.iter().enumerate() {
            ensure!(a.index == n && n < self.total(), "任务顺序异常");
            if let Some(end) = a.end {
                ensure!(end >= a.start, "时间记录异常");
                match a.result.as_str() {
                    "通过" | "编译通过" | "输出错误" | "运行超时" | "编译错误" => {
                        if let Some(v) = &version {
                            ensure!(
                                a.evidence.as_ref().and_then(|e| e["version"].as_str())
                                    == Some(v.as_str()),
                                "第 {} 项版本与批次不一致",
                                n + 1
                            );
                        }
                        n += 1
                    }
                    "教师停止" | "进程中断" | "清理失败" | "磁盘告警" | "保存失败" | "执行受阻" =>
                        {}
                    _ => anyhow::bail!("未知结果"),
                }
            } else {
                ensure!(
                    i + 1 == self.history.len() && self.active(),
                    "未结束记录异常"
                );
            }
        }
        ensure!(
            self.done == n && (n == self.total()) == (self.state == State::Done),
            "进度与结果不一致"
        );
        Ok(())
    }
    fn view(&self) -> Value {
        let elapsed: u64 = self
            .history
            .iter()
            .filter(|a| a.result != "进程中断")
            .map(|a| a.end.unwrap_or_else(clock).saturating_sub(a.start))
            .fold(0, u64::saturating_add);
        let eta = if self.done >= 3 {
            let measured = self
                .history
                .iter()
                .filter(|a| {
                    matches!(
                        a.result.as_str(),
                        "通过" | "编译通过" | "输出错误" | "运行超时" | "编译错误"
                    )
                })
                .filter_map(|a| a.end.map(|end| end.saturating_sub(a.start)))
                .fold(0, u64::saturating_add);
            Some(measured.saturating_mul((self.total() - self.done) as u64) / self.done as u64)
        } else {
            None
        };
        json!({"id":self.id,"state":self.state,"done":self.done,"total":self.total(),"real":self.real,"history":self.history,"fault":self.fault,"elapsed":elapsed,"eta":eta,"languages":if self.real{&FIXTURES[..]}else{&LANG[..]}})
    }
}
impl Queue {
    pub fn load(base: &Path) -> Self {
        let read = || -> Result<Batch> {
            let path = base.join(FILE);
            if !path.try_exists()? {
                return Ok(Batch::default());
            }
            let snapshot: Snapshot = serde_json::from_reader(File::open(path)?)?;
            let mut b = snapshot.batch;
            ensure!(
                snapshot.checksum == digest(serde_json::to_vec(&b)?),
                "进度文件校验失败"
            );
            b.validate()?;
            #[cfg(windows)]
            if b.real && b.state != State::Done {
                engine::recover(&b.root(base))?;
            }
            if b.active() {
                if b.history.last().is_some_and(|a| a.end.is_none()) {
                    b.interrupt("进程中断")
                } else {
                    b.state = State::Paused;
                    b.fault = None;
                }
                save(base, &b)?;
            }
            Ok(b)
        };
        match read() {
            Ok(batch) => Self {
                batch,
                ..Default::default()
            },
            Err(e) => Self {
                invalid: true,
                error: Some(format!("无法恢复演练记录，已保留原文件：{e:#}")),
                ..Default::default()
            },
        }
    }
    fn commit(&mut self, base: &Path, b: Batch) -> Result<()> {
        if let Err(e) = save(base, &b) {
            self.control.cancel.store(true, Ordering::Release);
            self.epoch += 1;
            if self.batch.active() {
                self.batch.interrupt("保存失败");
            }
            self.error = Some(format!("无法保存进度，已停止演练：{e:#}"));
            return Err(e);
        }
        self.batch = b;
        self.error = None;
        Ok(())
    }
    fn view(&self) -> Value {
        let mut v = self.batch.view();
        v["error"] = json!(self.error);
        if let Some(m) = &self.batch.manifest {
            v["manifest"] = json!(m);
            v["version"] = json!(m.id().ok());
        }
        if self.batch.real && self.batch.active() {
            v["phase"] = json!(
                [
                    "准备",
                    "编译",
                    "链接",
                    "运行用例 1",
                    "运行用例 2",
                    "清理",
                    "核对版本"
                ][self.control.phase.load(Ordering::Acquire)]
            );
            v["running"] = json!(self.control.running.load(Ordering::Acquire));
        }
        v["invalid"] = json!(self.invalid);
        v
    }
}
#[derive(Serialize, Deserialize)]
struct Snapshot {
    checksum: String,
    batch: Batch,
}
fn write_snapshot(f: &mut tempfile::NamedTempFile, b: &Batch) -> Result<()> {
    let checksum = digest(serde_json::to_vec(b)?);
    serde_json::to_writer(
        &mut *f,
        &Snapshot {
            checksum,
            batch: b.clone(),
        },
    )?;
    f.as_file().sync_all()?;
    Ok(())
}
fn save(base: &Path, b: &Batch) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(base)?;
    write_snapshot(&mut f, b)?;
    f.persist(base.join(FILE))?;
    Ok(())
}
fn lock(h: &Hub) -> Result<std::sync::MutexGuard<'_, Queue>> {
    h.queue
        .lock()
        .map_err(|_| anyhow::anyhow!("演练队列不可用"))
}
pub(super) async fn status(axum::extract::State(h): axum::extract::State<Hub>) -> Response {
    response(lock(&h).map(|q| q.view()))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RequestId {
    id: String,
}
pub(super) async fn control(
    axum::extract::State(h): axum::extract::State<Hub>,
    Param(action): Param<String>,
    Json(req): Json<RequestId>,
) -> Response {
    response(
        tokio::task::spawn_blocking(move || change(h, &action, &req.id))
            .await
            .unwrap_or_else(|e| Err(e.into())),
    )
}
fn ready(base: &Path) -> Result<()> {
    #[cfg(windows)]
    engine::ready()?;
    ensure!(
        space(base).is_some_and(|v| v >= 1024 * 1024 * 1024),
        "演练盘空间不足或无法读取，请检查后重试"
    );
    Ok(())
}
fn change(h: Hub, action: &str, id: &str) -> Result<Value> {
    let mut q = lock(&h)?;
    ensure!(
        !q.invalid && q.batch.id == id,
        "演练记录已变化或损坏，请刷新检查"
    );
    let mut b = q.batch.clone();
    let mut launch = false;
    let mut permit = None;
    let real = action == "fixtures" || (b.real && matches!(action, "resume" | "retry"));
    if real {
        ensure!(cfg!(windows), "内置执行仅支持 Windows");
        permit = Some(
            h.testing
                .clone()
                .try_lock_owned()
                .context("执行引擎正在使用，请稍后重试")?,
        );
    }
    match action {
        "start" | "fixtures" if matches!(b.state, State::Idle | State::Done) => {
            ready(&h.base)?;
            if b.state == State::Done {
                let path = h
                    .base
                    .join(format!("simulation-{}.json", digest(b.id.as_bytes())));
                if !path.try_exists()? {
                    save_archive(&path, &b)?;
                }
            }
            b = Batch {
                id: crate::exam::token()?,
                real,
                state: State::Running,
                ..Default::default()
            };
            launch = true;
        }
        "resume" if matches!(b.state, State::Paused | State::Stopped) => {
            ready(&h.base)?;
            b.state = State::Running;
            launch = true;
        }
        "retry" if b.state == State::Retry => {
            ready(&h.base)?;
            b.state = State::Running;
            launch = true;
        }
        "pause" if b.state == State::Running => {
            b.state = if b.history.last().is_some_and(|a| a.end.is_none()) {
                State::Pausing
            } else {
                State::Paused
            };
        }
        "stop" if b.real && b.active() && b.history.last().is_some_and(|a| a.end.is_none()) => {
            b.state = State::Stopping;
            q.control.cancel.store(true, Ordering::Release);
        }
        "archive" if matches!(b.state, State::Stopped | State::Retry) => {
            ensure!(
                !b.real || !b.root(&h.base).try_exists()?,
                "请先重启阅卷中心核对待清理目录"
            );
            let path = h
                .base
                .join(format!("simulation-{}.json", digest(b.id.as_bytes())));
            if !path.try_exists()? {
                save_archive(&path, &b)?;
            }
            b = Batch::default();
        }
        "stop" if b.active() || b.state == State::Paused => {
            b.close("教师停止");
            b.state = State::Stopped;
        }
        "cleanup" | "disk" if !b.real && b.state == State::Running && b.fault.is_none() => {
            b.fault = Some(action.into());
        }
        _ => anyhow::bail!("当前状态不允许该操作，请刷新进度"),
    }
    q.commit(&h.base, b)?;
    if launch {
        q.epoch += 1;
        let epoch = q.epoch;
        q.control = Arc::default();
        let hub = h.clone();
        std::thread::Builder::new()
            .name("examjudge-simulation".into())
            .spawn(move || {
                let _permit = permit;
                worker(hub, epoch)
            })
            .map_err(|e| {
                q.batch.state = State::Paused;
                q.error = Some(format!("启动演练失败：{e}"));
                e
            })?;
    }
    Ok(q.view())
}
fn save_archive(path: &Path, b: &Batch) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().context("缺少目录")?)?;
    write_snapshot(&mut f, b)?;
    f.persist_noclobber(path)?;
    Ok(())
}
#[cfg(windows)]
fn verified_fixture(
    h: &Hub,
    epoch: u64,
    root: &Path,
    i: usize,
    control: &Control,
    full: bool,
) -> Result<(&'static str, Value)> {
    control.stage(6)?;
    // Do all disk reads outside the queue lock so a stop remains responsive.
    let current =
        engine::versions::capture(&FIXTURES, if full { None } else { Some(FIXTURES[i]) })?;
    let frozen = {
        let mut q = lock(h)?;
        ensure!(q.epoch == epoch && !control.cancelled(), "已停止");
        let mut b = q.batch.clone();
        if let Some(m) = b.manifest {
            m.check(&current)?;
            m
        } else {
            ensure!(
                b.done == 0 && full,
                "旧批次缺少版本记录，请归档后重新运行整批"
            );
            b.manifest = Some(current.clone());
            q.commit(&h.base, b)?;
            current
        }
    };
    let (status, mut evidence) = engine::fixture(root, i, control)?;
    control.stage(6)?;
    frozen.check(&engine::versions::capture(&FIXTURES, Some(FIXTURES[i]))?)?;
    evidence["version"] = json!(frozen.id()?);
    Ok((status, evidence))
}
fn worker(h: Hub, epoch: u64) {
    #[cfg(windows)]
    let mut full = true;
    loop {
        let Ok(mut q) = lock(&h) else { return };
        if q.epoch != epoch || q.batch.state != State::Running {
            return;
        }
        let mut b = q.batch.clone();
        if let Err(e) = ready(&h.base) {
            b.state = State::Paused;
            let _ = q.commit(&h.base, b);
            q.error = Some(e.to_string());
            return;
        }
        let i = b.done;
        let real = b.real;
        let control = q.control.clone();
        control.phase.store(0, Ordering::Release);
        b.history.push(Attempt {
            index: i,
            start: clock(),
            end: None,
            result: String::new(),
            evidence: None,
        });
        if q.commit(&h.base, b).is_err() {
            return;
        }
        let root = q.batch.root(&h.base);
        drop(q);
        if real {
            #[cfg(windows)]
            let outcome = {
                let r = verified_fixture(&h, epoch, &root, i, &control, full);
                full = false;
                r
            };
            #[cfg(not(windows))]
            let outcome: Result<(&str, Value)> = Err(anyhow::anyhow!("仅支持 Windows"));
            let Ok(mut q) = lock(&h) else { return };
            if epoch != q.epoch || !q.batch.active() {
                return;
            }
            let mut b = q.batch.clone();
            if control.cancelled() && ready(&h.base).is_ok() {
                b.close("教师停止");
                b.state = State::Stopped;
            } else {
                match outcome {
                    Ok((result, evidence)) => {
                        b.close(result);
                        b.history.last_mut().unwrap().evidence = Some(evidence);
                        b.done += 1;
                        if b.done == b.total() {
                            b.state = State::Done
                        } else if b.state == State::Pausing {
                            b.state = State::Paused
                        }
                    }
                    Err(e) => {
                        b.interrupt("执行受阻");
                        b.history.last_mut().unwrap().evidence =
                            Some(json!({"error":format!("{e:#}")}));
                    }
                }
            }
            if q.commit(&h.base, b).is_err() {
                return;
            }
            continue;
        }
        // Deterministic simulation only. No student process or toolchain is launched.
        let start = Instant::now();
        let duration = Duration::from_millis(if i % 10 == 3 { 700 } else { 350 });
        loop {
            std::thread::sleep(Duration::from_millis(25));
            let Ok(mut q) = lock(&h) else { return };
            if epoch != q.epoch || !q.batch.active() {
                return;
            }
            if start.elapsed() < duration && q.batch.fault.is_none() {
                continue;
            }
            let mut b = q.batch.clone();
            if let Err(e) = ready(&h.base) {
                b.interrupt("执行受阻");
                let _ = q.commit(&h.base, b);
                q.error = Some(e.to_string());
                return;
            }
            if let Some(f) = b.fault.take() {
                b.interrupt(if f == "cleanup" {
                    "清理失败"
                } else {
                    "磁盘告警"
                });
            } else {
                b.close(match i % 10 {
                    2 => "输出错误",
                    3 => "运行超时",
                    6 => "编译错误",
                    _ => "通过",
                });
                b.done += 1;
                if b.done == TOTAL {
                    b.state = State::Done
                } else if b.state == State::Pausing {
                    b.state = State::Paused
                }
            }
            if q.commit(&h.base, b).is_err() {
                return;
            }
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn running() -> Batch {
        Batch {
            id: "fixture".into(),
            state: State::Running,
            done: 3,
            history: (0..4)
                .map(|index| Attempt {
                    index,
                    evidence: None,
                    start: index as u64 * 200,
                    end: (index < 3).then_some(index as u64 * 200 + 100),
                    result: if index < 3 {
                        "通过".into()
                    } else {
                        String::new()
                    },
                })
                .collect(),
            fault: None,
            real: false,
            manifest: None,
            review: None,
        }
    }
    #[test]
    fn legacy_snapshot_keeps_checksum_and_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = r#"{"id":"legacy","state":"Paused","done":1,"history":[{"index":0,"start":1,"end":2,"result":"通过"}],"fault":null,"real":true}"#;
        fs::write(
            dir.path().join(FILE),
            format!(r#"{{"checksum":"{}","batch":{old}}}"#, digest(old)),
        )?;
        let q = Queue::load(dir.path());
        assert!(!q.invalid && q.batch.done == 1 && q.batch.manifest.is_none());
        Ok(())
    }
    #[test]
    fn restored_result_must_reference_its_frozen_manifest() -> Result<()> {
        use super::versions::{Manifest, Task, Tool};
        let manifest = Manifest {
            schema: 1,
            host: "host".into(),
            engine: "engine".into(),
            tasks: FIXTURES
                .iter()
                .map(|lang| Task {
                    language: lang.to_string(),
                    source: "fixture".into(),
                    cases: "case".into(),
                })
                .collect(),
            tools: FIXTURES
                .iter()
                .map(|lang| {
                    (
                        lang.to_string(),
                        Tool {
                            names: vec![],
                            files: 1,
                            hash: "tool".into(),
                        },
                    )
                })
                .collect(),
        };
        let mut b = running();
        b.real = true;
        let version = manifest.id()?;
        b.manifest = Some(manifest);
        for attempt in b.history.iter_mut().take(b.done) {
            attempt.evidence = Some(json!({"version":version}));
        }
        b.validate()?;
        b.history[1].evidence = Some(json!({"version":"different"}));
        let root = tempfile::tempdir()?;
        save(root.path(), &b)?;
        let loaded = Queue::load(root.path());
        assert!(loaded.invalid);
        assert!(loaded.error.unwrap().contains("第 2 项版本与批次不一致"));
        Ok(())
    }
    #[test]
    fn archive_returns_to_idle_after_restart() -> Result<()> {
        let root = tempfile::tempdir()?;
        save(root.path(), &Batch::default())?;
        let q = Queue::load(root.path());
        assert!(!q.invalid && q.batch.state == State::Idle);
        Ok(())
    }
    #[test]
    fn restart_excludes_downtime() -> Result<()> {
        let root = tempfile::tempdir()?;
        save(root.path(), &running())?;
        let q = Queue::load(root.path());
        ensure!(q.batch.state == State::Retry, "未进入重试");
        assert_eq!(q.view()["elapsed"], 300);
        assert_eq!(q.view()["eta"], 7700);
        assert_eq!(Queue::load(root.path()).view(), q.view());
        Ok(())
    }
    #[test]
    fn save_error_preserves_confirmed_results() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut q = Queue {
            batch: running(),
            ..Default::default()
        };
        let mut next = q.batch.clone();
        next.close("通过");
        next.done += 1;
        assert!(q.commit(&root.path().join("missing"), next).is_err());
        assert_eq!(q.batch.done, 3);
        assert_eq!(q.batch.history.last().unwrap().result, "保存失败");
        assert!(q.batch.state == State::Retry);
        Ok(())
    }
}
