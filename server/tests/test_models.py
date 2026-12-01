from __future__ import annotations

import json

import pytest

from ddns_server.models import (
    ReportError,
    fqdn,
    is_public_ipv4,
    is_valid_client_id,
    is_valid_rr,
    parse_register,
    parse_report,
    parse_topic,
)
from ddns_server.signing import canonical, sign, verify

NOW = 1_800_000_000


def make_payload(**overrides: object) -> bytes:
    base: dict[str, object] = {
        "v": 1,
        "client_id": "company-win",
        "ip": "112.36.236.93",
        "observed_at": NOW,
        "seq": 3,
        "heartbeat": False,
        "src": "icanhazip",
        "app_version": "0.1.0",
        "sig": "",
    }
    base.update(overrides)
    return json.dumps(base).encode()


def make_register(**overrides: object) -> bytes:
    base: dict[str, object] = {
        "client_id": "company-win",
        "password": "shared-password",
        "instance_id": "8f6e0f0d-1a2b-4c3d-9e8f-7a6b5c4d3e2f",
        "app_version": "0.1.0",
    }
    base.update(overrides)
    return json.dumps(base).encode()


def test_canonical_matches_client() -> None:
    assert canonical(1, "c1", "example.com", "office", "1.2.3.4", 1700000000, 7) == (
        "1|c1|example.com|office|1.2.3.4|1700000000|7"
    )


def test_sign_verify_roundtrip() -> None:
    message = canonical(1, "c1", "example.com", "office", "1.2.3.4", 1700000000, 7)
    signature = sign("secret", message)
    assert len(signature) == 64
    assert verify("secret", message, signature)
    assert not verify("other", message, signature)
    assert not verify("secret", message, "")


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("112.36.236.93", True),
        ("8.8.8.8", True),
        ("192.168.1.1", False),
        ("10.0.0.1", False),
        ("127.0.0.1", False),
        ("100.64.0.1", False),
        ("169.254.1.1", False),
        ("2409:8a3c::1", False),
        ("not-an-ip", False),
    ],
)
def test_is_public_ipv4(value: str, expected: bool) -> None:
    assert is_public_ipv4(value) is expected


@pytest.mark.parametrize(
    ("rr", "expected"),
    [
        ("office", True),
        ("gw.office", True),
        ("@", True),
        ("*", True),
        ("", False),
        (".office", False),
        ("office.", False),
        ("a..b", False),
        ("a/b", False),
        ("has space", False),
    ],
)
def test_is_valid_rr(rr: str, expected: bool) -> None:
    assert is_valid_rr(rr) is expected


@pytest.mark.parametrize(
    ("client_id", "expected"),
    [
        ("company-win", True),
        ("pc_1", True),
        ("a", True),
        ("", False),
        ("a/b", False),
        ("has space", False),
        ("x" * 65, False),
    ],
)
def test_is_valid_client_id(client_id: str, expected: bool) -> None:
    assert is_valid_client_id(client_id) is expected


def test_fqdn() -> None:
    assert fqdn("gw.office", "imussa.cn") == "gw.office.imussa.cn"
    assert fqdn("@", "imussa.cn") == "imussa.cn"


def test_parse_topic_returns_rr() -> None:
    assert parse_topic("ddns/v1/up/gw.office", "ddns/v1/up") == "gw.office"
    with pytest.raises(ReportError):
        parse_topic("ddns/v1/up", "ddns/v1/up")
    with pytest.raises(ReportError):
        parse_topic("ddns/v1/up/office/hl", "ddns/v1/up")
    with pytest.raises(ReportError):
        parse_topic("other/v1/up/gw.office", "ddns/v1/up")


def test_parse_report_ok() -> None:
    report = parse_report("imussa.cn", "gw.office", make_payload(), NOW, 300)
    assert report.client_id == "company-win"
    assert report.ip == "112.36.236.93"
    assert report.seq == 3
    assert report.rr == "gw.office"
    assert report.domain == "imussa.cn"


def test_parse_report_rejects_stale_timestamp() -> None:
    with pytest.raises(ReportError, match="时间窗"):
        parse_report("imussa.cn", "gw.office", make_payload(observed_at=NOW - 3600), NOW, 300)


def test_parse_report_rejects_private_ip() -> None:
    with pytest.raises(ReportError, match="公网 IPv4"):
        parse_report("imussa.cn", "gw.office", make_payload(ip="192.168.0.2"), NOW, 300)


def test_parse_report_rejects_bad_json() -> None:
    with pytest.raises(ReportError, match="JSON"):
        parse_report("imussa.cn", "gw.office", b"not json", NOW, 300)


def test_parse_report_rejects_wrong_version() -> None:
    with pytest.raises(ReportError, match="版本"):
        parse_report("imussa.cn", "gw.office", make_payload(v=2), NOW, 300)


def test_parse_report_rejects_bad_client_id() -> None:
    with pytest.raises(ReportError, match="client_id"):
        parse_report("imussa.cn", "gw.office", make_payload(client_id="a/b"), NOW, 300)


def test_parse_register_ok() -> None:
    reg = parse_register(make_register())
    assert reg.client_id == "company-win"
    assert reg.password == "shared-password"
    assert reg.instance_id.startswith("8f6e")


def test_parse_register_rejects_bad_client_id() -> None:
    with pytest.raises(ReportError, match="client_id"):
        parse_register(make_register(client_id="a/b"))


def test_parse_register_rejects_missing_password() -> None:
    with pytest.raises(ReportError, match="password"):
        parse_register(make_register(password=""))


def test_parse_register_rejects_missing_instance_id() -> None:
    with pytest.raises(ReportError, match="instance_id"):
        parse_register(make_register(instance_id=""))
