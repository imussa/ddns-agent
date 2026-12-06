#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod atomic;
mod autostart;
mod config;
mod frp;
mod frpc;
mod logging;
mod mqtt;
mod probe;
mod reporter;
mod signing;
mod tray_panel;
mod updater;

use std::sync::Mutex;
use std::time::Duration;

use tauri::{
    tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WindowEvent,
};

use crate::config::{AppConfig, MqttConfig};
use crate::frp::FrpConfig;
use crate::frpc::{FrpcRunner, FrpcStatus};
use crate::mqtt::{MqttManager, RegisterAck, ReportResult, Status, StatusPayload};
use crate::probe::ProbeResult;
use crate::reporter::{Reporter, ReporterState};

pub(crate) struct AppState {
    pub(crate) config: Mutex<AppConfig>,
    mqtt: MqttManager,
    reporter: Reporter,
    frp: Mutex<FrpConfig>,
    frpc: FrpcRunner,
    /// 启动阶段的告警（配置损坏之类）。窗口还没加载完时 emit 出去没人接，
    /// 界面起来后主动取一次。
    startup_notes: Mutex<Vec<String>>,
}

#[tauri::command]
fn startup_notes(state: State<'_, AppState>) -> Vec<String> {
    state
        .startup_notes
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn frp_get_config(state: State<'_, AppState>) -> FrpConfig {
    state
        .frp
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// 启动前能自己挑出来的毛病，交给界面提示，比让人去翻 frpc 报错强。
#[tauri::command]
fn frp_problems(config: FrpConfig) -> Vec<String> {
    frp::problems(&config)
}

/// 给界面「看一眼生成的配置」用。
#[tauri::command]
fn frp_preview_toml(config: FrpConfig) -> String {
    frp::render(&config)
}

#[tauri::command]
fn frp_save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    config: FrpConfig,
) -> Result<(), String> {
    let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
    frp::save(&dir, &config).map_err(|err| err.to_string())?;
    frp::write_toml(&dir, &config).map_err(|err| err.to_string())?;

    let was_running = state.frpc.is_running();
    if let Ok(mut guard) = state.frp.lock() {
        *guard = config.clone();
    }

    // 正在跑就用新配置重启一次，否则用户改完还得自己去点重启
    if was_running {
        start_frpc(&app, state.inner())?;
        logging::emit(&app, "INFO", "frp 配置已保存，frpc 已按新配置重启");
    } else {
        logging::emit(&app, "INFO", "frp 配置已保存");
    }
    Ok(())
}

#[tauri::command]
fn frpc_start(app: AppHandle, state: State<'_, AppState>) -> Result<u32, String> {
    start_frpc(&app, state.inner())
}

#[tauri::command]
fn frpc_stop(app: AppHandle, state: State<'_, AppState>) {
    state.frpc.stop();
    logging::emit(&app, "INFO", "frpc 已停止");
}

#[tauri::command]
fn frpc_status(state: State<'_, AppState>) -> FrpcStatus {
    state.frpc.poll()
}

/// 校验 → 写 frpc.toml → 拉起进程。命令和开机自启共用这一条路。
fn start_frpc(app: &AppHandle, state: &AppState) -> Result<u32, String> {
    let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
    let config = state
        .frp
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    let issues = frp::problems(&config);
    if !issues.is_empty() {
        return Err(format!("配置还有问题：{}", issues.join("；")));
    }

    frp::write_toml(&dir, &config).map_err(|err| err.to_string())?;
    let exe = frpc::exe_path()?;
    state.frpc.start(app, &exe, &frp::toml_path(&dir))
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> AppConfig {
    state
        .config
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn save_config(
    app: AppHandle,
    state: State<'_, AppState>,
    mut config: AppConfig,
) -> Result<(), String> {
    if config.client_id.trim().is_empty() {
        return Err("clientId 不能为空".to_string());
    }

    // 前端可能没带上 instance_id。空的话沿用已有的，再不行就新生成，
    // 否则每次保存都会被服务端当成另一台机器，弹同名提示。
    if config.instance_id.trim().is_empty() {
        config.instance_id = state
            .config
            .lock()
            .map(|guard| guard.instance_id.clone())
            .unwrap_or_default();
    }
    if config.instance_id.trim().is_empty() {
        config.instance_id = crate::config::new_instance_id();
    }

    let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
    crate::config::save(&dir, &config).map_err(|err| err.to_string())?;

    if let Ok(mut guard) = state.config.lock() {
        *guard = config.clone();
    }

    apply_reporting(&app, &state, &config);

    logging::emit(
        &app,
        "INFO",
        format!("配置已保存 → {}", dir.join("config.json").display()),
    );
    Ok(())
}

#[tauri::command]
fn mqtt_status(state: State<'_, AppState>) -> StatusPayload {
    state.mqtt.status()
}

#[tauri::command]
fn mqtt_connect(
    app: AppHandle,
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<(), String> {
    // 连接用表单里的值，先落到内存；点「保存」才写文件。这样改完地址可以先试连。
    if let Ok(mut guard) = state.config.lock() {
        *guard = config.clone();
    }
    state.mqtt.connect(&app, &config)
}

#[tauri::command]
async fn register_now(
    app: AppHandle,
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<RegisterAck, String> {
    if config.client_id.trim().is_empty() {
        return Err("先填写客户端名称".to_string());
    }
    if config.password.trim().is_empty() {
        return Err("先填写访问密码（与服务端 ACCESS_PASSWORD 一致）".to_string());
    }
    if !config.mqtt.is_ready() {
        return Err("先填写 broker 地址".to_string());
    }

    let changed = {
        let guard = state
            .config
            .lock()
            .map_err(|_| "配置锁定失败".to_string())?;
        guard.client_id != config.client_id
            || guard.mqtt.host != config.mqtt.host
            || guard.mqtt.port != config.mqtt.port
            || guard.mqtt.transport != config.mqtt.transport
    };
    let needs_connect = changed || state.mqtt.status().status != Status::Connected;

    if let Ok(mut guard) = state.config.lock() {
        *guard = config.clone();
    }

    if needs_connect {
        state.mqtt.connect(&app, &config)?;
        wait_connected(&state.mqtt, Duration::from_secs(10)).await?;
    }

    let body = serde_json::json!({
        "client_id": config.client_id.trim(),
        "password": config.password,
        "instance_id": config.instance_id,
        "app_version": env!("CARGO_PKG_VERSION"),
    })
    .to_string();

    state
        .mqtt
        .publish(&app, config.register_topic.trim(), &body, 1, false)
        .await?;

    let ack = wait_ack(&state.mqtt, Duration::from_secs(15))
        .await
        .ok_or_else(|| "注册没有应答，检查 broker 地址和主题前缀".to_string())?;

    // 服务端下发的 IP 源顺手并进配置，客户端就不用再手填
    if ack.ok {
        let mut updated = config.clone();
        if crate::config::merge_ip_source(&mut updated, &ack.ip_source) {
            let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
            crate::config::save(&dir, &updated).map_err(|err| err.to_string())?;
            if let Ok(mut guard) = state.config.lock() {
                *guard = updated;
            }
        }
    }

    Ok(ack)
}

async fn wait_connected(mqtt: &MqttManager, timeout: Duration) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut last_error = String::new();
    loop {
        let status = mqtt.status();
        match status.status {
            Status::Connected => return Ok(()),
            Status::Error => last_error = status.detail,
            _ => {}
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(if last_error.is_empty() {
                "MQTT 连接超时".to_string()
            } else {
                format!("MQTT 连接失败：{last_error}")
            });
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn wait_ack(mqtt: &MqttManager, timeout: Duration) -> Option<RegisterAck> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if let Some(ack) = mqtt.take_registration() {
            return Some(ack);
        }
        if tokio::time::Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tauri::command]
fn mqtt_last_result(state: State<'_, AppState>) -> Option<ReportResult> {
    state.mqtt.last_result()
}

#[tauri::command]
fn mqtt_disconnect(app: AppHandle, state: State<'_, AppState>) {
    state.mqtt.disconnect(&app);
}

/// 只测连通性和账号，不改现有连接。用带后缀的临时 client id，避免踢掉正式连接。
#[tauri::command]
async fn mqtt_test(config: MqttConfig, client_id: String) -> Result<String, String> {
    if !config.is_ready() {
        return Err("先填写 broker 地址".to_string());
    }
    crate::mqtt::test_connection(&config, &client_id).await?;
    Ok("连接成功，broker 可达且账号验证通过".to_string())
}

#[tauri::command]
fn reporter_state(state: State<'_, AppState>) -> ReporterState {
    state.reporter.state()
}

#[tauri::command]
async fn reporter_start(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let mut cfg = state
        .config
        .lock()
        .map_err(|_| "配置锁定失败".to_string())?
        .clone();

    if cfg.report_topic().is_none() {
        return Err("先填写记录前缀（如 gw.office）".to_string());
    }

    if cfg.password.trim().is_empty() {
        return Err("先填写访问密码（与服务端 ACCESS_PASSWORD 一致）".to_string());
    }

    cfg.auto_report = true;

    let dir = app.path().app_config_dir().map_err(|err| err.to_string())?;
    crate::config::save(&dir, &cfg).map_err(|err| err.to_string())?;

    if let Ok(mut guard) = state.config.lock() {
        *guard = cfg.clone();
    }

    // 采集要上报，先把 MQTT 连接备好，省得注册在那边空转等重试
    if state.mqtt.status().status != Status::Connected {
        state.mqtt.connect(&app, &cfg)?;
        wait_connected(&state.mqtt, Duration::from_secs(10)).await?;
    }

    state.reporter.start(&app, &cfg, state.mqtt.clone(), dir);
    Ok(())
}

#[tauri::command]
fn reporter_stop(app: AppHandle, state: State<'_, AppState>) {
    let mut cfg = state
        .config
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    cfg.auto_report = false;

    if let Ok(dir) = app.path().app_config_dir() {
        let _ = crate::config::save(&dir, &cfg);
    }
    if let Ok(mut guard) = state.config.lock() {
        *guard = cfg;
    }

    state.reporter.stop(&app);
}

/// 只探测一次，不发布。给设置页的「立即采集」用。
#[tauri::command]
async fn probe_once(state: State<'_, AppState>) -> Result<Vec<ProbeResult>, String> {
    let sources = {
        let guard = state
            .config
            .lock()
            .map_err(|_| "配置锁定失败".to_string())?;
        guard
            .ip_sources
            .iter()
            .filter(|source| source.enabled && !source.url.trim().is_empty())
            .cloned()
            .collect::<Vec<_>>()
    };

    if sources.is_empty() {
        return Err("没有启用的 IP 源".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("ddns-agent/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| err.to_string())?;

    Ok(probe::probe_all(&client, &sources).await)
}

fn apply_reporting(app: &AppHandle, state: &AppState, cfg: &AppConfig) {
    let has_source = cfg
        .ip_sources
        .iter()
        .any(|source| source.enabled && !source.url.trim().is_empty());

    if cfg.auto_report && has_source {
        let base = app.path().app_config_dir().unwrap_or_default();
        state.reporter.start(app, cfg, state.mqtt.clone(), base);
    } else {
        state.reporter.stop(app);
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

// 托盘面板的三个动作：原来在原生菜单里，现在菜单是自绘的，走命令调。
#[tauri::command]
fn tray_show_main(app: AppHandle) {
    show_main(&app);
    tray_panel::hide(&app);
}

#[tauri::command]
fn tray_reconnect(app: AppHandle) {
    reconnect_mqtt(&app);
}

#[tauri::command]
fn tray_quit(app: AppHandle, state: State<'_, AppState>) {
    // 退出前把 frpc 一并带走，别留个孤儿占着隧道
    state.frpc.stop();
    app.exit(0);
}

#[tauri::command]
fn autostart_get() -> Result<bool, String> {
    autostart::is_enabled()
}

#[tauri::command]
fn autostart_set(enabled: bool) -> Result<(), String> {
    autostart::set_enabled(enabled)
}

fn reconnect_mqtt(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mqtt = state.mqtt.clone();
    let snapshot = state.config.lock().ok().map(|guard| guard.clone());
    drop(state);

    if let Some(cfg) = snapshot {
        let _ = mqtt.connect(app, &cfg);
    }
}

fn main() {
    // rumqttc 用的是 use-rustls-no-provider，进程级 provider 要自己装
    let _ = rustls::crypto::ring::default_provider().install_default();

    tauri::Builder::default()
        // 必须是第一个插件：第二次启动时它要在窗口和业务初始化之前就把新进程拦下，
        // 转去唤醒已经在跑的那个实例，否则会多出一套托盘图标和一条重复的 MQTT 连接
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            mqtt_status,
            mqtt_connect,
            mqtt_disconnect,
            mqtt_test,
            mqtt_last_result,
            register_now,
            reporter_state,
            reporter_start,
            reporter_stop,
            probe_once,
            autostart_get,
            autostart_set,
            tray_show_main,
            tray_reconnect,
            tray_quit,
            startup_notes,
            frp_get_config,
            frp_problems,
            frp_preview_toml,
            frp_save_config,
            frpc_start,
            frpc_stop,
            frpc_status,
            updater::update_check,
            updater::update_install,
            updater::app_info
        ])
        .setup(|app| {
            // 开机自启时不弹窗口，直接缩在托盘里
            let launch_hidden = std::env::args().any(|arg| arg == autostart::AUTOSTART_FLAG);

            let icon = app
                .default_window_icon()
                .cloned()
                .ok_or("bundle 配置里缺少窗口图标")?;

            // 不挂原生菜单：左键右键都弹自绘面板，菜单项挪到面板里
            TrayIconBuilder::with_id("main-tray")
                .icon(icon)
                .tooltip("DDNS Agent")
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button_state: MouseButtonState::Up,
                        rect,
                        ..
                    } = event
                    {
                        tray_panel::toggle(tray.app_handle(), &rect);
                    }
                })
                .build(app)?;

            // 面板窗口提前建好藏着：第一次点时再建，WebView 还在初始化就 show，会先丢焦点
            tray_panel::prewarm(app.handle());

            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let (cfg, mut notes) = crate::config::load(&dir);
            let (frp_cfg, frp_notes) = frp::load(&dir);
            notes.extend(frp_notes);

            let auto_connect = cfg.auto_connect && cfg.mqtt.is_ready();
            let auto_report = cfg.auto_report;
            let frp_auto_start = frp_cfg.auto_start;

            app.manage(AppState {
                config: Mutex::new(cfg.clone()),
                mqtt: MqttManager::default(),
                reporter: Reporter::default(),
                frp: Mutex::new(frp_cfg),
                frpc: FrpcRunner::default(),
                startup_notes: Mutex::new(notes.clone()),
            });

            logging::emit(app.handle(), "INFO", "应用启动");
            for note in &notes {
                logging::emit(app.handle(), "WARN", note);
            }
            logging::emit(
                app.handle(),
                "INFO",
                format!("配置文件：{}", dir.join("config.json").display()),
            );

            if auto_connect {
                let state = app.state::<AppState>();
                if let Err(err) = state.mqtt.connect(app.handle(), &cfg) {
                    logging::emit(app.handle(), "WARN", format!("自动连接失败：{err}"));
                }
            } else {
                logging::emit(app.handle(), "INFO", "未配置 broker，跳过自动连接");
            }

            if auto_report {
                let state = app.state::<AppState>();
                apply_reporting(app.handle(), &state, &cfg);
            }

            updater::spawn_auto_check(app.handle().clone());

            if frp_auto_start {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    // 缓一拍再拉：frpc 的输出直接进日志面板，比窗口早出来就没处看
                    std::thread::sleep(Duration::from_millis(1500));
                    let state = handle.state::<AppState>();
                    if let Err(err) = start_frpc(&handle, state.inner()) {
                        logging::emit(&handle, "WARN", format!("自动启动 frpc 失败：{err}"));
                    }
                });
            }

            // 配置里窗口默认不可见，正常启动到这里才显示；开机自启则留在托盘，
            // 省得开机时先闪一下
            if !launch_hidden {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // 关闭窗口不退出进程，收进托盘
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Tauri 应用启动失败");
}
