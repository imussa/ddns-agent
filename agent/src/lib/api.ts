import { invoke } from "@tauri-apps/api/core";

export type TransportKind = "tcp" | "tls" | "ws" | "wss";
export type MqttStatusKind = "disconnected" | "connecting" | "connected" | "error";

export interface MqttConfig {
  host: string;
  port: number;
  transport: TransportKind;
  path: string;
  username: string;
  password: string;
  keepAliveSecs: number;
  cleanSession: boolean;
}

export interface IpSource {
  name: string;
  url: string;
  enabled: boolean;
}

/** 更新源：latest.json 的地址，列表顺序就是尝试顺序 */
export interface UpdateSource {
  name: string;
  url: string;
  enabled: boolean;
}

/** 客户端只填记录前缀，二级域名由服务端注册时下发 */
export interface Target {
  rr: string;
}

export interface AppConfig {
  clientId: string;
  autoConnect: boolean;
  mqtt: MqttConfig;
  autoReport: boolean;
  topicPrefix: string;
  registerTopic: string;
  registerAckPrefix: string;
  resultTopicPrefix: string;
  /** 注册与签名共用的统一密码 */
  password: string;
  /** 本机实例标识，区分「自己重连」和「另一台机器重名」 */
  instanceId: string;
  checkIntervalSecs: number;
  heartbeatSecs: number;
  ipSources: IpSource[];
  updateSources: UpdateSource[];
  target: Target;
}

export interface StatusPayload {
  status: MqttStatusKind;
  detail: string;
}

export interface ProbeResult {
  name: string;
  url: string;
  ok: boolean;
  ip: string | null;
  latencyMs: number;
  error: string | null;
}

export interface ReporterState {
  running: boolean;
  registered: boolean;
  serverDomain: string | null;
  warning: string | null;
  lastIp: string | null;
  lastSource: string | null;
  lastReportAt: number | null;
  nextCheckAt: number | null;
  seq: number;
  error: string | null;
  probes: ProbeResult[];
}

/** 上一次上报的服务端结果（注册应答里带回来） */
export interface LastResult {
  ok: boolean;
  action: string;
  ip: string | null;
  /** 秒级时间戳 */
  at: number;
  detail: string;
}

export interface RegisterAck {
  ok: boolean;
  clientId: string;
  domain: string;
  warning: string;
  detail: string;
  last: LastResult | null;
  /** 服务端自己的 /ip 地址，注册时下发 */
  ipSource: string;
}

/** 服务端处理完一条上报后的回执 */
export interface ReportResult {
  ok: boolean;
  action: string;
  clientId: string | null;
  domain: string;
  rr: string | null;
  fqdn: string | null;
  ip: string | null;
  detail: string;
  /** 秒级时间戳 */
  at: number;
}

/** 隧道配置存在 frp.json，跟 DDNS 的 config.json 分开 */
export interface FrpServer {
  addr: string;
  port: number;
  /** tcp | kcp | quic | websocket */
  protocol: string;
  token: string;
  tls: boolean;
}

export interface FrpTunnel {
  /** frps 用它区分隧道，必须唯一 */
  name: string;
  /** tcp | udp | http | https */
  kind: string;
  localIp: string;
  localPort: number;
  /** tcp / udp 用 */
  remotePort: number;
  /** http / https 用 */
  customDomains: string[];
  enabled: boolean;
}

export interface FrpConfig {
  autoStart: boolean;
  server: FrpServer;
  tunnels: FrpTunnel[];
}

export interface FrpcStatus {
  running: boolean;
  pid: number | null;
  /** 上一次退出的退出码 */
  lastExit: number | null;
  lastExitAt: number | null;
}

/** 服务端 latest.json 里声明的版本 */
export interface UpdateInfo {
  version: string;
  notes: string;
  date: string;
}

export interface AppInfo {
  version: string;
  endpoint: string;
  /** 内置公钥的 sha256 前 16 位 */
  keyFingerprint: string;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const defaultConfig: AppConfig = {
  clientId: "ddns-agent",
  autoConnect: true,
  mqtt: {
    host: "",
    port: 1883,
    transport: "tcp",
    path: "/mqtt",
    username: "",
    password: "",
    keepAliveSecs: 60,
    cleanSession: true,
  },
  autoReport: false,
  topicPrefix: "ddns/v1/up",
  registerTopic: "ddns/v1/register",
  registerAckPrefix: "ddns/v1/register/ack",
  resultTopicPrefix: "ddns/v1/result",
  password: "",
  instanceId: "",
  checkIntervalSecs: 120,
  heartbeatSecs: 1800,
  ipSources: [
    { name: "icanhazip", url: "https://ipv4.icanhazip.com", enabled: false },
    { name: "ident.me", url: "https://v4.ident.me", enabled: false },
  ],
  updateSources: [
    {
      name: "GitHub",
      url: "https://github.com/imussa/ddns-agent/releases/latest/download/latest.json",
      enabled: true,
    },
    {
      name: "ECS",
      url: "https://ddns.cloud.imussa.cn/updates/latest.json",
      enabled: true,
    },
  ],
  target: { rr: "" },
};

export const defaultFrp: FrpConfig = {
  autoStart: false,
  server: { addr: "", port: 7000, protocol: "tcp", token: "", tls: true },
  tunnels: [],
};

export const defaultReporter: ReporterState = {
  running: false,
  registered: false,
  serverDomain: null,
  warning: null,
  lastIp: null,
  lastSource: null,
  lastReportAt: null,
  nextCheckAt: null,
  seq: 0,
  error: null,
  probes: [],
};

/** 与 Rust 侧 AppConfig::report_topic 保持一致的推导规则 */
export function reportTopicOf(cfg: AppConfig): string | null {
  const rr = cfg.target.rr.trim();
  if (!rr) return null;
  const prefix = (cfg.topicPrefix.trim() || "ddns/v1/up").replace(/\/+$/, "");
  return `${prefix}/${rr}`;
}

/** `gw.office` + `imussa.cn` → `gw.office.imussa.cn` */
export function fqdnOf(rr: string, domain: string | null): string | null {
  const prefix = rr.trim();
  if (!prefix || !domain) return null;
  return prefix === "@" ? domain : `${prefix}.${domain}`;
}

export const api = {
  getConfig: () => invoke<AppConfig>("get_config"),
  saveConfig: (config: AppConfig) => invoke<void>("save_config", { config }),
  status: () => invoke<StatusPayload>("mqtt_status"),
  connect: (config: AppConfig) => invoke<void>("mqtt_connect", { config }),
  disconnect: () => invoke<void>("mqtt_disconnect"),
  /** 只测连通性和账号，不改现有连接 */
  testMqtt: (config: MqttConfig, clientId: string) =>
    invoke<string>("mqtt_test", { config, clientId }),
  register: (config: AppConfig) => invoke<RegisterAck>("register_now", { config }),
  lastResult: () => invoke<ReportResult | null>("mqtt_last_result"),
  reporterState: () => invoke<ReporterState>("reporter_state"),
  reporterStart: () => invoke<void>("reporter_start"),
  reporterStop: () => invoke<void>("reporter_stop"),
  probeOnce: () => invoke<ProbeResult[]>("probe_once"),
  /** 开机自启当前是否开着（读注册表，不读配置） */
  autostartGet: () => invoke<boolean>("autostart_get"),
  autostartSet: (enabled: boolean) => invoke<void>("autostart_set", { enabled }),
  /** 托盘面板：打开主窗口（并在 Rust 侧收起面板） */
  trayShowMain: () => invoke<void>("tray_show_main"),
  trayReconnect: () => invoke<void>("tray_reconnect"),
  trayQuit: () => invoke<void>("tray_quit"),
  appInfo: () => invoke<AppInfo>("app_info"),
  frpGetConfig: () => invoke<FrpConfig>("frp_get_config"),
  frpSaveConfig: (config: FrpConfig) => invoke<void>("frp_save_config", { config }),
  /** 启动前能自己发现的问题，比如隧道重名、端口没填 */
  frpProblems: (config: FrpConfig) => invoke<string[]>("frp_problems", { config }),
  /** 「看一眼生成的配置」，方便对照 frp 文档排查 */
  frpPreviewToml: (config: FrpConfig) => invoke<string>("frp_preview_toml", { config }),
  frpcStart: () => invoke<number>("frpc_start"),
  frpcStop: () => invoke<void>("frpc_stop"),
  frpcStatus: () => invoke<FrpcStatus>("frpc_status"),
  /** 启动阶段的告警（配置损坏、从备份恢复之类），界面起来后取一次 */
  startupNotes: () => invoke<string[]>("startup_notes"),
  updateCheck: () => invoke<UpdateInfo | null>("update_check"),
  updateInstall: () => invoke<void>("update_install"),
};
