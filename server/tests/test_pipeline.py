from __future__ import annotations

import json
from collections.abc import Iterator
from pathlib import Path

import pytest

from ddns_server.config import Settings
from ddns_server.dns import MemoryBackend, RecordInfo
from ddns_server.pipeline import Pipeline, RegisterOutcome, ReportOutcome
from ddns_server.signing import canonical, sign
from ddns_server.store import ClientState, Store

NOW = 1_800_000_000
PASSWORD = "shared-password"
CLIENT_ID = "company-win"
DOMAIN = "imussa.cn"
RR = "gw.office"
TOPIC = f"ddns/v1/up/{RR}"
REGISTER_TOPIC = "ddns/v1/register"
INSTANCE_A = "instance-a"
INSTANCE_B = "instance-b"


def make_settings(tmp_path: Path, *, public_base_url: str = "") -> Settings:
    return Settings(
        mqtt_topic_prefix="ddns/v1/up",
        register_topic=REGISTER_TOPIC,
        domain=DOMAIN,
        access_password=PASSWORD,
        database_path=tmp_path / "db.sqlite",
        record_ttl=600,
        create_missing=True,
        max_clock_skew_seconds=300,
        instance_conflict_seconds=600,
        public_base_url=public_base_url,
    )


def payload(
    *,
    ip: str = "112.36.236.93",
    seq: int = 1,
    observed_at: int = NOW,
    heartbeat: bool = False,
    client_id: str = CLIENT_ID,
    password: str = PASSWORD,
    rr: str = RR,
) -> bytes:
    message = canonical(1, client_id, DOMAIN, rr, ip, observed_at, seq)
    return json.dumps(
        {
            "v": 1,
            "client_id": client_id,
            "ip": ip,
            "observed_at": observed_at,
            "seq": seq,
            "heartbeat": heartbeat,
            "src": "test",
            "app_version": "0.1.0",
            "sig": sign(password, message),
        }
    ).encode()


def register_payload(
    *,
    client_id: str = CLIENT_ID,
    password: str = PASSWORD,
    instance_id: str = INSTANCE_A,
    app_version: str = "0.1.0",
) -> bytes:
    return json.dumps(
        {
            "client_id": client_id,
            "password": password,
            "instance_id": instance_id,
            "app_version": app_version,
        }
    ).encode()


@pytest.fixture
def env(tmp_path: Path) -> Iterator[tuple[Settings, Store, MemoryBackend, Pipeline, list[float]]]:
    settings = make_settings(tmp_path)
    store = Store(settings.database_path)
    backend = MemoryBackend()
    now = [float(NOW)]
    pipeline = Pipeline(settings, store, backend, clock=lambda: now[0])
    try:
        yield settings, store, backend, pipeline, now
    finally:
        store.close()


def test_updates_when_record_missing(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, backend, pipeline, _ = env
    outcome = pipeline.handle_report(TOPIC, payload())

    assert outcome.ok
    assert outcome.action == "created"
    assert outcome.fqdn == "gw.office.imussa.cn"
    assert backend.records[(DOMAIN, RR)].value == "112.36.236.93"


def test_updates_existing_record(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, backend, pipeline, _ = env
    backend.records[(DOMAIN, RR)] = RecordInfo("r1", DOMAIN, RR, "1.1.1.1", 600)

    outcome = pipeline.handle_report(TOPIC, payload(ip="112.36.236.93"))

    assert outcome.action == "updated"
    assert backend.records[(DOMAIN, RR)].value == "112.36.236.93"


def test_second_report_with_same_ip_skips_write_but_checks_dns(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, backend, pipeline, _ = env
    pipeline.handle_report(TOPIC, payload(seq=1))
    backend.calls.clear()

    outcome = pipeline.handle_report(TOPIC, payload(seq=2, heartbeat=True))

    assert outcome.action == "skipped"
    # 每次都查一次阿里云，但不重复写
    assert [call[0] for call in backend.calls] == ["get"]


def test_local_last_ip_does_not_mask_real_record(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    """回归：dry-run 期间写下的 last_ip 不能让真实环境误以为已更新。"""
    _, store, _, pipeline, _ = env
    store.save_client(
        ClientState(client_id=CLIENT_ID, last_ip="112.36.236.93", last_seq=1, last_seen=NOW)
    )

    outcome = pipeline.handle_report(TOPIC, payload(ip="112.36.236.93", seq=2))

    assert outcome.action == "created"


def test_record_already_matches_is_skipped(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, backend, pipeline, _ = env
    backend.records[(DOMAIN, RR)] = RecordInfo("r1", DOMAIN, RR, "112.36.236.93", 600)

    outcome = pipeline.handle_report(TOPIC, payload())

    assert outcome.action == "skipped"


def test_bad_signature_is_rejected(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, backend, pipeline, _ = env

    outcome = pipeline.handle_report(TOPIC, payload(password="wrong-password"))

    assert not outcome.ok
    assert outcome.action == "rejected"
    assert "验签" in outcome.detail
    assert backend.calls == []


def test_stale_message_is_rejected(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_report(TOPIC, payload(observed_at=NOW - 3600))

    assert outcome.action == "rejected"
    assert "时间窗" in outcome.detail


def test_seq_rollback_still_accepted(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, store, _, pipeline, _ = env
    pipeline.handle_report(TOPIC, payload(ip="1.1.1.1", seq=10))

    outcome = pipeline.handle_report(TOPIC, payload(ip="2.2.2.2", seq=1))

    assert outcome.ok
    assert outcome.action in {"updated", "created"}
    assert store.get_client(CLIENT_ID).last_ip == "2.2.2.2"  # pyright: ignore[reportOptionalMemberAccess]


def test_private_ip_rejected(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_report(TOPIC, payload(ip="192.168.1.5"))

    assert outcome.action == "rejected"


def test_topic_with_wrong_shape_rejected(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_report("ddns/v1/up/office/hl", payload())

    assert outcome.action == "rejected"


def test_any_rr_is_allowed_without_whitelist(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    """白名单去掉之后，服务端只认域名，rr 随便填。"""
    _, _, backend, pipeline, _ = env

    outcome = pipeline.handle_report("ddns/v1/up/other", payload(rr="other"))

    assert outcome.ok
    assert backend.records[(DOMAIN, "other")].value == "112.36.236.93"


def test_handle_dispatches_by_topic(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    assert isinstance(pipeline.handle(REGISTER_TOPIC, register_payload()), RegisterOutcome)
    assert isinstance(pipeline.handle(TOPIC, payload()), ReportOutcome)


def test_register_ok(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, store, _, pipeline, _ = env

    outcome = pipeline.handle_register(register_payload())

    assert outcome.ok
    assert outcome.domain == DOMAIN
    assert outcome.warning == ""
    assert store.get_client(CLIENT_ID).instance_id == INSTANCE_A  # pyright: ignore[reportOptionalMemberAccess]


def test_register_with_wrong_password_is_rejected(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_register(register_payload(password="nope"))

    assert not outcome.ok
    assert "密码" in outcome.detail


def test_register_same_instance_is_silent(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env
    pipeline.handle_register(register_payload(instance_id=INSTANCE_A))

    outcome = pipeline.handle_register(register_payload(instance_id=INSTANCE_A))

    assert outcome.ok
    assert outcome.warning == ""


def test_register_other_instance_warns(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env
    pipeline.handle_register(register_payload(instance_id=INSTANCE_A))

    outcome = pipeline.handle_register(register_payload(instance_id=INSTANCE_B))

    assert outcome.ok
    assert "占用" in outcome.warning


def test_register_after_conflict_window_takes_over(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, store, _, pipeline, now = env
    pipeline.handle_register(register_payload(instance_id=INSTANCE_A))

    now[0] += 601
    outcome = pipeline.handle_register(register_payload(instance_id=INSTANCE_B))

    assert outcome.warning == ""
    assert store.get_client(CLIENT_ID).instance_id == INSTANCE_B  # pyright: ignore[reportOptionalMemberAccess]


def test_register_returns_last_result(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env
    pipeline.handle_report(TOPIC, payload())

    outcome = pipeline.handle_register(register_payload())

    assert outcome.last is not None
    assert outcome.last["action"] == "created"
    assert outcome.last["ip"] == "112.36.236.93"


def test_register_returns_no_last_result_on_first_registration(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_register(register_payload())

    assert outcome.last is None


def test_register_carries_ip_source(tmp_path: Path) -> None:
    """注册应答里带上服务端自己的 /ip，客户端不用手填 IP 源。"""
    settings = make_settings(tmp_path, public_base_url="https://ddns.cloud.imussa.cn/")
    store = Store(settings.database_path)
    try:
        pipeline = Pipeline(settings, store, MemoryBackend(), clock=lambda: float(NOW))
        outcome = pipeline.handle_register(register_payload())
    finally:
        store.close()

    assert outcome.ip_source == "https://ddns.cloud.imussa.cn/ip"


def test_register_without_public_base_url_has_no_ip_source(
    env: tuple[Settings, Store, MemoryBackend, Pipeline, list[float]],
) -> None:
    _, _, _, pipeline, _ = env

    outcome = pipeline.handle_register(register_payload())

    assert outcome.ip_source == ""
