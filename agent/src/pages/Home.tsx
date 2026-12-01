import { useEffect, useState } from "react";
import { ArrowUpRight, Clock3, Globe2, ServerCog } from "lucide-react";
import { api, defaultConfig, fqdnOf, isTauri, type AppConfig } from "../lib/api";
import { countdown, formatTime, relativeTime } from "../lib/format";
import { useLastResult, useLogs, useMqttStatus, useRegisterAck, useReporter } from "../lib/store";
import { Card, SectionHeading, StatusDot, type DotState } from "../components/ui";

const mqttState: Record<string, { state: DotState; text: string }> = {
  disconnected: { state: "idle", text: "未连接" },
  connecting: { state: "warn", text: "连接中" },
  connected: { state: "ok", text: "已连接" },
  error: { state: "off", text: "连接异常" },
};

const actionText: Record<string, string> = {
  created: "解析已创建",
  updated: "解析已更新",
  skipped: "无需更新",
  rejected: "被服务端拒绝",
  failed: "更新失败",
};

export default function Home() {
  const mqtt = useMqttStatus();
  const reporter = useReporter();
  const registerAck = useRegisterAck();
  const lastResult = useLastResult();
  const logs = useLogs();
  const [cfg, setCfg] = useState<AppConfig>(defaultConfig);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (!isTauri) return;
    api
      .getConfig()
      .then(setCfg)
      .catch(() => {});
  }, []);

  const view = mqttState[mqtt.status] ?? mqttState.disconnected;
  const recent = logs.slice(-3).reverse();
  // 注册结果可能来自手动点了「注册」，也可能来自采集启动时的自动注册
  const domain = reporter.serverDomain ?? registerAck?.domain ?? null;
  const registered = reporter.registered || (registerAck?.ok ?? false);
  const warning = reporter.warning ?? (registerAck?.warning || null);
  const fullName = fqdnOf(cfg.target.rr, domain);
  const targetText = fullName ?? (cfg.target.rr ? `${cfg.target.rr}.（域名待注册）` : "未配置");

  const collector: { state: DotState; text: string } = reporter.running
    ? reporter.error
      ? { state: "warn", text: "采集异常" }
      : { state: "ok", text: "采集中" }
    : { state: "idle", text: "未启动" };

  const registration: { state: DotState; text: string } = registered
    ? { state: "ok", text: domain ?? "已注册" }
    : { state: "idle", text: "未注册" };

  // 服务端确认：有回执就按回执显示，没有就等
  const confirmation: { state: DotState; text: string } = lastResult
    ? {
        state: lastResult.ok ? "ok" : "off",
        text: `${actionText[lastResult.action] ?? lastResult.action} · ${lastResult.detail}`,
      }
    : { state: "idle", text: "等待上报回执" };

  const stats = [
    {
      label: "当前出口 IP",
      value: reporter.lastIp ?? "—",
      hint: reporter.lastSource ? `来源 ${reporter.lastSource}` : "尚未采集",
      icon: Globe2,
      tint: "bg-sky-400/10 text-sky-300",
    },
    {
      label: "目标记录",
      value: targetText,
      hint: reporter.serverDomain ? "A 记录" : "开始采集后自动注册",
      icon: ServerCog,
      tint: "bg-violet-400/10 text-violet-300",
    },
    {
      label: "上次上报",
      value: relativeTime(reporter.lastReportAt, now),
      hint: `seq #${reporter.seq}`,
      icon: ArrowUpRight,
      tint: "bg-emerald-400/10 text-emerald-300",
    },
    {
      label: "下次检查",
      value: countdown(reporter.nextCheckAt, now),
      hint: `间隔 ${cfg.checkIntervalSecs}s`,
      icon: Clock3,
      tint: "bg-amber-400/10 text-amber-300",
    },
  ];

  return (
    <div className="space-y-4">
      {warning ? (
        <div className="rounded-lg border border-amber-400/25 bg-amber-400/[0.07] px-3 py-2 text-[11px] leading-relaxed text-amber-200/90">
          {warning}
        </div>
      ) : null}

      <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
        {stats.map(({ label, value, hint, icon: Icon, tint }) => (
          <Card key={label} className="p-3.5">
            <div className="mb-2.5 flex items-center justify-between">
              <span className="text-[11px] text-[#7d8da1]">{label}</span>
              <span className={`grid h-6 w-6 place-items-center rounded-md ${tint}`}>
                <Icon size={13} />
              </span>
            </div>
            <div className="truncate text-[17px] font-semibold tracking-tight text-[#e6edf3]">
              {value}
            </div>
            <div className="mt-1 truncate text-[10.5px] text-[#4f5d70]">{hint}</div>
          </Card>
        ))}
      </div>

      <div className="grid gap-3 lg:grid-cols-5">
        <Card className="p-4 lg:col-span-2">
          <SectionHeading title="链路状态" hint="采集 → 上报 → 服务端 → 阿里云" />
          <div className="space-y-2.5">
            <div className="flex items-center gap-2.5">
              <StatusDot state={view.state} />
              <div className="min-w-0 flex-1">
                <div className="text-[12px] text-[#c7d3e0]">MQTT 连接</div>
                <div className="truncate text-[10.5px] text-[#5d6b80]">
                  {mqtt.detail || "未配置 broker"}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-2.5">
              <StatusDot state={collector.state} />
              <div className="min-w-0 flex-1">
                <div className="text-[12px] text-[#c7d3e0]">IP 采集</div>
                <div className="truncate text-[10.5px] text-[#5d6b80]">
                  {reporter.error ?? `${cfg.ipSources.filter((s) => s.enabled).length} 个源`}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-2.5">
              <StatusDot state={registration.state} />
              <div className="min-w-0 flex-1">
                <div className="text-[12px] text-[#c7d3e0]">服务端注册</div>
                <div className="truncate text-[10.5px] text-[#5d6b80]">
                  {registered ? `域名 ${domain}` : "在设置页点「注册」"}
                </div>
              </div>
            </div>
            <div className="flex items-center gap-2.5">
              <StatusDot state={confirmation.state} />
              <div className="min-w-0 flex-1">
                <div className="text-[12px] text-[#c7d3e0]">服务端确认</div>
                <div className="truncate text-[10.5px] text-[#5d6b80]">{confirmation.text}</div>
              </div>
            </div>
          </div>
        </Card>

        <Card className="p-4 lg:col-span-3">
          <SectionHeading title="最近事件" hint="完整记录见日志页" />
          {recent.length === 0 ? (
            <div className="py-6 text-center text-[11px] text-[#4f5d70]">暂无事件</div>
          ) : (
            <div className="space-y-2">
              {recent.map((line, index) => (
                <div key={index} className="flex items-start gap-2.5">
                  <span className="mt-0.5 shrink-0 font-mono text-[10.5px] text-[#4a5769]">
                    {formatTime(line.ts)}
                  </span>
                  <span
                    className={`shrink-0 rounded px-1.5 py-0.5 text-[9.5px] font-medium ${
                      line.level === "WARN"
                        ? "bg-amber-400/10 text-amber-300"
                        : line.level === "ERROR"
                          ? "bg-rose-400/10 text-rose-300"
                          : "bg-slate-500/10 text-[#7d8da1]"
                    }`}
                  >
                    {line.level}
                  </span>
                  <span className="min-w-0 break-all text-[11.5px] leading-relaxed text-[#9aa9bb]">
                    {line.msg}
                  </span>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>

      <div className="flex items-center gap-2 px-1 text-[10.5px] text-[#4f5d70]">
        <ArrowUpRight size={11} />
        服务端处理完会上报回执，这里显示的就是阿里云那边实际的结果
      </div>
    </div>
  );
}
