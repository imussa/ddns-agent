use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::config::{merge_ip_source, AppConfig, IpSource};
use crate::logging;
use crate::mqtt::{MqttManager, RegisterAck};
use crate::probe::{self, ProbeResult};
use crate::signing;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReporterState {
    pub running: bool,
    /// 是否已向服务端注册成功
    pub registered: bool,
    /// 服务端注册时下发的二级域名，客户端不再自己填
    pub server_domain: Option<String>,
    /// 同名客户端占用的提示
    pub warning: Option<String>,
    pub last_ip: Option<String>,
    pub last_source: Option<String>,
    /// 毫秒时间戳
    pub last_report_at: Option<u64>,
    pub next_check_at: Option<u64>,
    pub seq: u64,
    pub error: Option<String>,
    pub probes: Vec<ProbeResult>,
}

impl Default for ReporterState {
    fn default() -> Self {
        Self {
            running: false,
            registered: false,
            server_domain: None,
            warning: None,
            last_ip: None,
            last_source: None,
            last_report_at: None,
            next_check_at: None,
            seq: 0,
            error: None,
            probes: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Persisted {
    last_ip: Option<String>,
    seq: u64,
}

#[derive(Debug, Clone)]
struct Plan {
    topic: String,
    register_topic: String,
    rr: String,
    client_id: String,
    password: String,
    instance_id: String,
    check_secs: u64,
    heartbeat_secs: u64,
}

#[derive(Default)]
pub struct Reporter {
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    inner: Arc<Mutex<ReporterState>>,
}

impl Reporter {
    pub fn state(&self) -> ReporterState {
        lock(&self.inner).clone()
    }

    pub fn stop(&self, app: &AppHandle) {
        let task = self.task.lock().ok().and_then(|mut guard| guard.take());
        if let Some(task) = task {
            task.abort();
        }

        {
            let mut guard = lock(&self.inner);
            guard.running = false;
            guard.next_check_at = None;
            guard.probes.clear();
        }
        emit_state(&self.inner, app);
    }

    pub fn start(&self, app: &AppHandle, cfg: &AppConfig, mqtt: MqttManager, base: PathBuf) {
        self.stop(app);

        let topic = match cfg.report_topic() {
            Some(topic) => topic,
            None => {
                {
                    let mut guard = lock(&self.inner);
                    guard.error = Some("记录前缀未配置".to_string());
                }
                emit_state(&self.inner, app);
                logging::emit(app, "WARN", "记录前缀未配置，采集未启动");
                return;
            }
        };

        if cfg.password.trim().is_empty() {
            {
                let mut guard = lock(&self.inner);
                guard.error = Some("访问密码未配置".to_string());
            }
            emit_state(&self.inner, app);
            logging::emit(app, "WARN", "访问密码未配置，无法注册，采集未启动");
            return;
        }

        let persisted = load_state(&base);
        {
            let mut guard = lock(&self.inner);
            guard.running = true;
            // 注册状态保留到新一轮注册成功为止，避免界面上闪一下「未注册」
            guard.seq = persisted.seq;
            guard.last_ip = persisted.last_ip;
            guard.error = None;
            guard.next_check_at = Some(unix_now() + cfg.check_interval_secs.clamp(5, 3600) * 1000);
        }
        emit_state(&self.inner, app);

        let plan = Plan {
            topic: topic.clone(),
            register_topic: cfg.register_topic.clone(),
            rr: cfg.target.rr.trim().to_string(),
            client_id: cfg.client_id.trim().to_string(),
            password: cfg.password.clone(),
            instance_id: cfg.instance_id.clone(),
            check_secs: cfg.check_interval_secs.clamp(5, 3600),
            heartbeat_secs: cfg.heartbeat_secs.clamp(30, 86_400),
        };

        logging::emit(
            app,
            "INFO",
            format!(
                "采集已启动：间隔 {}s，心跳 {}s，主题 {}",
                plan.check_secs, plan.heartbeat_secs, topic
            ),
        );

        let inner = self.inner.clone();
        let handle = app.clone();
        let cfg = cfg.clone();
        let task = tauri::async_runtime::spawn(async move {
            run_loop(inner, handle, mqtt, plan, cfg, base).await;
        });

        if let Ok(mut guard) = self.task.lock() {
            *guard = Some(task);
        }
    }
}

async fn run_loop(
    inner: Arc<Mutex<ReporterState>>,
    app: AppHandle,
    mqtt: MqttManager,
    plan: Plan,
    mut cfg: AppConfig,
    base: PathBuf,
) {
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("ddns-agent/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            let message = format!("HTTP 客户端初始化失败：{err}");
            {
                let mut guard = lock(&inner);
                guard.error = Some(message.clone());
            }
            logging::emit(&app, "ERROR", message);
            emit_state(&inner, &app);
            return;
        }
    };

    // 先注册：拿二级域名，顺带收下服务端下发的 IP 源
    let ack = match ensure_registered(&inner, &app, &mqtt, &plan).await {
        Some(ack) => ack,
        None => {
            {
                let mut guard = lock(&inner);
                guard.running = false;
            }
            emit_state(&inner, &app);
            return;
        }
    };
    let domain = ack.domain.clone();

    if merge_ip_source(&mut cfg, &ack.ip_source) {
        save_and_sync(&app, &cfg);
        logging::emit(
            &app,
            "INFO",
            format!("已加入服务端 IP 源 {}", ack.ip_source),
        );
    }

    let sources: Vec<IpSource> = cfg
        .ip_sources
        .iter()
        .filter(|source| source.enabled && !source.url.trim().is_empty())
        .cloned()
        .collect();

    if sources.is_empty() {
        let message = "没有可用的 IP 源：服务端没下发，本地也没启用".to_string();
        {
            let mut guard = lock(&inner);
            guard.running = false;
            guard.error = Some(message.clone());
        }
        logging::emit(&app, "WARN", message);
        emit_state(&inner, &app);
        return;
    }

    logging::emit(&app, "INFO", format!("使用 {} 个 IP 源", sources.len()));
    emit_state(&inner, &app);

    let mut ticker = tokio::time::interval(Duration::from_secs(plan.check_secs));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_beat: u64 = 0;
    let mut last_failure: String = String::new();

    loop {
        ticker.tick().await;

        let probes = probe::probe_all(&client, &sources).await;

        // 失败源只在「失败的组合变了」时告警，否则每轮都刷一遍
        let mut signature = String::new();
        for item in probes.iter().filter(|item| !item.ok) {
            signature.push_str(&item.name);
            signature.push(':');
            signature.push_str(item.error.as_deref().unwrap_or(""));
            signature.push('|');
        }
        if signature != last_failure {
            for item in probes.iter().filter(|item| !item.ok) {
                logging::emit(
                    &app,
                    "WARN",
                    format!(
                        "IP 源 {} 失败：{}",
                        item.name,
                        item.error.as_deref().unwrap_or("未知错误")
                    ),
                );
            }
            last_failure = signature;
        }

        let outcome = decide(&probes, sources.len());

        {
            let mut guard = lock(&inner);
            guard.probes = probes;
            guard.next_check_at = Some(unix_now() + plan.check_secs * 1000);
        }

        match outcome {
            Err(message) => {
                {
                    let mut guard = lock(&inner);
                    guard.error = Some(message.clone());
                }
                logging::emit(&app, "WARN", message);
            }
            Ok((ip, source_name)) => {
                let now = unix_now();
                let (previous_ip, seq, running) = {
                    let guard = lock(&inner);
                    (guard.last_ip.clone(), guard.seq, guard.running)
                };

                if !running {
                    return;
                }

                let changed = previous_ip.as_deref() != Some(ip.as_str());
                let beat_due =
                    !changed && now.saturating_sub(last_beat) >= plan.heartbeat_secs * 1000;

                if changed || beat_due {
                    let body = build_payload(&plan, &domain, &ip, &source_name, seq + 1, !changed);
                    match mqtt.publish(&app, &plan.topic, &body, 1, false).await {
                        Ok(()) => {
                            last_beat = now;
                            {
                                let mut guard = lock(&inner);
                                guard.last_ip = Some(ip.clone());
                                guard.last_source = Some(source_name.clone());
                                guard.last_report_at = Some(now);
                                guard.seq = seq + 1;
                                guard.error = None;
                            }
                            save_state(&base, &ip, seq + 1);
                            logging::emit(
                                &app,
                                "INFO",
                                format!(
                                    "{} {}（{}）→ {}",
                                    if changed { "上报" } else { "心跳" },
                                    ip,
                                    source_name,
                                    plan.topic
                                ),
                            );
                        }
                        Err(err) => {
                            // 发布失败就不推进 last_ip，下一轮会重试
                            let message = format!("上报失败：{err}");
                            logging::emit(&app, "WARN", message.clone());
                            {
                                let mut guard = lock(&inner);
                                guard.error = Some(message);
                            }
                        }
                    }
                }
            }
        }

        emit_state(&inner, &app);
    }
}

/// 注册到服务端，拿到它声明的二级域名。连不上或没应答就等一会儿重试；
/// 服务端明确拒绝（比如密码错）则直接失败，重试没有意义。
async fn ensure_registered(
    inner: &Arc<Mutex<ReporterState>>,
    app: &AppHandle,
    mqtt: &MqttManager,
    plan: &Plan,
) -> Option<RegisterAck> {
    loop {
        if !lock(inner).running {
            return None;
        }

        let body = serde_json::json!({
            "client_id": plan.client_id,
            "password": plan.password,
            "instance_id": plan.instance_id,
            "app_version": env!("CARGO_PKG_VERSION"),
        })
        .to_string();

        if let Err(err) = mqtt
            .publish(app, &plan.register_topic, &body, 1, false)
            .await
        {
            logging::emit(app, "WARN", format!("注册发送失败：{err}，3 秒后重试"));
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }

        match wait_ack(mqtt, Duration::from_secs(15)).await {
            None => {
                logging::emit(app, "WARN", "注册没有应答，3 秒后重试");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            Some(ack) => {
                if accept_ack(inner, app, &ack) {
                    return Some(ack);
                }
                return None;
            }
        }
    }
}

fn accept_ack(inner: &Arc<Mutex<ReporterState>>, app: &AppHandle, ack: &RegisterAck) -> bool {
    if !ack.ok {
        let message = format!("注册被拒绝：{}", ack.detail);
        {
            let mut guard = lock(inner);
            guard.error = Some(message.clone());
        }
        logging::emit(app, "ERROR", message);
        return false;
    }

    if ack.domain.trim().is_empty() {
        let message = "注册应答里没有二级域名".to_string();
        {
            let mut guard = lock(inner);
            guard.error = Some(message.clone());
        }
        logging::emit(app, "ERROR", message);
        return false;
    }

    {
        let mut guard = lock(inner);
        guard.registered = true;
        guard.server_domain = Some(ack.domain.clone());
        guard.warning = if ack.warning.is_empty() {
            None
        } else {
            Some(ack.warning.clone())
        };
        guard.error = None;
    }

    if !ack.warning.is_empty() {
        logging::emit(app, "WARN", ack.warning.clone());
    }

    if let Some(last) = &ack.last {
        logging::emit(
            app,
            if last.ok { "INFO" } else { "WARN" },
            format!("上次上报：{} {}", last.action, last.detail),
        );
    }

    logging::emit(app, "INFO", format!("注册成功，服务端域名 {}", ack.domain));
    true
}

/// 注册后配置可能变了（多出服务端下发的 IP 源），落盘并同步到内存里的 AppState。
fn save_and_sync(app: &AppHandle, cfg: &AppConfig) {
    if let Ok(dir) = app.path().app_config_dir() {
        if let Err(err) = crate::config::save(&dir, cfg) {
            logging::emit(app, "WARN", format!("保存配置失败：{err}"));
        }
    }
    if let Some(state) = app.try_state::<crate::AppState>() {
        if let Ok(mut guard) = state.config.lock() {
            *guard = cfg.clone();
        }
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

/// 至少两个源交叉校验；一致才认。只有一个源启用时退化为单源。
fn decide(probes: &[ProbeResult], source_count: usize) -> Result<(String, String), String> {
    let ok: Vec<&ProbeResult> = probes.iter().filter(|probe| probe.ok).collect();
    let required = source_count.min(2);

    if ok.len() < required {
        return Err(format!(
            "可用 IP 源不足（{} / 需要 {}）",
            ok.len(),
            required
        ));
    }

    let mut distinct: HashSet<String> = HashSet::new();
    for item in &ok {
        if let Some(ip) = &item.ip {
            distinct.insert(ip.clone());
        }
    }

    if distinct.len() > 1 {
        let mut list: Vec<String> = distinct.into_iter().collect();
        list.sort();
        return Err(format!("多个源返回不一致：{}", list.join(" / ")));
    }

    let chosen = ok[0];
    match &chosen.ip {
        Some(ip) => Ok((ip.clone(), chosen.name.clone())),
        None => Err("没有可用的公网 IPv4".to_string()),
    }
}

fn build_payload(
    plan: &Plan,
    domain: &str,
    ip: &str,
    source: &str,
    seq: u64,
    heartbeat: bool,
) -> String {
    let version: u32 = 1;
    let observed_at = unix_now() / 1000;
    let message = signing::canonical(
        version,
        &plan.client_id,
        domain,
        &plan.rr,
        ip,
        observed_at,
        seq,
    );
    let sig = signing::sign(&plan.password, &message);

    serde_json::json!({
        "v": version,
        "client_id": plan.client_id,
        "ip": ip,
        "src": source,
        "observed_at": observed_at,
        "seq": seq,
        "heartbeat": heartbeat,
        "app_version": env!("CARGO_PKG_VERSION"),
        "sig": sig,
    })
    .to_string()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn lock(inner: &Arc<Mutex<ReporterState>>) -> MutexGuard<'_, ReporterState> {
    inner.lock().unwrap_or_else(|err| err.into_inner())
}

fn emit_state(inner: &Arc<Mutex<ReporterState>>, app: &AppHandle) {
    let snapshot = lock(inner).clone();
    let _ = app.emit("reporter://state", snapshot);
}

fn load_state(base: &Path) -> Persisted {
    fs::read_to_string(base.join("state.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_state(base: &Path, ip: &str, seq: u64) {
    let data = Persisted {
        last_ip: Some(ip.to_string()),
        seq,
    };
    if let Ok(text) = serde_json::to_string_pretty(&data) {
        let _ = fs::write(base.join("state.json"), text);
    }
}
