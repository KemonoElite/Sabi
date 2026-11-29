# Sabi

A lightweight Android app for browsing Facebook (錆, *sabi*, is Japanese for rust): blocks sponsored posts, hides suggested posts, reels, stories and more, and can download media.

This is a rewrite of [ycngmn/Nobook](https://github.com/ycngmn/Nobook) from Kotlin + Jetpack Compose to **Rust + [Tauri 2](https://tauri.app)**. The page clean-up scripts are the same, and like the original, the newest versions are fetched from the upstream repo at startup.

## Layout

```
src-tauri/                 the app (Rust)
  src/lib.rs               window, navigation rules, script injection, commands
  src/settings.rs          settings, saved as JSON        (was SettingsDataStore.kt)
  src/scripts.rs           which scripts run, upstream fetch + cache (was fetchScripts.kt)
  src/urls.rs              which links stay in the app, link cleaning (was ExternalRequestInterceptor.kt, fbRedirectSanitizer.kt)
  src/media.rs             decoding downloads / clipboard images (was DownloadBridge.kt, ClipboardBridge.kt)
  src/color.rs             theme-colour parsing for the system bars
  js/bridge.js             recreates the old JS bridges on top of Tauri IPC; back button
  js/settings_ui.js        the settings screen                (was SettingsDialog.kt etc.)
  scripts/*.js             page scripts, unchanged from upstream
  i18n/strings.json        translations, converted from the original strings.xml files
plugins/tauri-plugin-sabi/
  src/lib.rs               Rust API for the Android-only pieces
  android/…/SabiPlugin.kt  ~200 lines of Kotlin: WebView tuning, system bars, MediaStore, clipboard
```

Android's WebView, window and MediaStore APIs only exist on the JVM, so that one Kotlin file can't be avoided. It doesn't make decisions; Rust tells it what to do. Tauri generates the rest of the Android shell (`src-tauri/gen/android`) at build time.

## Building the APK

GitHub Actions (`.github/workflows/android.yml`) runs the tests, generates the Android project and builds a signed arm64 APK on every push. Tagging `vX.Y.Z` also creates a release.

To sign with your own key, add these repository secrets (same names as the original project):

| Secret | Value |
|---|---|
| `KEYSTORE_FILE` | `base64 -w0 release.jks` |
| `KEYSTORE_PASSWORD` / `KEY_PASSWORD` | keystore and key passwords |
| `KEY_ALIAS` | key alias |

Without them the workflow signs with a throwaway key, so each build installs as a fresh app.

Locally, with the Android SDK/NDK and `@tauri-apps/cli` installed:

```sh
tauri android init
tauri icon src-tauri/icons/source.png
tauri android build --apk --target aarch64
```

## Running on the desktop

Useful for working on the scripts and settings screen. Needs WebKitGTK 4.1.

```sh
cargo test --workspace
cargo run -p sabi
```

## Differences from the Kotlin app

- App id is `io.github.kemonoelite.sabi` (change `identifier` in `tauri.conf.json`), so it installs next to the original.
- Links are matched by host. The old regex also treated any URL that merely contained `facebook.com/` as internal.
- Link cleaning keeps `#fragments`, and also unwraps `lm.facebook.com` links.
- Not ported: the loading splash and the "Connect to a network" dialog. Without a connection the WebView shows its own error page.
- To open Facebook links in Sabi, enable it under *App info → Open by default*. As before, Android can't auto-verify facebook.com links for a third-party app.

## License

GPL-3.0, same as the original.
