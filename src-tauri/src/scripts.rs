//! The JavaScript that tweaks Facebook (ad blocking, hiding reels, …).
//!
//! Port of `fetchScripts.kt` / `MainViewModel.kt`. Like the original, the
//! newest scripts are fetched from the upstream Nobook repository so selector
//! fixes arrive without an app update; the copies bundled in `scripts/` are
//! used when offline. Fetched copies are also cached on disk.

use crate::settings::Settings;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Where up-to-date scripts are published.
pub const SCRIPT_SRC: &str =
    "https://raw.githubusercontent.com/ycngmn/Nobook/refs/heads/main/app/src/main/res/raw/";

/// How long a page load waits for the first fetch before using cached or
/// bundled scripts.
const FETCH_WAIT: Duration = Duration::from_secs(4);
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);

struct Script {
    file: &'static str,
    bundled: &'static str,
    enabled: fn(&Settings) -> bool,
}

macro_rules! script {
    ($file:literal, $enabled:expr) => {
        Script { file: $file, bundled: include_str!(concat!("../scripts/", $file)), enabled: $enabled }
    };
}

/// Same order as the original app.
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

#[derive(Default)]
struct State {
    remote: HashMap<&'static str, String>,
    fetch_done: bool,
}

/// Holds the newest copy of each script.
#[derive(Clone)]
pub struct ScriptStore {
    state: Arc<(Mutex<State>, Condvar)>,
    cache_dir: PathBuf,
}

impl ScriptStore {
    /// Loads cached copies from `cache_dir`.
    pub fn new(cache_dir: PathBuf) -> Self {
        let mut state = State::default();
        for s in SCRIPTS {
            if let Ok(text) = std::fs::read_to_string(cache_dir.join(s.file)) {
                if !text.trim().is_empty() {
                    state.remote.insert(s.file, text);
                }
            }
        }
        Self { state: Arc::new((Mutex::new(state), Condvar::new())), cache_dir }
    }

    /// Fetches every script from [`SCRIPT_SRC`] on a background thread.
    pub fn refresh_in_background(&self) {
        let this = self.clone();
        std::thread::spawn(move || {
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(FETCH_TIMEOUT))
                .build()
                .new_agent();
            let _ = std::fs::create_dir_all(&this.cache_dir);
            for s in SCRIPTS {
                let url = format!("{SCRIPT_SRC}{}", s.file);
                match agent.get(&url).call().and_then(|mut r| r.body_mut().read_to_string()) {
                    Ok(text) if !text.trim().is_empty() => {
                        let _ = std::fs::write(this.cache_dir.join(s.file), &text);
                        this.state.0.lock().unwrap().remote.insert(s.file, text);
                    }
                    Ok(_) => log::warn!("{url}: empty response"),
                    Err(e) => log::warn!("{url}: {e}"),
                }
            }
            let (lock, cvar) = &*this.state;
            lock.lock().unwrap().fetch_done = true;
            cvar.notify_all();
        });
    }

    /// Joins the enabled scripts into one string to run in the page.
    /// Blocks for up to [`FETCH_WAIT`] the first time, so call it off the UI
    /// thread.
    pub fn assemble(&self, settings: &Settings) -> String {
        let (lock, cvar) = &*self.state;
        let guard = lock.lock().unwrap();
        let (guard, _) = cvar
            .wait_timeout_while(guard, FETCH_WAIT, |s| !s.fetch_done)
            .unwrap();
        assemble_from(&guard.remote, settings)
    }
}

fn assemble_from(remote: &HashMap<&'static str, String>, settings: &Settings) -> String {
    let mut out = String::new();
    for s in SCRIPTS.iter().filter(|s| (s.enabled)(settings)) {
        out.push_str(remote.get(s.file).map(String::as_str).unwrap_or(s.bundled));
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
        let js = assemble_from(&HashMap::new(), &s);
        assert!(js.contains("backHandlerNB"));
        assert!(js.starts_with(SCRIPTS[0].bundled));
        assert!(js.contains(SCRIPTS[8].bundled)); // hide_reels
        assert!(!js.contains(SCRIPTS[1].bundled)); // adblock off
        assert!(!js.contains(SCRIPTS[5].bundled)); // zoom allowed
    }

    #[test]
    fn prefers_fetched_copy() {
        let mut remote = HashMap::new();
        remote.insert("scripts.js", "/*fresh*/".to_string());
        let js = assemble_from(&remote, &Settings::default());
        assert!(js.starts_with("/*fresh*/"));
    }
}
