#!/bin/bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FC="$ROOT/upstreams/filmcraft"
PIN="649f2768dcfa3dfd41bbff4d8b8321d9b7393ab0"
ARCHIVE="$ROOT/runtime/tunnel-client-v0.0.22-darwin-arm64.zip"
SHA="85541db39120f94203903ee81dffc941d26b1d26b3106c4c0721f1e1d44f2d6a"
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || { echo "Build requires an Apple Silicon Mac."; exit 1; }
command -v cargo >/dev/null; command -v rustup >/dev/null; xcodebuild -version; xcrun --sdk macosx --show-sdk-version
export MACOSX_DEPLOYMENT_TARGET=27.0
mkdir -p "$ROOT/upstreams" "$ROOT/runtime" "$ROOT/build" "$ROOT/dist"
if [[ ! -d "$FC/.git" ]]; then
  git init "$FC"; git -C "$FC" remote add origin https://github.com/storytold/filmcraft.git
  git -C "$FC" fetch --depth 1 origin "$PIN"
  git -C "$FC" checkout --detach FETCH_HEAD
fi
if git -C "$FC" apply --reverse --check "$ROOT/patches/filmcraft-aperture.patch" 2>/dev/null; then
  echo "ApertureCut integration already present"
else
  [[ "$(git -C "$FC" rev-parse HEAD)" == "$PIN" ]] || { echo "Unexpected FilmCraft revision"; exit 1; }
  git -C "$FC" apply --check "$ROOT/patches/filmcraft-aperture.patch"
  git -C "$FC" apply "$ROOT/patches/filmcraft-aperture.patch"
fi
# Verify the entire integrated source tree without touching the real Git index.
actual_tree="$(
  idx="$(mktemp "$ROOT/build/filmcraft-index.XXXXXXXX")"
  trap 'rm -f "$idx"' EXIT
  rm -f "$idx"
  export GIT_INDEX_FILE="$idx"
  git -C "$FC" read-tree HEAD
  git -C "$FC" add -A
  git -C "$FC" write-tree
)"
[[ "$actual_tree" == "$(cat "$ROOT/patches/filmcraft-tree.txt")" ]] || { echo "Integrated FilmCraft tree differs from the audited tree"; exit 1; }
if [[ ! -f "$ARCHIVE" ]]; then
  curl --fail --location --proto "=https" --tlsv1.2 "https://github.com/openai/tunnel-client/releases/download/v0.0.22/tunnel-client-v0.0.22-darwin-arm64.zip" -o "$ARCHIVE.tmp"
  mv "$ARCHIVE.tmp" "$ARCHIVE"
fi
printf "%s  %s\n" "$SHA" "$ARCHIVE" | shasum -a 256 -c -
rustup target add aarch64-apple-darwin
cargo test --locked --manifest-path "$ROOT/native/Cargo.toml"
export CARGO_TARGET_DIR="$ROOT/build/cargo-native"
cargo build --locked --release --manifest-path "$ROOT/native/Cargo.toml" --target aarch64-apple-darwin --bin premiere-relay
export CARGO_TARGET_DIR="$ROOT/build/cargo-editor"
# The exact fork patch includes the locked native path dependency.
cargo build --locked --release --manifest-path "$FC/Cargo.toml" --target aarch64-apple-darwin -p filmcraft
STAGE="$(mktemp -d "$ROOT/build/package.XXXXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
APP="$STAGE/ApertureCut.app"
BIN="$APP/Contents/MacOS"
RES="$APP/Contents/Resources"
mkdir -p "$BIN" "$RES" "$STAGE/tunnel"
cp "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/filmcraft" "$BIN/ApertureCut"
cp "$ROOT/build/cargo-native/aarch64-apple-darwin/release/premiere-relay" "$BIN/premiere-relay"
xcrun swiftc -O -swift-version 5 -target arm64-apple-macosx27.0 -framework AppKit -framework Security "$ROOT/macos/ApertureConfig.swift" -o "$BIN/aperture-config"
ditto -x -k "$ARCHIVE" "$STAGE/tunnel"
for executable in tunnel-client cloudflared; do
  file_path="$(find "$STAGE/tunnel" -type f -name "$executable" -print -quit)"
  [[ -n "$file_path" ]] || { echo "Missing bundled $executable"; exit 1; }
  cp "$file_path" "$BIN/$executable"
done
manifest="$(find "$STAGE/tunnel" -type f -name cloudflared-manifest.json -print -quit)"
[[ -n "$manifest" ]] || { echo "Missing companion manifest"; exit 1; }
cp "$manifest" "$BIN/cloudflared-manifest.json"
# Check Swift and Rust agree on the system symlink aliases.
root_test="$(mktemp -d /tmp/aperture-root.XXXXXXXX)"
[[ "$("$BIN/aperture-config" --canonical-root "$root_test")" == "$(cd "$root_test" && pwd -P)" ]]
rmdir "$root_test"
# Exercise the real helper with synthetic files and a loopback-only readiness fixture.
python3 "$ROOT/scripts/test-config-helper.py" "$BIN/aperture-config"
cp "$ROOT/macos/Info.plist" "$APP/Contents/Info.plist"
cp "$FC/assets/app-icon/filmcraft.icns" "$RES/ApertureCut.icns"
cp "$FC/NOTICE" "$RES/NOTICE"
cp "$ROOT/upstreams.lock.json" "$ROOT/tunnel.lock.json" "$RES/"
plutil -lint "$APP/Contents/Info.plist"
printf "APPL????" > "$APP/Contents/PkgInfo"
for executable in ApertureCut premiere-relay aperture-config tunnel-client cloudflared; do
  binary="$BIN/$executable"
  chmod +x "$binary"
  [[ "$(lipo -archs "$binary")" == arm64 ]] || { echo "Not arm64: $binary"; exit 1; }
  codesign --force --sign - "$binary"
done
codesign --force --sign - "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"
"$BIN/ApertureCut" --version
# Output only; do not install or launch the editor.
OUTPUT="$ROOT/dist/ApertureCut-arm64.app.zip"
[[ ! -e "$OUTPUT" ]] || { echo "Output already exists: $OUTPUT"; exit 1; }
ditto -c -k --keepParent "$APP" "$OUTPUT"
shasum -a 256 "$OUTPUT"
echo "Built local archive: $OUTPUT"
