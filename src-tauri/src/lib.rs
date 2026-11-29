//! Sabi: a lightweight Facebook client, a Rust rewrite of ycngmn/Nobook.
//!
//! The app is one WebView showing Facebook. Rust decides which links stay in
//! the app, injects the clean-up scripts after each page load, stores the
//! settings and handles media downloads. The page talks to Rust through the
//! small bridge in `js/bridge.js`.

mod color;
mod media;
mod scripts;
mod settings;
mod urls;

use color::Rgba;
use media::MediaError;
use scripts::ScriptStore;
use serde::Serialize;
use settings::{Settings, SettingsStore};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_sabi::{SabiExt, SystemBars};
use tauri_plugin_opener::OpenerExt;
use url::Url;
use urls::Navigation;

const MAIN_WINDOW: &str = "main";

pub const DESKTOP_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36 Edg/134.0.0.0";

/// Runs at the start of every page: bridges, back button, settings screen.
fn bridge_script() -> String {
    format!(
        "window.__SABI_STRINGS__ = {};\n{}\n{}",
        include_str!("../i18n/strings.json"),
        include_str!("../js/bridge.js"),
        include_str!("../js/settings_ui.js"),
    )
}

struct AppState {
    settings: SettingsStore,
    scripts: ScriptStore,
    cache_dir: PathBuf,
    /// Tablet or landscape: desktop layout is forced on.
    auto_desktop: AtomicBool,
    /// Colour of Facebook's top bar, mirrored onto the system bars.
    theme: Mutex<Rgba>,
    /// The settings screen shows the system bars even in immersive mode.
    overlay_open: AtomicBool,
}

async fn apply_system_bars(app: &AppHandle) {
    let state = app.state::<AppState>();
    let theme = *state.theme.lock().unwrap();
    let immersive = state.settings.get().immersive_mode && !state.overlay_open.load(Ordering::Relaxed);
    let bars = SystemBars { color: theme.to_argb(), light: theme.is_light(), immersive };
    if let Err(e) = app.sabi().set_system_bars(bars).await {
        log::warn!("setSystemBars: {e}");
    }
}

/// Shows a translated message in the page (see `toast` in `bridge.js`).
fn toast(app: &AppHandle, key: &str) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.eval(format!("window.__sabi && window.__sabi.toast({key:?})"));
    }
}

fn open_external(app: &AppHandle, link: String) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = app.opener().open_url(&link, None::<&str>) {
            log::warn!("open {link}: {e}");
            toast(&app, "not_supported");
        }
    });
}

fn inject_scripts(window: WebviewWindow) {
    // `assemble` may wait for the script download, so keep it off the UI thread.
    std::thread::spawn(move || {
        let state = window.state::<AppState>();
        let js = state.scripts.assemble(&state.settings.get());
        if let Err(e) = window.eval(js) {
            log::warn!("inject scripts: {e}");
        }
    });
}

fn build_window(app: &AppHandle, start: Url, desktop_layout: bool) -> tauri::Result<WebviewWindow> {
    let nav_app = app.clone();
    let mut builder = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(start))
        .initialization_script(bridge_script())
        .on_navigation(move |url| match urls::classify(url) {
            Navigation::Allow => true,
            Navigation::Block => false,
            Navigation::OpenExternal(link) => {
                open_external(&nav_app, link);
                false
            }
        })
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished && urls::is_internal(payload.url()) {
                inject_scripts(window);
            }
        });
    if desktop_layout {
        builder = builder.user_agent(DESKTOP_USER_AGENT);
    }
    #[cfg(desktop)]
    {
        builder = builder.title("Sabi").inner_size(1100.0, 820.0);
    }
    builder.build()
}

// ---- Commands called from the page -------------------------------------

#[derive(Serialize)]
struct SettingsView {
    settings: Settings,
    auto_desktop: bool,
    identifier: String,
    version: String,
}

#[tauri::command]
async fn get_settings(app: AppHandle, state: State<'_, AppState>) -> Result<SettingsView, String> {
    Ok(SettingsView {
        settings: state.settings.get(),
        auto_desktop: state.auto_desktop.load(Ordering::Relaxed),
        identifier: app.config().identifier.clone(),
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
async fn set_setting(key: String, value: bool, state: State<'_, AppState>) -> Result<Settings, String> {
    if key == "desktop_layout" && state.auto_desktop.load(Ordering::Relaxed) {
        return Err("desktop layout is automatic on this screen".into());
    }
    let mut known = false;
    let s = state.settings.update(|s| known = s.set(&key, value));
    if known { Ok(s) } else { Err(format!("unknown setting {key}")) }
}

/// "Apply immediately?": new user agent and bars, then reload so the new
/// script set runs.
#[tauri::command]
async fn apply_settings(app: AppHandle, window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    let desktop = state.settings.get().desktop_layout;
    app.sabi()
        .set_user_agent(desktop.then_some(DESKTOP_USER_AGENT))
        .await?;
    *state.theme.lock().unwrap() = Rgba::TRANSPARENT;
    apply_system_bars(&app).await;
    window.reload().map_err(|e| e.to_string())
}

#[tauri::command]
async fn settings_overlay(open: bool, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.overlay_open.store(open, Ordering::Relaxed);
    apply_system_bars(&app).await;
    Ok(())
}

#[tauri::command]
async fn theme_color(color: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(c) = color::parse(&color) else { return Ok(()) };
    let changed = {
        let mut t = state.theme.lock().unwrap();
        std::mem::replace(&mut *t, c) != c
    };
    if changed {
        apply_system_bars(&app).await;
    }
    Ok(())
}

/// Saves media to Downloads. Ok and Err both carry a message key.
#[tauri::command]
async fn save_media(data: String, mime: String, app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    let fail = |e: MediaError| {
        log::warn!("save_media: {e:?}");
        e.message_key(false).to_string()
    };
    let file = media::prepare_download(&data, &mime).map_err(fail)?;
    drop(data);
    let dir = state.cache_dir.join("downloads");
    let (path, name) = media::write_temp(&dir, "", &file).map_err(fail)?;
    let result = app.sabi().save_to_downloads(&path, &file.mime, &name).await;
    let _ = std::fs::remove_file(&path);
    result.map_err(|e| fail(MediaError::Io(e)))?;
    Ok("saved_to_downloads".into())
}

#[tauri::command]
async fn copy_image(data: String, app: AppHandle, state: State<'_, AppState>) -> Result<String, String> {
    if cfg!(desktop) {
        return Err("clipboard_not_supported".into());
    }
    let fail = |e: MediaError| {
        log::warn!("copy_image: {e:?}");
        e.message_key(true).to_string()
    };
    let dir = state.cache_dir.join("clipboard_images");
    media::remove_older_than(&dir, Duration::from_secs(3600));
    let file = media::prepare_clipboard(&data).map_err(fail)?;
    let (path, _) = media::write_temp(&dir, "clipboard_", &file).map_err(fail)?;
    app.sabi()
        .copy_image(&path)
        .await
        .map_err(|e| fail(MediaError::Io(e)))?;
    Ok("image_copied_to_clipboard".into())
}

#[tauri::command]
async fn exit_app(app: AppHandle) {
    app.exit(0);
}

// ---- Startup ------------------------------------------------------------

/// The Facebook link Sabi was opened with, if any.
fn start_url(app: &AppHandle) -> Url {
    app.deep_link()
        .get_current()
        .ok()
        .flatten()
        .and_then(|urls| urls.into_iter().find(urls::is_internal))
        .unwrap_or_else(|| Url::parse(urls::HOME_URL).expect("valid home URL"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_sabi::init())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_setting,
            apply_settings,
            settings_overlay,
            theme_color,
            save_media,
            copy_image,
            exit_app,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let cache_dir = app.path().app_cache_dir()?;
            let scripts = ScriptStore::new(cache_dir.join("scripts"));
            scripts.refresh_in_background();
            app.manage(AppState {
                settings: SettingsStore::load(&app.path().app_config_dir()?),
                scripts,
                cache_dir,
                auto_desktop: AtomicBool::new(false),
                theme: Mutex::new(Rgba::TRANSPARENT),
                overlay_open: AtomicBool::new(false),
            });

            // A Facebook link opened while Sabi is running.
            let link_app = handle.clone();
            app.deep_link().on_open_url(move |event| {
                let Some(url) = event.urls().into_iter().find(urls::is_internal) else { return };
                if let Some(w) = link_app.get_webview_window(MAIN_WINDOW) {
                    let _ = w.navigate(url);
                }
            });

            // Asking Android for the screen size can't block setup (it runs on
            // the UI thread), so the window is created from a task.
            tauri::async_runtime::spawn(async move {
                let auto = handle
                    .sabi()
                    .screen_info()
                    .await
                    .is_some_and(|s| s.wants_desktop_layout());
                let state = handle.state::<AppState>();
                state.auto_desktop.store(auto, Ordering::Relaxed);
                let settings = state.settings.update(|s| s.apply_auto_desktop(auto));
                if let Err(e) = build_window(&handle, start_url(&handle), settings.desktop_layout) {
                    log::error!("could not create the window: {e}");
                    handle.exit(1);
                    return;
                }
                apply_system_bars(&handle).await;
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Sabi");
}
