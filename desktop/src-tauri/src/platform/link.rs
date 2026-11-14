//! Links that arrive from another device. Only web links (`http`, `https`, or a bare `www.`
//! address) are ever opened; anything else is shown as text. A paired device must not be able to
//! make this computer open `file:`, `ms-settings:` or a custom protocol handler.

/// Longest text treated as a link.
pub const MAX_LINK_LEN: usize = 4096;

/// The web address to open, or None when the text is not a single web link.
pub fn web_url(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.len() > MAX_LINK_LEN || t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    let (url, rest) = if lower.starts_with("https://") || lower.starts_with("http://") {
        let at = t.find("://")? + 3;
        (t.to_string(), &t[at..])
    } else if lower.starts_with("www.") {
        (format!("https://{t}"), t)
    } else {
        return None;
    };
    // A host is required: at least one character before the path, without credentials tricks.
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.contains('@') || host.starts_with('.') || host.starts_with(':') {
        return None;
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_web_links_only() {
        assert_eq!(web_url(" https://example.com/a?b=1#c "), Some("https://example.com/a?b=1#c".into()));
        assert_eq!(web_url("HTTP://Example.com"), Some("HTTP://Example.com".into()));
        assert_eq!(web_url("www.example.com/x"), Some("https://www.example.com/x".into()));
        for bad in [
            "",
            "example.com",
            "file:///C:/Windows/System32/calc.exe",
            "ms-settings:privacy",
            "javascript:alert(1)",
            "https://",
            "https:///path",
            "https://user@evil.example",
            "two words https://example.com",
            "https://example.com/\u{0007}",
        ] {
            assert_eq!(web_url(bad), None, "{bad}");
        }
        assert_eq!(web_url(&format!("https://e.com/{}", "a".repeat(MAX_LINK_LEN))), None);
    }
}
