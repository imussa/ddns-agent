# ddns-agent

桌面客户端外壳：Tauri 2 + Rust + React 18 + TypeScript + Tailwind。

当前只有界面和托盘，没有采集、上报、更新逻辑。

## 环境要求

- Node 18+（本机 24.14.0）
- pnpm（本机 10.33.0，包管理只用它）
- Rust stable（通过 rustup 安装）
- **Visual Studio 2022 生成工具 + "使用 C++ 的桌面开发"工作负载**（Rust 在 Windows 上编译必须有 MSVC 链接器）
- WebView2 Runtime（Win10/11 一般自带）

没装 MSVC 时 `pnpm dev` 正常，但 `pnpm tauri dev` 会在编译阶段失败。

## 命令

```bash
pnpm install        # 安装依赖
pnpm dev            # 只跑前端，浏览器打开 http://127.0.0.1:5183
pnpm tauri dev      # 跑完整桌面应用（首次编译较慢）
pnpm build          # 类型检查 + 前端打包
pnpm lint           # ESLint
pnpm format         # Prettier
pnpm tauri build    # 打 MSI 安装包（per-user，装到 %LOCALAPPDATA%）
pnpm tauri build --no-bundle  # 只编 exe，不打包
```

发版走 GitHub Actions：打 `v*` tag 就会在 Windows runner 上签名打包，MSI 和
`latest.json` 挂到 Release。只想在本机出个包自己装，用 `scripts/release-agent.sh`，
产物落在 `server/updates/`。私钥在 `~/.ddns/updater.key`，线上用仓库 Secrets，不进仓库。

## 在线更新

- 启动 30 秒后自查一次，之后每 24 小时一次；「关于」页也能手动查
- 清单优先查 GitHub Releases 的 `latest.json`，拉不到再试 ECS 上的 `/updates/latest.json`
- 公钥内置在 `tauri.conf.json`，下载后校验 minisign 签名，对不上就拒绝安装
- 装的是 MSI：静默安装、装完自动启动新版，全程不需要管理员

开发时可以用 `?page=settings` 直接打开指定页面，省得每次点。

## 目录

```
src/                界面
  App.tsx           页面切换与整体布局
  components/       Sidebar、通用卡片与表单项
  pages/            概览 / 设置 / 日志 / 关于
src-tauri/          Rust 侧
  src/main.rs       窗口与托盘
  tauri.conf.json   窗口尺寸、打包配置
  capabilities/     权限声明
```

## 当前行为

- 关闭窗口 → 隐藏到托盘，进程不退出
- 左键点托盘 → 显示 / 隐藏窗口
- 右键点托盘 → 显示主界面 / 重新连接 MQTT / 退出
- 设置页可配置 MQTT 并保存到 `%APPDATA%\com.shazh.ddnsagent\config.json`
- 连接支持 tcp / tls / ws / wss；浏览器里跑时按钮只作展示
- 「测试发送」可手动往任意主题发一条消息，结果会进日志
- 「采集与上报」按间隔探测出口 IP，IP 变化立即发布，未变化按心跳周期发布
- 多个 IP 源会交叉校验，不一致时跳过本轮并告警
- 上一次成功上报的 IP 与 seq 存在 `state.json`，重启不会重复发

## 上报的消息体

主题：`{topicPrefix}/{domain}/{rr}`，例如 `ddns/v1/up/example.com/office`。

```json
{
  "v": 1,
  "client_id": "company-win",
  "ip": "1.2.3.4",
  "src": "icanhazip",
  "observed_at": 1795878476,
  "seq": 1,
  "heartbeat": false,
  "app_version": "0.1.0",
  "sig": "hmac_sha256(secret, '1|company-win|example.com|office|1.2.3.4|1795878476|1')"
}
```

`sig` 的规范化字符串是 `v|client_id|domain|rr|ip|observed_at|seq`，与服务端
`signing.py` 里的 `canonical()` 必须完全一致。

## 后端命令

| 命令 | 作用 |
|---|---|
| `get_config` / `save_config` | 读写配置 |
| `mqtt_connect` / `mqtt_disconnect` | 连接控制 |
| `mqtt_status` | 当前连接状态 |
| `mqtt_publish` | 发布消息 |

前端通过 `mqtt://status` 和 `app://log` 两个事件接收推送。

## 改图标

改 `scripts/make-icon.py` 里的设计后：

```bash
python scripts/make-icon.py
pnpm tauri icon ../scripts/icon.png
```
