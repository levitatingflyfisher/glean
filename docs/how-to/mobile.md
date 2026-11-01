# Build Glean for Android

Glean's Tauri 2 app builds for Android from this repo. These commands are
verified working (2026-07, Linux, this exact toolchain).

## Prerequisites

- Android SDK + NDK r28.2 + JDK 21 (this workshop keeps them under
  `androidDevTools/`)
- Rust Android targets: `rustup target add aarch64-linux-android`
- `cargo install tauri-cli` (2.11+ <!-- not an amount -->; the CLI refuses to build if the
  `@tauri-apps/api` npm minor doesn't match the `tauri` crate minor)

## Environment

```bash
export ANDROID_HOME=/path/to/androidDevTools
export NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
export JAVA_HOME=/path/to/androidDevTools/jdk-21.0.10+7
```

## Build

```bash
cd crates/glean-app
npm install
cargo tauri android build --apk --target aarch64
# → src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
```

The release build is signed with the **debug keystore** (see
`gen/android/app/build.gradle.kts`) so the APK sideloads directly; replace
with a real signing config before any store distribution. ~19 MB, arm64-v8a
only, minSdk 28.

Dev loop on a physical device: `cargo tauri android dev` (Vite binds to
`TAURI_DEV_HOST`; inspect the WebView via `chrome://inspect`).

## Gotchas we already hit (so you don't)

- **Gradle must stay on 8.x.** Tauri 2.x cannot build a Gradle-9 project
  (AGP-9 support was deferred to Tauri v3). The wrapper is pinned to 8.14.3.
- **Don't build x86_64 for the emulator casually** — rusqlite's bundled
  SQLite hits a known `__extenddftf2` linker/runtime failure on x86_64
  Android (tauri#6047); real arm64 devices are unaffected. Test on hardware.
- **minSdk is 28 on purpose** (tauri#8788: crashes on Android 7 despite the
  documented 24 floor).
- **Keyboard/insets:** targetSdk 35+ ignores `adjustResize`;
  `MainActivity.kt` pads the WebView from an insets listener instead. If
  forms ever stop resizing above the keyboard, look there first.
- The npm `@tauri-apps/api` minor must match the `tauri` crate minor or the
  CLI aborts with "version mismatched Tauri packages".

## Where data lives on Android

The journal directory is `<app-data>/journal` (created on first launch —
see `src-tauri/src/mobile.rs`). Import statements via the share sheet
(share a CSV to Glean) or the in-app file picker. The desktop "pick a
directory" flow doesn't exist on Android: scoped storage has no usable
directory picker (plugins-workspace#933), so app-scoped storage plus
share-sheet import is the honest v1. A synced-folder mode (SAF via
`tauri-plugin-android-fs`) would need an I/O seam in glean-core — the same
seam a PWA port needs; see [../pwa-feasibility.md](../pwa-feasibility.md).
