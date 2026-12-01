import { useEffect, useState } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";

// 浏览器里跑（pnpm dev）时没有 Tauri 运行时，按钮只作展示
const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type Win = ReturnType<typeof getCurrentWindow>;

export default function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!isTauri) return;
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: UnlistenFn | undefined;

    const sync = () => {
      win
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => {});
    };

    sync();
    win
      .onResized(sync)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const run = (action: (win: Win) => Promise<unknown>) => {
    if (!isTauri) return;
    action(getCurrentWindow()).catch(() => {});
  };

  return (
    <div className="flex h-full items-stretch">
      <button
        type="button"
        aria-label="最小化"
        onClick={() => run((win) => win.minimize())}
        className="grid w-11 place-items-center text-[#8b9bb0] transition-colors hover:bg-[#1a2330] hover:text-[#e6edf3]"
      >
        <Minus size={14} strokeWidth={2} />
      </button>

      <button
        type="button"
        aria-label={maximized ? "还原" : "最大化"}
        onClick={() => run((win) => win.toggleMaximize())}
        className="grid w-11 place-items-center text-[#8b9bb0] transition-colors hover:bg-[#1a2330] hover:text-[#e6edf3]"
      >
        {maximized ? <Copy size={12} strokeWidth={2} /> : <Square size={11} strokeWidth={2} />}
      </button>

      <button
        type="button"
        aria-label="关闭"
        onClick={() => run((win) => win.close())}
        className="grid w-11 place-items-center text-[#8b9bb0] transition-colors hover:bg-[#e81123] hover:text-white"
      >
        <X size={15} strokeWidth={2} />
      </button>
    </div>
  );
}
