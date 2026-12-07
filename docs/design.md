# DDNS 工具设计文档

版本 v0.3 · 2026-11-29

> v0.3 变更：去掉 per-client 密钥和域名白名单，改成服务端统一密码 + 客户端自助注册；
> 二级域名由服务端声明、注册时下发给客户端，客户端只填记录前缀；服务端处理完发回执，客户端界面直接可见。

> v0.2 变更：客户端由 Windows 服务改为 Tauri 托盘桌面程序；出口 IP 源改为可插拔；新增配置热重载与在线更新；目标域名改由客户端上报、服务端白名单校验。

## 1. 背景

公司宽带是动态公网 IPv4，光猫重启或重拨后地址会变。公司的内网入口服务在这个出口后面，外网访问依赖域名解析指向当前 IP。以前用手工脚本同步，后来内网服务器被禁止访问公网，这条路断了。现在有一台常开、有管理员权限的 Windows 工作电脑，能出公网，且与那个入口是同一个出口。

目标：IP 变化后尽快把阿里云 A 记录改对；能在外网触发检查、查看状态；配置项（MQTT 地址、IP 源、目标域名）可以在界面上改，不用重新编译；客户端能在线自更新。

非目标：不解决端口映射失效；不解决 CGNAT；不做多出口探测（当前网络是单出口）；v1 不做服务端 Web UI。

## 2. 架构

```
        (公司内网)
  ┌──────────────────────────┐
  │ Windows 工作电脑          │
  │  ddns-agent (Tauri 托盘)  │
  │   ├─ UI  (React)         │
  │   └─ Core (Rust)         │
  └─────┬──────────┬─────────┘
        │ WSS/443  │ HTTPS/443
        ▼          ▼
  ┌───────────────────────────┐        ┌──────────────┐
  │ 阿里云 ECS                 │───────▶│ 阿里云云解析  │
  │  EMQX (8084 → 443)        │  SDK   │  A 记录      │
  │  ddns-server              │        └──────────────┘
  │   MQTT + aiohttp          │
  │   /ip  /healthz           │
  └───────────────────────────┘
```

链路：

1. 客户端启动时先注册（`ddns/v1/register`），服务端回送二级域名和上次上报结果
2. agent 的 Core 按配置的间隔（默认 30s）请求 IP 源，拿到出口 IP
3. IP 与上次上报不同 → 立即通过 MQTT 发布到 `ddns/v1/up/{rr}`
4. server 验签、判时间窗、查当前记录，必要时调阿里云 API 更新
5. server 把处理结果发到 `ddns/v1/result/{client_id}`，客户端界面显示
6. server 更新后做一次公网侧 TCP 可达性探测并记录
7. 客户端启动时和每 24 小时检查一次 `/updates/latest.json`，有新版提示更新

## 3. 关键决策

### D1 比对职责放在服务端

客户端只回答「我的出口 IP 是什么」，不查 DNS。原因：记录的当前值只有服务端能准确拿到（`DescribeDomainRecords`）。客户端查 DNS 要同时处理 TTL 缓存、分裂视图、600s 冷却三个问题，复杂度远大于收益。

### D2 出口 IP 源可插拔，但必须交叉校验

IP 源做成 provider 列表，可在 UI 里增删排序，支持 `self`（ECS 的 `/ip`）、`ipify`、`ip.sb`、`cloudflare-trace`、自定义 URL。默认只用 `self`。

无论配了几个，**每次采集至少取两个不同源**，结果不一致时拒绝上报并告警。原因：公司网络里可能有透明代理，第三方 API 返回的是代理出口而不是真实 NAT 出口，把那个地址写进解析会直接导致内网不可达，而且症状极像「解析没更新」，极难排查。

### D3 客户端是 Tauri 托盘应用

界面负责配置、状态展示、手动触发、更新；Core 负责采集、上报、重连。Core 不持有任何 UI 状态，只读 `Arc<RwLock<Config>>`，所以将来若要拆成独立服务，只需换外壳。

形态约束要认：托盘程序依赖登录会话，Windows 更新重启后若停在登录界面则不会运行。缓解方式：开机自启（设置页开关，写 `HKCU\...\Run` 并带 `--autostart`，启动只留托盘）+ 建议设置自动登录；服务端侧有「客户端失联」告警兜底。

### D4 配置外置、单一事实源、可热重载

配置存 JSON（抄 cc-switch 的 SSOT 做法），UI 编辑后写文件并触发 Core 重载，**不重启进程**。凭据字段用 Windows DPAPI 加密后存盘，明文只在内存里。

这条是 v0.1 的缺陷修正：把 MQTT 地址、IP 源、目标域名写进代码或安装参数，等于每次变更都要重新发版。

### D5 密钥集中，客户端零云凭据

阿里云 AK/SK 只在服务端。客户端只持有 MQTT 凭据和一个统一密码，且加密落盘。客户端跑在别人管理的机器上，凭据泄露不可控。

### D6 上报不保留，状态可保留

`ip` 主题绝不能设 retained —— broker 或服务端重启会把旧 IP 重放回来。`status` 主题用 retained + LWT 表示在线状态，但它只承载 `online` / `offline`，不参与 IP 逻辑。

### D7 变更即发 + 周期心跳

IP 变化立即发布；无变化时每 5 分钟发一次同值心跳，只用于服务端更新 `last_seen`。服务端幂等，重复值不触碰阿里云 API。

### D8 域名由服务端声明，主题只带记录前缀

原先客户端填完整域名、服务端配白名单，两边各存一份真相。实际用下来这套配置反人类：
每加一台机器要在服务端登记密钥和白名单，再把密钥抄到客户端，白名单还得写成
`"example.com/office"` 这种拼字符串的形式。

改成：服务端在 `DOMAIN` 里声明自己负责的二级域名（`imussa.cn`），客户端只填记录前缀
（`gw.office`），拼出 `gw.office.imussa.cn`。白名单随之取消——域名已经被钉死在服务端，
客户端填什么都出不了这个域。

代价是授权不再落到 broker 层（主题里没有域名了），改由统一密码兜住。自己用的工具，
这个取舍可以接受：知道密码就能改这个域下的任意记录，不知道就一条都改不了。

### D9 在线更新走服务端静态托管

`/updates/latest.json` + 安装包都放在 ECS，用 tauri-plugin-updater 的静态 JSON 端点，minisign 签名校验。不用 GitHub Releases（公司网络访问不稳），也不额外上 OSS（少一个依赖）。

安装包只有 MSI 一种，per-user 装到 `%LOCALAPPDATA%`，装和更新都不需要管理员权限，不弹 UAC。
不再出 NSIS：两套安装器维护两套自升级路径，收益为零。

### D10 MQTT 地址填域名，不填 IP

以后换 EMQX 只改解析指向，客户端无需改动。「客户端连不上又去不了公司改配置」是这个工具最不该出现的状态，而在线更新和远程改配置都救不了它，只有「地址恒定、指向可变」能救。

## 4. 协议

### 4.1 主题

| 方向 | 主题 | QoS | Retain |
|---|---|---|---|
| 注册 | `ddns/v1/register` | 1 | 否 |
| 注册应答 | `ddns/v1/register/ack/{client_id}` | 1 | 否 |
| 上行 | `ddns/v1/up/{rr}` | 1 | 否 |
| 回执 | `ddns/v1/result/{client_id}` | 1 | 否 |
| 下行 | `ddns/v1/down/{client_id}` | 1 | 否 |
| 状态 | `ddns/v1/status/{client_id}` | 1 | 是（LWT） |

域名不进主题：服务端只认 `DOMAIN` 一个域，主题里再带一遍只会带来不一致。
`rr` 允许含点（`gw.office`），所以订阅用单层通配 `ddns/v1/up/+`。

`client_id` 会进主题，所以限制成 `[A-Za-z0-9][A-Za-z0-9._-]{0,63}`，不允许 `/` 和通配符。

ACL：服务端账号 `sub ddns/v1/up/+`、`sub ddns/v1/register`、`pub ddns/v1/register/ack/+`、`pub ddns/v1/result/+`；
客户端账号 `pub ddns/v1/register`、`pub ddns/v1/up/+`、`sub ddns/v1/register/ack/{自己的 id}`、`sub ddns/v1/result/{自己的 id}`。

### 4.2 上行 payload

```json
{
  "v": 1,
  "client_id": "company-win",
  "ip": "1.2.3.4",
  "src": "self",
  "observed_at": 1764075600,
  "seq": 42,
  "heartbeat": false,
  "app_version": "0.3.0",
  "sig": "hex(hmac_sha256(password, '1|company-win|imussa.cn|gw.office|1.2.3.4|1764075600|42'))"
}
```

规范化字符串是 `v|client_id|domain|rr|ip|observed_at|seq`，其中 `domain` 是服务端注册时下发的值。
`seq` 单调递增，服务端记录每个客户端期望值。`observed_at` 允许 ±300s 偏差，`app_version` 用于统计版本分布。

服务端不再检查 `client_id` 是否预先登记——统一密码验签通过即放行。`seq` 回退只记 WARN 不拒绝，
因为客户端可能重置了本地状态，而时间窗已经挡住了真正的重放。

### 4.3 注册

```json
{"client_id": "company-win", "password": "...", "instance_id": "18d3c1f2a9b-2c4", "app_version": "0.3.0"}
```

服务端校验密码后回到 `ddns/v1/register/ack/{client_id}`：

```json
{
  "v": 1, "ok": true, "client_id": "company-win", "domain": "imussa.cn",
  "warning": "", "detail": "注册成功",
  "last": {"ok": true, "action": "updated", "ip": "1.2.3.4", "at": 1764075600, "detail": "1.1.1.1 → 1.2.3.4"},
  "ip_source": "https://ddns.cloud.imussa.cn/ip"
}
```

- `domain`：客户端据此拼出完整记录名，并用于后续签名
- `warning`：同名客户端提示，非空时客户端界面显示黄条，但仍允许使用
- `last`：上一次上报结果，客户端一打开就知道上次成没成
- `ip_source`：服务端自己的 `/ip` 地址，客户端自动插到 IP 源列表最前面并落盘，不用手填
- 密码错误时 `ok=false`，客户端停止启动采集——重试没有意义

`instance_id` 是客户端首次启动生成、写进 config.json 的持久标识，用来区分两种「同名」：
同一台机器重启（instance 相同，静默通过）和另一台机器用了同一个名字（instance 不同）。
后者在原实例 10 分钟内仍活跃时只提示、不接管，避免两台机器互相顶掉 `last_ip` 和 `seq`；
原实例超过 10 分钟没动静则视为已退出，允许新实例接管。

代价：密码在注册消息里是明文。现在 broker 还开着 1883 明文端口，这层本来就透明；
等上了正式证书切到 TLS，这条通道才有实际保护。

### 4.4 下行 payload

```json
{"v": 1, "cmd": "check", "nonce": "b7c1e0a9", "ts": 1764075600}
```

客户端维护最近 32 个 nonce 的环形缓冲，重复即丢弃。`check` 语义：立即执行一次采集与比对，不受间隔约束。

## 5. 客户端

### 5.1 进程结构

```
ddns-agent (Tauri 2)
├─ UI     React 18 + TS + Vite + Tailwind（抄 cc-switch 的前端结构）
└─ Core   Rust + tokio
   ├─ config    读 JSON、DPAPI 解密、热重载
   ├─ probe     IP 源 provider 链 + 交叉校验
   ├─ reporter  变更检测、seq 管理、本地状态落盘
   ├─ mqtt      rumqttc，WSS/443，重连退避，LWT
   ├─ frp       隧道配置 → 渲染 frpc.toml
   ├─ frpc      frpc 子进程（job object 绑定）
   └─ updater   检查 /updates/latest.json
```

UI 与 Core 之间用 Tauri command + event 通信：UI 调 `save_config` / `trigger_check`，Core 推 `state_changed` / `log` 事件给 UI。

### 5.2 Core 主循环

```
on start:
  加载配置（解密凭据）
  读状态文件 (last_ip, last_seq)
  连接 MQTT，订阅读自己的 ack / result 主题
  发注册 → 等应答，拿 domain 和 warning
  loop (每 check_interval):
    ip = probe()            # 至少两源，不一致则告警跳过本轮
    if ip 变了 或 now >= last_beat + heartbeat:
        publish(ip)         # 签名用注册拿到的 domain
        last_ip, last_beat = ip, now
  收到 result 回执 → 更新界面上的「服务端确认」
  收到 ConfigReload → 应用新配置（必要时重新注册）
  收到 cmd.check   → 唤醒立即执行一轮
```

- 采集失败不退出：连续失败记 WARN，退避上限 5 分钟。
- 上报成功后把 `last_ip` / `last_seq` 落盘，重启不重复发。
- 修改 MQTT 地址后 Core 主动断开重连，不需要重启进程。

### 5.3 界面

五个页面，不做多余的：

- **主页**：当前出口 IP（及各源结果）、目标记录（注册后显示的完整域名）、最后上报时间、下次检查倒计时、MQTT 连接状态、服务端注册状态、服务端回执、最近事件
- **隧道**：frpc 启停与状态，frps 地址/端口/协议/令牌，隧道列表（名称、类型、本机端口、远程端口或域名），可打开生成的 `frpc.toml` 对照
- **设置**：按职责分三块
  - **MQTT 连接**：host / port / transport / path / 账号 / 密码，配「测试连接」——用带后缀的临时 client id 连一次就断，只回答「网络通不通、账号对不对」，不碰正在跑的连接
  - **客户端与记录**：客户端名称、访问密码、记录前缀，配「注册」——验证统一密码并取回二级域名和 IP 源；结果连同同名警告、上次上报一起显示
  - **上报**：检查间隔、心跳间隔、IP 源列表，配「立即采集」「保存并开始」「停止」
- **日志**：滚动，可调级别
- **关于**：版本、检查更新、签名公钥指纹

托盘：点图标（左右键都行）弹出无边框面板——连接状态、目标记录、上次上报，加「打开主界面 / 重连 / 退出」。
面板是独立 WebView（`tray-panel.html`），贴着图标右下角弹出、失焦自动收起，不用系统原生菜单。
关闭窗口默认最小化到托盘。

### 5.4 frp 内网穿透

不自己实现 frp 协议：yamux 多路复用、TLS、KCP/QUIC 这些重写既做不到兼容，也没必要。
客户端把官方 `frpc.exe` 当 sidecar 打包，只补 frpc 本身没有的三件事。

- **配置由页面生成**：隧道存 `frp.json`，保存时渲染成 `frpc.toml`。手写模板而不是走序列化库，
  字段顺序和注释由代码定死，用户打开文件就能对照 frp 文档改。
- **进程随应用起停**：frpc 以子进程运行，`CREATE_NO_WINDOW` 拉起（否则每次启动闪一下黑框），
  stdout/stderr 逐行转进日志面板。启动前先做一遍静态校验（地址、端口、重名、缺字段），
  把能自己发现的问题挡在前面，而不是让用户去读 frpc 的报错。
- **不留孤儿进程**：`frpc.exe` 绑进一个 `KILL_ON_JOB_CLOSE` 的 job object。应用哪怕被任务管理器
  强杀，系统关掉 job 句柄时也会连带杀掉 frpc——否则下次启动会有两个 frpc 抢同一个 proxy 名，
  一个连上、一个报冲突。正常退出路径上再显式 kill 一次。

几个已知代价：

- `frpc.exe` 约 17 MB，MSI 从 2.9 MB 涨到 10 MB 上下。二进制不进仓库，`scripts/fetch-frpc.ps1`
  按固定版本 + sha256 下载，CI 和本地都跑它。
- Windows Defender 把 frpc 报成 `PUA:Win32/FRProxy`。这是 frp 的老问题，不是某个版本的误报；
  要把安装目录加进「病毒和威胁防护 → 排除项」，否则 frpc 会被拦下不执行。
- 改完配置目前是重启 frpc（会断一下）。frpc 支持 `reload` 热重载，等隧道用稳了再说。

**版本兼容性**（2026-12-07 实测）：公司那台 frps 是 0.51.3，客户端内嵌的是 0.72.0，差 21 个
小版本。用 Go 从源码分别编出两版 Linux 二进制，在 WSL 里对拷验证：

| 项目 | 结果 |
|---|---|
| TCP 隧道 | frps 记 `new proxy [x] type [tcp] success`，访问远程端口返回 200 |
| HTTP 隧道 | 需要 frps 配 `vhost_http_port`，配好后按 Host 路由返回 200 |
| `[auth] token` 新写法 | 0.51.3 认，认证通过 |
| `[transport.tls] enable` | 0.51.3 认，TLS 通道正常建立 |

所以不用为了兼容把 frpc 钉在 0.51.3（那还得退回 INI 配置格式）。真正决定 HTTP 类型能不能
用的是服务端有没有开 `vhost_http_port`，那是 frps 侧的事，界面上填了域名也救不回来。

## 6. 服务端

### 6.1 处理流水线

```
recv register
  → 校验密码（constant-time 比较）
  → 登记 client_id + instance_id，判定同名冲突
  → 回送 domain + 上一次上报结果

recv ip msg
  → 解析主题里的 rr；域名用服务端 DOMAIN，不信客户端的
  → 验签（constant-time 比较，密钥是统一密码）
  → 校验 IP 合法性：IPv4 且为全局单播
      排除 10/8、172.16/12、192.168/16、127/8、
           169.254/16、100.64/10、0.0.0.0/8、224/4 及以上
  → 校验 observed_at 在 ±5min 内（seq 回退只记 WARN）
  → DescribeDomainRecords 取当前 RR 值
      等于新 IP？→ 更新本地状态，回执 skipped，结束
  → UpdateDomainRecord(RR, A, ip, TTL=600)
  → 写 audit event
  → 发回执到 ddns/v1/result/{client_id}
  → 异步 TCP probe: connect(rr.domain:probe_port)，5s 超时
```

### 6.2 兜底巡检

上报路径已经每次都核对阿里云真实记录，所以这里只剩失联判断：

- `now - last_seen > 15min` → 告警「客户端失联」
- 最近一次 probe 失败 → 告警「端口不可达」，与「IP 没更新」区分开

### 6.3 手动兜底

客户端挂了或者网络疯掉的时候，必须留逃生口：

```
ddns-server set-ip gw.office 1.2.3.4 --reason "manual"
```

域名来自 `DOMAIN` 配置，命令里只写记录前缀。走同一条更新流水线，写审计。

### 6.4 静态端点

已实现（aiohttp，和 MQTT 跑在同一进程）：

- `GET /ip`：返回请求方的 TCP 对端地址，纯文本，供客户端当低成本 IP 源
- `GET /healthz`：存活探针，给容器 healthcheck 用
- `GET /updates/latest.json`：更新清单，`Cache-Control: no-store`
- `GET /updates/<文件名>`：安装包本体，文件名带版本号，长缓存

`X-Forwarded-For` 默认不认（可伪造），前面挂了反代才把 `TRUST_PROXY` 打开。

更新包目录由 `UPDATES_DIR` 指定（容器里是 `/app/updates`，compose 只读挂载宿主的 `server/updates`）。
文件名只放行 `[A-Za-z0-9._-]`，路径穿越直接 404；目录不存在时也返回 404，等同「还没发过版」。

### 6.5 状态存储

SQLite 单文件（挂卷）：

- `client_state(client_id PK, instance_id, last_ip, last_seq, last_seen, app_version)`
- `events(id, ts, client_id, topic, domain, rr, action, old_ip, new_ip, detail)`

`action` 取值：`created` / `updated` / `skipped` / `rejected` / `failed` / `registered`。
`registered` 不算上报结果，查「上次结果」时要排除掉。

## 7. 安全

| 项 | 做法 |
|---|---|
| 传输 | MQTT 走 TLS；HTTP 走 443 + TLS（当前 broker 仍是 1883 明文，待切） |
| Broker 认证 | 共享账号 + 统一密码，禁用匿名 |
| 主题 ACL | 见 4.1 |
| 消息完整性 | 统一密码做 HMAC-SHA256 |
| 客户端凭据 | Windows DPAPI 加密落盘（尚未实现，当前明文） |
| 更新包 | minisign 签名，公钥内置，私钥离线保存 |
| 阿里云凭据 | RAM 子账号，只给该域名记录的更新与查询 |
| 域名约束 | 服务端 `DOMAIN` 写死，客户端只能提供前缀，出不了这个域 |
| 地址校验 | 拒绝一切非全局单播地址 |
| 抗重放 | observed_at 时间窗 + seq 记录（回退只告警） |

EMQX 上线前必须做：改掉 18083 控制台默认口令、关掉 1883 明文公网监听（只留 8883 和 8084/443）。

## 8. 配置

客户端配置 `%APPDATA%\com.shazh.ddnsagent\config.json`：

```jsonc
{
  "clientId": "company-win",
  "autoConnect": true,
  "autoReport": true,
  "topicPrefix": "ddns/v1/up",
  "registerTopic": "ddns/v1/register",
  "registerAckPrefix": "ddns/v1/register/ack",
  "resultTopicPrefix": "ddns/v1/result",
  "password": "<与服务端 ACCESS_PASSWORD 一致>",
  "instanceId": "18d3c1f2a9b-2c4",
  "target": { "rr": "gw.office" },
  "checkIntervalSecs": 120,
  "heartbeatSecs": 1800,
  "ipSources": [
    { "name": "self", "url": "https://ddns.example.com/ip", "enabled": true },
    { "name": "icanhazip", "url": "https://ipv4.icanhazip.com", "enabled": true }
  ],
  "mqtt": {
    "host": "ddns.example.com",
    "port": 443,
    "transport": "wss",
    "path": "/mqtt",
    "username": "agent-company-win",
    "password": "<当前明文，DPAPI 待实现>"
  }
}
```

上报告主题由 `topicPrefix + "/" + rr` 自动拼出，界面上只读展示。二级域名不存配置，
注册时从服务端拿，界面拼成 `gw.office.imussa.cn` 展示。

服务端 `.env`：`DOMAIN`、`ACCESS_PASSWORD`、阿里云 AK/SK、TTL、probe_port、MQTT 连接信息。
不再需要 `clients.json`。

> 当前实现：`%APPDATA%\com.shazh.ddnsagent\config.json`，密码以明文存放。DPAPI 加密（D4）尚未实现，属于独立的下一步。

配置写入是原子的：先整份写 `config.json.tmp` 并 sync，再 rename 覆盖，上一份留成 `.bak`。
解析失败时坏文件改名为 `.bad` 留证，能读 `.bak` 就恢复——否则一次写一半的断电就会静默清空
用户的 `clientId` 和密码，而界面上只表现为「怎么要重新填」。

隧道配置单独存 `frp.json`（同目录，结构见 5.4），跟 DDNS 的 `config.json` 分开：两件事，
混在一起以后哪块出问题都难定位。`frpc.toml` 由它渲染产生，不手改。

> IP 源默认 `https://ipv4.icanhazip.com` 与 `https://v4.ident.me`。两者都强制走 IPv4——
> 实测国内网络下 `api.ipify.org` 会被重置，`api.ip.sb` 会返回 IPv6，都不能直接用。
> IPv6（AAAA）暂不支持，v1 只处理 A 记录。

## 9. 构建与部署

**服务端**：阿里云 ECS，Docker。镜像推到阿里云 ACR（`registry.cn-beijing.aliyuncs.com/imussa/ddns-server`），
容器接入已有的 `compose_switch` 网络，由 traefik 按 label 发布到 `https://ddns.cloud.imussa.cn`，
证书用 alidns DNS-01 自动签。容器不映射端口，只通过 `compose_switch` 网络被 traefik 访问，安全组不必为它单独开口。

**客户端**：

```
pnpm tauri build    # 本地打包：只出 MSI，不签名
```

- per-user 安装到 `%LOCALAPPDATA%`，不要求管理员
- 首次安装需 WebView2（Win10 1803+ 一般自带，安装器可配 bootstrapper 兜底）
- 自签证书能省掉一堆 SmartScreen 提醒，但不必强求

**发布流程**（GitHub Actions，`.github/workflows/release.yml`）：

1. 改版本号：`tauri.conf.json`、`Cargo.toml`、`package.json` 三处
2. 仓库 Secrets 里配好 `TAURI_SIGNING_PRIVATE_KEY`（`~/.ddns/updater.key` 的内容）和
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`；私钥**不进仓库**，丢了就只能让所有人手动重装
3. `git tag v0.2.1 && git push origin v0.2.1`：workflow 校验 tag 与版本号一致后，
   在 Windows runner 上签名打包，把 MSI、`.msi.sig`、`latest.json` 挂到 Release
4. 同一个 workflow 接着跑 `deploy-ecs`：下载刚发布的产物，把清单里的下载地址改指向
   ECS（`scripts/retarget-latest-json.py`），再 scp 到 ECS 的 updates 目录。
   没配 `ECS_HOST` 就整段跳过，仓库不接 ECS 也能发版
5. 客户端启动 30 秒后自查一次，之后每 24 小时一次；也可以在「关于」页手动查

ECS 上的 `updates/` 是只读挂进容器的，文件落下去下一次请求就能读到，不用重启容器。

客户端默认查 `https://github.com/imussa/ddns-agent/releases/latest/download/latest.json`；
第二个地址是 ECS 上那套 `/updates/`，GitHub 拉不到时兜底。

> 清单必须跟着换下载地址。直接照搬 GitHub 那份，客户端从 ECS 拿到清单、却照着清单里的
> url 回 GitHub 下包——GitHub 拉不动的时候兜底就成了摆设。

部署到 ECS 用的 Secrets：`ECS_HOST`、`ECS_USER`、`ECS_SSH_KEY`（部署私钥）、
`ECS_UPDATES_DIR`（宿主机 updates 目录的绝对路径）；可选 `ECS_PORT`（默认 22）、
`ECS_PUBLIC_BASE`（默认 `https://ddns.cloud.imussa.cn/updates/`）。

本地想出一个包自己装（不走发布），仍然用 `scripts/release-agent.sh`，它只写
`server/updates/`、不打 Release。

只出 MSI，更新时装的也是同一个 MSI（`msiexec /i … /passive`）。实测非管理员会话里
静默装、静默卸都能成功：ARP 条目落在 HKLM，但写它的是 Windows Installer 服务，
不需要用户提权。

**首次上线的顺序**：先用 EMQX 的 WebSocket 控制台手工发一条上行消息，打通「EMQX → server → 阿里云」这一段，再接客户端。顺序反了会很难排查。

## 10. 范围

v1 交付：

- 一个服务端域名、多条 A 记录；多客户端共享一个密码，靠 `client_id` 区分
- 托盘应用：配置、状态、手动检查、日志
- 自助注册 + 同名提示 + 处理结果回执
- 上行上报 + 下行 check
- IP 源可插拔 + 双源交叉校验
- 幂等、验签、地址校验、时间窗
- 可达性探测（只记日志）
- 兜底巡检 + 失联告警（只记日志）
- 在线更新
- `set-ip` 手动兜底

明确不做：多域名多记录管理、AAAA、服务端 Web UI、邮件/Webhook 告警、客户端远程改配置（做不到，见 D10）。

## 11. 风险

| 风险 | 影响 | 应对 |
|---|---|---|
| 重启后停在登录界面 | 客户端不启动 | 开机自启 + 自动登录；服务端失联告警兜底；必要时后续拆 sidecar 服务 |
| 公司策略收紧，封 443 出站或 EDR 拦截未签名 exe | 客户端失联 | 上线前先验证；代码签名；`set-ip` 人工兜底 |
| 代理导致第三方 IP 源返回错误地址 | 解析被写坏 | 双源交叉校验 + 默认只用自建端点 |
| 工作电脑被重装或收回 | 长期失联 | 失联告警；单文件重装很快 |
| TTL 600s | 切换最坏约 10 分钟空窗 | 可评估阿里云付费版更低 TTL |
| 光猫端口映射失效 | 解析正确但连不上 | probe 探测区分故障域 |
| IP 落在 CGNAT 段 | DDNS 彻底失效 | 拒绝上报并告警 |
| 未来改成多出口 | 上报 IP 与内网入口不一致 | 当前单出口；变化时改由网关侧上报 |
