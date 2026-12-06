import { useEffect, useState } from "react";
import { Download } from "lucide-react";
import Sidebar, { type PageKey } from "./components/Sidebar";
import WindowControls from "./components/WindowControls";
import Home from "./pages/Home";
import Tunnels from "./pages/Tunnels";
import Settings from "./pages/Settings";
import Logs from "./pages/Logs";
import About from "./pages/About";
import { initBridge, useMqttStatus, useUpdate } from "./lib/store";

const meta: Record<PageKey, { title: string; desc: string }> = {
  home: { title: "概览", desc: "出口 IP 与域名解析的当前状态" },
  tunnels: { title: "隧道", desc: "frp 内网穿透，配好点启动就行" },
  settings: { title: "设置", desc: "连接、目标记录与采集策略" },
  logs: { title: "日志", desc: "运行事件与错误记录" },
  about: { title: "关于", desc: "版本信息与更新" },
};

// 便于开发时直接打开指定页面：?page=settings
function initialPage(): PageKey {
  const page = new URLSearchParams(window.location.search).get("page");
  return page === "tunnels" || page === "settings" || page === "logs" || page === "about"
    ? page
    : "home";
}

const chipView = {
  disconnected: { text: "MQTT 未连接", dot: "bg-slate-500", color: "text-[#7d8da1]" },
  connecting: { text: "MQTT 连接中", dot: "bg-amber-400", color: "text-amber-300/80" },
  connected: { text: "MQTT 已连接", dot: "bg-emerald-400", color: "text-emerald-300/80" },
  error: { text: "MQTT 异常", dot: "bg-rose-400", color: "text-rose-300/80" },
} as const;

export default function App() {
  const [page, setPage] = useState<PageKey>(initialPage);
  const mqtt = useMqttStatus();
  const update = useUpdate();
  const chip = chipView[mqtt.status];
  const current = meta[page];

  useEffect(() => {
    void initBridge();
  }, []);

  return (
    <div className="flex h-full overflow-hidden">
      <Sidebar page={page} onChange={setPage} />

      <main className="flex min-w-0 flex-1 flex-col">
        <header
          data-tauri-drag-region
          className="relative flex h-14 shrink-0 items-center border-b border-[#1a2330]"
        >
          {/* pointer-events-none 让标题区不吞掉拖拽事件，点击落到 header 上 */}
          <div className="pointer-events-none mx-auto w-full max-w-6xl px-6 leading-tight">
            <h1 className="text-[14px] font-semibold text-[#e6edf3]">{current.title}</h1>
            <p className="mt-0.5 truncate text-[11px] text-[#7d8da1]">{current.desc}</p>
          </div>

          <div className="absolute inset-y-0 right-0 flex items-center">
            <span
              className={`mr-3 flex items-center gap-1.5 rounded-full border border-[#1a2330] bg-[#0f151e] px-2.5 py-1 text-[10.5px] ${chip.color}`}
            >
              <span className={`h-1.5 w-1.5 rounded-full ${chip.dot}`} />
              {chip.text}
            </span>
            <span className="mr-1 h-4 w-px bg-[#1a2330]" />
            <WindowControls />
          </div>
        </header>

        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto w-full max-w-6xl px-6 py-5">
            {update.status === "available" ? (
              <div className="mb-5 flex items-center justify-between gap-3 rounded-lg border border-amber-500/25 bg-amber-400/[0.06] px-3 py-2 text-[11px] text-amber-200/80">
                <span className="flex min-w-0 items-center gap-2">
                  <Download size={13} className="shrink-0" />
                  发现新版本 {update.version}，装完会自动重启
                </span>
                <button
                  type="button"
                  onClick={() => setPage("about")}
                  className="shrink-0 rounded-md border border-amber-500/30 px-2 py-0.5 text-[10.5px] text-amber-200 hover:bg-amber-400/10"
                >
                  去更新
                </button>
              </div>
            ) : null}

            {page === "home" && <Home />}
            {page === "tunnels" && <Tunnels />}
            {page === "settings" && <Settings />}
            {page === "logs" && <Logs />}
            {page === "about" && <About />}
          </div>
        </div>
      </main>
    </div>
  );
}
