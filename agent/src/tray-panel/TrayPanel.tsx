import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { ExternalLink, Power, RefreshCw } from "lucide-react";
import { api, isTauri, type AppConfig } from "../lib/api";
import {
  initBridge,
  setLastResult,
  setReporter,
  setStatus,
  useAppInfo,
  useLastResult,
  useMqttStatus,
  useRegisterAck,
} from "../lib/store";
import { relativeTime } from "../lib/format";

const statusLabel: Record<string, string> = {
  disconnected: "未连接",
  connecting: "连接中",
  connected: "已连接",
  error: "连接异常",
};

const statusDot: Record<string, string> = {
  disconnected: "bg-slate-500",
  connecting: "bg-amber-400",
  connected: "bg-emerald-400",
  error: "bg-rose-400",
};

export default function TrayPanel() {
  const mqtt = useMqttStatus();
  const last = useLastResult();
  const ack = useRegisterAck();
  const info = useAppInfo();
  const [cfg, setCfg] = useState<AppConfig | null>(null);

  // 面板是独立窗口，状态得自己拉一份
  const refresh = useCallback(async () => {
    if (!isTauri) return;
    try {
      const [status, reporter, result, config] = await Promise.all([
        api.status(),
        api.reporterState(),
        api.lastResult(),
        api.getConfig(),
      ]);
      setStatus(status);
      setReporter(reporter);
      setLastResult(result);
      setCfg(config);
    } catch {
      /* 拉不到就显示上一次的，不打断面板 */
    }
  }, []);

  useEffect(() => {
    void initBridge();
    void refresh();
    const off = listen("tray-panel://opened", () => void refresh());
    return () => {
      void off.then((unlisten) => unlisten());
    };
  }, [refresh]);

  // 上报过就以服务端认的结果为准，没有就用配置里的前缀拼一个大概的
  const rr = cfg?.target.rr ?? "";
  const domain = ack?.domain ?? null;
  const target = last?.fqdn ?? (rr ? (domain ? `${rr}.${domain}` : rr) : "还没填写");
  const now = Date.now();
  // 后端给的 detail 常常和状态词一样（都是「已连接」），重复显示没意思
  const detail = mqtt.detail && mqtt.detail !== statusLabel[mqtt.status] ? mqtt.detail : null;

  return (
    <div className="flex h-full flex-col gap-2.5 rounded-xl border border-[#1f2a3a] bg-[#0c121a] p-3">
      <div className="flex items-center gap-2">
        <span className={`h-2 w-2 shrink-0 rounded-full ${statusDot[mqtt.status]}`} />
        <span className="text-[12.5px] font-semibold text-[#e6edf3]">DDNS Agent</span>
        <span className="ml-auto font-mono text-[10px] text-[#5d6b80]">
          {info ? `v${info.version}` : ""}
        </span>
      </div>
      <div className="truncate text-[11px] leading-tight text-[#7d8da1]">
        MQTT {statusLabel[mqtt.status]}
        {detail ? <span className="text-[#5d6b80]"> · {detail}</span> : null}
      </div>

      <div className="rounded-lg border border-[#1a2330] bg-[#0b1119] px-2.5 py-2">
        <div className="text-[10px] text-[#5d6b80]">目标记录</div>
        <div className="mt-0.5 truncate font-mono text-[11.5px] text-[#c7d3e0]">{target}</div>
      </div>

      <div className="rounded-lg border border-[#1a2330] bg-[#0b1119] px-2.5 py-2">
        <div className="text-[10px] text-[#5d6b80]">上次上报</div>
        <div className="mt-0.5 truncate text-[11.5px] text-[#c7d3e0]">
          {last ? `${relativeTime(last.at * 1000, now)} · ${last.detail}` : "还没有"}
        </div>
      </div>

      <div className="mt-auto grid gap-1.5">
        <button
          type="button"
          onClick={() => void api.trayShowMain()}
          className="flex items-center justify-center gap-1.5 rounded-lg bg-sky-500/90 px-3 py-2 text-[11.5px] font-medium text-[#08131c] transition-colors hover:bg-sky-400"
        >
          <ExternalLink size={12} /> 打开主界面
        </button>
        <div className="grid grid-cols-2 gap-1.5">
          <button
            type="button"
            onClick={() => void api.trayReconnect()}
            className="flex items-center justify-center gap-1.5 rounded-lg border border-[#1e2836] px-3 py-1.5 text-[11px] text-[#a9b6c6] transition-colors hover:bg-[#16202c]"
          >
            <RefreshCw size={11} /> 重连
          </button>
          <button
            type="button"
            onClick={() => void api.trayQuit()}
            className="flex items-center justify-center gap-1.5 rounded-lg border border-[#1e2836] px-3 py-1.5 text-[11px] text-[#a9b6c6] transition-colors hover:border-rose-500/40 hover:bg-rose-500/10 hover:text-rose-200"
          >
            <Power size={11} /> 退出
          </button>
        </div>
      </div>
    </div>
  );
}
