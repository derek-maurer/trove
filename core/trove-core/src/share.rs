//! Turning shared text and links into vault files.
//!
//! Share sheets on iOS and Android (and clipboard imports on macOS) hand Trove
//! arbitrary text or a URL rather than a file. To keep the ledger content-
//! addressed and every client able to sync, preview, and re-share the result,
//! shared text is stored as a small note file:
//!
//! * a single `http(s)://` URL becomes a Markdown link note (`*.md`, auto-tag `link`)
//! * anything else becomes a plain-text note (`*.txt`)
//!
//! The display name comes from the share subject (page title / note title)
//! when the platform provides one; otherwise it is derived from the URL host
//! or the first line of the text.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedTextFile {
    pub display_name: String,
    pub content: Vec<u8>,
    pub is_link: bool,
}

/// Build the note file for shared text or a shared link. Returns `None` when
/// the text is empty/whitespace.
pub fn shared_text_file(text: &str, subject: Option<&str>) -> Option<SharedTextFile> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let body = normalized.trim();
    if body.is_empty() {
        return None;
    }
    let subject_title = subject
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty());
    let subject_name = subject_title
        .as_deref()
        .and_then(|s| sanitize_name(s, 64));

    if let Some(url) = single_url(body) {
        let base = subject_name
            .or_else(|| link_name(url))
            .unwrap_or_else(|| "Link".into());
        let mut content = String::new();
        if let Some(title) = &subject_title {
            content.push_str("# ");
            content.push_str(title);
            content.push_str("\n\n");
            content.push_str(url);
            content.push('\n');
        } else {
            content.push_str(url);
            content.push('\n');
        }
        return Some(SharedTextFile {
            display_name: format!("{base}.md"),
            content: content.into_bytes(),
            is_link: true,
        });
    }

    let base = subject_name
        .or_else(|| text_snippet(body))
        .unwrap_or_else(|| "Shared text".into());
    let mut content = body.to_string();
    content.push('\n');
    Some(SharedTextFile {
        display_name: format!("{base}.txt"),
        content: content.into_bytes(),
        is_link: false,
    })
}

/// True when `text` is exactly one http(s) URL with no surrounding words.
fn single_url(text: &str) -> Option<&str> {
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &text["https://".len()..]
    } else if lower.starts_with("http://") {
        &text["http://".len()..]
    } else {
        return None;
    };
    if rest.is_empty() || rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
        return None;
    }
    Some(text)
}

fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(rest);
    let authority = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or("").to_lowercase()
    } else {
        authority
            .split(':')
            .next()
            .unwrap_or(authority)
            .to_lowercase()
    };
    host.trim_start_matches("www.").to_string()
}

fn link_name(url: &str) -> Option<String> {
    let host = url_host(url);
    if host.is_empty() {
        return None;
    }
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let path = rest.split_once('/').map(|(_, p)| p).unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    let last = path.split('/').filter(|s| !s.is_empty()).last();
    let slug = last
        .map(|segment| segment.replace(['-', '_'], " "))
        .and_then(|segment| sanitize_name(&segment, 40))
        .filter(|slug| !slug.chars().all(|c| c.is_ascii_digit()));
    match slug {
        Some(slug) => Some(format!("{host} - {slug}")),
        None => Some(host),
    }
}

fn text_snippet(body: &str) -> Option<String> {
    let first = body.lines().find(|line| !line.trim().is_empty())?;
    sanitize_name(first, 48)
}

fn sanitize_name(raw: &str, max_chars: usize) -> Option<String> {
    let mut out = String::new();
    let mut last_space = false;
    for ch in raw.chars() {
        let ch = if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            ' '
        } else {
            ch
        };
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    let trimmed = out.trim().trim_matches('.').trim();
    let limited: String = trimmed.chars().take(max_chars).collect();
    let limited = limited.trim().trim_matches('.').trim_end_matches(['.', ' ']).trim();
    if limited.is_empty() {
        None
    } else {
        Some(limited.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_url_becomes_markdown_link_note() {
        let note = shared_text_file("  https://example.com/docs/guide  ", None).unwrap();
        assert!(note.is_link);
        assert_eq!(note.display_name, "example.com - guide.md");
        assert_eq!(String::from_utf8(note.content).unwrap(), "https://example.com/docs/guide\n");
    }

    #[test]
    fn titled_url_becomes_markdown_link_note() {
        let note = shared_text_file("https://example.com", Some("Example Domain")).unwrap();
        assert!(note.is_link);
        assert_eq!(note.display_name, "Example Domain.md");
        assert_eq!(
            String::from_utf8(note.content).unwrap(),
            "# Example Domain\n\nhttps://example.com\n"
        );
    }

    #[test]
    fn host_only_url_uses_host_name() {
        let note = shared_text_file("https://www.example.com/", None).unwrap();
        assert_eq!(note.display_name, "example.com.md");
    }

    #[test]
    fn plain_text_becomes_note_file() {
        let note = shared_text_file("Buy oat milk\nand call Sam", Some("Groceries")).unwrap();
        assert!(!note.is_link);
        assert_eq!(note.display_name, "Groceries.txt");
        assert_eq!(
            String::from_utf8(note.content).unwrap(),
            "Buy oat milk\nand call Sam\n"
        );
    }

    #[test]
    fn untitled_text_is_named_from_first_line() {
        let note = shared_text_file("\n\n  Lunch with Sam at 1pm: Cafe Blue  \nsecond line", None).unwrap();
        assert!(!note.is_link);
        assert_eq!(note.display_name, "Lunch with Sam at 1pm Cafe Blue.txt");
    }

    #[test]
    fn url_with_extra_words_stays_text_note() {
        let note = shared_text_file("Look at https://example.com please", None).unwrap();
        assert!(!note.is_link);
        assert_eq!(note.display_name, "Look at https example.com please.txt");
    }

    #[test]
    fn subjects_are_sanitized_and_bounded() {
        let note = shared_text_file("body", Some("  Q1/Q2: Plan?  ")).unwrap();
        assert_eq!(note.display_name, "Q1 Q2 Plan.txt");
        let long = shared_text_file("body", Some(&"a".repeat(120))).unwrap();
        assert_eq!(long.display_name, format!("{}.txt", "a".repeat(64)));
    }

    #[test]
    fn empty_text_is_rejected() {
        assert!(shared_text_file("   \n\t ", Some("Title")).is_none());
    }
}
