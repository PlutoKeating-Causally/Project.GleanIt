#!/usr/bin/env bash
# release-kit build command for one Linux tarball (release-kit.json): scripts/releases/linux.sh x64|arm64.
# Built with cargo-zigbuild against glibc 2.35, so the floor does not follow this machine's glibc; arm64 is
# cross-compiled. Pinned zig and cargo-zigbuild live in the ignored target/release-tools; staging happens in
# $RELEASE_RUN_DIR. The tarball holds bin/ (glit, three links to it and the web console), icons, LICENSE and VERSION.
# glit answers to all four names (crates/gleanit-daemon/src/bin/glit.rs). A tarball stays within 5,000,000 bytes.
# Needs 7z, whose deflate is a few percent tighter than gzip's.
set -euo pipefail

arch=${1:?usage: scripts/releases/linux.sh x64|arm64}
case "$arch" in x64) target=x86_64-unknown-linux-gnu ;; arm64) target=aarch64-unknown-linux-gnu ;; *) echo "unknown arch $arch" >&2; exit 2 ;; esac
glibc=2.35
cd "$(git rev-parse --show-toplevel)"
tools=$PWD/target/release-tools

[ -x "$tools/venv/bin/python" ] || python3 -m venv "$tools/venv"
[ "$("$tools/venv/bin/python" -m ziglang version 2>/dev/null)" = 0.13.0 ] || "$tools/venv/bin/pip" install -q ziglang==0.13.0
# 0.24 drops rustc's aarch64 --fix-cortex-a53-843419, which zig's linker rejects.
[ "$("$tools/bin/cargo-zigbuild" --version 2>/dev/null)" = "cargo-zigbuild 0.24.1" ] || cargo install -q --locked --force --root "$tools" cargo-zigbuild@0.24.1
export PATH="$tools/bin:$tools/venv/bin:$PATH"
rustup target add "$target" >/dev/null
rustup component add llvm-tools >/dev/null 2>&1
objcopy=$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/llvm-objcopy

(cd surfaces/web && npm ci --no-audit --no-fund && npm run build)
cargo zigbuild --release --locked --target "$target.$glibc" \
  -p gleanit-daemon --bin glit

stage=$RELEASE_RUN_DIR/gleanit-$RELEASE_VERSION-linux-$arch
built=${CARGO_TARGET_DIR:-target}/$target/release
rm -rf "$stage"
mkdir -p "$stage/bin" target/release-kit
# Panics abort, so nothing reads the unwind tables; they are a tenth of the file.
"$objcopy" --remove-section=.eh_frame --remove-section=.eh_frame_hdr "$built/glit" "$stage/bin/glit"
chmod 0755 "$stage/bin/glit"
for name in gleanitd gleanit-sandbox-exec gleanit-tray; do ln -s glit "$stage/bin/$name"; done
cp -r surfaces/web/dist "$stage/bin/web"
install -m 0644 LICENSE "$stage/LICENSE"
icons="$stage/share/icons/hicolor"
mkdir -p "$icons/scalable/apps" "$icons/48x48/apps"
install -m 0644 surfaces/linux/resources/icons/hicolor/48x48/apps/org.gleanit.Desktop.png "$icons/48x48/apps/"
install -m 0644 surfaces/linux/resources/org.gleanit.Desktop.svg "$icons/scalable/apps/"
printf '%s\n' "$RELEASE_VERSION" > "$stage/VERSION"

package=target/release-kit/gleanit-$RELEASE_VERSION-linux-$arch.tar.gz
rm -f "$package"
tar --sort=name --owner=0 --group=0 --numeric-owner -cf "$stage.tar" -C "$stage" .
7z a -tgzip -mx=9 -mfb=258 -mpass=15 "$package" "$stage.tar" >/dev/null
rm -rf "$stage" "$stage.tar"
size=$(stat -c %s "$package")
echo "$package: $size bytes"
[ "$size" -le 5000000 ] || { echo "the tarball is larger than 5,000,000 bytes" >&2; exit 1; }
