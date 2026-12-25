//! Built-in formatters & minifiers for JSON, XML, and JavaScript,
//! plus web URL detection for "Show Web Addr" highlighting.

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};
use regex::Regex;
use std::io::Cursor;
use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("XML parse error: {0}")]
    Xml(String),
}

/// Pretty-print JSON with `indent` spaces per level.
pub fn format_json(input: &str, indent: usize) -> Result<String, FormatError> {
    let value: serde_json::Value = serde_json::from_str(input)?;
    let indent_bytes = " ".repeat(indent.max(1));
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_bytes.as_bytes());
    let mut buf = Vec::with_capacity(input.len() + 64);
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    serde::Serialize::serialize(&value, &mut ser)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Minify JSON to compact single-line representation.
pub fn minify_json(input: &str) -> Result<String, FormatError> {
    let value: serde_json::Value = serde_json::from_str(input)?;
    Ok(serde_json::to_string(&value)?)
}

/// Pretty-print XML with `indent` spaces per level.
pub fn format_xml(input: &str, indent: usize) -> Result<String, FormatError> {
    let mut reader = Reader::from_str(input);
    reader.config_mut().trim_text(true);
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', indent.max(1));
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => break,
            Ok(ev) => {
                writer
                    .write_event(ev.into_owned())
                    .map_err(|e| FormatError::Xml(e.to_string()))?;
            }
            Err(e) => return Err(FormatError::Xml(e.to_string())),
        }
        buf.clear();
    }
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Minify XML by stripping inter-element indentation whitespace.
pub fn minify_xml(input: &str) -> Result<String, FormatError> {
    let mut reader = Reader::from_str(input);
    reader.config_mut().trim_text(true);
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => break,
            Ok(ev) => {
                writer
                    .write_event(ev.into_owned())
                    .map_err(|e| FormatError::Xml(e.to_string()))?;
            }
            Err(e) => return Err(FormatError::Xml(e.to_string())),
        }
        buf.clear();
    }
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Pretty-print JavaScript/C-like source using a string/comment-aware brace & semicolon formatter.
pub fn format_js(input: &str, indent_size: usize) -> String {
    let step = " ".repeat(indent_size.max(1));
    let mut out = String::with_capacity(input.len() + 64);
    let mut depth = 0usize;
    let mut chars = input.chars().peekable();
    let mut in_string: Option<char> = None;
    let mut escape = false;
    let mut paren_depth = 0usize;
    let mut line_start = true;

    let push_indent = |out: &mut String, depth: usize, step: &str| {
        for _ in 0..depth {
            out.push_str(step);
        }
    };

    while let Some(ch) = chars.next() {
        if let Some(quote) = in_string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == quote {
                in_string = None;
            }
            continue;
        }

        // Line & block comments
        if ch == '/' && chars.peek() == Some(&'/') {
            if line_start {
                push_indent(&mut out, depth, &step);
                line_start = false;
            }
            out.push('/');
            for c in chars.by_ref() {
                out.push(c);
                if c == '\n' {
                    line_start = true;
                    break;
                }
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            if line_start {
                push_indent(&mut out, depth, &step);
                line_start = false;
            }
            out.push(ch);
            out.push(chars.next().unwrap());
            while let Some(c) = chars.next() {
                out.push(c);
                if c == '*' && chars.peek() == Some(&'/') {
                    out.push(chars.next().unwrap());
                    break;
                }
            }
            continue;
        }

        match ch {
            '"' | '\'' | '`' => {
                if line_start {
                    push_indent(&mut out, depth, &step);
                    line_start = false;
                }
                in_string = Some(ch);
                out.push(ch);
            }
            '(' => {
                if line_start {
                    push_indent(&mut out, depth, &step);
                    line_start = false;
                }
                paren_depth += 1;
                out.push(ch);
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                out.push(ch);
            }
            '{' => {
                if !line_start && !out.ends_with(' ') && !out.ends_with('(') {
                    out.push(' ');
                }
                if line_start {
                    push_indent(&mut out, depth, &step);
                }
                out.push('{');
                out.push('\n');
                depth += 1;
                line_start = true;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if !line_start {
                    trim_trailing_spaces(&mut out);
                    out.push('\n');
                }
                push_indent(&mut out, depth, &step);
                out.push('}');
                if matches!(chars.peek(), Some(';' | ',' | ')')) {
                    line_start = false;
                } else {
                    out.push('\n');
                    line_start = true;
                }
            }
            ';' if paren_depth == 0 => {
                out.push(';');
                out.push('\n');
                line_start = true;
            }
            '\n' | '\r' => {
                if !line_start {
                    trim_trailing_spaces(&mut out);
                    out.push('\n');
                    line_start = true;
                }
            }
            ' ' | '\t' => {
                if !line_start && !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            _ => {
                if line_start {
                    push_indent(&mut out, depth, &step);
                    line_start = false;
                }
                out.push(ch);
            }
        }
    }

    out.trim_end().to_owned()
}

/// Minify JavaScript by stripping comments and redundant whitespace outside string literals.
pub fn minify_js(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string: Option<char> = None;
    let mut escape = false;
    let mut pending_space = false;

    while let Some(ch) = chars.next() {
        if let Some(quote) = in_string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == quote {
                in_string = None;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            pending_space = true;
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(c) = chars.next() {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            pending_space = true;
            continue;
        }
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space {
            let prev = out.chars().last();
            if let Some(p) = prev {
                if (p.is_alphanumeric() || p == '_' || p == '$')
                    && (ch.is_alphanumeric() || ch == '_' || ch == '$')
                {
                    out.push(' ');
                }
            }
            pending_space = false;
        }
        if matches!(ch, '"' | '\'' | '`') {
            in_string = Some(ch);
        }
        out.push(ch);
    }
    out
}

fn trim_trailing_spaces(s: &mut String) {
    while s.ends_with(' ') || s.ends_with('\t') {
        s.pop();
    }
}

/// Detect HTTP/HTTPS/FTP URLs in a line, returning `(byte_start, byte_end, url_string)`.
pub fn detect_urls(line: &str) -> Vec<(usize, usize, String)> {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let re = URL_RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:https?|ftp)://[^\s<>"'()\[\]{}]+"#).expect("valid URL regex")
    });
    re.find_iter(line)
        .map(|m| {
            let trimmed = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']);
            let end = m.start() + trimmed.len();
            (m.start(), end, trimmed.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_format_and_minify() {
        let raw = r#"{"a":1,"b":[2,3]}"#;
        let pretty = format_json(raw, 2).unwrap();
        assert!(pretty.contains('\n'));
        assert_eq!(minify_json(&pretty).unwrap(), raw);
    }

    #[test]
    fn xml_format_and_minify() {
        let raw = "<root><item id=\"1\">hello</item></root>";
        let pretty = format_xml(raw, 2).unwrap();
        assert!(pretty.contains("\n  <item"));
        assert_eq!(minify_xml(&pretty).unwrap(), raw);
    }

    #[test]
    fn js_format_and_minify() {
        let raw = "function foo(a){if(a>0){return a+1;}return 0;}";
        let pretty = format_js(raw, 2);
        assert!(pretty.contains("function foo(a) {"));
        assert!(pretty.contains("  if(a>0) {"));
        let min = minify_js(&pretty);
        assert!(min.starts_with("function foo(a){"));
    }

    #[test]
    fn url_detection() {
        let urls =
            detect_urls("Visit https://github.com/cxasm/notepad--, or http://example.org/test.");
        assert_eq!(urls.len(), 2);
        assert_eq!(urls[0].2, "https://github.com/cxasm/notepad--");
        assert_eq!(urls[1].2, "http://example.org/test");
    }
}
