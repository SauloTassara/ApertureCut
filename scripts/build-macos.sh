#!/bin/bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || { echo "Build requires an Apple Silicon Mac."; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=26.0
for tool in swiftc clang codesign lipo otool ditto python3 git; do
  command -v "$tool" >/dev/null || { echo "Missing tool: $tool" >&2; exit 1; }
done
sdk_version="$(xcrun --sdk macosx --show-sdk-version)"
[[ "${sdk_version%%.*}" -ge 26 ]] || { echo "macOS SDK 26 or newer required (found $sdk_version)" >&2; exit 1; }
SDKROOT="$(xcrun --sdk macosx --show-sdk-path)"
export SDKROOT
echo "macOS SDK $sdk_version, deployment target $MACOSX_DEPLOYMENT_TARGET"
python3 -c 'import sys; assert sys.version_info >= (3, 9), "Python 3.9+ required"'
for plist in "$ROOT/macos/Info.plist" "$ROOT/macos/SetupInfo.plist"; do
  [[ "$(plutil -extract LSMinimumSystemVersion raw "$plist")" == "$MACOSX_DEPLOYMENT_TARGET" ]] || {
    echo "Deployment target mismatch in $plist" >&2; exit 1;
  }
done
# The offline check must use the same Swift sources and imports as the package.
swift_app() {
  xcrun swiftc -swift-version 5 -target "arm64-apple-macosx${MACOSX_DEPLOYMENT_TARGET}" -framework AppKit "$@"
}
swift_config() {
  swift_app -framework Security -import-objc-header "$ROOT/macos/ApertureLease.h" \
    "$ROOT/macos/ApertureConfig.swift" "$@"
}
swift_setup() {
  swift_app "$ROOT/macos/ApertureSetupLauncher.swift" "$@"
}

if [[ "${1:-}" == --swift-preflight ]]; then
  plutil -lint "$ROOT/macos/Info.plist" "$ROOT/macos/SetupInfo.plist"
  swift_config -typecheck
  swift_setup -typecheck
  swift_config -typecheck -D APERTURE_CONFIG_TESTS
  python3 "$ROOT/scripts/check-swift-lease.py"
  python3 -B "$ROOT/scripts/test-macos-links.py"
  exit 0
fi
if (( $# != 0 )); then
  echo "Usage: bash scripts/build-macos.sh [--swift-preflight]" >&2
  exit 64
fi

FC="$ROOT/upstreams/filmcraft"
read -r PIN TUNNEL_ASSET TUNNEL_URL < <(python3 "$ROOT/scripts/runtime_checks.py" --source-ids)
ARCHIVE="$ROOT/runtime/$TUNNEL_ASSET"
command -v rustup >/dev/null || { echo "Install Rust via rustup and source ~/.cargo/env (see README)" >&2; exit 1; }
rustc -Vv
cargo --version
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
mkdir -p "$ROOT/upstreams" "$ROOT/runtime" "$ROOT/build" "$ROOT/dist"
if [[ ! -d "$FC/.git" ]]; then
  git init "$FC"; git -C "$FC" remote add origin https://github.com/storytold/filmcraft.git
  git -C "$FC" fetch --depth 1 origin "$PIN"
  git -C "$FC" checkout --detach FETCH_HEAD
fi
[[ "$(git -C "$FC" rev-parse HEAD)" == "$PIN" ]] || { echo "Unexpected FilmCraft revision; use a clean checkout"; exit 1; }
if git -C "$FC" apply --reverse --check "$ROOT/patches/filmcraft-aperture.patch" 2>/dev/null; then
  echo "ApertureCut integration already present"
else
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
  curl --fail --location --proto "=https" --tlsv1.2 "$TUNNEL_URL" -o "$ARCHIVE.tmp"
  mv "$ARCHIVE.tmp" "$ARCHIVE"
fi
python3 "$ROOT/scripts/runtime_checks.py" "$ARCHIVE"
rustup target add aarch64-apple-darwin
# Optimize all shipping code. Keep codegen parallel and disable whole-workspace thin LTO:
# on a cold runner the editor and multiple libtest executables otherwise relink this graph repeatedly.
export CARGO_PROFILE_RELEASE_OPT_LEVEL=3
export CARGO_PROFILE_RELEASE_LTO=off
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo
export CARGO_TARGET_DIR="$ROOT/build/cargo-native"
# Demand the Unix-only policy fixture as well as both receipt paths.
native_log="$(mktemp "$ROOT/build/validation-native.XXXXXXXX")"
trap 'rm -f "$native_log"' EXIT
cargo test --locked --release --target aarch64-apple-darwin --manifest-path "$ROOT/native/Cargo.toml" -- --color never --format pretty --test-threads=1 | tee "$native_log"
for case_name in symlinks_inside_approved_folders_stay_rejected partial_import_and_undelivered_export_are_not_replayed_after_restart successful_export_receipt_replays_even_after_output_exists \
    visual_search_ranks_composition_and_never_sends_frames_or_mutates visual_search_rejects_bad_frames_times_and_stalls; do
  grep -Eq "^test ([[:alnum:]_]+::)*$case_name \.\.\. ok$" "$native_log" || { echo "Missing passing native test: $case_name" >&2; exit 1; }
done
rm -f "$native_log"
trap - EXIT
STAGE="$(mktemp -d "$ROOT/build/package.XXXXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
BUNDLE_DIR="$STAGE/ApertureCut"
APP="$BUNDLE_DIR/ApertureCut.app"
BIN="$APP/Contents/MacOS"
RES="$APP/Contents/Resources"
SETUP_APP="$BUNDLE_DIR/ApertureCut MCP Setup.app"
SETUP_BIN="$SETUP_APP/Contents/MacOS"
SETUP_RES="$SETUP_APP/Contents/Resources"
mkdir -p "$BIN" "$RES" "$SETUP_BIN" "$SETUP_RES" "$STAGE/tunnel"
swift_config -O -o "$BIN/aperture-config"
swift_setup -O -o "$SETUP_BIN/aperture-mcp-setup"
ditto -x -k "$ARCHIVE" "$STAGE/tunnel"
# runtime_checks.py has already verified the exact seven flat archive entries.
runtime_dir="$STAGE/tunnel"
cp "$runtime_dir/tunnel-client" "$runtime_dir/cloudflared" "$BIN/"
# Stage attribution before signing. Only Mach-O tools belong in Contents/MacOS.
# The tunnel runtime embeds its companion manifest and gets an explicit executable path.
for resources in "$RES" "$SETUP_RES"; do
  fc_licenses="$resources/Licenses/FilmCraft"
  mkdir -p "$fc_licenses/assets/app-icon"
  cp "$FC/NOTICE" "$FC/LICENSE-MIT" "$FC/LICENSE-APACHE" "$fc_licenses/"
  cp "$FC/assets/app-icon/LICENSE.txt" "$fc_licenses/assets/app-icon/"
done
licenses="$RES/Licenses"
mkdir -p "$licenses/FilmCraft/assets/fonts" "$licenses/Palmier-Pro" "$licenses/OpenAI-Tunnel"
cp "$FC/ATTRIBUTION.md" "$licenses/FilmCraft/"
cp "$FC/assets/fonts/OFL-Inter.txt" "$FC/assets/fonts/OFL-NotoSerif.txt" \
  "$FC/assets/fonts/OFL-JetBrainsMono.txt" "$licenses/FilmCraft/assets/fonts/"
cp "$ROOT/licenses/README.txt" "$licenses/"
cp "$ROOT/licenses/Palmier-Pro/LICENSE" "$licenses/Palmier-Pro/"
cp "$runtime_dir/cloudflared-manifest.json" "$runtime_dir/LICENSE" "$runtime_dir/NOTICE" \
  "$runtime_dir/${TUNNEL_ASSET%.zip}-licenses.txt" \
  "$runtime_dir/${TUNNEL_ASSET%.zip}.spdx.json" "$licenses/OpenAI-Tunnel/"
cp "$ROOT/macos/Info.plist" "$APP/Contents/Info.plist"
cp "$FC/assets/app-icon/filmcraft.icns" "$RES/ApertureCut.icns"
cp "$FC/NOTICE" "$RES/NOTICE"
cp "$ROOT/upstreams.lock.json" "$ROOT/tunnel.lock.json" "$RES/"
plutil -lint "$APP/Contents/Info.plist"
printf "APPL????" > "$APP/Contents/PkgInfo"
cp "$ROOT/macos/SetupInfo.plist" "$SETUP_APP/Contents/Info.plist"
cp "$FC/assets/app-icon/filmcraft.icns" "$SETUP_RES/ApertureCut.icns"
cp "$FC/NOTICE" "$SETUP_RES/NOTICE"
plutil -lint "$SETUP_APP/Contents/Info.plist"
printf "APPL????" > "$SETUP_APP/Contents/PkgInfo"
# The synthetic writer must not be reachable in either shipping bundle. Build it
# outside BUNDLE_DIR, test it against the production reader, then discard with STAGE.
TEST_CONFIG="$STAGE/aperture-config-tests"
swift_config -D APERTURE_CONFIG_TESTS -O -o "$TEST_CONFIG"
# The relay reuses the release-profile native dependencies from the tests above.
cargo build --locked --release --manifest-path "$ROOT/native/Cargo.toml" --target aarch64-apple-darwin --bin premiere-relay
export CARGO_TARGET_DIR="$ROOT/build/cargo-editor"
# The exact fork patch includes the locked native path dependency.
# Keep the app's Whisper/default features and native MCP active in the same dependency graph.
cargo build --locked --release --manifest-path "$FC/Cargo.toml" --target aarch64-apple-darwin -p filmcraft
cp "$CARGO_TARGET_DIR/aarch64-apple-darwin/release/filmcraft" "$BIN/ApertureCut"
cp "$ROOT/build/cargo-native/aarch64-apple-darwin/release/premiere-relay" "$BIN/premiere-relay"
check_dylibs() {
  # Keep the loader listing as diagnostic evidence only. The same Mach-O parser
  # enforces the policy before signing and in the finished archive.
  otool -L "$1"
  python3 "$ROOT/scripts/runtime_checks.py" --check-dylibs "$1"
}
for executable in ApertureCut premiere-relay aperture-config tunnel-client cloudflared; do
  binary="$BIN/$executable"
  chmod +x "$binary"
  [[ "$(lipo -archs "$binary")" == arm64 ]] || { echo "Not arm64: $binary"; exit 1; }
  check_dylibs "$binary"
  codesign --force --sign - "$binary"
done
codesign --force --sign - "$APP"
chmod +x "$SETUP_BIN/aperture-mcp-setup"
[[ "$(lipo -archs "$SETUP_BIN/aperture-mcp-setup")" == arm64 ]] || { echo "Not arm64: $SETUP_BIN/aperture-mcp-setup"; exit 1; }
check_dylibs "$SETUP_BIN/aperture-mcp-setup"
codesign --force --sign - "$SETUP_BIN/aperture-mcp-setup"
codesign --force --sign - "$SETUP_APP"
# Produce the archive before its disposable offline smoke test.
OUTPUT="$STAGE/ApertureCut-arm64.app.zip"
[[ ! -e "$OUTPUT" ]] || { echo "Output already exists: $OUTPUT"; exit 1; }
ditto -c -k --keepParent "$BUNDLE_DIR" "$OUTPUT"
python3 "$ROOT/scripts/verify-macos-archive.py" "$BUNDLE_DIR" "$OUTPUT"
# Test the actual delivery, not a sibling build. Moving both apps into a new
# location containing spaces must preserve signatures, executability and lookup.
unpacked="$STAGE/Unpacked Apps"
mkdir "$unpacked"
ditto -x -k "$OUTPUT" "$unpacked"
installed="$unpacked/ApertureCut"
for bundle in "$installed/ApertureCut.app" "$installed/ApertureCut MCP Setup.app"; do
  codesign --verify --strict --deep --verbose=2 "$bundle"
done
BIN="$installed/ApertureCut.app/Contents/MacOS"
SETUP_BIN="$installed/ApertureCut MCP Setup.app/Contents/MacOS"
# Check Swift and Rust agree on the system symlink aliases.
root_test="$(mktemp -d /tmp/aperture-root.XXXXXXXX)"
[[ "$("$BIN/aperture-config" --canonical-root "$root_test")" == "$(cd "$root_test" && pwd -P)" ]]
rmdir "$root_test"
# Exercise the real helper and companion GUI launcher with isolated temporary HOME and synthetic files.
python3 "$ROOT/scripts/test-config-helper.py" "$BIN/aperture-config" "$SETUP_BIN/aperture-mcp-setup" "$TEST_CONFIG"
# No tunnel, API key, project or network requested: CLI metadata only in a disposable HOME.
mkdir -m 700 "$STAGE/metadata-home"
env -i HOME="$STAGE/metadata-home" PATH=/usr/bin:/bin "$BIN/ApertureCut" --version
env -i HOME="$STAGE/metadata-home" PATH=/usr/bin:/bin "$BIN/tunnel-client" --help >/dev/null
env -i HOME="$STAGE/metadata-home" PATH=/usr/bin:/bin "$BIN/cloudflared" --version
delivery="$ROOT/dist/ApertureCut-arm64.app.zip"
if [[ -e "$delivery" ]]; then
  backup="$(mktemp -d "$ROOT/dist/previous.XXXXXXXX")"
  mv "$delivery" "$backup/"
  if [[ -f "$ROOT/dist/SHA256SUMS.txt" ]]; then
    cp "$ROOT/dist/SHA256SUMS.txt" "$backup/"
  fi
  echo "Previous archive preserved in $backup"
fi
mv "$OUTPUT" "$delivery"
OUTPUT="$delivery"
(cd "$ROOT/dist" && shasum -a 256 ApertureCut-arm64.app.zip | tee SHA256SUMS.txt)
echo "Built local archive: $OUTPUT"
