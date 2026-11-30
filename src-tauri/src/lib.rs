//! Sabi: a lightweight Facebook client, a Rust rewrite of ycngmn/Nobook.
//!
//! The app is one WebView showing Facebook. Rust decides which links stay in
//! the app, which page scripts run, what the settings screen shows and what
//! the back button does; it also stores settings and saves media. The page
//! side (`js/bridge.js`) only forwards events and shows what Rust sends back.

mod color;
mod i18n;
mod media;
mod naming;
mod scripts;
mod settings;
mod ui;
mod urls;

use color::Rgba;
use i18n::Strings;
use media::MediaError;
use settings::SettingsStore;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_sabi::{SabiExt, SystemBars};
use ui::{Back, BackAction, Overlay, PageBack, UiEvent};
use url::Url;
use urls::Navigation;

const MAIN_WINDOW: &str = "main";
const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");

pub const DESKTOP_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
     (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36 Edg/134.0.0.0";

struct AppState {
    settings: SettingsStore,
    cache_dir: PathBuf,
    strings: Mutex<Strings>,
    /// Tablet or landscape: desktop layout is forced on.
    auto_desktop: AtomicBool,
    /// Colour of Facebook's top bar, mirrored onto the system bars.
    theme: Mutex<Rgba>,
    overlay: Mutex<Overlay>,
    /// When the page last said "scrolled to top"; a quick second back press exits.
    exit_armed_at: Mutex<Option<Instant>>,
}

impl AppState {
    fn strings(&self) -> Strings {
        *self.strings.lock().unwrap()
    }

    fn overlay(&self) -> Overlay {
        *self.overlay.lock().unwrap()
    }

    fn render(&self, app: &AppHandle, overlay: Overlay) -> String {
        let settings = self.settings.get();
        let version = app.package_info().version.to_string();
        ui::Screen {
            settings: &settings,
            auto_desktop: self.auto_desktop.load(Ordering::Relaxed),
            strings: self.strings(),
            identifier: &app.config().identifier,
            version: &version,
        }
        .render(overlay)
    }
}

async fn apply_system_bars(app: &AppHandle) {
    let state = app.state::<AppState>();
    let theme = *state.theme.lock().unwrap();
    // The settings screen keeps the bars visible even in immersive mode.
    let immersive = state.settings.get().immersive_mode && state.overlay() == Overlay::Closed;
    let bars = SystemBars { color: theme.to_argb(), light: theme.is_light(), immersive };
    if let Err(e) = app.sabi().set_system_bars(bars).await {
        log::warn!("setSystemBars: {e}");
    }
}

async fn set_overlay(app: &AppHandle, overlay: Overlay) {
    let state = app.state::<AppState>();
    let was = std::mem::replace(&mut *state.overlay.lock().unwrap(), overlay);
    if (was == Overlay::Closed) != (overlay == Overlay::Closed) {
        apply_system_bars(app).await;
    }
}

/// Shows the translated message `key` in the page.
fn toast(app: &AppHandle, key: &str) {
    let text = app.state::<AppState>().strings().get(key).to_owned();
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let text = serde_json::to_string(&text).unwrap_or_default();
        let _ = w.eval(format!("window.__sabi && window.__sabi.toast({text})"));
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

fn on_page_load(window: &WebviewWindow, event: PageLoadEvent, url: &Url) {
    match event {
        // A new page has none of our UI on it yet.
        PageLoadEvent::Started => {
            let app = window.app_handle().clone();
            *app.state::<AppState>().exit_armed_at.lock().unwrap() = None;
            tauri::async_runtime::spawn(async move { set_overlay(&app, Overlay::Closed).await });
        }
        PageLoadEvent::Finished if urls::is_internal(url) => {
            let js = scripts::assemble(&window.state::<AppState>().settings.get());
            if let Err(e) = window.eval(js) {
                log::warn!("inject scripts: {e}");
            }
        }
        PageLoadEvent::Finished => {}
    }
}

fn build_window(app: &AppHandle, start: Url, desktop_layout: bool) -> tauri::Result<WebviewWindow> {
    let nav_app = app.clone();
    let mut builder = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(start))
        .initialization_script(include_str!("../js/bridge.js"))
        .on_navigation(move |url| match urls::classify(url) {
            Navigation::Allow => true,
            Navigation::Block => false,
            Navigation::OpenExternal(link) => {
                open_external(&nav_app, link);
                false
            }
        })
        .on_page_load(|window, payload| on_page_load(&window, payload.event(), payload.url()));
    if desktop_layout {
        builder = builder.user_agent(DESKTOP_USER_AGENT);
    }
    #[cfg(desktop)]
    {
        builder = builder.title("Sabi").inner_size(1100.0, 820.0);
    }
    builder.build()
}

/// "Apply immediately?": new user agent and bars, then reload so the new set
/// of page scripts runs.
async fn apply_settings(app: &AppHandle, window: &WebviewWindow) {
    let state = app.state::<AppState>();
    let desktop = state.settings.get().desktop_layout;
    if let Err(e) = app.sabi().set_user_agent(desktop.then_some(DESKTOP_USER_AGENT)).await {
        log::warn!("setUserAgent: {e}");
    }
    *state.theme.lock().unwrap() = Rgba::TRANSPARENT;
    apply_system_bars(app).await;
    if let Err(e) = window.reload() {
        log::warn!("reload: {e}");
    }
}

fn exit(app: &AppHandle) -> BackAction {
    app.exit(0);
    BackAction::Nothing
}

// ---- Commands called from the page -------------------------------------

/// Opens the settings screen; returns its HTML.
#[tauri::command]
async fn settings_open(app: AppHandle, state: State<'_, AppState>) -> Result<String, ()> {
    set_overlay(&app, Overlay::Main).await;
    Ok(state.render(&app, Overlay::Main))
}

/// A tap on the settings screen. Returns the new HTML, or nothing to close it.
#[tauri::command]
async fn settings_event(
    event: UiEvent,
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<String>, ()> {
    let overlay = state.overlay();
    if overlay == Overlay::Closed {
        return Ok(None);
    }
    let next = match event {
        UiEvent::Toggle { key } => {
            let locked = key == "desktop_layout" && state.auto_desktop.load(Ordering::Relaxed);
            if !locked {
                state.settings.update(|s| {
                    if let Some(on) = s.get(&key) {
                        s.set(&key, !on);
                    }
                });
            }
            overlay
        }
        UiEvent::OpenFeed => Overlay::Feed,
        UiEvent::CloseFeed => Overlay::Main,
        UiEvent::Close => Overlay::Closed,
        UiEvent::About => {
            open_external(&app, REPO_URL.to_owned());
            overlay
        }
        UiEvent::Apply => {
            set_overlay(&app, Overlay::Closed).await;
            apply_settings(&app, &window).await;
            return Ok(None);
        }
    };
    set_overlay(&app, next).await;
    Ok((next != Overlay::Closed).then(|| state.render(&app, next)))
}

/// The Android back button, first step.
#[tauri::command]
async fn back_pressed(app: AppHandle, state: State<'_, AppState>) -> Result<BackAction, ()> {
    let armed = *state.exit_armed_at.lock().unwrap();
    Ok(match ui::back_pressed(state.overlay(), armed, Instant::now()) {
        Back::Show(Overlay::Closed) => {
            set_overlay(&app, Overlay::Closed).await;
            BackAction::CloseSettings
        }
        Back::Show(next) => {
            set_overlay(&app, next).await;
            BackAction::Render { html: state.render(&app, next) }
        }
        Back::Page => BackAction::AskPage,
        Back::Exit => exit(&app),
    })
}

/// The Android back button, second step: what the page's `backHandlerNB()`
/// returned.
#[tauri::command]
async fn back_page_result(
    result: String,
    can_go_back: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<BackAction, ()> {
    Ok(match ui::page_result(&result, can_go_back) {
        PageBack::Scrolling => {
            *state.exit_armed_at.lock().unwrap() = Some(Instant::now());
            BackAction::Nothing
        }
        PageBack::Exit => exit(&app),
        PageBack::History => BackAction::GoBack,
        PageBack::Done => BackAction::Nothing,
    })
}

#[tauri::command]
async fn theme_color(color: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), ()> {
    let Some(c) = color::parse(&color) else { return Ok(()) };
    let changed = std::mem::replace(&mut *state.theme.lock().unwrap(), c) != c;
    if changed {
        apply_system_bars(&app).await;
    }
    Ok(())
}

/// Saves media to Downloads, named after the creator and post when the page
/// could tell, and tells the user how it went.
#[tauri::command]
async fn save_media(
    data: String,
    mime: String,
    info: Option<naming::MediaInfo>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), ()> {
    let result: Result<(), MediaError> = async {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let named = naming::describe(&info.unwrap_or_default(), now);
        let tags = media::Tags {
            title: named.title.as_deref(),
            author: named.author.as_deref(),
            description: named.description.as_deref(),
            keywords: &named.tags,
        };
        let file = media::prepare_download(&data, &mime, tags)?;
        drop(data);
        let name = format!("{}.{}", named.stem, file.extension);
        let dir = state.cache_dir.join("downloads");
        let (path, _) = media::write_temp(&dir, "", &file)?;
        if media::is_mp4(file.extension) {
            media::tag_video(&path, tags);
        }
        let saved = app.sabi().save_to_downloads(&path, &file.mime, &name).await;
        let _ = std::fs::remove_file(&path);
        saved.map_err(MediaError::Io)
    }
    .await;
    match result {
        Ok(()) => toast(&app, "saved_to_downloads"),
        Err(e) => {
            log::warn!("save_media: {e:?}");
            toast(&app, e.message_key(false));
        }
    }
    Ok(())
}

/// Copies an image to the clipboard and tells the user how it went.
#[tauri::command]
async fn copy_image(data: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), ()> {
    if cfg!(desktop) {
        toast(&app, "clipboard_not_supported");
        return Ok(());
    }
    let result: Result<(), MediaError> = async {
        let dir = state.cache_dir.join("clipboard_images");
        media::remove_older_than(&dir, Duration::from_secs(3600));
        let file = media::prepare_clipboard(&data)?;
        let (path, _) = media::write_temp(&dir, "clipboard_", &file)?;
        app.sabi().copy_image(&path).await.map_err(MediaError::Io)
    }
    .await;
    match result {
        Ok(()) => toast(&app, "image_copied_to_clipboard"),
        Err(e) => {
            log::warn!("copy_image: {e:?}");
            toast(&app, e.message_key(true));
        }
    }
    Ok(())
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
            settings_open,
            settings_event,
            back_pressed,
            back_page_result,
            theme_color,
            save_media,
            copy_image,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(AppState {
                settings: SettingsStore::load(&app.path().app_config_dir()?),
                cache_dir: app.path().app_cache_dir()?,
                strings: Mutex::new(Strings::for_locale("en")),
                auto_desktop: AtomicBool::new(false),
                theme: Mutex::new(Rgba::TRANSPARENT),
                overlay: Mutex::new(Overlay::Closed),
                exit_armed_at: Mutex::new(None),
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
                let device = handle.sabi().device_info().await;
                let auto = device.as_ref().is_some_and(|d| d.wants_desktop_layout());
                let state = handle.state::<AppState>();
                if let Some(d) = &device {
                    *state.strings.lock().unwrap() = Strings::for_locale(&d.locale);
                }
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
