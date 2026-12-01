import { useEffect, useState } from "react";
import { Download, RefreshCw } from "lucide-react";
import { Badge, Button, Card, SectionHeading } from "../components/ui";
import { api, isTauri, type AppInfo } from "../lib/api";
import { useUpdate, type UpdateStatus } from "../lib/store";
import { checkForUpdate, installUpdate } from "../lib/updater";

const tone: Record<UpdateStatus, "muted" | "sky" | "amber" | "rose" | "emerald"> = {
  idle: "muted",
  checking: "sky",
  available: "amber",
  latest: "emerald",
  installing: "sky",
  error: "rose",
};

const label: Record<UpdateStatus, string> = {
  idle: "未检查",
  checking: "检查中",
  available: "有新版本",
  latest: "已是最新",
  installing: "安装中",
  error: "检查失败",
};

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function Progress({ downloaded, total }: { downloaded: number; total: number | null }) {
  const percent = total ? Math.min(100, Math.round((downloaded / total) * 100)) : null;
  return (
    <div className="mt-3">
      <div className="h-1.5 overflow-hidden rounded-full bg-[#16202c]">
        <div
          className="h-full rounded-full bg-sky-400 transition-[width] duration-300"
          style={{ width: `${percent ?? 8}%` }}
        />
      </div>
      <p className="mt-1.5 text-[10.5px] text-[#5d6b80]">
        {percent === null
          ? `已下载 ${formatBytes(downloaded)}`
          : `${percent}% · ${formatBytes(downloaded)} / ${formatBytes(total ?? 0)}`}
        ，完成后安装包会自动接管
      </p>
    </div>
  );
}

export default function About() {
  const update = useUpdate();
  const [info, setInfo] = useState<AppInfo | null>(null);

  useEffect(() => {
    if (!isTauri) return;
    api
      .appInfo()
      .then(setInfo)
      .catch(() => setInfo(null));
  }, []);

  const busy = update.status === "checking" || update.status === "installing";

  return (
    <div className="mx-auto max-w-2xl space-y-4">
      <Card className="p-5">
        <div className="flex items-start justify-between gap-4">
          <div>
            <div className="flex items-center gap-2">
              <h2 className="text-[15px] font-semibold text-[#e6edf3]">DDNS Agent</h2>
              <Badge tone={tone[update.status]}>{label[update.status]}</Badge>
            </div>
            <p className="mt-1 text-[11.5px] leading-relaxed text-[#7d8da1]">
              采集本机出口 IP，经 MQTT 上报服务端，由服务端更新阿里云域名解析。
            </p>
          </div>
          <Button variant="ghost" disabled={busy || !isTauri} onClick={() => void checkForUpdate()}>
            <RefreshCw size={12} className={update.status === "checking" ? "animate-spin" : ""} />
            检查更新
          </Button>
        </div>

        {update.status === "available" ? (
          <div className="mt-4 rounded-lg border border-amber-500/25 bg-amber-400/[0.06] p-3">
            <div className="flex items-center justify-between gap-3">
              <div className="min-w-0">
                <p className="text-[12px] font-medium text-amber-200">新版本 {update.version}</p>
                {update.notes ? (
                  <p className="mt-1 whitespace-pre-line text-[11px] leading-relaxed text-[#a9b6c6]">
                    {update.notes}
                  </p>
                ) : null}
              </div>
              <Button variant="primary" disabled={busy} onClick={() => void installUpdate()}>
                <Download size={12} /> 立即更新
              </Button>
            </div>
          </div>
        ) : null}

        {update.status === "installing" ? (
          <Progress downloaded={update.downloaded} total={update.total} />
        ) : null}

        {update.status === "error" && update.message ? (
          <p className="mt-3 rounded-lg border border-rose-500/20 bg-rose-400/[0.05] px-3 py-2 text-[11px] leading-relaxed text-rose-200/80">
            {update.message}
          </p>
        ) : null}

        {update.status === "latest" ? (
          <p className="mt-3 text-[11px] text-[#5d6b80]">
            当前已是最新版本，启动后每天也会自己查一次。
          </p>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading title="构建信息" />
        <dl className="divide-y divide-[#131b26]">
          {[
            { k: "版本", v: info?.version ?? "—", mono: true },
            { k: "运行时", v: "Tauri 2 · Rust", mono: false },
            { k: "界面", v: "React 18 · TypeScript · Vite", mono: false },
            { k: "安装方式", v: "MSI · 当前用户（免管理员）", mono: false },
            { k: "更新源", v: info?.endpoint || "—", mono: true },
            { k: "公钥指纹", v: info?.keyFingerprint || "—", mono: true },
          ].map((row) => (
            <div key={row.k} className="flex items-center justify-between gap-4 py-2">
              <dt className="shrink-0 text-[11.5px] text-[#7d8da1]">{row.k}</dt>
              <dd
                className={`truncate text-[11.5px] text-[#c7d3e0] ${row.mono ? "font-mono" : ""}`}
                title={row.v}
              >
                {row.v}
              </dd>
            </div>
          ))}
        </dl>
      </Card>

      <p className="px-1 text-[10.5px] leading-relaxed text-[#4f5d70]">
        更新包由 minisign 签名，公钥内置在客户端里，服务端只负责发文件；
        签名对不上就地拒绝，不会装上来路不明的安装包。
      </p>
    </div>
  );
}
