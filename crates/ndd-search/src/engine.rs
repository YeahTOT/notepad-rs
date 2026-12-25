//! Core single-document search & replace engine supporting Normal, Extended
//! (`\n`, `\r`, `\t`, `\0`, `\xHH`), and Regex (with `$1`, `$2` capture replacement),
//! SIMD `memchr`/`memmem` fast literal search, Rope-native zero-copy scanning,
//! In-Selection scoping, and Preserve-Case replacement.

use ndd_core::Document;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_PREVIEW_CHARS: usize = 240;

#[derive(Debug, Error)]
pub enum SearchError {
    #[error("Invalid regular expression: {0}")]
    InvalidRegex(#[from] regex::Error),
    #[error("Empty search query")]
    EmptyQuery,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Operation cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SearchMode {
    #[default]
    Normal,
    Extended,
    Regex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchOptions {
    pub query: String,
    pub replace: String,
    pub mode: SearchMode,
    pub match_case: bool,
    pub match_whole_word: bool,
    pub wrap_around: bool,
    pub backward: bool,
    #[serde(default)]
    pub in_selection: bool,
    #[serde(default)]
    pub preserve_case: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            replace: String::new(),
            mode: SearchMode::Normal,
            match_case: false,
            match_whole_word: false,
            wrap_around: true,
            backward: false,
            in_selection: false,
            preserve_case: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub line: usize,
    pub col: usize,
    pub matched_text: String,
    pub line_preview: String,
}

/// Transform `replacement` to mirror the casing style of `matched` (ALL CAPS, Title Case, lowercase).
pub fn apply_preserve_case(matched: &str, replacement: &str) -> String {
    if matched.is_empty() || replacement.is_empty() {
        return replacement.to_owned();
    }
    let mut alpha_count = 0usize;
    let mut upper_count = 0usize;
    let mut lower_count = 0usize;
    let mut first_is_upper = false;
    for ch in matched.chars() {
        if ch.is_alphabetic() {
            if alpha_count == 0 {
                first_is_upper = ch.is_uppercase();
            }
            alpha_count += 1;
            if ch.is_uppercase() {
                upper_count += 1;
            } else if ch.is_lowercase() {
                lower_count += 1;
            }
        }
    }
    if alpha_count == 0 {
        return replacement.to_owned();
    }
    if upper_count == alpha_count && alpha_count > 1 {
        replacement.to_uppercase()
    } else if lower_count == alpha_count {
        replacement.to_lowercase()
    } else if first_is_upper && lower_count == alpha_count - 1 {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(first) => {
                let mut out: String = first.to_uppercase().collect();
                out.push_str(&chars.as_str().to_lowercase());
                out
            }
            None => String::new(),
        }
    } else if upper_count == alpha_count {
        // Single uppercase letter
        replacement.to_uppercase()
    } else {
        replacement.to_owned()
    }
}

/// Expand Notepad-- Extended escape sequences: `\n`, `\r`, `\t`, `\0`, `\\`, `\xHH`.
pub fn expand_extended(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('0') => out.push('\0'),
            Some('\\') => out.push('\\'),
            Some('x') => {
                let h1 = chars.next();
                let h2 = chars.next();
                if let (Some(a), Some(b)) = (h1, h2) {
                    let hex_str: String = [a, b].into_iter().collect();
                    if let Ok(byte) = u8::from_str_radix(&hex_str, 16) {
                        out.push(byte as char);
                    } else {
                        out.push_str("\\x");
                        out.push(a);
                        out.push(b);
                    }
                } else {
                    out.push_str("\\x");
                    if let Some(a) = h1 {
                        out.push(a);
                    }
                }
            }
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// If the options represent a case-sensitive, non-whole-word literal search, return the needle
/// so callers can use SIMD `memchr::memmem`.
fn literal_needle(opts: &SearchOptions) -> Option<String> {
    if !opts.match_case || opts.match_whole_word {
        return None;
    }
    match opts.mode {
        SearchMode::Normal => Some(opts.query.clone()),
        SearchMode::Extended => Some(expand_extended(&opts.query)),
        SearchMode::Regex => None,
    }
}

/// Compile a `Regex` corresponding to the user's `SearchOptions`.
pub fn build_regex(opts: &SearchOptions) -> Result<Regex, SearchError> {
    if opts.query.is_empty() {
        return Err(SearchError::EmptyQuery);
    }
    let raw_pattern = match opts.mode {
        SearchMode::Normal => regex::escape(&opts.query),
        SearchMode::Extended => regex::escape(&expand_extended(&opts.query)),
        SearchMode::Regex => opts.query.clone(),
    };
    let pattern = if opts.match_whole_word {
        format!(r"\b(?:{raw_pattern})\b")
    } else {
        raw_pattern
    };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(!opts.match_case)
        .multi_line(true)
        .build()?;
    Ok(re)
}

/// Find every match in `text`, computing line numbers, char offsets, and truncated line previews.
/// Uses SIMD `memchr::memmem` for case-sensitive literal searches and single-pass monotonic
/// line/char tracking with zero extra allocations when no match is found.
pub fn find_all(text: &str, opts: &SearchOptions) -> Result<Vec<SearchMatch>, SearchError> {
    if opts.query.is_empty() {
        return Err(SearchError::EmptyQuery);
    }
    let byte_ranges: Vec<(usize, usize)> = if let Some(needle) = literal_needle(opts) {
        if needle.is_empty() {
            return Err(SearchError::EmptyQuery);
        }
        let nlen = needle.len();
        memchr::memmem::find_iter(text.as_bytes(), needle.as_bytes())
            .map(|pos| (pos, pos + nlen))
            .collect()
    } else {
        let re = build_regex(opts)?;
        re.find_iter(text).map(|m| (m.start(), m.end())).collect()
    };

    if byte_ranges.is_empty() {
        return Ok(Vec::new());
    }

    let bytes = text.as_bytes();
    let mut matches = Vec::with_capacity(byte_ranges.len());
    let mut cur_byte = 0usize;
    let mut cur_char = 0usize;
    let mut cur_line = 0usize;
    let mut cur_line_byte_start = 0usize;
    let mut cur_line_char_start = 0usize;

    for (byte_start, byte_end) in byte_ranges {
        if byte_start > cur_byte {
            let segment = &text[cur_byte..byte_start];
            // Advance line/char counters monotonically across `segment`.
            let seg_bytes = segment.as_bytes();
            let mut rel = 0usize;
            while let Some(nl) = memchr::memchr(b'\n', &seg_bytes[rel..]) {
                let abs_nl = rel + nl;
                cur_char += segment[rel..abs_nl + 1].chars().count();
                cur_line += 1;
                cur_line_byte_start = cur_byte + abs_nl + 1;
                cur_line_char_start = cur_char;
                rel = abs_nl + 1;
            }
            if rel < segment.len() {
                cur_char += segment[rel..].chars().count();
            }
            cur_byte = byte_start;
        }

        let col = cur_char - cur_line_char_start;
        let char_start = cur_char;
        let matched = &text[byte_start..byte_end];
        let matched_chars = matched.chars().count();
        let char_end = char_start + matched_chars;

        let line_byte_end = memchr::memchr(b'\n', &bytes[cur_line_byte_start..])
            .map(|rel| cur_line_byte_start + rel)
            .unwrap_or(text.len());
        let line_preview = truncate_preview(&text[cur_line_byte_start..line_byte_end]);

        matches.push(SearchMatch {
            byte_start,
            byte_end,
            char_start,
            char_end,
            line: cur_line,
            col,
            matched_text: matched.to_owned(),
            line_preview,
        });
    }
    Ok(matches)
}

/// Find the next (or previous, when `opts.backward` is true) match relative to `from_char`.
pub fn find_next(
    text: &str,
    from_char: usize,
    opts: &SearchOptions,
) -> Result<Option<SearchMatch>, SearchError> {
    let all = find_all(text, opts)?;
    select_next_match(&all, from_char, opts)
}

fn select_next_match(
    all: &[SearchMatch],
    from_char: usize,
    opts: &SearchOptions,
) -> Result<Option<SearchMatch>, SearchError> {
    if all.is_empty() {
        return Ok(None);
    }
    if opts.backward {
        if let Some(m) = all.iter().rev().find(|m| m.char_end <= from_char) {
            return Ok(Some(m.clone()));
        }
        if opts.wrap_around {
            return Ok(all.last().cloned());
        }
        Ok(None)
    } else {
        if let Some(m) = all.iter().find(|m| m.char_start >= from_char) {
            return Ok(Some(m.clone()));
        }
        if opts.wrap_around {
            return Ok(all.first().cloned());
        }
        Ok(None)
    }
}

/// Rope-native document search supporting `opts.in_selection` and avoiding full-document
/// `String` allocation for single-line normal searches and selection-scoped searches.
pub fn find_all_in_document(
    doc: &Document,
    opts: &SearchOptions,
) -> Result<Vec<SearchMatch>, SearchError> {
    if opts.query.is_empty() {
        return Err(SearchError::EmptyQuery);
    }

    if opts.in_selection {
        let (sel_start_pos, sel_end_pos) = doc.selection.ordered();
        let sel_start = doc.pos_to_char(sel_start_pos);
        let sel_end = doc.pos_to_char(sel_end_pos);
        if sel_start == sel_end {
            return Ok(Vec::new());
        }
        let slice_text = doc.rope().slice(sel_start..sel_end).to_string();
        let base_byte = doc.rope().char_to_byte(sel_start);
        let mut hits = find_all(&slice_text, opts)?;
        for m in &mut hits {
            m.char_start += sel_start;
            m.char_end += sel_start;
            m.byte_start += base_byte;
            m.byte_end += base_byte;
            let line = doc.rope().char_to_line(m.char_start);
            m.line = line;
            m.col = m.char_start - doc.rope().line_to_char(line);
            m.line_preview = truncate_preview(&doc.line_text(line));
        }
        return Ok(hits);
    }

    // Fast Rope line-by-line scan for single-line Normal searches (zero full-document String copy).
    if opts.mode == SearchMode::Normal && !opts.query.contains('\n') && !opts.query.contains('\r') {
        let needle_opt = literal_needle(opts);
        let finder = needle_opt
            .as_deref()
            .map(|n| memchr::memmem::Finder::new(n.as_bytes()));
        let re_opt = if finder.is_none() {
            Some(build_regex(opts)?)
        } else {
            None
        };

        let mut matches = Vec::new();
        let total_lines = doc.rope().len_lines();
        for line_idx in 0..total_lines {
            let line_slice = doc.rope().line(line_idx);
            let cow: std::borrow::Cow<'_, str> = match line_slice.as_str() {
                Some(s) => std::borrow::Cow::Borrowed(s),
                None => std::borrow::Cow::Owned(line_slice.to_string()),
            };
            let line_str = cow.strip_suffix('\n').unwrap_or(&cow);
            let line_str = line_str.strip_suffix('\r').unwrap_or(line_str);
            if line_str.is_empty() {
                continue;
            }
            let line_char_start = doc.rope().line_to_char(line_idx);
            let line_byte_start = doc.rope().line_to_byte(line_idx);

            if let Some(ref fnd) = finder {
                let nlen = needle_opt.as_ref().map_or(0, String::len);
                let mut offset = 0usize;
                let mut preview_cache: Option<String> = None;
                while let Some(rel) = fnd.find(&line_str.as_bytes()[offset..]) {
                    let b_start = offset + rel;
                    let b_end = b_start + nlen;
                    let col = line_str[..b_start].chars().count();
                    let matched = &line_str[b_start..b_end];
                    let m_chars = matched.chars().count();
                    let preview = preview_cache
                        .get_or_insert_with(|| truncate_preview(line_str))
                        .clone();
                    matches.push(SearchMatch {
                        byte_start: line_byte_start + b_start,
                        byte_end: line_byte_start + b_end,
                        char_start: line_char_start + col,
                        char_end: line_char_start + col + m_chars,
                        line: line_idx,
                        col,
                        matched_text: matched.to_owned(),
                        line_preview: preview,
                    });
                    offset = b_end.max(b_start + 1);
                    if offset > line_str.len() {
                        break;
                    }
                }
            } else if let Some(ref re) = re_opt {
                let mut preview_cache: Option<String> = None;
                for m in re.find_iter(line_str) {
                    let col = line_str[..m.start()].chars().count();
                    let m_chars = m.as_str().chars().count();
                    let preview = preview_cache
                        .get_or_insert_with(|| truncate_preview(line_str))
                        .clone();
                    matches.push(SearchMatch {
                        byte_start: line_byte_start + m.start(),
                        byte_end: line_byte_start + m.end(),
                        char_start: line_char_start + col,
                        char_end: line_char_start + col + m_chars,
                        line: line_idx,
                        col,
                        matched_text: m.as_str().to_owned(),
                        line_preview: preview,
                    });
                }
            }
        }
        return Ok(matches);
    }

    let text = doc.text();
    find_all(&text, opts)
}

/// Rope-native next/prev match search respecting `opts.in_selection`, `opts.backward`, and `opts.wrap_around`.
pub fn find_next_in_document(
    doc: &Document,
    from_char: usize,
    opts: &SearchOptions,
) -> Result<Option<SearchMatch>, SearchError> {
    let all = find_all_in_document(doc, opts)?;
    select_next_match(&all, from_char, opts)
}

/// Count matches without allocating previews. Uses SIMD `memmem` for literal case-sensitive queries.
pub fn count_matches(text: &str, opts: &SearchOptions) -> Result<usize, SearchError> {
    if opts.query.is_empty() {
        return Err(SearchError::EmptyQuery);
    }
    if let Some(needle) = literal_needle(opts) {
        if needle.is_empty() {
            return Err(SearchError::EmptyQuery);
        }
        return Ok(memchr::memmem::find_iter(text.as_bytes(), needle.as_bytes()).count());
    }
    let re = build_regex(opts)?;
    Ok(re.find_iter(text).count())
}

/// Rope-native match counting respecting `opts.in_selection`.
pub fn count_matches_in_document(
    doc: &Document,
    opts: &SearchOptions,
) -> Result<usize, SearchError> {
    if opts.query.is_empty() {
        return Err(SearchError::EmptyQuery);
    }
    if opts.in_selection {
        let (sel_start_pos, sel_end_pos) = doc.selection.ordered();
        let sel_start = doc.pos_to_char(sel_start_pos);
        let sel_end = doc.pos_to_char(sel_end_pos);
        if sel_start == sel_end {
            return Ok(0);
        }
        let slice_text = doc.rope().slice(sel_start..sel_end).to_string();
        return count_matches(&slice_text, opts);
    }
    if opts.mode == SearchMode::Normal && !opts.query.contains('\n') && !opts.query.contains('\r') {
        if let Some(needle) = literal_needle(opts) {
            let finder = memchr::memmem::Finder::new(needle.as_bytes());
            let mut total = 0usize;
            for line_slice in doc.rope().lines() {
                let cow: std::borrow::Cow<'_, str> = match line_slice.as_str() {
                    Some(s) => std::borrow::Cow::Borrowed(s),
                    None => std::borrow::Cow::Owned(line_slice.to_string()),
                };
                total += finder.find_iter(cow.as_bytes()).count();
            }
            return Ok(total);
        }
    }
    let text = doc.text();
    count_matches(&text, opts)
}

/// Replace all matches in raw text, returning `(new_text, replacement_count)`.
/// Respects `opts.preserve_case`.
pub fn replace_all_in_text(
    text: &str,
    opts: &SearchOptions,
) -> Result<(String, usize), SearchError> {
    let re = build_regex(opts)?;
    let count = re.find_iter(text).count();
    if count == 0 {
        return Ok((text.to_owned(), 0));
    }
    let replaced = match opts.mode {
        SearchMode::Normal => {
            if opts.preserve_case {
                re.replace_all(text, |caps: &regex::Captures| {
                    apply_preserve_case(&caps[0], &opts.replace)
                })
                .into_owned()
            } else {
                re.replace_all(text, regex::NoExpand(&opts.replace))
                    .into_owned()
            }
        }
        SearchMode::Extended => {
            let expanded = expand_extended(&opts.replace);
            if opts.preserve_case {
                re.replace_all(text, |caps: &regex::Captures| {
                    apply_preserve_case(&caps[0], &expanded)
                })
                .into_owned()
            } else {
                re.replace_all(text, regex::NoExpand(&expanded))
                    .into_owned()
            }
        }
        SearchMode::Regex => {
            // Support both `$1` and `\1` backreference conventions plus `\n`, `\t`.
            let normalized = normalize_regex_replacement(&opts.replace);
            if opts.preserve_case {
                re.replace_all(text, |caps: &regex::Captures| {
                    let mut buf = String::new();
                    caps.expand(&normalized, &mut buf);
                    apply_preserve_case(&caps[0], &buf)
                })
                .into_owned()
            } else {
                re.replace_all(text, normalized.as_str()).into_owned()
            }
        }
    };
    Ok((replaced, count))
}

/// Replace a single match inside a `Document` (respecting `opts.preserve_case`).
pub fn replace_single_in_document(
    doc: &mut Document,
    m: &SearchMatch,
    opts: &SearchOptions,
) -> Result<bool, SearchError> {
    let mut replacement = match opts.mode {
        SearchMode::Normal => opts.replace.clone(),
        SearchMode::Extended => expand_extended(&opts.replace),
        SearchMode::Regex => {
            let re = build_regex(opts)?;
            let normalized = normalize_regex_replacement(&opts.replace);
            re.replace(&m.matched_text, normalized.as_str())
                .into_owned()
        }
    };
    if opts.preserve_case {
        replacement = apply_preserve_case(&m.matched_text, &replacement);
    }
    Ok(doc.replace_char_range(m.char_start, m.char_end, &replacement))
}

/// Replace all matches in a `Document` (or current selection when `opts.in_selection` is true)
/// as a single undoable operation.
pub fn replace_all_in_document(
    doc: &mut Document,
    opts: &SearchOptions,
) -> Result<usize, SearchError> {
    if doc.read_only {
        return Ok(0);
    }
    if opts.in_selection {
        let (sel_start_pos, sel_end_pos) = doc.selection.ordered();
        let sel_start = doc.pos_to_char(sel_start_pos);
        let sel_end = doc.pos_to_char(sel_end_pos);
        if sel_start == sel_end {
            return Ok(0);
        }
        let slice_text = doc.rope().slice(sel_start..sel_end).to_string();
        let (replaced, count) = replace_all_in_text(&slice_text, opts)?;
        if count > 0 {
            let new_len = replaced.chars().count();
            doc.replace_char_range(sel_start, sel_end, &replaced);
            doc.selection.anchor = doc.char_to_pos(sel_start);
            doc.selection.head = doc.char_to_pos(sel_start + new_len);
        }
        return Ok(count);
    }
    let text = doc.text();
    let (replaced, count) = replace_all_in_text(&text, opts)?;
    if count > 0 {
        doc.set_full_text(&replaced);
    }
    Ok(count)
}

fn normalize_regex_replacement(repl: &str) -> String {
    let mut out = String::with_capacity(repl.len());
    let mut chars = repl.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('r') => {
                    chars.next();
                    out.push('\r');
                }
                Some('t') => {
                    chars.next();
                    out.push('\t');
                }
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                Some(d) if d.is_ascii_digit() => {
                    chars.next();
                    out.push('$');
                    out.push(d);
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn truncate_preview(line: &str) -> String {
    let trimmed = line.trim_end_matches('\r');
    let count = trimmed.chars().count();
    if count <= MAX_PREVIEW_CHARS {
        trimmed.to_owned()
    } else {
        let mut s: String = trimmed.chars().take(MAX_PREVIEW_CHARS).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_whole_word_and_case() {
        let text = "cat catalog Cat CAT";
        let opts = SearchOptions {
            query: "cat".into(),
            match_case: false,
            match_whole_word: true,
            ..Default::default()
        };
        let matches = find_all(text, &opts).unwrap();
        assert_eq!(matches.len(), 3);
        assert_eq!(matches[0].col, 0);
        assert_eq!(matches[1].col, 12);
        assert_eq!(matches[2].col, 16);
    }

    #[test]
    fn extended_escapes_and_replace() {
        let text = "a\nb\nc";
        let opts = SearchOptions {
            query: r"\n".into(),
            replace: r"\t".into(),
            mode: SearchMode::Extended,
            ..Default::default()
        };
        let (out, cnt) = replace_all_in_text(text, &opts).unwrap();
        assert_eq!(cnt, 2);
        assert_eq!(out, "a\tb\tc");
    }

    #[test]
    fn regex_capture_group_replace() {
        // Exact example from Ndd v3.7 manual p.87!
        let text = "123-hello-456\n123-world-456";
        let opts = SearchOptions {
            query: r"(123)-(.+)-(456)".into(),
            replace: "000-$2-888".into(),
            mode: SearchMode::Regex,
            ..Default::default()
        };
        let (out, cnt) = replace_all_in_text(text, &opts).unwrap();
        assert_eq!(cnt, 2);
        assert_eq!(out, "000-hello-888\n000-world-888");
    }

    #[test]
    fn find_next_forward_backward_wrap() {
        let text = "foo bar foo baz foo";
        let mut opts = SearchOptions {
            query: "foo".into(),
            wrap_around: true,
            backward: false,
            ..Default::default()
        };
        assert_eq!(find_next(text, 1, &opts).unwrap().unwrap().char_start, 8);
        assert_eq!(find_next(text, 17, &opts).unwrap().unwrap().char_start, 0);
        opts.backward = true;
        assert_eq!(find_next(text, 10, &opts).unwrap().unwrap().char_start, 0);
        assert_eq!(find_next(text, 0, &opts).unwrap().unwrap().char_start, 16);
    }

    #[test]
    fn simd_literal_preserve_case_and_in_selection() {
        // SIMD case-sensitive literal search with UTF-8 CJK lines
        let text = "你好 foo 世界\n第二行 foo 结束\nFOO";
        let opts_simd = SearchOptions {
            query: "foo".into(),
            match_case: true,
            ..Default::default()
        };
        let m = find_all(text, &opts_simd).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].line, 0);
        assert_eq!(m[0].col, 3);
        assert_eq!(m[1].line, 1);
        assert_eq!(m[1].col, 4);
        assert_eq!(count_matches(text, &opts_simd).unwrap(), 2);

        // Preserve case replacement
        let (out, cnt) = replace_all_in_text(
            "foo Foo FOO",
            &SearchOptions {
                query: "foo".into(),
                replace: "bar".into(),
                match_case: false,
                preserve_case: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cnt, 3);
        assert_eq!(out, "bar Bar BAR");

        // Rope-native In Selection search & replace
        let mut doc = Document::from_text("test.txt", "foo one\nfoo two\nfoo three", "txt");
        doc.selection.anchor = doc.char_to_pos(8);
        doc.selection.head = doc.char_to_pos(15); // "foo two"
        let sel_opts = SearchOptions {
            query: "foo".into(),
            replace: "baz".into(),
            in_selection: true,
            ..Default::default()
        };
        let hits = find_all_in_document(&doc, &sel_opts).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);
        assert_eq!(hits[0].char_start, 8);
        let replaced = replace_all_in_document(&mut doc, &sel_opts).unwrap();
        assert_eq!(replaced, 1);
        assert_eq!(doc.text(), "foo one\nbaz two\nfoo three");
    }
}
