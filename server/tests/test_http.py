from __future__ import annotations

import asyncio
import json
from pathlib import Path

from aiohttp.test_utils import TestClient, TestServer

from ddns_server.config import Settings
from ddns_server.http import make_app, update_path


def make_settings(
    tmp_path: Path, *, trust_proxy: bool = False, updates_dir: Path | None = None
) -> Settings:
    return Settings(
        domain="imussa.cn",
        access_password="test-password",
        database_path=tmp_path / "db.sqlite",
        trust_proxy=trust_proxy,
        updates_dir=updates_dir or tmp_path / "updates",
    )


def test_ip_returns_peer_address(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get("/ip")
            assert response.status == 200
            assert (await response.text()).strip() == "127.0.0.1"

    asyncio.run(scenario())


def test_ip_ignores_forwarded_header_by_default(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get("/ip", headers={"X-Forwarded-For": "1.2.3.4"})
            assert (await response.text()).strip() == "127.0.0.1"

    asyncio.run(scenario())


def test_ip_uses_forwarded_header_when_trusted(tmp_path: Path) -> None:
    settings = make_settings(tmp_path, trust_proxy=True)

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get("/ip", headers={"X-Forwarded-For": "1.2.3.4, 10.0.0.1"})
            assert (await response.text()).strip() == "1.2.3.4"

    asyncio.run(scenario())


def test_healthz(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get("/healthz")
            assert response.status == 200
            assert (await response.text()).strip() == "ok"

    asyncio.run(scenario())


MANIFEST = {
    "version": "0.1.1",
    "notes": "修了几个问题",
    "pub_date": "2026-11-30T15:00:00Z",
    "platforms": {
        "windows-x86_64": {
            "signature": "sig",
            "url": "https://ddns.cloud.imussa.cn/updates/ddns-agent_0.1.1_x64-setup.exe",
        }
    },
}


def test_updates_serves_manifest(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)
    settings.updates_dir.mkdir()
    (settings.updates_dir / "latest.json").write_text(json.dumps(MANIFEST), encoding="utf-8")

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get("/updates/latest.json")
            assert response.status == 200
            # 清单必须每次回源，否则发了新版客户端还看老版本
            assert response.headers["Cache-Control"] == "no-store"
            assert (await response.json())["version"] == "0.1.1"

    asyncio.run(scenario())


def test_updates_serves_installer_with_long_cache(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)
    settings.updates_dir.mkdir()
    name = "ddns-agent_0.1.1_x64-setup.exe"
    (settings.updates_dir / name).write_bytes(b"MZ-fake")

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            response = await client.get(f"/updates/{name}")
            assert response.status == 200
            assert await response.read() == b"MZ-fake"
            assert response.headers["Cache-Control"].startswith("public")

    asyncio.run(scenario())


def test_updates_missing_file_returns_404(tmp_path: Path) -> None:
    # 目录都没建，等同线上还没发过版
    settings = make_settings(tmp_path)

    async def scenario() -> None:
        async with TestClient(TestServer(make_app(settings))) as client:
            assert (await client.get("/updates/latest.json")).status == 404

    asyncio.run(scenario())


def test_update_path_rejects_bad_names(tmp_path: Path) -> None:
    settings = make_settings(tmp_path)
    settings.updates_dir.mkdir()
    (settings.updates_dir / "latest.json").write_text("{}", encoding="utf-8")
    (tmp_path / "secret.txt").write_text("x", encoding="utf-8")

    assert update_path(settings, "latest.json") is not None
    for name in ["../secret.txt", "..", "sub/latest.json", "", ".hidden", "a b.txt"]:
        assert update_path(settings, name) is None, name
