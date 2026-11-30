# Sabi

A lightweight Android app for browsing Facebook (錆, *sabi*, is Japanese for rust): blocks sponsored posts, hides suggested posts, reels, stories and more, and can download media.

Sabi started as a rewrite of [ycngmn/Nobook](https://github.com/ycngmn/Nobook) (now archived) from Kotlin + Jetpack Compose to **Rust + [Tauri 2](https://tauri.app)**, and is maintained independently. It doesn't contact Nobook's repo or any other server; everything it runs is built into the app.

## Layout

```
src-tauri/                 the app (Rust)
  src/lib.rs               window, navigation rules, script injection, commands
  src/ui.rs                settings screen (rendered as HTML) and back-button logic
  src/settings.rs          settings, saved as JSON
  src/scripts.rs           which page scripts run
  src/i18n.rs              picks the language from the device
  src/urls.rs              which links stay in the app, link cleaning
  src/media.rs             decoding downloads / clipboard images
  src/naming.rs            download file names (creator - post text)
  src/color.rs             theme-colour parsing for the system bars
  ui/settings.css          settings screen styles
  icons/sabi.svg           the app icon (the PNGs are made from it)
  android/res/             Android adaptive icon: wallpaper colours on Android 12+, themed-icon layer, rust colours before 12
  i18n/strings.json        translations (en, ar, bn, de, es, fr, pt, zh-TW)
  js/bridge.js             page-side glue: forwards events to Rust, mounts what Rust renders
  scripts/*.js             page scripts: ad blocking, hiding reels/stories/…, download and copy buttons
plugins/tauri-plugin-sabi/
  src/lib.rs               Rust API for the Android-only pieces
  android/…/SabiPlugin.kt  ~200 lines of Kotlin: WebView tuning, system bars, MediaStore, clipboard
```

### Why some JavaScript and Kotlin remain

- **`scripts/*.js` and `js/bridge.js`** run inside Facebook's page. A web page only runs JavaScript (or WebAssembly, which still needs JavaScript to reach the page and would likely be blocked by Facebook's security policy). These scripts react to Facebook's page as it changes, so they can't be moved out of it. `bridge.js` holds no logic: Rust decides what happens and renders the settings screen.
- **`SabiPlugin.kt`**: Android's WebView, window and MediaStore APIs only exist on the JVM. It makes no decisions; Rust tells it what to do. Tauri generates the rest of the Android shell (`src-tauri/gen/android`) at build time.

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
cp -r src-tauri/android/res/. src-tauri/gen/android/app/src/main/res/
tauri android build --apk --target aarch64
```

## Running on the desktop

Useful for working on the page scripts and the settings screen. Needs WebKitGTK 4.1.

```sh
cargo test --workspace
cargo run -p sabi
```

## Differences from Nobook

- App id is `io.github.kemonoelite.sabi` (change `identifier` in `tauri.conf.json`), so it installs next to the original.
- Links are matched by host. The old regex also treated any URL that merely contained `facebook.com/` as internal.
- Link cleaning keeps `#fragments`, and also unwraps `lm.facebook.com` links.
- Downloads are named `Creator - Caption.mp4`, using the caption's first line, or `Creator - 2026-11-29 16.30.05.mp4` when there's none, instead of a number. Collapsed captions ("… more") are expanded to read them, then collapsed again. The full caption and the hashtags are written into the file (MP4: title, artist, description, keywords, comment; PNG: Title, Author, Description, Comment). Name clashes get ` (1)` added.
- Page scripts are built in and only change with an app update; Nobook downloaded them from its repo at every start.
- Not ported: the loading splash and the "Connect to a network" dialog. Without a connection the WebView shows its own error page.
- To open Facebook links in Sabi, enable it under *App info → Open by default*. As before, Android can't auto-verify facebook.com links for a third-party app.

## License

GPL-3.0, same as the original.
