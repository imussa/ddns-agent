use std::time::Duration;

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::logging;

/// 检查到的版本信息，直接给前端展示
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    /// 发布时间，服务端没写就是空串
    pub date: String,
}

/// 关于页用的构建信息
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub endpoint: String,
    /// 内置公钥的指纹，方便核对客户端认的是哪把钥匙
    pub key_fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressPayload {
    downloaded: u64,
    total: Option<u64>,
}

/// 配置里启用的更新源，顺序原样保留。一个都没启用就返回空，
/// 交给插件回落到 tauri.conf.json 里写死的那份。
fn endpoints(app: &AppHandle) -> Vec<Url> {
    let sources = app
        .try_state::<crate::AppState>()
        .and_then(|state| {
            state
                .config
                .lock()
                .ok()
                .map(|guard| guard.update_sources.clone())
        })
        .unwrap_or_default();

    sources
        .iter()
        .filter(|source| source.enabled)
        .filter_map(|source| Url::parse(source.url.trim()).ok())
        .collect()
}

pub async fn check(app: &AppHandle) -> Result<Option<Update>, String> {
    let mut builder = app.updater_builder();
    let urls = endpoints(app);
    if !urls.is_empty() {
        builder = builder.endpoints(urls).map_err(|err| err.to_string())?;
    }
    let updater = builder.build().map_err(|err| err.to_string())?;
    updater.check().await.map_err(|err| err.to_string())
}

fn to_info(update: &Update) -> UpdateInfo {
    UpdateInfo {
        version: update.version.clone(),
        notes: update.body.clone().unwrap_or_default(),
        date: update.date.map(|d| d.to_string()).unwrap_or_default(),
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    match check(&app).await? {
        Some(update) => {
            let info = to_info(&update);
            logging::emit(&app, "INFO", format!("发现新版本 {}", info.version));
            Ok(Some(info))
        }
        None => {
            logging::emit(&app, "INFO", "已是最新版本");
            Ok(None)
        }
    }
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let update = check(&app)
        .await?
        .ok_or_else(|| "没有可用的更新".to_string())?;
    logging::emit(&app, "INFO", format!("开始下载 {}", update.version));
    let handle = app.clone();
    let mut downloaded = 0u64;
    update
        .download_and_install(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = handle.emit("updater://progress", ProgressPayload { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(|err| err.to_string())?;
    // Windows 上插件自己拉起安装包后直接 exit，这里基本走不到
    Ok(())
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    let config = app.config();
    let updater = config.plugins.0.get("updater");
    let pubkey = updater
        .and_then(|value| value.get("pubkey"))
        .and_then(|value| value.as_str())
        .unwrap_or_default();

    // 显示当前生效的第一个源，用户改完顺序这里会跟着变
    let endpoint = endpoints(&app)
        .first()
        .map(|url| url.to_string())
        .unwrap_or_default();

    AppInfo {
        version: app.package_info().version.to_string(),
        endpoint,
        key_fingerprint: fingerprint(pubkey),
    }
}

fn fingerprint(pubkey: &str) -> String {
    if pubkey.is_empty() {
        return String::new();
    }
    let digest = Sha256::digest(pubkey.as_bytes());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join("")
}

/// 启动后查一次，之后每 24 小时一次；发现新版本推给界面，不打断用户
pub fn spawn_auto_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // 等等再查，别跟启动时的连接抢带宽
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut announced = String::new();
        loop {
            match check(&app).await {
                Ok(Some(update)) => {
                    let info = to_info(&update);
                    if info.version != announced {
                        logging::emit(&app, "INFO", format!("发现新版本 {}", info.version));
                        let _ = app.emit("updater://available", &info);
                        announced = info.version.clone();
                    }
                }
                Ok(None) => logging::emit(&app, "INFO", "已是最新版本"),
                Err(err) => logging::emit(&app, "WARN", format!("检查更新失败：{err}")),
            }
            tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
        }
    });
}
