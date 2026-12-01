from __future__ import annotations

import asyncio
import logging
import re
from pathlib import Path

from aiohttp import web

from .config import Settings

log = logging.getLogger("ddns.http")

# 更新包文件名只允许这些字符，挡住路径穿越；发布脚本产出的名字都在这个范围里
_UPDATE_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")

LATEST_MANIFEST = "latest.json"

SETTINGS: web.AppKey[Settings] = web.AppKey("settings", Settings)


def client_ip(request: web.Request, trust_proxy: bool) -> str:
    """取请求方地址。

    默认只看 TCP 对端，因为 X-Forwarded-For 是客户端可伪造的。前面挂了反代时
    才把 `TRUST_PROXY` 打开，取最左边那个（原始客户端）地址。
    """
    if trust_proxy:
        forwarded = request.headers.get("X-Forwarded-For", "")
        if forwarded:
            return forwarded.split(",")[0].strip()
    return request.remote or ""


def update_path(settings: Settings, name: str) -> Path | None:
    """把 /updates/<name> 映射成磁盘文件，名字非法或文件不存在时返回 None。"""
    if not _UPDATE_NAME.fullmatch(name):
        return None
    root = settings.updates_dir.resolve()
    path = (root / name).resolve()
    if path.parent != root or not path.is_file():
        return None
    return path


async def handle_ip(request: web.Request) -> web.Response:
    settings = request.app[SETTINGS]
    # 纯文本，客户端当 IP 源直接解析
    return web.Response(
        text=f"{client_ip(request, settings.trust_proxy)}\n",
        content_type="text/plain",
    )


async def handle_healthz(_: web.Request) -> web.Response:
    return web.Response(text="ok\n", content_type="text/plain")


async def handle_update_file(request: web.Request) -> web.StreamResponse:
    name = request.match_info["name"]
    path = update_path(request.app[SETTINGS], name)
    if path is None:
        raise web.HTTPNotFound()
    # 安装包文件名带版本号、内容永不变化，可以长期缓存；清单必须每次回源
    cache = "no-store" if name == LATEST_MANIFEST else "public, max-age=31536000, immutable"
    return web.FileResponse(path, headers={"Cache-Control": cache})


def make_app(settings: Settings) -> web.Application:
    app = web.Application()
    app[SETTINGS] = settings
    app.router.add_get("/ip", handle_ip)
    app.router.add_get("/healthz", handle_healthz)
    app.router.add_get("/updates/{name}", handle_update_file)
    return app


async def run(settings: Settings) -> None:
    runner = web.AppRunner(make_app(settings))
    await runner.setup()
    site = web.TCPSite(runner, settings.http_host, settings.http_port)
    await site.start()
    log.info(
        "HTTP 已监听 %s:%s（/ip、/healthz、/updates/*）",
        settings.http_host,
        settings.http_port,
    )
    try:
        await asyncio.Event().wait()
    finally:
        await runner.cleanup()
