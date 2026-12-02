# ddns-server

订阅客户端上报的出口 IP，按服务端声明的二级域名更新阿里云云解析的 A 记录。

## 它做什么

```
客户端 ──注册──▶ ddns/v1/register ──▶ 服务端
                                      │ 校验统一密码，回送二级域名 + 自建 IP 源
                                      ▼
客户端 ──上报──▶ ddns/v1/up/{rr} ──▶ 服务端
                                      │ 验签、判时间窗
                                      │ 查记录，值不同才调 API
                                      ▼
                                 阿里云云解析
服务端 ──回执──▶ ddns/v1/result/{client_id} ──▶ 客户端
```

- **统一密码**：服务端只配一个 `ACCESS_PASSWORD`，所有客户端填同一个，不用逐个登记、逐个发密钥
- **服务端声明域名**：`DOMAIN` 写在服务端，客户端只填记录前缀（`gw.office` → `gw.office.imussa.cn`）
- **自助注册**：客户端启动时注册一次，服务端回送二级域名和自建的 `/ip` 地址，顺带告诉它上次上报成没成
- **同名提示**：客户端带本机 `instance_id`，同一台机器重连不打扰；另一台机器用同名会收到提示，且原实例活跃时不会被顶掉
- **回执**：每条上报处理完都发结果，客户端界面直接显示改了还是没改
- **幂等**：每次上报都查一次阿里云的真实记录，值相同就跳过写入，不重复调更新接口

  本地记的 `last_ip` 只用于展示，不作为跳过依据。早先版本会先看本地值、相同就连查都不查，
  结果 dry-run 写进去的 IP 在切到真实环境后一直被当成「已更新」，客户端只能发心跳，
  解析从没被创建过。判断依据只能是被管对象本身。
- **只改 A 记录**：查询要求类型精确为 `A`，`rrkey_word` 的模糊结果会再按 `rr` 精确筛一遍

## 配置

只有一处：`.env`（参考 `.env.example`）。

```ini
MQTT_HOST=broker.example.com
MQTT_PORT=1883
DOMAIN=imussa.cn
ACCESS_PASSWORD=换成随机字符串
ALIYUN_ACCESS_KEY_ID=...
ALIYUN_ACCESS_KEY_SECRET=...
HTTP_PORT=8080
TRUST_PROXY=true
PUBLIC_BASE_URL=https://ddns.cloud.imussa.cn
```

`DOMAIN`、`ACCESS_PASSWORD` 是必填项，缺了会直接提示退出。不再需要 `clients.json`。

`PUBLIC_BASE_URL` 是客户端用的：注册应答里会带上 `{PUBLIC_BASE_URL}/ip`，客户端自动加进 IP 源，
默认那两个国外源（icanhazip / ident.me）在新装客户端里是关闭的。不配这个值客户端就得手填 IP 源。

## 运行

**开发**（从源码构建，挂载 src，默认 DRY_RUN）：

```bash
docker compose -f compose.dev.yaml up -d --build
docker compose -f compose.dev.yaml logs -f
```

**本地直接用 uv**（需要 Python ≥3.10）：

```bash
uv sync
uv run ddns-server run
```

`DRY_RUN=true` 时用内存后端，完全不碰阿里云，适合先验证 MQTT 链路。注册和回执照常工作，客户端能看到「已更新」的假结果。

## 部署到阿里云 ECS

镜像在阿里云 ACR：`registry.cn-beijing.aliyuncs.com/imussa/ddns-server`。
对外访问走 ECS 上已有的 traefik（外部网络 `compose_switch`），域名 `ddns.cloud.imussa.cn`。

**本地构建并推送**：

```bash
docker login registry.cn-beijing.aliyuncs.com
docker compose build
docker compose push
```

镜像名和 tag 由 `compose.yaml` 的 `image:` 决定，不用手写完整仓库地址。构建参数在
`compose.override.yaml` 里，Compose 会自动合并它——**这个文件不要传到 ECS**，那边只需要
`compose.yaml` 直接 pull 现成镜像。

**ECS 上拉起**（把 `compose.yaml` 和 `.env` 传上去）：

```bash
docker login registry.cn-beijing.aliyuncs.com
docker compose -f compose.yaml pull
docker compose -f compose.yaml up -d
docker compose -f compose.yaml ps
```

**ECS 上要确认的三件事**：

1. `.env` 填好 `DOMAIN`、`ACCESS_PASSWORD`、阿里云 AK/SK、MQTT 连接信息
2. `./data` 可写，SQLite 落在里面
3. `compose_switch` 网络和 traefik 已在跑（`docker network ls` 能看到）

安全组**不需要**为它开口：容器不映射任何端口，只通过 `compose_switch` 网络被 traefik 访问，对外由 traefik 的 80/443 承载。

**验证**：

```bash
curl https://ddns.cloud.imussa.cn/healthz   # ok
curl https://ddns.cloud.imussa.cn/ip        # 返回你的出口 IP
```

证书由 traefik 用 alidns DNS-01 自动签发，第一次访问可能要等几秒。`*.cloud.imussa.cn` 已经解析到 ECS，加号域名直接可用。

**安装包目录**：`compose.yaml` 把宿主机的 `./updates` 只读挂到容器的 `/app/updates`。
发版时 GitHub Actions 直接把 MSI、`.msi.sig`、`latest.json` scp 进来（见 `docs/design.md`
的发布流程），容器下一次请求就能读到，不用重启。

目录要事先建好，并且部署账号得能写：

```bash
mkdir -p /opt/ddns/updates   # 路径与 workflow 里的 ECS_UPDATES_DIR 保持一致
```

清单里的下载地址会改成 `https://ddns.cloud.imussa.cn/updates/…`，所以客户端即使是从
ECS 拿到清单，也会回 ECS 下安装包。

## HTTP 端点

对外都挂在 `https://ddns.cloud.imussa.cn` 下：

| 路径 | 用途 |
|---|---|
| `GET /ip` | 返回请求方的 TCP 对端地址，纯文本。可以填进客户端的 IP 源，替代 icanhazip 这类服务 |
| `GET /healthz` | 存活探针，容器 healthcheck 用 |

traefik 转发时对端会变成 traefik 的内网地址，所以生产环境要把 `.env` 里的 `TRUST_PROXY` 设成 `true`，
让 `/ip` 认 `X-Forwarded-For`。不挂反代（直接访问容器端口）时才该关掉。

## 命令

```bash
ddns-server run                  # 订阅并处理（默认）
ddns-server check gw.office         # 查看记录当前值
ddns-server set-ip gw.office 1.2.3.4  # 手工改记录，客户端失联时兜底
ddns-server events -n 20         # 最近的处理记录
```

域名来自 `DOMAIN` 配置，命令里只需要记录前缀。

## 阿里云权限

用 RAM 子账号，不要用主账号。最小策略（把域名换成自己的）：

```json
{
  "Version": "1",
  "Statement": [
    {
      "Effect": "Allow",
      "Action": ["alidns:DescribeDomainRecords", "alidns:UpdateDomainRecord", "alidns:AddDomainRecord"],
      "Resource": "*"
    }
  ]
}
```

## 开发

```bash
uv run pytest
uv run ruff check .
uv run ruff format --check .
uv run pyright
```

## 已知限制

- 只处理 A 记录，AAAA 未支持
- 只有 `/ip` 和 `/healthz`，还没有更新清单端点
- 还没做兜底巡检（客户端失联不告警）
- 注册消息里的密码走 MQTT 明文，等 broker 上了正式证书应切到 TLS
