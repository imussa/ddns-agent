from __future__ import annotations

from pathlib import Path

from pydantic_settings import BaseSettings, SettingsConfigDict


class Settings(BaseSettings):
    model_config = SettingsConfigDict(env_file=".env", env_file_encoding="utf-8", extra="ignore")

    # MQTT
    mqtt_host: str = "127.0.0.1"
    mqtt_port: int = 1883
    mqtt_username: str = ""
    mqtt_password: str = ""
    mqtt_transport: str = "tcp"  # tcp | tls | ws | wss
    mqtt_ws_path: str = "/mqtt"
    mqtt_client_id: str = "ddns-server"

    # HTTP（/ip、/healthz）
    http_host: str = "0.0.0.0"
    http_port: int = 8080
    # 前面挂反代时才打开，否则 X-Forwarded-For 可以伪造
    trust_proxy: bool = False
    # 对外基地址，注册时下发给客户端当 IP 源（{base}/ip）；留空就不下发
    public_base_url: str = ""
    # 更新包目录：latest.json + 安装包，由发布脚本塞进去，容器里挂卷
    updates_dir: Path = Path("updates")

    # 主题
    mqtt_topic_prefix: str = "ddns/v1/up"  # 上报：{prefix}/{rr}
    register_topic: str = "ddns/v1/register"  # 注册：客户端 → 服务端
    register_ack_prefix: str = "ddns/v1/register/ack"  # 注册应答：服务端 → {prefix}/{client_id}
    result_topic_prefix: str = "ddns/v1/result"  # 上报结果：服务端 → {prefix}/{client_id}

    # 阿里云
    aliyun_access_key_id: str = ""
    aliyun_access_key_secret: str = ""
    aliyun_endpoint: str = "alidns.aliyuncs.com"

    # 业务
    domain: str = ""  # 服务端声明的二级域名，如 imussa.cn
    access_password: str = ""  # 全局统一密码，客户端注册与签名共用
    database_path: Path = Path("data/ddns.db")
    record_ttl: int = 600
    create_missing: bool = True
    max_clock_skew_seconds: int = 300
    # 同名注册时，原实例多久没动静就算已退出、允许接管
    instance_conflict_seconds: int = 600
    # 打开后只打日志，不真正调用阿里云
    dry_run: bool = False

    def missing_required(self) -> list[str]:
        """返回缺失的必填项，供启动时给出明确提示。"""
        missing = []
        if not self.domain.strip():
            missing.append("DOMAIN（服务端声明的二级域名，例如 imussa.cn）")
        if not self.access_password.strip():
            missing.append("ACCESS_PASSWORD（客户端注册用的统一密码）")
        return missing
