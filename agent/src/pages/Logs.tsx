import { Trash2 } from "lucide-react";
import { Card } from "../components/ui";
import { formatTime } from "../lib/format";
import { clearLogs, useLogs } from "../lib/store";

const levelStyle: Record<string, string> = {
  INFO: "text-[#7d8da1]",
  WARN: "text-amber-300",
  ERROR: "text-rose-300",
  DEBUG: "text-[#4f5d70]",
};

export default function Logs() {
  const logs = useLogs();

  return (
    <Card className="overflow-hidden">
      <div className="flex items-center justify-between border-b border-[#1a2330] px-4 py-2.5">
        <span className="text-[11.5px] text-[#7d8da1]">运行日志 · {logs.length} 条</span>
        <button
          type="button"
          onClick={clearLogs}
          className="flex items-center gap-1 text-[10.5px] text-[#5d6b80] transition-colors hover:text-[#c7d3e0]"
        >
          <Trash2 size={11} />
          清空
        </button>
      </div>

      {logs.length === 0 ? (
        <div className="px-4 py-12 text-center text-[11.5px] text-[#4f5d70]">还没有日志</div>
      ) : (
        <div
          className="max-h-[calc(100vh-250px)] divide-y divide-[#131b26] overflow-y-auto"
          data-selectable
        >
          {logs.map((line, index) => (
            <div key={index} className="flex items-start gap-3 px-4 py-[7px] font-mono text-[11px]">
              <span className="shrink-0 text-[#4a5769]">{formatTime(line.ts)}</span>
              <span className={`w-12 shrink-0 ${levelStyle[line.level] ?? levelStyle.INFO}`}>
                {line.level}
              </span>
              <span className="min-w-0 break-all text-[#9aa9bb]">{line.msg}</span>
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}
