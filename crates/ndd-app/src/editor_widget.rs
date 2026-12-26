//! High-performance virtualized code editor canvas widget for egui.
//! Renders ONLY visible visual rows (~40-60 rows per frame) on top of a `ropey::Rope` document:
//! - Incremental dirty-line syntax highlighting (`DocumentSyntaxCache` with 64-line checkpoints
//!   supporting multi-line block comments and triple-quoted strings)
//! - Per-line `Arc<egui::Galley>` layout cache (zero re-layout during scroll or caret blink)
//! - Debounced fold-region updates (250 ms) and zero full-document `doc.text()` allocations
//! - True visual Word Wrap with CJK wide-char width awareness and accurate click/selection mapping
//! - Full CJK IME support (`Preedit` inline underlined text + `IMEOutput` caret tracking)
//! - Multi-cursor editing (`Ctrl+Click` carets, `Esc` collapse) and live Column Block typing/paste
//! - Auto-closing brackets/quotes + smart backspace, and floating Word Autocomplete popup
//! - Read-only enforcement, matching braces, smart word viewport highlight, marks, and URLs

use crate::fonts::{to_color32, to_color32_alpha};
use crate::tabs::{CachedGalley, TextTabState};
use egui::{
    pos2, text::LayoutJob, vec2, Align, Color32, CornerRadius, CursorIcon, Event, FontId, ImeEvent,
    Key, Modifiers, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextFormat, Ui,
};
use ndd_config::I18n;
use ndd_core::{
    adjust_char_ranges_for_edit, detect_urls, CaseMode, ColumnSelection, LineChangeState,
    MacroAction, MacroRecorder, MarkStyle, Position, Selection,
};
use ndd_syntax::{compute_fold_regions, HighlightSpan, LanguageCatalog, SyntaxEngine, Theme};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FOLD_DEBOUNCE_MS: u64 = 250;
const MAX_GALLEY_CACHE_ENTRIES: usize = 1024;
const MAX_WRAP_LINES: usize = 25_000;

/// Settings passed into the editor canvas each frame.
pub struct EditorRenderConfig<'a> {
    pub theme: &'a Theme,
    pub i18n: I18n,
    pub font_size: f32,
    pub tab_width: usize,
    pub replace_tab_with_spaces: bool,
    pub auto_indent: bool,
    pub auto_close_brackets: bool,
    pub enable_autocomplete: bool,
    pub word_wrap: bool,
    pub show_spaces: bool,
    pub show_eol: bool,
    pub show_indent_guide: bool,
    pub show_web_addr: bool,
    pub allow_keyboard_input: bool,
    pub pane_id: &'static str,
}

/// Actions emitted by the editor right-click context menu, read-only guard, or URL click.
#[derive(Debug, Clone)]
pub enum EditorContextEvent {
    Copy,
    Cut,
    Paste,
    FormatJson,
    FormatXml,
    FormatJs,
    OpenUrl(String),
    Notify(String),
    ReadOnlyBlocked,
}

/// One painted visual row on screen (1:1 with a logical line when unwrapped, or one wrapped slice).
#[derive(Debug, Clone, Copy)]
struct VisualRow {
    doc_line: usize,
    char_start: usize,
    char_end: usize,
    is_first_chunk: bool,
}

pub fn render_code_editor(
    ui: &mut Ui,
    tab: &mut TextTabState,
    cfg: &EditorRenderConfig<'_>,
    syntax: &SyntaxEngine,
    catalog: &LanguageCatalog,
    macro_rec: &mut MacroRecorder,
    clipboard_fallback: &mut String,
) -> Vec<EditorContextEvent> {
    let mut events = Vec::new();
    let p = &cfg.theme.palette;

    // 1. Drain granular edit events for O(1) incremental cache invalidation & find-match shifting.
    sync_doc_caches(tab);

    if tab.cached_lang != tab.doc.language_id {
        tab.cached_lang = tab.doc.language_id.clone();
        tab.invalidate_caches();
    }

    // 2. Debounced fold-region recomputation (avoids scanning every keystroke).
    if tab.fold_dirty {
        let ready = tab
            .last_edit_instant
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(FOLD_DEBOUNCE_MS));
        if ready {
            tab.fold_dirty = false;
            if !tab.disable_syntax_for_perf && tab.doc.line_count() <= 30_000 {
                let lines: Vec<String> = (0..tab.doc.line_count())
                    .map(|i| tab.doc.line_text(i))
                    .collect();
                tab.fold_regions = compute_fold_regions(&lines, &tab.doc.language_id);
            } else {
                tab.fold_regions.clear();
            }
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(FOLD_DEBOUNCE_MS + 15));
        }
    }

    // 3. Build visible logical line list accounting for folded regions.
    let total_lines = tab.doc.line_count();
    let mut fold_starts: HashMap<usize, usize> = HashMap::new();
    for reg in &tab.fold_regions {
        fold_starts
            .entry(reg.start_line)
            .and_modify(|e| {
                if reg.end_line > *e {
                    *e = reg.end_line;
                }
            })
            .or_insert(reg.end_line);
    }

    let mut hidden_lines: HashSet<usize> = HashSet::new();
    for &start in &tab.doc.folded_lines {
        if let Some(&end) = fold_starts.get(&start) {
            for l in (start + 1)..=end.min(total_lines.saturating_sub(1)) {
                hidden_lines.insert(l);
            }
        }
    }
    // Without folds, visual and logical line numbers are identical. Building
    // a full line map on each repaint costs megabytes even for a caret blink.
    let visible_lines = (!hidden_lines.is_empty()).then(|| {
        (0..total_lines)
            .filter(|l| !hidden_lines.contains(l))
            .collect::<Vec<_>>()
    });
    let visible_count = visible_lines.as_ref().map_or(total_lines, Vec::len);
    let doc_line_at = |row: usize| visible_lines.as_ref().map_or(row, |lines| lines[row]);

    let font_id = FontId::monospace(cfg.font_size);
    let line_height = (cfg.font_size * 1.45).round().max(16.0);
    let char_width = ui.fonts(|f| f.glyph_width(&font_id, 'M')).max(6.0);

    let line_digits = total_lines.max(1).to_string().len().max(3);
    let bookmark_w = 18.0;
    let lineno_w = (line_digits as f32 * char_width) + 14.0;
    let change_bar_w = 4.0;
    let fold_w = 16.0;
    let gutter_w = bookmark_w + lineno_w + change_bar_w + fold_w + 6.0;

    // 4. Zero-copy bounded Rope matching-brace check near caret.
    let brace_pair = tab.doc.find_matching_brace_near_caret();

    // Selected single word for viewport-only smart word highlighting.
    let selected = tab.doc.selected_text();
    let smart_word = if !selected.is_empty()
        && !selected.contains('\n')
        && selected.len() <= 64
        && selected.chars().all(|c| c.is_alphanumeric() || c == '_')
    {
        selected
    } else {
        String::new()
    };

    let bg_color = to_color32(p.bg);
    let frame = egui::Frame::NONE.fill(bg_color);
    let mut autocomplete_anchor: Option<Pos2> = None;

    frame.show(ui, |ui| {
        let available = ui.available_size();
        let effective_wrap = cfg.word_wrap && visible_count <= MAX_WRAP_LINES;
        let wrap_cols = if effective_wrap {
            ((available.x - gutter_w - 28.0) / char_width)
                .floor()
                .max(16.0) as usize
        } else {
            0
        };

        // Build wrapped visual row mapping when word wrap is active.
        let wrapped_rows: Vec<VisualRow> = if effective_wrap {
            let mut rows = Vec::with_capacity(visible_count + 32);
            for row in 0..visible_count {
                let doc_line = doc_line_at(row);
                let text = tab.doc.line_text(doc_line);
                let chunks = wrap_line_chunks(&text, wrap_cols, cfg.tab_width);
                for (ci, (cs, ce)) in chunks.into_iter().enumerate() {
                    rows.push(VisualRow {
                        doc_line,
                        char_start: cs,
                        char_end: ce,
                        is_first_chunk: ci == 0,
                    });
                }
            }
            rows
        } else {
            Vec::new()
        };

        let total_vis_rows = if effective_wrap {
            wrapped_rows.len().max(1)
        } else {
            visible_count.max(1)
        };

        let mut scroll_area = ScrollArea::both()
            .id_salt(("editor_scroll", cfg.pane_id, &tab.doc.title))
            .auto_shrink([false, false]);

        if let Some(target_line) = tab.scroll_to_line.take() {
            let vis_row = if effective_wrap {
                wrapped_rows
                    .iter()
                    .position(|r| r.doc_line >= target_line)
                    .unwrap_or(0)
            } else {
                visible_lines
                    .as_ref()
                    .map_or(target_line, |lines| {
                        lines.partition_point(|&line| line < target_line)
                    })
                    .min(visible_count.saturating_sub(1))
            };
            let target_y = (vis_row as f32 * line_height - available.y * 0.3).max(0.0);
            scroll_area = scroll_area.vertical_scroll_offset(target_y);
        }

        scroll_area.show_viewport(ui, |ui, viewport| {
            let first_row = (viewport.min.y / line_height).floor().max(0.0) as usize;
            let last_row =
                ((viewport.max.y / line_height).ceil().max(0.0) as usize + 2).min(total_vis_rows);

            // Compute viewport logical row helper (does not capture `tab.doc`).
            let get_vrow = |vis_idx: usize, doc: &ndd_core::Document| -> VisualRow {
                if effective_wrap {
                    wrapped_rows
                        .get(vis_idx.min(wrapped_rows.len().saturating_sub(1)))
                        .copied()
                        .unwrap_or(VisualRow {
                            doc_line: 0,
                            char_start: 0,
                            char_end: 0,
                            is_first_chunk: true,
                        })
                } else {
                    let doc_line = doc_line_at(vis_idx.min(visible_count.saturating_sub(1)));
                    let len = if doc_line < doc.line_count() {
                        doc.line_len_chars(doc_line)
                    } else {
                        0
                    };
                    VisualRow {
                        doc_line,
                        char_start: 0,
                        char_end: len,
                        is_first_chunk: true,
                    }
                }
            };

            // Viewport-only smart word highlight scan (zero full-doc String allocation).
            let vis_doc_start = get_vrow(first_row, &tab.doc).doc_line;
            let vis_doc_end = get_vrow(last_row.saturating_sub(1), &tab.doc).doc_line;
            if smart_word.is_empty() {
                if !tab.last_smart_word.is_empty() {
                    tab.last_smart_word.clear();
                    tab.smart_word_matches.clear();
                    tab.smart_word_cached_range = (0, 0);
                }
            } else {
                let (cached_s, cached_e) = tab.smart_word_cached_range;
                let range_covered =
                    cached_e > cached_s && vis_doc_start >= cached_s && vis_doc_end <= cached_e;
                if smart_word != tab.last_smart_word || !range_covered {
                    let pad_s = vis_doc_start.saturating_sub(40);
                    let pad_e = (vis_doc_end + 40).min(total_lines.saturating_sub(1));
                    tab.last_smart_word = smart_word.clone();
                    tab.smart_word_matches = tab.doc.find_word_occurrences_in_line_range(
                        &smart_word,
                        pad_s,
                        pad_e,
                        2000,
                    );
                    tab.smart_word_cached_range = (pad_s, pad_e + 1);
                }
            }

            // Estimate horizontal width cleanly using exact cached Galley widths when available.
            let font_size_bits = cfg.font_size.to_bits();
            let pixels_per_point_bits = ui.ctx().pixels_per_point().to_bits();
            let total_height =
                (total_vis_rows as f32 * line_height + available.y * 0.5).max(available.y);
            let total_width = if effective_wrap {
                available.x.max(gutter_w + 200.0)
            } else {
                let mut max_text_w = 100.0 * char_width;
                for vis_idx in first_row.min(last_row)..last_row {
                    let doc_line = get_vrow(vis_idx, &tab.doc).doc_line;
                    let line_w = if let Some(entry) =
                        tab.galley_cache.get(&(doc_line, 0)).filter(|e| {
                            e.matches(
                                cfg.theme.id,
                                font_size_bits,
                                pixels_per_point_bits,
                                cfg.show_spaces,
                                cfg.tab_width,
                                wrap_cols,
                                None,
                            )
                        }) {
                        entry.line_width()
                    } else if doc_line < tab.doc.rope().len_lines() {
                        let line_slice = tab.doc.rope().line(doc_line);
                        let line_chars = tab.doc.line_len_chars(doc_line);
                        let est_cols = if line_slice.len_bytes() > line_slice.len_chars() {
                            line_chars.saturating_mul(2)
                        } else {
                            line_chars
                        };
                        est_cols as f32 * char_width
                    } else {
                        0.0
                    };
                    max_text_w = max_text_w.max(line_w + 16.0 * char_width);
                }
                (gutter_w + max_text_w + 48.0).max(available.x)
            };

            let (canvas_rect, response) =
                ui.allocate_exact_size(vec2(total_width, total_height), Sense::click_and_drag());

            if response.clicked() || response.drag_started() {
                response.request_focus();
            }

            let painter = ui.painter_at(canvas_rect);
            let gutter_rect = Rect::from_min_max(
                pos2(
                    canvas_rect.left() + viewport.min.x,
                    canvas_rect.top() + viewport.min.y,
                ),
                pos2(
                    canvas_rect.left() + viewport.min.x + gutter_w,
                    canvas_rect.top() + viewport.max.y,
                ),
            );

            // Mouse cursor icon & pointer interaction (click, Ctrl+Click multi-cursor, Alt+drag column, gutter).
            let text_origin_x = canvas_rect.left() + gutter_w + 8.0;
            let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
            let mods = ui.input(|i| i.modifiers);
            let mut pointer_interacted = false;

            if response.hovered() || response.dragged() {
                if let Some(hover_pos) = response
                    .hover_pos()
                    .or_else(|| response.interact_pointer_pos())
                {
                    let local_gutter_x = hover_pos.x - (canvas_rect.left() + viewport.min.x);
                    let rel_y = (hover_pos.y - canvas_rect.top()).max(0.0);
                    let vis_idx = (rel_y / line_height).floor() as usize;
                    let vrow = get_vrow(vis_idx, &tab.doc);

                    let cursor_icon = if local_gutter_x >= 0.0 && local_gutter_x <= gutter_w {
                        if vrow.is_first_chunk
                            && (local_gutter_x <= bookmark_w + lineno_w
                                || fold_starts.contains_key(&vrow.doc_line))
                        {
                            CursorIcon::PointingHand
                        } else {
                            CursorIcon::Default
                        }
                    } else if cfg.show_web_addr {
                        let line_str = tab.doc.line_text(vrow.doc_line);
                        let chunk_galley = get_or_layout_chunk(
                            ui,
                            tab,
                            vrow.doc_line,
                            &line_str,
                            vrow.char_start,
                            vrow.char_end,
                            None,
                            cfg,
                            syntax,
                            catalog,
                            &font_id,
                            wrap_cols,
                        );
                        let local_col = x_to_char_col_from_offsets(
                            &chunk_galley.char_x,
                            hover_pos.x - text_origin_x,
                        );
                        if url_at_col(&line_str, vrow.char_start + local_col).is_some() {
                            CursorIcon::PointingHand
                        } else if mods.alt || tab.doc.column_mode {
                            CursorIcon::Crosshair
                        } else {
                            CursorIcon::Text
                        }
                    } else if mods.alt || tab.doc.column_mode {
                        CursorIcon::Crosshair
                    } else {
                        CursorIcon::Text
                    };
                    let current_cursor = ui.ctx().output(|o| o.cursor_icon);
                    if !matches!(
                        current_cursor,
                        CursorIcon::ResizeVertical
                            | CursorIcon::ResizeHorizontal
                            | CursorIcon::ResizeNorth
                            | CursorIcon::ResizeSouth
                            | CursorIcon::ResizeEast
                            | CursorIcon::ResizeWest
                            | CursorIcon::ResizeNeSw
                            | CursorIcon::ResizeNwSe
                    ) {
                        ui.ctx().set_cursor_icon(cursor_icon);
                    }
                }
            }

            if let Some(pointer_pos) = response.interact_pointer_pos() {
                let rel_y = (pointer_pos.y - canvas_rect.top()).max(0.0);
                let vis_idx = (rel_y / line_height).floor() as usize;
                let vrow = get_vrow(vis_idx, &tab.doc);
                let doc_line = vrow.doc_line;

                let local_gutter_x = pointer_pos.x - (canvas_rect.left() + viewport.min.x);
                if response.clicked() && local_gutter_x >= 0.0 && local_gutter_x <= gutter_w {
                    pointer_interacted = true;
                    tab.autocomplete_open = false;
                    if vrow.is_first_chunk {
                        if local_gutter_x <= bookmark_w + lineno_w {
                            tab.doc.toggle_bookmark(doc_line);
                        } else if fold_starts.contains_key(&doc_line)
                            && !tab.doc.folded_lines.remove(&doc_line)
                        {
                            tab.doc.folded_lines.insert(doc_line);
                        }
                    }
                } else if local_gutter_x > gutter_w {
                    let line_str = tab.doc.line_text(doc_line);
                    let chunk_galley = get_or_layout_chunk(
                        ui,
                        tab,
                        doc_line,
                        &line_str,
                        vrow.char_start,
                        vrow.char_end,
                        None,
                        cfg,
                        syntax,
                        catalog,
                        &font_id,
                        wrap_cols,
                    );
                    let local_col = x_to_char_col_from_offsets(
                        &chunk_galley.char_x,
                        pointer_pos.x - text_origin_x,
                    );
                    let clicked_col = (vrow.char_start + local_col).min(line_str.chars().count());
                    let pos = Position::new(doc_line, clicked_col);

                    if response.triple_clicked() {
                        pointer_interacted = true;
                        tab.autocomplete_open = false;
                        tab.doc.clear_extra_cursors();
                        tab.doc.selection = Selection {
                            anchor: Position::new(doc_line, 0),
                            head: Position::new(doc_line, tab.doc.line_len_chars(doc_line)),
                        };
                        tab.doc.column_selection = None;
                    } else if response.double_clicked() {
                        pointer_interacted = true;
                        tab.autocomplete_open = false;
                        tab.doc.clear_extra_cursors();
                        if cfg.show_web_addr {
                            if let Some(url) = url_at_col(&line_str, clicked_col) {
                                events.push(EditorContextEvent::OpenUrl(url));
                            }
                        }
                        select_word_at(&mut tab.doc, pos);
                    } else if primary_pressed && response.is_pointer_button_down_on() {
                        pointer_interacted = true;
                        tab.autocomplete_open = false;
                        response.request_focus();
                        if (mods.ctrl || mods.command) && !mods.alt {
                            // Multi-cursor toggle/add via Ctrl+Click
                            tab.doc.column_selection = None;
                            tab.doc.toggle_cursor(pos);
                        } else if mods.alt || tab.doc.column_mode {
                            tab.doc.clear_extra_cursors();
                            tab.doc.column_selection = Some(ColumnSelection {
                                anchor_line: pos.line,
                                anchor_col: pos.col,
                                head_line: pos.line,
                                head_col: pos.col,
                            });
                            tab.doc.selection = Selection::caret(pos);
                        } else {
                            tab.doc.clear_extra_cursors();
                            tab.doc.set_cursor(pos, mods.shift);
                        }
                    } else if response.dragged() {
                        pointer_interacted = true;
                        if mods.alt || tab.doc.column_mode || tab.doc.column_selection.is_some() {
                            if let Some(ref mut col_sel) = tab.doc.column_selection {
                                col_sel.head_line = pos.line;
                                col_sel.head_col = pos.col;
                            } else {
                                tab.doc.column_selection = Some(ColumnSelection {
                                    anchor_line: tab.doc.selection.anchor.line,
                                    anchor_col: tab.doc.selection.anchor.col,
                                    head_line: pos.line,
                                    head_col: pos.col,
                                });
                            }
                            tab.doc.selection.head = pos;
                        } else if !(mods.ctrl || mods.command) {
                            tab.doc.set_cursor(pos, true);
                        }
                    }
                }
            }

            // 5. Keyboard & IME input handling.
            let has_focus = response.has_focus()
                || (!ui.ctx().wants_keyboard_input() && cfg.allow_keyboard_input);
            let before_rev = tab.doc.revision();
            let before_sel = tab.doc.selection;
            if has_focus && cfg.allow_keyboard_input {
                handle_editor_keyboard(
                    ui,
                    tab,
                    cfg,
                    catalog,
                    macro_rec,
                    clipboard_fallback,
                    if effective_wrap {
                        Some(&wrapped_rows)
                    } else {
                        None
                    },
                    &mut events,
                );
            }
            if tab.doc.revision() != before_rev {
                sync_doc_caches(tab);
                ui.ctx().request_repaint();
            }
            let caret_active_now = pointer_interacted
                || tab.doc.revision() != before_rev
                || tab.doc.selection != before_sel
                || !tab.ime_preedit.is_empty();

            // Prune galley cache if it grew large during rapid scrolling.
            if tab.galley_cache.len() > MAX_GALLEY_CACHE_ENTRIES {
                let keep_s = vis_doc_start.saturating_sub(128);
                let keep_e = vis_doc_end + 128;
                tab.galley_cache
                    .retain(|&(ln, _), _| ln >= keep_s && ln <= keep_e);
            }

            // Collect all active selections (primary + multi-cursors) for rendering.
            let mut all_selections = Vec::with_capacity(1 + tab.doc.extra_cursors.len());
            all_selections.push(tab.doc.selection);
            all_selections.extend(tab.doc.extra_cursors.iter().copied());
            let cur_line = tab.doc.selection.head.line;

            // 6. Paint visible visual rows using incremental syntax cache + Arc<Galley> cache.
            let mut cached_line_no: Option<usize> = None;
            let mut cached_line_str = String::new();
            let mut cached_line_spans: Vec<HighlightSpan> = Vec::new();
            let mut ime_cursor_rect: Option<Rect> = None;

            for vis_row in first_row.min(last_row)..last_row {
                let vrow = get_vrow(vis_row, &tab.doc);
                let doc_line = vrow.doc_line;
                if doc_line >= tab.doc.line_count() {
                    continue;
                }
                let row_y = canvas_rect.top() + vis_row as f32 * line_height;
                let row_rect = Rect::from_min_max(
                    pos2(canvas_rect.left(), row_y),
                    pos2(canvas_rect.right(), row_y + line_height),
                );

                // Current line highlight
                if doc_line == cur_line {
                    painter.rect_filled(
                        row_rect,
                        CornerRadius::ZERO,
                        to_color32(p.current_line_bg),
                    );
                }

                // Fetch logical line text & incremental syntax spans once per logical line.
                if cached_line_no != Some(doc_line) {
                    cached_line_str = tab.doc.line_text(doc_line);
                    cached_line_spans = if tab.disable_syntax_for_perf {
                        Vec::new()
                    } else {
                        tab.syntax_cache.get_or_highlight(
                            doc_line,
                            |ln| tab.doc.line_text(ln),
                            &tab.doc.language_id,
                            syntax,
                            catalog,
                        )
                    };
                    cached_line_no = Some(doc_line);
                }

                let line_text = &cached_line_str;
                let line_char_len = line_text.chars().count();
                let line_char_start = tab.doc.rope().line_to_char(doc_line);
                let chunk_char_start = vrow.char_start.min(line_char_len);
                let chunk_char_end = vrow.char_end.min(line_char_len).max(chunk_char_start);
                let chunk_abs_start = line_char_start + chunk_char_start;
                let chunk_abs_end = line_char_start + chunk_char_end;
                let chunk_text = slice_chars(line_text, chunk_char_start, chunk_char_end);

                // Cached Arc<Galley> + exact glyph X-offset table for this visual chunk.
                let chunk_galley = get_or_layout_chunk(
                    ui,
                    tab,
                    doc_line,
                    line_text,
                    chunk_char_start,
                    chunk_char_end,
                    Some(&cached_line_spans),
                    cfg,
                    syntax,
                    catalog,
                    &font_id,
                    wrap_cols,
                );
                let char_x = chunk_galley.char_x.as_ref();

                // Indent guides (only on first visual chunk of a line, bounded to chunk_text).
                if cfg.show_indent_guide && vrow.is_first_chunk {
                    let lead_cols = leading_visual_cols(chunk_text, cfg.tab_width);
                    let step = cfg.tab_width.max(1);
                    let mut col = step;
                    while col < lead_cols {
                        let gx = text_origin_x
                            + indent_col_to_x(chunk_text, col, cfg.tab_width, char_x, char_width);
                        painter.line_segment(
                            [pos2(gx, row_y), pos2(gx, row_y + line_height)],
                            Stroke::new(1.0_f32, to_color32(p.indent_guide)),
                        );
                        col += step;
                    }
                }

                // Mark styles (5 user colors + FindMark)
                for (&style, ranges) in &tab.doc.marks {
                    let mark_col = match style {
                        MarkStyle::Style1 => to_color32_alpha(p.mark_colors[0], 170),
                        MarkStyle::Style2 => to_color32_alpha(p.mark_colors[1], 170),
                        MarkStyle::Style3 => to_color32_alpha(p.mark_colors[2], 170),
                        MarkStyle::Style4 => to_color32_alpha(p.mark_colors[3], 170),
                        MarkStyle::Style5 => to_color32_alpha(p.mark_colors[4], 170),
                        MarkStyle::FindMark => to_color32_alpha(p.find_match_bg, 190),
                    };
                    paint_char_range_highlights(
                        &painter,
                        char_x,
                        chunk_abs_start,
                        chunk_abs_end,
                        ranges,
                        text_origin_x,
                        row_y,
                        line_height,
                        char_width,
                        mark_col,
                    );
                }

                // Smart word & Find match highlights
                if !tab.smart_word_matches.is_empty() {
                    paint_char_range_highlights(
                        &painter,
                        char_x,
                        chunk_abs_start,
                        chunk_abs_end,
                        &tab.smart_word_matches,
                        text_origin_x,
                        row_y,
                        line_height,
                        char_width,
                        to_color32_alpha(p.smart_highlight_bg, 150),
                    );
                }
                if !tab.find_matches.is_empty() {
                    paint_char_range_highlights(
                        &painter,
                        char_x,
                        chunk_abs_start,
                        chunk_abs_end,
                        &tab.find_matches,
                        text_origin_x,
                        row_y,
                        line_height,
                        char_width,
                        to_color32_alpha(p.find_match_bg, 200),
                    );
                }

                // Matching braces
                if let Some((b1, b2)) = brace_pair {
                    for bpos in [b1, b2] {
                        if bpos >= chunk_abs_start && bpos < chunk_abs_end {
                            let c = bpos - chunk_abs_start;
                            let x0 = text_origin_x + col_to_x_from_offsets(char_x, c, char_width);
                            let x1 =
                                text_origin_x + col_to_x_from_offsets(char_x, c + 1, char_width);
                            painter.rect_filled(
                                Rect::from_min_max(
                                    pos2(x0, row_y + 1.0),
                                    pos2(x1.max(x0 + 2.0), row_y + line_height - 1.0),
                                ),
                                CornerRadius::same(2),
                                to_color32(p.brace_match_bg),
                            );
                        }
                    }
                }

                // Selection highlights (Column Block or Primary + Multi-Cursor selections)
                let is_last_chunk = chunk_char_end >= line_char_len;
                if let Some(col_sel) = tab.doc.column_selection {
                    let (l0, l1) = col_sel.line_range();
                    let (c0, c1) = col_sel.col_range();
                    let col_end = c1.max(c0 + 1);
                    if doc_line >= l0 && doc_line <= l1 {
                        let s = c0.max(chunk_char_start);
                        let e = if is_last_chunk {
                            col_end
                        } else {
                            col_end.min(chunk_char_end)
                        };
                        if e > s {
                            let local_c0 = s - chunk_char_start;
                            let local_c1 = e - chunk_char_start;
                            let x0 =
                                text_origin_x + col_to_x_from_offsets(char_x, local_c0, char_width);
                            let x1 =
                                text_origin_x + col_to_x_from_offsets(char_x, local_c1, char_width);
                            if x1 > x0 {
                                painter.rect_filled(
                                    Rect::from_min_max(
                                        pos2(x0, row_y),
                                        pos2(x1, row_y + line_height),
                                    ),
                                    CornerRadius::ZERO,
                                    to_color32_alpha(p.selection_bg, 210),
                                );
                            }
                        }
                    }
                } else {
                    for sel in &all_selections {
                        if sel.is_empty() {
                            continue;
                        }
                        let (sel_start, sel_end) = sel.ordered();
                        if doc_line < sel_start.line || doc_line > sel_end.line {
                            continue;
                        }
                        let line_sel_s = if doc_line == sel_start.line {
                            sel_start.col
                        } else {
                            0
                        };
                        let line_sel_e = if doc_line == sel_end.line {
                            sel_end.col
                        } else {
                            line_char_len + 1
                        };
                        let c0 = line_sel_s.max(chunk_char_start);
                        let c1 = line_sel_e.min(if is_last_chunk {
                            chunk_char_end + 1
                        } else {
                            chunk_char_end
                        });
                        if c1 > c0 {
                            let local_c0 = c0 - chunk_char_start;
                            let local_c1 = c1 - chunk_char_start;
                            let x0 =
                                text_origin_x + col_to_x_from_offsets(char_x, local_c0, char_width);
                            let x1 =
                                text_origin_x + col_to_x_from_offsets(char_x, local_c1, char_width);
                            if x1 > x0 {
                                painter.rect_filled(
                                    Rect::from_min_max(
                                        pos2(x0, row_y),
                                        pos2(x1, row_y + line_height),
                                    ),
                                    CornerRadius::ZERO,
                                    to_color32_alpha(p.selection_bg, 210),
                                );
                            }
                        }
                    }
                }

                // Paint the text Galley on top of background highlights.
                painter.galley(
                    pos2(text_origin_x, row_y + 2.0),
                    Arc::clone(&chunk_galley.galley),
                    to_color32(p.fg),
                );

                // Optional URL underlines
                if cfg.show_web_addr && chunk_text.contains("://") {
                    for (bs, be, _) in detect_urls(chunk_text) {
                        let cs = chunk_text[..bs].chars().count();
                        let ce = chunk_text[..be].chars().count();
                        let x0 = text_origin_x + col_to_x_from_offsets(char_x, cs, char_width);
                        let x1 = text_origin_x + col_to_x_from_offsets(char_x, ce, char_width);
                        painter.line_segment(
                            [
                                pos2(x0, row_y + line_height - 2.0),
                                pos2(x1, row_y + line_height - 2.0),
                            ],
                            Stroke::new(1.0_f32, to_color32(p.url_fg)),
                        );
                    }
                }

                // Visible EOL badge & Fold indicator on the final chunk of each logical line.
                if is_last_chunk {
                    let line_visual_end = text_origin_x + chunk_galley.line_width();
                    if cfg.show_eol {
                        let eol_label = tab.doc.line_ending.short_name();
                        let pill = Rect::from_min_size(
                            pos2(line_visual_end + 4.0, row_y + 2.0),
                            vec2(eol_label.len() as f32 * 6.5 + 8.0, line_height - 4.0),
                        );
                        painter.rect_stroke(
                            pill,
                            CornerRadius::same(3),
                            Stroke::new(0.8_f32, to_color32(p.whitespace)),
                            egui::StrokeKind::Inside,
                        );
                        painter.text(
                            pill.center(),
                            egui::Align2::CENTER_CENTER,
                            eol_label,
                            FontId::monospace((cfg.font_size * 0.68).max(9.0)),
                            to_color32(p.whitespace),
                        );
                    }

                    if tab.doc.folded_lines.contains(&doc_line) {
                        if let Some(&fold_end) = fold_starts.get(&doc_line) {
                            let hidden_cnt = fold_end.saturating_sub(doc_line);
                            let badge = if cfg.i18n.is_zh() {
                                format!(" ... 折叠 +{hidden_cnt} 行 ")
                            } else if cfg.i18n.is_ru() {
                                format!(" ... +{hidden_cnt} стр. ")
                            } else {
                                format!(" ... +{hidden_cnt} ")
                            };
                            let badge_font = FontId::monospace((cfg.font_size * 0.8).max(10.0));
                            let badge_galley = ui.fonts(|f| {
                                f.layout_no_wrap(badge, badge_font, to_color32(p.accent))
                            });
                            let b_rect = Rect::from_min_size(
                                pos2(line_visual_end + 8.0, row_y + 2.0),
                                vec2(badge_galley.rect.width() + 8.0, line_height - 4.0),
                            );
                            painter.rect_filled(
                                b_rect,
                                CornerRadius::same(4),
                                to_color32_alpha(p.accent, 50),
                            );
                            painter.galley(
                                pos2(
                                    b_rect.left() + 4.0,
                                    b_rect.center().y - badge_galley.rect.height() * 0.5,
                                ),
                                badge_galley,
                                to_color32(p.accent),
                            );
                        }
                    }
                }

                // Render primary caret + all multi-cursor carets + inline CJK IME preedit!
                let blink_on = caret_active_now
                    || ((ui.input(|i| i.time) * 2.0) as i64) % 2 == 0
                    || response.changed();

                for (sel_idx, sel) in all_selections.iter().enumerate() {
                    if sel.head.line != doc_line {
                        continue;
                    }
                    let col = sel.head.col;
                    let belongs_here = if is_last_chunk {
                        col >= chunk_char_start
                    } else {
                        col >= chunk_char_start && col < chunk_char_end
                    };
                    if !belongs_here {
                        continue;
                    }
                    let local_col = col.saturating_sub(chunk_char_start);
                    let caret_x =
                        text_origin_x + col_to_x_from_offsets(char_x, local_col, char_width);

                    if sel_idx == 0 {
                        if has_focus && ui.input(|i| i.focused) {
                            ui.ctx().request_repaint_after(Duration::from_millis(500));
                        }
                        let mut c_rect =
                            Rect::from_min_size(pos2(caret_x, row_y), vec2(2.0, line_height));

                        // Inline CJK IME preedit composition overlay with underline
                        if !tab.ime_preedit.is_empty() {
                            let pre_galley = ui.fonts(|f| {
                                f.layout_no_wrap(
                                    tab.ime_preedit.clone(),
                                    font_id.clone(),
                                    to_color32(p.accent),
                                )
                            });
                            let pre_w = pre_galley.rect.width();
                            let pre_rect = Rect::from_min_size(
                                pos2(caret_x, row_y + 1.0),
                                vec2(pre_w + 4.0, line_height - 2.0),
                            );
                            painter.rect_filled(
                                pre_rect,
                                CornerRadius::same(2),
                                to_color32(p.current_line_bg),
                            );
                            painter.galley(
                                pos2(caret_x + 2.0, row_y + 2.0),
                                pre_galley,
                                to_color32(p.accent),
                            );
                            painter.line_segment(
                                [
                                    pos2(caret_x + 2.0, row_y + line_height - 2.0),
                                    pos2(caret_x + pre_w + 2.0, row_y + line_height - 2.0),
                                ],
                                Stroke::new(1.5_f32, to_color32(p.accent)),
                            );
                            c_rect = Rect::from_min_size(
                                pos2(caret_x + pre_w + 2.0, row_y),
                                vec2(2.0, line_height),
                            );
                        }

                        ime_cursor_rect = Some(c_rect);
                        autocomplete_anchor = Some(pos2(caret_x, row_y + line_height + 2.0));
                    }

                    if blink_on {
                        let draw_x = if sel_idx == 0 {
                            ime_cursor_rect.map_or(caret_x, |r| r.left())
                        } else {
                            caret_x
                        };
                        painter.line_segment(
                            [
                                pos2(draw_x, row_y + 1.0),
                                pos2(draw_x, row_y + line_height - 1.0),
                            ],
                            Stroke::new(2.0_f32, to_color32(p.caret)),
                        );
                    }
                }
            }

            // Report IME cursor rectangle to OS/windowing backend so CJK candidate popup follows caret.
            if has_focus && cfg.allow_keyboard_input {
                if let Some(cursor_rect) = ime_cursor_rect {
                    ui.ctx().output_mut(|o| {
                        o.ime = Some(egui::output::IMEOutput {
                            rect: canvas_rect,
                            cursor_rect,
                        });
                    });
                }
            }

            // 7. Paint sticky Gutter over the left edge (line numbers & markers only on first wrapped chunk).
            painter.rect_filled(gutter_rect, CornerRadius::ZERO, to_color32(p.gutter_bg));
            painter.line_segment(
                [gutter_rect.right_top(), gutter_rect.right_bottom()],
                Stroke::new(1.0_f32, to_color32(p.border)),
            );

            let gx = gutter_rect.left();
            for vis_row in first_row.min(last_row)..last_row {
                let vrow = get_vrow(vis_row, &tab.doc);
                let doc_line = vrow.doc_line;
                if doc_line >= tab.doc.line_count() {
                    continue;
                }
                let row_y = canvas_rect.top() + vis_row as f32 * line_height;

                if !vrow.is_first_chunk {
                    // Subtle wrap continuation dot in gutter
                    painter.text(
                        pos2(gx + bookmark_w + lineno_w - 8.0, row_y + line_height * 0.5),
                        egui::Align2::RIGHT_CENTER,
                        "↪",
                        FontId::monospace((cfg.font_size * 0.8).max(9.0)),
                        to_color32_alpha(p.gutter_fg, 140),
                    );
                    continue;
                }

                // Bookmark dot
                if tab.doc.bookmarks.contains(&doc_line) {
                    painter.circle_filled(
                        pos2(gx + bookmark_w * 0.55, row_y + line_height * 0.5),
                        (line_height * 0.24).clamp(3.5, 5.5),
                        to_color32(p.bookmark_dot),
                    );
                }

                // Line number (1-based)
                let ln_color = if doc_line == cur_line {
                    to_color32(p.accent)
                } else {
                    to_color32(p.gutter_fg)
                };
                painter.text(
                    pos2(gx + bookmark_w + lineno_w - 6.0, row_y + line_height * 0.5),
                    egui::Align2::RIGHT_CENTER,
                    (doc_line + 1).to_string(),
                    FontId::monospace((cfg.font_size * 0.9).max(10.0)),
                    ln_color,
                );

                // Change history bar
                let change_state = tab
                    .doc
                    .line_changes
                    .get(doc_line)
                    .copied()
                    .unwrap_or(LineChangeState::Clean);
                if change_state != LineChangeState::Clean {
                    let bar_col = match change_state {
                        LineChangeState::Modified => to_color32(p.modified_bar),
                        LineChangeState::Saved => to_color32(p.saved_bar),
                        LineChangeState::Clean => Color32::TRANSPARENT,
                    };
                    painter.rect_filled(
                        Rect::from_min_size(
                            pos2(gx + bookmark_w + lineno_w + 1.0, row_y),
                            vec2(3.0, line_height),
                        ),
                        CornerRadius::ZERO,
                        bar_col,
                    );
                }

                // Code fold marker
                if fold_starts.contains_key(&doc_line) {
                    let folded = tab.doc.folded_lines.contains(&doc_line);
                    let marker = if folded { "+" } else { "-" };
                    let box_rect = Rect::from_center_size(
                        pos2(
                            gx + bookmark_w + lineno_w + change_bar_w + fold_w * 0.55,
                            row_y + line_height * 0.5,
                        ),
                        vec2(10.0, 10.0),
                    );
                    painter.rect_stroke(
                        box_rect,
                        CornerRadius::same(2),
                        Stroke::new(0.9_f32, to_color32(p.gutter_fg)),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        box_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        marker,
                        FontId::monospace(9.0),
                        to_color32(p.gutter_fg),
                    );
                }
            }

            // 8. Right-click editor context menu.
            let tr = cfg.i18n;
            response.context_menu(|ui| {
                if ui
                    .button(format!("{}  (Ctrl+Z)", tr.tr("edit.undo")))
                    .clicked()
                {
                    tab.doc.undo();
                    ui.close_menu();
                }
                if ui
                    .button(format!("{}  (Ctrl+Y)", tr.tr("edit.redo")))
                    .clicked()
                {
                    tab.doc.redo();
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(format!("{}  (Ctrl+X)", tr.tr("edit.cut")))
                    .clicked()
                {
                    events.push(EditorContextEvent::Cut);
                    ui.close_menu();
                }
                if ui
                    .button(format!("{}  (Ctrl+C)", tr.tr("edit.copy")))
                    .clicked()
                {
                    events.push(EditorContextEvent::Copy);
                    ui.close_menu();
                }
                if ui
                    .button(format!("{}  (Ctrl+V)", tr.tr("edit.paste")))
                    .clicked()
                {
                    events.push(EditorContextEvent::Paste);
                    ui.close_menu();
                }
                if ui
                    .button(format!("{}  (Ctrl+A)", tr.tr("edit.select_all")))
                    .clicked()
                {
                    tab.doc.select_all();
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .checkbox(&mut tab.doc.read_only, tr.tr("edit.read_only"))
                    .clicked()
                {
                    ui.close_menu();
                }
                ui.separator();
                ui.menu_button(
                    tr.pick("高亮标记选中词", "Mark Selected Word"),
                    |ui| {
                        let word = if !tab.doc.selected_text().is_empty() {
                            tab.doc.selected_text()
                        } else {
                            tab.doc.word_at_cursor().unwrap_or_default()
                        };
                        for (idx, &style) in MarkStyle::USER_STYLES.iter().enumerate() {
                            let style_lbl = if tr.is_zh() {
                                format!("标记颜色 {}", idx + 1)
                            } else if tr.is_ru() {
                                format!("Цвет метки {}", idx + 1)
                            } else {
                                format!("Style Color {}", idx + 1)
                            };
                            if ui.button(style_lbl).clicked() {
                                if !word.is_empty() {
                                    let n = tab.doc.mark_word_occurrences(&word, style);
                                    let msg = if tr.is_zh() {
                                        format!("已标记 {n} 处 '{word}'")
                                    } else if tr.is_ru() {
                                        format!("Помечено {n} совпадений '{word}'")
                                    } else {
                                        format!("Marked {n} occurrences of '{word}'")
                                    };
                                    events.push(EditorContextEvent::Notify(msg));
                                }
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui
                            .button(tr.pick("清除全部标记 (F7)", "Clear All Marks (F7)"))
                            .clicked()
                        {
                            tab.doc.clear_all_marks();
                            ui.close_menu();
                        }
                    },
                );
                if ui
                    .button(tr.pick("切换书签  (Ctrl+F2)", "Toggle Bookmark  (Ctrl+F2)"))
                    .clicked()
                {
                    tab.doc.toggle_bookmark(tab.doc.selection.head.line);
                    ui.close_menu();
                }
                if ui
                    .button(tr.pick("切换行注释  (Ctrl+Q)", "Toggle Line Comment  (Ctrl+Q)"))
                    .clicked()
                {
                    let (lc, _, _) = catalog.comment_delimiters(&tab.doc.language_id);
                    if !tab.doc.toggle_line_comment(&lc) && tab.doc.read_only {
                        events.push(EditorContextEvent::ReadOnlyBlocked);
                    }
                    ui.close_menu();
                }
                ui.separator();
                ui.menu_button(tr.tr("edit.case_ops"), |ui| {
                    if ui
                        .button(tr.pick("全部大写 (UPPERCASE)", "UPPERCASE"))
                        .clicked()
                    {
                        if !tab.doc.convert_case(CaseMode::Uppercase) && tab.doc.read_only {
                            events.push(EditorContextEvent::ReadOnlyBlocked);
                        }
                        ui.close_menu();
                    }
                    if ui
                        .button(tr.pick("全部小写 (lowercase)", "lowercase"))
                        .clicked()
                    {
                        if !tab.doc.convert_case(CaseMode::Lowercase) && tab.doc.read_only {
                            events.push(EditorContextEvent::ReadOnlyBlocked);
                        }
                        ui.close_menu();
                    }
                    if ui
                        .button(tr.pick("单词首字母大写", "Proper Case"))
                        .clicked()
                    {
                        if !tab.doc.convert_case(CaseMode::ProperCase) && tab.doc.read_only {
                            events.push(EditorContextEvent::ReadOnlyBlocked);
                        }
                        ui.close_menu();
                    }
                });
                ui.menu_button(tr.pick("代码格式化", "Format Code"), |ui| {
                    if ui.button(tr.tr("tools.format_json")).clicked() {
                        events.push(EditorContextEvent::FormatJson);
                        ui.close_menu();
                    }
                    if ui.button(tr.tr("tools.format_xml")).clicked() {
                        events.push(EditorContextEvent::FormatXml);
                        ui.close_menu();
                    }
                    if ui.button(tr.tr("tools.format_js")).clicked() {
                        events.push(EditorContextEvent::FormatJs);
                        ui.close_menu();
                    }
                });
            });
        });
    });

    // 9. Floating Word Autocomplete popup anchored right below the primary caret.
    if tab.autocomplete_open && !tab.autocomplete_items.is_empty() && cfg.allow_keyboard_input {
        if let Some(anchor) = autocomplete_anchor {
            let mut chosen_idx: Option<usize> = None;
            egui::Area::new(egui::Id::new(("autocomplete_popup", cfg.pane_id)))
                .order(egui::Order::Foreground)
                .fixed_pos(anchor)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(to_color32(p.panel_bg))
                        .stroke(Stroke::new(1.0_f32, to_color32(p.accent)))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(egui::Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_min_width(180.0);
                            for (idx, item) in tab.autocomplete_items.iter().enumerate() {
                                let selected = idx == tab.autocomplete_selected;
                                let resp = ui.selectable_label(
                                    selected,
                                    RichText::new(item).monospace().size(cfg.font_size * 0.92),
                                );
                                if resp.clicked() {
                                    chosen_idx = Some(idx);
                                }
                            }
                        });
                });
            if let Some(idx) = chosen_idx {
                tab.autocomplete_selected = idx;
                apply_autocomplete(tab, macro_rec);
            }
        }
    }

    events
}

fn refresh_autocomplete(
    tab: &mut TextTabState,
    cfg: &EditorRenderConfig<'_>,
    catalog: &LanguageCatalog,
) {
    if !cfg.enable_autocomplete
        || tab.doc.read_only
        || !tab.doc.selection.is_empty()
        || tab.doc.column_selection.is_some()
        || tab.doc.has_extra_cursors()
    {
        tab.autocomplete_open = false;
        tab.autocomplete_items.clear();
        return;
    }
    if let Some((_, prefix)) = tab.doc.word_prefix_before_cursor() {
        let plen = prefix.chars().count();
        if plen >= 2 {
            let kws = catalog.keywords_for(&tab.doc.language_id);
            let items = tab.doc.autocomplete_candidates(&prefix, kws, 10);
            if !items.is_empty() {
                tab.autocomplete_items = items;
                tab.autocomplete_prefix_len = plen;
                tab.autocomplete_selected = 0;
                tab.autocomplete_open = true;
                return;
            }
        }
    }
    tab.autocomplete_open = false;
    tab.autocomplete_items.clear();
}

fn apply_autocomplete(tab: &mut TextTabState, macro_rec: &mut MacroRecorder) -> bool {
    let Some(choice) = tab
        .autocomplete_items
        .get(tab.autocomplete_selected)
        .cloned()
    else {
        tab.autocomplete_open = false;
        return false;
    };
    let caret = tab.doc.pos_to_char(tab.doc.selection.head);
    let start = caret.saturating_sub(tab.autocomplete_prefix_len);
    let ok = tab.doc.replace_char_range(start, caret, &choice);
    if ok {
        macro_rec.record(MacroAction::InsertText(choice));
    }
    tab.autocomplete_open = false;
    tab.autocomplete_items.clear();
    ok
}

#[allow(clippy::too_many_arguments)]
fn handle_editor_keyboard(
    ui: &Ui,
    tab: &mut TextTabState,
    cfg: &EditorRenderConfig<'_>,
    catalog: &LanguageCatalog,
    macro_rec: &mut MacroRecorder,
    clipboard_fallback: &mut String,
    wrapped_rows: Option<&[VisualRow]>,
    out_events: &mut Vec<EditorContextEvent>,
) {
    let (raw_events, mods) = ui.input(|i| (i.events.clone(), i.modifiers));
    // Suppress stray `Event::Text` emitted alongside Alt+<key> / Ctrl+<key> shortcuts (e.g., Alt+Z).
    let shortcut_mod_held = (mods.alt && !mods.ctrl) || (mods.ctrl && !mods.alt) || mods.command;
    for ev in raw_events {
        match ev {
            Event::Text(text) => {
                if shortcut_mod_held {
                    continue;
                }
                if !text.is_empty() && !text.chars().all(|c| c.is_control()) {
                    tab.ime_preedit.clear();
                    let mut chars = text.chars();
                    let first = chars.next();
                    let is_single = first.is_some() && chars.next().is_none();
                    let ok = if is_single {
                        tab.doc
                            .insert_char_auto_pair(first.unwrap_or(' '), cfg.auto_close_brackets)
                    } else {
                        tab.doc.insert_text(&text)
                    };
                    if ok {
                        macro_rec.record(MacroAction::InsertText(text.clone()));
                        tab.scroll_to_line = Some(tab.doc.selection.head.line);
                        if text.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            refresh_autocomplete(tab, cfg, catalog);
                        } else {
                            tab.autocomplete_open = false;
                        }
                    } else if tab.doc.read_only {
                        out_events.push(EditorContextEvent::ReadOnlyBlocked);
                    }
                }
            }
            Event::Ime(ImeEvent::Enabled) => {}
            Event::Ime(ImeEvent::Preedit(pre)) => {
                tab.ime_preedit = pre;
                tab.autocomplete_open = false;
            }
            Event::Ime(ImeEvent::Commit(text)) => {
                tab.ime_preedit.clear();
                if !text.is_empty() {
                    if tab.doc.insert_text(&text) {
                        macro_rec.record(MacroAction::InsertText(text));
                        tab.scroll_to_line = Some(tab.doc.selection.head.line);
                    } else if tab.doc.read_only {
                        out_events.push(EditorContextEvent::ReadOnlyBlocked);
                    }
                }
            }
            Event::Ime(ImeEvent::Disabled) => {
                tab.ime_preedit.clear();
            }
            Event::Paste(text) => {
                tab.autocomplete_open = false;
                if !text.is_empty() {
                    if tab.doc.insert_text(&text) {
                        *clipboard_fallback = text;
                        macro_rec.record(MacroAction::Paste);
                        tab.scroll_to_line = Some(tab.doc.selection.head.line);
                    } else if tab.doc.read_only {
                        out_events.push(EditorContextEvent::ReadOnlyBlocked);
                    }
                }
            }
            Event::Copy => {
                out_events.push(EditorContextEvent::Copy);
            }
            Event::Cut => {
                out_events.push(EditorContextEvent::Cut);
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                handle_key_press(
                    key,
                    modifiers,
                    tab,
                    cfg,
                    catalog,
                    macro_rec,
                    wrapped_rows,
                    out_events,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_key_press(
    key: Key,
    mods: Modifiers,
    tab: &mut TextTabState,
    cfg: &EditorRenderConfig<'_>,
    catalog: &LanguageCatalog,
    macro_rec: &mut MacroRecorder,
    wrapped_rows: Option<&[VisualRow]>,
    out_events: &mut Vec<EditorContextEvent>,
) {
    let shift = mods.shift;
    let ctrl = mods.ctrl || mods.command;

    // Autocomplete keyboard navigation intercepts Up/Down/Tab/Enter/Escape.
    if tab.autocomplete_open && !tab.autocomplete_items.is_empty() && !ctrl && !mods.alt {
        match key {
            Key::ArrowDown => {
                tab.autocomplete_selected =
                    (tab.autocomplete_selected + 1) % tab.autocomplete_items.len();
                return;
            }
            Key::ArrowUp => {
                tab.autocomplete_selected = if tab.autocomplete_selected == 0 {
                    tab.autocomplete_items.len() - 1
                } else {
                    tab.autocomplete_selected - 1
                };
                return;
            }
            Key::Tab | Key::Enter => {
                apply_autocomplete(tab, macro_rec);
                return;
            }
            Key::Escape => {
                tab.autocomplete_open = false;
                return;
            }
            _ => {}
        }
    }

    // Ctrl+Space explicitly triggers autocomplete popup.
    if ctrl && key == Key::Space {
        refresh_autocomplete(tab, cfg, catalog);
        return;
    }

    if key == Key::Escape {
        tab.autocomplete_open = false;
        tab.doc.clear_extra_cursors();
        tab.doc.column_selection = None;
        return;
    }

    // Ignore Ctrl/Alt global shortcut combos handled by app.rs.
    if mods.alt
        && !matches!(
            key,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
        )
    {
        return;
    }
    if ctrl
        && !matches!(
            key,
            Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::Backspace | Key::Delete
        )
    {
        return;
    }

    match key {
        Key::Enter => {
            tab.autocomplete_open = false;
            if tab.doc.insert_newline(cfg.auto_indent) {
                macro_rec.record(MacroAction::Newline);
                tab.scroll_to_line = Some(tab.doc.selection.head.line);
            } else if tab.doc.read_only {
                out_events.push(EditorContextEvent::ReadOnlyBlocked);
            }
        }
        Key::Backspace => {
            let ok = tab.doc.backspace_smart(cfg.auto_close_brackets);
            if ok {
                macro_rec.record(MacroAction::Backspace);
                if tab.autocomplete_open {
                    refresh_autocomplete(tab, cfg, catalog);
                }
            } else if tab.doc.read_only {
                out_events.push(EditorContextEvent::ReadOnlyBlocked);
            }
        }
        Key::Delete => {
            tab.autocomplete_open = false;
            if tab.doc.delete_forward() {
                macro_rec.record(MacroAction::DeleteForward);
            } else if tab.doc.read_only {
                out_events.push(EditorContextEvent::ReadOnlyBlocked);
            }
        }
        Key::Tab => {
            tab.autocomplete_open = false;
            if tab.doc.read_only {
                out_events.push(EditorContextEvent::ReadOnlyBlocked);
                return;
            }
            if shift {
                let line = tab.doc.selection.head.line;
                let text = tab.doc.line_text(line);
                if text.starts_with('\t') {
                    let start = tab.doc.rope().line_to_char(line);
                    tab.doc.replace_char_range(start, start + 1, "");
                } else {
                    let spaces = text
                        .chars()
                        .take(cfg.tab_width)
                        .take_while(|c| *c == ' ')
                        .count();
                    if spaces > 0 {
                        let start = tab.doc.rope().line_to_char(line);
                        tab.doc.replace_char_range(start, start + spaces, "");
                    }
                }
            } else {
                let s = if cfg.replace_tab_with_spaces {
                    " ".repeat(cfg.tab_width.max(1))
                } else {
                    "\t".into()
                };
                tab.doc.insert_text(&s);
                macro_rec.record(MacroAction::Tab);
            }
        }
        Key::ArrowLeft => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let cur = tab.doc.pos_to_char(tab.doc.selection.head);
            let target = if ctrl {
                tab.doc.prev_word_char(cur)
            } else {
                cur.saturating_sub(1)
            };
            let pos = tab.doc.char_to_pos(target);
            tab.doc.set_cursor(pos, shift);
            macro_rec.record(MacroAction::MoveLeft { extend: shift });
        }
        Key::ArrowRight => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let cur = tab.doc.pos_to_char(tab.doc.selection.head);
            let target = if ctrl {
                tab.doc.next_word_char(cur)
            } else {
                (cur + 1).min(tab.doc.len_chars())
            };
            let pos = tab.doc.char_to_pos(target);
            tab.doc.set_cursor(pos, shift);
            macro_rec.record(MacroAction::MoveRight { extend: shift });
        }
        Key::ArrowUp => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let p = tab.doc.selection.head;
            let next_pos = if let Some(rows) = wrapped_rows {
                move_visual_row(rows, p, -1)
            } else {
                Position::new(p.line.saturating_sub(1), p.col)
            };
            tab.doc.set_cursor(next_pos, shift);
            macro_rec.record(MacroAction::MoveUp { extend: shift });
        }
        Key::ArrowDown => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let p = tab.doc.selection.head;
            let next_pos = if let Some(rows) = wrapped_rows {
                move_visual_row(rows, p, 1)
            } else {
                let max_line = tab.doc.line_count().saturating_sub(1);
                Position::new((p.line + 1).min(max_line), p.col)
            };
            tab.doc.set_cursor(next_pos, shift);
            macro_rec.record(MacroAction::MoveDown { extend: shift });
        }
        Key::Home => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let target = if ctrl {
                Position::new(0, 0)
            } else {
                Position::new(tab.doc.selection.head.line, 0)
            };
            tab.doc.set_cursor(target, shift);
            macro_rec.record(MacroAction::MoveLineStart { extend: shift });
        }
        Key::End => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let target = if ctrl {
                let last = tab.doc.line_count().saturating_sub(1);
                Position::new(last, tab.doc.line_len_chars(last))
            } else {
                let line = tab.doc.selection.head.line;
                Position::new(line, tab.doc.line_len_chars(line))
            };
            tab.doc.set_cursor(target, shift);
            macro_rec.record(MacroAction::MoveLineEnd { extend: shift });
        }
        Key::PageUp => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let p = tab.doc.selection.head;
            let next = p.line.saturating_sub(25);
            tab.doc.set_cursor(Position::new(next, p.col), shift);
            tab.scroll_to_line = Some(next);
        }
        Key::PageDown => {
            tab.autocomplete_open = false;
            tab.doc.clear_extra_cursors();
            let p = tab.doc.selection.head;
            let next = (p.line + 25).min(tab.doc.line_count().saturating_sub(1));
            tab.doc.set_cursor(Position::new(next, p.col), shift);
            tab.scroll_to_line = Some(next);
        }
        _ => {}
    }
}

/// Move cursor up (`delta = -1`) or down (`delta = 1`) by one wrapped visual row.
fn move_visual_row(rows: &[VisualRow], cur: Position, delta: isize) -> Position {
    if rows.is_empty() {
        return cur;
    }
    let idx = rows
        .iter()
        .position(|r| {
            r.doc_line == cur.line
                && cur.col >= r.char_start
                && (cur.col < r.char_end || r.char_end == cur.col)
        })
        .or_else(|| rows.iter().position(|r| r.doc_line == cur.line))
        .unwrap_or(0);
    let local_col = cur.col.saturating_sub(rows[idx].char_start);
    let target_idx = if delta < 0 {
        idx.saturating_sub((-delta) as usize)
    } else {
        (idx + delta as usize).min(rows.len() - 1)
    };
    let target = rows[target_idx];
    let target_col = (target.char_start + local_col).min(target.char_end);
    Position::new(target.doc_line, target_col)
}

fn is_cjk_opening_punct(ch: char) -> bool {
    matches!(
        ch,
        '（' | '《' | '【' | '「' | '『' | '〈' | '〔' | '“' | '‘'
    )
}

fn is_cjk_closing_punct(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '）'
            | '》'
            | '】'
            | '」'
            | '』'
            | '〉'
            | '〕'
            | '”'
            | '’'
    )
}

/// Split a single logical line into wrapped `(char_start, char_end)` slices fitting `wrap_cols`
/// display columns (accounting for tabs, word boundaries, and double-width CJK characters).
fn wrap_line_chunks(line: &str, wrap_cols: usize, tab_width: usize) -> Vec<(usize, usize)> {
    let max_cols = wrap_cols.max(8);
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![(0, 0)];
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let mut width = 0usize;
        let mut end = start;
        let mut last_break: Option<(usize, usize)> = None;
        while end < chars.len() {
            let ch = chars[end];
            let cw = char_display_width(ch, tab_width);
            if width + cw > max_cols && end > start {
                break;
            }
            width += cw;
            let next_is_closing = chars
                .get(end + 1)
                .is_some_and(|&nc| is_cjk_closing_punct(nc));
            if ch.is_ascii_whitespace()
                || (!ch.is_ascii()
                    && is_wide_cjk(ch)
                    && !is_cjk_opening_punct(ch)
                    && !next_is_closing)
            {
                last_break = Some((end + 1, width));
            }
            end += 1;
        }
        if end < chars.len() {
            if let Some((brk, brk_w)) = last_break {
                if brk > start {
                    let use_break = if brk_w * 2 >= max_cols {
                        true
                    } else {
                        let mut tok_w = 0usize;
                        let mut j = brk;
                        while j < chars.len()
                            && !chars[j].is_ascii_whitespace()
                            && !is_wide_cjk(chars[j])
                        {
                            tok_w += char_display_width(chars[j], tab_width);
                            if tok_w > max_cols {
                                break;
                            }
                            j += 1;
                        }
                        tok_w <= max_cols
                    };
                    if use_break {
                        end = brk;
                    }
                }
            }
        }
        if end == start {
            end = (start + 1).min(chars.len());
        }
        chunks.push((start, end));
        start = end;
    }
    chunks
}

/// Slice a `&str` by char indices `[char_start..char_end]` safely.
fn slice_chars(s: &str, char_start: usize, char_end: usize) -> &str {
    if char_start >= char_end {
        return "";
    }
    let mut byte_start = s.len();
    let mut byte_end = s.len();
    for (ci, (bi, _)) in s.char_indices().enumerate() {
        if ci == char_start {
            byte_start = bi;
        }
        if ci == char_end {
            byte_end = bi;
            break;
        }
    }
    if byte_start > byte_end {
        ""
    } else {
        &s[byte_start..byte_end]
    }
}

/// Clip logical-line syntax spans onto a wrapped chunk's byte coordinate space.
fn slice_spans_for_chunk(
    full_line: &str,
    spans: &[HighlightSpan],
    char_start: usize,
    char_end: usize,
) -> Vec<HighlightSpan> {
    if spans.is_empty() || char_start >= char_end {
        return Vec::new();
    }
    if char_start == 0 {
        let byte_end = char_to_byte_offset(full_line, char_end);
        if byte_end >= full_line.len() {
            return spans.to_vec();
        }
        return spans
            .iter()
            .filter_map(|sp| {
                let s = sp.byte_start.min(byte_end);
                let e = sp.byte_end.min(byte_end);
                (s < e).then_some(HighlightSpan {
                    byte_start: s,
                    byte_end: e,
                    kind: sp.kind,
                })
            })
            .collect();
    }
    let b_start = char_to_byte_offset(full_line, char_start);
    let b_end = char_to_byte_offset(full_line, char_end);
    spans
        .iter()
        .filter_map(|sp| {
            let s = sp.byte_start.max(b_start).min(b_end);
            let e = sp.byte_end.max(b_start).min(b_end);
            (s < e).then_some(HighlightSpan {
                byte_start: s - b_start,
                byte_end: e - b_start,
                kind: sp.kind,
            })
        })
        .collect()
}

fn char_to_byte_offset(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(bi, _)| bi)
}

fn sync_doc_caches(tab: &mut TextTabState) {
    let edit_events = tab.doc.drain_edit_events();
    if !edit_events.is_empty() {
        let mut min_dirty_line = usize::MAX;
        for ev in &edit_events {
            min_dirty_line = min_dirty_line.min(ev.start_line);
            adjust_char_ranges_for_edit(
                &mut tab.find_matches,
                ev.start_char,
                ev.old_end_char,
                ev.new_len_chars,
            );
            tab.fold_dirty = true;
        }
        if min_dirty_line != usize::MAX {
            tab.invalidate_from_line(min_dirty_line);
        }
        tab.last_edit_instant = Some(Instant::now());
        tab.cached_revision = tab.doc.revision();
    } else if tab.cached_revision != tab.doc.revision() {
        // Fallback if revision bumped externally (e.g., reload from disk).
        tab.invalidate_caches();
        tab.cached_revision = tab.doc.revision();
    }
}

#[allow(clippy::too_many_arguments)]
fn get_or_layout_chunk(
    ui: &Ui,
    tab: &mut TextTabState,
    doc_line: usize,
    line_text: &str,
    chunk_char_start: usize,
    chunk_char_end: usize,
    spans_override: Option<&[HighlightSpan]>,
    cfg: &EditorRenderConfig<'_>,
    syntax: &SyntaxEngine,
    catalog: &LanguageCatalog,
    font_id: &FontId,
    wrap_cols: usize,
) -> CachedGalley {
    let font_size_bits = cfg.font_size.to_bits();
    let pixels_per_point_bits = ui.ctx().pixels_per_point().to_bits();
    let expected_char_len = chunk_char_end.saturating_sub(chunk_char_start);
    let cache_key = (doc_line, chunk_char_start);

    if let Some(entry) = tab.galley_cache.get(&cache_key).filter(|e| {
        e.matches(
            cfg.theme.id,
            font_size_bits,
            pixels_per_point_bits,
            cfg.show_spaces,
            cfg.tab_width,
            wrap_cols,
            Some(expected_char_len),
        )
    }) {
        return entry.clone();
    }

    let chunk_text = slice_chars(line_text, chunk_char_start, chunk_char_end);
    let chunk_char_len = chunk_text.chars().count();
    let owned_spans;
    let line_spans: &[HighlightSpan] = if let Some(sp) = spans_override {
        sp
    } else if tab.disable_syntax_for_perf {
        &[]
    } else {
        owned_spans = tab.syntax_cache.get_or_highlight(
            doc_line,
            |ln| tab.doc.line_text(ln),
            &tab.doc.language_id,
            syntax,
            catalog,
        );
        &owned_spans
    };

    let chunk_spans =
        slice_spans_for_chunk(line_text, line_spans, chunk_char_start, chunk_char_end);
    let job = build_line_layout_job(
        chunk_text,
        &chunk_spans,
        cfg,
        font_id,
        to_color32(cfg.theme.palette.whitespace),
    );
    let galley = ui.fonts(|f| f.layout_job(job));
    let char_x = compute_char_x_offsets(chunk_text, &galley, cfg.tab_width);
    let cached = CachedGalley {
        theme_id: cfg.theme.id,
        font_size_bits,
        pixels_per_point_bits,
        show_spaces: cfg.show_spaces,
        tab_width: cfg.tab_width,
        wrap_cols,
        chunk_char_len,
        galley,
        char_x,
    };
    tab.galley_cache.insert(cache_key, cached.clone());
    cached
}

fn build_line_layout_job(
    line: &str,
    spans: &[HighlightSpan],
    cfg: &EditorRenderConfig<'_>,
    font_id: &FontId,
    ws_color: Color32,
) -> LayoutJob {
    let mut job = LayoutJob {
        break_on_newline: false,
        ..Default::default()
    };
    let p = &cfg.theme.palette;
    let default_fg = to_color32(p.fg);
    let make_format = |color: Color32| TextFormat {
        font_id: font_id.clone(),
        color,
        valign: Align::Center,
        ..Default::default()
    };

    let push_segment = |job: &mut LayoutJob, seg: &str, color: Color32| {
        if seg.is_empty() {
            return;
        }
        if !cfg.show_spaces && !seg.contains('\t') {
            job.append(seg, 0.0, make_format(color));
            return;
        }
        let mut buf = String::new();
        for ch in seg.chars() {
            if ch == '\t' {
                if !buf.is_empty() {
                    job.append(&buf, 0.0, make_format(color));
                    buf.clear();
                }
                let tab_vis = if cfg.show_spaces {
                    let mut s = String::from("→");
                    for _ in 1..cfg.tab_width.max(1) {
                        s.push(' ');
                    }
                    s
                } else {
                    " ".repeat(cfg.tab_width.max(1))
                };
                job.append(
                    &tab_vis,
                    0.0,
                    make_format(if cfg.show_spaces { ws_color } else { color }),
                );
            } else if ch == ' ' && cfg.show_spaces {
                if !buf.is_empty() {
                    job.append(&buf, 0.0, make_format(color));
                    buf.clear();
                }
                job.append("·", 0.0, make_format(ws_color));
            } else {
                buf.push(ch);
            }
        }
        if !buf.is_empty() {
            job.append(&buf, 0.0, make_format(color));
        }
    };

    if spans.is_empty() {
        push_segment(&mut job, line, default_fg);
    } else {
        // Emit every byte of `line` contiguously with zero gaps or overlaps so glyph indices
        // stay strictly 1:1 (or 1:tab_width for '\t') with `line.chars()`.
        let mut cursor = 0usize;
        for sp in spans {
            let s = sp.byte_start.max(cursor).min(line.len());
            let e = sp.byte_end.max(s).min(line.len());
            if s > cursor && line.is_char_boundary(cursor) && line.is_char_boundary(s) {
                push_segment(&mut job, &line[cursor..s], default_fg);
                cursor = s;
            }
            if s < e && line.is_char_boundary(s) && line.is_char_boundary(e) {
                let color = to_color32(sp.kind.color(p));
                push_segment(&mut job, &line[s..e], color);
                cursor = e;
            }
        }
        if cursor < line.len() && line.is_char_boundary(cursor) {
            push_segment(&mut job, &line[cursor..], default_fg);
        }
    }
    job
}

/// Extract exact rendered X offsets (in points, relative to line text origin) for every logical
/// character boundary `0..=chunk_text.chars().count()` directly from the laid-out `egui::Galley`.
fn compute_char_x_offsets(chunk_text: &str, galley: &egui::Galley, tab_width: usize) -> Arc<[f32]> {
    let char_count = chunk_text.chars().count();
    let mut offsets = Vec::with_capacity(char_count + 1);
    let tab_glyphs = tab_width.max(1);

    if let Some(row) = galley.rows.first() {
        let mut g_idx = 0usize;
        let mut prev_x = 0.0_f32;
        for ch in chunk_text.chars() {
            let x = row.x_offset(g_idx).max(prev_x);
            offsets.push(x);
            prev_x = x;
            g_idx += if ch == '\t' { tab_glyphs } else { 1 };
        }
        offsets.push(row.x_offset(g_idx).max(prev_x));
    } else {
        offsets.resize(char_count + 1, 0.0);
    }

    Arc::from(offsets)
}

/// Map a logical character column in a visual chunk to its exact X offset relative to
/// `text_origin_x`. Columns beyond the chunk end (e.g., virtual newline selection) extend
/// linearly using `fallback_char_width`.
fn col_to_x_from_offsets(offsets: &[f32], col: usize, fallback_char_width: f32) -> f32 {
    if let Some(&x) = offsets.get(col) {
        x
    } else if let Some(&last_x) = offsets.last() {
        let extra = col.saturating_sub(offsets.len().saturating_sub(1));
        last_x + extra as f32 * fallback_char_width
    } else {
        col as f32 * fallback_char_width
    }
}

/// Map a local X coordinate (relative to `text_origin_x`) to the nearest logical character
/// boundary using binary search over the exact `Galley`-derived glyph X offsets.
fn x_to_char_col_from_offsets(offsets: &[f32], local_x: f32) -> usize {
    let char_count = offsets.len().saturating_sub(1);
    if char_count == 0 || local_x <= offsets[0] {
        return 0;
    }
    if local_x >= offsets[char_count] {
        return char_count;
    }
    let right = offsets.partition_point(|&x| x <= local_x);
    let left = right.saturating_sub(1);
    let mid = (offsets[left] + offsets[right]) * 0.5;
    if local_x < mid {
        left
    } else {
        right
    }
}

/// Resolve an indentation guide visual column into exact X coordinates using leading whitespace
/// glyph offsets.
fn indent_col_to_x(
    line: &str,
    target_vcol: usize,
    tab_width: usize,
    char_x: &[f32],
    fallback_char_width: f32,
) -> f32 {
    let mut vis = 0usize;
    for (ci, ch) in line.chars().enumerate() {
        if vis == target_vcol {
            return col_to_x_from_offsets(char_x, ci, fallback_char_width);
        }
        let cw = match ch {
            '\t' => tab_width.max(1),
            ' ' => 1,
            _ => break,
        };
        if vis + cw > target_vcol {
            let x0 = col_to_x_from_offsets(char_x, ci, fallback_char_width);
            let x1 = col_to_x_from_offsets(char_x, ci + 1, fallback_char_width);
            let frac = (target_vcol - vis) as f32 / cw as f32;
            return x0 + (x1 - x0) * frac;
        }
        vis += cw;
    }
    target_vcol as f32 * fallback_char_width
}

#[allow(clippy::too_many_arguments)]
fn paint_char_range_highlights(
    painter: &egui::Painter,
    char_x: &[f32],
    chunk_abs_start: usize,
    chunk_abs_end: usize,
    ranges: &[(usize, usize)],
    text_origin_x: f32,
    row_y: f32,
    line_height: f32,
    fallback_char_width: f32,
    color: Color32,
) {
    let idx = ranges.partition_point(|&(_, end)| end <= chunk_abs_start);
    for &(rs, re) in &ranges[idx..] {
        if rs >= chunk_abs_end {
            break;
        }
        let c0 = rs.saturating_sub(chunk_abs_start);
        let c1 = re.min(chunk_abs_end).saturating_sub(chunk_abs_start);
        if c1 > c0 {
            let x0 = text_origin_x + col_to_x_from_offsets(char_x, c0, fallback_char_width);
            let x1 = text_origin_x + col_to_x_from_offsets(char_x, c1, fallback_char_width);
            painter.rect_filled(
                Rect::from_min_max(pos2(x0, row_y + 1.0), pos2(x1, row_y + line_height - 1.0)),
                CornerRadius::same(2),
                color,
            );
        }
    }
}

fn char_display_width(ch: char, tab_width: usize) -> usize {
    if ch == '\t' {
        tab_width.max(1)
    } else if !ch.is_ascii() && is_wide_cjk(ch) {
        2
    } else {
        1
    }
}

fn is_wide_cjk(ch: char) -> bool {
    let u = ch as u32;
    matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0x20000..=0x2FFFD
    )
}

fn leading_visual_cols(line: &str, tab_width: usize) -> usize {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| char_display_width(c, tab_width))
        .sum()
}

fn select_word_at(doc: &mut ndd_core::Document, pos: Position) {
    let line = doc.line_text(pos.line);
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return;
    }
    let idx = pos.col.min(chars.len().saturating_sub(1));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if !is_word(chars[idx]) {
        doc.selection = Selection {
            anchor: Position::new(pos.line, idx),
            head: Position::new(pos.line, (idx + 1).min(chars.len())),
        };
        return;
    }
    let mut s = idx;
    while s > 0 && is_word(chars[s - 1]) {
        s -= 1;
    }
    let mut e = idx + 1;
    while e < chars.len() && is_word(chars[e]) {
        e += 1;
    }
    doc.selection = Selection {
        anchor: Position::new(pos.line, s),
        head: Position::new(pos.line, e),
    };
}

fn url_at_col(line: &str, char_col: usize) -> Option<String> {
    for (bs, be, url) in detect_urls(line) {
        let cs = line[..bs].chars().count();
        let ce = line[..be].chars().count();
        if char_col >= cs && char_col <= ce {
            return Some(url);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use ndd_core::Document;
    use ndd_syntax::{ThemeId, TokenKind};

    #[test]
    fn visual_word_wrap_ascii_and_cjk() {
        let chunks = wrap_line_chunks("hello world rust editor", 12, 4);
        assert!(chunks.len() >= 2);
        assert_eq!(
            slice_chars("hello world rust editor", chunks[0].0, chunks[0].1),
            "hello world "
        );

        // CJK chars occupy 2 columns each -> 6 chars = 12 cols
        let cjk = "你好世界测试文本长行";
        let cjk_chunks = wrap_line_chunks(cjk, 10, 4);
        assert!(cjk_chunks.len() >= 2);
        assert_eq!(cjk_chunks[0], (0, 5));

        // ASCII prefix followed by long CJK text must NOT strand the short ASCII prefix alone
        // and must avoid breaking directly before CJK closing punctuation.
        let mixed = "/// 超长行自动折行测试：开启自动换行（Alt+Z）后，继续文本";
        let mixed_chunks = wrap_line_chunks(mixed, 24, 4);
        assert!(mixed_chunks.len() >= 2);
        let first = slice_chars(mixed, mixed_chunks[0].0, mixed_chunks[0].1);
        assert!(
            first.starts_with("/// 超长行"),
            "got first chunk: {first:?}"
        );
        assert!(
            first.ends_with('：'),
            "expected punctuation to stay on row 1: {first:?}"
        );
    }

    #[test]
    fn cjk_non_double_width_hit_test_and_selection_alignment() {
        // Reproduces Windows Cascadia Mono (8.4px ASCII) + Microsoft YaHei (14.0px CJK, NOT 2*8.4)
        // on the exact line reported in issue #4.
        let line = "顶会/顶刊研究标准：本项目以发表顶会/顶刊论文为目标。方法设计必须坚持简洁";
        let mut offsets = Vec::with_capacity(line.chars().count() + 1);
        let mut x = 0.0_f32;
        offsets.push(x);
        for ch in line.chars() {
            x += if ch.is_ascii() { 8.4 } else { 14.0 };
            offsets.push(x);
        }

        // Every character's left half snaps to its left boundary and right half to its right boundary
        // (zero drift and never splits a character in half).
        let char_count = line.chars().count();
        for i in 0..char_count {
            let x0 = offsets[i];
            let x1 = offsets[i + 1];
            assert_eq!(
                x_to_char_col_from_offsets(&offsets, x0 + (x1 - x0) * 0.25),
                i
            );
            assert_eq!(
                x_to_char_col_from_offsets(&offsets, x0 + (x1 - x0) * 0.75),
                i + 1
            );
            assert!((col_to_x_from_offsets(&offsets, i, 8.4) - x0).abs() < 1e-4);
        }

        // Visually dragging across "方法设计必须坚" selects exactly "方法设计必须坚" (not "为目标。方").
        let target = "方法设计必须坚";
        let target_byte_start = line.find(target).unwrap();
        let target_char_start = line[..target_byte_start].chars().count();
        let target_char_end = target_char_start + target.chars().count();
        let drag_start_col = x_to_char_col_from_offsets(&offsets, offsets[target_char_start] + 1.0);
        let drag_end_col = x_to_char_col_from_offsets(&offsets, offsets[target_char_end] - 1.0);
        assert_eq!(slice_chars(line, drag_start_col, drag_end_col), target);

        // Zero-width combining mark keeps offsets monotonic and binary search exact.
        let zw_offsets = [0.0_f32, 8.0, 8.0, 16.0];
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, -5.0), 0);
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, 2.0), 0);
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, 6.0), 1);
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, 10.0), 2);
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, 14.0), 3);
        assert_eq!(x_to_char_col_from_offsets(&zw_offsets, 99.0), 3);

        // Virtual column past EOL extends cleanly with fallback width.
        let eol_x = *offsets.last().unwrap();
        assert!(
            (col_to_x_from_offsets(&offsets, char_count + 1, 8.4) - (eol_x + 8.4)).abs() < 1e-4
        );
    }

    #[test]
    fn galley_offsets_align_with_tabs_whitespace_and_gapped_spans() {
        let ctx = egui::Context::default();
        let theme = Theme::builtin(ThemeId::Default);
        let line = "\t  fn demo() /* 中文注释 */";
        let font_id = FontId::monospace(14.0);

        // Intentionally supply spans with a gap and trailing uncovered bytes to ensure
        // `build_line_layout_job` preserves exact 1:1 / 1:tab_width glyph correspondence.
        let fn_start = line.find("fn").unwrap();
        let spans = vec![HighlightSpan {
            byte_start: fn_start,
            byte_end: fn_start + 2,
            kind: TokenKind::Keyword,
        }];

        for show_spaces in [false, true] {
            let cfg = EditorRenderConfig {
                theme: &theme,
                i18n: I18n::new(ndd_config::UiLanguage::English),
                font_size: 14.0,
                tab_width: 4,
                replace_tab_with_spaces: false,
                auto_indent: true,
                auto_close_brackets: false,
                enable_autocomplete: false,
                word_wrap: false,
                show_spaces,
                show_eol: false,
                show_indent_guide: true,
                show_web_addr: false,
                allow_keyboard_input: true,
                pane_id: "test_offsets",
            };

            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let job = build_line_layout_job(
                    line,
                    &spans,
                    &cfg,
                    &font_id,
                    to_color32(theme.palette.whitespace),
                );
                let galley = ctx.fonts(|f| f.layout_job(job));
                assert_eq!(galley.rows.len(), 1);

                let char_x = compute_char_x_offsets(line, &galley, cfg.tab_width);
                let char_count = line.chars().count();
                assert_eq!(char_x.len(), char_count + 1);
                assert!(char_x.windows(2).all(|w| w[0] <= w[1]));

                // Verify every character boundary matches the exact glyph X in `galley.rows[0]`.
                let row = &galley.rows[0];
                let mut g_idx = 0usize;
                for (ci, ch) in line.chars().enumerate() {
                    assert!(
                        (char_x[ci] - row.x_offset(g_idx)).abs() < 1e-4,
                        "mismatch at char {ci} ({ch:?}), show_spaces={show_spaces}"
                    );
                    g_idx += if ch == '\t' { cfg.tab_width } else { 1 };
                }
                assert!((char_x[char_count] - row.x_offset(g_idx)).abs() < 1e-4);

                // Leading tab (4 cols) + 2 spaces: indent guide at visual col 4 must sit exactly at char index 1.
                let guide_x = indent_col_to_x(line, 4, cfg.tab_width, &char_x, 8.0);
                assert!((guide_x - char_x[1]).abs() < 1e-4);

                // Empty line yields a single [0.0] offset.
                let empty_job = build_line_layout_job(
                    "",
                    &[],
                    &cfg,
                    &font_id,
                    to_color32(theme.palette.whitespace),
                );
                let empty_galley = ctx.fonts(|f| f.layout_job(empty_job));
                let empty_x = compute_char_x_offsets("", &empty_galley, cfg.tab_width);
                assert_eq!(empty_x.as_ref(), &[0.0_f32]);

                // Invisible chars ('\r' and ZWSP '\u{200B}') still emit zero-advance glyphs in epaint 0.31
                // so subsequent characters stay strictly aligned without 1-char drift.
                let inv_line = "ab\rcd\u{200B}ef";
                let inv_job = build_line_layout_job(
                    inv_line,
                    &[],
                    &cfg,
                    &font_id,
                    to_color32(theme.palette.whitespace),
                );
                let inv_galley = ctx.fonts(|f| f.layout_job(inv_job));
                let inv_x = compute_char_x_offsets(inv_line, &inv_galley, cfg.tab_width);
                let inv_row = &inv_galley.rows[0];
                assert_eq!(inv_x.len(), inv_line.chars().count() + 1);
                for ci in 0..inv_line.chars().count() {
                    assert!((inv_x[ci] - inv_row.x_offset(ci)).abs() < 1e-4);
                }
            });
        }
    }

    #[test]
    fn headless_editor_drag_selection_and_click_snap_match_galley_glyphs() {
        let ctx = egui::Context::default();
        // Put proportional Ubuntu-Light first in Monospace so glyphs have strongly non-uniform
        // widths (mirroring Windows Cascadia Mono + Microsoft YaHei width mismatch deterministically).
        let mut fonts = egui::FontDefinitions::default();
        if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            mono.insert(0, "Ubuntu-Light".to_owned());
        }
        ctx.set_fonts(fonts);

        let theme = Theme::builtin(ThemeId::Default);
        let syntax = SyntaxEngine::new();
        let catalog = LanguageCatalog::new();
        let mut macro_rec = MacroRecorder::default();
        let mut clipboard_fallback = String::new();

        let line0 = "iiiiii/WWWWW/目标。方法设计必须坚持简洁/iiiiii";
        let line1 = "严格遵守标准学术实验流程与受控对照原则";
        let doc = Document::from_text("test.txt", &format!("{line0}\n{line1}"), "txt");
        let mut tab = TextTabState::new(doc, true);

        let cfg = EditorRenderConfig {
            theme: &theme,
            i18n: I18n::new(ndd_config::UiLanguage::Chinese),
            font_size: 16.0,
            tab_width: 4,
            replace_tab_with_spaces: false,
            auto_indent: true,
            auto_close_brackets: false,
            enable_autocomplete: false,
            word_wrap: false,
            show_spaces: false,
            show_eol: false,
            show_indent_guide: false,
            show_web_addr: false,
            allow_keyboard_input: true,
            pane_id: "test_drag",
        };

        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 400.0));
        let mut text_origin_x = 0.0_f32;
        let mut row0_y = 0.0_f32;
        let mut line_h = 0.0_f32;

        // Warm-up frames to populate the cached Galleys and learn exact canvas origin.
        for frame_i in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(frame_i as f64 * 0.016),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let font_id = FontId::monospace(cfg.font_size);
                        let char_w = ui.fonts(|f| f.glyph_width(&font_id, 'M')).max(6.0);
                        let gutter_w = 18.0 + (3.0 * char_w + 14.0) + 4.0 + 16.0 + 6.0;
                        text_origin_x = ui.min_rect().left() + gutter_w + 8.0;
                        row0_y = ui.min_rect().top();
                        line_h = (cfg.font_size * 1.45).round().max(16.0);
                        render_code_editor(
                            ui,
                            &mut tab,
                            &cfg,
                            &syntax,
                            &catalog,
                            &mut macro_rec,
                            &mut clipboard_fallback,
                        );
                    });
            });
        }

        // Read the exact rendered glyph X boundaries from the cached Galley for line 0.
        let cached0 = tab
            .galley_cache
            .get(&(0, 0))
            .expect("line 0 galley must be cached")
            .clone();
        // Verify proportional non-uniform glyph widths were genuinely exercised ("iiiiii" < "WWWWW").
        let i_run_w = cached0.char_x[6] - cached0.char_x[0];
        let w_run_w = cached0.char_x[12] - cached0.char_x[7];
        assert!(
            i_run_w < w_run_w,
            "expected proportional Ubuntu-Light metrics so 'iiiiii' ({i_run_w}) < 'WWWWW' ({w_run_w})"
        );
        // Changing pixels_per_point must invalidate CachedGalley::matches.
        assert!(!cached0.matches(
            theme.id,
            cfg.font_size.to_bits(),
            (ctx.pixels_per_point() * 1.5).to_bits(),
            cfg.show_spaces,
            cfg.tab_width,
            0,
            Some(cached0.chunk_char_len),
        ));
        let target = "方法设计必须坚";
        let byte_start = line0.find(target).unwrap();
        let char_start = line0[..byte_start].chars().count();
        let char_end = char_start + target.chars().count();
        let start_x = text_origin_x + cached0.char_x[char_start] + 0.5;
        let end_x = text_origin_x + cached0.char_x[char_end] - 0.5;
        let click_y = row0_y + line_h * 0.5;

        // Simulate pointer press at start of "方法设计必须坚", drag to end, and release.
        let drag_frames = [
            (
                1.0,
                vec![
                    Event::PointerMoved(pos2(start_x, click_y)),
                    Event::PointerButton {
                        pos: pos2(start_x, click_y),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            ),
            (1.05, vec![Event::PointerMoved(pos2(end_x, click_y))]),
            (
                1.1,
                vec![Event::PointerButton {
                    pos: pos2(end_x, click_y),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            ),
        ];
        for (t, evs) in drag_frames {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(t),
                events: evs,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        render_code_editor(
                            ui,
                            &mut tab,
                            &cfg,
                            &syntax,
                            &catalog,
                            &mut macro_rec,
                            &mut clipboard_fallback,
                        );
                    });
            });
        }

        assert_eq!(
            tab.doc.selected_text(),
            target,
            "dragging over rendered glyphs must select the exact substring with zero drift"
        );

        // Verify clicking left vs right half of '受' on line 1 snaps cleanly to before/after '受'.
        let cached1 = tab
            .galley_cache
            .get(&(1, 0))
            .expect("line 1 galley must be cached")
            .clone();
        let target_ch_idx = line1[..line1.find('受').unwrap()].chars().count();
        let ch_x0 = text_origin_x + cached1.char_x[target_ch_idx];
        let ch_x1 = text_origin_x + cached1.char_x[target_ch_idx + 1];
        let line1_y = row0_y + line_h * 1.5;

        for (frac, expected_col, t) in [
            (0.25_f32, target_ch_idx, 2.0),
            (0.75, target_ch_idx + 1, 3.0),
        ] {
            let click_pt = pos2(ch_x0 + (ch_x1 - ch_x0) * frac, line1_y);
            for (dt, pressed) in [(0.0, true), (0.05, false)] {
                let raw = egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t + dt),
                    events: vec![
                        Event::PointerMoved(click_pt),
                        Event::PointerButton {
                            pos: click_pt,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            render_code_editor(
                                ui,
                                &mut tab,
                                &cfg,
                                &syntax,
                                &catalog,
                                &mut macro_rec,
                                &mut clipboard_fallback,
                            );
                        });
                });
            }
            assert_eq!(tab.doc.selection.head, Position::new(1, expected_col));
        }
    }
}
