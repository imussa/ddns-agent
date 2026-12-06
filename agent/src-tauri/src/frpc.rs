//! frpc 子进程：拉起、看住、带走。
//!
//! 我们不自己实现 frp 协议，只把官方 frpc.exe 当子进程管起来：配置由页面
//! 生成，进程随应用启停，日志转进界面。

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::AppHandle;

use crate::logging;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FrpcStatus {
    pub running: bool,
    pub pid: Option<u32>,
    /// 上一次退出的退出码
    pub last_exit: Option<i32>,
    /// 上一次退出的毫秒时间戳
    pub last_exit_at: Option<u64>,
}

#[derive(Default)]
pub struct FrpcRunner {
    child: Mutex<Option<Child>>,
    /// job object 句柄：应用哪怕是被任务管理器强杀，系统关掉这个句柄时
    /// 也会连带杀掉 frpc，不会留一个孤儿进程占着同一个 proxy 名。
    job: Mutex<Option<usize>>,
    last_exit: Mutex<Option<(i32, u64)>>,
}

impl FrpcRunner {
    /// 拉起 frpc，返回 pid。已经有一个在跑就先停掉。
    pub fn start(&self, app: &AppHandle, exe: &Path, config: &Path) -> Result<u32, String> {
        self.stop();

        if !exe.exists() {
            return Err(format!("找不到 frpc：{}", exe.display()));
        }
        if !config.exists() {
            return Err(format!("找不到配置文件：{}", config.display()));
        }

        let mut command = Command::new(exe);
        command
            .arg("-c")
            .arg(config)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // 不加这个，每次启动都会闪一个黑窗口
            command.creation_flags(0x0800_0000);
        }

        let mut child = command
            .spawn()
            .map_err(|err| format!("启动 frpc 失败：{err}"))?;
        let pid = child.id();

        match bind_job(pid) {
            Ok(handle) => *lock(&self.job) = Some(handle),
            Err(err) => logging::emit(
                app,
                "WARN",
                format!("frpc 未能绑定到 job（{err}），应用异常退出时可能留下残留进程"),
            ),
        }

        if let Some(stdout) = child.stdout.take() {
            pipe_logs(app.clone(), stdout);
        }
        if let Some(stderr) = child.stderr.take() {
            pipe_logs(app.clone(), stderr);
        }

        *lock(&self.child) = Some(child);
        logging::emit(app, "INFO", format!("frpc 已启动（pid {pid}）"));
        Ok(pid)
    }

    /// 停掉 frpc。没在跑就什么都不做。
    pub fn stop(&self) {
        let taken = { lock(&self.child).take() };
        if let Some(mut child) = taken {
            let _ = child.kill();
            if let Ok(status) = child.wait() {
                if let Some(code) = status.code() {
                    *lock(&self.last_exit) = Some((code, now_millis()));
                }
            }
        }
        close_job(&self.job);
    }

    /// 回收已经退出的子进程，顺便把退出码记下来。
    pub fn poll(&self) -> FrpcStatus {
        let mut exited = None;
        let mut running = false;
        let mut pid = None;

        {
            let mut guard = lock(&self.child);
            if let Some(child) = guard.as_mut() {
                match child.try_wait() {
                    Ok(None) => {
                        running = true;
                        pid = Some(child.id());
                    }
                    Ok(Some(status)) => {
                        exited = Some(status.code().unwrap_or(-1));
                        *guard = None;
                    }
                    Err(_) => {
                        *guard = None;
                    }
                }
            }
        }

        if let Some(code) = exited {
            *lock(&self.last_exit) = Some((code, now_millis()));
            close_job(&self.job);
        }

        let last = *lock(&self.last_exit);

        FrpcStatus {
            running,
            pid,
            last_exit: last.map(|(code, _)| code),
            last_exit_at: last.map(|(_, at)| at),
        }
    }

    pub fn is_running(&self) -> bool {
        self.poll().running
    }
}

/// 找 frpc.exe：打包后和主程序同目录（Tauri 会把 sidecar 名里的 target triple
/// 去掉），开发时也在 target/debug 旁边。
pub fn exe_path() -> Result<PathBuf, String> {
    let dir = std::env::current_exe()
        .map_err(|err| format!("拿不到程序路径：{err}"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "拿不到程序所在目录".to_string())?;

    for name in ["frpc.exe", "frpc-x86_64-pc-windows-msvc.exe"] {
        let candidate = dir.join(name);
        if candidate.exists() {
            return Ok(candidate);
        }
    }

    Err(format!(
        "在 {} 里找不到 frpc.exe，安装包可能不完整",
        dir.display()
    ))
}

fn pipe_logs(app: AppHandle, reader: impl Read + Send + 'static) {
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines() {
            match line {
                Ok(line) => {
                    let line = line.trim();
                    if !line.is_empty() {
                        logging::emit(&app, "INFO", format!("frpc {line}"));
                    }
                }
                Err(_) => break,
            }
        }
    });
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

fn close_job(job: &Mutex<Option<usize>>) {
    let handle = { lock(job).take() };
    if let Some(handle) = handle {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(handle as *mut std::ffi::c_void);
        }
        #[cfg(not(windows))]
        let _ = handle;
    }
}

/// 把子进程绑进一个「最后一个句柄关闭就杀掉所有进程」的 job object。
#[cfg(windows)]
fn bind_job(pid: u32) -> Result<usize, String> {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{CloseHandle, FALSE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err("CreateJobObjectW 失败".to_string());
        }

        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const c_void,
            size,
        ) == 0
        {
            CloseHandle(job);
            return Err("SetInformationJobObject 失败".to_string());
        }

        let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, FALSE, pid);
        if process.is_null() {
            CloseHandle(job);
            return Err("OpenProcess 失败".to_string());
        }

        let assigned = AssignProcessToJobObject(job, process);
        CloseHandle(process);
        if assigned == 0 {
            CloseHandle(job);
            return Err("AssignProcessToJobObject 失败".to_string());
        }

        Ok(job as usize)
    }
}

#[cfg(not(windows))]
fn bind_job(_pid: u32) -> Result<usize, String> {
    Err("当前平台没有 job object".to_string())
}
