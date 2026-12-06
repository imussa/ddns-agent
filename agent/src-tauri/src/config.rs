use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 应用配置。字段用 camelCase 序列化，前端直接对应。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub client_id: String,
    pub auto_connect: bool,
    pub mqtt: MqttConfig,
    pub auto_report: bool,
    /// 上报主题前缀，最终主题 = {prefix}/{rr}
    pub topic_prefix: String,
    /// 注册主题，客户端发一条注册消息，服务端回送二级域名
    pub register_topic: String,
    pub register_ack_prefix: String,
    /// 服务端处理完上报后回执的主题前缀
    pub result_topic_prefix: String,
    /// 统一密码，注册和 HMAC 签名共用，与服务端 ACCESS_PASSWORD 一致
    pub password: String,
    /// 本机实例标识，用来区分「同一台机器重连」和「另一台机器重名」
    pub instance_id: String,
    pub check_interval_secs: u64,
    pub heartbeat_secs: u64,
    pub ip_sources: Vec<IpSource>,
    pub target: Target,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            client_id: "ddns-agent".into(),
            auto_connect: true,
            mqtt: MqttConfig::default(),
            auto_report: false,
            topic_prefix: "ddns/v1/up".into(),
            register_topic: "ddns/v1/register".into(),
            register_ack_prefix: "ddns/v1/register/ack".into(),
            result_topic_prefix: "ddns/v1/result".into(),
            password: String::new(),
            instance_id: new_instance_id(),
            check_interval_secs: 120,
            heartbeat_secs: 1800,
            ip_sources: vec![
                IpSource {
                    name: "icanhazip".into(),
                    url: "https://ipv4.icanhazip.com".into(),
                    enabled: false,
                },
                IpSource {
                    name: "ident.me".into(),
                    url: "https://v4.ident.me".into(),
                    enabled: false,
                },
            ],
            target: Target::default(),
        }
    }
}

impl AppConfig {
    /// 上报主题。服务端只认一个域名，所以主题里只有记录前缀。
    pub fn report_topic(&self) -> Option<String> {
        let rr = self.target.rr.trim();
        if rr.is_empty() {
            return None;
        }
        let prefix = trim_prefix(&self.topic_prefix, "ddns/v1/up");
        Some(format!("{prefix}/{rr}"))
    }

    pub fn register_ack_topic(&self) -> String {
        let prefix = trim_prefix(&self.register_ack_prefix, "ddns/v1/register/ack");
        format!("{prefix}/{}", self.client_id.trim())
    }

    pub fn result_topic(&self) -> String {
        let prefix = trim_prefix(&self.result_topic_prefix, "ddns/v1/result");
        format!("{prefix}/{}", self.client_id.trim())
    }
}

/// 把服务端下发的 IP 源插到列表最前面；已经有了就不动。返回是否有变化。
pub fn merge_ip_source(cfg: &mut AppConfig, url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    if cfg.ip_sources.iter().any(|source| source.url.trim() == url) {
        return false;
    }
    cfg.ip_sources.insert(
        0,
        IpSource {
            name: "服务端".into(),
            url: url.to_string(),
            enabled: true,
        },
    );
    true
}

fn trim_prefix(raw: &str, fallback: &str) -> String {
    let prefix = raw.trim().trim_end_matches('/');
    if prefix.is_empty() {
        fallback.to_string()
    } else {
        prefix.to_string()
    }
}

pub fn new_instance_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!("{millis:x}-{:x}", std::process::id())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IpSource {
    pub name: String,
    pub url: String,
    pub enabled: bool,
}

impl Default for IpSource {
    fn default() -> Self {
        Self {
            name: String::new(),
            url: String::new(),
            enabled: true,
        }
    }
}

/// 客户端只填记录前缀，二级域名由服务端注册时下发。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Target {
    pub rr: String,
}

impl Default for Target {
    fn default() -> Self {
        Self { rr: String::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MqttConfig {
    pub host: String,
    pub port: u16,
    /// tcp | tls | ws | wss
    pub transport: String,
    /// 仅 ws / wss 使用
    pub path: String,
    pub username: String,
    pub password: String,
    pub keep_alive_secs: u64,
    pub clean_session: bool,
}

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 1883,
            transport: "tcp".into(),
            path: "/mqtt".into(),
            username: String::new(),
            password: String::new(),
            keep_alive_secs: 60,
            clean_session: true,
        }
    }
}

impl MqttConfig {
    pub fn is_ready(&self) -> bool {
        !self.host.trim().is_empty() && self.port > 0
    }
}

fn config_path(base: &Path) -> PathBuf {
    base.join("config.json")
}

fn backup_path(base: &Path) -> PathBuf {
    base.join("config.json.bak")
}

fn broken_path(base: &Path) -> PathBuf {
    base.join("config.json.bad")
}

/// 保存串行化：后台上报任务和界面命令都会写配置，同时写同一个临时文件会互相踩。
static SAVE_LOCK: Mutex<()> = Mutex::new(());

enum LoadError {
    /// 文件不存在，通常是第一次启动
    Missing,
    Broken(String),
}

fn read_config(path: &Path) -> Result<AppConfig, LoadError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(LoadError::Missing),
        Err(err) => return Err(LoadError::Broken(err.to_string())),
    };
    // 别的工具写出来的文件可能带 BOM，serde_json 不认
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).map_err(|err| LoadError::Broken(err.to_string()))
}

/// 加载配置。第二个返回值是需要在界面上告诉用户的事
/// （配置损坏、从备份恢复之类），正常情况下为空。
pub fn load(base: &Path) -> (AppConfig, Vec<String>) {
    let mut notes = Vec::new();
    let path = config_path(base);

    let mut cfg = match read_config(&path) {
        Ok(cfg) => cfg,
        Err(LoadError::Missing) => AppConfig::default(),
        Err(LoadError::Broken(err)) => {
            // 坏文件挪走而不是直接覆盖：用户还能拿去排查，也免得下次启动再撞一次
            let broken = broken_path(base);
            let _ = fs::remove_file(&broken);
            if fs::rename(&path, &broken).is_ok() {
                notes.push(format!(
                    "配置文件无法解析（{err}），已改名为 {}",
                    broken.display()
                ));
            } else {
                notes.push(format!("配置文件无法解析（{err}），已跳过"));
            }

            match read_config(&backup_path(base)) {
                Ok(cfg) => {
                    notes.push("已从上次的备份恢复配置".to_string());
                    cfg
                }
                Err(_) => {
                    notes.push("备份也不可用，已回到默认配置".to_string());
                    AppConfig::default()
                }
            }
        }
    };

    // instance_id 要跨重启稳定，否则每次启动都会把自己当成「另一台机器」
    if cfg.instance_id.trim().is_empty() {
        cfg.instance_id = new_instance_id();
        let _ = save(base, &cfg);
    } else if !notes.is_empty() {
        // 刚从备份或默认值爬起来，立刻把正式文件重建回去
        let _ = save(base, &cfg);
    }

    (cfg, notes)
}

pub fn save(base: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    fs::create_dir_all(base)?;
    let text = serde_json::to_string_pretty(cfg)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

    let path = config_path(base);
    let tmp = base.join("config.json.tmp");

    let _guard = SAVE_LOCK.lock().unwrap_or_else(|err| err.into_inner());

    // 先整份写进临时文件：这一步出问题，正式文件还是上一份好的
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }

    // 上一份留作备份，手工改坏或别处写入中断时还能捞回来
    if path.exists() {
        let _ = fs::copy(&path, backup_path(base));
    }

    // 同目录 rename 是原子替换：读到的一定是完整的旧内容或新内容，
    // 不会是「写了一半」的空文件
    rename_with_retry(&tmp, &path)
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = std::io::Error::other("重命名未执行");
    for attempt in 0..5u64 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) => {
                last = err;
                // Windows 上杀毒和索引服务会短暂占用刚写好的文件
                std::thread::sleep(Duration::from_millis(20 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(from);
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 合并服务端下发的源() {
        let mut cfg = AppConfig::default();
        let url = "https://ddns.cloud.imussa.cn/ip";

        assert!(merge_ip_source(&mut cfg, url));
        assert_eq!(cfg.ip_sources[0].url, url);
        assert!(cfg.ip_sources[0].enabled);
        assert_eq!(cfg.ip_sources.len(), 3);

        // 已经有了就不再插
        assert!(!merge_ip_source(&mut cfg, url));
        assert_eq!(cfg.ip_sources.len(), 3);

        // 空值忽略
        assert!(!merge_ip_source(&mut cfg, "   "));
    }

    #[test]
    fn 默认不启用国外源() {
        let cfg = AppConfig::default();
        assert!(cfg.ip_sources.iter().all(|source| !source.enabled));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ddns-cfg-{tag}-{}", new_instance_id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 保存后能原样读回来() {
        let dir = temp_dir("roundtrip");
        let cfg = AppConfig {
            client_id: "office-gw".into(),
            target: Target {
                rr: "gw.office".into(),
            },
            ..AppConfig::default()
        };
        save(&dir, &cfg).unwrap();

        let (loaded, notes) = load(&dir);
        assert_eq!(loaded.client_id, "office-gw");
        assert_eq!(loaded.target.rr, "gw.office");
        assert!(notes.is_empty());
        // 临时文件不该留在目录里
        assert!(!dir.join("config.json.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn 配置损坏时从备份恢复并留下现场() {
        let dir = temp_dir("broken");
        let first = AppConfig {
            client_id: "first".into(),
            ..AppConfig::default()
        };
        save(&dir, &first).unwrap();
        // 第二次保存才会把上一份留成 .bak
        let second = AppConfig {
            client_id: "second".into(),
            ..AppConfig::default()
        };
        save(&dir, &second).unwrap();

        fs::write(dir.join("config.json"), "{ 这不是 json").unwrap();

        let (loaded, notes) = load(&dir);
        assert_eq!(loaded.client_id, "first");
        assert!(notes.iter().any(|note| note.contains("备份")));
        assert!(dir.join("config.json.bad").exists());

        // 正式文件已重建，再启动一次不会再走到损坏分支
        let (again, notes) = load(&dir);
        assert_eq!(again.client_id, "first");
        assert!(notes.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
