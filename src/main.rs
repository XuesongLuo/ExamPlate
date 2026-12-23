mod backup;
mod bank;
mod browser;
mod coding;
mod exam;
mod judge;
mod marking;
mod routes;
mod storage;

use anyhow::{Context, Result, ensure};
use std::{env, net::Ipv4Addr, path::PathBuf};
use tokio::net::TcpListener;

fn main() -> Result<()> {
    #[cfg(windows)]
    if env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--isolation-probe")
    {
        return backup::studio::engine::isolation::child();
    }
    #[cfg(windows)]
    if env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--prepare-tools")
    {
        let mut args = env::args_os().skip(2);
        let kind = args.next().context("缺少工具类型")?;
        let base = args.next().context("缺少输出目录")?;
        ensure!(args.next().is_none(), "参数过多");
        return backup::studio::engine::portable::prepare(
            kind.to_str().context("工具类型无效")?,
            std::path::Path::new(&base),
        );
    }
    serve()
}

#[tokio::main]
async fn serve() -> Result<()> {
    let exe = env::current_exe()?;
    let judge = exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("ExamJudge.exe"));
    if judge
        || exe
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("ExamReview.exe"))
    {
        let admin = TcpListener::bind((Ipv4Addr::LOCALHOST, 8080))
            .await
            .context("请先关闭已启动的考试平台")?;
        let root = exe.parent().context("程序目录无效")?;
        #[cfg(windows)]
        if judge && let Err(e) = backup::studio::engine::chain::recover_startup() {
            eprintln!("合约工作目录清理失败，保留人工阅卷：{e:#}");
        }
        if judge && env::args_os().len() == 1 {
            let app = backup::studio::routes(root.join("ExamJudgeData"), exam::token()?)?;
            println!("ExamJudge 阅卷中心 http://127.0.0.1:8080/  按 Ctrl+C 退出");
            #[cfg(windows)]
            {
                use std::io::IsTerminal;
                use std::os::windows::process::CommandExt;
                if std::io::stdout().is_terminal()
                    && let Some(win) = env::var_os("SystemRoot")
                {
                    let _ = std::process::Command::new(PathBuf::from(win).join("explorer.exe"))
                        .arg("http://127.0.0.1:8080/")
                        .creation_flags(0x08000000)
                        .spawn();
                }
            }
            axum::serve(admin, app)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
            return Ok(());
        }
        let (root, dir) = if judge {
            let mut args = env::args_os().skip(1);
            let source = PathBuf::from(
                args.next()
                    .context("请将可信的 .examzip 文件拖到 ExamJudge.exe 上")?,
            );
            ensure!(args.next().is_none(), "一次只能打开一个考试包");
            let root = backup::exchange::import(&source, &root.join("ExamJudgeData")).await?;
            let dir = root.join("work");
            (root, dir)
        } else {
            (root.to_owned(), backup::workspace(root).await?)
        };

        let db = storage::Storage::open(&dir).await?;
        if judge {
            crate::marking::initialize_grades(&db.pool).await?;
        }
        let backups = backup::Backups::new(dir.clone(), root.join("backups"));
        let status = routes::TeacherStatus {
            data_dir: dir.display().to_string(),
            student_url: String::new(),
            exam_judge: judge,
        };
        let app = backups.watch(routes::teacher(
            status,
            db.pool.clone(),
            exam::token()?,
            &backups,
        ));
        println!(
            "单场阅卷 http://127.0.0.1:8080/  工作目录 {}  按 Ctrl+C 退出",
            dir.display()
        );
        axum::serve(admin, app)
            .with_graceful_shutdown(async {
                let _ = tokio::signal::ctrl_c().await;
            })
            .await?;
        db.pool.close().await;
        return Ok(());
    }
    let mut args = env::args_os().skip(1);
    let first = args.next();
    if first.as_deref() == Some(std::ffi::OsStr::new("--restore")) {
        let source = PathBuf::from(args.next().context("请指定包含 manifest.json 的快照目录")?);
        let target = PathBuf::from(args.next().context("请指定不存在的新目录")?);
        ensure!(
            args.next().is_none(),
            "用法：examplate.exe --restore 快照目录 新数据目录"
        );
        return backup::restore_cli(&source, &target).await;
    }
    let dir = match first {
        Some(path) => PathBuf::from(path),
        None => env::current_exe()?
            .parent()
            .context("无法确定程序目录")?
            .join("data"),
    };
    let ip = match args.next() {
        Some(value) => value
            .to_string_lossy()
            .parse::<Ipv4Addr>()
            .context("请输入机房网卡 IPv4 地址")?,
        None => Ipv4Addr::LOCALHOST,
    };
    let dir = std::path::absolute(dir)?;
    let backup_dir = std::path::absolute(
        args.next()
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("backups")),
    )?;
    ensure!(
        args.next().is_none() && !ip.is_unspecified(),
        "用法：examplate.exe [数据目录] [指定网卡 IPv4 地址] [备份目录]"
    );
    let admin = TcpListener::bind((Ipv4Addr::LOCALHOST, 8080))
        .await
        .context("无法监听教师端，请检查 8080 端口是否被占用")?;
    let students = TcpListener::bind((ip, 8081))
        .await
        .context("无法监听学生端，请检查网卡地址与 8081 端口")?;
    let db = storage::Storage::open(&dir)
        .await
        .with_context(|| format!("打开数据目录失败：{}", dir.display()))?;
    marking::sweep(&db.pool).await.context("补收过期答卷失败")?;
    let backups = backup::Backups::new(dir.clone(), backup_dir.clone());
    let scheduler = tokio::spawn(backups.clone().schedule(db.pool.clone()));
    let alarms = backups.clone();
    let background = db.pool.clone();
    let collector = tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            if let Err(err) = marking::sweep(&background).await {
                alarms.failed_write();
                eprintln!("自动收卷失败，将重试：{err}")
            }
        }
    });
    if !browser::available() {
        eprintln!("免安装浏览器缺失或校验失败，请检查程序同目录 ExamBrowser.zip");
    }
    let status = routes::TeacherStatus {
        data_dir: dir.display().to_string(),
        student_url: format!("http://{ip}:8081/"),
        exam_judge: false,
    };
    println!(
        "教师端 http://127.0.0.1:8080/\n学生端 {}\n数据目录 {}\n备份目录 {}\n按 Ctrl+C 停止服务",
        status.student_url,
        status.data_dir,
        backup_dir.display()
    );
    tokio::select! {
        result=axum::serve(admin,backups.watch(routes::teacher(status, db.pool.clone(), exam::token()?,&backups)))=>result?,
        result=axum::serve(students,backups.watch(routes::student(db.pool.clone())))=>result?,
        result=tokio::signal::ctrl_c()=>result?,
    }
    collector.abort();
    scheduler.abort();
    db.pool.close().await;
    Ok(())
}
