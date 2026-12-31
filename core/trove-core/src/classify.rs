use crate::op::Category;
use serde::{Deserialize, Serialize};

pub const RULESET_VERSION: u32 = 1;

/// Optional signals extracted by the platform shell or supplied by a client.
/// Missing signals are treated conservatively: an image with no screenshot hint
/// and unknown EXIF stays a Photo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IngestSignals {
    pub mime: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_camera_exif: Option<bool>,
    pub duration_ms: Option<u64>,
    pub captured_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classification {
    pub category: Category,
    pub auto_tags: Vec<String>,
    pub mime: String,
}

pub fn guess_mime(filename: &str, override_mime: Option<&str>) -> String {
    if let Some(m) = override_mime {
        let trimmed = m.trim();
        if !trimmed.is_empty() {
            return trimmed.to_ascii_lowercase();
        }
    }
    mime_guess::from_path(filename)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string()
}

pub fn normalize_tag(raw: &str) -> Option<String> {
    let lower = raw.trim().trim_start_matches('#').to_lowercase();
    let mut out = String::new();
    let mut last_dash = false;
    for ch in lower.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() || out.chars().count() > 32 {
        None
    } else {
        Some(out)
    }
}

fn extension(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn name_has_screenshot_hint(lower: &str) -> bool {
    const HINTS: [&str; 10] = [
        "screenshot",
        "screen shot",
        "screen_shot",
        "screen-shot",
        "screencapture",
        "screen capture",
        "capture d'ecran",
        "capture d’écran",
        "captura de pantalla",
        "bildschirmfoto",
    ];
    HINTS.iter().any(|hint| lower.contains(hint))
}

fn looks_like_screen(width: Option<u32>, height: Option<u32>) -> bool {
    let (Some(w), Some(h)) = (width, height) else {
        return false;
    };
    if w == 0 || h == 0 {
        return false;
    }
    let (long, short) = if w >= h { (w, h) } else { (h, w) };
    long >= 640 && short >= 320 && (long as f32 / short as f32) <= 2.4
}

/// Deterministic classification. The order matters: screenshot checks run
/// before the generic image rule so device screenshots never land in Photos.
pub fn classify(
    filename: &str,
    override_mime: Option<&str>,
    signals: &IngestSignals,
) -> Classification {
    let lower = filename.to_lowercase();
    let ext = extension(filename);
    let mime = signals
        .mime
        .clone()
        .unwrap_or_else(|| guess_mime(filename, override_mime));
    let mut tags: Vec<String> = Vec::new();
    let mut tag = |raw: &str| {
        if let Some(t) = normalize_tag(raw) {
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
    };

    if lower.contains("receipt") || lower.contains("invoice") {
        tag("receipt");
    }

    let is_image = mime.starts_with("image/")
        || matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "heic" | "heif" | "webp" | "gif" | "tif" | "tiff" | "bmp"
        );

    let category = if is_image {
        let screenshot_signal = name_has_screenshot_hint(&lower)
            || (signals.has_camera_exif == Some(false)
                && looks_like_screen(signals.width, signals.height));
        if screenshot_signal {
            tag("screenshot");
            Category::Screenshots
        } else {
            tag("photo");
            match (signals.width, signals.height) {
                (Some(w), Some(h)) if w > h => tag("landscape"),
                (Some(w), Some(h)) if h > w => tag("portrait"),
                _ => {}
            }
            Category::Photos
        }
    } else if is_pdf(mime.as_str(), ext.as_str()) {
        tag("pdf");
        tag("document");
        Category::Documents
    } else if is_office_or_text(mime.as_str(), ext.as_str()) {
        if is_spreadsheet(&ext) {
            tag("spreadsheet");
        } else if is_presentation(&ext) {
            tag("presentation");
        } else if ext == "md" || ext == "markdown" {
            tag("markdown");
        } else if is_code(&ext) {
            tag("code");
        } else {
            tag("document");
        }
        Category::Documents
    } else if is_audio(mime.as_str(), ext.as_str()) {
        tag("audio");
        if signals.duration_ms.unwrap_or(0) > 5 * 60 * 1000 {
            tag("long");
        }
        Category::Media
    } else if is_video(mime.as_str(), ext.as_str()) {
        tag("video");
        if signals.duration_ms.unwrap_or(0) > 5 * 60 * 1000 {
            tag("long");
        }
        Category::Media
    } else if is_archive(mime.as_str(), ext.as_str()) {
        tag("archive");
        Category::Archives
    } else {
        Category::Other
    };

    tags.sort();
    tags.dedup();

    Classification {
        category,
        auto_tags: tags,
        mime,
    }
}

fn is_pdf(mime: &str, ext: &str) -> bool {
    mime == "application/pdf" || ext == "pdf"
}

fn is_spreadsheet(ext: &str) -> bool {
    matches!(
        ext,
        "xls" | "xlsx" | "xlsm" | "csv" | "tsv" | "numbers" | "ods"
    )
}

fn is_presentation(ext: &str) -> bool {
    matches!(ext, "ppt" | "pptx" | "key" | "odp")
}

fn is_code(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "swift"
            | "kt"
            | "kts"
            | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "html"
            | "css"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "sh"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "rb"
            | "php"
    )
}

fn is_office_or_text(mime: &str, ext: &str) -> bool {
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/msword"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                | "application/vnd.ms-excel"
                | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                | "application/vnd.ms-powerpoint"
                | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                | "application/rtf"
                | "application/epub+zip"
                | "application/json"
                | "application/x-yaml"
        )
        || matches!(
            ext,
            "txt"
                | "md"
                | "markdown"
                | "rtf"
                | "doc"
                | "docx"
                | "odt"
                | "pages"
                | "xls"
                | "xlsx"
                | "xlsm"
                | "csv"
                | "tsv"
                | "numbers"
                | "ods"
                | "ppt"
                | "pptx"
                | "key"
                | "odp"
                | "epub"
                | "json"
                | "yaml"
                | "yml"
                | "toml"
                | "rs"
                | "swift"
                | "kt"
                | "kts"
                | "py"
                | "js"
                | "ts"
                | "tsx"
                | "jsx"
                | "html"
                | "css"
                | "sh"
                | "go"
                | "java"
                | "c"
                | "h"
                | "cpp"
                | "hpp"
                | "rb"
                | "php"
        )
}

fn is_audio(mime: &str, ext: &str) -> bool {
    mime.starts_with("audio/")
        || matches!(
            ext,
            "mp3" | "m4a" | "wav" | "flac" | "aac" | "ogg" | "opus" | "aiff" | "aif"
        )
}

fn is_video(mime: &str, ext: &str) -> bool {
    mime.starts_with("video/")
        || matches!(
            ext,
            "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" | "mpg" | "mpeg" | "3gp"
        )
}

fn is_archive(mime: &str, ext: &str) -> bool {
    matches!(
        mime,
        "application/zip"
            | "application/x-zip-compressed"
            | "application/x-7z-compressed"
            | "application/x-tar"
            | "application/gzip"
            | "application/x-gzip"
            | "application/x-rar-compressed"
            | "application/vnd.rar"
            | "application/x-bzip2"
            | "application/x-xz"
    ) || matches!(
        ext,
        "zip" | "7z" | "tar" | "gz" | "tgz" | "rar" | "bz2" | "xz"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signals(mime: &str) -> IngestSignals {
        IngestSignals {
            mime: Some(mime.into()),
            ..Default::default()
        }
    }

    #[test]
    fn screenshots_beat_photos() {
        let c = classify(
            "Screenshot 2026-12-30 at 10.42.18.png",
            None,
            &signals("image/png"),
        );
        assert_eq!(c.category, Category::Screenshots);
        assert_eq!(c.auto_tags, vec!["screenshot"]);

        let mut s = signals("image/png");
        s.width = Some(1179);
        s.height = Some(2556);
        s.has_camera_exif = Some(false);
        let c = classify("IMG_0001.PNG", None, &s);
        assert_eq!(c.category, Category::Screenshots);
    }

    #[test]
    fn camera_image_stays_photo_even_with_screen_like_size() {
        let mut s = signals("image/jpeg");
        s.width = Some(4032);
        s.height = Some(3024);
        s.has_camera_exif = Some(true);
        let c = classify("IMG_4821.JPG", None, &s);
        assert_eq!(c.category, Category::Photos);
        assert_eq!(c.auto_tags, vec!["landscape", "photo"]);
    }

    #[test]
    fn receipt_screenshot_gets_both_tags() {
        let c = classify("receipt-screenshot-01.png", None, &signals("image/png"));
        assert_eq!(c.category, Category::Screenshots);
        assert_eq!(c.auto_tags, vec!["receipt", "screenshot"]);
    }

    #[test]
    fn documents_media_and_archives() {
        assert_eq!(
            classify("Q1 Planning Notes.pdf", None, &Default::default()).category,
            Category::Documents
        );
        assert_eq!(
            classify("budget.xlsx", None, &Default::default()).auto_tags,
            vec!["spreadsheet"]
        );
        assert_eq!(
            classify("offsite-notes.md", None, &Default::default()).auto_tags,
            vec!["markdown"]
        );
        assert_eq!(
            classify("voice-memo.m4a", None, &Default::default()).category,
            Category::Media
        );
        assert_eq!(
            classify("website-assets.zip", None, &Default::default()).category,
            Category::Archives
        );
        assert_eq!(
            classify("mystery.bin", None, &Default::default()).category,
            Category::Other
        );
    }

    #[test]
    fn normalize_tag_kebab_cases_and_bounds() {
        assert_eq!(
            normalize_tag("  #Tax Receipt  "),
            Some("tax-receipt".into())
        );
        assert_eq!(normalize_tag("---"), None);
        assert_eq!(normalize_tag(&"a".repeat(33)), None);
        assert_eq!(normalize_tag("Q4_Planning"), Some("q4-planning".into()));
    }
}
