from __future__ import annotations

import sqlite3
import threading
import time
from dataclasses import dataclass
from pathlib import Path

SCHEMA = """
CREATE TABLE IF NOT EXISTS client_state (
    client_id   TEXT PRIMARY KEY,
    instance_id TEXT,
    last_seq    INTEGER NOT NULL DEFAULT 0,
    last_ip     TEXT,
    last_seen   INTEGER,
    app_version TEXT
);

CREATE TABLE IF NOT EXISTS events (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    client_id TEXT,
    topic     TEXT,
    domain    TEXT,
    rr        TEXT,
    action    TEXT NOT NULL,
    old_ip    TEXT,
    new_ip    TEXT,
    detail    TEXT
);

CREATE INDEX IF NOT EXISTS idx_events_ts ON events(ts DESC);
"""


@dataclass(slots=True)
class ClientState:
    client_id: str
    instance_id: str | None = None
    last_seq: int = 0
    last_ip: str | None = None
    last_seen: int | None = None
    app_version: str | None = None


class Store:
    """处理流程跑在线程池里，所以连接要跨线程，并且用锁串行化。"""

    def __init__(self, path: Path) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        self._lock = threading.Lock()
        self._conn = sqlite3.connect(path, check_same_thread=False)
        self._conn.row_factory = sqlite3.Row
        with self._lock:
            self._conn.executescript(SCHEMA)
            self._migrate()
            self._conn.commit()

    def _migrate(self) -> None:
        """老库的 client_state 没有 instance_id，补上。"""
        columns = {row["name"] for row in self._conn.execute("PRAGMA table_info(client_state)")}
        if "instance_id" not in columns:
            self._conn.execute("ALTER TABLE client_state ADD COLUMN instance_id TEXT")

    def close(self) -> None:
        with self._lock:
            self._conn.close()

    def get_client(self, client_id: str) -> ClientState | None:
        with self._lock:
            row = self._conn.execute(
                "SELECT client_id, instance_id, last_seq, last_ip, last_seen, app_version "
                "FROM client_state WHERE client_id = ?",
                (client_id,),
            ).fetchone()

        if row is None:
            return None
        return ClientState(
            client_id=row["client_id"],
            instance_id=row["instance_id"],
            last_seq=row["last_seq"],
            last_ip=row["last_ip"],
            last_seen=row["last_seen"],
            app_version=row["app_version"],
        )

    def save_client(self, state: ClientState) -> None:
        with self._lock:
            self._conn.execute(
                """
                INSERT INTO client_state
                    (client_id, instance_id, last_seq, last_ip, last_seen, app_version)
                VALUES (?, ?, ?, ?, ?, ?)
                ON CONFLICT(client_id) DO UPDATE SET
                    instance_id = COALESCE(client_state.instance_id, excluded.instance_id),
                    last_seq = excluded.last_seq,
                    last_ip = excluded.last_ip,
                    last_seen = excluded.last_seen,
                    app_version = excluded.app_version
                """,
                (
                    state.client_id,
                    state.instance_id,
                    state.last_seq,
                    state.last_ip,
                    state.last_seen,
                    state.app_version,
                ),
            )
            self._conn.commit()

    def claim_client(
        self,
        client_id: str,
        instance_id: str,
        app_version: str,
        now: int,
        conflict_seconds: int,
    ) -> str:
        """登记客户端。返回同名冲突的提示文案，空串表示没有冲突。

        同一个 instance_id 重连算自己；原实例超过 conflict_seconds 没动静算已退出，
        允许新实例接管；否则只提醒改名，不覆盖原实例，免得两台机器来回顶。
        """
        with self._lock:
            row = self._conn.execute(
                "SELECT instance_id, last_seen FROM client_state WHERE client_id = ?",
                (client_id,),
            ).fetchone()

            if row is None:
                self._conn.execute(
                    "INSERT INTO client_state (client_id, instance_id, last_seen, app_version) "
                    "VALUES (?, ?, ?, ?)",
                    (client_id, instance_id, now, app_version),
                )
                self._conn.commit()
                return ""

            known = row["instance_id"]
            last_seen = row["last_seen"]
            stale = last_seen is None or now - last_seen >= conflict_seconds

            if known == instance_id or stale:
                self._conn.execute(
                    "UPDATE client_state SET instance_id = ?, last_seen = ?, app_version = ? "
                    "WHERE client_id = ?",
                    (instance_id, now, app_version, client_id),
                )
                self._conn.commit()
                return ""

            self._conn.execute(
                "UPDATE client_state SET last_seen = ?, app_version = ? WHERE client_id = ?",
                (now, app_version, client_id),
            )
            self._conn.commit()
            minutes = max(0, (now - last_seen) // 60) if last_seen is not None else 0
            when = "刚才" if minutes == 0 else f"{minutes} 分钟前"
            return f"该名称已被另一台机器占用（{when}还活跃），建议换个客户端名称"

    def add_event(
        self,
        *,
        client_id: str | None,
        topic: str,
        domain: str | None,
        rr: str | None,
        action: str,
        old_ip: str | None = None,
        new_ip: str | None = None,
        detail: str = "",
    ) -> None:
        with self._lock:
            self._conn.execute(
                """
                INSERT INTO events
                    (ts, client_id, topic, domain, rr, action, old_ip, new_ip, detail)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    int(time.time()),
                    client_id,
                    topic,
                    domain,
                    rr,
                    action,
                    old_ip,
                    new_ip,
                    detail,
                ),
            )
            self._conn.commit()

    def recent_events(self, limit: int = 20) -> list[sqlite3.Row]:
        with self._lock:
            return self._conn.execute(
                "SELECT * FROM events ORDER BY id DESC LIMIT ?", (limit,)
            ).fetchall()

    def last_event_for(self, client_id: str) -> sqlite3.Row | None:
        """注册应答里带上一次上报结果，客户端一打开就能看到上次成没成。
        注册本身不算上报结果，要排除掉，否则每次注册都会把自己当成「上次结果」。"""
        with self._lock:
            return self._conn.execute(
                "SELECT * FROM events WHERE client_id = ? AND action != 'registered' "
                "ORDER BY id DESC LIMIT 1",
                (client_id,),
            ).fetchone()
