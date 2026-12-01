from __future__ import annotations

import ipaddress
import json
import re
from dataclasses import dataclass

CGNAT = ipaddress.ip_network("100.64.0.0/10")

_CLIENT_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")
_RR_CHARS = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-*@_")


class ReportError(ValueError):
    """上报 / 注册内容不合法。"""


@dataclass(frozen=True, slots=True)
class Report:
    version: int
    client_id: str
    domain: str
    rr: str
    ip: str
    observed_at: int
    seq: int
    heartbeat: bool
    source: str
    app_version: str
    signature: str


@dataclass(frozen=True, slots=True)
class Register:
    client_id: str
    password: str
    instance_id: str
    app_version: str


def is_public_ipv4(value: str) -> bool:
    try:
        addr = ipaddress.IPv4Address(value)
    except ValueError:
        return False

    if addr.is_private or addr.is_loopback or addr.is_link_local or addr.is_unspecified:
        return False
    if addr.is_multicast or addr.is_reserved:
        return False
    if addr in CGNAT:
        return False
    return addr.is_global


def is_valid_client_id(value: str) -> bool:
    """client_id 会进 MQTT 主题，所以限制成不含 / + # 的短标识。"""
    return bool(_CLIENT_ID_RE.match(value))


def is_valid_rr(value: str) -> bool:
    if not value or len(value) > 253:
        return False
    if value.startswith(".") or value.endswith(".") or ".." in value:
        return False
    return all(ch in _RR_CHARS for ch in value)


def fqdn(rr: str, domain: str) -> str:
    """`gw.office` + `imussa.cn` → `gw.office.imussa.cn`；rr 为 @ 时就是域名本身。"""
    if rr in {"@", ""}:
        return domain
    return f"{rr}.{domain}"


def parse_topic(topic: str, prefix: str) -> str:
    """`ddns/v1/up/gw.office` → "gw.office"。域名由服务端配置决定，不再从主题解析。"""
    prefix = prefix.strip("/")
    if not topic.startswith(prefix + "/"):
        raise ReportError(f"主题不在前缀 {prefix} 下：{topic}")

    rr = topic[len(prefix) + 1 :]
    if not rr or "/" in rr:
        raise ReportError(f"主题格式应为 {prefix}/{{rr}}：{topic}")
    if not is_valid_rr(rr):
        raise ReportError(f"记录前缀不合法：{rr!r}")

    return rr


def parse_report(domain: str, rr: str, payload: bytes, now: float, max_skew: int) -> Report:
    try:
        data = json.loads(payload)
    except json.JSONDecodeError as exc:
        raise ReportError(f"消息体不是合法 JSON：{exc}") from exc

    if not isinstance(data, dict):
        raise ReportError("消息体必须是 JSON 对象")

    version = data.get("v")
    if version != 1:
        raise ReportError(f"不支持的消息版本：{version!r}")

    client_id = data.get("client_id")
    if not isinstance(client_id, str) or not client_id.strip():
        raise ReportError("client_id 缺失")
    if not is_valid_client_id(client_id.strip()):
        raise ReportError(f"client_id 不合法：{client_id!r}")

    ip = data.get("ip")
    if not isinstance(ip, str) or not is_public_ipv4(ip):
        raise ReportError(f"ip 不是公网 IPv4：{ip!r}")

    observed_at = data.get("observed_at")
    if not isinstance(observed_at, int):
        raise ReportError("observed_at 缺失或不是整数")
    if abs(now - observed_at) > max_skew:
        raise ReportError(f"observed_at 超出允许的时间窗（偏差 {int(now - observed_at)}s）")

    seq = data.get("seq")
    if not isinstance(seq, int) or seq < 0:
        raise ReportError("seq 缺失或不是非负整数")

    heartbeat = bool(data.get("heartbeat", False))
    source = str(data.get("src", ""))
    app_version = str(data.get("app_version", ""))
    signature = str(data.get("sig", ""))

    return Report(
        version=version,
        client_id=client_id.strip(),
        domain=domain,
        rr=rr,
        ip=ip,
        observed_at=observed_at,
        seq=seq,
        heartbeat=heartbeat,
        source=source,
        app_version=app_version,
        signature=signature,
    )


def parse_register(payload: bytes) -> Register:
    try:
        data = json.loads(payload)
    except json.JSONDecodeError as exc:
        raise ReportError(f"注册消息不是合法 JSON：{exc}") from exc

    if not isinstance(data, dict):
        raise ReportError("注册消息必须是 JSON 对象")

    client_id = data.get("client_id")
    if not isinstance(client_id, str) or not is_valid_client_id(client_id.strip()):
        raise ReportError(f"client_id 不合法：{client_id!r}")

    password = data.get("password")
    if not isinstance(password, str) or not password:
        raise ReportError("password 缺失")

    instance_id = data.get("instance_id")
    if not isinstance(instance_id, str) or not instance_id.strip():
        raise ReportError("instance_id 缺失")

    return Register(
        client_id=client_id.strip(),
        password=password,
        instance_id=instance_id.strip(),
        app_version=str(data.get("app_version", "")),
    )
