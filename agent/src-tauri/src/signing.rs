use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// 与服务端保持一致的规范化字符串：
/// `v|client_id|domain|rr|ip|observed_at|seq`
pub fn canonical(
    version: u32,
    client_id: &str,
    domain: &str,
    rr: &str,
    ip: &str,
    observed_at: u64,
    seq: u64,
) -> String {
    format!("{version}|{client_id}|{domain}|{rr}|{ip}|{observed_at}|{seq}")
}

pub fn sign(secret: &str, message: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC 接受任意长度密钥");
    mac.update(message.as_bytes());
    to_hex(&mac.finalize().into_bytes())
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 签名稳定() {
        let message = canonical(1, "c1", "example.com", "office", "1.2.3.4", 1700000000, 7);
        assert_eq!(
            message,
            "1|c1|example.com|office|1.2.3.4|1700000000|7"
        );
        // 同一输入必须得到同一结果，长度固定 64
        let a = sign("secret", &message);
        let b = sign("secret", &message);
        assert_eq!(a, b);
        assert_eq!(a.len(), 64);
        assert_ne!(a, sign("other", &message));
    }
}
