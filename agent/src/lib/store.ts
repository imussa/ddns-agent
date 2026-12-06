import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  defaultReporter,
  isTauri,
  type AppInfo,
  type RegisterAck,
  type ReportResult,
  type ReporterState,
  type StatusPayload,
  type UpdateInfo,
  type UpdateProgress,
} from "./api";

export interface LogLine {
  ts: number;
  level: string;
  msg: string;
}

export type UpdateStatus = "idle" | "checking" | "available" | "latest" | "installing" | "error";

export interface UpdateState {
  status: UpdateStatus;
  /** 服务端声明的版本，没查到就是 null */
  version: string | null;
  notes: string;
  message: string | null;
  downloaded: number;
  total: number | null;
  checkedAt: number | null;
}

const defaultUpdate: UpdateState = {
  status: "idle",
  version: null,
  notes: "",
  message: null,
  downloaded: 0,
  total: null,
  checkedAt: null,
};

let status: StatusPayload = { status: "disconnected", detail: "" };
let reporter: ReporterState = defaultReporter;
let registerAck: RegisterAck | null = null;
let lastResult: ReportResult | null = null;
let appInfo: AppInfo | null = null;
let update: UpdateState = defaultUpdate;
let logs: LogLine[] = [];

const listeners = new Set<() => void>();
const notify = () => listeners.forEach((fn) => fn());

const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
};

const readStatus = () => status;
const readReporter = () => reporter;
const readRegisterAck = () => registerAck;
const readLastResult = () => lastResult;
const readAppInfo = () => appInfo;
const readLogs = () => logs;
const readUpdate = () => update;

export const useMqttStatus = () => useSyncExternalStore(subscribe, readStatus);
export const useReporter = () => useSyncExternalStore(subscribe, readReporter);
export const useRegisterAck = () => useSyncExternalStore(subscribe, readRegisterAck);
export const useLastResult = () => useSyncExternalStore(subscribe, readLastResult);
/** 运行中二进制的真实版本与构建信息，界面上所有版本号都从这里取 */
export const useAppInfo = () => useSyncExternalStore(subscribe, readAppInfo);
export const useLogs = () => useSyncExternalStore(subscribe, readLogs);
export const useUpdate = () => useSyncExternalStore(subscribe, readUpdate);

export function setStatus(next: StatusPayload) {
  status = next;
  notify();
}

export function setReporter(next: ReporterState) {
  reporter = next;
  notify();
}

export function setRegisterAck(next: RegisterAck | null) {
  registerAck = next;
  notify();
}

export function setLastResult(next: ReportResult | null) {
  lastResult = next;
  notify();
}

export function setAppInfo(next: AppInfo | null) {
  appInfo = next;
  notify();
}

export function addLog(line: LogLine) {
  logs = [...logs, line].slice(-200);
  notify();
}

export function clearLogs() {
  logs = [];
  notify();
}

export function patchUpdate(patch: Partial<UpdateState>) {
  update = { ...update, ...patch };
  notify();
}

let started = false;

export async function initBridge() {
  if (started) return;
  started = true;
  if (!isTauri) return;

  await listen<StatusPayload>("mqtt://status", (event) => setStatus(event.payload));
  await listen<ReporterState>("reporter://state", (event) => setReporter(event.payload));
  await listen<RegisterAck>("mqtt://register", (event) => setRegisterAck(event.payload));
  await listen<ReportResult>("mqtt://result", (event) => setLastResult(event.payload));
  await listen<LogLine>("app://log", (event) => addLog(event.payload));
  await listen<UpdateInfo>("updater://available", (event) =>
    patchUpdate({
      status: "available",
      version: event.payload.version,
      notes: event.payload.notes,
      checkedAt: Date.now(),
    }),
  );
  await listen<UpdateProgress>("updater://progress", (event) =>
    patchUpdate({
      status: "installing",
      downloaded: event.payload.downloaded,
      total: event.payload.total,
    }),
  );

  try {
    setStatus(await api.status());
    setReporter(await api.reporterState());
    setLastResult(await api.lastResult());
    setAppInfo(await api.appInfo());
    // 启动那一刻窗口还没加载完，那时的日志没人接，这里补回来
    for (const msg of await api.startupNotes()) {
      addLog({ ts: Date.now(), level: "WARN", msg });
    }
  } catch {
    /* 状态拉取失败不阻塞界面 */
  }
}
