from __future__ import annotations

import hmac
import logging
import time
from collections.abc import Callable
from dataclasses import dataclass

from .config import Settings
from .dns import DnsBackend
from .models import Report, ReportError, fqdn, parse_register, parse_report, parse_topic
from .signing import canonical, verify
from .store import ClientState, Store

log = logging.getLogger("ddns.pipeline")

PROTOCOL_VERSION = 1


@dataclass(frozen=True, slots=True)
class ReportOutcome:
    """一条上报的处理结果，mqtt 层原样发到结果主题。"""

    v: int
    ok: bool
    action: str
    client_id: str | None
    domain: str
    rr: str | None
    fqdn: str | None
    ip: str | None
    detail: str
    at: int


@dataclass(frozen=True, slots=True)
class RegisterOutcome:
    """注册应答。last 是上一次上报结果，客户端打开就能看到。"""

    v: int
    ok: bool
    client_id: str
    domain: str
    warning: str
    detail: str
    last: dict[str, object] | None
    # 服务端自己的 /ip 地址，客户端会把它加进 IP 源
    ip_source: str = ""


HandleResult = ReportOutcome | RegisterOutcome


class Pipeline:
    def __init__(
        self,
        settings: Settings,
        store: Store,
        dns: DnsBackend,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self.settings = settings
        self.store = store
        self.dns = dns
        self.clock = clock
        self.domain = settings.domain.strip().lower()
        self.password = settings.access_password

    def handle(self, topic: str, payload: bytes) -> HandleResult:
        register_topic = self.settings.register_topic.strip("/")
        if topic.strip("/") == register_topic:
            return self.handle_register(payload)
        return self.handle_report(topic, payload)

    def handle_register(self, payload: bytes) -> RegisterOutcome:
        try:
            reg = parse_register(payload)
        except ReportError as exc:
            log.warning("注册失败：%s", exc)
            return RegisterOutcome(
                PROTOCOL_VERSION, False, "", self.domain, "", str(exc), None, self._ip_source()
            )

        if not self.password or not hmac.compare_digest(
            reg.password.encode("utf-8"), self.password.encode("utf-8")
        ):
            log.warning("注册密码错误：%s", reg.client_id)
            self.store.add_event(
                client_id=reg.client_id,
                topic=self.settings.register_topic,
                domain=self.domain,
                rr=None,
                action="rejected",
                detail="注册密码错误",
            )
            return RegisterOutcome(
                PROTOCOL_VERSION,
                False,
                reg.client_id,
                self.domain,
                "",
                "密码错误，检查客户端设置",
                None,
                self._ip_source(),
            )

        now = int(self.clock())
        warning = self.store.claim_client(
            reg.client_id,
            reg.instance_id,
            reg.app_version,
            now,
            self.settings.instance_conflict_seconds,
        )
        self.store.add_event(
            client_id=reg.client_id,
            topic=self.settings.register_topic,
            domain=self.domain,
            rr=None,
            action="registered",
            detail=warning or "注册成功",
        )

        log.info(
            "注册 %s（%s）：域名 %s%s",
            reg.client_id,
            reg.app_version or "未知版本",
            self.domain,
            f"，{warning}" if warning else "",
        )
        return RegisterOutcome(
            PROTOCOL_VERSION,
            True,
            reg.client_id,
            self.domain,
            warning,
            "注册成功",
            self._last_result(reg.client_id),
            self._ip_source(),
        )

    def _ip_source(self) -> str:
        """注册时把服务端自己的 /ip 一起下发，客户端不用手填 IP 源。"""
        base = self.settings.public_base_url.strip().rstrip("/")
        return f"{base}/ip" if base else ""

    def handle_report(self, topic: str, payload: bytes) -> ReportOutcome:
        try:
            rr = parse_topic(topic, self.settings.mqtt_topic_prefix)
        except ReportError as exc:
            return self._reject(None, topic, None, str(exc))

        try:
            report = parse_report(
                self.domain, rr, payload, self.clock(), self.settings.max_clock_skew_seconds
            )
        except ReportError as exc:
            return self._reject(None, topic, rr, str(exc))

        message = canonical(
            report.version,
            report.client_id,
            self.domain,
            rr,
            report.ip,
            report.observed_at,
            report.seq,
        )
        if not verify(self.password, message, report.signature):
            return self._reject(
                report, topic, rr, "验签失败（客户端密码与服务端 ACCESS_PASSWORD 不一致？）"
            )

        state = self.store.get_client(report.client_id) or ClientState(client_id=report.client_id)
        if report.seq < state.last_seq:
            # 客户端状态被重置过。时间窗已经挡住了真正的重放，这里只记一笔。
            log.warning(
                "seq 回退：%s %s → %s（客户端可能重置了状态）",
                report.client_id,
                state.last_seq,
                report.seq,
            )

        # 不能只看本地 last_ip 就跳过：dry-run 期间写进去的 last_ip 会在切到真实
        # 环境后继续生效，导致阿里云那边从没被更新过却一直回「未变化」。记录的真实
        # 状态只有阿里云知道，每次上报都问一次。
        try:
            current = self.dns.get_record(self.domain, rr)
        except Exception as exc:  # noqa: BLE001 - 上游 SDK 异常类型不稳定
            return self._fail(report, topic, rr, f"查询记录失败：{exc}")

        if current is not None and current.value == report.ip:
            state.last_seq = report.seq
            state.last_ip = report.ip
            state.last_seen = int(self.clock())
            state.app_version = report.app_version
            self.store.save_client(state)
            self.store.add_event(
                client_id=report.client_id,
                topic=topic,
                domain=self.domain,
                rr=rr,
                action="skipped",
                old_ip=current.value,
                new_ip=report.ip,
                detail="记录已是该 IP",
            )
            return self._outcome(report, rr, "skipped", "记录已是该 IP")

        ttl = self.settings.record_ttl
        try:
            if current is None:
                if not self.settings.create_missing:
                    return self._reject(report, topic, rr, "记录不存在且未开启自动创建")
                self.dns.add_record(self.domain, rr, report.ip, ttl)
                action, old_ip = "created", None
            else:
                self.dns.update_record(current, report.ip, ttl)
                action, old_ip = "updated", current.value
        except Exception as exc:  # noqa: BLE001
            return self._fail(report, topic, rr, f"更新记录失败：{exc}")

        state.last_seq = report.seq
        state.last_ip = report.ip
        state.last_seen = int(self.clock())
        state.app_version = report.app_version
        self.store.save_client(state)
        self.store.add_event(
            client_id=report.client_id,
            topic=topic,
            domain=self.domain,
            rr=rr,
            action=action,
            old_ip=old_ip,
            new_ip=report.ip,
            detail=f"来源 {report.source}",
        )

        log.info("%s %s → %s（旧值 %s）", action, fqdn(rr, self.domain), report.ip, old_ip)
        return self._outcome(report, rr, action, f"{old_ip or '空'} → {report.ip}")

    def _last_result(self, client_id: str) -> dict[str, object] | None:
        row = self.store.last_event_for(client_id)
        if row is None:
            return None
        return {
            "ok": row["action"] in {"created", "updated", "skipped"},
            "action": row["action"],
            "ip": row["new_ip"],
            "at": row["ts"],
            "detail": row["detail"],
        }

    def _outcome(self, report: Report, rr: str, action: str, detail: str) -> ReportOutcome:
        return ReportOutcome(
            v=PROTOCOL_VERSION,
            ok=True,
            action=action,
            client_id=report.client_id,
            domain=self.domain,
            rr=rr,
            fqdn=fqdn(rr, self.domain),
            ip=report.ip,
            detail=detail,
            at=int(self.clock()),
        )

    def _reject(
        self, report: Report | None, topic: str, rr: str | None, detail: str
    ) -> ReportOutcome:
        client_id = report.client_id if report else None
        log.warning("拒绝 %s：%s", topic, detail)
        self.store.add_event(
            client_id=client_id,
            topic=topic,
            domain=self.domain,
            rr=rr,
            action="rejected",
            detail=detail,
        )
        return ReportOutcome(
            v=PROTOCOL_VERSION,
            ok=False,
            action="rejected",
            client_id=client_id,
            domain=self.domain,
            rr=rr,
            fqdn=fqdn(rr, self.domain) if rr else None,
            ip=report.ip if report else None,
            detail=detail,
            at=int(self.clock()),
        )

    def _fail(self, report: Report, topic: str, rr: str, detail: str) -> ReportOutcome:
        log.error("%s：%s", topic, detail)
        self.store.add_event(
            client_id=report.client_id,
            topic=topic,
            domain=self.domain,
            rr=rr,
            action="failed",
            detail=detail,
        )
        return ReportOutcome(
            v=PROTOCOL_VERSION,
            ok=False,
            action="failed",
            client_id=report.client_id,
            domain=self.domain,
            rr=rr,
            fqdn=fqdn(rr, self.domain),
            ip=report.ip,
            detail=detail,
            at=int(self.clock()),
        )
