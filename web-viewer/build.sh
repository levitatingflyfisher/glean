#!/usr/bin/env bash
# Build the glean read-only web viewer into web-viewer/dist/.
#
#   1. compile the real glean engine (glean-core) to wasm via the Android
#      NDK clang (the only toolchain that links sqlite-wasm-rs on wasm32),
#   2. generate browser (`--target web`) JS glue with the pinned
#      wasm-bindgen 0.2.126,
#   3. assemble the static, self-contained dist/.
#
# Nothing here talks to a network; the viewer parses journals 100% in-browser.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
DIST="$HERE/dist"

# The prebuilt wasm-bindgen CLI must match the crate's pinned =0.2.126.
: "${WASM_BINDGEN:?set WASM_BINDGEN to the wasm-bindgen 0.2.126 CLI binary}"

# NDK points at the NDK llvm toolchain, for example
# $ANDROID_HOME/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64
: "${NDK:?set NDK to the Android NDK llvm prebuilt folder (r28.2)}"
export CC_wasm32_unknown_unknown="$NDK/bin/clang"
export AR_wasm32_unknown_unknown="$NDK/bin/llvm-ar"
export LIBCLANG_PATH="$NDK/lib"
export CLANG_PATH="$NDK/bin/clang"

# Strip build paths out of the wasm: panic messages and debug info would
# otherwise carry the repo path, the cargo registry path and the toolchain
# path, and with them the builder's home folder and user name.
CARGO_REGISTRY_SRC="${CARGO_HOME:-$HOME/.cargo}/registry/src"
RUST_SYSROOT="$(rustc --print sysroot)"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$REPO=/glean --remap-path-prefix=$CARGO_REGISTRY_SRC=/cargo/registry/src --remap-path-prefix=$RUST_SYSROOT=/rustc"

echo "==> compiling glean-core → wasm32"
cargo build --release --target wasm32-unknown-unknown \
  --manifest-path "$REPO/crates/glean-wasm/Cargo.toml"

# Fail the build if any local path survived the remap.
if grep -a -q -e "$HOME" -e "$REPO" "$REPO/crates/glean-wasm/target/wasm32-unknown-unknown/release/glean_wasm.wasm"; then
  echo "error: a local build path is still in the wasm" >&2
  exit 1
fi

RAW_WASM="$REPO/crates/glean-wasm/target/wasm32-unknown-unknown/release/glean_wasm.wasm"

echo "==> wasm-bindgen (--target web)"
rm -rf "$DIST"
mkdir -p "$DIST"
"$WASM_BINDGEN" --target web --out-dir "$DIST" "$RAW_WASM"

# Optional size pass if wasm-opt is on PATH (not required).
if command -v wasm-opt >/dev/null 2>&1; then
  echo "==> wasm-opt -Oz"
  wasm-opt -Oz "$DIST/glean_wasm_bg.wasm" -o "$DIST/glean_wasm_bg.wasm" || true
fi

echo "==> copying viewer assets"
cp "$HERE/index.html" "$HERE/app.js" "$HERE/styles.css" "$DIST/"

echo "==> done. dist at: $DIST"
ls -la "$DIST"
