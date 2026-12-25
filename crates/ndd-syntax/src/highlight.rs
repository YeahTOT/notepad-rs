//! Fast incremental syntax highlighting (lazy `syntect`, stateful multi-line checkpoint cache,
//! and zero-allocation precomputed keyword tables for all 65+ languages & user-defined languages),
//! bracket matching, multi-level code folding, and theme-matched HTML export.

use crate::languages::{LanguageCatalog, UserLangMother};
use crate::themes::{RgbColor, Theme, ThemePalette};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// Semantic token category mapped onto the active `ThemePalette`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Normal,
    Keyword,
    TypeName,
    String,
    Number,
    Comment,
    Function,
    Operator,
    Attribute,
    Constant,
    Tag,
}

impl TokenKind {
    pub fn color(self, p: &ThemePalette) -> RgbColor {
        match self {
            Self::Normal => p.fg,
            Self::Keyword => p.keyword,
            Self::TypeName => p.type_name,
            Self::String => p.string,
            Self::Number => p.number,
            Self::Comment => p.comment,
            Self::Function => p.function,
            Self::Operator => p.operator,
            Self::Attribute => p.attribute,
            Self::Constant => p.constant,
            Self::Tag => p.tag,
        }
    }
}

/// Highlighted byte range within a single line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub kind: TokenKind,
}

/// Foldable line range `[start_line..=end_line]` at nesting `level` (1-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldRegion {
    pub start_line: usize,
    pub end_line: usize,
    pub level: usize,
}

/// Syntax highlighting facade holding a lazily initialized `syntect` bundle and fast fallback tokenizers.
pub struct SyntaxEngine {
    syntax_set: OnceLock<SyntaxSet>,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    /// Instant O(1) constructor: defers loading `SyntaxSet::load_defaults_newlines()` until first use.
    pub fn new() -> Self {
        Self {
            syntax_set: OnceLock::new(),
        }
    }

    pub fn syntax_set(&self) -> &SyntaxSet {
        self.syntax_set
            .get_or_init(SyntaxSet::load_defaults_newlines)
    }

    fn resolve_syntect_syntax(
        &self,
        lang_id: &str,
        catalog: &LanguageCatalog,
    ) -> Option<&SyntaxReference> {
        let spec = catalog.by_id(lang_id)?;
        let ext_tok = spec.syntect_token.as_deref()?;
        let ss = self.syntax_set();
        ss.find_syntax_by_extension(ext_tok)
            .or_else(|| ss.find_syntax_by_name(ext_tok))
    }

    /// Stateless single-line highlight (convenience API for tests and isolated lines).
    pub fn highlight_line(
        &self,
        line: &str,
        lang_id: &str,
        catalog: &LanguageCatalog,
    ) -> Vec<HighlightSpan> {
        let mut state = LineParseState::initial(self, lang_id, catalog);
        self.highlight_line_stateful(line, lang_id, catalog, &mut state)
    }

    /// Stateful line highlight advancing `state` across line boundaries (handles `/* ... */`,
    /// `"""..."""`, `<!-- ... -->`, and full syntect multi-line scopes).
    pub fn highlight_line_stateful(
        &self,
        line: &str,
        lang_id: &str,
        catalog: &LanguageCatalog,
        state: &mut LineParseState,
    ) -> Vec<HighlightSpan> {
        if lang_id == "txt" {
            return if line.is_empty() {
                Vec::new()
            } else {
                vec![HighlightSpan {
                    byte_start: 0,
                    byte_end: line.len(),
                    kind: TokenKind::Normal,
                }]
            };
        }

        // Syntect stateful path (fast & accurate for multi-line comments/strings/macros).
        if let LineParseState::Syntect(ref mut ps, ref mut stack) = state {
            if line.len() <= 2048 {
                if let Some(spans) = self.step_syntect_line(line, ps, stack) {
                    return spans;
                }
            }
        }

        if line.is_empty() {
            return Vec::new();
        }

        // User-defined language path.
        if let Some(user_lang) = catalog.user_lang_by_id(lang_id) {
            let kw_set: HashSet<&str> = user_lang.keywords.iter().map(String::as_str).collect();
            let lc = if user_lang.line_comment.is_empty() && user_lang.mother == UserLangMother::Cpp
            {
                "//"
            } else {
                user_lang.line_comment.as_str()
            };
            let bco = if user_lang.block_comment_open.is_empty()
                && user_lang.mother == UserLangMother::Cpp
            {
                "/*"
            } else {
                user_lang.block_comment_open.as_str()
            };
            let bcc = if user_lang.block_comment_close.is_empty()
                && user_lang.mother == UserLangMother::Cpp
            {
                "*/"
            } else {
                user_lang.block_comment_close.as_str()
            };
            return tokenize_generic_stateful(line, |w| kw_set.contains(w), lc, bco, bcc, state);
        }

        // Specialized fast tokenizers.
        match lang_id {
            "diff" => return tokenize_diff_line(line),
            "markdown" => return tokenize_markdown_line(line),
            "ini" | "toml" | "properties" => return tokenize_ini_toml_line(line),
            "json" => return tokenize_json_line(line),
            "xml" | "html" | "jsp" => return tokenize_markup_line_stateful(line, state),
            _ => {}
        }

        if let Some(spec) = catalog.by_id(lang_id) {
            let case_insensitive = matches!(
                lang_id,
                "sql" | "vb" | "vhdl" | "batch" | "fortran" | "fortran77" | "pascal" | "assembly"
            );
            return tokenize_generic_stateful(
                line,
                |w| {
                    if case_insensitive {
                        spec.keyword_set_lower.contains(&w.to_ascii_lowercase())
                    } else {
                        spec.keyword_set.contains(w)
                    }
                },
                &spec.line_comment,
                &spec.block_comment_open,
                &spec.block_comment_close,
                state,
            );
        }

        vec![HighlightSpan {
            byte_start: 0,
            byte_end: line.len(),
            kind: TokenKind::Normal,
        }]
    }

    fn step_syntect_line(
        &self,
        line: &str,
        state: &mut ParseState,
        stack: &mut ScopeStack,
    ) -> Option<Vec<HighlightSpan>> {
        let ss = self.syntax_set();
        // `load_defaults_newlines()` requires trailing '\n' to properly terminate line comments & states.
        let mut with_nl = String::with_capacity(line.len() + 1);
        with_nl.push_str(line);
        with_nl.push('\n');
        let ops = state.parse_line(&with_nl, ss).ok()?;
        let line_len = line.len();
        let mut spans = Vec::new();
        let mut prev = 0usize;

        for (offset, op) in ops {
            let clamped = offset.min(line_len);
            if clamped > prev {
                spans.push(HighlightSpan {
                    byte_start: prev,
                    byte_end: clamped,
                    kind: classify_scope(stack),
                });
                prev = clamped;
            }
            let _ = stack.apply(&op);
        }
        if prev < line_len {
            spans.push(HighlightSpan {
                byte_start: prev,
                byte_end: line_len,
                kind: classify_scope(stack),
            });
        }
        Some(merge_adjacent(spans))
    }
}

/// Cross-line parser state carried across consecutive lines and stored at checkpoints.
#[derive(Clone)]
pub enum LineParseState {
    Normal,
    InBlockComment,
    InTripleDoubleQuote,
    InTripleSingleQuote,
    Syntect(ParseState, ScopeStack),
}

impl LineParseState {
    pub fn initial(engine: &SyntaxEngine, lang_id: &str, catalog: &LanguageCatalog) -> Self {
        if matches!(
            lang_id,
            "txt"
                | "diff"
                | "markdown"
                | "ini"
                | "toml"
                | "properties"
                | "json"
                | "xml"
                | "html"
                | "jsp"
        ) || catalog.user_lang_by_id(lang_id).is_some()
        {
            return Self::Normal;
        }
        if let Some(syntax) = engine.resolve_syntect_syntax(lang_id, catalog) {
            return Self::Syntect(ParseState::new(syntax), ScopeStack::new());
        }
        Self::Normal
    }
}

/// Per-document incremental syntax cache with 64-line state checkpoints.
/// Editing line `L` invalidates ONLY checkpoints & cached spans at `>= L`, preserving all earlier lines.
#[derive(Default)]
pub struct DocumentSyntaxCache {
    lang_id: String,
    checkpoints: Vec<LineParseState>,
    line_spans: HashMap<usize, Vec<HighlightSpan>>,
}

impl DocumentSyntaxCache {
    pub const CHECKPOINT_STRIDE: usize = 64;
    const MAX_SYNC_CATCHUP_LINES: usize = 4096;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.checkpoints.clear();
        self.line_spans.clear();
    }

    /// Incrementally invalidate cached spans and parser checkpoints from `dirty_line` onward.
    pub fn invalidate_from_line(&mut self, dirty_line: usize) {
        if dirty_line == 0 {
            self.clear();
            return;
        }
        let keep_checkpoints = (dirty_line / Self::CHECKPOINT_STRIDE) + 1;
        if self.checkpoints.len() > keep_checkpoints {
            self.checkpoints.truncate(keep_checkpoints);
        }
        self.line_spans.retain(|&ln, _| ln < dirty_line);
    }

    /// Number of currently cached lines (useful for diagnostics & tests).
    pub fn cached_line_count(&self) -> usize {
        self.line_spans.len()
    }

    /// Retrieve or compute syntax highlight spans for `line_idx`, maintaining accurate multi-line state.
    pub fn get_or_highlight<F>(
        &mut self,
        line_idx: usize,
        get_line: F,
        lang_id: &str,
        engine: &SyntaxEngine,
        catalog: &LanguageCatalog,
    ) -> Vec<HighlightSpan>
    where
        F: Fn(usize) -> String,
    {
        if self.lang_id != lang_id {
            self.clear();
            self.lang_id = lang_id.to_owned();
        }
        if let Some(cached) = self.line_spans.get(&line_idx) {
            return cached.clone();
        }

        if self.checkpoints.is_empty() {
            self.checkpoints
                .push(LineParseState::initial(engine, lang_id, catalog));
        }

        let target_block = line_idx / Self::CHECKPOINT_STRIDE;
        let last_indexed_block = self.checkpoints.len() - 1;
        let gap_lines = target_block
            .saturating_sub(last_indexed_block)
            .saturating_mul(Self::CHECKPOINT_STRIDE);

        // If user jumped far down in a huge file, warm up a small local context window immediately
        // instead of blocking the UI frame across tens of thousands of unvisited lines.
        if gap_lines > Self::MAX_SYNC_CATCHUP_LINES {
            let mut state = LineParseState::initial(engine, lang_id, catalog);
            let win_start = line_idx.saturating_sub(32);
            let mut result = Vec::new();
            for ln in win_start..=line_idx {
                let text = get_line(ln);
                let spans = engine.highlight_line_stateful(&text, lang_id, catalog, &mut state);
                if ln == line_idx {
                    result = spans.clone();
                }
                self.line_spans.insert(ln, spans);
            }
            return result;
        }

        // Advance checkpoints up to `target_block`.
        if target_block > last_indexed_block {
            let mut state = self.checkpoints[last_indexed_block].clone();
            for blk in last_indexed_block..target_block {
                let start_ln = blk * Self::CHECKPOINT_STRIDE;
                let end_ln = start_ln + Self::CHECKPOINT_STRIDE;
                for ln in start_ln..end_ln {
                    let text = get_line(ln);
                    let _ = engine.highlight_line_stateful(&text, lang_id, catalog, &mut state);
                }
                self.checkpoints.push(state.clone());
            }
        }

        // Highlight from block start through `line_idx` (and cache every line in the block prefix).
        let block_start = target_block * Self::CHECKPOINT_STRIDE;
        let mut state = self.checkpoints[target_block].clone();
        let mut target_spans = Vec::new();
        for ln in block_start..=line_idx {
            let text = get_line(ln);
            let spans = engine.highlight_line_stateful(&text, lang_id, catalog, &mut state);
            if ln == line_idx {
                target_spans = spans.clone();
            }
            self.line_spans.insert(ln, spans);
        }
        target_spans
    }
}

fn classify_scope(stack: &ScopeStack) -> TokenKind {
    for scope in stack.scopes.iter().rev() {
        let s = scope.build_string();
        if s.starts_with("comment") {
            return TokenKind::Comment;
        }
        if s.starts_with("string") {
            return TokenKind::String;
        }
        if s.starts_with("constant.numeric") {
            return TokenKind::Number;
        }
        if s.starts_with("constant") {
            return TokenKind::Constant;
        }
        if s.starts_with("keyword") || s.starts_with("storage") {
            return TokenKind::Keyword;
        }
        if s.starts_with("entity.name.function") || s.starts_with("support.function") {
            return TokenKind::Function;
        }
        if s.starts_with("entity.name.tag") {
            return TokenKind::Tag;
        }
        if s.starts_with("entity.name.type")
            || s.starts_with("entity.name.class")
            || s.starts_with("entity.name.struct")
            || s.starts_with("support.type")
        {
            return TokenKind::TypeName;
        }
        if s.starts_with("meta.annotation")
            || s.starts_with("meta.preprocessor")
            || s.starts_with("entity.other.attribute")
        {
            return TokenKind::Attribute;
        }
        if s.starts_with("keyword.operator") {
            return TokenKind::Operator;
        }
    }
    TokenKind::Normal
}

fn merge_adjacent(spans: Vec<HighlightSpan>) -> Vec<HighlightSpan> {
    let mut out: Vec<HighlightSpan> = Vec::with_capacity(spans.len());
    for sp in spans {
        if sp.byte_start >= sp.byte_end {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if last.kind == sp.kind && last.byte_end == sp.byte_start {
                last.byte_end = sp.byte_end;
                continue;
            }
        }
        out.push(sp);
    }
    out
}

fn tokenize_diff_line(line: &str) -> Vec<HighlightSpan> {
    let kind = if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") {
        TokenKind::Keyword
    } else if line.starts_with("@@") {
        TokenKind::Attribute
    } else if line.starts_with('+') {
        TokenKind::String
    } else if line.starts_with('-') {
        TokenKind::Constant
    } else {
        TokenKind::Normal
    };
    vec![HighlightSpan {
        byte_start: 0,
        byte_end: line.len(),
        kind,
    }]
}

fn tokenize_markdown_line(line: &str) -> Vec<HighlightSpan> {
    let trimmed = line.trim_start();
    let kind = if trimmed.starts_with('#') {
        TokenKind::Keyword
    } else if trimmed.starts_with('>') {
        TokenKind::Comment
    } else if trimmed.starts_with("```") {
        TokenKind::Attribute
    } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
        TokenKind::Tag
    } else {
        TokenKind::Normal
    };
    vec![HighlightSpan {
        byte_start: 0,
        byte_end: line.len(),
        kind,
    }]
}

fn tokenize_ini_toml_line(line: &str) -> Vec<HighlightSpan> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') || trimmed.starts_with(';') {
        return vec![HighlightSpan {
            byte_start: 0,
            byte_end: line.len(),
            kind: TokenKind::Comment,
        }];
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return vec![HighlightSpan {
            byte_start: 0,
            byte_end: line.len(),
            kind: TokenKind::Keyword,
        }];
    }
    if let Some(eq) = line.find('=') {
        let mut spans = vec![
            HighlightSpan {
                byte_start: 0,
                byte_end: eq,
                kind: TokenKind::Attribute,
            },
            HighlightSpan {
                byte_start: eq,
                byte_end: eq + 1,
                kind: TokenKind::Operator,
            },
        ];
        if eq + 1 < line.len() {
            let rhs = &line[eq + 1..];
            let rhs_trim = rhs.trim();
            let rhs_kind = if rhs_trim.starts_with('"') || rhs_trim.starts_with('\'') {
                TokenKind::String
            } else if rhs_trim == "true" || rhs_trim == "false" {
                TokenKind::Constant
            } else if rhs_trim
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
                && !rhs_trim.is_empty()
            {
                TokenKind::Number
            } else {
                TokenKind::Normal
            };
            spans.push(HighlightSpan {
                byte_start: eq + 1,
                byte_end: line.len(),
                kind: rhs_kind,
            });
        }
        return spans;
    }
    vec![HighlightSpan {
        byte_start: 0,
        byte_end: line.len(),
        kind: TokenKind::Normal,
    }]
}

fn tokenize_json_line(line: &str) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            let mut esc = false;
            while i < bytes.len() {
                if esc {
                    esc = false;
                } else if bytes[i] == b'\\' {
                    esc = true;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            // Key if followed by optional whitespace and ':'
            let rest = line[i..].trim_start();
            let kind = if rest.starts_with(':') {
                TokenKind::Attribute
            } else {
                TokenKind::String
            };
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind,
            });
        } else if b.is_ascii_digit()
            || (b == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind: TokenKind::Number,
            });
        } else if line[i..].starts_with("true") || line[i..].starts_with("null") {
            spans.push(HighlightSpan {
                byte_start: i,
                byte_end: i + 4,
                kind: TokenKind::Constant,
            });
            i += 4;
        } else if line[i..].starts_with("false") {
            spans.push(HighlightSpan {
                byte_start: i,
                byte_end: i + 5,
                kind: TokenKind::Constant,
            });
            i += 5;
        } else {
            let start = i;
            let ch_len = line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            i += ch_len;
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind: TokenKind::Normal,
            });
        }
    }
    merge_adjacent(spans)
}

fn tokenize_markup_line_stateful(line: &str, state: &mut LineParseState) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < line.len() {
        if matches!(state, LineParseState::InBlockComment) {
            if let Some(p) = line[i..].find("-->") {
                let end = i + p + 3;
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::Comment,
                });
                *state = LineParseState::Normal;
                i = end;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::Comment,
                });
                break;
            }
        } else if line[i..].starts_with("<!--") {
            if let Some(p) = line[i + 4..].find("-->") {
                let end = i + 4 + p + 3;
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::Comment,
                });
                i = end;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::Comment,
                });
                *state = LineParseState::InBlockComment;
                break;
            }
        } else if line.as_bytes()[i] == b'<' {
            let end = line[i..].find('>').map(|p| i + p + 1).unwrap_or(line.len());
            spans.push(HighlightSpan {
                byte_start: i,
                byte_end: end,
                kind: TokenKind::Tag,
            });
            i = end;
        } else {
            let next_tag = line[i..].find('<').map(|p| i + p).unwrap_or(line.len());
            spans.push(HighlightSpan {
                byte_start: i,
                byte_end: next_tag,
                kind: TokenKind::Normal,
            });
            i = next_tag;
        }
    }
    merge_adjacent(spans)
}

fn tokenize_generic_stateful<F>(
    line: &str,
    is_keyword: F,
    line_comment: &str,
    block_open: &str,
    block_close: &str,
    state: &mut LineParseState,
) -> Vec<HighlightSpan>
where
    F: Fn(&str) -> bool,
{
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        // Continue multi-line block comment or triple-quoted string from previous line.
        if matches!(state, LineParseState::InBlockComment) && !block_close.is_empty() {
            if let Some(p) = line[i..].find(block_close) {
                let end = i + p + block_close.len();
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::Comment,
                });
                *state = LineParseState::Normal;
                i = end;
                continue;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::Comment,
                });
                break;
            }
        }
        if matches!(
            state,
            LineParseState::InTripleDoubleQuote | LineParseState::InTripleSingleQuote
        ) {
            let delim = if matches!(state, LineParseState::InTripleDoubleQuote) {
                "\"\"\""
            } else {
                "'''"
            };
            if let Some(p) = line[i..].find(delim) {
                let end = i + p + 3;
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::String,
                });
                *state = LineParseState::Normal;
                i = end;
                continue;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::String,
                });
                break;
            }
        }

        if !block_open.is_empty() && !block_close.is_empty() && line[i..].starts_with(block_open) {
            let after_open = i + block_open.len();
            if let Some(p) = line[after_open..].find(block_close) {
                let end = after_open + p + block_close.len();
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::Comment,
                });
                i = end;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::Comment,
                });
                *state = LineParseState::InBlockComment;
                break;
            }
            continue;
        }
        if !line_comment.is_empty() && line[i..].starts_with(line_comment) {
            spans.push(HighlightSpan {
                byte_start: i,
                byte_end: line.len(),
                kind: TokenKind::Comment,
            });
            break;
        }
        if line[i..].starts_with("\"\"\"") || line[i..].starts_with("'''") {
            let is_dbl = line[i..].starts_with("\"\"\"");
            let delim = if is_dbl { "\"\"\"" } else { "'''" };
            let after = i + 3;
            if let Some(p) = line[after..].find(delim) {
                let end = after + p + 3;
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: end,
                    kind: TokenKind::String,
                });
                i = end;
            } else {
                spans.push(HighlightSpan {
                    byte_start: i,
                    byte_end: line.len(),
                    kind: TokenKind::String,
                });
                *state = if is_dbl {
                    LineParseState::InTripleDoubleQuote
                } else {
                    LineParseState::InTripleSingleQuote
                };
                break;
            }
            continue;
        }
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            let mut esc = false;
            while i < bytes.len() {
                if esc {
                    esc = false;
                } else if bytes[i] == b'\\' {
                    esc = true;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind: TokenKind::String,
            });
        } else if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind: TokenKind::Number,
            });
        } else if b.is_ascii_alphabetic() || b == b'_' || b == b'@' || b == b'#' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_keyword(word) {
                TokenKind::Keyword
            } else if word.starts_with('#') || word.starts_with('@') {
                TokenKind::Attribute
            } else if line[i..].trim_start().starts_with('(') {
                TokenKind::Function
            } else if word
                .chars()
                .next()
                .map(|c| c.is_ascii_uppercase())
                .unwrap_or(false)
            {
                TokenKind::TypeName
            } else {
                TokenKind::Normal
            };
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind,
            });
        } else {
            let start = i;
            let ch_len = line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            i += ch_len;
            let kind = if matches!(
                b,
                b'+' | b'-' | b'*' | b'/' | b'=' | b'<' | b'>' | b'!' | b'&' | b'|' | b'^'
            ) {
                TokenKind::Operator
            } else {
                TokenKind::Normal
            };
            spans.push(HighlightSpan {
                byte_start: start,
                byte_end: i,
                kind,
            });
        }
    }
    merge_adjacent(spans)
}

/// Find the matching bracket char offset for a bracket at `char_idx` (or `char_idx - 1`).
pub fn find_matching_brace(text: &str, char_idx: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let check_pos = |idx: usize| -> Option<(char, char, bool)> {
        match *chars.get(idx)? {
            '(' => Some(('(', ')', true)),
            '[' => Some(('[', ']', true)),
            '{' => Some(('{', '}', true)),
            ')' => Some((')', '(', false)),
            ']' => Some((']', '[', false)),
            '}' => Some(('}', '{', false)),
            _ => None,
        }
    };

    let (origin, (open, close, forward)) = if let Some(pair) = check_pos(char_idx) {
        (char_idx, pair)
    } else if char_idx > 0 {
        (char_idx - 1, check_pos(char_idx - 1)?)
    } else {
        return None;
    };

    let mut depth = 0isize;
    if forward {
        for (i, &c) in chars.iter().enumerate().skip(origin) {
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((origin, i));
                }
            }
        }
    } else {
        for i in (0..=origin).rev() {
            let c = chars[i];
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((origin, i));
                }
            }
        }
    }
    None
}

/// Compute multi-level fold regions (brace-based, XML tag-based, or indentation-based for Python/YAML).
pub fn compute_fold_regions(lines: &[String], lang_id: &str) -> Vec<FoldRegion> {
    if matches!(lang_id, "python" | "yaml" | "nim") {
        return compute_indent_folds(lines);
    }
    if matches!(lang_id, "xml" | "html" | "jsp") {
        return compute_xml_folds(lines);
    }
    compute_brace_folds(lines)
}

fn compute_brace_folds(lines: &[String]) -> Vec<FoldRegion> {
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut regions = Vec::new();
    for (line_idx, line) in lines.iter().enumerate() {
        let mut opens = 0usize;
        let mut closes = 0usize;
        let mut in_str: Option<char> = None;
        let mut esc = false;
        for ch in line.chars() {
            if let Some(q) = in_str {
                if esc {
                    esc = false;
                } else if ch == '\\' {
                    esc = true;
                } else if ch == q {
                    in_str = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => in_str = Some(ch),
                '{' | '[' => opens += 1,
                '}' | ']' => {
                    if opens > 0 {
                        opens -= 1;
                    } else {
                        closes += 1;
                    }
                }
                _ => {}
            }
        }
        for _ in 0..opens {
            let level = stack.len() + 1;
            stack.push((line_idx, level));
        }
        for _ in 0..closes {
            if let Some((start_line, level)) = stack.pop() {
                if line_idx > start_line {
                    regions.push(FoldRegion {
                        start_line,
                        end_line: line_idx,
                        level,
                    });
                }
            }
        }
    }
    regions.sort_by_key(|r| (r.start_line, r.level));
    regions
}

fn compute_indent_folds(lines: &[String]) -> Vec<FoldRegion> {
    let mut regions = Vec::new();
    let indent_of = |s: &str| -> usize {
        s.chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum()
    };
    for i in 0..lines.len() {
        if lines[i].trim().is_empty() {
            continue;
        }
        let base = indent_of(&lines[i]);
        let mut end = i;
        for (j, next_line) in lines.iter().enumerate().skip(i + 1) {
            if next_line.trim().is_empty() {
                continue;
            }
            if indent_of(next_line) > base {
                end = j;
            } else {
                break;
            }
        }
        if end > i {
            regions.push(FoldRegion {
                start_line: i,
                end_line: end,
                level: (base / 4) + 1,
            });
        }
    }
    regions
}

fn compute_xml_folds(lines: &[String]) -> Vec<FoldRegion> {
    let mut stack: Vec<(String, usize, usize)> = Vec::new();
    let mut regions = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("</") {
            let tag = rest
                .split(|c: char| c == '>' || c.is_whitespace())
                .next()
                .unwrap_or("");
            if let Some(pos) = stack.iter().rposition(|(t, _, _)| t == tag) {
                let (_, start_line, level) = stack.remove(pos);
                if idx > start_line {
                    regions.push(FoldRegion {
                        start_line,
                        end_line: idx,
                        level,
                    });
                }
            }
        } else if trimmed.starts_with('<')
            && !trimmed.starts_with("<?")
            && !trimmed.starts_with("<!")
            && !trimmed.ends_with("/>")
        {
            let tag = trimmed[1..]
                .split(|c: char| c == '>' || c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            if !tag.is_empty() && !trimmed.contains(&format!("</{tag}>")) {
                let level = stack.len() + 1;
                stack.push((tag.to_owned(), idx, level));
            }
        }
    }
    regions.sort_by_key(|r| (r.start_line, r.level));
    regions
}

/// Export a syntax-highlighted document to a self-contained printable HTML5 document.
pub fn render_document_html(
    title: &str,
    lines: &[String],
    lang_id: &str,
    engine: &SyntaxEngine,
    catalog: &LanguageCatalog,
    theme: &Theme,
) -> String {
    let p = &theme.palette;
    let hex_c = |c: RgbColor| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let esc_html = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut out = String::with_capacity(lines.len() * 64 + 1024);
    out.push_str(
        "<!DOCTYPE html>\n<html lang=\"zh-CN\">\n<head>\n<meta charset=\"UTF-8\">\n<title>",
    );
    out.push_str(&esc_html(title));
    out.push_str("</title>\n<style>\n");
    out.push_str(&format!(
        "body {{ margin: 0; padding: 16px; background: {}; color: {}; font-family: 'JetBrains Mono', 'Fira Code', 'Noto Sans Mono CJK SC', monospace; font-size: 13px; line-height: 1.5; }}\n",
        hex_c(p.bg),
        hex_c(p.fg)
    ));
    out.push_str(&format!(
        "h1 {{ font-size: 15px; margin: 0 0 12px 0; color: {}; font-family: sans-serif; }}\n",
        hex_c(p.accent)
    ));
    out.push_str("table { border-collapse: collapse; width: 100%; }\n");
    out.push_str(&format!(
        "td.ln {{ user-select: none; text-align: right; padding: 0 12px 0 4px; color: {}; border-right: 1px solid {}; width: 1%; white-space: nowrap; }}\n",
        hex_c(p.gutter_fg),
        hex_c(p.border)
    ));
    out.push_str("td.code { padding-left: 12px; white-space: pre-wrap; word-break: break-all; }\n");
    out.push_str("@media print { body { background: #ffffff !important; color: #111111 !important; padding: 0; } }\n");
    out.push_str("</style>\n</head>\n<body>\n<h1>");
    out.push_str(&esc_html(title));
    out.push_str("</h1>\n<table>\n");

    let mut state = LineParseState::initial(engine, lang_id, catalog);
    for (idx, line) in lines.iter().enumerate() {
        let spans = engine.highlight_line_stateful(line, lang_id, catalog, &mut state);
        out.push_str(&format!(
            "<tr><td class=\"ln\">{}</td><td class=\"code\">",
            idx + 1
        ));
        if spans.is_empty() {
            out.push_str(&esc_html(line));
        } else {
            for sp in spans {
                let s = sp.byte_start.min(line.len());
                let e = sp.byte_end.min(line.len());
                if s < e && line.is_char_boundary(s) && line.is_char_boundary(e) {
                    let seg = &line[s..e];
                    if sp.kind == TokenKind::Normal {
                        out.push_str(&esc_html(seg));
                    } else {
                        out.push_str(&format!(
                            "<span style=\"color:{}\">{}</span>",
                            hex_c(sp.kind.color(p)),
                            esc_html(seg)
                        ));
                    }
                }
            }
        }
        out.push_str("</td></tr>\n");
    }

    out.push_str("</table>\n</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::ThemeId;

    #[test]
    fn highlight_rust_and_json_lines() {
        let eng = SyntaxEngine::new();
        let cat = LanguageCatalog::new();
        let rust_spans = eng.highlight_line("fn main() { let x = 42; }", "rust", &cat);
        assert!(rust_spans.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(rust_spans.iter().any(|s| s.kind == TokenKind::Number));

        let json_spans = eng.highlight_line(r#"  "name": "ndd", "ok": true"#, "json", &cat);
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::Attribute));
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::String));
        assert!(json_spans.iter().any(|s| s.kind == TokenKind::Constant));
    }

    #[test]
    fn multiline_comment_state_and_incremental_invalidation() {
        let eng = SyntaxEngine::new();
        let cat = LanguageCatalog::new();
        let lines: Vec<String> = vec![
            "let a = 1;".into(),
            "/* start comment".into(),
            "   still inside block comment".into(),
            "   end comment */".into(),
            "let b = 2;".into(),
        ];
        let mut cache = DocumentSyntaxCache::new();
        let mid_spans = cache.get_or_highlight(2, |i| lines[i].clone(), "rust", &eng, &cat);
        assert!(
            mid_spans.iter().all(|s| s.kind == TokenKind::Comment),
            "expected middle line of /* ... */ to remain Comment, got {:?}",
            mid_spans
        );
        let after_spans = cache.get_or_highlight(4, |i| lines[i].clone(), "rust", &eng, &cat);
        assert!(after_spans.iter().any(|s| s.kind == TokenKind::Keyword));

        // Incremental invalidation at line 3 keeps lines 0, 1, 2 cached!
        cache.invalidate_from_line(3);
        assert_eq!(cache.cached_line_count(), 3);

        // HTML export produces valid themed output
        let html = render_document_html(
            "demo.rs",
            &lines,
            "rust",
            &eng,
            &cat,
            &Theme::builtin(ThemeId::Monokai),
        );
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("still inside block comment"));
    }

    #[test]
    fn brace_matching_and_folding() {
        assert_eq!(find_matching_brace("fn a(x) { [1, 2] }", 8), Some((8, 17)));
        assert_eq!(find_matching_brace("fn a(x) { [1, 2] }", 17), Some((17, 8)));

        let lines = vec![
            "fn outer() {".into(),
            "    if true {".into(),
            "        println!();".into(),
            "    }".into(),
            "}".into(),
        ];
        let folds = compute_fold_regions(&lines, "rust");
        assert_eq!(folds.len(), 2);
        assert_eq!(folds[0].start_line, 0);
        assert_eq!(folds[0].end_line, 4);
        assert_eq!(folds[0].level, 1);
        assert_eq!(folds[1].start_line, 1);
        assert_eq!(folds[1].end_line, 3);
        assert_eq!(folds[1].level, 2);
    }
}
