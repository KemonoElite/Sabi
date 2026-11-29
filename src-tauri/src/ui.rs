//! The settings screen and the back button.
//!
//! Rust renders the screen as HTML and keeps track of what is open; the page
//! only mounts the HTML and reports taps (see `js/bridge.js`).
//! Replaces SettingsDialog.kt, SettingsContent.kt, SettingsItem.kt and the
//! back handling in NobookWV.kt.

use crate::i18n::Strings;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::time::{Duration, Instant};

/// What part of the settings screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    Closed,
    Main,
    /// The "Customize feed" dialog on top of the main screen.
    Feed,
}

/// A tap on the settings screen. Matches the `data-event` attributes below.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Toggle { key: String },
    OpenFeed,
    CloseFeed,
    Close,
    Apply,
    About,
}

/// What the page should do after a back press.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum BackAction {
    Render { html: String },
    CloseSettings,
    /// Run the page's `backHandlerNB()` and report the result.
    AskPage,
    GoBack,
    Nothing,
}

/// A second press within this time of "scrolled to top" exits.
pub const EXIT_WINDOW: Duration = Duration::from_millis(800);

/// What Rust should do in response to a back press.
#[derive(Debug, PartialEq, Eq)]
pub enum Back {
    Show(Overlay),
    Page,
    Exit,
}

/// First step of a back press: close the settings screen if it's open.
pub fn back_pressed(overlay: Overlay, exit_armed_at: Option<Instant>, now: Instant) -> Back {
    match overlay {
        Overlay::Feed => Back::Show(Overlay::Main),
        Overlay::Main => Back::Show(Overlay::Closed),
        Overlay::Closed if exit_armed_at.is_some_and(|t| now.duration_since(t) < EXIT_WINDOW) => Back::Exit,
        Overlay::Closed => Back::Page,
    }
}

/// What the page's `backHandlerNB()` said.
#[derive(Debug, PartialEq, Eq)]
pub enum PageBack {
    /// It handled the press (closed a dialog, scrolled to top); arm exit.
    Scrolling,
    Exit,
    /// It didn't handle it: go back in history, or exit if there's none.
    History,
    Done,
}

pub fn page_result(result: &str, can_go_back: bool) -> PageBack {
    match result {
        "exit" => PageBack::Exit,
        "scrolling" => PageBack::Scrolling,
        "false" | "" if can_go_back => PageBack::History,
        "false" | "" => PageBack::Exit,
        _ => PageBack::Done,
    }
}

// ---- Rendering ---------------------------------------------------------

/// Material icon paths (Apache 2.0).
mod icon {
    pub const BACK: &str = "M17.77 3.77 16 2 6 12l10 10 1.77-1.77L9.54 12z";
    pub const SHIELD: &str = "M12 1 3 5v6c0 5.55 3.84 10.74 9 12 5.16-1.26 9-6.45 9-12V5l-9-4zm7 10c0 4.52-2.98 8.69-7 9.93-4.02-1.24-7-5.41-7-9.93V6.3l7-3.11 7 3.11V11z";
    pub const DOWNLOAD: &str = "M19 9h-4V3H9v6H5l7 7 7-7zM5 18v2h14v-2H5z";
    pub const COPY: &str = "M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z";
    pub const GRID: &str = "M3 3v8h8V3H3zm6 6H5V5h4v4zm-6 4v8h8v-8H3zm6 6H5v-4h4v4zm4-16v8h8V3h-8zm6 6h-4V5h4v4zm-6 4v8h8v-8h-8zm6 6h-4v-4h4v4z";
    pub const ZOOM: &str = "M15.5 14h-.79l-.28-.27A6.47 6.47 0 0 0 16 9.5 6.5 6.5 0 1 0 9.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14zm.5-7H9v2H7v1h2v2h1v-2h2V9h-2z";
    pub const DESKTOP: &str = "M21 2H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H3V4h18v12z";
    pub const FULLSCREEN: &str = "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z";
    pub const NAVBAR: &str = "M8 11h3v10h2V11h3l-4-4-4 4zM4 3v2h16V3H4z";
    pub const CIRCLE: &str = "M12 2C6.47 2 2 6.47 2 12s4.47 10 10 10 10-4.47 10-10S17.53 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8z";
    pub const BOLT: &str = "M11 21h-1l1-7H7.5c-.88 0-.33-.75-.31-.78C8.48 10.94 10.42 7.54 13.01 3h1l-1 7h3.51c.4 0 .62.19.4.66C12.97 17.55 11 21 11 21z";
}

const CSS: &str = include_str!("../ui/settings.css");

enum Item {
    Toggle { key: &'static str, icon: &'static str, title: &'static str, sub: &'static str },
    Feed,
}

const MAIN: &[&[Item]] = &[
    &[
        Item::Toggle { key: "remove_ads", icon: icon::SHIELD, title: "remove_ads_title", sub: "hide_sponsored_ads_from_your_feed" },
        Item::Toggle { key: "download_content", icon: icon::DOWNLOAD, title: "download_content_title", sub: "enable_download_button_on_media_view" },
        Item::Toggle { key: "copy_to_clipboard", icon: icon::COPY, title: "copy_to_clipboard_title", sub: "enable_copy_to_clipboard_button_on_media_view" },
        Item::Feed,
    ],
    &[
        Item::Toggle { key: "pinch_to_zoom", icon: icon::ZOOM, title: "pinch_to_zoom_title", sub: "use_two_fingers_to_zoom_in_or_out" },
        Item::Toggle { key: "desktop_layout", icon: icon::DESKTOP, title: "desktop_layout_title", sub: "force_desktop_layout_may_not_be_suitable_for_smaller_display" },
        Item::Toggle { key: "immersive_mode", icon: icon::FULLSCREEN, title: "immersive_mode_title", sub: "hide_system_bars_for_a_fullscreen_experience" },
        Item::Toggle { key: "sticky_navbar", icon: icon::NAVBAR, title: "sticky_navbar_title", sub: "keep_the_navigation_bar_visible_while_scrolling" },
        Item::Toggle { key: "amoled_black", icon: icon::CIRCLE, title: "amoled_black_title", sub: "enable_pure_black_theme_for_amoled_displays" },
    ],
];

/// (key, title, only in the mobile layout)
const FEED: &[(&str, &str, bool)] = &[
    ("hide_suggested", "suggested_posts", false),
    ("hide_reels", "reels", false),
    ("hide_stories", "stories", false),
    ("hide_people_you_may_know", "people_you_may_know", true),
    ("hide_groups", "groups", true),
];

/// Everything the screen shows.
pub struct Screen<'a> {
    pub settings: &'a Settings,
    /// Desktop layout is forced on by the screen size, so its switch is greyed out.
    pub auto_desktop: bool,
    pub strings: Strings,
    pub identifier: &'a str,
    pub version: &'a str,
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn svg(path: &str) -> String {
    format!(r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="{path}"/></svg>"#)
}

impl Screen<'_> {
    fn t(&self, key: &str) -> String {
        esc(self.strings.get(key))
    }

    fn toggle_row(&self, out: &mut String, key: &str, icon: Option<&str>, title: &str, sub: Option<&str>) {
        let on = self.settings.get(key).unwrap_or(false);
        let disabled = key == "desktop_layout" && self.auto_desktop;
        let _ = write!(
            out,
            r#"<button class="row" data-event="toggle" data-key="{key}" role="switch" aria-checked="{on}" aria-disabled="{disabled}">{icon}<span class="txt"><div class="title">{title}</div>{sub}</span><span class="switch{cls}"></span></button>"#,
            icon = icon.map(svg).unwrap_or_default(),
            title = self.t(title),
            sub = sub.map(|s| format!(r#"<div class="sub">{}</div>"#, self.t(s))).unwrap_or_default(),
            cls = if on { " on" } else { "" },
        );
    }

    /// The HTML for `overlay` (empty when closed).
    pub fn render(&self, overlay: Overlay) -> String {
        if overlay == Overlay::Closed {
            return String::new();
        }
        let mut out = format!(
            r#"<style>{CSS}</style><div class="screen"><header><button class="icon-btn" data-event="close" aria-label="Back">{back}</button><h1>{title}</h1></header><main>"#,
            back = svg(icon::BACK),
            title = self.t("sabi_settings"),
        );
        for group in MAIN {
            out.push_str(r#"<div class="group">"#);
            for item in *group {
                match item {
                    Item::Toggle { key, icon, title, sub } => self.toggle_row(&mut out, key, Some(icon), title, Some(sub)),
                    Item::Feed => {
                        let _ = write!(
                            out,
                            r#"<button class="row" data-event="open_feed">{}<span class="txt"><div class="title">{}</div><div class="sub">{}</div></span></button>"#,
                            svg(icon::GRID),
                            self.t("customize_feed_title"),
                            self.t("customize_feed"),
                        );
                    }
                }
            }
            out.push_str("</div>");
        }
        let _ = write!(
            out,
            r#"<button class="footer" data-event="about">{} | v{}</button></main><button class="fab" data-event="apply">{}<span>{}</span></button>"#,
            esc(self.identifier),
            esc(self.version),
            svg(icon::BOLT),
            self.t("apply_immediately"),
        );
        if overlay == Overlay::Feed {
            // `data-self`: only a tap on the dark background itself closes it.
            out.push_str(r#"<div class="scrim" data-event="close_feed" data-self="1"><div class="dialog">"#);
            for (key, title, mobile_only) in FEED {
                if !(*mobile_only && self.settings.desktop_layout) {
                    self.toggle_row(&mut out, key, None, title, None);
                }
            }
            out.push_str("</div></div>");
        }
        out.push_str("</div>");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(settings: &Settings, auto_desktop: bool) -> Screen<'_> {
        Screen { settings, auto_desktop, strings: Strings::for_locale("en"), identifier: "id", version: "0.1.0" }
    }

    #[test]
    fn renders_all_rows() {
        let s = Settings::default();
        let html = screen(&s, false).render(Overlay::Main);
        assert_eq!(html.matches(r#"data-event="toggle""#).count(), 8);
        assert!(html.contains("Sabi settings") && html.contains("id | v0.1.0"));
        assert!(html.contains(r#"data-key="remove_ads" role="switch" aria-checked="true""#));
        assert!(!html.contains(r#"data-event="close_feed""#));
        assert!(screen(&s, false).render(Overlay::Closed).is_empty());
    }

    #[test]
    fn auto_desktop_greys_out_the_switch() {
        let s = Settings::default();
        let html = screen(&s, true).render(Overlay::Main);
        assert!(html.contains(r#"data-key="desktop_layout" role="switch" aria-checked="false" aria-disabled="true""#));
    }

    #[test]
    fn feed_dialog_hides_mobile_only_rows_in_desktop_layout() {
        let mobile = Settings::default();
        let desktop = Settings { desktop_layout: true, ..Default::default() };
        let count = |s: &Settings| screen(s, false).render(Overlay::Feed).matches(r#"data-event="toggle""#).count();
        assert_eq!(count(&mobile), 8 + 5);
        assert_eq!(count(&desktop), 8 + 3);
    }

    #[test]
    fn escapes_text() {
        assert_eq!(esc(r#"<a href="x">&'"#), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
    }

    #[test]
    fn back_closes_feed_then_settings_then_asks_page() {
        let now = Instant::now();
        assert_eq!(back_pressed(Overlay::Feed, None, now), Back::Show(Overlay::Main));
        assert_eq!(back_pressed(Overlay::Main, None, now), Back::Show(Overlay::Closed));
        assert_eq!(back_pressed(Overlay::Closed, None, now), Back::Page);
    }

    #[test]
    fn second_press_soon_after_scrolling_exits() {
        let t = Instant::now();
        assert_eq!(back_pressed(Overlay::Closed, Some(t), t + Duration::from_millis(300)), Back::Exit);
        assert_eq!(back_pressed(Overlay::Closed, Some(t), t + Duration::from_millis(900)), Back::Page);
    }

    #[test]
    fn page_results() {
        assert_eq!(page_result("false", true), PageBack::History);
        assert_eq!(page_result("false", false), PageBack::Exit);
        assert_eq!(page_result("exit", true), PageBack::Exit);
        assert_eq!(page_result("scrolling", true), PageBack::Scrolling);
        assert_eq!(page_result("true", true), PageBack::Done);
    }

    #[test]
    fn events_parse_from_page_json() {
        let e: UiEvent = serde_json::from_str(r#"{"type":"toggle","key":"hide_reels"}"#).unwrap();
        assert_eq!(e, UiEvent::Toggle { key: "hide_reels".into() });
        let e: UiEvent = serde_json::from_str(r#"{"type":"open_feed"}"#).unwrap();
        assert_eq!(e, UiEvent::OpenFeed);
    }
}
