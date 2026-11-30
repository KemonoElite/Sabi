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

const MAX_AUTHOR: usize = 50;
const MAX_TITLE: usize = 100;
/// Android allows 255 bytes per file name; leave room for " (12).webm".
const MAX_STEM_BYTES: usize = 200;

/// The link that expands a collapsed caption ("T... more"). Lower case.
const MORE: &[&str] = &["see more", "more", "ver más", "mehr anzeigen", "voir plus", "ver mais"];
/// The link that collapses it again ("… #anime less"). Lower case.
const LESS: &[&str] = &["see less", "less", "ver menos", "weniger anzeigen", "voir moins"];

/// Page titles that say nothing about the post.
const GENERIC: &[&str] = &[
    "facebook", "watch", "reels", "reel", "stories", "story", "photo", "photos", "video", "videos",
    "messenger", "log in or sign up to view", "log into facebook", "notifications", "marketplace",
];

fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Whitespace squeezed, invisible marks removed. Punctuation is kept: this is
/// what goes into the file's metadata.
fn tidy(s: &str) -> String {
    let no_marks: String = s.chars().map(|c| if is_invisible(c) || c.is_control() { ' ' } else { c }).collect();
    no_marks.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A post's caption, split into the parts Sabi uses.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Caption {
    /// First line with real text, hashtags removed. Goes in the file name.
    pub title: String,
    /// The whole caption (line breaks kept, filler lines like "." dropped).
    pub text: String,
    /// Hashtags, without the `#`, in order, no duplicates.
    pub tags: Vec<String>,
}

fn strip_suffix_ci<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let cut = line.len().checked_sub(word.len())?;
    (line.is_char_boundary(cut) && line[cut..].eq_ignore_ascii_case(word)).then(|| &line[..cut])
}

/// Removes Facebook's "more"/"less" link from the end of the last line.
/// A collapsed caption ends "…word… more", where the last word may be cut
/// off ("T... more"); that partial word is dropped too.
fn strip_toggle(line: &str) -> String {
    for w in LESS {
        if let Some(rest) = strip_suffix_ci(line, w) {
            if rest.is_empty() || rest.ends_with(' ') {
                return rest.trim_end().to_owned();
            }
        }
    }
    for w in MORE {
        let Some(rest) = strip_suffix_ci(line, w) else { continue };
        let rest = rest.trim_end();
        let before = rest.strip_suffix('…').or_else(|| rest.strip_suffix("..."));
        match before {
            // "… more": the text was cut here.
            Some(before) => {
                let partial_word = !before.is_empty() && !before.ends_with(' ');
                let before = before.trim_end();
                return if partial_word {
                    before.rsplit_once(' ').map_or("", |(keep, _)| keep).trim_end().to_owned()
                } else {
                    before.to_owned()
                };
            }
            // "See more" without dots is still the link; plain "more" is a word.
            None if w.contains(' ') && (rest.is_empty() || line[..line.len() - w.len()].ends_with(' ')) => {
                return rest.to_owned();
            }
            None => {}
        }
    }
    line.to_owned()
}

fn is_hashtag(word: &str) -> bool {
    word.starts_with('#') && word.chars().nth(1).is_some_and(|c| c.is_alphanumeric() || c == '_')
}

fn has_text(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric())
}

/// Splits a raw caption (as the page shows it, line breaks included).
pub fn parse_caption(raw: &str) -> Caption {
    let mut lines: Vec<String> = raw
        .lines()
        .map(|l| {
            let visible: String = l.chars().map(|c| if is_invisible(c) || c.is_control() { ' ' } else { c }).collect();
            visible.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(last) = lines.pop() {
        let last = strip_toggle(&last);
        if !last.is_empty() {
            lines.push(last);
        }
    }
    // Lines of just dots or dashes are spacing, not text.
    lines.retain(|l| has_text(l));

    let mut tags: Vec<String> = Vec::new();
    for word in lines.iter().flat_map(|l| l.split(' ')).filter(|w| is_hashtag(w)) {
        let tag = word[1..].trim_end_matches(|c: char| !(c.is_alphanumeric() || c == '_'));
        if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            tags.push(tag.to_owned());
        }
    }
    let title = lines
        .iter()
        .map(|l| l.split(' ').filter(|w| !is_hashtag(w)).collect::<Vec<_>>().join(" "))
        .find(|l| has_text(l))
        .unwrap_or_default()
        .trim_end_matches([' ', '-', '|', '·', ':', ','])
        .to_owned();
    Caption { title, text: lines.join("\n"), tags }
}

/// A name without the "…" Facebook adds when it shortens one.
fn tidy_name(s: &str) -> String {
    let t = tidy(s);
    t.trim_end_matches(['…', '.', ' ']).to_owned()
}

/// Removes characters that aren't allowed or are awkward in file names and
/// squeezes whitespace.
fn clean(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            // Zero-width and direction marks Facebook sprinkles into names.
            c if c.is_control() || is_invisible(c) => ' ',
            c => c,
        })
        .collect();
    let squeezed = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
    squeezed.trim_matches(|c: char| matches!(c, '.' | ' ' | '-' | '…')).to_owned()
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

/// The file name and the metadata for a download.
#[derive(Debug, PartialEq, Eq)]
pub struct Named {
    /// File name without extension.
    pub stem: String,
    /// Creator, for the artist/author metadata.
    pub author: Option<String>,
    /// Caption's first line, not shortened, for the title metadata.
    pub title: Option<String>,
    /// Whole caption, for the description metadata.
    pub description: Option<String>,
    /// Hashtags without `#`, for the keywords/comment metadata.
    pub tags: Vec<String>,
}

/// Names a download `Creator - Caption`, or `Creator - date` when there's no
/// caption. The creator always comes first when known.
pub fn describe(info: &MediaInfo, utc_secs: i64) -> Named {
    let author = useful(tidy_name(&info.author));
    let caption = parse_caption(&info.title);
    let title = useful(caption.title.clone())
        .or_else(|| useful(clean_page_title(&info.page_title)))
        .filter(|t| Some(t) != author.as_ref());

    let file_author = author.as_deref().map(clean).and_then(useful).map(|a| shorten(&a, MAX_AUTHOR));
    let file_title = title.as_deref().map(clean).and_then(useful).map(|t| shorten(&t, MAX_TITLE));
    let when = || timestamp(utc_secs, info.tz_offset_min);
    let stem = match (file_author, file_title) {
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
    Named {
        stem: stem[..end].trim_end().to_owned(),
        author,
        title,
        description: (!caption.text.is_empty()).then_some(caption.text),
        tags: caption.tags,
    }
}

#[cfg(test)]
fn file_stem(info: &MediaInfo, utc_secs: i64) -> String {
    describe(info, utc_secs).stem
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
        let long = "We drove all night to get here and honestly it was worth every single mile of the trip, \
                    even the part where the car broke down twice";
        let stem = file_stem(&info("Jane", long, ""), NOW);
        assert_eq!(stem, "Jane - We drove all night to get here and honestly it was worth every single mile of the trip, even the");
    }

    #[test]
    fn unsafe_characters_are_removed() {
        let stem = file_stem(&info("A/B\u{200e}", "Line: two? \"yes\" <3 | ok...", ""), NOW);
        assert_eq!(stem, "A B - Line two yes 3 ok");
    }

    #[test]
    fn file_name_uses_the_first_line() {
        let named = describe(&info("Jane", "\n.\nFirst line here\nSecond line", ""), NOW);
        assert_eq!(named.stem, "Jane - First line here");
        assert_eq!(named.description.as_deref(), Some("First line here\nSecond line"));
    }

    #[test]
    fn reel_from_the_screenshot() {
        let caption = "They Thought He Was TRASH, Until He Showed His TRUE Power! - Manhwa Recap \
                       #manhwa #Hero #manhwarecap #anime less";
        let named = describe(&info("Manhwa Xplorer", caption, "Reels | Facebook"), NOW);
        assert_eq!(
            named.stem,
            "Manhwa Xplorer - They Thought He Was TRASH, Until He Showed His TRUE Power! - Manhwa Recap"
        );
        assert_eq!(named.author.as_deref(), Some("Manhwa Xplorer"));
        assert_eq!(
            named.title.as_deref(),
            Some("They Thought He Was TRASH, Until He Showed His TRUE Power! - Manhwa Recap")
        );
    }

    #[test]
    fn collapsed_caption_drops_more_and_the_cut_word() {
        let named = describe(&info("Sugarcoatedk...", "Rip atrium room for katsu 2027 T... more", "Facebook"), NOW);
        assert_eq!(named.stem, "Sugarcoatedk - Rip atrium room for katsu 2027");
        assert_eq!(named.author.as_deref(), Some("Sugarcoatedk"));
        assert_eq!(parse_caption("Great day out… See more").title, "Great day");
        assert_eq!(parse_caption("Great day out … more").title, "Great day out");
        assert_eq!(parse_caption("Great day out ...more").title, "Great day out");
    }

    #[test]
    fn expanded_caption_with_tags() {
        let raw = "Rip atrium room for katsu 2027 T^T\n.\n.\n.\n#cosplay #bunnygirl\n#nikkegoddessofvictory less";
        let named = describe(&info("Sugarcoatedkatsu", raw, "Facebook"), NOW);
        assert_eq!(named.stem, "Sugarcoatedkatsu - Rip atrium room for katsu 2027 T^T");
        assert_eq!(named.title.as_deref(), Some("Rip atrium room for katsu 2027 T^T"));
        assert_eq!(
            named.description.as_deref(),
            Some("Rip atrium room for katsu 2027 T^T\n#cosplay #bunnygirl\n#nikkegoddessofvictory")
        );
        assert_eq!(named.tags, ["cosplay", "bunnygirl", "nikkegoddessofvictory"]);
    }

    #[test]
    fn caption_edge_cases() {
        assert_eq!(parse_caption("Nevertheless").title, "Nevertheless");
        assert_eq!(parse_caption("I want more").title, "I want more");
        let only_tags = parse_caption("#only #tags #Only less");
        assert_eq!((only_tags.title.as_str(), only_tags.tags), ("", vec!["only".to_string(), "tags".to_string()]));
        assert_eq!(parse_caption("C# is fun #code!").tags, ["code"]);
        assert_eq!(parse_caption("C# is fun #code!").title, "C# is fun");
    }

    #[test]
    fn metadata_keeps_punctuation_file_name_does_not() {
        let named = describe(&info("Jane", "Why? Because: \"yes\"", ""), NOW);
        assert_eq!(named.stem, "Jane - Why Because yes");
        assert_eq!(named.title.as_deref(), Some("Why? Because: \"yes\""));
    }

    #[test]
    fn creator_without_text_gets_the_date() {
        let named = describe(&info("Manhwa Xplorer", "#manhwa less", "Reels | Facebook"), NOW);
        assert_eq!(named.stem, "Manhwa Xplorer - 2026-11-29 18.53.20");
        assert_eq!(named.title, None);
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
