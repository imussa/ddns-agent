import { useEffect, useState } from "react";
import { ChevronDown, ChevronUp, KeyRound, Plus, Radar, Trash2, Unplug, Wifi } from "lucide-react";
import {
  api,
  defaultConfig,
  fqdnOf,
  isTauri,
  reportTopicOf,
  type AppConfig,
  type IpSource,
  type ProbeResult,
  type TransportKind,
  type UpdateSource,
} from "../lib/api";
import { setRegisterAck, useMqttStatus, useRegisterAck, useReporter } from "../lib/store";
import { relativeTime } from "../lib/format";
import { Badge, Button, Card, Field, Input, SectionHeading, Select } from "../components/ui";

const transportOptions: { value: TransportKind; label: string }[] = [
  { value: "tcp", label: "TCP · 明文 1883" },
  { value: "tls", label: "TLS · 8883" },
  { value: "ws", label: "WebSocket" },
  { value: "wss", label: "WebSocket + TLS · 443" },
];

const statusView = {
  disconnected: { label: "未连接", color: "text-[#7d8da1]", dot: "bg-slate-500" },
  connecting: { label: "连接中", color: "text-amber-300", dot: "bg-amber-400" },
  connected: { label: "已连接", color: "text-emerald-300", dot: "bg-emerald-400" },
  error: { label: "连接异常", color: "text-rose-300", dot: "bg-rose-400" },
} as const;

type Hint = { ok: boolean; text: string };

export default function Settings() {
  const [cfg, setCfg] = useState<AppConfig>(defaultConfig);
  const [notice, setNotice] = useState<Hint | null>(null);
  const [testResult, setTestResult] = useState<Hint | null>(null);
  const [busy, setBusy] = useState(false);
  const [probeResults, setProbeResults] = useState<ProbeResult[]>([]);
  /** null = 还没读到（读注册表是异步的） */
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [autostartError, setAutostartError] = useState<string | null>(null);

  const mqtt = useMqttStatus();
  const reporter = useReporter();
  const ack = useRegisterAck();

  const view = statusView[mqtt.status];
  const reportTopic = reportTopicOf(cfg);
  const serverDomain = ack?.domain ?? reporter.serverDomain ?? null;
  const fullName = fqdnOf(cfg.target.rr, serverDomain);
  const warning = ack?.warning || reporter.warning || "";
  const wsTransport = cfg.mqtt.transport === "ws" || cfg.mqtt.transport === "wss";
  // 发布版里插件会拒绝非 https 的更新源，这里提前挑出来，别等检查更新时才失败
  const badUpdateUrls = cfg.updateSources.filter(
    (source) =>
      source.enabled && source.url.trim() !== "" && !source.url.trim().startsWith("https://"),
  );

  useEffect(() => {
    if (!isTauri) return;
    api
      .getConfig()
      .then(setCfg)
      .catch(() => setNotice({ ok: false, text: "读取配置失败" }));
    api
      .autostartGet()
      .then(setAutostart)
      .catch(() => setAutostart(false));
  }, []);

  const toggleAutostart = async (enabled: boolean) => {
    try {
      await api.autostartSet(enabled);
      setAutostart(enabled);
      setAutostartError(null);
    } catch (err) {
      setAutostartError(String(err));
    }
  };

  const patchMqtt = (patch: Partial<AppConfig["mqtt"]>) =>
    setCfg((prev) => ({ ...prev, mqtt: { ...prev.mqtt, ...patch } }));

  const patchTarget = (patch: Partial<AppConfig["target"]>) =>
    setCfg((prev) => ({ ...prev, target: { ...prev.target, ...patch } }));

  const patchSource = (index: number, patch: Partial<IpSource>) =>
    setCfg((prev) => ({
      ...prev,
      ipSources: prev.ipSources.map((source, i) =>
        i === index ? { ...source, ...patch } : source,
      ),
    }));

  const addSource = () =>
    setCfg((prev) => ({
      ...prev,
      ipSources: [...prev.ipSources, { name: "新源", url: "", enabled: true }],
    }));

  const removeSource = (index: number) =>
    setCfg((prev) => ({
      ...prev,
      ipSources: prev.ipSources.filter((_, i) => i !== index),
    }));

  const patchUpdateSource = (index: number, patch: Partial<UpdateSource>) =>
    setCfg((prev) => ({
      ...prev,
      updateSources: prev.updateSources.map((source, i) =>
        i === index ? { ...source, ...patch } : source,
      ),
    }));

  // 顺序就是尝试顺序，所以上移下移是实在的功能，不是装饰
  const moveUpdateSource = (index: number, delta: number) =>
    setCfg((prev) => {
      const target = index + delta;
      if (target < 0 || target >= prev.updateSources.length) return prev;
      const next = [...prev.updateSources];
      [next[index], next[target]] = [next[target], next[index]];
      return { ...prev, updateSources: next };
    });

  const addUpdateSource = () =>
    setCfg((prev) => ({
      ...prev,
      updateSources: [...prev.updateSources, { name: "自定义", url: "", enabled: true }],
    }));

  const removeUpdateSource = (index: number) =>
    setCfg((prev) => ({
      ...prev,
      updateSources: prev.updateSources.filter((_, i) => i !== index),
    }));

  const guard = () => {
    if (!isTauri) {
      setNotice({ ok: false, text: "浏览器预览模式无法调用后端，请用 pnpm tauri dev" });
      return false;
    }
    return true;
  };

  const run = async (action: () => Promise<void>, okText: string) => {
    if (!guard()) return;
    setBusy(true);
    setNotice(null);
    try {
      await action();
      setNotice({ ok: true, text: okText });
    } catch (error) {
      setNotice({ ok: false, text: String(error) });
    } finally {
      setBusy(false);
    }
  };

  const save = () => run(async () => void (await api.saveConfig(cfg)), "配置已保存");

  const testConnection = async () => {
    if (!guard()) return;
    setBusy(true);
    setTestResult(null);
    try {
      setTestResult({ ok: true, text: await api.testMqtt(cfg.mqtt, cfg.clientId) });
    } catch (error) {
      setTestResult({ ok: false, text: String(error) });
    } finally {
      setBusy(false);
    }
  };

  const disconnect = () => run(async () => void (await api.disconnect()), "已断开");

  const register = async () => {
    if (!guard()) return;
    setBusy(true);
    setNotice(null);
    try {
      setRegisterAck(await api.register(cfg));
      // 注册可能带回服务端下发的 IP 源，重新拉一次配置让列表跟上
      setCfg(await api.getConfig());
    } catch (error) {
      setNotice({ ok: false, text: String(error) });
    } finally {
      setBusy(false);
    }
  };

  const probeNow = () => run(async () => setProbeResults(await api.probeOnce()), "采集完成");

  const startReporting = () => {
    if (!reportTopic) {
      setNotice({ ok: false, text: "先填写记录前缀（如 gw.office）" });
      return;
    }
    if (!cfg.password.trim()) {
      setNotice({ ok: false, text: "先填写访问密码（与服务端一致）" });
      return;
    }
    void run(async () => {
      await api.saveConfig(cfg);
      await api.reporterStart();
      setCfg(await api.getConfig());
    }, "采集已启动，会自动注册一次");
  };

  const stopReporting = () =>
    run(async () => {
      await api.reporterStop();
      setCfg(await api.getConfig());
    }, "采集已停止");

  return (
    <div className="mx-auto max-w-3xl space-y-4">
      {notice ? (
        <div
          className={`rounded-lg border px-3 py-2 text-[11px] ${
            notice.ok
              ? "border-emerald-400/25 bg-emerald-400/[0.06] text-emerald-200/90"
              : "border-rose-400/25 bg-rose-400/[0.06] text-rose-200/90"
          }`}
        >
          {notice.text}
        </div>
      ) : null}

      <Card className="p-4">
        <SectionHeading
          title="MQTT 连接"
          hint="只负责能不能连上"
          badge={
            <span className={`flex items-center gap-1.5 text-[10.5px] ${view.color}`}>
              <span className={`h-1.5 w-1.5 rounded-full ${view.dot}`} />
              {view.label}
            </span>
          }
        />

        <div className="grid gap-3 sm:grid-cols-2">
          <Input
            label="Broker 地址"
            value={cfg.mqtt.host}
            onChange={(host) => patchMqtt({ host })}
            placeholder="broker.example.com"
            mono
          />
          <Input
            label="端口"
            value={String(cfg.mqtt.port)}
            onChange={(port) => patchMqtt({ port: Number(port) || 0 })}
            placeholder="1883"
            type="number"
            mono
          />
          <Select
            label="传输方式"
            value={cfg.mqtt.transport}
            onChange={(transport) => patchMqtt({ transport })}
            options={transportOptions}
          />
          <Input
            label="用户名"
            value={cfg.mqtt.username}
            onChange={(username) => patchMqtt({ username })}
            placeholder="可留空"
            mono
          />
          {wsTransport ? (
            <Input
              label="WebSocket 路径"
              value={cfg.mqtt.path}
              onChange={(path) => patchMqtt({ path })}
              placeholder="/mqtt"
              mono
            />
          ) : null}
          <Input
            label="Broker 密码"
            value={cfg.mqtt.password}
            onChange={(password) => patchMqtt({ password })}
            placeholder="可留空"
            type="password"
          />
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Button onClick={save} disabled={busy}>
            保存
          </Button>
          <Button onClick={testConnection} variant="primary" disabled={busy}>
            <Wifi size={13} />
            测试连接
          </Button>
          <Button onClick={disconnect} disabled={busy}>
            <Unplug size={13} />
            断开
          </Button>
          {mqtt.detail ? (
            <span className="ml-1 truncate text-[10.5px] text-[#5d6b80]">{mqtt.detail}</span>
          ) : null}
        </div>

        {testResult ? (
          <p
            className={`mt-2.5 text-[11px] ${
              testResult.ok ? "text-emerald-300/80" : "text-rose-300/80"
            }`}
          >
            {testResult.text}
          </p>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading title="客户端与记录" hint="验证身份，拿域名和 IP 源" />

        <div className="grid gap-3 sm:grid-cols-2">
          <Input
            label="客户端名称"
            value={cfg.clientId}
            onChange={(clientId) => setCfg((prev) => ({ ...prev, clientId }))}
            placeholder="company-win"
            mono
            hint="重名时服务端会提示"
          />
          <Input
            label="访问密码"
            value={cfg.password}
            onChange={(password) => setCfg((prev) => ({ ...prev, password }))}
            placeholder="与服务端 ACCESS_PASSWORD 一致"
            type="password"
            hint="注册和签名共用一个密码"
          />
          <Input
            label="记录前缀"
            value={cfg.target.rr}
            onChange={(rr) => patchTarget({ rr })}
            placeholder="gw.office（根域名填 @）"
            mono
            hint="多级用点连接"
          />
          <Field
            label="完整域名"
            value={fullName ?? ""}
            mono
            hint={serverDomain ? "二级域名由服务端下发" : "注册后显示"}
          />
        </div>

        <div className="mt-3 rounded-lg border border-[#1a2330] bg-[#0b1119] px-3 py-2">
          <div className="text-[10px] text-[#5d6b80]">上报主题</div>
          <div
            className={`mt-0.5 truncate font-mono text-[11px] ${
              reportTopic ? "text-sky-300/80" : "text-[#4f5d70]"
            }`}
          >
            {reportTopic ?? "先填写记录前缀"}
          </div>
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Button onClick={register} variant="primary" disabled={busy}>
            <KeyRound size={13} />
            注册
          </Button>
          <span className="text-[10.5px] text-[#5d6b80]">会先确保 MQTT 已连接，失败时自动重连</span>
        </div>

        {ack ? (
          <div className="mt-3 rounded-lg border border-[#1a2330] bg-[#0b1119] px-3 py-2">
            <div className="flex items-center gap-2 text-[11px]">
              <span className={ack.ok ? "text-emerald-300" : "text-rose-300"}>
                {ack.ok ? "注册成功" : "注册失败"}
              </span>
              {ack.domain ? (
                <span className="truncate font-mono text-[#c7d3e0]">{ack.domain}</span>
              ) : null}
            </div>
            {!ack.ok && ack.detail ? (
              <div className="mt-1 text-[10.5px] text-rose-300/90">{ack.detail}</div>
            ) : null}
            {warning ? <div className="mt-1 text-[10.5px] text-amber-200/90">{warning}</div> : null}
            {ack.ipSource ? (
              <div className="mt-1 truncate text-[10.5px] text-[#5d6b80]">
                IP 源 <span className="font-mono text-[#8b9bb0]">{ack.ipSource}</span>
              </div>
            ) : null}
            {ack.last ? (
              <div className="mt-1 text-[10.5px] text-[#5d6b80]">
                上次上报：{ack.last.action} · {ack.last.detail}
              </div>
            ) : null}
          </div>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading title="启动" hint="写的是当前用户的注册表，不需要管理员" />

        <label className="flex cursor-pointer items-center gap-2 rounded-lg border border-[#1e2836] bg-[#0b1119] px-3 py-2">
          <input
            type="checkbox"
            checked={autostart ?? false}
            disabled={autostart === null}
            onChange={(event) => void toggleAutostart(event.target.checked)}
            className="h-3.5 w-3.5 accent-sky-500"
          />
          <span className="text-[11.5px] text-[#c7d3e0]">开机时自动启动</span>
          <span className="text-[10.5px] text-[#5d6b80]">只留在托盘，不弹窗口</span>
        </label>

        {autostartError ? (
          <p className="mt-2 text-[10.5px] text-rose-300/80">{autostartError}</p>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading
          title="更新源"
          hint="按顺序尝试，前面的连不上才轮到后面的"
          badge={
            <Badge tone="muted">
              {cfg.updateSources.filter((source) => source.enabled).length} 个启用
            </Badge>
          }
        />

        <div className="space-y-1.5">
          {cfg.updateSources.map((source, index) => (
            <div
              key={index}
              className="flex items-center gap-2 rounded-lg border border-[#1e2836] bg-[#0b1119] px-2.5 py-2"
            >
              <input
                type="checkbox"
                checked={source.enabled}
                onChange={(event) => patchUpdateSource(index, { enabled: event.target.checked })}
                className="h-3.5 w-3.5 shrink-0 accent-sky-500"
              />
              <input
                value={source.name}
                onChange={(event) => patchUpdateSource(index, { name: event.target.value })}
                placeholder="名称"
                className="w-24 shrink-0 rounded-md border border-transparent bg-transparent px-1.5 py-0.5 text-[11.5px] text-[#c7d3e0] outline-none transition-colors focus:border-[#1e2836] focus:bg-[#0f151e]"
              />
              <input
                value={source.url}
                onChange={(event) => patchUpdateSource(index, { url: event.target.value })}
                placeholder="https://.../latest.json"
                className="min-w-0 flex-1 rounded-md border border-transparent bg-transparent px-1.5 py-0.5 font-mono text-[11px] text-[#8b9bb0] outline-none transition-colors focus:border-[#1e2836] focus:bg-[#0f151e]"
              />
              <button
                type="button"
                onClick={() => moveUpdateSource(index, -1)}
                disabled={index === 0}
                className="rounded p-1 text-[#5d6b80] transition-colors hover:bg-[#16202c] hover:text-[#c7d3e0] disabled:opacity-30 disabled:hover:bg-transparent"
                title="上移"
              >
                <ChevronUp size={13} />
              </button>
              <button
                type="button"
                onClick={() => moveUpdateSource(index, 1)}
                disabled={index === cfg.updateSources.length - 1}
                className="rounded p-1 text-[#5d6b80] transition-colors hover:bg-[#16202c] hover:text-[#c7d3e0] disabled:opacity-30 disabled:hover:bg-transparent"
                title="下移"
              >
                <ChevronDown size={13} />
              </button>
              <button
                type="button"
                onClick={() => removeUpdateSource(index)}
                className="rounded p-1 text-[#5d6b80] transition-colors hover:bg-rose-500/10 hover:text-rose-300"
                title="删除"
              >
                <Trash2 size={13} />
              </button>
            </div>
          ))}
        </div>

        <div className="mt-2 flex items-center justify-between">
          <button
            type="button"
            onClick={addUpdateSource}
            className="flex items-center gap-1 rounded-md border border-[#1e2836] px-2 py-1 text-[10.5px] text-[#8b9bb0] transition-colors hover:bg-[#16202c]"
          >
            <Plus size={11} /> 添加
          </button>
          <span className="text-[10px] text-[#4f5d70]">全都不启用时，用安装包里内置的地址</span>
        </div>

        {badUpdateUrls.length > 0 ? (
          <p className="mt-2 text-[10.5px] text-amber-300/80">
            这些地址不是 https，正式版会拒绝拉取：
            {badUpdateUrls.map((source) => source.name || source.url).join("、")}
          </p>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading
          title="上报"
          hint={`seq #${reporter.seq}`}
          badge={
            <Badge tone={reporter.running ? "emerald" : "muted"}>
              {reporter.running ? "运行中" : "已停止"}
            </Badge>
          }
        />

        <div className="grid gap-3 sm:grid-cols-2">
          <Input
            label="检查间隔"
            value={String(cfg.checkIntervalSecs)}
            onChange={(value) =>
              setCfg((prev) => ({ ...prev, checkIntervalSecs: Number(value) || 0 }))
            }
            suffix="秒"
            type="number"
            hint="最少 5 秒，默认 120 秒"
          />
          <Input
            label="心跳间隔"
            value={String(cfg.heartbeatSecs)}
            onChange={(value) => setCfg((prev) => ({ ...prev, heartbeatSecs: Number(value) || 0 }))}
            suffix="秒"
            type="number"
            hint="IP 没变时也会定期发一次"
          />
        </div>

        <div className="mt-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-[11px] text-[#7d8da1]">出口 IP 来源</span>
            <button
              type="button"
              onClick={addSource}
              className="flex items-center gap-1 rounded-md border border-[#1e2836] px-2 py-1 text-[10.5px] text-[#8b9bb0] transition-colors hover:bg-[#16202c]"
            >
              <Plus size={11} /> 添加
            </button>
          </div>

          <div className="space-y-1.5">
            {cfg.ipSources.map((source, index) => (
              <div
                key={index}
                className="flex items-center gap-2 rounded-lg border border-[#1e2836] bg-[#0b1119] px-2.5 py-1.5"
              >
                <input
                  type="checkbox"
                  checked={source.enabled}
                  onChange={(event) => patchSource(index, { enabled: event.target.checked })}
                  className="h-3.5 w-3.5 shrink-0 accent-sky-500"
                />
                <input
                  value={source.name}
                  onChange={(event) => patchSource(index, { name: event.target.value })}
                  placeholder="名称"
                  className="w-20 shrink-0 bg-transparent text-[11.5px] text-[#c7d3e0] outline-none placeholder:text-[#42505f]"
                />
                <input
                  value={source.url}
                  onChange={(event) => patchSource(index, { url: event.target.value })}
                  placeholder="https://ddns.cloud.imussa.cn/ip"
                  className="min-w-0 flex-1 bg-transparent font-mono text-[11px] text-[#9aa9bb] outline-none placeholder:text-[#42505f]"
                />
                <button
                  type="button"
                  onClick={() => removeSource(index)}
                  className="shrink-0 text-[#5d6b80] transition-colors hover:text-rose-300"
                >
                  <Trash2 size={12} />
                </button>
              </div>
            ))}
          </div>

          <p className="mt-1.5 text-[10px] text-[#4f5d70]">
            注册时服务端会下发自己的 /ip 并自动加进来。同时启用两个以上会做交叉校验，
            结果不一致时跳过本轮并告警。
          </p>
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-2">
          <Button onClick={probeNow} disabled={busy}>
            <Radar size={13} />
            立即采集
          </Button>
          <Button onClick={startReporting} variant="primary" disabled={busy || reporter.running}>
            {reporter.running ? "运行中" : "保存并开始"}
          </Button>
          <Button onClick={stopReporting} disabled={busy || !reporter.running}>
            停止
          </Button>
          {reporter.error ? (
            <span className="ml-1 truncate text-[10.5px] text-rose-300/80">{reporter.error}</span>
          ) : null}
        </div>

        {probeResults.length > 0 ? (
          <div className="mt-3 space-y-1">
            {probeResults.map((result, index) => (
              <div key={index} className="flex items-center gap-2 text-[11px]">
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                    result.ok ? "bg-emerald-400" : "bg-rose-400"
                  }`}
                />
                <span className="w-16 shrink-0 truncate text-[#8b9bb0]">{result.name}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[#c7d3e0]">
                  {result.ok ? result.ip : result.error}
                </span>
                <span className="shrink-0 text-[10px] text-[#4f5d70]">{result.latencyMs}ms</span>
              </div>
            ))}
          </div>
        ) : null}

        {reporter.lastIp ? (
          <p className="mt-3 text-[10.5px] text-[#5d6b80]">
            上次上报 {reporter.lastIp}（{reporter.lastSource}）·
            {relativeTime(reporter.lastReportAt, Date.now())}
          </p>
        ) : null}
      </Card>
    </div>
  );
}
