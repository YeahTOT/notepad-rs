//! Text transformation operations matching Notepad--:
//! - 6 blank character operations
//! - 8 case conversion modes
//! - 15 line operations (duplicate, deduplicate, split, join, move, remove empty, insert blank, reverse, 4 sorts)
//! - Column Editor value generator (text or decimal/hex/octal/binary sequences)

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Blank character transformation modes (Notepad-- Edit -> Blank CharOperate).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpaceTabMode {
    TabToSpace,
    SpaceToTabLeading,
    SpaceToTabAll,
}

/// Case conversion modes (Notepad-- Edit -> Convert Case to).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseMode {
    Uppercase,
    Lowercase,
    ProperCase,
    ProperCaseBlend,
    SentenceCase,
    SentenceCaseBlend,
    InvertCase,
    RandomCase,
}

/// Line sorting modes (Notepad-- Edit -> Line Operations).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortMode {
    LexAsc,
    LexAscIgnoreCase,
    LexDesc,
    LexDescIgnoreCase,
    ReverseOrder,
}

/// Number formatting radix for Column Editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColumnNumberFormat {
    #[default]
    Decimal,
    Hex,
    Octal,
    Binary,
}

/// Numeric sequence configuration for Column Block Editing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnNumberSpec {
    pub initial: i64,
    pub increment: i64,
    pub repetitions: usize,
    pub prefix: String,
    pub format: ColumnNumberFormat,
    pub uppercase: bool,
}

impl Default for ColumnNumberSpec {
    fn default() -> Self {
        Self {
            initial: 1,
            increment: 1,
            repetitions: 1,
            prefix: String::new(),
            format: ColumnNumberFormat::Decimal,
            uppercase: false,
        }
    }
}

/// Mode for Column Block Editing dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnInsertMode {
    Text(String),
    Number(ColumnNumberSpec),
}

/// Remove leading spaces and tabs on every line.
pub fn remove_leading_blank(text: &str) -> String {
    map_lines(text, |line| line.trim_start_matches([' ', '\t']).to_owned())
}

/// Remove trailing spaces and tabs on every line.
pub fn remove_trailing_blank(text: &str) -> String {
    map_lines(text, |line| line.trim_end_matches([' ', '\t']).to_owned())
}

/// Remove both leading and trailing spaces and tabs on every line.
pub fn remove_leading_and_trailing_blank(text: &str) -> String {
    map_lines(text, |line| line.trim_matches([' ', '\t']).to_owned())
}

/// Convert tabs to spaces or spaces to tabs.
pub fn convert_space_tab(text: &str, mode: SpaceTabMode, tab_width: usize) -> String {
    let width = tab_width.max(1);
    match mode {
        SpaceTabMode::TabToSpace => {
            let spaces = " ".repeat(width);
            text.replace('\t', &spaces)
        }
        SpaceTabMode::SpaceToTabLeading => map_lines(text, |line| {
            let mut leading_spaces = 0usize;
            let mut prefix_bytes = 0usize;
            for ch in line.chars() {
                match ch {
                    ' ' => {
                        leading_spaces += 1;
                        prefix_bytes += 1;
                    }
                    '\t' => {
                        leading_spaces += width - (leading_spaces % width);
                        prefix_bytes += 1;
                    }
                    _ => break,
                }
            }
            let tabs = leading_spaces / width;
            let rem = leading_spaces % width;
            let mut out = String::with_capacity(line.len());
            for _ in 0..tabs {
                out.push('\t');
            }
            for _ in 0..rem {
                out.push(' ');
            }
            out.push_str(&line[prefix_bytes..]);
            out
        }),
        SpaceTabMode::SpaceToTabAll => {
            let spaces = " ".repeat(width);
            text.replace(&spaces, "\t")
        }
    }
}

/// Convert case of the given text slice using one of the 8 Notepad-- modes.
pub fn convert_case(text: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Uppercase => text.to_uppercase(),
        CaseMode::Lowercase => text.to_lowercase(),
        CaseMode::ProperCase => proper_case(text, false),
        CaseMode::ProperCaseBlend => proper_case(text, true),
        CaseMode::SentenceCase => sentence_case(text, false),
        CaseMode::SentenceCaseBlend => sentence_case(text, true),
        CaseMode::InvertCase => text
            .chars()
            .flat_map(|ch| {
                if ch.is_uppercase() {
                    ch.to_lowercase().collect::<Vec<_>>()
                } else if ch.is_lowercase() {
                    ch.to_uppercase().collect::<Vec<_>>()
                } else {
                    vec![ch]
                }
            })
            .collect(),
        CaseMode::RandomCase => {
            let mut seed: u64 = 0x9E37_79B9_7F4A_7C15 ^ (text.len() as u64);
            let mut out = String::with_capacity(text.len());
            for ch in text.chars() {
                seed ^= (ch as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                if seed & 1 == 0 {
                    out.extend(ch.to_uppercase());
                } else {
                    out.extend(ch.to_lowercase());
                }
            }
            out
        }
    }
}

fn proper_case(text: &str, blend: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start_of_word = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if start_of_word {
                out.extend(ch.to_uppercase());
                start_of_word = false;
            } else if blend {
                out.push(ch);
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
            start_of_word = !ch.is_alphanumeric() && ch != '\'';
        }
    }
    out
}

fn sentence_case(text: &str, blend: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start_of_sentence = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if start_of_sentence {
                out.extend(ch.to_uppercase());
                start_of_sentence = false;
            } else if blend {
                out.push(ch);
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
            if matches!(ch, '.' | '!' | '?' | '\n') {
                start_of_sentence = true;
            }
        }
    }
    out
}

/// Remove empty lines (or lines containing only whitespace when `include_blank_only` is true).
pub fn remove_empty_lines(text: &str, include_blank_only: bool) -> String {
    let trailing_newline = text.ends_with('\n');
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| {
            if include_blank_only {
                !line.trim().is_empty()
            } else {
                !line.is_empty()
            }
        })
        .collect();
    let mut result = kept.join("\n");
    if trailing_newline && !result.is_empty() {
        result.push('\n');
    }
    result
}

/// Remove duplicate lines while preserving first-seen order.
pub fn remove_duplicate_lines(text: &str) -> String {
    let trailing_newline = text.ends_with('\n');
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for line in text.lines() {
        if seen.insert(line) {
            kept.push(line);
        }
    }
    let mut result = kept.join("\n");
    if trailing_newline && !result.is_empty() {
        result.push('\n');
    }
    result
}

/// Join multiple lines into a single line separated by single spaces.
pub fn join_lines(text: &str) -> String {
    let parts: Vec<&str> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    parts.join(" ")
}

/// Split long lines at word boundaries near `max_width` columns.
pub fn split_lines(text: &str, max_width: usize) -> String {
    let width = max_width.max(1);
    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        if line.chars().count() <= width {
            out_lines.push(line.to_owned());
            continue;
        }
        let mut current = String::new();
        let mut current_len = 0usize;
        for word in line.split_inclusive(' ') {
            let wlen = word.chars().count();
            if current_len > 0 && current_len + wlen > width {
                out_lines.push(current.trim_end().to_owned());
                current.clear();
                current_len = 0;
            }
            if wlen > width {
                for ch in word.chars() {
                    if current_len >= width {
                        out_lines.push(std::mem::take(&mut current));
                        current_len = 0;
                    }
                    current.push(ch);
                    current_len += 1;
                }
            } else {
                current.push_str(word);
                current_len += wlen;
            }
        }
        if !current.is_empty() {
            out_lines.push(current.trim_end().to_owned());
        }
    }
    out_lines.join("\n")
}

/// Sort or reverse lines.
pub fn sort_lines(text: &str, mode: SortMode) -> String {
    let trailing_newline = text.ends_with('\n');
    let mut lines: Vec<&str> = text.lines().collect();
    match mode {
        SortMode::LexAsc => lines.sort(),
        SortMode::LexDesc => lines.sort_by(|a, b| b.cmp(a)),
        SortMode::LexAscIgnoreCase => {
            lines.sort_by_key(|a| a.to_lowercase());
        }
        SortMode::LexDescIgnoreCase => {
            lines.sort_by_key(|b| std::cmp::Reverse(b.to_lowercase()));
        }
        SortMode::ReverseOrder => lines.reverse(),
    }
    let mut result = lines.join("\n");
    if trailing_newline && !result.is_empty() {
        result.push('\n');
    }
    result
}

/// Generate per-line column values for Notepad--'s Column Block Editor.
pub fn generate_column_values(mode: &ColumnInsertMode, line_count: usize) -> Vec<String> {
    match mode {
        ColumnInsertMode::Text(s) => vec![s.clone(); line_count],
        ColumnInsertMode::Number(spec) => {
            let reps = spec.repetitions.max(1);
            let mut values = Vec::with_capacity(line_count);
            for i in 0..line_count {
                let step = (i / reps) as i64;
                let value = spec
                    .initial
                    .saturating_add(step.saturating_mul(spec.increment));
                let formatted = format_number(value, spec.format, spec.uppercase);
                values.push(format!("{}{}", spec.prefix, formatted));
            }
            values
        }
    }
}

fn format_number(value: i64, fmt: ColumnNumberFormat, uppercase: bool) -> String {
    let neg = value < 0;
    let abs = value.unsigned_abs();
    let body = match fmt {
        ColumnNumberFormat::Decimal => format!("{abs}"),
        ColumnNumberFormat::Hex => {
            if uppercase {
                format!("{abs:X}")
            } else {
                format!("{abs:x}")
            }
        }
        ColumnNumberFormat::Octal => format!("{abs:o}"),
        ColumnNumberFormat::Binary => format!("{abs:b}"),
    };
    if neg {
        format!("-{body}")
    } else {
        body
    }
}

fn map_lines<F>(text: &str, f: F) -> String
where
    F: Fn(&str) -> String,
{
    let parts: Vec<String> = text.split('\n').map(f).collect();
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_operations() {
        assert_eq!(remove_leading_blank("  foo\n\tbar"), "foo\nbar");
        assert_eq!(remove_trailing_blank("foo  \nbar\t"), "foo\nbar");
        assert_eq!(
            remove_leading_and_trailing_blank("  foo \n\tbar\t"),
            "foo\nbar"
        );
        assert_eq!(
            convert_space_tab("\tfoo", SpaceTabMode::TabToSpace, 4),
            "    foo"
        );
        assert_eq!(
            convert_space_tab("    foo    bar", SpaceTabMode::SpaceToTabLeading, 4),
            "\tfoo    bar"
        );
        assert_eq!(
            convert_space_tab("    foo    bar", SpaceTabMode::SpaceToTabAll, 4),
            "\tfoo\tbar"
        );
    }

    #[test]
    fn case_conversions() {
        assert_eq!(
            convert_case("hello world", CaseMode::Uppercase),
            "HELLO WORLD"
        );
        assert_eq!(convert_case("HELLO", CaseMode::Lowercase), "hello");
        assert_eq!(
            convert_case("hello WORLD", CaseMode::ProperCase),
            "Hello World"
        );
        assert_eq!(
            convert_case("hello WORLD", CaseMode::ProperCaseBlend),
            "Hello WORLD"
        );
        assert_eq!(
            convert_case("hello. world! HOW are you?", CaseMode::SentenceCase),
            "Hello. World! How are you?"
        );
        assert_eq!(convert_case("AbCd", CaseMode::InvertCase), "aBcD");
    }

    #[test]
    fn line_operations() {
        assert_eq!(remove_empty_lines("a\n\n  \nb\n", false), "a\n  \nb\n");
        assert_eq!(remove_empty_lines("a\n\n  \nb\n", true), "a\nb\n");
        assert_eq!(remove_duplicate_lines("b\na\nb\nc\na"), "b\na\nc");
        assert_eq!(sort_lines("b\nA\nc", SortMode::LexAscIgnoreCase), "A\nb\nc");
        assert_eq!(sort_lines("1\n2\n3", SortMode::ReverseOrder), "3\n2\n1");
        assert_eq!(join_lines("hello\n  world\n!"), "hello world !");
    }

    #[test]
    fn column_number_generator() {
        let spec = ColumnNumberSpec {
            initial: 10,
            increment: 2,
            repetitions: 2,
            prefix: "0x".into(),
            format: ColumnNumberFormat::Hex,
            uppercase: true,
        };
        let vals = generate_column_values(&ColumnInsertMode::Number(spec), 5);
        assert_eq!(vals, vec!["0xA", "0xA", "0xC", "0xC", "0xE"]);
    }
}
