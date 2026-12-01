from __future__ import annotations

import logging

from alibabacloud_alidns20150109 import models as alidns_models
from alibabacloud_alidns20150109.client import Client
from alibabacloud_tea_openapi import models as open_api_models

from .config import Settings
from .dns import RecordInfo

log = logging.getLogger("ddns.alidns")

RECORD_TYPE = "A"
PAGE_SIZE = 500


class AliyunDns:
    """阿里云云解析的最小封装：只做 A 记录的查、改、增。"""

    def __init__(self, settings: Settings) -> None:
        if not settings.aliyun_access_key_id or not settings.aliyun_access_key_secret:
            raise ValueError("缺少 ALIYUN_ACCESS_KEY_ID / ALIYUN_ACCESS_KEY_SECRET")

        config = open_api_models.Config(
            access_key_id=settings.aliyun_access_key_id,
            access_key_secret=settings.aliyun_access_key_secret,
        )
        config.endpoint = settings.aliyun_endpoint
        self._client = Client(config)

    def get_record(self, domain: str, rr: str) -> RecordInfo | None:
        request = alidns_models.DescribeDomainRecordsRequest(
            domain_name=domain,
            rrkey_word=rr,
            type=RECORD_TYPE,
            page_size=PAGE_SIZE,
        )
        response = self._client.describe_domain_records(request)
        body = response.body
        records = None
        if body is not None and body.domain_records is not None:
            records = body.domain_records.record

        # rrkey_word 是模糊匹配，必须再按 rr 精确筛一遍
        for record in records or []:
            if record.rr == rr and record.type == RECORD_TYPE:
                return RecordInfo(
                    record_id=record.record_id or "",
                    domain=domain,
                    rr=record.rr or rr,
                    value=record.value or "",
                    ttl=record.ttl or 0,
                )
        return None

    def update_record(self, record: RecordInfo, ip: str, ttl: int) -> None:
        log.info("阿里云更新 %s/%s：%s → %s", record.domain, record.rr, record.value, ip)
        request = alidns_models.UpdateDomainRecordRequest(
            record_id=record.record_id,
            rr=record.rr,
            type=RECORD_TYPE,
            value=ip,
            ttl=ttl,
        )
        self._client.update_domain_record(request)

    def add_record(self, domain: str, rr: str, ip: str, ttl: int) -> None:
        log.info("阿里云新增 %s/%s → %s", domain, rr, ip)
        request = alidns_models.AddDomainRecordRequest(
            domain_name=domain,
            rr=rr,
            type=RECORD_TYPE,
            value=ip,
            ttl=ttl,
        )
        self._client.add_domain_record(request)
