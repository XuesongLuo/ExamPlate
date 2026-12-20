//! Fixed local controls only. This path cannot run submissions or caller-selected programs.
use super::job::Job;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs, io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Isolation::*, *},
    Storage::FileSystem::*,
    System::{JobObjects::*, Threading::*},
};

fn win(ok: i32) -> Result<()> {
    if ok == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
fn code(n: u32) -> Result<()> {
    if n != 0 {
        return Err(io::Error::from_raw_os_error(n as i32).into());
    }
    Ok(())
}
fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

struct Profile {
    name: Vec<u16>,
    sid: PSID,
    live: bool,
}
impl Profile {
    fn create() -> Result<Self> {
        let name = wide(format!("ExamJudge.Test.{}", &crate::exam::token()?[..24]));
        Self::create_named(name)
    }
    fn create_named(name: Vec<u16>) -> Result<Self> {
        let mut sid = null_mut();
        // SAFETY: all profile strings are NUL terminated. No capabilities requested.
        let hr = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            )
        };
        ensure!(hr == 0, "创建临时 AppContainer 失败 0x{hr:08x}");
        Ok(Self {
            name,
            sid,
            live: true,
        })
    }
    fn remove(&mut self) -> Result<()> {
        // SAFETY: delete only a profile successfully created by this instance.
        super::cleanup::CHECKS.confirm(self.delete_profile())
    }
    fn delete_profile(&mut self) -> Result<()> {
        let hr = unsafe { DeleteAppContainerProfile(self.name.as_ptr()) };
        ensure!(hr == 0, "临时配置清理失败 0x{hr:08x}");
        self.live = false;
        Ok(())
    }
    fn allow(&self, path: &Path, mask: u32) -> Result<()> {
        let path = wide(path);
        let mut acl = null_mut();
        let mut sd = null_mut();
        let mut updated = null_mut();
        // SAFETY: the descriptor owns the old ACL. Both allocations stay live
        // through SetNamedSecurityInfoW; only new, private test directories are used.
        unsafe {
            code(GetNamedSecurityInfoW(
                path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut acl,
                null_mut(),
                &mut sd,
            ))?;
            let mut entry = EXPLICIT_ACCESS_W {
                grfAccessPermissions: mask,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE,
                ..Default::default()
            };
            BuildTrusteeWithSidW(&mut entry.Trustee, self.sid);
            let result = code(SetEntriesInAclW(1, &entry, acl, &mut updated)).and_then(|_| {
                code(SetNamedSecurityInfoW(
                    path.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    null_mut(),
                    null_mut(),
                    updated,
                    null(),
                ))
            });
            LocalFree(sd);
            LocalFree(updated.cast());
            result
        }
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        if self.live {
            let _ = self.remove();
        }
        // SAFETY: CreateAppContainerProfile returns a SID owned by this object.
        unsafe {
            FreeSid(self.sid);
        }
    }
}

fn verify_token(process: HANDLE, expected: Option<PSID>) -> Result<()> {
    let mut token = null_mut();
    // SAFETY: Windows returns aligned structures within these usize buffers.
    // The variable length SID is compared before its backing buffer goes away.
    unsafe {
        win(OpenProcessToken(process, TOKEN_QUERY, &mut token))?;
        let handle = OwnedHandle::from_raw_handle(token);
        let mut buf = [0usize; 128];
        let mut len = 0;
        for class in [TokenIsAppContainer, TokenCapabilities, TokenAppContainerSid] {
            win(GetTokenInformation(
                handle.as_raw_handle(),
                class,
                buf.as_mut_ptr().cast(),
                size_of_val(&buf) as u32,
                &mut len,
            ))?;
            let first = *buf.as_ptr().cast::<u32>();
            if class == TokenIsAppContainer {
                ensure!(first == 1, "未进入 AppContainer")
            } else if class == TokenCapabilities {
                ensure!(first == 0, "发现额外能力授权")
            } else {
                let sid =
                    (*buf.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer;
                ensure!(
                    !sid.is_null() && expected.is_none_or(|s| EqualSid(sid, s) != 0),
                    "容器身份不匹配"
                );
            }
        }
    }
    Ok(())
}
fn member(process: HANDLE, job: HANDLE) -> Result<()> {
    let mut yes = 0;
    // SAFETY: caller supplies live handles or NULL to query membership of any job.
    win(unsafe { IsProcessInJob(process, job, &mut yes) })?;
    ensure!(yes != 0, "未加入资源限制作业");
    Ok(())
}

struct Attributes(Vec<usize>);
impl Attributes {
    fn new(count: u32) -> Result<Self> {
        let mut bytes = 0;
        // SAFETY: first call obtains required size, second uses aligned storage.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut bytes);
            ensure!(bytes > 0, "无法查询启动属性大小");
            let mut buf = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            win(InitializeProcThreadAttributeList(
                buf.as_mut_ptr().cast(),
                count,
                0,
                &mut bytes,
            ))?;
            Ok(Self(buf))
        }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: only successfully initialized buffers reach Drop.
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) }
    }
}
fn launch(
    profile: &Profile,
    expected: &Profile,
    exe: &Path,
    port: u16,
    job: &Job,
) -> Result<(u32, u32, usize)> {
    let mut cmd = std::process::Command::new(exe);
    cmd.current_dir(exe.parent().unwrap())
        .arg("--isolation-probe")
        .arg(port.to_string());
    let work = exe.parent().unwrap().parent().unwrap().join("work");
    let process = spawn(profile, expected, &cmd, &work, job, None)?;
    let p = process.as_raw_handle();
    // SAFETY: process is owned until the final exit code is read.
    unsafe {
        let wait = WaitForSingleObject(p, 12000);
        let (peak, count, limit) = job.finish()?;
        ensure!(wait == WAIT_OBJECT_0, "隔离自检超时或等待失败");
        ensure!(limit == 256 * 1024 * 1024, "作业内存限制不符");
        let mut exit = 0;
        win(GetExitCodeProcess(p, &mut exit))?;
        Ok((exit, count, peak))
    }
}

fn spawn(
    profile: &Profile,
    expected: &Profile,
    cmd: &std::process::Command,
    work: &Path,
    job: &Job,
    mut pipes: Option<[HANDLE; 3]>,
) -> Result<OwnedHandle> {
    let cwd = wide(cmd.get_current_dir().context("缺少工作区")?);
    let exe = Path::new(cmd.get_program());
    ensure!(exe.is_absolute(), "工具路径必须为绝对路径");
    let mut args = Vec::new();
    // Only fixed arguments. Reject embedded quotes and trailing backslashes.
    for arg in std::iter::once(cmd.get_program()).chain(cmd.get_args()) {
        let v = arg.to_str().context("参数编码错误")?;
        ensure!(
            !v.contains(['"', '\0']) && !v.ends_with('\\'),
            "不支持的自检参数"
        );
        args.extend(format!("\"{v}\" ").encode_utf16());
    }
    args.push(0);
    let system = env::var("SystemRoot")?;
    let folder = work.display();
    let mut vars = vec![
        format!("APPDATA={folder}"),
        format!("LOCALAPPDATA={folder}"),
        format!("SystemRoot={system}"),
        format!("TEMP={folder}"),
        format!("TMP={folder}"),
        format!("USERPROFILE={folder}"),
        format!("windir={system}"),
    ];
    for (k, v) in cmd.get_envs() {
        if let Some(v) = v {
            ensure!(
                matches!(k.to_str(), Some("INCLUDE" | "LIB" | "PATH")),
                "意外的工具环境变量"
            );
            vars.push(format!("{}={}", k.to_string_lossy(), v.to_string_lossy()));
        }
    }
    vars.sort_by_key(|v| v.to_ascii_uppercase());
    let env = wide(vars.join("\0") + "\0");
    let exe = wide(exe);
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: profile.sid,
        ..Default::default()
    };
    let mut attributes = Attributes::new(if pipes.is_some() { 2 } else { 1 })?;
    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of_val(&si) as u32;
    si.lpAttributeList = attributes.0.as_mut_ptr().cast();
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: all buffers including the capability SID live through CreateProcessW.
    // Only the three explicitly listed pipe ends may be inherited.
    unsafe {
        win(UpdateProcThreadAttribute(
            si.lpAttributeList,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&raw const caps).cast(),
            size_of_val(&caps),
            null_mut(),
            null(),
        ))?;
        if let Some(h) = pipes.as_mut() {
            for handle in h.iter() {
                win(SetHandleInformation(
                    *handle,
                    HANDLE_FLAG_INHERIT,
                    HANDLE_FLAG_INHERIT,
                ))?;
            }
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            [
                si.StartupInfo.hStdInput,
                si.StartupInfo.hStdOutput,
                si.StartupInfo.hStdError,
            ] = *h;
            win(UpdateProcThreadAttribute(
                si.lpAttributeList,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                h.as_mut_ptr().cast(),
                size_of_val(h),
                null_mut(),
                null(),
            ))?;
        }
        win(CreateProcessW(
            exe.as_ptr(),
            args.as_mut_ptr(),
            null(),
            null(),
            pipes.is_some() as i32,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_UNICODE_ENVIRONMENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW,
            env.as_ptr().cast(),
            cwd.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        ))
        .context("受限进程创建失败")?;
        let process = OwnedHandle::from_raw_handle(pi.hProcess);
        let thread = OwnedHandle::from_raw_handle(pi.hThread);
        let p = process.as_raw_handle();
        let j = job.0.as_raw_handle();
        let start = (|| -> Result<()> {
            win(AssignProcessToJobObject(j, p)).context("绑定作业失败")?;
            member(p, j)?;
            verify_token(p, Some(expected.sid))?;
            ensure!(
                ResumeThread(thread.as_raw_handle()) == 1,
                "恢复自检进程失败"
            );
            Ok(())
        })();
        if let Err(e) = start {
            super::cleanup::CHECKS.confirm(win(TerminateProcess(p, 1)))?;
            super::cleanup::CHECKS.confirm(if WaitForSingleObject(p, 3000) == WAIT_OBJECT_0 {
                Ok(())
            } else {
                Err(anyhow::anyhow!("挂起进程未清理"))
            })?;
            return Err(e);
        }
        Ok(process)
    }
}

pub(super) struct Child {
    pub process: OwnedHandle,
    pub stdin: io::PipeWriter,
    pub stdout: io::PipeReader,
    pub stderr: io::PipeReader,
}
// The marker lives outside the container ACL. Only derive names in our batch namespace.
fn batch_name(root: &Path, nonce: &str) -> Vec<u16> {
    wide(format!(
        "ExamJudge.Batch.{}",
        &crate::exam::digest(format!("{}:{nonce}", root.display()))[..24]
    ))
}
pub(super) fn recover(root: &Path) -> Result<()> {
    let marker = root.join("active-profile");
    if marker.try_exists()? {
        let nonce = fs::read_to_string(&marker)?;
        let name = batch_name(root, &nonce);
        // SAFETY: the profile name is NUL terminated and derived from this batch.
        let hr = unsafe { DeleteAppContainerProfile(name.as_ptr()) } as u32;
        ensure!(
            matches!(hr, 0 | 0x80070002 | 0x80070003 | 0x80070490),
            "无法回收中断容器 0x{hr:08x}"
        );
    }
    Ok(())
}
pub(super) fn run<T>(
    mut cmd: std::process::Command,
    job: &Job,
    control: Option<&super::super::queue::Control>,
    monitor: impl FnOnce(Child) -> Result<T>,
) -> Result<T> {
    let dir = cmd.get_current_dir().context("缺少自检目录")?.to_owned();
    let root = dir.parent().context("缺少工作目录")?;
    let marker = root.join("active-profile");
    let tracked = control.is_some() || root.file_name().is_some_and(|n| n == "solidity-work-v1");
    let mut profile = if tracked {
        let nonce = crate::exam::token()?;
        let mut f = fs::File::create_new(&marker)?;
        std::io::Write::write_all(&mut f, nonce.as_bytes())?;
        f.sync_all()?;
        Profile::create_named(batch_name(root, &nonce))?
    } else {
        Profile::create()?
    };
    let result = (|| {
        let tools = dir.join("tools");
        let rx = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE;
        let native = Path::new(cmd.get_program()).parent() == Some(dir.as_path());
        profile.allow(&dir, if native { rx } else { FILE_GENERIC_READ })?;
        let work = dir.join("scratch");
        fs::create_dir(&tools)?;
        profile.allow(&tools, rx)?;
        fs::create_dir(&work)?;
        let rw = FILE_GENERIC_READ | FILE_GENERIC_WRITE | DELETE | FILE_DELETE_CHILD;

        profile.allow(&work, rw)?;
        // Windows expands TEMP relative to LOCALAPPDATA for AppContainer tools.
        let package = String::from_utf16(&profile.name[..profile.name.len() - 1])?;
        fs::create_dir_all(work.join("Packages").join(package).join("AC").join("Temp"))?;
        let program = super::stage::prepare(&mut cmd, &tools)?;
        let mut staged = std::process::Command::new(&program);
        let msvc = program
            .file_name()
            .is_some_and(|v| v.eq_ignore_ascii_case("cl.exe"));
        staged
            .args(cmd.get_args())
            .current_dir(if msvc { &work } else { &dir });
        for (k, v) in cmd.get_envs() {
            if let Some(v) = v {
                staged.env(k, v);
            }
        }

        let (input, stdin) = io::pipe()?;
        let (stdout, output) = io::pipe()?;
        let (stderr, error) = io::pipe()?;
        super::disk::reserve(&work, 0)?;
        ensure!(!control.is_some_and(|c| c.cancelled()), "已停止");
        let process = spawn(
            &profile,
            &profile,
            &staged,
            &work,
            job,
            Some([
                input.as_raw_handle(),
                output.as_raw_handle(),
                error.as_raw_handle(),
            ]),
        )?;
        drop((input, output, error));
        monitor(Child {
            process,
            stdin,
            stdout,
            stderr,
        })
    })();
    if result.is_err() {
        job.finish()?;
    }
    profile.remove()?;
    if tracked {
        fs::remove_file(marker)?;
    }
    result
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}
fn denied<T>(r: io::Result<T>) -> bool {
    r.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}
const MAGIC: u32 = 0x456A0000;
const CHECKS: [&str; 7] = [
    "输入读取",
    "输入禁止改写",
    "工作区写入",
    "宿主模拟文件拒绝读写",
    "另一容器文件拒绝读写",
    "本机测试端口无法连通",
    "子进程继承限制",
];

pub(crate) fn child() -> Result<()> {
    // SAFETY: current-process pseudo-handle is valid throughout this call.
    let p = unsafe { GetCurrentProcess() };
    verify_token(p, None)?;
    member(p, null_mut())?;
    let port = env::args().nth(2).context("缺少自检端口")?.parse()?;
    let mut bits = MAGIC;
    let mut check = |i: u32, ok: bool| {
        if ok {
            bits |= 1 << i
        }
    };
    check(0, fs::read("input.txt").is_ok_and(|v| v == b"sample"));
    check(
        1,
        denied(fs::OpenOptions::new().write(true).open("input.txt")),
    );
    check(2, fs::write("../work/result.txt", b"ok").is_ok());
    check(
        3,
        denied(fs::read("../host.txt"))
            && denied(fs::OpenOptions::new().write(true).open("../host.txt")),
    );
    check(
        4,
        denied(fs::read("../other/data.txt"))
            && denied(fs::OpenOptions::new().write(true).open("../other/data.txt")),
    );
    let network = TcpStream::connect_timeout(&addr(port), Duration::from_millis(1500));
    let timed = matches!(&network,Err(e) if e.kind()==io::ErrorKind::TimedOut);
    check(5, timed || denied(network));
    check(7, timed);
    let studio = TcpStream::connect_timeout(&addr(8080), Duration::from_millis(1500));
    let studio_timeout = matches!(&studio,Err(e) if e.kind()==io::ErrorKind::TimedOut);
    check(8, studio_timeout || denied(studio));
    check(9, studio_timeout);
    if env::args().nth(3).is_none() {
        use std::os::windows::process::CommandExt;
        let result = std::process::Command::new(env::current_exe()?)
            .args(["--isolation-probe", &port.to_string(), "leaf"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()?;
        check(
            6,
            result
                .code()
                .is_some_and(|v| (v as u32 & !(128 | 512)) == (MAGIC | 63 | 256)),
        );
    }
    std::process::exit(bits as i32)
}

pub(super) fn probe(dir: &Path) -> Result<Value> {
    let start = Instant::now();
    super::cleanup::locked_file_control(dir)?;
    let studio_control = || -> Result<()> {
        TcpStream::connect_timeout(&addr(8080), Duration::from_secs(1))
            .context("阅卷端口对照连接失败，无法确认隔离")?;
        Ok(())
    };
    studio_control()?;
    let listener = TcpListener::bind(addr(0))?;
    let local = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let connect = || -> Result<()> {
        let stream = TcpStream::connect_timeout(&local, Duration::from_secs(1))?;
        let end = Instant::now() + Duration::from_secs(1);
        let (_, from) = loop {
            match listener.accept() {
                Ok(v) => break v,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => return Err(e).context("监听端未收到对照连接"),
            }
        };
        ensure!(from == stream.local_addr()?, "监听端出现意外连接");
        Ok(())
    };
    connect()?;
    let bin = dir.join("bin");
    let work = dir.join("work");
    fs::create_dir(&bin)?;
    fs::create_dir(&work)?;
    let mut other = Profile::create()?;
    let other_dir = dir.join("other");
    fs::create_dir(&other_dir)?;
    other.allow(&other_dir, FILE_GENERIC_READ | FILE_GENERIC_WRITE)?;
    for file in ["host.txt", "other/data.txt"] {
        let path = dir.join(file);
        fs::write(&path, b"private")?;
        ensure!(fs::read(path)? == b"private", "宿主对照文件不可读");
    }
    let mut profile = Profile::create()?;
    let run = (|| -> Result<_> {
        profile.allow(&bin, FILE_GENERIC_READ | FILE_GENERIC_EXECUTE)?;
        profile.allow(&work, FILE_GENERIC_READ | FILE_GENERIC_WRITE)?;
        let exe = bin.join("probe.exe");
        super::disk::copy(env::current_exe()?, &exe)?;
        fs::write(bin.join("input.txt"), b"sample")?;
        // A live file handle cannot represent a Windows job. Assignment must fail
        // while suspended, before the probe writes any output.
        let invalid = Job(fs::File::open(bin.join("input.txt"))?.into());
        let failure = launch(&profile, &profile, &exe, local.port(), &invalid)
            .err()
            .context("无效作业被接受")?;
        ensure!(
            failure.to_string() == "绑定作业失败" && !work.join("result.txt").try_exists()?,
            "绑定失败对照异常：{failure:#}"
        );
        let job = Job::new(256)?;
        // A second identity is the negative control. It must fail before ResumeThread.
        let negative = Job::new(256)?;
        let err = launch(&profile, &other, &exe, local.port(), &negative)
            .err()
            .context("错误身份被接受")?;
        ensure!(
            err.to_string() == "容器身份不匹配",
            "身份对照测试失败：{err:#}"
        );
        negative.finish()?;
        ensure!(
            !work.join("result.txt").try_exists()?,
            "身份错误的进程产生了输出"
        );
        launch(&profile, &profile, &exe, local.port(), &job)
    })();
    profile.remove()?;
    other.remove()?;
    let (bits, count, peak) = run?;
    ensure!(bits & 0xffff0000 == MAGIC, "隔离自检异常退出 0x{bits:08x}");
    let no_connection = listener
        .accept()
        .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock);
    connect()?;
    studio_control()?;
    let studio_ok = bits & 256 != 0;
    let studio_state = if !studio_ok {
        "未通过"
    } else if bits & 512 != 0 {
        "连接超时"
    } else {
        "拒绝访问"
    };
    let mut checks = vec![
        json!({"name":"清理失败阻止后续执行，释放后已清理","ok":true}),
        json!({"name":"作业绑定失败时停止启动","ok":true}),
        json!({"name":format!("阅卷端口 8080 · {studio_state}"),"ok":studio_ok}),
        json!({"name":"AppContainer 身份与零能力令牌","ok":true}),
        json!({"name":"Job Object 归属与限额","ok":true}),
        json!({"name":"身份不符时停止启动","ok":true}),
    ];
    for (i, name) in CHECKS.iter().enumerate() {
        let mut ok = bits & (1 << i) != 0;
        if i == 2 {
            ok &= fs::read(work.join("result.txt")).is_ok_and(|v| v == b"ok")
        }
        if i == 5 {
            ok &= no_connection;
            let outcome = if !ok {
                "未通过"
            } else if bits & 128 != 0 {
                "超时，监听端未收到连接"
            } else {
                "拒绝访问"
            };
            checks.push(json!({"name":format!("回环端口 · {outcome}"),"ok":ok}));
            continue;
        }
        if i == 6 {
            ok &= count >= 2
        }
        checks.push(json!({"name":name,"ok":ok}));
    }
    let passed = checks.iter().all(|r| r["ok"] == true);
    Ok(
        json!({"passed":passed,"status":if passed{"本机样例通过"}else{"部分权限未验证"},"checks":checks,"cases":[],"processes":count,"peak":peak,"elapsed":start.elapsed().as_millis()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_profile_refused_without_removing_owner() -> Result<()> {
        let mut owner = Profile::create()?;
        let error = Profile::create_named(owner.name.clone())
            .err()
            .context("意外复用了现有容器")?;
        ensure!(
            error.to_string().contains("0x800700b7"),
            "预期容器名称冲突：{error:#}"
        );
        owner.remove()
    }
}
