use std::sync::{Arc, Mutex};
use std::time::Duration;

use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, Transport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::config::{AppConfig, MqttConfig};
use crate::logging;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Disconnected,
    Connecting,
    Connected,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusPayload {
    pub status: Status,
    pub detail: String,
}

impl Default for StatusPayload {
    fn default() -> Self {
        Self {
            status: Status::Disconnected,
            detail: String::new(),
        }
    }
}

/// 服务端注册应答。服务端发的是 snake_case，前端要 camelCase。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct RegisterAck {
    pub ok: bool,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub warning: String,
    #[serde(default)]
    pub detail: String,
    /// 上次上报结果，客户端一打开就能看到
    #[serde(default)]
    pub last: Option<LastResult>,
    /// 服务端自己的 /ip 地址，注册时下发，客户端拿来当 IP 源
    #[serde(default)]
    pub ip_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct LastResult {
    pub ok: bool,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub ip: Option<String>,
    /// 秒级时间戳
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub detail: String,
}

/// 服务端处理完一条上报后回执的内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct ReportResult {
    pub ok: bool,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub rr: Option<String>,
    #[serde(default)]
    pub fqdn: Option<String>,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub detail: String,
    /// 秒级时间戳
    #[serde(default)]
    pub at: u64,
}

#[derive(Default)]
struct Inner {
    status: Option<StatusPayload>,
    client: Option<AsyncClient>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    registration: Option<RegisterAck>,
    last_result: Option<ReportResult>,
}

#[derive(Default, Clone)]
pub struct MqttManager {
    inner: Arc<Mutex<Inner>>,
}

impl MqttManager {
    pub fn status(&self) -> StatusPayload {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.status.clone())
            .unwrap_or_default()
    }

    /// 取走注册应答。取走后清空，避免下一次注册读到旧结果。
    pub fn take_registration(&self) -> Option<RegisterAck> {
        self.inner
            .lock()
            .ok()
            .and_then(|mut guard| guard.registration.take())
    }

    pub fn last_result(&self) -> Option<ReportResult> {
        self.inner
            .lock()
            .ok()
            .and_then(|guard| guard.last_result.clone())
    }

    pub fn connect(&self, app: &AppHandle, cfg: &AppConfig) -> Result<(), String> {
        self.disconnect_quiet();

        if !cfg.mqtt.is_ready() {
            let msg = "未配置 broker 地址".to_string();
            set_status(&self.inner, app, Status::Error, msg.clone());
            return Err(msg);
        }

        let options = build_options(&cfg.mqtt, cfg.client_id.trim())?;
        let (client, mut eventloop) = AsyncClient::new(options, 64);
        let ack_topic = cfg.register_ack_topic();
        let result_topic = cfg.result_topic();

        {
            let mut inner = self
                .inner
                .lock()
                .map_err(|_| "内部状态锁定失败".to_string())?;
            inner.client = Some(client.clone());
            inner.registration = None;
        }

        set_status(
            &self.inner,
            app,
            Status::Connecting,
            format!("{}:{}", cfg.mqtt.host.trim(), cfg.mqtt.port),
        );
        logging::emit(
            app,
            "INFO",
            format!(
                "MQTT 连接中 → {}:{}（{}）",
                cfg.mqtt.host.trim(),
                cfg.mqtt.port,
                cfg.mqtt.transport
            ),
        );

        let inner = self.inner.clone();
        let handle = app.clone();
        let task = tauri::async_runtime::spawn(async move {
            loop {
                match eventloop.poll().await {
                    Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                        set_status(&inner, &handle, Status::Connected, "已连接");
                        logging::emit(&handle, "INFO", "MQTT 已连接");
                        // clean session 下每次连上都要重新订阅
                        let _ = client.subscribe(ack_topic.clone(), QoS::AtLeastOnce).await;
                        let _ = client
                            .subscribe(result_topic.clone(), QoS::AtLeastOnce)
                            .await;
                    }
                    Ok(Event::Incoming(Incoming::Publish(publish))) => {
                        handle_publish(&inner, &handle, publish, &ack_topic, &result_topic);
                    }
                    Ok(Event::Incoming(Incoming::Disconnect)) => {
                        set_status(&inner, &handle, Status::Disconnected, "服务端已断开");
                        logging::emit(&handle, "WARN", "MQTT 服务端断开了连接");
                    }
                    Ok(_) => {}
                    Err(err) => {
                        let detail = err.to_string();
                        set_status(&inner, &handle, Status::Error, detail.clone());
                        logging::emit(&handle, "WARN", format!("MQTT 连接异常：{detail}"));
                        // 交给 rumqttc 自己重连，这里只控制重试节奏
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
        });

        if let Ok(mut inner) = self.inner.lock() {
            inner.task = Some(task);
        }
        Ok(())
    }

    pub fn disconnect(&self, app: &AppHandle) {
        if self.disconnect_quiet() {
            set_status(&self.inner, app, Status::Disconnected, "已断开");
            logging::emit(app, "INFO", "MQTT 已断开");
        }
    }

    fn disconnect_quiet(&self) -> bool {
        let (task, client) = match self.inner.lock() {
            Ok(mut inner) => {
                inner.registration = None;
                (inner.task.take(), inner.client.take())
            }
            Err(_) => (None, None),
        };
        let had = task.is_some() || client.is_some();
        if let Some(task) = task {
            task.abort();
        }
        drop(client);
        had
    }

    pub async fn publish(
        &self,
        app: &AppHandle,
        topic: &str,
        payload: &str,
        qos: u8,
        retain: bool,
    ) -> Result<(), String> {
        let client = {
            let inner = self
                .inner
                .lock()
                .map_err(|_| "内部状态锁定失败".to_string())?;
            inner.client.clone()
        };
        let client = client.ok_or_else(|| "MQTT 未连接".to_string())?;

        let topic = topic.trim();
        if topic.is_empty() {
            return Err("主题不能为空".to_string());
        }
        if topic.contains(['#', '+']) {
            return Err("发布主题不能包含通配符".to_string());
        }

        let qos = match qos {
            0 => QoS::AtMostOnce,
            2 => QoS::ExactlyOnce,
            _ => QoS::AtLeastOnce,
        };

        client
            .publish(topic, qos, retain, payload.as_bytes().to_vec())
            .await
            .map_err(|err| err.to_string())?;

        logging::emit(
            app,
            "INFO",
            format!("已发布 → {topic}（{} 字节）", payload.len()),
        );
        Ok(())
    }
}

fn handle_publish(
    inner: &Arc<Mutex<Inner>>,
    app: &AppHandle,
    publish: rumqttc::Publish,
    ack_topic: &str,
    result_topic: &str,
) {
    if publish.topic == ack_topic {
        match serde_json::from_slice::<RegisterAck>(&publish.payload) {
            Ok(ack) => {
                if let Ok(mut guard) = inner.lock() {
                    guard.registration = Some(ack.clone());
                }
                let _ = app.emit("mqtt://register", ack);
            }
            Err(err) => logging::emit(app, "WARN", format!("注册应答解析失败：{err}")),
        }
    } else if publish.topic == result_topic {
        match serde_json::from_slice::<ReportResult>(&publish.payload) {
            Ok(result) => {
                if let Ok(mut guard) = inner.lock() {
                    guard.last_result = Some(result.clone());
                }
                let _ = app.emit("mqtt://result", result);
            }
            Err(err) => logging::emit(app, "WARN", format!("回执解析失败：{err}")),
        }
    }
}

fn set_status(
    inner: &Arc<Mutex<Inner>>,
    app: &AppHandle,
    status: Status,
    detail: impl Into<String>,
) {
    let payload = StatusPayload {
        status,
        detail: detail.into(),
    };
    if let Ok(mut guard) = inner.lock() {
        guard.status = Some(payload.clone());
    }
    let _ = app.emit("mqtt://status", payload);
}

/// 用一份配置做一次性连通性测试：连上就断开，不碰正在跑的连接。
pub async fn test_connection(cfg: &MqttConfig, client_id: &str) -> Result<(), String> {
    // 加后缀，避免和正式连接抢同一个 client id 把它踢下线
    let probe_id = format!("{}-probe", client_id.trim());
    let options = build_options(cfg, &probe_id)?;
    let (client, mut eventloop) = AsyncClient::new(options, 8);

    let outcome = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => return Ok(()),
                Ok(_) => {}
                Err(err) => return Err(describe_connection_error(&err)),
            }
        }
    })
    .await;

    let _ = client.disconnect().await;

    match outcome {
        Ok(result) => result,
        Err(_) => Err("连接超时（10 秒内没收到 broker 响应）".to_string()),
    }
}

fn describe_connection_error(err: &rumqttc::ConnectionError) -> String {
    use rumqttc::{ConnectReturnCode, ConnectionError};

    match err {
        ConnectionError::Io(io) => format!("网络错误：{io}"),
        ConnectionError::Tls(tls) => format!("TLS 握手失败：{tls}"),
        ConnectionError::ConnectionRefused(code) => match code {
            ConnectReturnCode::BadUserNamePassword => "用户名或密码错误".to_string(),
            ConnectReturnCode::NotAuthorized => "broker 拒绝授权，检查账号 ACL".to_string(),
            ConnectReturnCode::BadClientId => "Client ID 被 broker 拒绝".to_string(),
            ConnectReturnCode::ServiceUnavailable => "broker 暂不可用".to_string(),
            other => format!("broker 拒绝连接：{other:?}"),
        },
        other => other.to_string(),
    }
}

fn build_options(cfg: &MqttConfig, client_id: &str) -> Result<MqttOptions, String> {
    let host = normalize_host(&cfg.host);
    if host.is_empty() {
        return Err("未配置 broker 地址".to_string());
    }

    let kind = cfg.transport.as_str();

    // WS / WSS 要求 broker_addr 是完整 URL，端口和路径都在里面
    let addr = match kind {
        "ws" | "wss" => {
            let scheme = if kind == "wss" { "wss" } else { "ws" };
            format!(
                "{scheme}://{host}:{}{}",
                cfg.port,
                normalize_path(&cfg.path)
            )
        }
        _ => host.clone(),
    };

    let mut opts = MqttOptions::new(client_id, addr, cfg.port);
    opts.set_keep_alive(Duration::from_secs(cfg.keep_alive_secs.clamp(5, 3600)));
    opts.set_clean_session(cfg.clean_session);
    if !cfg.username.is_empty() {
        opts.set_credentials(cfg.username.as_str(), cfg.password.as_str());
    }

    let transport = match kind {
        "tcp" => Transport::Tcp,
        "tls" => Transport::tls_with_default_config(),
        "ws" => Transport::Ws,
        "wss" => Transport::wss_with_default_config(),
        other => return Err(format!("不支持的传输方式：{other}")),
    };
    opts.set_transport(transport);

    Ok(opts)
}

/// 允许用户把 scheme 一起粘进来
fn normalize_host(raw: &str) -> String {
    let host = raw.trim();
    let stripped = ["mqtts://", "mqtt://", "wss://", "ws://", "tcp://"]
        .iter()
        .find_map(|prefix| host.strip_prefix(prefix))
        .unwrap_or(host);
    stripped.trim_end_matches('/').to_string()
}

fn normalize_path(raw: &str) -> String {
    let path = raw.trim();
    if path.is_empty() {
        "/mqtt".to_string()
    } else if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

#[cfg(test)]
mod tests {
    use super::RegisterAck;

    #[test]
    fn 注册应答能解析() {
        let json = r#"{
            "v": 1, "ok": true, "client_id": "c1", "domain": "imussa.cn",
            "warning": "", "detail": "注册成功", "last": null,
            "ip_source": "https://ddns.cloud.imussa.cn/ip"
        }"#;
        let ack: RegisterAck = serde_json::from_str(json).unwrap();
        assert!(ack.ok);
        assert_eq!(ack.domain, "imussa.cn");
        assert_eq!(ack.ip_source, "https://ddns.cloud.imussa.cn/ip");
        assert!(ack.last.is_none());
    }

    #[test]
    fn 没有_ip_source_也能解析() {
        let json = r#"{"v": 1, "ok": true, "client_id": "c1", "domain": "imussa.cn"}"#;
        let ack: RegisterAck = serde_json::from_str(json).unwrap();
        assert_eq!(ack.ip_source, "");
    }
}
