//! File names for downloads: "Creator - Post text.mp4" instead of a number.
//!
//! The page script sends whatever it could find (see `describeMedia` in
//! scripts/download_content.js); this cleans it up and falls back to the date.

use serde::Deserialize;

/// What the page found out about the media being downloaded. Any field may
/// be empty.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MediaInfo {
    pub author: String,
    pub title: String,
    /// `document.title`, used when the post text wasn't found.
    pub page_title: String,
    /// `Date.getTimezoneOffset()`: minutes to add to local time to get UTC.
    pub tz_offset_min: i32,
}

const MAX_AUTHOR: usize = 40;
const MAX_TITLE: usize = 60;
/// Android allows 255 bytes per file name; leave room for " (12).webm".
const MAX_STEM_BYTES: usize = 180;

/// Page titles that say nothing about the post.
const GENERIC: &[&str] = &[
    "facebook", "watch", "reels", "reel", "stories", "story", "photo", "photos", "video", "videos",
    "messenger", "log in or sign up to view", "log into facebook", "notifications", "marketplace",
];

/// Removes characters that aren't allowed or are awkward in file names and
/// squeezes whitespace.
fn clean(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            // Zero-width and direction marks Facebook sprinkles into names.
            '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' => ' ',
            c => c,
        })
        .collect();
    let squeezed = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
    squeezed.trim_matches(|c: char| c == '.' || c == ' ' || c == '-').to_owned()
}

/// Cuts to `max` characters, at a word boundary when one is near.
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().take(max).collect();
    let at_word = match cut.rfind(' ') {
        Some(i) if i >= cut.len() / 2 => &cut[..i],
        _ => cut.as_str(),
    };
    at_word.trim_end_matches([' ', ',', '.', '-', ':', ';']).to_owned()
}

/// "(3) Jane Doe | Facebook" → "Jane Doe"; generic titles → empty.
fn clean_page_title(s: &str) -> String {
    let mut t = s.trim();
    // Unread count prefix.
    if let Some(rest) = t.strip_prefix('(') {
        if let Some((count, after)) = rest.split_once(')') {
            if count.trim_end_matches('+').chars().all(|c| c.is_ascii_digit()) {
                t = after.trim_start();
            }
        }
    }
    for suffix in [" | Facebook", " - Facebook", " | Messenger"] {
        if let Some(rest) = t.strip_suffix(suffix) {
            t = rest;
        }
    }
    let t = clean(t);
    if GENERIC.contains(&t.to_lowercase().as_str()) { String::new() } else { t }
}

fn useful(s: String) -> Option<String> {
    (!s.is_empty() && !GENERIC.contains(&s.to_lowercase().as_str())).then_some(s)
}

/// Local date and time as `2026-11-29 16.30.05` (no colons: not allowed on
/// every file system).
pub fn timestamp(utc_secs: i64, tz_offset_min: i32) -> String {
    let local = utc_secs - i64::from(tz_offset_min) * 60;
    let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}.{:02}.{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// The file name without extension.
pub fn file_stem(info: &MediaInfo, utc_secs: i64) -> String {
    let author = useful(shorten(&clean(&info.author), MAX_AUTHOR));
    let title = useful(clean(&info.title))
        .or_else(|| useful(clean_page_title(&info.page_title)))
        .filter(|t| Some(t) != author.as_ref())
        .map(|t| shorten(&t, MAX_TITLE));
    let when = || timestamp(utc_secs, info.tz_offset_min);
    let stem = match (author, title) {
        (Some(a), Some(t)) => format!("{a} - {t}"),
        (Some(a), None) => format!("{a} - {}", when()),
        (None, Some(t)) => t,
        (None, None) => format!("Sabi {}", when()),
    };
    // Byte limit, at a character boundary.
    let mut end = stem.len().min(MAX_STEM_BYTES);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    stem[..end].trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_000_000; // 2026-11-30 00:53:20 UTC

    fn info(author: &str, title: &str, page_title: &str) -> MediaInfo {
        MediaInfo { author: author.into(), title: title.into(), page_title: page_title.into(), tz_offset_min: 360 }
    }

    #[test]
    fn author_and_title() {
        assert_eq!(file_stem(&info("Jane Doe", "Sunset at the lake", ""), NOW), "Jane Doe - Sunset at the lake");
    }

    #[test]
    fn long_text_is_cut_at_a_word() {
        let long = "We drove all night to get here and honestly it was worth every single mile of the trip";
        let stem = file_stem(&info("Jane", long, ""), NOW);
        assert_eq!(stem, "Jane - We drove all night to get here and honestly it was worth");
    }

    #[test]
    fn unsafe_characters_and_newlines_are_removed() {
        let stem = file_stem(&info("A/B\u{200e}", "Line one\nLine: two? \"yes\" <3 | ok...", ""), NOW);
        assert_eq!(stem, "A B - Line one Line two yes 3 ok");
    }

    #[test]
    fn falls_back_to_page_title_then_date() {
        assert_eq!(file_stem(&info("Jane", "", "(12) Morning walk | Facebook"), NOW), "Jane - Morning walk");
        // 360 minutes behind UTC (Chicago in winter).
        assert_eq!(file_stem(&info("Jane", "", "Facebook"), NOW), "Jane - 2026-11-29 18.53.20");
        assert_eq!(file_stem(&info("", "", "(3) Facebook"), NOW), "Sabi 2026-11-29 18.53.20");
        assert_eq!(file_stem(&info("", "Just text", ""), NOW), "Just text");
    }

    #[test]
    fn title_equal_to_author_is_dropped() {
        assert_eq!(file_stem(&info("Jane Doe", "", "Jane Doe | Facebook"), NOW), "Jane Doe - 2026-11-29 18.53.20");
    }

    #[test]
    fn generic_author_is_ignored() {
        assert_eq!(file_stem(&info("Facebook", "Cat video", ""), NOW), "Cat video");
    }

    #[test]
    fn stays_under_the_byte_limit() {
        let stem = file_stem(&info(&"界".repeat(40), &"字".repeat(60), ""), NOW);
        assert!(stem.len() <= MAX_STEM_BYTES && stem.is_char_boundary(stem.len()));
    }

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(0, 0), "1970-01-01 00.00.00");
        assert_eq!(timestamp(951_782_400, 0), "2000-02-29 00.00.00");
        assert_eq!(timestamp(1_709_251_199, -60), "2024-03-01 00.59.59");
    }
}
