// 部署正式 Worker，再只读核对线上：答话的是这个提交、公开接口能读、要登录的接口拦得住。
// 任何一步不对就以非零退出：Cloudflare 的这次构建记为失败，GitHub 上这个提交旁边是红叉。
import { execFileSync } from "node:child_process";

const ORIGIN = "https://gleanit.causally.xyz";
const commit = process.env.WORKERS_CI_COMMIT_SHA ?? execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();

execFileSync(
  "npx",
  ["wrangler", "deploy", "-c", "wrangler.production.jsonc", "--keep-vars", "--var", `BUILD_COMMIT:${commit}`, "--message", commit],
  { stdio: "inherit" },
);

const read = (path) => fetch(ORIGIN + path, { headers: { "Cache-Control": "no-cache" }, signal: AbortSignal.timeout(10_000) });
const checks = [
  ["/health 答的是这个提交", async () => (await (await read("/health")).json()).commit === commit],
  ["/api/version 读得到各平台的包", async () => Object.values(await (await read("/api/version")).json()).every((item) => item.version)],
  ["/api/devices 不登录进不去", async () => (await read("/api/devices")).status === 401],
];

// 新版本传到各地要几秒。
let failing = checks;
for (let attempt = 0; attempt < 12 && failing.length > 0; attempt += 1) {
  if (attempt > 0) await new Promise((done) => setTimeout(done, 5_000));
  const passed = await Promise.all(failing.map(([, check]) => check().catch(() => false)));
  failing = failing.filter((_, index) => !passed[index]);
}
for (const [name] of checks) console.log(`${failing.some(([other]) => other === name) ? "不对" : "通过"}  ${name}`);
if (failing.length > 0) process.exit(1);
