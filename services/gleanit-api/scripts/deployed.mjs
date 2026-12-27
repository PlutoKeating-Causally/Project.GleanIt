// 推送 main 之后跑：等线上换成包含服务端最新改动的那个提交。等不到就以非零退出，去看构建日志。
import { execFileSync } from "node:child_process";

const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
git("fetch", "-q", "origin", "main");
const wanted = git("log", "-1", "--format=%H", "origin/main", "--", ".");
const includes = (live) => {
  try {
    git("merge-base", "--is-ancestor", wanted, live);
    return true;
  } catch {
    return false;
  }
};

let live = "";
for (let attempt = 0; attempt < 40; attempt += 1) {
  if (attempt > 0) await new Promise((done) => setTimeout(done, 10_000));
  live = await fetch("https://gleanit.causally.xyz/health", { signal: AbortSignal.timeout(10_000) })
    .then((response) => response.json())
    .then((health) => health.commit ?? "")
    .catch(() => "");
  if (live !== "" && includes(live)) {
    console.log(`线上是 ${live.slice(0, 8)}，包含服务端最近一次改动 ${wanted.slice(0, 8)}。`);
    process.exit(0);
  }
}
console.error(`线上还是 ${live.slice(0, 8) || "没有写明提交的版本"}，没有 ${wanted.slice(0, 8)}。看 Cloudflare 上 gleanit-api 的构建日志。`);
process.exit(1);
