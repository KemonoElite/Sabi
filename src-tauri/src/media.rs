//! Turning the `data:` URLs the page sends into files.
//!
//! Port of the decoding half of `DownloadBridge.kt` and `ClipboardBridge.kt`;
//! writing to Downloads and the clipboard is in the platform plugin.

use base64::Engine;
use std::io::Cursor;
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

fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// For downloads: images become PNG (as in the original, for compatibility);
/// videos and anything else are kept as they are.
pub fn prepare_download(data_url: &str, mime: &str) -> Result<Prepared, MediaError> {
    let bytes = decode_data_url(data_url)?;
    if mime.starts_with("image/") {
        if let Some(png) = to_png(&bytes) {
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
    let png = to_png(&bytes).ok_or(MediaError::InvalidImage)?;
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
        let p = prepare_download(&data_url("image/webp", &tiny_png()), "image/webp").unwrap();
        assert_eq!((p.mime.as_str(), p.extension), ("image/png", "png"));
    }

    #[test]
    fn videos_are_kept() {
        let p = prepare_download(&data_url("video/mp4", b"vid"), "video/mp4").unwrap();
        assert_eq!((p.bytes.as_slice(), p.extension), (&b"vid"[..], "mp4"));
        let p = prepare_download(&data_url("video/x-odd", b"v"), "video/x-odd").unwrap();
        assert_eq!(p.extension, "mp4");
        let p = prepare_download(&data_url("image/jpeg", b"broken"), "image/jpeg").unwrap();
        assert_eq!(p.extension, "jpg");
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
