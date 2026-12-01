export function formatTime(ts: number) {
  if (!Number.isFinite(ts) || ts <= 0) return "--:--:--";
  const date = new Date(ts);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

export function relativeTime(ts: number | null, now: number) {
  if (!ts) return "从未";
  const seconds = Math.max(0, Math.round((now - ts) / 1000));
  if (seconds < 5) return "刚刚";
  if (seconds < 60) return `${seconds} 秒前`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)} 分钟前`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} 小时前`;
  return `${Math.floor(seconds / 86400)} 天前`;
}

export function countdown(ts: number | null, now: number) {
  if (!ts) return "--";
  const seconds = Math.max(0, Math.round((ts - now) / 1000));
  if (seconds <= 0) return "即将";
  return `${seconds}s`;
}
