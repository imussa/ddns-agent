from __future__ import annotations

import argparse
import asyncio
import contextlib
import logging
import sys
from datetime import datetime

from .config import Settings
from .dns import DnsBackend, MemoryBackend
from .models import is_public_ipv4
from .pipeline import Pipeline
from .store import Store

log = logging.getLogger("ddns")


def build_backend(settings: Settings) -> DnsBackend:
    if settings.dry_run:
        log.warning("dry-run 模式：使用内存后端，不会调用阿里云")
        return MemoryBackend()

    from .alidns import AliyunDns

    return AliyunDns(settings)


def _require(settings: Settings) -> None:
    missing = settings.missing_required()
    if missing:
        raise SystemExit("配置缺失，请补齐后重试：\n  - " + "\n  - ".join(missing))


async def run(settings: Settings) -> None:
    from .http import run as run_http
    from .mqtt import run as run_mqtt

    store = Store(settings.database_path)
    pipeline = Pipeline(settings, store, build_backend(settings))

    log.info(
        "启动：域名 %s，订阅 %s/+ 与 %s",
        settings.domain,
        settings.mqtt_topic_prefix.strip("/"),
        settings.register_topic.strip("/"),
    )
    # MQTT 和 HTTP 各跑一个协程；任一个挂掉整个进程退出，交给容器重启
    await asyncio.gather(run_mqtt(settings, pipeline), run_http(settings))


def set_ip(settings: Settings, rr: str, ip: str, reason: str) -> int:
    if not is_public_ipv4(ip):
        print(f"不是公网 IPv4：{ip}", file=sys.stderr)
        return 2

    domain = settings.domain
    backend = build_backend(settings)
    store = Store(settings.database_path)

    record = backend.get_record(domain, rr)
    if record is None:
        if not settings.create_missing:
            print(f"记录 {rr}.{domain} 不存在，且未开启自动创建", file=sys.stderr)
            return 1
        backend.add_record(domain, rr, ip, settings.record_ttl)
        action, old = "created", None
    else:
        backend.update_record(record, ip, settings.record_ttl)
        action, old = "updated", record.value

    store.add_event(
        client_id=None,
        topic="cli/set-ip",
        domain=domain,
        rr=rr,
        action=action,
        old_ip=old,
        new_ip=ip,
        detail=reason,
    )
    print(f"{action}: {rr}.{domain} {old or '空'} → {ip}")
    return 0


def check(settings: Settings, rr: str) -> int:
    domain = settings.domain
    backend = build_backend(settings)
    record = backend.get_record(domain, rr)
    if record is None:
        print(f"{rr}.{domain} 不存在（A 记录）")
        return 1
    print(f"{rr}.{domain} = {record.value}（TTL {record.ttl}）")
    return 0


def events(settings: Settings, limit: int) -> int:
    store = Store(settings.database_path)
    rows = store.recent_events(limit)
    if not rows:
        print("暂无记录")
        return 0

    for row in rows:
        ts = datetime.fromtimestamp(row["ts"]).strftime("%m-%d %H:%M:%S")
        target = f"{row['rr']}.{row['domain']}" if row["rr"] else (row["domain"] or "-")
        value = ""
        if row["new_ip"]:
            value = f"{row['old_ip'] or '空'} → {row['new_ip']}"
        print(
            f"{ts}  {row['action']:<9} {(row['client_id'] or '-'):<16} "
            f"{target:<28} {value:<32} {row['detail'] or ''}"
        )
    return 0


def _prepare_runtime() -> None:
    """Windows 的默认 Proactor 事件循环不支持 add_reader，paho 会直接炸。
    另外把标准输出切成 UTF-8，避免重定向时按 GBK 编码出乱码。"""
    if sys.platform == "win32":
        asyncio.set_event_loop_policy(asyncio.WindowsSelectorEventLoopPolicy())  # type: ignore[attr-defined]

    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            with contextlib.suppress(ValueError, OSError):
                reconfigure(encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="ddns-server", description="DDNS 服务端")
    parser.add_argument("-v", "--verbose", action="store_true", help="输出调试日志")
    sub = parser.add_subparsers(dest="command")

    sub.add_parser("run", help="订阅 MQTT 并更新解析（默认）")

    p_set = sub.add_parser("set-ip", help="手动设置记录值，客户端失联时的兜底")
    p_set.add_argument("rr", help="记录前缀，如 gw.office（域名来自 DOMAIN 配置）")
    p_set.add_argument("ip", help="公网 IPv4")
    p_set.add_argument("--reason", default="manual")

    p_check = sub.add_parser("check", help="查看记录当前值")
    p_check.add_argument("rr", help="记录前缀，如 gw.office")

    p_events = sub.add_parser("events", help="查看最近的处理记录")
    p_events.add_argument("-n", "--limit", type=int, default=20, help="条数，默认 20")

    args = parser.parse_args(argv)

    _prepare_runtime()

    logging.basicConfig(
        level=logging.DEBUG if args.verbose else logging.INFO,
        format="%(asctime)s %(levelname)-7s %(name)s | %(message)s",
        datefmt="%H:%M:%S",
    )

    settings = Settings()

    if args.command in {None, "run"}:
        _require(settings)
        try:
            asyncio.run(run(settings))
        except KeyboardInterrupt:
            log.info("收到中断，退出")
        return 0

    _require(settings)

    if args.command == "set-ip":
        return set_ip(settings, args.rr, args.ip, args.reason)

    if args.command == "check":
        return check(settings, args.rr)

    if args.command == "events":
        return events(settings, args.limit)

    parser.print_help()
    return 2
