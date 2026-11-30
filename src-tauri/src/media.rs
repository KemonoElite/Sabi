//! Turning the `data:` URLs the page sends into files.
//!
//! Port of the decoding half of `DownloadBridge.kt` and `ClipboardBridge.kt`;
//! writing to Downloads and the clipboard is in the platform plugin.

use base64::Engine;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Why handling media failed. The page maps these to translated messages.
#[derive(Debug, PartialEq, Eq)]
pub enum MediaError {
    InvalidData,
    InvalidImage,
    Io(String),
}

impl MediaError {
    /// Key of the message in `i18n/strings.json`.
    pub fn message_key(&self, for_clipboard: bool) -> &'static str {
        match (self, for_clipboard) {
            (MediaError::InvalidData, false) => "download_failed_invalid_data",
            (MediaError::InvalidData, true) => "copy_failed_invalid_data",
            (MediaError::InvalidImage, _) => "copy_failed_invalid_image",
            (MediaError::Io(_), false) => "failed_to_save_file",
            (MediaError::Io(_), true) => "failed_to_copy_image",
        }
    }
}

/// A file ready to hand to the platform.
#[derive(Debug)]
pub struct Prepared {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub extension: &'static str,
}

/// Decodes `data:<mime>;base64,<payload>`. Only the part after the comma is
/// used, like the original.
pub fn decode_data_url(data_url: &str) -> Result<Vec<u8>, MediaError> {
    let (_, payload) = data_url.split_once(',').ok_or(MediaError::InvalidData)?;
    base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|_| MediaError::InvalidData)
}

/// What gets written into the file besides the media itself.
#[derive(Debug, Default, Clone, Copy)]
pub struct Tags<'a> {
    pub title: Option<&'a str>,
    pub author: Option<&'a str>,
    /// The whole caption.
    pub description: Option<&'a str>,
    /// Hashtags without `#`.
    pub keywords: &'a [String],
}

impl Tags<'_> {
    fn is_empty(&self) -> bool {
        self.title.is_none() && self.author.is_none() && self.description.is_none() && self.keywords.is_empty()
    }

    /// "#cosplay #bunnygirl", for fields most apps show (comment).
    fn hashtags(&self) -> Option<String> {
        (!self.keywords.is_empty()).then(|| self.keywords.iter().map(|k| format!("#{k}")).collect::<Vec<_>>().join(" "))
    }
}

fn to_png(bytes: &[u8], tags: Tags) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, img.width(), img.height());
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    // Standard PNG keywords; iTXt so any language works.
    let hashtags = tags.hashtags();
    for (key, value) in [
        ("Title", tags.title),
        ("Author", tags.author),
        ("Description", tags.description),
        ("Comment", hashtags.as_deref()),
    ] {
        if let Some(v) = value {
            enc.add_itxt_chunk(key.into(), v.into()).ok()?;
        }
    }
    let mut writer = enc.write_header().ok()?;
    writer.write_image_data(img.as_raw()).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// True if the MP4 is fragmented (has top-level `moof` boxes). Those store
/// absolute offsets that tagging would shift, so they're left untagged.
fn is_fragmented(path: &Path) -> std::io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut pos = 0u64;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos))?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head)?;
        let size32 = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as u64;
        let kind = &head[4..8];
        if kind == b"moof" || kind == b"mfra" {
            return Ok(true);
        }
        let size = match size32 {
            0 => break, // box runs to the end of the file
            1 => {
                let mut large = [0u8; 8];
                f.read_exact(&mut large)?;
                u64::from_be_bytes(large)
            }
            n => n,
        };
        if size < 8 {
            break; // malformed; stop looking
        }
        pos += size;
    }
    Ok(false)
}

/// Writes title, artist, description and hashtags into an MP4/MOV file. Best effort: fragmented or
/// unusual files are left untagged. A copy is tagged and swapped in only on
/// success, so a failure can't damage the download.
pub fn tag_video(path: &Path, tags: Tags) {
    if tags.is_empty() {
        return;
    }
    match is_fragmented(path) {
        Ok(false) => {}
        Ok(true) => {
            log::info!("not tagging fragmented MP4 {}", path.display());
            return;
        }
        Err(e) => {
            log::warn!("could not read {}: {e}", path.display());
            return;
        }
    }
    let copy = path.with_extension("tagging");
    let result = std::fs::copy(path, &copy)
        .map_err(mp4ameta::Error::from)
        .and_then(|_| mp4ameta::Tag::read_from_path(&copy))
        .and_then(|mut tag| {
            if let Some(t) = tags.title {
                tag.set_title(t);
            }
            if let Some(a) = tags.author {
                tag.set_artist(a);
            }
            if let Some(d) = tags.description {
                tag.set_description(d);
            }
            if let Some(h) = tags.hashtags() {
                // One value: most readers only show the first of several.
                tag.set_keyword(tags.keywords.join(", "));
                tag.set_comment(h);
            }
            tag.write_to_path(&copy)
        })
        .and_then(|_| std::fs::rename(&copy, path).map_err(mp4ameta::Error::from));
    if let Err(e) = result {
        log::warn!("could not tag {}: {e}", path.display());
        let _ = std::fs::remove_file(&copy);
    }
}

/// True for files [`tag_video`] can tag.
pub fn is_mp4(extension: &str) -> bool {
    matches!(extension, "mp4" | "m4v" | "mov" | "m4a")
}

/// For downloads: images become PNG (as in the original, for compatibility)
/// with the title and creator inside; videos and anything else are kept as
/// they are (tag them with [`tag_video`] once written).
pub fn prepare_download(data_url: &str, mime: &str, tags: Tags) -> Result<Prepared, MediaError> {
    let bytes = decode_data_url(data_url)?;
    if mime.starts_with("image/") {
        if let Some(png) = to_png(&bytes, tags) {
            return Ok(Prepared { bytes: png, mime: "image/png".into(), extension: "png" });
        }
    }
    let fallback = if mime.starts_with("video/") { "mp4" } else { "bin" };
    Ok(Prepared {
        bytes,
        mime: mime.to_owned(),
        extension: extension_for(mime).unwrap_or(fallback),
    })
}

/// For the clipboard: must be a real image, always stored as PNG.
pub fn prepare_clipboard(data_url: &str) -> Result<Prepared, MediaError> {
    let bytes = decode_data_url(data_url)?;
    let png = to_png(&bytes, Tags::default()).ok_or(MediaError::InvalidImage)?;
    Ok(Prepared { bytes: png, mime: "image/png".into(), extension: "png" })
}

fn extension_for(mime: &str) -> Option<&'static str> {
    let base = mime.split(';').next()?.trim();
    Some(match base {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/bmp" => "bmp",
        "image/heic" => "heic",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/3gpp" => "3gp",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "application/pdf" => "pdf",
        _ => return None,
    })
}

fn now_millis() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// Writes `file` into `dir` as `<prefix><millis>.<ext>` and returns the path
/// and file name.
pub fn write_temp(dir: &Path, prefix: &str, file: &Prepared) -> Result<(PathBuf, String), MediaError> {
    std::fs::create_dir_all(dir).map_err(|e| MediaError::Io(e.to_string()))?;
    let name = format!("{prefix}{}.{}", now_millis(), file.extension);
    let path = dir.join(&name);
    std::fs::write(&path, &file.bytes).map_err(|e| MediaError::Io(e.to_string()))?;
    Ok((path, name))
}

/// Deletes files in `dir` older than `max_age` (old clipboard images).
pub fn remove_older_than(dir: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > max_age);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn data_url(mime: &str, bytes: &[u8]) -> String {
        format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    fn tiny_png() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::new(2, 2).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn rejects_missing_comma_and_bad_base64() {
        assert_eq!(decode_data_url("abc").unwrap_err(), MediaError::InvalidData);
        assert_eq!(decode_data_url("data:x;base64,@@@").unwrap_err(), MediaError::InvalidData);
    }

    #[test]
    fn images_become_png() {
        let p = prepare_download(&data_url("image/webp", &tiny_png()), "image/webp", Tags::default()).unwrap();
        assert_eq!((p.mime.as_str(), p.extension), ("image/png", "png"));
    }

    #[test]
    fn videos_are_kept() {
        let p = prepare_download(&data_url("video/mp4", b"vid"), "video/mp4", Tags::default()).unwrap();
        assert_eq!((p.bytes.as_slice(), p.extension), (&b"vid"[..], "mp4"));
        let p = prepare_download(&data_url("video/x-odd", b"v"), "video/x-odd", Tags::default()).unwrap();
        assert_eq!(p.extension, "mp4");
        let p = prepare_download(&data_url("image/jpeg", b"broken"), "image/jpeg", Tags::default()).unwrap();
        assert_eq!(p.extension, "jpg");
    }

    #[test]
    fn png_carries_title_and_author() {
        let keywords = vec!["sunset".to_string(), "夕日".to_string()];
        let tags = Tags { title: Some("Sunset – 夕日"), author: Some("Jane Doe"), description: Some("Sunset – 夕日\n#sunset #夕日"), keywords: &keywords };
        let p = prepare_download(&data_url("image/png", &tiny_png()), "image/png", tags).unwrap();
        let reader = png::Decoder::new(Cursor::new(p.bytes)).read_info().unwrap();
        let text: Vec<(String, String)> = reader
            .info()
            .utf8_text
            .iter()
            .map(|c| (c.keyword.clone(), c.get_text().unwrap()))
            .collect();
        assert!(text.contains(&("Title".into(), "Sunset – 夕日".into())));
        assert!(text.contains(&("Author".into(), "Jane Doe".into())));
        assert!(text.contains(&("Comment".into(), "#sunset #夕日".into())));
        assert!(text.contains(&("Description".into(), "Sunset – 夕日\n#sunset #夕日".into())));
    }

    /// Tags a copy of a fixture; returns the tag read back and whether the
    /// bytes changed.
    fn tag_fixture(name: &str) -> (mp4ameta::Tag, bool) {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        let dst = std::env::temp_dir().join(format!("sabi-{}-{name}", std::process::id()));
        std::fs::copy(&src, &dst).unwrap();
        let keywords = vec!["manhwa".to_string(), "anime".to_string()];
        let tags = Tags {
            title: Some("They Thought He Was TRASH!"),
            author: Some("Manhwa Xplorer"),
            description: Some("They Thought He Was TRASH!\n#manhwa #anime"),
            keywords: &keywords,
        };
        tag_video(&dst, tags);
        let tag = mp4ameta::Tag::read_from_path(&dst).unwrap();
        let changed = std::fs::read(&src).unwrap() != std::fs::read(&dst).unwrap();
        assert!(!dst.with_extension("tagging").exists(), "temporary copy left behind");
        let _ = std::fs::remove_file(dst);
        (tag, changed)
    }

    #[test]
    fn mp4_gets_title_and_artist() {
        let (tag, changed) = tag_fixture("tiny.mp4");
        assert!(changed);
        assert_eq!(tag.title(), Some("They Thought He Was TRASH!"));
        assert_eq!(tag.artist(), Some("Manhwa Xplorer"));
        assert_eq!(tag.description(), Some("They Thought He Was TRASH!\n#manhwa #anime"));
        assert_eq!(tag.comment(), Some("#manhwa #anime"));
        assert_eq!(tag.keywords().collect::<Vec<_>>(), ["manhwa, anime"]);
    }

    #[test]
    fn fragmented_mp4_is_left_alone() {
        // Tagging these breaks playback, so they must come out byte-for-byte.
        let (tag, changed) = tag_fixture("fragmented.mp4");
        assert!(!changed);
        assert_eq!(tag.title(), None);
    }

    #[test]
    fn clipboard_needs_a_real_image() {
        assert!(prepare_clipboard(&data_url("image/png", &tiny_png())).is_ok());
        assert_eq!(
            prepare_clipboard(&data_url("image/png", b"nope")).unwrap_err(),
            MediaError::InvalidImage
        );
    }
}
