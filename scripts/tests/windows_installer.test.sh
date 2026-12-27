#!/usr/bin/env bash
# 在一次性的 wine 目录里走完 Windows 安装包的一生：装、升级、接上一个假的 Claude Code、卸载。
# 用法：bash scripts/tests/windows_installer.test.sh target/release-kit/gleanit-setup-X.Y.Z.exe [旧版安装包]
# 升级要和全新安装一个样：程序目录逐字节一致，数据完好，编程工具开着也装得上。给了旧版安装包就从它升上来。
# 需要 wine、xvfb-run 与 wrestool；缺了退出 77，不算通过。窗口、真实的编程工具与登录自启仍要在 Windows 上验收。
set -euo pipefail

setup=$(realpath "${1:?用法：windows_installer.test.sh <安装包> [旧版安装包]}")
old=$(realpath "${2:-$setup}")
command -v wine >/dev/null && command -v xvfb-run >/dev/null && command -v wrestool >/dev/null || { echo "缺 wine、xvfb-run 或 wrestool" >&2; exit 77; }
if [ -z "${GLEANIT_WINE_TEST:-}" ]; then
  GLEANIT_WINE_TEST=1 exec xvfb-run -a bash "$0" "$setup" "$old"
fi

root=$(mktemp -d "${TMPDIR:-/var/tmp}/gleanit-wine.XXXXXX")
export HOME=$root/home WINEPREFIX=$root/prefix WINEARCH=win64 WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml=" GLIT_NO_BROWSER=1
mkdir -p "$HOME"
trap 'wine wineboot -k >/dev/null 2>&1 || true; rm -rf "$root"' EXIT
# 先取全输出再比对：grep -q 提前关管道会让 Windows 程序写输出时报错。
shows() { local want=$1 out; shift; out=$(wine "$@" 2>/dev/null || true); grep -q "$want" <<<"$out"; }
fail() { echo "FAIL: $*" >&2; exit 1; }
run_key='HKCU\Software\Microsoft\Windows\CurrentVersion\Run'

wine wineboot -i >/dev/null 2>&1
user=$(find "$WINEPREFIX/drive_c/users" -mindepth 1 -maxdepth 1 -type d ! -name Public | head -1)
app=$user/AppData/Local/GleanIt.App
glit=$app/bin/glit.exe
mkdir -p "$user/.local/bin" "$user/.claude"
printf '@echo off\r\necho %%*>> "%%USERPROFILE%%\\calls.txt"\r\necho 2.1.4 (Claude Code)\r\n' > "$user/.local/bin/claude.cmd"

install() { timeout 240 wine "$1" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART; }
# 程序目录里的每个文件和它的内容。unins000.dat 是安装程序自己的日志，每装一次都会续写。
programs() { (cd "$app" && find . -type f ! -name unins000.dat -print0 | sort -z | xargs -0 sha256sum); }
one_daemon() {
  shows '在运行' "$glit" status || fail "$1 之后后台程序没有运行"
  daemons=$(pgrep -f 'GleanIt.App.*gleanitd\.exe' || true)
  [ "$(wc -w <<<"$daemons")" = 1 ] || fail "$1 之后应当只有一个后台程序：$daemons"
}
# 他是谁、编号是什么，都在这两份里；升级前后要一字不差。
keepsakes() { (cd "$user/AppData/Local/GleanIt" && sha256sum identity/keys.json mine.txt); }

install "$setup" || fail "首次安装没有成功"
one_daemon 首次安装
programs > "$root/fresh"

if [ "$old" != "$setup" ]; then
  timeout 120 wine "$app/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART || fail "换成旧版之前没有卸载成功"
  for _ in $(seq 30); do [ -e "$app" ] || break; sleep 1; done
  install "$old" || fail "旧版没有装上"
  one_daemon 旧版
fi
before=$daemons
mkdir -p "$app/bin/web/assets" "$app/gone"
touch "$app/old.dll" "$app/bin/old.exe" "$app/bin/web/assets/old.js" "$app/gone/old.txt"
echo 我自己放的 > "$user/AppData/Local/GleanIt/mine.txt"
wine "$glit" bring "$(winepath -w "$user/AppData/Local/GleanIt/mine.txt")" >/dev/null 2>&1 || fail "带不进往事"
records=$(wine "$glit" status 2>/dev/null | grep '^记录')
keepsakes > "$root/kept"
# 编程工具开着：它的工具通道占着 glit.exe。
(sleep 300 | wine "$glit" mcp >/dev/null 2>&1) &
for _ in $(seq 20); do pgrep -f 'glit\.exe mcp' >/dev/null && break; sleep 0.5; done
pgrep -f 'glit\.exe mcp' >/dev/null || fail "工具通道没有开起来"

install "$setup" || fail "编程工具开着时升级没有成功"
one_daemon 升级
[ "$daemons" != "$before" ] || fail "升级之后还是旧的后台程序在跑"
programs | diff "$root/fresh" - || fail "升级后的程序目录和全新安装不一样"
[ -z "$(find "$app" -type d -empty)" ] || fail "升级后留下了空目录"
keepsakes | diff "$root/kept" - || fail "升级动了用户的数据"
[ "$(wine "$glit" status 2>/dev/null | grep '^记录')" = "$records" ] || fail "升级之后往事的条数变了"
for exe in "$app"/bin/*.exe "$app/window/GleanIt.App.exe"; do
  wrestool -l --type=14 "$exe" | grep -q . || fail "$exe 没有图标"
done
shows 'gleanitd.exe' reg query "$run_key" || fail "没有登记登录自启"
shows 'GleanIt.App' reg query 'HKCU\Environment' /v Path || fail "PATH 里没有 glit"
[ -f "$app/window/GleanIt.App.exe" ] || fail "没有装上窗口程序"
[ -f "$user/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/GleanIt.lnk" ] || fail "开始菜单里没有 GleanIt"
grep -q 'plugin install gleanit@gleanit-local' "$user/calls.txt" || fail "没有接上编程工具"
grep -q "GleanIt.App..bin..glit.exe' statusline" "$user/.claude/settings.json" || fail "状态栏命令不对"
! grep -rqF '\\\\?\\' "$user/AppData/Local/GleanIt/hosts" "$user/.claude/settings.json" || fail "写进配置的路径带了系统前缀"

(sleep 300 | wine "$glit" mcp >/dev/null 2>&1) &
sleep 3
timeout 120 wine "$app/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART || fail "卸载没有成功"
for _ in $(seq 30); do [ -e "$app" ] || break; sleep 1; done
[ ! -e "$app" ] || fail "程序目录没有删干净"
! shows GleanIt reg query "$run_key" || fail "登录自启没有撤下"
! grep -qs statusline "$user/.claude/settings.json" || fail "状态栏命令没有撤下"
[ -f "$user/AppData/Local/GleanIt/spine/spine.sqlite" ] || fail "卸载把记忆删掉了"
echo "windows installer: ok"
