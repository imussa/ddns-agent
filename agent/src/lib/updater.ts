import { api, isTauri } from "./api";
import { patchUpdate } from "./store";

/** 手动检查更新：结果推到 store，界面订阅 useUpdate */
export async function checkForUpdate() {
  if (!isTauri) return;
  patchUpdate({ status: "checking", message: null });
  try {
    const info = await api.updateCheck();
    patchUpdate(
      info
        ? {
            status: "available",
            version: info.version,
            notes: info.notes,
            checkedAt: Date.now(),
          }
        : { status: "latest", version: null, notes: "", checkedAt: Date.now() },
    );
  } catch (err) {
    patchUpdate({ status: "error", message: String(err) });
  }
}

/** 下载并交给安装包；Windows 上装完进程会被直接结束，正常不会返回 */
export async function installUpdate() {
  if (!isTauri) return;
  patchUpdate({ status: "installing", downloaded: 0, total: null, message: null });
  try {
    await api.updateInstall();
  } catch (err) {
    patchUpdate({ status: "error", message: String(err) });
  }
}
