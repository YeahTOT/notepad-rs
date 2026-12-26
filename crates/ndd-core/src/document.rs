//! Rope-backed high-performance text document with full Undo/Redo, selections,
//! column block mode, bookmarks, 5-color mark styles, folding, line operations,
//! commenting, macro replay, and safe encoding-aware I/O.

use crate::encoding::{
    apply_line_ending, decode_bytes, detect_encoding, detect_line_ending, encode_str,
    normalize_to_lf, LineEnding, TextEncoding,
};
use crate::macro_rec::MacroAction;
use crate::transforms::{
    convert_case, convert_space_tab, generate_column_values, join_lines, remove_duplicate_lines,
    remove_empty_lines, remove_leading_and_trailing_blank, remove_leading_blank,
    remove_trailing_blank, sort_lines, split_lines, CaseMode, ColumnInsertMode, SortMode,
    SpaceTabMode,
};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// 0-based (line, char column) cursor position.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

impl Position {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Primary text selection from `anchor` to `head` (caret).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: Position,
    pub head: Position,
}

impl Selection {
    pub const fn caret(pos: Position) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }

    pub fn ordered(self) -> (Position, Position) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
}

/// Rectangular column selection for Column Block Mode (Alt+Drag / Alt+X).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnSelection {
    pub anchor_line: usize,
    pub anchor_col: usize,
    pub head_line: usize,
    pub head_col: usize,
}

impl ColumnSelection {
    pub fn line_range(self) -> (usize, usize) {
        if self.anchor_line <= self.head_line {
            (self.anchor_line, self.head_line)
        } else {
            (self.head_line, self.anchor_line)
        }
    }

    pub fn col_range(self) -> (usize, usize) {
        if self.anchor_col <= self.head_col {
            (self.anchor_col, self.head_col)
        } else {
            (self.head_col, self.anchor_col)
        }
    }
}

/// Five user mark highlight styles plus find-mark style (matching Notepad-- Mark Color).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MarkStyle {
    Style1,
    Style2,
    Style3,
    Style4,
    Style5,
    FindMark,
}

impl MarkStyle {
    pub const USER_STYLES: &'static [MarkStyle] = &[
        MarkStyle::Style1,
        MarkStyle::Style2,
        MarkStyle::Style3,
        MarkStyle::Style4,
        MarkStyle::Style5,
    ];
}

/// Per-line modification history indicator (like Notepad-- v3 change history bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineChangeState {
    #[default]
    Clean,
    Modified,
    Saved,
}

/// Result of checking whether a file-backed document was changed externally on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalFileChange {
    None,
    ModifiedOnDisk,
    DeletedOnDisk,
}

/// Fine-grained edit delta emitted by `Document` for incremental syntax & highlight caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditEvent {
    pub start_char: usize,
    pub old_end_char: usize,
    pub new_len_chars: usize,
    pub start_line: usize,
    pub lines_changed: bool,
}

/// Shift sorted/unsorted `(char_start, char_end)` highlight ranges after replacing `[start..old_end)`
/// with `new_len` characters. Ranges overlapping the edited span are dropped cleanly.
pub fn adjust_char_ranges_for_edit(
    ranges: &mut Vec<(usize, usize)>,
    start: usize,
    old_end: usize,
    new_len: usize,
) {
    if ranges.is_empty() {
        return;
    }
    let old_len = old_end.saturating_sub(start);
    let delta: isize = new_len as isize - old_len as isize;
    let mut write = 0usize;
    for read in 0..ranges.len() {
        let (rs, re) = ranges[read];
        if re <= start {
            ranges[write] = (rs, re);
            write += 1;
        } else if rs >= old_end {
            let ns = (rs as isize + delta).max(0) as usize;
            let ne = (re as isize + delta).max(ns as isize) as usize;
            ranges[write] = (ns, ne);
            write += 1;
        }
        // Overlapping ranges are dropped.
    }
    ranges.truncate(write);
}

#[derive(Debug, Clone)]
struct EditStep {
    char_start: usize,
    deleted: String,
    inserted: String,
    before_sel: Selection,
    after_sel: Selection,
    group_id: u64,
}

/// Minimal disk state for checking a document on a worker without cloning its contents.
#[derive(Debug, PartialEq, Eq)]
pub struct FileChangeCheck {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

impl FileChangeCheck {
    /// A delayed result is obsolete after Save As, a reload, or an acknowledged change.
    pub fn still_applies(&self, doc: &Document) -> bool {
        doc.path.as_ref() == Some(&self.path)
            && doc.last_disk_size == self.size
            && doc.last_disk_mtime == self.modified
    }

    pub fn check(&self) -> ExternalFileChange {
        match fs::metadata(&self.path) {
            Ok(meta) => {
                let modified = meta
                    .modified()
                    .ok()
                    .zip(self.modified)
                    .is_some_and(|(a, b)| a != b);
                if meta.len() != self.size || modified {
                    ExternalFileChange::ModifiedOnDisk
                } else {
                    ExternalFileChange::None
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => ExternalFileChange::DeletedOnDisk,
            Err(_) => ExternalFileChange::None,
        }
    }
}

/// Atomic rope-backed text document.
#[derive(Debug, Clone)]
pub struct Document {
    rope: Rope,
    pub path: Option<PathBuf>,
    pub title: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub language_id: String,
    pub modified: bool,
    pub read_only: bool,
    pub tail_mode: bool,
    pub last_disk_size: u64,
    pub last_disk_mtime: Option<SystemTime>,
    pub selection: Selection,
    pub extra_cursors: Vec<Selection>,
    pub column_mode: bool,
    pub column_selection: Option<ColumnSelection>,
    pub bookmarks: BTreeSet<usize>,
    pub marks: HashMap<MarkStyle, Vec<(usize, usize)>>,
    pub folded_lines: BTreeSet<usize>,
    pub line_changes: Vec<LineChangeState>,
    undo_stack: Vec<EditStep>,
    redo_stack: Vec<EditStep>,
    next_group_id: u64,
    active_group_id: Option<u64>,
    saved_undo_depth: usize,
    revision: u64,
    pending_edit_events: Vec<EditEvent>,
}

impl Document {
    /// Create a brand-new empty document.
    pub fn new_untitled(title: impl Into<String>, language_id: impl Into<String>) -> Self {
        Self {
            rope: Rope::new(),
            path: None,
            title: title.into(),
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::platform_default(),
            language_id: language_id.into(),
            modified: false,
            read_only: false,
            tail_mode: false,
            last_disk_size: 0,
            last_disk_mtime: None,
            selection: Selection::default(),
            extra_cursors: Vec::new(),
            column_mode: false,
            column_selection: None,
            bookmarks: BTreeSet::new(),
            marks: HashMap::new(),
            folded_lines: BTreeSet::new(),
            line_changes: vec![LineChangeState::Clean],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            next_group_id: 1,
            active_group_id: None,
            saved_undo_depth: 0,
            revision: 0,
            pending_edit_events: Vec::new(),
        }
    }

    /// Create a document from in-memory text.
    pub fn from_text(title: impl Into<String>, text: &str, language_id: impl Into<String>) -> Self {
        let eol = detect_line_ending(text);
        let normalized = normalize_to_lf(text);
        let rope = Rope::from_str(&normalized);
        let line_count = rope.len_lines().max(1);
        let mut doc = Self::new_untitled(title, language_id);
        doc.rope = rope;
        doc.line_ending = eol;
        doc.line_changes = vec![LineChangeState::Clean; line_count];
        doc
    }

    /// Load a file from disk with automatic or forced encoding detection.
    pub fn open_file(
        path: impl AsRef<Path>,
        forced_encoding: Option<TextEncoding>,
        language_id: impl Into<String>,
    ) -> io::Result<(Self, bool /* is_likely_binary */)> {
        let path = path.as_ref().to_path_buf();
        let meta = fs::metadata(&path)?;
        let bytes = fs::read(&path)?;
        let detected = detect_encoding(&bytes);
        let encoding = forced_encoding.unwrap_or(detected.encoding);
        let decoded = decode_bytes(&bytes, encoding);
        let eol = detect_line_ending(&decoded);
        let normalized = normalize_to_lf(&decoded);
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let mut doc = Self::from_text(title, &normalized, language_id);
        doc.path = Some(path);
        doc.encoding = encoding;
        doc.line_ending = eol;
        doc.last_disk_size = meta.len();
        doc.last_disk_mtime = meta.modified().ok();
        Ok((doc, detected.is_likely_binary))
    }

    /// Reload from disk using a specific encoding (Notepad-- Encoding -> Encode in ...).
    pub fn reload_with_encoding(&mut self, encoding: TextEncoding) -> io::Result<()> {
        let Some(path) = self.path.clone() else {
            self.encoding = encoding;
            return Ok(());
        };
        let bytes = fs::read(&path)?;
        let meta = fs::metadata(&path)?;
        let decoded = decode_bytes(&bytes, encoding);
        let eol = detect_line_ending(&decoded);
        let normalized = normalize_to_lf(&decoded);
        self.rope = Rope::from_str(&normalized);
        self.encoding = encoding;
        self.line_ending = eol;
        self.modified = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.saved_undo_depth = 0;
        self.bookmarks.clear();
        self.marks.clear();
        self.folded_lines.clear();
        self.line_changes = vec![LineChangeState::Clean; self.line_count()];
        self.selection = Selection::default();
        self.extra_cursors.clear();
        self.last_disk_size = meta.len();
        self.last_disk_mtime = meta.modified().ok();
        self.revision = self.revision.wrapping_add(1);
        self.pending_edit_events.push(EditEvent {
            start_char: 0,
            old_end_char: usize::MAX,
            new_len_chars: self.rope.len_chars(),
            start_line: 0,
            lines_changed: true,
        });
        Ok(())
    }

    pub fn file_change_check(&self) -> Option<FileChangeCheck> {
        Some(FileChangeCheck {
            path: self.path.clone()?,
            size: self.last_disk_size,
            modified: self.last_disk_mtime,
        })
    }

    /// Check whether the backing file on disk has been modified or deleted externally.
    pub fn check_external_change(&self) -> ExternalFileChange {
        self.file_change_check()
            .map_or(ExternalFileChange::None, |check| check.check())
    }

    /// Record the current disk metadata as acknowledged so external-change prompts don't repeat.
    pub fn acknowledge_external_change(&mut self) {
        if let Some(ref path) = self.path {
            if let Ok(meta) = fs::metadata(path) {
                self.last_disk_size = meta.len();
                self.last_disk_mtime = meta.modified().ok();
            }
        }
    }

    /// Drain recorded edit deltas for incremental syntax / highlight / fold cache maintenance.
    pub fn drain_edit_events(&mut self) -> Vec<EditEvent> {
        std::mem::take(&mut self.pending_edit_events)
    }

    /// Append newly grown bytes for `tail -f` live file monitoring.
    pub fn append_tail_from_disk(&mut self) -> io::Result<bool> {
        let Some(path) = self.path.clone() else {
            return Ok(false);
        };
        let meta = fs::metadata(&path)?;
        let new_size = meta.len();
        if new_size == self.last_disk_size {
            return Ok(false);
        }
        if new_size < self.last_disk_size {
            // File was truncated/rotated; reload cleanly.
            self.reload_with_encoding(self.encoding)?;
            return Ok(true);
        }
        use std::io::{Read, Seek, SeekFrom};
        let mut f = fs::File::open(&path)?;
        f.seek(SeekFrom::Start(self.last_disk_size))?;
        let mut buf = Vec::with_capacity((new_size - self.last_disk_size) as usize);
        f.read_to_end(&mut buf)?;
        let appended = normalize_to_lf(&decode_bytes(&buf, self.encoding));
        if !appended.is_empty() {
            let end_idx = self.rope.len_chars();
            self.rope.insert(end_idx, &appended);
            self.sync_line_changes_len();
            self.last_disk_size = new_size;
            self.last_disk_mtime = meta.modified().ok();
            self.revision = self.revision.wrapping_add(1);
            let last_line = self.line_count().saturating_sub(1);
            let last_col = self.line_len_chars(last_line);
            self.selection = Selection::caret(Position::new(last_line, last_col));
            return Ok(true);
        }
        Ok(false)
    }

    /// Save document to its current path or a new path.
    pub fn save_to(&mut self, target: impl AsRef<Path>) -> io::Result<()> {
        let target = target.as_ref().to_path_buf();
        let lf_text = self.rope.to_string();
        let output_text = apply_line_ending(&lf_text, self.line_ending);
        let bytes = encode_str(&output_text, self.encoding);
        fs::write(&target, &bytes)?;
        let meta = fs::metadata(&target)?;
        self.path = Some(target.clone());
        if let Some(name) = target.file_name() {
            self.title = name.to_string_lossy().into_owned();
        }
        self.modified = false;
        self.saved_undo_depth = self.undo_stack.len();
        self.last_disk_size = meta.len();
        self.last_disk_mtime = meta.modified().ok();
        for state in &mut self.line_changes {
            if *state == LineChangeState::Modified {
                *state = LineChangeState::Saved;
            }
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    /// Monotonically increasing revision counter for UI/syntax caches.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    /// Get line content without trailing `\n`.
    pub fn line_text(&self, line: usize) -> String {
        if line >= self.rope.len_lines() {
            return String::new();
        }
        let s = self.rope.line(line).to_string();
        s.strip_suffix('\n').unwrap_or(&s).to_owned()
    }

    /// Character count of a line excluding trailing `\n`.
    pub fn line_len_chars(&self, line: usize) -> usize {
        if line >= self.rope.len_lines() {
            return 0;
        }
        let slice = self.rope.line(line);
        let len = slice.len_chars();
        if len > 0 && slice.char(len - 1) == '\n' {
            len - 1
        } else {
            len
        }
    }

    pub fn clamp_pos(&self, pos: Position) -> Position {
        let max_line = self.line_count().saturating_sub(1);
        let line = pos.line.min(max_line);
        let col = pos.col.min(self.line_len_chars(line));
        Position::new(line, col)
    }

    pub fn pos_to_char(&self, pos: Position) -> usize {
        let clamped = self.clamp_pos(pos);
        if clamped.line >= self.rope.len_lines() {
            return self.rope.len_chars();
        }
        self.rope.line_to_char(clamped.line) + clamped.col
    }

    pub fn char_to_pos(&self, char_idx: usize) -> Position {
        let idx = char_idx.min(self.rope.len_chars());
        let line = self.rope.char_to_line(idx);
        let line_start = self.rope.line_to_char(line);
        Position::new(line, idx - line_start)
    }

    pub fn set_cursor(&mut self, pos: Position, extend_selection: bool) {
        let clamped = self.clamp_pos(pos);
        if extend_selection {
            self.selection.head = clamped;
        } else {
            self.selection = Selection::caret(clamped);
            self.column_selection = None;
            self.extra_cursors.clear();
        }
    }

    /// Add or toggle a secondary cursor at `pos` (for `Ctrl+Click` multi-cursor editing).
    pub fn toggle_cursor(&mut self, pos: Position) {
        let clamped = self.clamp_pos(pos);
        if self.selection.head == clamped && !self.extra_cursors.is_empty() {
            // Promote last extra cursor to primary if user Ctrl-clicks the primary caret.
            self.selection = self.extra_cursors.pop().unwrap();
            return;
        }
        if let Some(idx) = self.extra_cursors.iter().position(|s| s.head == clamped) {
            self.extra_cursors.remove(idx);
        } else if self.selection.head != clamped {
            self.extra_cursors.push(Selection::caret(clamped));
        }
        self.column_selection = None;
    }

    pub fn add_cursor(&mut self, pos: Position) {
        let clamped = self.clamp_pos(pos);
        if self.selection.head != clamped && !self.extra_cursors.iter().any(|s| s.head == clamped) {
            self.extra_cursors.push(Selection::caret(clamped));
        }
        self.column_selection = None;
    }

    pub fn clear_extra_cursors(&mut self) {
        self.extra_cursors.clear();
    }

    pub fn has_extra_cursors(&self) -> bool {
        !self.extra_cursors.is_empty()
    }

    /// Zero-copy previous-word boundary directly on the Rope (no full-document String allocation).
    pub fn prev_word_char(&self, cur_char: usize) -> usize {
        let mut i = cur_char.min(self.rope.len_chars());
        let mut iter = self.rope.chars_at(i);
        while i > 0 {
            match iter.prev() {
                Some(c) if !c.is_alphanumeric() && c != '_' => i -= 1,
                _ => break,
            }
        }
        let mut iter2 = self.rope.chars_at(i);
        while i > 0 {
            match iter2.prev() {
                Some(c) if c.is_alphanumeric() || c == '_' => i -= 1,
                _ => break,
            }
        }
        i
    }

    /// Zero-copy next-word boundary directly on the Rope (no full-document String allocation).
    pub fn next_word_char(&self, cur_char: usize) -> usize {
        let len = self.rope.len_chars();
        let mut i = cur_char.min(len);
        let mut iter = self.rope.chars_at(i);
        while i < len {
            match iter.next() {
                Some(c) if c.is_alphanumeric() || c == '_' => i += 1,
                _ => break,
            }
        }
        let mut iter2 = self.rope.chars_at(i);
        while i < len {
            match iter2.next() {
                Some(c) if !c.is_alphanumeric() && c != '_' => i += 1,
                _ => break,
            }
        }
        i
    }

    /// Zero-copy bounded bracket matcher operating directly on `Rope` without copying the document.
    pub fn find_matching_brace_near_caret(&self) -> Option<(usize, usize)> {
        let len = self.rope.len_chars();
        if len == 0 {
            return None;
        }
        let caret = self.pos_to_char(self.selection.head);
        let classify = |c: char| -> Option<(char, char, bool)> {
            match c {
                '(' => Some(('(', ')', true)),
                '[' => Some(('[', ']', true)),
                '{' => Some(('{', '}', true)),
                ')' => Some((')', '(', false)),
                ']' => Some((']', '[', false)),
                '}' => Some(('}', '{', false)),
                _ => None,
            }
        };

        let (origin, (open, close, forward)) = if caret < len {
            if let Some(pair) = classify(self.rope.char(caret)) {
                (caret, pair)
            } else if caret > 0 {
                (caret - 1, classify(self.rope.char(caret - 1))?)
            } else {
                return None;
            }
        } else if caret > 0 {
            (caret - 1, classify(self.rope.char(caret - 1))?)
        } else {
            return None;
        };

        const MAX_SCAN_CHARS: usize = 65_536;
        let mut depth = 0isize;
        if forward {
            for (step, c) in self.rope.chars_at(origin).take(MAX_SCAN_CHARS).enumerate() {
                if c == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some((origin, origin + step));
                    }
                }
            }
        } else {
            let mut iter = self.rope.chars_at(origin + 1);
            for step in 0..MAX_SCAN_CHARS.min(origin + 1) {
                let Some(c) = iter.prev() else {
                    break;
                };
                if c == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some((origin, origin - step));
                    }
                }
            }
        }
        None
    }

    /// Find occurrences of `word` ONLY within lines `[start_line..end_line_excl)` (zero full-doc copy).
    pub fn find_word_occurrences_in_line_range(
        &self,
        word: &str,
        start_line: usize,
        end_line_excl: usize,
        max_hits: usize,
    ) -> Vec<(usize, usize)> {
        if word.is_empty() || max_hits == 0 {
            return Vec::new();
        }
        let total = self.rope.len_lines();
        let l0 = start_line.min(total);
        let l1 = end_line_excl.min(total);
        let wchars = word.chars().count();
        let mut out = Vec::new();
        for line_idx in l0..l1 {
            let line_char_start = self.rope.line_to_char(line_idx);
            let line_str = self.line_text(line_idx);
            let mut from = 0usize;
            while let Some(rel) = line_str[from..].find(word) {
                let bpos = from + rel;
                let col_chars = line_str[..bpos].chars().count();
                let cpos = line_char_start + col_chars;
                out.push((cpos, cpos + wchars));
                from = bpos + word.len();
                if out.len() >= max_hits {
                    return out;
                }
            }
        }
        out
    }

    /// Identifier prefix immediately before the caret on the current line (for autocomplete popup).
    pub fn word_prefix_before_cursor(&self) -> Option<(usize, String)> {
        if !self.selection.is_empty() || self.column_selection.is_some() {
            return None;
        }
        let line = self.line_text(self.selection.head.line);
        let chars: Vec<char> = line.chars().collect();
        let col = self.selection.head.col.min(chars.len());
        if col == 0 {
            return None;
        }
        let is_ident = |c: char| c.is_alphanumeric() || c == '_';
        let mut start = col;
        while start > 0 && is_ident(chars[start - 1]) {
            start -= 1;
        }
        if col - start < 2 {
            return None;
        }
        let prefix: String = chars[start..col].iter().collect();
        if prefix.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
        Some((start, prefix))
    }

    /// Collect ranked autocomplete suggestions matching `prefix` from language keywords & local Rope window.
    pub fn autocomplete_candidates(
        &self,
        prefix: &str,
        extra_keywords: &[String],
        max_results: usize,
    ) -> Vec<String> {
        if prefix.len() < 2 || max_results == 0 {
            return Vec::new();
        }
        let lower_prefix = prefix.to_ascii_lowercase();
        let mut exact_prefix: BTreeSet<String> = BTreeSet::new();
        let mut ci_prefix: BTreeSet<String> = BTreeSet::new();

        for kw in extra_keywords {
            if kw.len() > prefix.len() {
                if kw.starts_with(prefix) {
                    exact_prefix.insert(kw.clone());
                } else if kw.to_ascii_lowercase().starts_with(&lower_prefix) {
                    ci_prefix.insert(kw.clone());
                }
            }
        }

        // Scan bounded window (up to 128K chars around caret) directly on Rope chunks.
        let caret = self.pos_to_char(self.selection.head);
        let win_start = caret.saturating_sub(65_536);
        let win_end = (caret + 65_536).min(self.rope.len_chars());
        let mut word_buf = String::with_capacity(32);
        let mut flush_word = |buf: &mut String| {
            if buf.len() > prefix.len() && buf.len() <= 64 && buf.as_str() != prefix {
                if buf.starts_with(prefix) {
                    exact_prefix.insert(buf.clone());
                } else if buf.to_ascii_lowercase().starts_with(&lower_prefix) {
                    ci_prefix.insert(buf.clone());
                }
            }
            buf.clear();
        };

        for chunk in self.rope.slice(win_start..win_end).chunks() {
            for ch in chunk.chars() {
                if ch.is_alphanumeric() || ch == '_' {
                    if word_buf.len() < 65 {
                        word_buf.push(ch);
                    }
                } else if !word_buf.is_empty() {
                    flush_word(&mut word_buf);
                }
            }
        }
        if !word_buf.is_empty() {
            flush_word(&mut word_buf);
        }

        let mut results: Vec<String> = exact_prefix.into_iter().take(max_results).collect();
        if results.len() < max_results {
            for cand in ci_prefix {
                if !results.contains(&cand) {
                    results.push(cand);
                    if results.len() >= max_results {
                        break;
                    }
                }
            }
        }
        results
    }

    pub fn select_all(&mut self) {
        let last_line = self.line_count().saturating_sub(1);
        let last_col = self.line_len_chars(last_line);
        self.selection = Selection {
            anchor: Position::new(0, 0),
            head: Position::new(last_line, last_col),
        };
        self.column_selection = None;
    }

    pub fn selected_text(&self) -> String {
        if let Some(col_sel) = self.column_selection {
            let (l0, l1) = col_sel.line_range();
            let (c0, c1) = col_sel.col_range();
            let mut lines = Vec::new();
            for l in l0..=l1.min(self.line_count().saturating_sub(1)) {
                let text = self.line_text(l);
                let slice: String = text.chars().skip(c0).take(c1.saturating_sub(c0)).collect();
                lines.push(slice);
            }
            return lines.join("\n");
        }
        if self.selection.is_empty() {
            return String::new();
        }
        let (a, b) = self.selection.ordered();
        let start = self.pos_to_char(a);
        let end = self.pos_to_char(b);
        self.rope.slice(start..end).to_string()
    }

    /// Return the identifier/word under the caret, if any (for smart word highlight & F3/F8).
    pub fn word_at_cursor(&self) -> Option<String> {
        let line = self.line_text(self.selection.head.line);
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() {
            return None;
        }
        let col = self.selection.head.col.min(chars.len());
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let pivot = if col < chars.len() && is_word(chars[col]) {
            col
        } else if col > 0 && is_word(chars[col - 1]) {
            col - 1
        } else {
            return None;
        };
        let mut start = pivot;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        let mut end = pivot + 1;
        while end < chars.len() && is_word(chars[end]) {
            end += 1;
        }
        Some(chars[start..end].iter().collect())
    }

    /// Begin a grouped undo transaction so multiple edits undo together.
    pub fn begin_undo_group(&mut self) {
        if self.active_group_id.is_none() {
            let id = self.next_group_id;
            self.next_group_id += 1;
            self.active_group_id = Some(id);
        }
    }

    pub fn end_undo_group(&mut self) {
        self.active_group_id = None;
    }

    /// Core primitive edit: replaces char range `[start..end)` with `inserted` and records undo.
    pub fn replace_char_range(&mut self, start: usize, end: usize, inserted: &str) -> bool {
        if self.read_only {
            return false;
        }
        let len = self.rope.len_chars();
        let start = start.min(len);
        let end = end.min(len).max(start);
        let clean_insert = normalize_to_lf(inserted);
        let deleted = self.rope.slice(start..end).to_string();
        if deleted == clean_insert {
            return false;
        }

        let before_sel = self.selection;
        let group_id = self.active_group_id.unwrap_or_else(|| {
            let id = self.next_group_id;
            self.next_group_id += 1;
            id
        });

        let start_line = self.rope.char_to_line(start);
        let removed_newlines = deleted.matches('\n').count();
        let added_newlines = clean_insert.matches('\n').count();
        let inserted_chars = clean_insert.chars().count();

        if start < end {
            self.rope.remove(start..end);
        }
        if !clean_insert.is_empty() {
            self.rope.insert(start, &clean_insert);
        }

        let new_caret = self.char_to_pos(start + inserted_chars);
        self.selection = Selection::caret(new_caret);
        let after_sel = self.selection;

        self.undo_stack.push(EditStep {
            char_start: start,
            deleted,
            inserted: clean_insert,
            before_sel,
            after_sel,
            group_id,
        });
        self.redo_stack.clear();
        self.modified = self.undo_stack.len() != self.saved_undo_depth;

        self.update_line_changes(start_line, removed_newlines, added_newlines);
        self.adjust_bookmarks(start_line, removed_newlines, added_newlines);
        for ranges in self.marks.values_mut() {
            adjust_char_ranges_for_edit(ranges, start, end, inserted_chars);
        }
        self.pending_edit_events.push(EditEvent {
            start_char: start,
            old_end_char: end,
            new_len_chars: inserted_chars,
            start_line,
            lines_changed: removed_newlines != 0 || added_newlines != 0,
        });
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Insert text at current caret / replacing selection, across multiple cursors,
    /// or live-typing/pasting across an active rectangular column block selection.
    pub fn insert_text(&mut self, text: &str) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(col_sel) = self.column_selection {
            return self.column_live_insert(text, col_sel);
        }
        if !self.extra_cursors.is_empty() {
            return self.apply_multi_cursor_edit(|doc, sel| {
                let (a, b) = sel.ordered();
                let s = doc.pos_to_char(a);
                let e = doc.pos_to_char(b);
                (s, e, text.to_owned())
            });
        }
        let (a, b) = self.selection.ordered();
        let start = self.pos_to_char(a);
        let end = self.pos_to_char(b);
        self.replace_char_range(start, end, text)
    }

    /// Insert a single typed character with optional bracket/quote auto-closing & skip-over.
    pub fn insert_char_auto_pair(&mut self, ch: char, auto_close: bool) -> bool {
        if self.read_only {
            return false;
        }
        if !auto_close || self.column_selection.is_some() || !self.extra_cursors.is_empty() {
            let mut buf = [0u8; 4];
            return self.insert_text(ch.encode_utf8(&mut buf));
        }

        let closing_for = |c: char| -> Option<char> {
            match c {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '"' => Some('"'),
                '\'' => Some('\''),
                _ => None,
            }
        };

        // Wrap non-empty selection when typing an opening bracket or quote.
        if !self.selection.is_empty() {
            if let Some(close) = closing_for(ch) {
                let (a, b) = self.selection.ordered();
                let start = self.pos_to_char(a);
                let end = self.pos_to_char(b);
                let selected = self.rope.slice(start..end).to_string();
                let wrapped = format!("{ch}{selected}{close}");
                let ok = self.replace_char_range(start, end, &wrapped);
                if ok {
                    let inner_start = self.char_to_pos(start + 1);
                    let inner_end = self.char_to_pos(start + 1 + selected.chars().count());
                    self.selection = Selection {
                        anchor: inner_start,
                        head: inner_end,
                    };
                }
                return ok;
            }
            let mut buf = [0u8; 4];
            return self.insert_text(ch.encode_utf8(&mut buf));
        }

        let idx = self.pos_to_char(self.selection.head);
        let next_ch = (idx < self.rope.len_chars()).then(|| self.rope.char(idx));
        let prev_ch = (idx > 0).then(|| self.rope.char(idx - 1));

        // Skip over matching closing delimiter if already immediately ahead of caret.
        if matches!(ch, ')' | ']' | '}' | '"' | '\'') && next_ch == Some(ch) {
            self.selection = Selection::caret(self.char_to_pos(idx + 1));
            return true;
        }

        if let Some(close) = closing_for(ch) {
            // Avoid pairing quotes inside identifiers (e.g. `don't` or Rust lifetimes `'a`).
            let suppress_quote = matches!(ch, '"' | '\'')
                && (prev_ch.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    || next_ch.is_some_and(|c| c.is_alphanumeric() || c == '_'));
            if !suppress_quote {
                let pair = format!("{ch}{close}");
                let ok = self.replace_char_range(idx, idx, &pair);
                if ok {
                    self.selection = Selection::caret(self.char_to_pos(idx + 1));
                }
                return ok;
            }
        }

        let mut buf = [0u8; 4];
        self.insert_text(ch.encode_utf8(&mut buf))
    }

    /// Smart backspace: deletes matching empty bracket/quote pair when `auto_close` is enabled.
    pub fn backspace_smart(&mut self, auto_close: bool) -> bool {
        if self.read_only {
            return false;
        }
        if auto_close
            && self.selection.is_empty()
            && self.column_selection.is_none()
            && self.extra_cursors.is_empty()
        {
            let idx = self.pos_to_char(self.selection.head);
            if idx > 0 && idx < self.rope.len_chars() {
                let pair = (self.rope.char(idx - 1), self.rope.char(idx));
                if matches!(
                    pair,
                    ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\'', '\'')
                ) {
                    return self.replace_char_range(idx - 1, idx + 1, "");
                }
            }
        }
        self.backspace()
    }

    /// Backspace at caret, across all extra cursors, or across rectangular column selection.
    pub fn backspace(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(col_sel) = self.column_selection {
            return self.column_backspace(col_sel);
        }
        if !self.extra_cursors.is_empty() {
            return self.apply_multi_cursor_edit(|doc, sel| {
                if !sel.is_empty() {
                    let (a, b) = sel.ordered();
                    (doc.pos_to_char(a), doc.pos_to_char(b), String::new())
                } else {
                    let idx = doc.pos_to_char(sel.head);
                    (idx.saturating_sub(1), idx, String::new())
                }
            });
        }
        if !self.selection.is_empty() {
            let (a, b) = self.selection.ordered();
            let start = self.pos_to_char(a);
            let end = self.pos_to_char(b);
            return self.replace_char_range(start, end, "");
        }
        let idx = self.pos_to_char(self.selection.head);
        if idx == 0 {
            return false;
        }
        self.replace_char_range(idx - 1, idx, "")
    }

    /// Delete character after caret, across all extra cursors, or across column selection.
    pub fn delete_forward(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        if let Some(col_sel) = self.column_selection {
            return self.column_delete_forward(col_sel);
        }
        if !self.extra_cursors.is_empty() {
            return self.apply_multi_cursor_edit(|doc, sel| {
                if !sel.is_empty() {
                    let (a, b) = sel.ordered();
                    (doc.pos_to_char(a), doc.pos_to_char(b), String::new())
                } else {
                    let idx = doc.pos_to_char(sel.head);
                    let end = (idx + 1).min(doc.len_chars());
                    (idx, end, String::new())
                }
            });
        }
        if !self.selection.is_empty() {
            let (a, b) = self.selection.ordered();
            let start = self.pos_to_char(a);
            let end = self.pos_to_char(b);
            return self.replace_char_range(start, end, "");
        }
        let idx = self.pos_to_char(self.selection.head);
        if idx >= self.rope.len_chars() {
            return false;
        }
        self.replace_char_range(idx, idx + 1, "")
    }

    fn apply_multi_cursor_edit<F>(&mut self, mut make_edit: F) -> bool
    where
        F: FnMut(&Self, Selection) -> (usize, usize, String),
    {
        if self.read_only {
            return false;
        }
        let mut all_sels: Vec<(bool, Selection)> = Vec::with_capacity(1 + self.extra_cursors.len());
        all_sels.push((true, self.selection));
        for &s in &self.extra_cursors {
            all_sels.push((false, s));
        }

        let mut ops: Vec<(bool, usize, usize, String)> = all_sels
            .into_iter()
            .map(|(is_primary, sel)| {
                let (s, e, ins) = make_edit(self, sel);
                (is_primary, s, e, ins)
            })
            .collect();
        // Sort descending by start offset so earlier offsets remain valid during batch edits.
        ops.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)));

        // Apply grouped undo edits and compute final caret char offsets accounting for cumulative shifts.
        self.begin_undo_group();
        let mut changed_any = false;
        let mut results: Vec<(bool, usize)> = Vec::with_capacity(ops.len());
        // Track edits applied so far (at higher offsets) - since we go highest->lowest,
        // each lower edit shifts every previously recorded higher offset!
        for (is_primary, s, e, ins) in ops {
            let ins_len = ins.chars().count();
            let old_len = e.saturating_sub(s);
            let delta = ins_len as isize - old_len as isize;
            if s != e || !ins.is_empty() {
                changed_any |= self.replace_char_range(s, e, &ins);
                for (_, prev_off) in &mut results {
                    *prev_off = (*prev_off as isize + delta).max(0) as usize;
                }
            }
            results.push((is_primary, s + ins_len));
        }
        self.end_undo_group();

        self.extra_cursors.clear();
        for (is_primary, char_off) in results {
            let pos = self.char_to_pos(char_off);
            if is_primary {
                self.selection = Selection::caret(pos);
            } else {
                self.extra_cursors.push(Selection::caret(pos));
            }
        }
        changed_any
    }

    /// Live typing or multi-line paste across an active rectangular column selection.
    fn column_live_insert(&mut self, text: &str, col_sel: ColumnSelection) -> bool {
        if self.read_only {
            return false;
        }
        let clean = normalize_to_lf(text);
        let paste_lines: Vec<&str> = clean.split('\n').collect();
        let (l0, l1_raw) = col_sel.line_range();
        let l1 = l1_raw.min(self.line_count().saturating_sub(1));
        let (c0, c1) = col_sel.col_range();

        self.begin_undo_group();
        let mut any = false;
        // Apply bottom-up so char indices of upper lines never shift!
        for line_idx in (l0..=l1).rev() {
            let row_offset = line_idx - l0;
            let insert_piece = if paste_lines.len() > 1 {
                paste_lines.get(row_offset).copied().unwrap_or("")
            } else {
                paste_lines[0]
            };
            let line_len = self.line_len_chars(line_idx);
            let line_start = self.rope.line_to_char(line_idx);
            let pad = c0.saturating_sub(line_len);
            let start_char = line_start + c0.min(line_len);
            let end_char = line_start + c1.min(line_len);
            let payload = if pad > 0 {
                format!("{}{}", " ".repeat(pad), insert_piece)
            } else {
                insert_piece.to_owned()
            };
            any |= self.replace_char_range(start_char, end_char, &payload);
        }
        self.end_undo_group();

        let advance = paste_lines.first().map(|s| s.chars().count()).unwrap_or(0);
        let new_col = c0 + advance;
        self.column_selection = Some(ColumnSelection {
            anchor_line: l0,
            anchor_col: new_col,
            head_line: l1,
            head_col: new_col,
        });
        self.selection = Selection::caret(self.clamp_pos(Position::new(l0, new_col)));
        any
    }

    fn column_backspace(&mut self, col_sel: ColumnSelection) -> bool {
        if self.read_only {
            return false;
        }
        let (l0, l1_raw) = col_sel.line_range();
        let l1 = l1_raw.min(self.line_count().saturating_sub(1));
        let (c0, c1) = col_sel.col_range();
        let (del_start_col, del_end_col, next_col) = if c1 > c0 {
            (c0, c1, c0)
        } else if c0 > 0 {
            (c0 - 1, c0, c0 - 1)
        } else {
            return false;
        };

        self.begin_undo_group();
        let mut any = false;
        for line_idx in (l0..=l1).rev() {
            let line_len = self.line_len_chars(line_idx);
            if del_start_col < line_len {
                let line_start = self.rope.line_to_char(line_idx);
                let s = line_start + del_start_col;
                let e = line_start + del_end_col.min(line_len);
                any |= self.replace_char_range(s, e, "");
            }
        }
        self.end_undo_group();

        self.column_selection = Some(ColumnSelection {
            anchor_line: l0,
            anchor_col: next_col,
            head_line: l1,
            head_col: next_col,
        });
        self.selection = Selection::caret(self.clamp_pos(Position::new(l0, next_col)));
        any
    }

    fn column_delete_forward(&mut self, col_sel: ColumnSelection) -> bool {
        if self.read_only {
            return false;
        }
        let (l0, l1_raw) = col_sel.line_range();
        let l1 = l1_raw.min(self.line_count().saturating_sub(1));
        let (c0, c1) = col_sel.col_range();
        let (del_start_col, del_end_col) = if c1 > c0 { (c0, c1) } else { (c0, c0 + 1) };

        self.begin_undo_group();
        let mut any = false;
        for line_idx in (l0..=l1).rev() {
            let line_len = self.line_len_chars(line_idx);
            if del_start_col < line_len {
                let line_start = self.rope.line_to_char(line_idx);
                let s = line_start + del_start_col;
                let e = line_start + del_end_col.min(line_len);
                any |= self.replace_char_range(s, e, "");
            }
        }
        self.end_undo_group();

        self.column_selection = Some(ColumnSelection {
            anchor_line: l0,
            anchor_col: c0,
            head_line: l1,
            head_col: c0,
        });
        self.selection = Selection::caret(self.clamp_pos(Position::new(l0, c0)));
        any
    }

    /// Insert newline with optional auto-indentation matching current line's leading whitespace.
    pub fn insert_newline(&mut self, auto_indent: bool) -> bool {
        if !auto_indent {
            return self.insert_text("\n");
        }
        let line = self.line_text(self.selection.head.line);
        let indent: String = line
            .chars()
            .take(self.selection.head.col)
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let mut s = String::with_capacity(1 + indent.len());
        s.push('\n');
        s.push_str(&indent);
        self.insert_text(&s)
    }

    /// Undo the latest edit or edit group.
    pub fn undo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(first) = self.undo_stack.pop() else {
            return false;
        };
        let target_group = first.group_id;
        self.apply_undo_step(first);
        while let Some(next) = self.undo_stack.last() {
            if next.group_id == target_group {
                let step = self.undo_stack.pop().unwrap();
                self.apply_undo_step(step);
            } else {
                break;
            }
        }
        self.modified = self.undo_stack.len() != self.saved_undo_depth;
        self.sync_line_changes_len();
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn apply_undo_step(&mut self, step: EditStep) {
        let start_line = self
            .rope
            .char_to_line(step.char_start.min(self.rope.len_chars()));
        let ins_chars = step.inserted.chars().count();
        let del_chars = step.deleted.chars().count();
        let end = (step.char_start + ins_chars).min(self.rope.len_chars());
        let lines_changed = step.inserted.contains('\n') || step.deleted.contains('\n');
        if step.char_start < end {
            self.rope.remove(step.char_start..end);
        }
        if !step.deleted.is_empty() {
            self.rope.insert(step.char_start, &step.deleted);
        }
        for ranges in self.marks.values_mut() {
            adjust_char_ranges_for_edit(ranges, step.char_start, end, del_chars);
        }
        self.pending_edit_events.push(EditEvent {
            start_char: step.char_start,
            old_end_char: end,
            new_len_chars: del_chars,
            start_line,
            lines_changed,
        });
        self.selection = step.before_sel;
        self.redo_stack.push(step);
    }

    /// Redo the latest undone edit or edit group.
    pub fn redo(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let Some(first) = self.redo_stack.pop() else {
            return false;
        };
        let target_group = first.group_id;
        self.apply_redo_step(first);
        while let Some(next) = self.redo_stack.last() {
            if next.group_id == target_group {
                let step = self.redo_stack.pop().unwrap();
                self.apply_redo_step(step);
            } else {
                break;
            }
        }
        self.modified = self.undo_stack.len() != self.saved_undo_depth;
        self.sync_line_changes_len();
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn apply_redo_step(&mut self, step: EditStep) {
        let start_line = self
            .rope
            .char_to_line(step.char_start.min(self.rope.len_chars()));
        let del_chars = step.deleted.chars().count();
        let ins_chars = step.inserted.chars().count();
        let end = (step.char_start + del_chars).min(self.rope.len_chars());
        let lines_changed = step.inserted.contains('\n') || step.deleted.contains('\n');
        if step.char_start < end {
            self.rope.remove(step.char_start..end);
        }
        if !step.inserted.is_empty() {
            self.rope.insert(step.char_start, &step.inserted);
        }
        for ranges in self.marks.values_mut() {
            adjust_char_ranges_for_edit(ranges, step.char_start, end, ins_chars);
        }
        self.pending_edit_events.push(EditEvent {
            start_char: step.char_start,
            old_end_char: end,
            new_len_chars: ins_chars,
            start_line,
            lines_changed,
        });
        self.selection = step.after_sel;
        self.undo_stack.push(step);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Replace full document text as a single undoable operation.
    pub fn set_full_text(&mut self, new_text: &str) -> bool {
        let end = self.rope.len_chars();
        self.replace_char_range(0, end, new_text)
    }

    /// Apply a transform function to the current selection, or the entire document if nothing is selected.
    pub fn transform_selection_or_all<F>(&mut self, f: F) -> bool
    where
        F: FnOnce(&str) -> String,
    {
        if self.read_only {
            return false;
        }
        if self.selection.is_empty() {
            let cur = self.text();
            let next = f(&cur);
            self.set_full_text(&next)
        } else {
            let (a, b) = self.selection.ordered();
            let start = self.pos_to_char(a);
            let end = self.pos_to_char(b);
            let slice = self.rope.slice(start..end).to_string();
            let next = f(&slice);
            let ok = self.replace_char_range(start, end, &next);
            if ok {
                let end_pos = self.char_to_pos(start + next.chars().count());
                self.selection = Selection {
                    anchor: a,
                    head: end_pos,
                };
            }
            ok
        }
    }

    // ---- Blank character & case transforms ----

    pub fn remove_leading_blank(&mut self) -> bool {
        self.transform_selection_or_all(remove_leading_blank)
    }

    pub fn remove_trailing_blank(&mut self) -> bool {
        self.transform_selection_or_all(remove_trailing_blank)
    }

    pub fn remove_leading_and_trailing_blank(&mut self) -> bool {
        self.transform_selection_or_all(remove_leading_and_trailing_blank)
    }

    pub fn convert_space_tab(&mut self, mode: SpaceTabMode, tab_width: usize) -> bool {
        self.transform_selection_or_all(|s| convert_space_tab(s, mode, tab_width))
    }

    pub fn convert_case(&mut self, mode: CaseMode) -> bool {
        self.transform_selection_or_all(|s| convert_case(s, mode))
    }

    // ---- Line operations (all 15 Notepad-- Line Operations) ----

    pub fn duplicate_current_line(&mut self) -> bool {
        let line = self.selection.head.line;
        let text = self.line_text(line);
        let line_end_char = self.pos_to_char(Position::new(line, self.line_len_chars(line)));
        let insert = format!("\n{text}");
        let ok = self.replace_char_range(line_end_char, line_end_char, &insert);
        if ok {
            self.selection = Selection::caret(Position::new(line + 1, self.selection.head.col));
        }
        ok
    }

    pub fn delete_current_line(&mut self) -> bool {
        let line = self.selection.head.line;
        if line >= self.rope.len_lines() {
            return false;
        }
        let start = self.rope.line_to_char(line);
        let end = if line + 1 < self.rope.len_lines() {
            self.rope.line_to_char(line + 1)
        } else {
            self.rope.len_chars()
        };
        let actual_start = if end == self.rope.len_chars() && start > 0 {
            start - 1
        } else {
            start
        };
        self.replace_char_range(actual_start, end, "")
    }

    pub fn remove_duplicate_lines(&mut self) -> bool {
        self.transform_selection_or_all(remove_duplicate_lines)
    }

    pub fn remove_empty_lines(&mut self, include_blank_only: bool) -> bool {
        self.transform_selection_or_all(|s| remove_empty_lines(s, include_blank_only))
    }

    pub fn join_lines(&mut self) -> bool {
        self.transform_selection_or_all(join_lines)
    }

    pub fn split_lines(&mut self, max_width: usize) -> bool {
        self.transform_selection_or_all(|s| split_lines(s, max_width))
    }

    pub fn sort_lines(&mut self, mode: SortMode) -> bool {
        self.transform_selection_or_all(|s| sort_lines(s, mode))
    }

    pub fn insert_blank_line_above(&mut self) -> bool {
        let line = self.selection.head.line;
        let start = self
            .rope
            .line_to_char(line.min(self.rope.len_lines().saturating_sub(1)));
        let ok = self.replace_char_range(start, start, "\n");
        if ok {
            self.selection = Selection::caret(Position::new(line, 0));
        }
        ok
    }

    pub fn insert_blank_line_below(&mut self) -> bool {
        let line = self.selection.head.line;
        let end = self.pos_to_char(Position::new(line, self.line_len_chars(line)));
        let ok = self.replace_char_range(end, end, "\n");
        if ok {
            self.selection = Selection::caret(Position::new(line + 1, 0));
        }
        ok
    }

    pub fn move_current_line_up(&mut self) -> bool {
        let (a, b) = self.selection.ordered();
        if a.line == 0 {
            return false;
        }
        let mut lines: Vec<String> = (0..self.line_count()).map(|i| self.line_text(i)).collect();
        let top = a.line - 1;
        let moved = lines.remove(top);
        lines.insert(b.line, moved);
        let new_text = lines.join("\n");
        if self.set_full_text(&new_text) {
            self.selection = Selection {
                anchor: Position::new(a.line - 1, a.col),
                head: Position::new(b.line - 1, b.col),
            };
            true
        } else {
            false
        }
    }

    pub fn move_current_line_down(&mut self) -> bool {
        let (a, b) = self.selection.ordered();
        let total = self.line_count();
        if b.line + 1 >= total {
            return false;
        }
        let mut lines: Vec<String> = (0..total).map(|i| self.line_text(i)).collect();
        let below = lines.remove(b.line + 1);
        lines.insert(a.line, below);
        let new_text = lines.join("\n");
        if self.set_full_text(&new_text) {
            self.selection = Selection {
                anchor: Position::new(a.line + 1, a.col),
                head: Position::new(b.line + 1, b.col),
            };
            true
        } else {
            false
        }
    }

    // ---- Column Block Editing ----

    /// Apply Column Block Editor insertion (text or numeric sequence) over lines `[l0..=l1]` at column `c0..c1`.
    pub fn column_apply_insert(
        &mut self,
        mode: &ColumnInsertMode,
        col_sel: ColumnSelection,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let (l0, l1_raw) = col_sel.line_range();
        let l1 = l1_raw.min(self.line_count().saturating_sub(1));
        let (c0, c1) = col_sel.col_range();
        let count = l1.saturating_sub(l0) + 1;
        let values = generate_column_values(mode, count);

        let mut lines: Vec<String> = (0..self.line_count()).map(|i| self.line_text(i)).collect();
        for (offset, line_idx) in (l0..=l1).enumerate() {
            let line = &lines[line_idx];
            let mut chars: Vec<char> = line.chars().collect();
            while chars.len() < c0 {
                chars.push(' ');
            }
            let end_col = c1.min(chars.len());
            let mut updated: String = chars[..c0].iter().collect();
            updated.push_str(&values[offset]);
            updated.extend(chars[end_col..].iter());
            lines[line_idx] = updated;
        }
        let new_text = lines.join("\n");
        let ok = self.set_full_text(&new_text);
        if ok {
            self.column_selection = None;
            let insert_len = values.first().map(|s| s.chars().count()).unwrap_or(0);
            self.selection = Selection::caret(Position::new(l0, c0 + insert_len));
        }
        ok
    }

    /// Apply column insertion from current cursor line down to the end of file (or active column selection).
    pub fn column_edit_from_cursor(&mut self, mode: &ColumnInsertMode) -> bool {
        let sel = self.column_selection.unwrap_or_else(|| {
            if !self.selection.is_empty() {
                let (a, b) = self.selection.ordered();
                ColumnSelection {
                    anchor_line: a.line,
                    anchor_col: a.col,
                    head_line: b.line,
                    head_col: a.col,
                }
            } else {
                ColumnSelection {
                    anchor_line: self.selection.head.line,
                    anchor_col: self.selection.head.col,
                    head_line: self.line_count().saturating_sub(1),
                    head_col: self.selection.head.col,
                }
            }
        });
        self.column_apply_insert(mode, sel)
    }

    // ---- Commenting (Ctrl+Q, Ctrl+K, Ctrl+Shift+K) ----

    pub fn toggle_line_comment(&mut self, comment_prefix: &str) -> bool {
        if comment_prefix.is_empty() || self.read_only {
            return false;
        }
        let (a, b) = self.selection.ordered();
        let mut lines: Vec<String> = (0..self.line_count()).map(|i| self.line_text(i)).collect();
        let l0 = a.line.min(lines.len().saturating_sub(1));
        let l1 = b.line.min(lines.len().saturating_sub(1));
        let all_commented = (l0..=l1)
            .filter(|&i| !lines[i].trim().is_empty())
            .all(|i| lines[i].trim_start().starts_with(comment_prefix));
        for line in &mut lines[l0..=l1] {
            if all_commented {
                if let Some(pos) = line.find(comment_prefix) {
                    let after = pos + comment_prefix.len();
                    let extra_space = usize::from(line.as_bytes().get(after) == Some(&b' '));
                    line.replace_range(pos..after + extra_space, "");
                }
            } else if !line.trim().is_empty() {
                let indent_bytes = line.len() - line.trim_start().len();
                line.insert_str(indent_bytes, &format!("{comment_prefix} "));
            }
        }
        self.set_full_text(&lines.join("\n"))
    }

    pub fn add_block_comment(&mut self, open: &str, close: &str) -> bool {
        if open.is_empty() || close.is_empty() || self.read_only {
            return false;
        }
        let (a, b) = self.selection.ordered();
        let start = self.pos_to_char(a);
        let end = self.pos_to_char(b);
        let inner = self.rope.slice(start..end).to_string();
        let wrapped = format!("{open}{inner}{close}");
        self.replace_char_range(start, end, &wrapped)
    }

    pub fn remove_block_comment(&mut self, open: &str, close: &str) -> bool {
        if open.is_empty() || close.is_empty() || self.read_only {
            return false;
        }
        let (a, b) = self.selection.ordered();
        let start = self.pos_to_char(a);
        let end = self.pos_to_char(b);
        let inner = self.rope.slice(start..end).to_string();
        let trimmed = inner.trim();
        if let Some(rest) = trimmed
            .strip_prefix(open)
            .and_then(|s| s.strip_suffix(close))
        {
            return self.replace_char_range(start, end, rest);
        }
        false
    }

    // ---- Bookmarks (all 10 Notepad-- Bookmark operations) ----

    pub fn toggle_bookmark(&mut self, line: usize) {
        let line = line.min(self.line_count().saturating_sub(1));
        if !self.bookmarks.remove(&line) {
            self.bookmarks.insert(line);
        }
    }

    pub fn next_bookmark(&self, from_line: usize) -> Option<usize> {
        self.bookmarks
            .range((from_line + 1)..)
            .next()
            .copied()
            .or_else(|| self.bookmarks.iter().next().copied())
    }

    pub fn prev_bookmark(&self, from_line: usize) -> Option<usize> {
        self.bookmarks
            .range(..from_line)
            .next_back()
            .copied()
            .or_else(|| self.bookmarks.iter().next_back().copied())
    }

    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }

    pub fn copy_bookmarked_lines(&self) -> String {
        self.bookmarks
            .iter()
            .filter(|&&l| l < self.line_count())
            .map(|&l| self.line_text(l))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn cut_bookmarked_lines(&mut self) -> String {
        let copied = self.copy_bookmarked_lines();
        self.delete_bookmarked_lines();
        copied
    }

    pub fn paste_to_bookmarked_lines(&mut self, clipboard: &str) -> bool {
        if self.bookmarks.is_empty() || self.read_only {
            return false;
        }
        let replacement_lines: Vec<&str> = clipboard.lines().collect();
        let mut lines: Vec<String> = (0..self.line_count()).map(|i| self.line_text(i)).collect();
        for (idx, &bm_line) in self.bookmarks.iter().enumerate() {
            if bm_line < lines.len() {
                let val = replacement_lines
                    .get(idx)
                    .or_else(|| replacement_lines.last())
                    .copied()
                    .unwrap_or("");
                lines[bm_line] = val.to_owned();
            }
        }
        self.set_full_text(&lines.join("\n"))
    }

    pub fn delete_bookmarked_lines(&mut self) -> bool {
        if self.bookmarks.is_empty() || self.read_only {
            return false;
        }
        let kept: Vec<String> = (0..self.line_count())
            .filter(|i| !self.bookmarks.contains(i))
            .map(|i| self.line_text(i))
            .collect();
        self.bookmarks.clear();
        self.set_full_text(&kept.join("\n"))
    }

    pub fn delete_unbookmarked_lines(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        let kept: Vec<String> = (0..self.line_count())
            .filter(|i| self.bookmarks.contains(i))
            .map(|i| self.line_text(i))
            .collect();
        let new_count = kept.len();
        self.bookmarks = (0..new_count).collect();
        self.set_full_text(&kept.join("\n"))
    }

    pub fn invert_bookmarks(&mut self) {
        let total = self.line_count();
        let mut next = BTreeSet::new();
        for line in 0..total {
            if !self.bookmarks.contains(&line) {
                next.insert(line);
            }
        }
        self.bookmarks = next;
    }

    // ---- Marks (5 colors + FindMark) ----

    pub fn add_mark_ranges(&mut self, style: MarkStyle, ranges: Vec<(usize, usize)>) {
        let entry = self.marks.entry(style).or_default();
        entry.extend(ranges);
        entry.sort_unstable();
        entry.dedup();
    }

    pub fn clear_mark_style(&mut self, style: MarkStyle) {
        self.marks.remove(&style);
    }

    pub fn clear_all_marks(&mut self) {
        self.marks.clear();
    }

    /// Highlight all occurrences of `word` using `style`.
    pub fn mark_word_occurrences(&mut self, word: &str, style: MarkStyle) -> usize {
        if word.is_empty() {
            return 0;
        }
        let text = self.text();
        let word_chars = word.chars().count();
        let mut ranges = Vec::new();
        let mut search_from = 0usize;
        while let Some(rel) = text[search_from..].find(word) {
            let byte_start = search_from + rel;
            let char_start = text[..byte_start].chars().count();
            ranges.push((char_start, char_start + word_chars));
            search_from = byte_start + word.len();
        }
        let count = ranges.len();
        self.add_mark_ranges(style, ranges);
        count
    }

    // ---- Macro replay ----

    pub fn replay_macro_action(
        &mut self,
        action: &MacroAction,
        tab_width: usize,
        use_spaces_for_tab: bool,
        clipboard: &mut String,
    ) {
        match action {
            MacroAction::InsertText(s) => {
                self.insert_text(s);
            }
            MacroAction::Backspace => {
                self.backspace();
            }
            MacroAction::DeleteForward => {
                self.delete_forward();
            }
            MacroAction::Newline => {
                self.insert_newline(true);
            }
            MacroAction::Tab => {
                if use_spaces_for_tab {
                    self.insert_text(&" ".repeat(tab_width.max(1)));
                } else {
                    self.insert_text("\t");
                }
            }
            MacroAction::MoveLeft { extend } => {
                let idx = self.pos_to_char(self.selection.head);
                let target = self.char_to_pos(idx.saturating_sub(1));
                self.set_cursor(target, *extend);
            }
            MacroAction::MoveRight { extend } => {
                let idx = self.pos_to_char(self.selection.head);
                let target = self.char_to_pos((idx + 1).min(self.len_chars()));
                self.set_cursor(target, *extend);
            }
            MacroAction::MoveUp { extend } => {
                let p = self.selection.head;
                self.set_cursor(Position::new(p.line.saturating_sub(1), p.col), *extend);
            }
            MacroAction::MoveDown { extend } => {
                let p = self.selection.head;
                self.set_cursor(
                    Position::new((p.line + 1).min(self.line_count().saturating_sub(1)), p.col),
                    *extend,
                );
            }
            MacroAction::MoveLineStart { extend } => {
                self.set_cursor(Position::new(self.selection.head.line, 0), *extend);
            }
            MacroAction::MoveLineEnd { extend } => {
                let line = self.selection.head.line;
                self.set_cursor(Position::new(line, self.line_len_chars(line)), *extend);
            }
            MacroAction::SelectAll => self.select_all(),
            MacroAction::DuplicateLine => {
                self.duplicate_current_line();
            }
            MacroAction::DeleteCurrentLine => {
                self.delete_current_line();
            }
            MacroAction::MoveLineUp => {
                self.move_current_line_up();
            }
            MacroAction::MoveLineDown => {
                self.move_current_line_down();
            }
            MacroAction::ConvertCase(mode) => {
                self.convert_case(*mode);
            }
            MacroAction::ToggleLineComment(prefix) => {
                self.toggle_line_comment(prefix);
            }
            MacroAction::Copy => {
                let s = self.selected_text();
                if !s.is_empty() {
                    *clipboard = s;
                }
            }
            MacroAction::Cut => {
                let s = self.selected_text();
                if !s.is_empty() {
                    *clipboard = s;
                    self.delete_forward();
                }
            }
            MacroAction::Paste => {
                let s = clipboard.clone();
                if !s.is_empty() {
                    self.insert_text(&s);
                }
            }
        }
    }

    // ---- Internal helpers ----

    fn sync_line_changes_len(&mut self) {
        let count = self.line_count();
        self.line_changes.resize(count, LineChangeState::Clean);
    }

    fn update_line_changes(
        &mut self,
        start_line: usize,
        removed_newlines: usize,
        added_newlines: usize,
    ) {
        self.sync_line_changes_len();
        if start_line < self.line_changes.len() {
            if removed_newlines > 0 {
                let remove_end = (start_line + 1 + removed_newlines).min(self.line_changes.len());
                if start_line + 1 < remove_end {
                    self.line_changes.drain((start_line + 1)..remove_end);
                }
            }
            if added_newlines > 0 {
                let insert_at = (start_line + 1).min(self.line_changes.len());
                self.line_changes.splice(
                    insert_at..insert_at,
                    std::iter::repeat_n(LineChangeState::Modified, added_newlines),
                );
            }
            self.sync_line_changes_len();
            if start_line < self.line_changes.len() {
                self.line_changes[start_line] = LineChangeState::Modified;
            }
        }
    }

    fn adjust_bookmarks(
        &mut self,
        start_line: usize,
        removed_newlines: usize,
        added_newlines: usize,
    ) {
        if removed_newlines == added_newlines || self.bookmarks.is_empty() {
            return;
        }
        let delta: isize = added_newlines as isize - removed_newlines as isize;
        let max_line = self.line_count().saturating_sub(1);
        let mut updated = BTreeSet::new();
        for &bm in &self.bookmarks {
            if bm <= start_line {
                updated.insert(bm.min(max_line));
            } else if removed_newlines > 0 && bm <= start_line + removed_newlines {
                // Deleted line's bookmark removed.
            } else {
                let shifted = (bm as isize + delta).max(0) as usize;
                updated.insert(shifted.min(max_line));
            }
        }
        self.bookmarks = updated;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transforms::{ColumnNumberFormat, ColumnNumberSpec};
    use tempfile::NamedTempFile;

    #[test]
    fn edit_undo_redo_and_groups() {
        let mut doc = Document::from_text("test.txt", "hello world", "txt");
        doc.set_cursor(Position::new(0, 5), false);
        assert!(doc.insert_text(", rust"));
        assert_eq!(doc.text(), "hello, rust world");
        assert!(doc.modified);

        assert!(doc.undo());
        assert_eq!(doc.text(), "hello world");
        assert!(!doc.modified);

        assert!(doc.redo());
        assert_eq!(doc.text(), "hello, rust world");
        assert!(doc.modified);
    }

    #[test]
    fn bookmarks_full_workflow() {
        let mut doc = Document::from_text("bm.txt", "l0\nl1\nl2\nl3", "txt");
        doc.toggle_bookmark(1);
        doc.toggle_bookmark(3);
        assert_eq!(doc.next_bookmark(0), Some(1));
        assert_eq!(doc.next_bookmark(1), Some(3));
        assert_eq!(doc.next_bookmark(3), Some(1));
        assert_eq!(doc.prev_bookmark(3), Some(1));
        assert_eq!(doc.copy_bookmarked_lines(), "l1\nl3");

        doc.invert_bookmarks();
        assert_eq!(doc.copy_bookmarked_lines(), "l0\nl2");

        doc.delete_bookmarked_lines();
        assert_eq!(doc.text(), "l1\nl3");
    }

    #[test]
    fn column_block_number_insert() {
        let mut doc = Document::from_text("col.txt", "item\nitem\nitem", "txt");
        let spec = ColumnNumberSpec {
            initial: 1,
            increment: 1,
            repetitions: 1,
            prefix: "#".into(),
            format: ColumnNumberFormat::Decimal,
            uppercase: false,
        };
        let sel = ColumnSelection {
            anchor_line: 0,
            anchor_col: 0,
            head_line: 2,
            head_col: 0,
        };
        assert!(doc.column_apply_insert(&ColumnInsertMode::Number(spec), sel));
        assert_eq!(doc.text(), "#1item\n#2item\n#3item");
    }

    #[test]
    fn comment_and_line_moves() {
        let mut doc = Document::from_text("code.rs", "let a = 1;\nlet b = 2;", "rust");
        doc.select_all();
        assert!(doc.toggle_line_comment("//"));
        assert_eq!(doc.text(), "// let a = 1;\n// let b = 2;");
        doc.select_all();
        assert!(doc.toggle_line_comment("//"));
        assert_eq!(doc.text(), "let a = 1;\nlet b = 2;");

        doc.set_cursor(Position::new(0, 0), false);
        assert!(doc.move_current_line_down());
        assert_eq!(doc.text(), "let b = 2;\nlet a = 1;");
        assert!(doc.move_current_line_up());
        assert_eq!(doc.text(), "let a = 1;\nlet b = 2;");
    }

    #[test]
    fn save_open_gbk_crlf_and_tail() {
        let tmp = NamedTempFile::new().unwrap();
        let mut doc = Document::from_text("gbk.txt", "中文第一行\n第二行", "txt");
        doc.encoding = TextEncoding::Gbk;
        doc.line_ending = LineEnding::Crlf;
        doc.save_to(tmp.path()).unwrap();

        let (mut reopened, is_bin) = Document::open_file(tmp.path(), None, "txt").unwrap();
        assert!(!is_bin);
        assert_eq!(reopened.encoding, TextEncoding::Gbk);
        assert_eq!(reopened.line_ending, LineEnding::Crlf);
        assert_eq!(reopened.text(), "中文第一行\n第二行");

        // Append extra bytes and test tail -f incremental loading.
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(tmp.path())
            .unwrap();
        f.write_all(&encode_str("\r\n第三行", TextEncoding::Gbk))
            .unwrap();
        f.flush().unwrap();
        assert!(reopened.append_tail_from_disk().unwrap());
        assert_eq!(reopened.text(), "中文第一行\n第二行\n第三行");
    }

    #[test]
    fn multi_cursor_column_live_readonly_autopair_and_zero_copy() {
        // Multi-cursor simultaneous insert & grouped undo
        let mut doc = Document::from_text("mc.rs", "alpha\nbeta\ngamma", "rust");
        doc.set_cursor(Position::new(0, 0), false);
        doc.add_cursor(Position::new(1, 0));
        doc.add_cursor(Position::new(2, 0));
        assert!(doc.insert_text("let "));
        assert_eq!(doc.text(), "let alpha\nlet beta\nlet gamma");
        assert!(doc.undo());
        assert_eq!(doc.text(), "alpha\nbeta\ngamma");

        // Column block live typing & backspace
        doc.column_selection = Some(ColumnSelection {
            anchor_line: 0,
            anchor_col: 0,
            head_line: 2,
            head_col: 0,
        });
        assert!(doc.insert_text("// "));
        assert_eq!(doc.text(), "// alpha\n// beta\n// gamma");
        assert!(doc.backspace());
        assert_eq!(doc.text(), "//alpha\n//beta\n//gamma");
        assert!(doc.delete_forward());
        assert_eq!(doc.text(), "//lpha\n//eta\n//amma");

        // Read-only protection
        doc.read_only = true;
        assert!(!doc.insert_text("blocked"));
        assert!(!doc.backspace());
        doc.read_only = false;

        // Auto-close brackets, skip-over, and smart backspace
        let mut pair_doc = Document::from_text("p.rs", "", "rust");
        assert!(pair_doc.insert_char_auto_pair('(', true));
        assert_eq!(pair_doc.text(), "()");
        assert_eq!(pair_doc.selection.head, Position::new(0, 1));
        assert!(pair_doc.insert_char_auto_pair(')', true));
        assert_eq!(pair_doc.text(), "()");
        assert_eq!(pair_doc.selection.head, Position::new(0, 2));
        pair_doc.set_cursor(Position::new(0, 1), false);
        assert!(pair_doc.backspace_smart(true));
        assert_eq!(pair_doc.text(), "");

        // Zero-copy brace match, word nav, mark shift, autocomplete
        let mut zdoc = Document::from_text(
            "z.rs",
            "fn compute_total(a: i32) { compute_sum(); }",
            "rust",
        );
        zdoc.mark_word_occurrences("compute_sum", MarkStyle::Style1);
        zdoc.set_cursor(Position::new(0, 16), false);
        assert_eq!(zdoc.find_matching_brace_near_caret(), Some((16, 23)));
        assert_eq!(zdoc.next_word_char(0), 3);
        assert_eq!(zdoc.prev_word_char(16), 3);
        zdoc.set_cursor(Position::new(0, 0), false);
        zdoc.insert_text("pub ");
        let shifted = zdoc.marks.get(&MarkStyle::Style1).unwrap()[0];
        assert_eq!(
            zdoc.rope().slice(shifted.0..shifted.1).to_string(),
            "compute_sum"
        );
        let cands = zdoc.autocomplete_candidates("comp", &["const".into()], 10);
        assert!(cands.contains(&"compute_total".to_owned()));
        assert!(cands.contains(&"compute_sum".to_owned()));
    }

    #[test]
    fn external_file_change_detection() {
        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), "v1").unwrap();
        let (mut doc, _) = Document::open_file(tmp.path(), None, "txt").unwrap();
        assert_eq!(doc.check_external_change(), ExternalFileChange::None);
        fs::write(tmp.path(), "v2 modified").unwrap();
        assert_eq!(
            doc.check_external_change(),
            ExternalFileChange::ModifiedOnDisk
        );
        doc.acknowledge_external_change();
        assert_eq!(doc.check_external_change(), ExternalFileChange::None);
    }
}
