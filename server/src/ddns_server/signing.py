from __future__ import annotations

import hashlib
import hmac

CANONICAL_VERSION = 1


def canonical(
    version: int,
    client_id: str,
    domain: str,
    rr: str,
    ip: str,
    observed_at: int,
    seq: int,
) -> str:
    """与客户端 signing.rs 里的规则完全一致。"""
    return f"{version}|{client_id}|{domain}|{rr}|{ip}|{observed_at}|{seq}"


def sign(secret: str, message: str) -> str:
    return hmac.new(secret.encode("utf-8"), message.encode("utf-8"), hashlib.sha256).hexdigest()


def verify(secret: str, message: str, signature: str) -> bool:
    if not signature:
        return False
    # 常数时间比较，避免按字节计时
    return hmac.compare_digest(sign(secret, message), signature.strip().lower())
