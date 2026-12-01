from __future__ import annotations

from dataclasses import dataclass, replace
from typing import Protocol


@dataclass(frozen=True, slots=True)
class RecordInfo:
    record_id: str
    domain: str
    rr: str
    value: str
    ttl: int


class DnsBackend(Protocol):
    def get_record(self, domain: str, rr: str) -> RecordInfo | None: ...

    def update_record(self, record: RecordInfo, ip: str, ttl: int) -> None: ...

    def add_record(self, domain: str, rr: str, ip: str, ttl: int) -> None: ...


class MemoryBackend:
    """测试替身，也用于 dry-run 之外的手工验证。"""

    def __init__(self, records: dict[tuple[str, str], RecordInfo] | None = None) -> None:
        self.records: dict[tuple[str, str], RecordInfo] = dict(records or {})
        self.calls: list[tuple[str, str, str]] = []

    def get_record(self, domain: str, rr: str) -> RecordInfo | None:
        self.calls.append(("get", f"{domain}/{rr}", ""))
        return self.records.get((domain, rr))

    def update_record(self, record: RecordInfo, ip: str, ttl: int) -> None:
        self.calls.append(("update", f"{record.domain}/{record.rr}", ip))
        self.records[(record.domain, record.rr)] = replace(record, value=ip, ttl=ttl)

    def add_record(self, domain: str, rr: str, ip: str, ttl: int) -> None:
        self.calls.append(("add", f"{domain}/{rr}", ip))
        self.records[(domain, rr)] = RecordInfo(
            record_id=f"new-{domain}-{rr}", domain=domain, rr=rr, value=ip, ttl=ttl
        )
