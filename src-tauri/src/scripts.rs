//! The JavaScript that tweaks Facebook's page (ad blocking, hiding reels, …).
//!
//! These scripts edit Facebook's page as it changes, so they have to run
//! inside it as JavaScript. They're compiled into the app; nothing is
//! downloaded. Rust decides which ones run.

use crate::settings::Settings;

struct Script {
    source: &'static str,
    enabled: fn(&Settings) -> bool,
}

macro_rules! script {
    ($file:literal, $enabled:expr) => {
        Script { source: include_str!(concat!("../scripts/", $file)), enabled: $enabled }
    };
}

/// `scripts.js` defines helpers the others use, so it goes first.
const SCRIPTS: &[Script] = &[
    script!("scripts.js", |_| true),
    script!("adblock.js", |s| s.remove_ads),
    script!("download_content.js", |s| s.download_content),
    script!("copy_to_clipboard.js", |s| s.copy_to_clipboard),
    script!("sticky_navbar.js", |s| s.sticky_navbar),
    // This script *disables* pinch-to-zoom, so it runs when zoom is off.
    script!("pinch_to_zoom.js", |s| !s.pinch_to_zoom),
    script!("amoled_black.js", |s| s.amoled_black),
    script!("hide_suggested.js", |s| s.hide_suggested),
    script!("hide_reels.js", |s| s.hide_reels),
    script!("hide_stories.js", |s| s.hide_stories),
    script!("hide_pymk.js", |s| s.hide_people_you_may_know),
    script!("hide_groups.js", |s| s.hide_groups),
];

/// Joins the scripts enabled in `settings` into one string to run in the page.
pub fn assemble(settings: &Settings) -> String {
    let mut out = String::new();
    for s in SCRIPTS.iter().filter(|s| (s.enabled)(settings)) {
        out.push_str(s.source);
        // Each file is a standalone script; keep them from running together.
        out.push_str("\n;\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_scripts_from_settings() {
        let s = Settings { remove_ads: false, hide_reels: true, pinch_to_zoom: true, ..Default::default() };
        let js = assemble(&s);
        assert!(js.starts_with(SCRIPTS[0].source));
        assert!(js.contains("backHandlerNB"));
        assert!(js.contains(SCRIPTS[8].source)); // hide_reels
        assert!(!js.contains(SCRIPTS[1].source)); // adblock off
        assert!(!js.contains(SCRIPTS[5].source)); // zoom allowed
    }
}
