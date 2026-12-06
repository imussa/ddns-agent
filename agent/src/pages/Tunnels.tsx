import { useEffect, useState } from "react";
import { ChevronDown, ChevronRight, Code2, Play, Plus, Square, Trash2 } from "lucide-react";
import {
  api,
  defaultFrp,
  isTauri,
  type FrpConfig,
  type FrpcStatus,
  type FrpTunnel,
} from "../lib/api";
import { Badge, Button, Card, Input, SectionHeading, Select, StatusDot } from "../components/ui";

type Hint = { ok: boolean; text: string };

const kindOptions = [
  { value: "tcp", label: "TCP · 映射端口" },
  { value: "udp", label: "UDP · 映射端口" },
  { value: "http", label: "HTTP · 按域名" },
  { value: "https", label: "HTTPS · 按域名" },
];

const protocolOptions = [
  { value: "tcp", label: "TCP" },
  { value: "kcp", label: "KCP · 弱网更快" },
  { value: "quic", label: "QUIC" },
  { value: "websocket", label: "WebSocket · 走 443" },
];

const emptyTunnel = (): FrpTunnel => ({
  name: "",
  kind: "tcp",
  localIp: "127.0.0.1",
  localPort: 0,
  remotePort: 0,
  customDomains: [],
  enabled: true,
});

const toPort = (raw: string) => {
  const value = Number.parseInt(raw, 10);
  return Number.isFinite(value) && value > 0 ? value : 0;
};

const isDomainKind = (kind: string) => kind === "http" || kind === "https";

export default function Tunnels() {
  const [cfg, setCfg] = useState<FrpConfig>(defaultFrp);
  const [status, setStatus] = useState<FrpcStatus>({
    running: false,
    pid: null,
    lastExit: null,
    lastExitAt: null,
  });
  const [notice, setNotice] = useState<Hint | null>(null);
  const [issues, setIssues] = useState<string[]>([]);
  const [toml, setToml] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    if (!isTauri) {
      setLoaded(true);
      return;
    }
    api
      .frpGetConfig()
      .then((next) => {
        setCfg(next);
        setLoaded(true);
      })
      .catch((err) => {
        setNotice({ ok: false, text: String(err) });
        setLoaded(true);
      });
  }, []);

  // frpc 是子进程，界面得自己盯着
  useEffect(() => {
    if (!isTauri || !loaded) return;
    let alive = true;
    const poll = () => {
      api
        .frpcStatus()
        .then((next) => {
          if (alive) setStatus(next);
        })
        .catch(() => {});
    };
    poll();
    const timer = window.setInterval(poll, 2000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [loaded]);

  // 改一下就重新校验，别等点了启动才报错
  useEffect(() => {
    if (!isTauri || !loaded) return;
    const timer = window.setTimeout(() => {
      api
        .frpProblems(cfg)
        .then(setIssues)
        .catch(() => {});
    }, 200);
    return () => window.clearTimeout(timer);
  }, [cfg, loaded]);

  const patchServer = (patch: Partial<FrpConfig["server"]>) =>
    setCfg((prev) => ({ ...prev, server: { ...prev.server, ...patch } }));

  const patchTunnel = (index: number, patch: Partial<FrpTunnel>) =>
    setCfg((prev) => ({
      ...prev,
      tunnels: prev.tunnels.map((tunnel, i) => (i === index ? { ...tunnel, ...patch } : tunnel)),
    }));

  const addTunnel = () =>
    setCfg((prev) => ({ ...prev, tunnels: [...prev.tunnels, emptyTunnel()] }));

  const removeTunnel = (index: number) =>
    setCfg((prev) => ({ ...prev, tunnels: prev.tunnels.filter((_, i) => i !== index) }));

  const save = async () => {
    setBusy(true);
    try {
      await api.frpSaveConfig(cfg);
      setNotice({ ok: true, text: "已保存，frpc.toml 已重新生成" });
      return true;
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
      return false;
    } finally {
      setBusy(false);
    }
  };

  const start = async () => {
    if (!(await save())) return;
    setBusy(true);
    try {
      const pid = await api.frpcStart();
      setNotice({ ok: true, text: `frpc 已启动（pid ${pid}）` });
      setStatus(await api.frpcStatus());
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
    } finally {
      setBusy(false);
    }
  };

  const stop = async () => {
    setBusy(true);
    try {
      await api.frpcStop();
      setStatus(await api.frpcStatus());
      setNotice({ ok: true, text: "frpc 已停止" });
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
    } finally {
      setBusy(false);
    }
  };

  const preview = async () => {
    if (toml) {
      setToml(null);
      return;
    }
    try {
      setToml(await api.frpPreviewToml(cfg));
    } catch (err) {
      setNotice({ ok: false, text: String(err) });
    }
  };

  const dot = status.running ? "ok" : status.lastExit !== null ? "off" : "idle";
  const statusText = status.running
    ? `运行中 · pid ${status.pid}`
    : status.lastExit !== null
      ? `已停止，上次退出码 ${status.lastExit}`
      : "未启动";

  return (
    <div className="space-y-5">
      <Card className="px-4 py-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex min-w-0 items-center gap-2.5">
            <StatusDot state={dot} />
            <div className="leading-tight">
              <div className="text-[12.5px] text-[#e6edf3]">{statusText}</div>
              <div className="mt-0.5 text-[10.5px] text-[#5d6b80]">
                隧道都写进 frpc.toml，由这里的按钮启停
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-[#8b9bb0]">
              <input
                type="checkbox"
                checked={cfg.autoStart}
                onChange={(event) =>
                  setCfg((prev) => ({ ...prev, autoStart: event.target.checked }))
                }
                className="h-3.5 w-3.5 accent-sky-500"
              />
              随应用启动
            </label>
            {status.running ? (
              <Button variant="ghost" onClick={stop} disabled={busy || !isTauri}>
                <Square size={13} />
                停止
              </Button>
            ) : (
              <Button variant="primary" onClick={start} disabled={busy || !isTauri}>
                <Play size={13} />
                启动
              </Button>
            )}
            <Button onClick={save} disabled={busy || !isTauri}>
              保存
            </Button>
          </div>
        </div>

        {notice ? (
          <p
            className={`mt-2.5 text-[11px] ${notice.ok ? "text-emerald-300/80" : "text-rose-300/80"}`}
          >
            {notice.text}
          </p>
        ) : null}

        {issues.length > 0 ? (
          <ul className="mt-2.5 space-y-1">
            {issues.map((issue) => (
              <li key={issue} className="text-[11px] text-amber-300/80">
                · {issue}
              </li>
            ))}
          </ul>
        ) : null}
      </Card>

      <Card className="p-4">
        <SectionHeading
          title="frps 服务端"
          hint="这些都是 frpc 连服务端用的"
          badge={<Badge tone="sky">必填</Badge>}
        />
        <div className="grid grid-cols-12 gap-3">
          <div className="col-span-5">
            <Input
              label="地址"
              value={cfg.server.addr}
              onChange={(addr) => patchServer({ addr })}
              placeholder="frps.example.com"
              mono
            />
          </div>
          <div className="col-span-3">
            <Input
              label="端口"
              value={cfg.server.port ? String(cfg.server.port) : ""}
              onChange={(raw) => patchServer({ port: toPort(raw) })}
              placeholder="7000"
              type="number"
            />
          </div>
          <div className="col-span-4">
            <Select
              label="传输协议"
              value={cfg.server.protocol}
              onChange={(protocol) => patchServer({ protocol })}
              options={protocolOptions}
            />
          </div>
          <div className="col-span-8">
            <Input
              label="令牌 token"
              value={cfg.server.token}
              onChange={(token) => patchServer({ token })}
              placeholder="与服务端 auth.token 一致，没设就留空"
              type="password"
            />
          </div>
          <div className="col-span-4 flex items-end pb-2">
            <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-[#8b9bb0]">
              <input
                type="checkbox"
                checked={cfg.server.tls}
                onChange={(event) => patchServer({ tls: event.target.checked })}
                className="h-3.5 w-3.5 accent-sky-500"
              />
              启用 TLS 加密
            </label>
          </div>
        </div>
      </Card>

      <Card className="p-4">
        <SectionHeading
          title="隧道"
          hint={cfg.tunnels.length > 0 ? `共 ${cfg.tunnels.length} 条` : undefined}
        />

        {cfg.tunnels.length === 0 ? (
          <p className="rounded-lg border border-dashed border-[#1e2836] px-3 py-6 text-center text-[11.5px] text-[#4f5d70]">
            还没有隧道。加一条，填上本地端口和要对外用的端口就行。
          </p>
        ) : (
          <div className="space-y-3">
            {cfg.tunnels.map((tunnel, index) => (
              <div
                key={index}
                className="rounded-lg border border-[#1e2836] bg-[#0b1119] px-3 py-3"
              >
                <div className="grid grid-cols-12 items-end gap-3">
                  <div className="col-span-4">
                    <Input
                      label="名称"
                      value={tunnel.name}
                      onChange={(name) => patchTunnel(index, { name })}
                      placeholder="rdp"
                      mono
                    />
                  </div>
                  <div className="col-span-4">
                    <Select
                      label="类型"
                      value={tunnel.kind}
                      onChange={(kind) => patchTunnel(index, { kind })}
                      options={kindOptions}
                    />
                  </div>
                  <div className="col-span-3">
                    <Input
                      label="本机地址"
                      value={tunnel.localIp}
                      onChange={(localIp) => patchTunnel(index, { localIp })}
                      placeholder="127.0.0.1"
                      mono
                    />
                  </div>
                  <div className="col-span-1 flex justify-end pb-2">
                    <button
                      type="button"
                      onClick={() => removeTunnel(index)}
                      className="rounded-md p-1.5 text-[#5d6b80] transition-colors hover:bg-rose-500/10 hover:text-rose-300"
                      title="删除这条隧道"
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>

                  <div className="col-span-3">
                    <Input
                      label="本机端口"
                      value={tunnel.localPort ? String(tunnel.localPort) : ""}
                      onChange={(raw) => patchTunnel(index, { localPort: toPort(raw) })}
                      placeholder="3389"
                      type="number"
                    />
                  </div>

                  {isDomainKind(tunnel.kind) ? (
                    <div className="col-span-9">
                      <Input
                        label="访问域名"
                        value={tunnel.customDomains.join(", ")}
                        onChange={(raw) =>
                          patchTunnel(index, {
                            customDomains: raw
                              .split(",")
                              .map((item) => item.trim())
                              .filter(Boolean),
                          })
                        }
                        placeholder="gw.example.com，多个用逗号隔开"
                        mono
                      />
                    </div>
                  ) : (
                    <div className="col-span-3">
                      <Input
                        label="远程端口"
                        value={tunnel.remotePort ? String(tunnel.remotePort) : ""}
                        onChange={(raw) => patchTunnel(index, { remotePort: toPort(raw) })}
                        placeholder="13389"
                        type="number"
                      />
                    </div>
                  )}

                  <div className="col-span-3 flex items-center pb-2">
                    <label className="flex cursor-pointer items-center gap-1.5 text-[11px] text-[#8b9bb0]">
                      <input
                        type="checkbox"
                        checked={tunnel.enabled}
                        onChange={(event) => patchTunnel(index, { enabled: event.target.checked })}
                        className="h-3.5 w-3.5 accent-sky-500"
                      />
                      启用
                    </label>
                  </div>
                </div>
              </div>
            ))}
          </div>
        )}

        <div className="mt-3 flex items-center justify-between">
          <Button onClick={addTunnel}>
            <Plus size={13} />
            添加隧道
          </Button>
          <Button variant="subtle" onClick={preview}>
            {toml ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
            <Code2 size={13} />
            看一眼生成的配置
          </Button>
        </div>

        {toml ? (
          <pre className="mt-3 max-h-72 overflow-auto rounded-lg border border-[#1e2836] bg-[#080d14] p-3 text-[11px] leading-relaxed text-[#8b9bb0]">
            {toml}
          </pre>
        ) : null}
      </Card>

      <p className="px-1 text-[10.5px] leading-relaxed text-[#4f5d70]">
        frpc 以子进程方式运行，应用退出时会一起停掉。Windows Defender 可能把 frpc.exe 报成
        PUA:Win32/FRProxy，需要在「病毒和威胁防护 → 排除项」里放行安装目录。
      </p>
    </div>
  );
}
