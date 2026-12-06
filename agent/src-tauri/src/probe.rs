use std::net::Ipv4Addr;
use std::time::Instant;

use serde::Serialize;

use crate::config::IpSource;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub name: String,
    pub url: String,
    pub ok: bool,
    pub ip: Option<String>,
    pub latency_ms: u128,
    pub error: Option<String>,
}

/// 公网单播才算数：私网、回环、链路本地、CGNAT 一律拒绝，
/// 免得把内网地址写进公网解析。
pub fn is_public_ipv4(ip: &Ipv4Addr) -> bool {
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || is_cgnat(*ip))
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (64..=127).contains(&octets[1])
}

/// 从一个随便什么格式的响应里掏出第一个公网 IPv4。
/// 纯文本、`ip=1.2.3.4`、JSON 都能覆盖。
pub fn extract_public_ipv4(body: &str) -> Option<String> {
    body.split(|c: char| {
        c.is_whitespace() || c == '=' || c == '"' || c == ':' || c == ',' || c == ';' || c == '\''
    })
    .find_map(|token| token.parse::<Ipv4Addr>().ok().filter(is_public_ipv4))
    .map(|ip| ip.to_string())
}

/// 并发探测所有源，按输入顺序返回结果
pub async fn probe_all(client: &reqwest::Client, sources: &[IpSource]) -> Vec<ProbeResult> {
    let mut handles = Vec::with_capacity(sources.len());
    for source in sources {
        let client = client.clone();
        let source = source.clone();
        handles.push(tokio::spawn(async move { probe(&client, &source).await }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for handle in handles {
        match handle.await {
            Ok(result) => results.push(result),
            Err(err) => results.push(ProbeResult {
                name: "unknown".to_string(),
                url: String::new(),
                ok: false,
                ip: None,
                latency_ms: 0,
                error: Some(format!("探测任务失败：{err}")),
            }),
        }
    }
    results
}

/// 单次失败重试一次：跨国源偶发超时不该让整轮采集作废
pub async fn probe(client: &reqwest::Client, source: &IpSource) -> ProbeResult {
    let first = probe_once(client, source).await;
    if first.ok {
        return first;
    }

    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let retry = probe_once(client, source).await;
    if retry.ok {
        retry
    } else {
        first
    }
}

async fn probe_once(client: &reqwest::Client, source: &IpSource) -> ProbeResult {
    let started = Instant::now();
    let base = ProbeResult {
        name: source.name.clone(),
        url: source.url.clone(),
        ok: false,
        ip: None,
        latency_ms: 0,
        error: None,
    };

    match client.get(source.url.trim()).send().await {
        Ok(response) => {
            let status = response.status();
            match response.text().await {
                Ok(body) => match extract_public_ipv4(&body) {
                    Some(ip) => ProbeResult {
                        ok: true,
                        ip: Some(ip),
                        latency_ms: started.elapsed().as_millis(),
                        ..base
                    },
                    None => ProbeResult {
                        latency_ms: started.elapsed().as_millis(),
                        error: Some(format!(
                            "HTTP {status}，响应里没有公网 IPv4：{}",
                            body.chars().take(60).collect::<String>()
                        )),
                        ..base
                    },
                },
                Err(err) => ProbeResult {
                    latency_ms: started.elapsed().as_millis(),
                    error: Some(format!("读取响应失败：{err}")),
                    ..base
                },
            }
        }
        Err(err) => ProbeResult {
            latency_ms: started.elapsed().as_millis(),
            error: Some(format!("请求失败：{err}")),
            ..base
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析纯文本() {
        assert_eq!(
            extract_public_ipv4("112.65.43.201"),
            Some("112.65.43.201".into())
        );
        assert_eq!(
            extract_public_ipv4("112.65.43.201\n"),
            Some("112.65.43.201".into())
        );
    }

    #[test]
    fn 解析带前缀() {
        assert_eq!(
            extract_public_ipv4("ip=112.65.43.201"),
            Some("112.65.43.201".into())
        );
        assert_eq!(
            extract_public_ipv4(r#"{"ip":"112.65.43.201"}"#),
            Some("112.65.43.201".into())
        );
    }

    #[test]
    fn 拒绝内网地址() {
        assert_eq!(extract_public_ipv4("192.168.1.10"), None);
        assert_eq!(extract_public_ipv4("10.0.0.1"), None);
        assert_eq!(extract_public_ipv4("127.0.0.1"), None);
        assert_eq!(extract_public_ipv4("100.64.12.3"), None);
        assert_eq!(extract_public_ipv4("no ip here"), None);
    }
}
