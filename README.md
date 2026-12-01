# ddns

[![CI](https://github.com/imussa/ddns-agent/actions/workflows/ci.yml/badge.svg)](https://github.com/imussa/ddns-agent/actions/workflows/ci.yml)

自用的 DDNS 工具：桌面客户端采集出口 IP，经 MQTT 上报，服务端收到后更新阿里云域名解析。

## 组成

| 目录 | 内容 | 状态 |
|---|---|---|
| `docs/` | 设计文档 | [design.md](docs/design.md) |
| `agent/` | 桌面客户端，Tauri 2 + React 18 + Rust | 界面 / 托盘 / MQTT / IP 采集与上报 |
| `server/` | 服务端，Python + uv | MQTT 订阅 / 验签 / 阿里云解析更新 |

## 当前进度

已完成：窗口与托盘、配置持久化、MQTT 连接、出口 IP 采集（多源交叉校验）、变更即上报与心跳、
自助注册（统一密码 + 同名提示）、服务端验签与阿里云 A 记录更新、处理结果回执、
`check` / `set-ip` / `events` 命令行、服务端 `/ip` 与 `/healthz` 端点、
客户端在线更新（GitHub Releases 托管 + minisign 签名校验）。

未开始：告警推送、兜底巡检、DPAPI 凭据加密、开机自启、下行 `check` 命令。
