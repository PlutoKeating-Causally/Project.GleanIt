#!/usr/bin/env bash
# 记忆效果评测，一条命令：下载数据集（约 280 MB，核对摘要）、编译、跑完、把表写进报告。
# 用法：bash scripts/bench/memory.sh [--qa]
#   --qa  另外用本机的 `claude`（Haiku 档）答 40 题并判分，共 240 次调用；答过的存盘，不重复花费。
# 数据与中间结果放在 GLEANIT_BENCH_CACHE，默认 ~/.cache/gleanit-bench；不碰 ~/.gleanit。
set -euo pipefail
cd "$(dirname "$0")/../.."
cache="${GLEANIT_BENCH_CACHE:-$HOME/.cache/gleanit-bench}"
report="docs/bench/memory-benchmarks-2026-12-27.md"
mkdir -p "$cache"

sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
fetch() { # 文件名 摘要 地址
  local file="$cache/$1"
  if [ ! -f "$file" ] || [ "$(sum "$file")" != "$2" ]; then
    echo "下载 $1" >&2
    curl -fL --retry 3 -o "$file.part" "$3"
    [ "$(sum "$file.part")" = "$2" ] || { echo "$1 的摘要对不上，停下" >&2; exit 1; }
    mv "$file.part" "$file"
  fi
}
# LongMemEval，MIT
fetch longmemeval_s_cleaned.json d6f21ea9d60a0d56f34a05b609c79c88a451d2ae03597821ea3d5a9678c3a442 \
  https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/98d7416c24c778c2fee6e6f3006e7a073259d48f/longmemeval_s_cleaned.json
# LoCoMo，CC BY-NC 4.0，只用于评测
fetch locomo10.json 79fa87e90f04081343b8c8debecb80a9a6842b76a7aa537dc9fdf651ea698ff4 \
  https://raw.githubusercontent.com/snap-research/locomo/3eb6f2c585f5e1699204e3c3bdf7adc5c28cb376/data/locomo10.json

# 评测里的后台程序不回想、不发通知。编译只求跑得快，不做发行版的体积优化。
export GLEANIT_REFLECT=0 GLEANIT_NOTIFY=0
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=2
exec cargo run --release --target-dir target/bench -p gleanit-daemon --example memory_bench -- "$cache" "$report" "$@"
