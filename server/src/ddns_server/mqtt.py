from __future__ import annotations

import asyncio
import json
import logging
import ssl
from dataclasses import asdict
from typing import Any

import aiomqtt

from .config import Settings
from .pipeline import Pipeline, RegisterOutcome, ReportOutcome

log = logging.getLogger("ddns.mqtt")


def build_client(settings: Settings) -> aiomqtt.Client:
    transport = settings.mqtt_transport.strip().lower()
    if transport not in {"tcp", "tls", "ws", "wss"}:
        raise ValueError(f"不支持的 MQTT 传输方式：{settings.mqtt_transport}")

    kwargs: dict[str, Any] = {
        "hostname": settings.mqtt_host,
        "port": settings.mqtt_port,
        "identifier": settings.mqtt_client_id,
        "transport": "websockets" if transport in {"ws", "wss"} else "tcp",
    }

    if settings.mqtt_username:
        kwargs["username"] = settings.mqtt_username
        kwargs["password"] = settings.mqtt_password

    if transport in {"ws", "wss"}:
        kwargs["websocket_path"] = settings.mqtt_ws_path

    if transport in {"tls", "wss"}:
        kwargs["tls_context"] = ssl.create_default_context()

    return aiomqtt.Client(**kwargs)


async def publish_json(client: aiomqtt.Client, topic: str, payload: dict[str, Any]) -> None:
    body = json.dumps(payload, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    await client.publish(topic, body, qos=1)
    log.debug("已发布 %s：%s", topic, payload.get("action", payload.get("ok")))


async def _reply(
    client: aiomqtt.Client,
    settings: Settings,
    outcome: RegisterOutcome | ReportOutcome,
) -> None:
    if isinstance(outcome, RegisterOutcome):
        if not outcome.client_id:
            return  # 连 client_id 都解析不出来，只留日志
        topic = f"{settings.register_ack_prefix.strip('/')}/{outcome.client_id}"
    else:
        if not outcome.client_id:
            return
        topic = f"{settings.result_topic_prefix.strip('/')}/{outcome.client_id}"
    await publish_json(client, topic, asdict(outcome))


async def run(settings: Settings, pipeline: Pipeline) -> None:
    prefix = settings.mqtt_topic_prefix.strip("/")
    up_topic = f"{prefix}/+"
    register_topic = settings.register_topic.strip("/")

    while True:
        try:
            async with build_client(settings) as client:
                await client.subscribe(up_topic, qos=1)
                await client.subscribe(register_topic, qos=1)
                log.info(
                    "MQTT 已连接 %s:%s（%s），订阅 %s 与 %s",
                    settings.mqtt_host,
                    settings.mqtt_port,
                    settings.mqtt_transport,
                    up_topic,
                    register_topic,
                )

                async for message in client.messages:
                    raw = message.payload
                    payload = raw.encode("utf-8") if isinstance(raw, str) else bytes(raw)
                    # pipeline 里有同步 sqlite 和 SDK 调用，丢到线程池避免堵住事件循环
                    outcome = await asyncio.to_thread(pipeline.handle, str(message.topic), payload)
                    log.debug(
                        "%s → %s %s",
                        message.topic,
                        outcome.action if isinstance(outcome, ReportOutcome) else "registered",
                        outcome.detail,
                    )
                    await _reply(client, settings, outcome)

        except aiomqtt.MqttError as exc:
            log.warning("MQTT 连接异常：%s，5 秒后重连", exc)
            await asyncio.sleep(5)
