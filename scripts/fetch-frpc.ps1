# 下载 frpc.exe 到 agent/src-tauri/binaries/，Tauri 打包时当 sidecar 用。
#
# 二进制不进仓库：十几 MB，而且 frp 升级频率跟本项目的发版节奏完全无关。
# 本地第一次构建前跑一次，CI 里在打包前跑一次。
param(
  [string]$Version = "0.72.0",
  [string]$Sha256 = "5197c1b69564089cdc229fc1260a0e25db1e722b1b7db45fe1542c3c43edf9ae"
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$destDir = Join-Path $root "agent/src-tauri/binaries"
$dest = Join-Path $destDir "frpc-x86_64-pc-windows-msvc.exe"

if (Test-Path $dest) {
  Write-Host "已存在：$dest"
  exit 0
}

$zipName = "frp_${Version}_windows_amd64.zip"
# 国内直连 GitHub 经常被掐，镜像放第二个兜底
$urls = @(
  "https://github.com/fatedier/frp/releases/download/v$Version/$zipName",
  "https://ghfast.top/https://github.com/fatedier/frp/releases/download/v$Version/$zipName"
)

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("frp-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null

try {
  $zip = Join-Path $tmp $zipName
  $downloaded = $false

  foreach ($url in $urls) {
    Write-Host "下载 $url"
    if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
      & curl.exe -fL --connect-timeout 15 --max-time 600 -o $zip $url
      if ($LASTEXITCODE -eq 0) {
        $downloaded = $true
        break
      }
    } else {
      try {
        Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
        $downloaded = $true
        break
      } catch {
        Write-Host "失败：$($_.Exception.Message)"
      }
    }
  }

  if (-not $downloaded) {
    throw "下载失败：所有源都不可用"
  }

  $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
  if ($actual -ne $Sha256.ToLower()) {
    throw "校验失败：期望 $Sha256，实际 $actual"
  }

  Expand-Archive -Path $zip -DestinationPath $tmp -Force
  New-Item -ItemType Directory -Force -Path $destDir | Out-Null
  Copy-Item (Join-Path $tmp "frp_${Version}_windows_amd64/frpc.exe") $dest -Force
  Write-Host "已写入 $dest"
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
