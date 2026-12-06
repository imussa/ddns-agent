import { Info, LayoutDashboard, Network, ScrollText, Settings2, Waypoints } from "lucide-react";
import { useAppInfo } from "../lib/store";

export type PageKey = "home" | "tunnels" | "settings" | "logs" | "about";

const items: { key: PageKey; label: string; icon: typeof LayoutDashboard }[] = [
  { key: "home", label: "概览", icon: LayoutDashboard },
  { key: "tunnels", label: "隧道", icon: Network },
  { key: "settings", label: "设置", icon: Settings2 },
  { key: "logs", label: "日志", icon: ScrollText },
  { key: "about", label: "关于", icon: Info },
];

export default function Sidebar({
  page,
  onChange,
}: {
  page: PageKey;
  onChange: (page: PageKey) => void;
}) {
  const appInfo = useAppInfo();

  return (
    <aside className="flex w-56 shrink-0 flex-col border-r border-[#1a2330] bg-[#0d131c]">
      <div className="flex h-14 shrink-0 items-center gap-2.5 border-b border-[#1a2330] px-4">
        <div className="grid h-8 w-8 place-items-center rounded-lg bg-gradient-to-br from-sky-400 to-cyan-500 text-[#08131c]">
          <Waypoints size={17} strokeWidth={2.5} />
        </div>
        <div className="leading-tight">
          <div className="text-[13px] font-semibold text-[#e6edf3]">DDNS Agent</div>
          <div className="text-[10px] text-[#5d6b80]">{appInfo ? `v${appInfo.version}` : "v—"}</div>
        </div>
      </div>

      <nav className="flex-1 space-y-0.5 px-2 py-2">
        {items.map(({ key, label, icon: Icon }) => {
          const active = page === key;
          return (
            <button
              key={key}
              onClick={() => onChange(key)}
              className={[
                "flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-[12.5px] transition-colors",
                active
                  ? "bg-[#16202c] text-sky-300"
                  : "text-[#8b9bb0] hover:bg-[#131b26] hover:text-[#c7d3e0]",
              ].join(" ")}
            >
              <Icon size={15} strokeWidth={active ? 2.2 : 1.8} />
              {label}
            </button>
          );
        })}
      </nav>

      <div className="border-t border-[#1a2330] px-4 py-3 text-[10px] leading-relaxed text-[#4f5d70]">
        MSI · 当前用户安装
        <br />
        Tauri 2 · React 18
      </div>
    </aside>
  );
}
