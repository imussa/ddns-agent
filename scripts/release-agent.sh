#!/usr/bin/env bash
# 打客户端安装包，签好名，生成服务端要托管的更新清单。
#
# 用法：scripts/release-agent.sh [--notes "本版改了什么"]
#
# 前置：
#   - 签名私钥在 ~/.ddns/updater.key（pnpm tauri signer generate 生成，永远不进仓库）
#   - 版本号改 agent/src-tauri/tauri.conf.json（Cargo.toml 的 version 一起改）
#
# 产物落在 server/updates/，整个目录同步到 ECS 的 server/updates/ 即可；
# 容器把那里只读挂到 /app/updates，客户端从 /updates/latest.json 查版本。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
AGENT="$ROOT/agent"
OUT="$ROOT/server/updates"
KEY="${TAURI_SIGNING_PRIVATE_KEY:-$HOME/.ddns/updater.key}"
BASE_URL="${PUBLIC_BASE_URL:-https://ddns.cloud.imussa.cn}"

NOTES=""
while [ $# -gt 0 ]; do
  case "$1" in
    --notes)
      NOTES="${2:-}"
      shift 2
      ;;
    *)
      echo "未知参数：$1" >&2
      exit 2
      ;;
  esac
done

if [ ! -f "$KEY" ]; then
  echo "找不到签名私钥：$KEY" >&2
  echo "先生成一次：cd agent && pnpm tauri signer generate -w ~/.ddns/updater.key" >&2
  exit 1
fi

VERSION="$(sed -n 's/.*"version": *"\([^"]*\)".*/\1/p' "$AGENT/src-tauri/tauri.conf.json" | head -1)"
if [ -z "$VERSION" ]; then
  echo "读不到 agent/src-tauri/tauri.conf.json 里的版本号" >&2
  exit 1
fi

echo "==> 构建 $VERSION 并签名"
cd "$AGENT"
TAURI_SIGNING_PRIVATE_KEY="$KEY" pnpm tauri build --config src-tauri/tauri.release.conf.json

MSI="$AGENT/src-tauri/target/release/bundle/msi/DDNS Agent_${VERSION}_x64_zh-CN.msi"
SIG="$MSI.sig"
if [ ! -f "$SIG" ]; then
  echo "签名文件没生成：$SIG" >&2
  echo "确认 --config 里 createUpdaterArtifacts 生效、私钥可读" >&2
  exit 1
fi

# 安装包名里的空格换成下划线，客户端拿 URL 直接下，省得处理百分号编码
NAME="ddns-agent_${VERSION}_x64.msi"
mkdir -p "$OUT"
cp "$MSI" "$OUT/$NAME"

SIGNATURE="$(tr -d '\r\n' < "$SIG")"
node -e '
const fs = require("fs");
const [out, version, notes, url, signature] = process.argv.slice(1);
const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString().replace(/\.\d+Z$/, "Z"),
  platforms: { "windows-x86_64": { signature, url } },
};
fs.writeFileSync(out, JSON.stringify(manifest, null, 2) + "\n");
' "$OUT/latest.json" "$VERSION" "$NOTES" "$BASE_URL/updates/$NAME" "$SIGNATURE"

echo "==> 清单写到 $OUT/latest.json"
cat "$OUT/latest.json"
echo
echo "==> 校验签名与客户端内置公钥是否匹配"
node "$ROOT/scripts/verify-updater-sig.js" "$OUT/$NAME" "$OUT/latest.json"
echo
echo "把 $OUT 里的 latest.json 和 $NAME 同步到 ECS 的 server/updates/ 即可。"
