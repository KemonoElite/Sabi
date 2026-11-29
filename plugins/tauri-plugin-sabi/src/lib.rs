//! Platform layer for Sabi.
//!
//! Android's WebView, window and MediaStore APIs only exist on the JVM, so
//! this plugin carries one small Kotlin class (`android/`) and exposes it to
//! Rust. On desktop (handy for `cargo tauri dev`) the same calls fall back to
//! plain Rust or do nothing.

use serde::{Deserialize, Serialize};
use std::path::Path;
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Manager, Runtime,
};

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "io.github.kemonoelite.sabi.bridge";

/// Screen shape (to pick the desktop layout automatically) and language.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub landscape: bool,
    pub smallest_width_dp: u32,
    /// BCP 47 tag such as `de-DE`; empty if unknown.
    #[serde(default)]
    pub locale: String,
}

impl DeviceInfo {
    /// Landscape or a tablet-sized screen (same rule as the original app).
    pub fn wants_desktop_layout(&self) -> bool {
        self.landscape || self.smallest_width_dp >= 600
    }
}

/// Status/navigation bar appearance.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemBars {
    /// `0xAARRGGBB`, drawn behind the bars and around the WebView.
    pub color: i32,
    /// Use dark bar icons (for light backgrounds).
    pub light: bool,
    /// Hide the bars until swiped in.
    pub immersive: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserAgentArgs<'a> {
    user_agent: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveArgs<'a> {
    path: &'a str,
    mime: &'a str,
    name: &'a str,
}

#[derive(Serialize)]
struct PathArgs<'a> {
    path: &'a str,
}

pub type Result<T> = std::result::Result<T, String>;

/// Access with `app.sabi()`.
pub struct Sabi<R: Runtime> {
    #[cfg(target_os = "android")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "android"))]
    app: AppHandle<R>,
}

impl<R: Runtime> Sabi<R> {
    // Always the async variant: the blocking one deadlocks when called from
    // the main thread, which on Android is where setup and callbacks run.
    #[cfg(target_os = "android")]
    async fn call<T: serde::de::DeserializeOwned>(&self, method: &str, args: impl Serialize) -> Result<T> {
        self.handle.run_mobile_plugin_async(method, args).await.map_err(|e| e.to_string())
    }

    /// The current screen shape and language, if known.
    pub async fn device_info(&self) -> Option<DeviceInfo> {
        #[cfg(target_os = "android")]
        {
            self.call("deviceInfo", ()).await.map_err(|e| log::warn!("deviceInfo: {e}")).ok()
        }
        #[cfg(not(target_os = "android"))]
        {
            // A desktop window is wide; the language comes from the environment.
            let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .filter_map(|v| std::env::var(v).ok())
                .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
                .unwrap_or_default();
            Some(DeviceInfo { landscape: true, smallest_width_dp: 800, locale })
        }
    }

    /// Changes the WebView user agent; `None` restores the default.
    /// Takes effect on the next page load.
    pub async fn set_user_agent(&self, user_agent: Option<&str>) -> Result<()> {
        #[cfg(target_os = "android")]
        {
            self.call("setUserAgent", UserAgentArgs { user_agent }).await
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = UserAgentArgs { user_agent };
            Ok(())
        }
    }

    pub async fn set_system_bars(&self, bars: SystemBars) -> Result<()> {
        #[cfg(target_os = "android")]
        {
            self.call("setSystemBars", bars).await
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = bars;
            Ok(())
        }
    }

    /// Copies the file at `path` into the shared Downloads folder as `name`.
    pub async fn save_to_downloads(&self, path: &Path, mime: &str, name: &str) -> Result<()> {
        let path_str = path.to_str().ok_or("path is not UTF-8")?;
        #[cfg(target_os = "android")]
        {
            self.call("saveToDownloads", SaveArgs { path: path_str, mime, name }).await
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = SaveArgs { path: path_str, mime, name };
            let dir = self.app.path().download_dir().map_err(|e| e.to_string())?;
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::copy(path, unique_path(&dir, name)).map(|_| ()).map_err(|e| e.to_string())
        }
    }

    /// Puts the PNG at `path` on the clipboard.
    pub async fn copy_image(&self, path: &Path) -> Result<()> {
        let path_str = path.to_str().ok_or("path is not UTF-8")?;
        #[cfg(target_os = "android")]
        {
            self.call("copyImage", PathArgs { path: path_str }).await
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (PathArgs { path: path_str }, &self.app);
            Err("not supported on desktop".into())
        }
    }
}

/// `dir/name`, or `dir/name (2).ext` etc. if that's taken (like Android does).
#[cfg(not(target_os = "android"))]
fn unique_path(dir: &Path, name: &str) -> std::path::PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    (1..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("some free name")
}

pub trait SabiExt<R: Runtime> {
    fn sabi(&self) -> &Sabi<R>;
}

impl<R: Runtime, T: Manager<R>> SabiExt<R> for T {
    fn sabi(&self) -> &Sabi<R> {
        self.state::<Sabi<R>>().inner()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("sabi")
        .setup(|app: &AppHandle<R>, _api| {
            #[cfg(target_os = "android")]
            let sabi = Sabi { handle: _api.register_android_plugin(PLUGIN_IDENTIFIER, "SabiPlugin")? };
            #[cfg(not(target_os = "android"))]
            let sabi = Sabi { app: app.clone() };
            app.manage(sabi);
            Ok(())
        })
        .build()
}
