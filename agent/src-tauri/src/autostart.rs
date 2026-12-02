//! 开机自启。
//!
//! 照 cc-switch 的做法直接用 `auto-launch`，不引 Tauri 插件：Windows 上它只是往
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 写一个字符串，用不着为这点
//! 事多一层抽象。per-user 安装也正好合用——写的是当前用户的注册表，不需要提权。

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

const APP_NAME: &str = "DDNS Agent";

/// 自启时带上的参数：启动后只留托盘，不弹主窗口。
pub const AUTOSTART_FLAG: &str = "--autostart";

fn launcher() -> Result<AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|err| format!("拿不到程序路径：{err}"))?;
    let path = exe.to_string_lossy();

    AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
        .set_app_path(path.as_ref())
        .set_args(&[AUTOSTART_FLAG])
        .build()
        .map_err(|err| format!("初始化开机自启失败：{err}"))
}

pub fn is_enabled() -> Result<bool, String> {
    launcher()?
        .is_enabled()
        .map_err(|err| format!("读取开机自启状态失败：{err}"))
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let launch = launcher()?;
    let result = if enabled {
        launch.enable()
    } else {
        launch.disable()
    };
    result.map_err(|err| {
        let action = if enabled { "启用" } else { "关闭" };
        format!("{action}开机自启失败：{err}")
    })
}
