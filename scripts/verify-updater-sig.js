// 校验更新包的 minisign 签名，用的是「客户端内置的那把公钥」——
// 也就是 agent/src-tauri/tauri.conf.json 里的 plugins.updater.pubkey。
//
// 之前就栽过一次：公钥从 .pub 文件手抄进配置时错了一个字符，签出来的包
// 客户端全部验签失败，而那时候没有任何一步会去验证这件事。
//
// 用法：node scripts/verify-updater-sig.js <安装包> <latest.json 或 .sig 文件>
// 退出码非 0 表示校验失败。

const crypto = require("crypto");
const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(__dirname, "..");
const CONFIG = path.join(ROOT, "agent/src-tauri/tauri.conf.json");

function fail(message) {
  console.error(`签名校验失败：${message}`);
  process.exit(1);
}

/** 把一个 minisign 文件内容（可能又被 base64 包了一层）解析成 { alg, keyId, bytes } */
function parseMinisign(raw, kind, expectedLength) {
  let text = raw.trim();
  if (!text.includes("untrusted comment:")) {
    text = Buffer.from(text, "base64").toString("utf8");
  }
  const lines = text.split(/\r?\n/).filter((line) => line && !line.startsWith("untrusted comment:") && !line.startsWith("trusted comment:"));
  if (lines.length === 0) fail(`${kind} 里找不到签名数据`);
  const bytes = Buffer.from(lines[0], "base64");
  if (bytes.length !== expectedLength) fail(`${kind} 长度不对：${bytes.length}，应为 ${expectedLength}`);
  return { alg: bytes.subarray(0, 2).toString("ascii"), keyId: bytes.subarray(2, 10), bytes: bytes.subarray(10) };
}

function signatureFrom(source) {
  if (!source.endsWith(".json")) {
    return fs.readFileSync(source, "utf8");
  }
  const manifest = JSON.parse(fs.readFileSync(source, "utf8"));
  const signature = manifest?.platforms?.["windows-x86_64"]?.signature;
  if (!signature) fail("latest.json 里没有 windows-x86_64 的 signature");
  return signature;
}

const [artifactPath, signaturePath] = process.argv.slice(2);
if (!artifactPath || !signaturePath) {
  console.error("用法：node scripts/verify-updater-sig.js <安装包> <latest.json 或 .sig>");
  process.exit(2);
}

const pubkeyB64 = JSON.parse(fs.readFileSync(CONFIG, "utf8")).plugins?.updater?.pubkey;
if (!pubkeyB64) fail("tauri.conf.json 里没有 plugins.updater.pubkey");

const publicKey = parseMinisign(pubkeyB64, "公钥", 42);
const signature = parseMinisign(signatureFrom(signaturePath), "签名", 74);

if (signature.alg !== "ED") fail(`不认识的签名算法 ${signature.alg}（只支持预哈希的 ED）`);
if (!publicKey.keyId.equals(signature.keyId)) {
  fail(`公钥 keyId ${publicKey.keyId.toString("hex")} 与签名 keyId ${signature.keyId.toString("hex")} 不一致，配置里的公钥不是签名用的那把`);
}

const data = fs.readFileSync(artifactPath);
const digest = crypto.createHash("blake2b512").update(data).digest();
const spki = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), publicKey.bytes]);
const key = crypto.createPublicKey({ key: spki, format: "der", type: "spki" });

if (!crypto.verify(null, digest, key, signature.bytes)) {
  fail(`${path.basename(artifactPath)} 与配置里的公钥对不上`);
}

console.log(
  `签名校验通过：${path.basename(artifactPath)}（keyId ${publicKey.keyId.toString("hex").toUpperCase()}，${data.length} 字节）`
);
