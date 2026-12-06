//! frp 隧道配置：存成 frp.json，再渲染成 frpc 读的 frpc.toml。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// frp 这块的配置。跟 DDNS 的 config.json 分开：隧道和上报是两件事，
/// 混在一起以后哪块出问题都难定位。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FrpConfig {
    /// 应用启动时自动拉起 frpc
    pub auto_start: bool,
    pub server: FrpServer,
    pub tunnels: Vec<Tunnel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FrpServer {
    pub addr: String,
    pub port: u16,
    /// tcp | kcp | quic | websocket
    pub protocol: String,
    pub token: String,
    pub tls: bool,
}

impl Default for FrpServer {
    fn default() -> Self {
        Self {
            addr: String::new(),
            port: 7000,
            protocol: "tcp".into(),
            token: String::new(),
            tls: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tunnel {
    /// 隧道名，frps 用它区分，必须唯一
    pub name: String,
    /// tcp | udp | http | https
    pub kind: String,
    pub local_ip: String,
    pub local_port: u16,
    /// tcp / udp 用：frps 上对外开的端口
    pub remote_port: u16,
    /// http / https 用：访问用的域名
    pub custom_domains: Vec<String>,
    pub enabled: bool,
}

impl Default for Tunnel {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: "tcp".into(),
            local_ip: "127.0.0.1".into(),
            local_port: 0,
            remote_port: 0,
            custom_domains: Vec::new(),
            enabled: true,
        }
    }
}

pub fn config_path(base: &Path) -> PathBuf {
    base.join("frp.json")
}

pub fn toml_path(base: &Path) -> PathBuf {
    base.join("frpc.toml")
}

/// 读 frp.json。文件坏了就挪成 frp.json.bad 并回到默认值，第二个返回值是
/// 要告诉用户的话。
pub fn load(base: &Path) -> (FrpConfig, Vec<String>) {
    let path = config_path(base);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) => return (FrpConfig::default(), Vec::new()),
    };

    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match serde_json::from_str(text) {
        Ok(cfg) => (cfg, Vec::new()),
        Err(err) => {
            let broken = base.join("frp.json.bad");
            let _ = fs::remove_file(&broken);
            let _ = fs::rename(&path, &broken);
            (
                FrpConfig::default(),
                vec![format!(
                    "frp 配置无法解析（{err}），已改名为 {} 并回到默认值",
                    broken.display()
                )],
            )
        }
    }
}

pub fn save(base: &Path, cfg: &FrpConfig) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(cfg)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    crate::atomic::write(&config_path(base), &text)
}

/// 渲染 frpc.toml 并落盘，返回文件路径。
pub fn write_toml(base: &Path, cfg: &FrpConfig) -> std::io::Result<PathBuf> {
    let path = toml_path(base);
    crate::atomic::write(&path, &render(cfg))?;
    Ok(path)
}

/// 渲染成 frpc 读的 TOML。
///
/// 手写而不是走 serde：字段顺序和注释都在这里定死，用户打开 frpc.toml
/// 看到的就是能直接对照 frp 文档的样子。
pub fn render(config: &FrpConfig) -> String {
    let mut out = String::new();
    out.push_str("# 由 DDNS Agent 的「隧道」页面生成，改这里会在下次应用时被覆盖\n\n");

    out.push_str(&format!(
        "serverAddr = \"{}\"\n",
        escape(config.server.addr.trim())
    ));
    out.push_str(&format!("serverPort = {}\n", config.server.port));

    if !config.server.token.trim().is_empty() {
        out.push_str("\n[auth]\n");
        out.push_str(&format!(
            "token = \"{}\"\n",
            escape(config.server.token.trim())
        ));
    }

    out.push_str("\n[transport]\n");
    out.push_str(&format!(
        "protocol = \"{}\"\n",
        normalize_protocol(&config.server.protocol)
    ));
    out.push_str("\n[transport.tls]\n");
    out.push_str(&format!("enable = {}\n", config.server.tls));

    for tunnel in &config.tunnels {
        render_proxy(&mut out, tunnel);
    }

    out
}

fn render_proxy(out: &mut String, tunnel: &Tunnel) {
    if !tunnel.enabled || tunnel.name.trim().is_empty() {
        return;
    }

    out.push_str("\n[[proxies]]\n");
    out.push_str(&format!("name = \"{}\"\n", escape(tunnel.name.trim())));
    out.push_str(&format!("type = \"{}\"\n", tunnel.kind.trim()));

    let local_ip = tunnel.local_ip.trim();
    out.push_str(&format!(
        "localIP = \"{}\"\n",
        escape(if local_ip.is_empty() {
            "127.0.0.1"
        } else {
            local_ip
        })
    ));
    out.push_str(&format!("localPort = {}\n", tunnel.local_port));

    match tunnel.kind.trim() {
        "tcp" | "udp" => {
            out.push_str(&format!("remotePort = {}\n", tunnel.remote_port));
        }
        _ => {
            let domains: Vec<String> = tunnel
                .custom_domains
                .iter()
                .map(|domain| domain.trim())
                .filter(|domain| !domain.is_empty())
                .map(|domain| format!("\"{}\"", escape(domain)))
                .collect();
            out.push_str(&format!("customDomains = [{}]\n", domains.join(", ")));
        }
    }
}

/// 启动前能自己发现的毛病，比让用户去看 frpc 的报错强。
pub fn problems(config: &FrpConfig) -> Vec<String> {
    let mut issues = Vec::new();

    if config.server.addr.trim().is_empty() {
        issues.push("没填 frps 地址".to_string());
    }
    if config.server.port == 0 {
        issues.push("frps 端口是 0".to_string());
    }
    if config.tunnels.iter().all(|tunnel| !tunnel.enabled) {
        issues.push("没有启用中的隧道".to_string());
    }

    let mut names: HashSet<String> = HashSet::new();
    for (index, tunnel) in config.tunnels.iter().enumerate() {
        if !tunnel.enabled {
            continue;
        }

        let label = if tunnel.name.trim().is_empty() {
            format!("第 {} 条隧道", index + 1)
        } else {
            tunnel.name.trim().to_string()
        };

        if tunnel.name.trim().is_empty() {
            issues.push(format!("{label}还没起名字"));
        } else if !names.insert(tunnel.name.trim().to_string()) {
            issues.push(format!("隧道名「{}」重复了", tunnel.name.trim()));
        }

        if !matches!(tunnel.kind.as_str(), "tcp" | "udp" | "http" | "https") {
            issues.push(format!("{label}的协议不认识：{}", tunnel.kind));
            continue;
        }
        if tunnel.local_port == 0 {
            issues.push(format!("{label}没填本地端口"));
        }

        match tunnel.kind.as_str() {
            "tcp" | "udp" if tunnel.remote_port == 0 => {
                issues.push(format!("{label}没填远程端口"));
            }
            "http" | "https" if tunnel.custom_domains.iter().all(|d| d.trim().is_empty()) => {
                issues.push(format!("{label}没填自定义域名"));
            }
            _ => {}
        }
    }

    issues
}

fn normalize_protocol(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "kcp" => "kcp",
        "quic" => "quic",
        "websocket" | "ws" => "websocket",
        _ => "tcp",
    }
}

fn escape(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> FrpConfig {
        FrpConfig {
            auto_start: true,
            server: FrpServer {
                addr: "1.2.3.4".into(),
                port: 7000,
                protocol: "tcp".into(),
                token: "s3cret".into(),
                tls: true,
            },
            tunnels: vec![
                Tunnel {
                    name: "rdp".into(),
                    kind: "tcp".into(),
                    local_ip: "127.0.0.1".into(),
                    local_port: 3389,
                    remote_port: 13389,
                    ..Tunnel::default()
                },
                Tunnel {
                    name: "web".into(),
                    kind: "http".into(),
                    local_port: 8080,
                    custom_domains: vec!["gw.example.com".into()],
                    ..Tunnel::default()
                },
            ],
        }
    }

    #[test]
    fn 渲染出_frpc_认识的字段() {
        let toml = render(&sample());
        assert!(toml.contains("serverAddr = \"1.2.3.4\""));
        assert!(toml.contains("serverPort = 7000"));
        assert!(toml.contains("[auth]\ntoken = \"s3cret\""));
        assert!(toml.contains("protocol = \"tcp\""));
        assert!(toml.contains("[transport.tls]\nenable = true"));
        assert!(toml.contains("[[proxies]]\nname = \"rdp\"\ntype = \"tcp\""));
        assert!(toml.contains("remotePort = 13389"));
        assert!(toml.contains("customDomains = [\"gw.example.com\"]"));
        // http 隧道不该出现 remotePort
        let web = toml.split("name = \"web\"").nth(1).unwrap();
        assert!(!web.contains("remotePort"));
    }

    #[test]
    fn 禁用的隧道不渲染() {
        let mut config = sample();
        config.tunnels[0].enabled = false;
        let toml = render(&config);
        assert!(!toml.contains("name = \"rdp\""));
        assert!(toml.contains("name = \"web\""));
    }

    #[test]
    fn 校验能挑出常见配置错误() {
        assert!(problems(&sample()).is_empty());

        let mut bad = sample();
        bad.server.addr = "  ".into();
        bad.tunnels[0].name = "web".into(); // 与第二条重名
        bad.tunnels[0].remote_port = 0;
        let issues = problems(&bad);
        assert!(issues.iter().any(|issue| issue.contains("frps 地址")));
        assert!(issues.iter().any(|issue| issue.contains("重复")));
        assert!(issues.iter().any(|issue| issue.contains("远程端口")));
    }

    #[test]
    fn 引号会被转义() {
        let mut config = sample();
        config.server.token = "a\"b".into();
        assert!(render(&config).contains("token = \"a\\\"b\""));
    }

    #[test]
    fn 保存后能读回来并生成_toml() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("ddns-frp-{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        save(&dir, &sample()).unwrap();
        let (loaded, notes) = load(&dir);
        assert!(notes.is_empty());
        assert_eq!(loaded.tunnels.len(), 2);

        let path = write_toml(&dir, &loaded).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("rdp"));

        fs::remove_dir_all(&dir).unwrap();
    }
}
