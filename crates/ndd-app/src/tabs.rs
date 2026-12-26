//! Unified Tab model supporting every Notepad-- document & compare view:
//! Plain/Code Text, BigFile (Indexed/Streaming/Chunked), Hex Editor,
//! Side-by-Side File Compare, Directory Compare, and Binary Compare.

use ndd_bigfile::{BigFileMatch, BigFileReader, OpenMode};
use ndd_config::I18n;
use ndd_core::{Document, ExternalFileChange, TextEncoding};
use ndd_diff::{DirCompareOptions, DirDiffSummary, FileDiffResult, FileDiffRules};
use ndd_hex::{BinaryDiffResult, HexDocument};
use ndd_syntax::highlight::FoldRegion;
use ndd_syntax::{DocumentSyntaxCache, ThemeId};
use ndd_tools::{parse_markdown_blocks, MarkdownBlock};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Cached egui text layout (`Arc<Galley>`) and exact per-character X offsets for a single
/// logical line (or wrapped visual chunk).
#[derive(Clone)]
pub struct CachedGalley {
    pub theme_id: ThemeId,
    pub font_size_bits: u32,
    pub pixels_per_point_bits: u32,
    pub show_spaces: bool,
    pub tab_width: usize,
    pub wrap_cols: usize,
    pub chunk_char_len: usize,
    pub galley: Arc<egui::Galley>,
    /// Exact X offset (in points, relative to the line's text origin) for each logical
    /// character boundary `0..=chunk_char_len`, derived directly from `galley.rows[0].glyphs`.
    pub char_x: Arc<[f32]>,
}

impl CachedGalley {
    /// Total rendered width of this line/chunk in points.
    #[inline]
    pub fn line_width(&self) -> f32 {
        self.char_x.last().copied().unwrap_or(0.0)
    }

    /// Check whether this cached layout matches the current render parameters.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn matches(
        &self,
        theme_id: ThemeId,
        font_size_bits: u32,
        pixels_per_point_bits: u32,
        show_spaces: bool,
        tab_width: usize,
        wrap_cols: usize,
        expected_char_len: Option<usize>,
    ) -> bool {
        self.theme_id == theme_id
            && self.font_size_bits == font_size_bits
            && self.pixels_per_point_bits == pixels_per_point_bits
            && self.show_spaces == show_spaces
            && self.tab_width == tab_width
            && self.wrap_cols == wrap_cols
            && expected_char_len.is_none_or(|len| self.chunk_char_len == len)
    }
}

pub struct TextTabState {
    pub doc: Document,
    pub scroll_to_line: Option<usize>,
    pub find_matches: Vec<(usize, usize)>,
    pub smart_word_matches: Vec<(usize, usize)>,
    pub last_smart_word: String,
    pub smart_word_cached_range: (usize, usize),
    pub show_markdown_preview: bool,
    pub cached_md_revision: u64,
    pub cached_md_blocks: Vec<MarkdownBlock>,
    pub disable_syntax_for_perf: bool,
    pub cached_revision: u64,
    pub cached_lang: String,
    pub fold_regions: Vec<FoldRegion>,
    pub fold_dirty: bool,
    pub last_edit_instant: Option<Instant>,
    pub syntax_cache: DocumentSyntaxCache,
    pub galley_cache: HashMap<(usize, usize), CachedGalley>,
    pub ime_preedit: String,
    pub autocomplete_items: Vec<String>,
    pub autocomplete_selected: usize,
    pub autocomplete_open: bool,
    pub autocomplete_prefix_len: usize,
    pub external_change: ExternalFileChange,
}

impl TextTabState {
    pub fn new(doc: Document, disable_syntax_for_perf: bool) -> Self {
        let lang = doc.language_id.clone();
        Self {
            doc,
            scroll_to_line: None,
            find_matches: Vec::new(),
            smart_word_matches: Vec::new(),
            last_smart_word: String::new(),
            smart_word_cached_range: (0, 0),
            show_markdown_preview: false,
            cached_md_revision: u64::MAX,
            cached_md_blocks: Vec::new(),
            disable_syntax_for_perf,
            cached_revision: u64::MAX,
            cached_lang: lang,
            fold_regions: Vec::new(),
            fold_dirty: true,
            last_edit_instant: None,
            syntax_cache: DocumentSyntaxCache::default(),
            galley_cache: HashMap::new(),
            ime_preedit: String::new(),
            autocomplete_items: Vec::new(),
            autocomplete_selected: 0,
            autocomplete_open: false,
            autocomplete_prefix_len: 0,
            external_change: ExternalFileChange::None,
        }
    }

    pub fn invalidate_caches(&mut self) {
        self.cached_revision = u64::MAX;
        self.cached_md_revision = u64::MAX;
        self.fold_dirty = true;
        self.syntax_cache.clear();
        self.galley_cache.clear();
        self.smart_word_cached_range = (0, 0);
    }

    pub fn invalidate_from_line(&mut self, dirty_line: usize) {
        self.syntax_cache.invalidate_from_line(dirty_line);
        self.galley_cache.retain(|&(ln, _), _| ln < dirty_line);
        self.smart_word_cached_range = (0, 0);
    }

    /// Lazily refresh cached Markdown AST blocks only when document revision changes.
    pub fn ensure_markdown_blocks(&mut self) -> &[MarkdownBlock] {
        let rev = self.doc.revision();
        if self.cached_md_revision != rev {
            self.cached_md_revision = rev;
            if self.doc.len_bytes() > 10 * 1024 * 1024 {
                self.cached_md_blocks.clear();
            } else {
                let src = self.doc.text();
                self.cached_md_blocks = parse_markdown_blocks(&src);
            }
        }
        &self.cached_md_blocks
    }
}

type PageResult = Result<Vec<(usize, String)>, String>;

pub struct BigFileTabState {
    pub title: String,
    pub reader: BigFileReader,
    pub cached_block: usize,
    pub cached_lines: Vec<(usize, String)>,
    page_requested: bool,
    page_rx: Option<std::sync::mpsc::Receiver<PageResult>>,
    pub page_error: Option<String>,
    pub goto_input: String,
    pub search_query: String,
    pub search_regex: bool,
    pub search_case: bool,
    pub search_hits: Vec<BigFileMatch>,
    pub highlight_line: Option<usize>,
}

impl BigFileTabState {
    pub fn new(reader: BigFileReader) -> Self {
        let title = reader
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| reader.path.to_string_lossy().into_owned());
        Self {
            title,
            reader,
            cached_block: 0,
            cached_lines: Vec::new(),
            page_requested: true,
            page_rx: None,
            page_error: None,
            goto_input: String::new(),
            search_query: String::new(),
            search_regex: false,
            search_case: false,
            search_hits: Vec::new(),
            highlight_line: None,
        }
    }

    pub fn refresh_page(&mut self) {
        self.page_requested = true;
        self.page_error = None;
    }

    /// Keep the last good page scrollable while a cold mapping or a slow drive
    /// is being read. Coalesce navigation during a read to the latest cursor.
    pub fn poll_page(&mut self, ctx: &egui::Context) -> bool {
        use std::sync::mpsc::{self, TryRecvError};

        if let Some(rx) = &self.page_rx {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => Err("Page reader stopped".to_owned()),
            };
            self.page_rx = None;
            if !self.page_requested {
                match result {
                    Ok(lines) => {
                        self.cached_block = self.reader.current_block();
                        self.cached_lines = lines;
                    }
                    Err(err) => self.page_error = Some(err),
                }
            }
        }
        if self.page_requested {
            self.page_requested = false;
            let (tx, rx) = mpsc::channel();
            let reader = self.reader.clone();
            let ctx = ctx.clone();
            match std::thread::Builder::new()
                .name("ndd-page".into())
                .spawn(move || {
                    let result = reader.read_current_lines().map_err(|e| e.to_string());
                    if tx.send(result).is_ok() {
                        ctx.request_repaint();
                    }
                }) {
                Ok(_) => self.page_rx = Some(rx),
                Err(err) => self.page_error = Some(err.to_string()),
            }
        }
        self.page_rx.is_some()
    }
}

pub struct HexTabState {
    pub hex: HexDocument,
    pub goto_input: String,
    pub search_input: String,
    pub search_as_hex: bool,
    pub edit_byte_input: String,
    pub status_msg: String,
}

impl HexTabState {
    pub fn new(hex: HexDocument) -> Self {
        let initial_val = hex
            .byte_at(0)
            .map(|b| format!("{b:02X}"))
            .unwrap_or_default();
        Self {
            hex,
            goto_input: String::new(),
            search_input: String::new(),
            search_as_hex: true,
            edit_byte_input: initial_val,
            status_msg: String::new(),
        }
    }
}

pub struct FileCompareTabState {
    pub title: String,
    pub left_path: Option<PathBuf>,
    pub right_path: Option<PathBuf>,
    pub left_encoding: TextEncoding,
    pub right_encoding: TextEncoding,
    pub left_text: String,
    pub right_text: String,
    pub left_dirty: bool,
    pub right_dirty: bool,
    pub rules: FileDiffRules,
    pub diff: FileDiffResult,
    pub current_hunk: usize,
    pub scroll_to_row: Option<usize>,
    pub edit_paste_mode: bool,
    /// Inline single-line editor state: `(is_left, row_idx, buffer)`.
    pub editing_cell: Option<(bool, usize, String)>,
}

impl FileCompareTabState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        title: String,
        left_path: Option<PathBuf>,
        right_path: Option<PathBuf>,
        left_text: String,
        right_text: String,
        left_encoding: TextEncoding,
        right_encoding: TextEncoding,
        rules: FileDiffRules,
    ) -> Self {
        let diff = ndd_diff::diff_texts(&left_text, &right_text, &rules);
        Self {
            title,
            left_path,
            right_path,
            left_encoding,
            right_encoding,
            left_text,
            right_text,
            left_dirty: false,
            right_dirty: false,
            rules,
            diff,
            current_hunk: 0,
            scroll_to_row: None,
            edit_paste_mode: false,
            editing_cell: None,
        }
    }

    pub fn recompute(&mut self) {
        self.diff = ndd_diff::diff_texts(&self.left_text, &self.right_text, &self.rules);
        if self.diff.hunks.is_empty() {
            self.current_hunk = 0;
        } else {
            self.current_hunk = self.current_hunk.min(self.diff.hunks.len() - 1);
        }
    }

    /// Apply an in-place edit to a single diff row (left or right side) and recompute diff.
    pub fn apply_inline_line_edit(&mut self, is_left: bool, row_idx: usize, new_line: String) {
        let Some(row) = self.diff.rows.get(row_idx) else {
            self.editing_cell = None;
            return;
        };
        let line_no_opt = if is_left {
            row.left_line_no
        } else {
            row.right_line_no
        };
        let target_text = if is_left {
            &mut self.left_text
        } else {
            &mut self.right_text
        };
        let mut lines: Vec<String> = if target_text.is_empty() {
            Vec::new()
        } else {
            target_text
                .split('\n')
                .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
                .collect()
        };

        if let Some(line_1based) = line_no_opt {
            let idx = line_1based.saturating_sub(1);
            if idx < lines.len() {
                lines[idx] = new_line;
            } else {
                lines.push(new_line);
            }
        } else {
            // Inserting into a side where this aligned row was previously empty.
            // Find the nearest preceding existing line number on this side.
            let insert_at = self.diff.rows[..row_idx]
                .iter()
                .rev()
                .find_map(|r| {
                    if is_left {
                        r.left_line_no
                    } else {
                        r.right_line_no
                    }
                })
                .unwrap_or(0)
                .min(lines.len());
            lines.insert(insert_at, new_line);
        }

        *target_text = lines.join("\n");
        if is_left {
            self.left_dirty = true;
        } else {
            self.right_dirty = true;
        }
        self.editing_cell = None;
        self.recompute();
    }
}

pub struct DirCompareTabState {
    pub title: String,
    pub left_dir: PathBuf,
    pub right_dir: PathBuf,
    pub options: DirCompareOptions,
    pub regex_input: String,
    pub summary: DirDiffSummary,
    pub show_equal: bool,
    pub show_diff: bool,
    pub show_left_only: bool,
    pub show_right_only: bool,
    pub selected_idx: Option<usize>,
    pub status_msg: String,
}

pub struct BinCompareTabState {
    pub title: String,
    pub left_path: PathBuf,
    pub right_path: PathBuf,
    pub range_start: u64,
    pub range_len: usize,
    pub range_start_input: String,
    pub range_len_input: String,
    pub result: BinaryDiffResult,
    pub current_diff_idx: usize,
    pub scroll_to_row: Option<usize>,
}

pub enum TabContent {
    Text(Box<TextTabState>),
    BigFile(Box<BigFileTabState>),
    Hex(Box<HexTabState>),
    FileCompare(Box<FileCompareTabState>),
    DirCompare(Box<DirCompareTabState>),
    BinCompare(Box<BinCompareTabState>),
}

/// Localized display label for file opening modes.
pub fn open_mode_name(mode: OpenMode, tr: I18n) -> &'static str {
    if tr.is_zh() {
        return match mode {
            OpenMode::Normal => "普通文本编辑模式",
            OpenMode::BigTextIndexed => "大文本只读索引模式 (内存映射 1 MB 分块)",
            OpenMode::SuperBigStreaming => "超大文本流式浏览模式 (支持 TB 级)",
            OpenMode::HugeLineChunked => "超长单行分块模式 (无换行超大行)",
            OpenMode::Hex => "十六进制 (Hex) 查看/编辑模式",
        };
    }
    if tr.is_ru() {
        return match mode {
            OpenMode::Normal => "Обычный текстовый режим",
            OpenMode::BigTextIndexed => "Режим больших файлов (индекс mmap 1 МБ)",
            OpenMode::SuperBigStreaming => "Потоковый режим сверхбольших файлов",
            OpenMode::HugeLineChunked => "Режим разбивки длинных строк",
            OpenMode::Hex => "Двоичный / Hex-режим",
        };
    }
    mode.display_name()
}

impl TabContent {
    pub fn title(&self) -> String {
        match self {
            Self::Text(t) => t.doc.title.clone(),
            Self::BigFile(b) => format!("{} [Big]", b.title),
            Self::Hex(h) => format!("{} [Hex]", h.hex.title),
            Self::FileCompare(c) => c.title.clone(),
            Self::DirCompare(d) => d.title.clone(),
            Self::BinCompare(b) => b.title.clone(),
        }
    }

    pub fn title_localized(&self, tr: I18n) -> String {
        match self {
            Self::Text(t) => {
                if t.doc.read_only {
                    let ro = tr.loc("[只读] ", "[RO] ", "[ЧТЕН] ");
                    format!("{ro}{}", t.doc.title)
                } else {
                    t.doc.title.clone()
                }
            }
            Self::BigFile(b) => {
                let tag = tr.loc("[大文件]", "[Big]", "[Большой]");
                format!("{} {tag}", b.title)
            }
            Self::Hex(h) => {
                let tag = tr.loc("[十六进制]", "[Hex]", "[Hex]");
                format!("{} {tag}", h.hex.title)
            }
            Self::FileCompare(c) => c.title.clone(),
            Self::DirCompare(d) => d.title.clone(),
            Self::BinCompare(b) => b.title.clone(),
        }
    }

    pub fn is_modified(&self) -> bool {
        match self {
            Self::Text(t) => t.doc.modified,
            Self::Hex(h) => h.hex.is_modified(),
            Self::FileCompare(c) => c.left_dirty || c.right_dirty,
            _ => false,
        }
    }

    pub fn file_path(&self) -> Option<&PathBuf> {
        match self {
            Self::Text(t) => t.doc.path.as_ref(),
            Self::BigFile(b) => Some(&b.reader.path),
            Self::Hex(h) => h.hex.path.as_ref(),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&TextTabState> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_text_mut(&mut self) -> Option<&mut TextTabState> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_diff_edit_and_markdown_cache() {
        let mut cmp = FileCompareTabState::new(
            "Diff".into(),
            None,
            None,
            "alpha\nbeta\ngamma".into(),
            "alpha\nBETA\ngamma".into(),
            TextEncoding::Utf8,
            TextEncoding::Utf8,
            FileDiffRules::default(),
        );
        assert_eq!(cmp.diff.modified_lines, 1);
        cmp.apply_inline_line_edit(false, 1, "beta".into());
        assert!(cmp.right_dirty);
        assert_eq!(cmp.diff.modified_lines, 0);
        assert_eq!(cmp.diff.equal_lines, 3);

        let mut tx = TextTabState::new(
            Document::from_text("doc.md", "# Title\n\nParagraph", "markdown"),
            false,
        );
        let first_len = tx.ensure_markdown_blocks().len();
        assert_eq!(first_len, 2);
        let rev1 = tx.cached_md_revision;
        assert_eq!(tx.ensure_markdown_blocks().len(), 2);
        assert_eq!(tx.cached_md_revision, rev1);
        tx.doc.insert_text("\n## Sub");
        assert!(tx.ensure_markdown_blocks().len() >= 2);
        assert_ne!(tx.cached_md_revision, rev1);
    }
}
