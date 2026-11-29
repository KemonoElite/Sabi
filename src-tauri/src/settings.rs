//! User settings, saved as JSON in the app's config folder.
//!
//! Port of `SettingsDataStore.kt` / `SettingsViewModel.kt`. Defaults match the
//! original app.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub remove_ads: bool,
    pub download_content: bool,
    pub copy_to_clipboard: bool,
    pub desktop_layout: bool,
    pub immersive_mode: bool,
    pub sticky_navbar: bool,
    pub pinch_to_zoom: bool,
    pub amoled_black: bool,
    pub hide_suggested: bool,
    pub hide_reels: bool,
    pub hide_stories: bool,
    pub hide_people_you_may_know: bool,
    pub hide_groups: bool,
    /// Set when desktop layout was switched on automatically (tablet or
    /// landscape), so it can be switched back off on a phone.
    pub revert_desktop: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            remove_ads: true,
            download_content: false,
            copy_to_clipboard: false,
            desktop_layout: false,
            immersive_mode: false,
            sticky_navbar: true,
            pinch_to_zoom: false,
            amoled_black: false,
            hide_suggested: false,
            hide_reels: false,
            hide_stories: false,
            hide_people_you_may_know: false,
            hide_groups: false,
            revert_desktop: false,
        }
    }
}

/// The toggles the settings screen can change, by JSON name.
/// (`revert_desktop` is internal and deliberately not listed.)
macro_rules! toggles {
    ($($field:ident),* $(,)?) => {
        impl Settings {
            /// Reads one toggle. `None` for an unknown or internal key.
            pub fn get(&self, key: &str) -> Option<bool> {
                match key {
                    $(stringify!($field) => Some(self.$field),)*
                    _ => None,
                }
            }

            /// Sets one toggle. Returns false for an unknown or internal key.
            pub fn set(&mut self, key: &str, value: bool) -> bool {
                match key {
                    $(stringify!($field) => { self.$field = value; true })*
                    _ => false,
                }
            }
        }
    };
}

toggles!(
    remove_ads,
    download_content,
    copy_to_clipboard,
    desktop_layout,
    immersive_mode,
    sticky_navbar,
    pinch_to_zoom,
    amoled_black,
    hide_suggested,
    hide_reels,
    hide_stories,
    hide_people_you_may_know,
    hide_groups,
);

impl Settings {
    /// Applies the automatic desktop layout rule (from Nobook): on a
    /// tablet or in landscape, turn desktop layout on (and remember that it was
    /// automatic); back on a phone, undo it.
    pub fn apply_auto_desktop(&mut self, auto_desktop: bool) {
        if auto_desktop && !self.desktop_layout {
            self.revert_desktop = true;
            self.desktop_layout = true;
        } else if !auto_desktop && self.revert_desktop {
            self.revert_desktop = false;
            self.desktop_layout = false;
        }
    }
}

/// Settings plus where they're saved.
pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<Settings>,
}

impl SettingsStore {
    /// Loads `settings.json` from `dir`, falling back to defaults.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let current = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { path, current: Mutex::new(current) }
    }

    pub fn get(&self) -> Settings {
        self.current.lock().unwrap().clone()
    }

    /// Changes the settings and saves them right away.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> Settings {
        let mut s = self.current.lock().unwrap();
        f(&mut s);
        if let Err(e) = self.save(&s) {
            log::warn!("could not save settings: {e}");
        }
        s.clone()
    }

    fn save(&self, s: &Settings) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
        std::fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_desktop_turns_on_and_reverts() {
        let mut s = Settings::default();
        s.apply_auto_desktop(true);
        assert!(s.desktop_layout && s.revert_desktop);
        s.apply_auto_desktop(false);
        assert!(!s.desktop_layout && !s.revert_desktop);
    }

    #[test]
    fn manual_desktop_is_kept_on_phone() {
        let mut s = Settings { desktop_layout: true, ..Default::default() };
        s.apply_auto_desktop(false);
        assert!(s.desktop_layout);
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let mut s = Settings::default();
        assert!(s.set("hide_reels", true) && s.hide_reels);
        assert!(!s.set("revert_desktop", true));
        assert!(!s.set("nope", true));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hide_groups":true}"#).unwrap();
        assert!(s.hide_groups && s.remove_ads && s.sticky_navbar);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = std::env::temp_dir().join(format!("sabi-test-{}", std::process::id()));
        let store = SettingsStore::load(&dir);
        store.update(|s| s.hide_stories = true);
        assert!(SettingsStore::load(&dir).get().hide_stories);
        let _ = std::fs::remove_dir_all(dir);
    }
}
