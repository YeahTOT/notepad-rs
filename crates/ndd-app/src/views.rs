//! Specialized tab views matching Notepad--:
//! - BigFile / Super-Big-File / Huge-Line dual-navigation viewer
//! - Interactive Hex Editor (16-byte grid + ASCII + byte patching + search + save)
//! - Side-by-Side File Compare (inline char highlights + Left<->Right hunk sync + Diff Minimap)
//! - Recursive Directory Compare (regex filter + status chips + copy/sync + delete unique)
//! - Binary Hex Compare (offset range + diff row navigation)

use crate::fonts::{to_color32, to_color32_alpha};
use crate::tabs::{
    open_mode_name, BigFileTabState, BinCompareTabState, DirCompareTabState, FileCompareTabState,
    HexTabState,
};
use egui::{
    pos2, text::LayoutJob, vec2, Color32, CornerRadius, FontId, RichText, ScrollArea, TextFormat,
    Ui,
};
use ndd_config::I18n;
use ndd_core::{encode_str, TextEncoding};
use ndd_diff::{
    compare_directories, copy_entry_left_to_right, copy_entry_right_to_left, delete_unique_entries,
    sync_hunk_left_to_right, sync_hunk_right_to_left, DiffRowKind, DirEntryStatus, WhitespaceRule,
};
use ndd_hex::{compare_binary_files, parse_hex_pattern};
use ndd_syntax::Theme;
use std::path::PathBuf;

/// Actions bubbled up from specialized views to `NotepadApp`.
pub enum ViewAction {
    OpenFileCompare(PathBuf, PathBuf),
    OpenFileInEditor(PathBuf),
    StartBigFileSearch {
        query: String,
        match_case: bool,
        use_regex: bool,
    },
    RefreshDirCompare {
        left: PathBuf,
        right: PathBuf,
        options: ndd_diff::DirCompareOptions,
    },
    Notify(String),
}

pub fn render_big_file_view(
    ui: &mut Ui,
    state: &mut BigFileTabState,
    theme: &Theme,
    tr: I18n,
    font_size: f32,
) -> Vec<ViewAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    // Top control bar (mode badge, block navigation, goto line/offset, encoding, search)
    egui::Frame::NONE
        .fill(to_color32(p.toolbar_bg))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}  |  {}",
                        open_mode_name(state.reader.mode, tr),
                        format_bytes(state.reader.file_size)
                    ))
                    .strong()
                    .color(to_color32(p.accent)),
                );
                if let Some(total) = state.reader.total_lines() {
                    let lbl = if tr.is_zh() {
                        format!("总行数: {total}")
                    } else {
                        format!("Lines: {total}")
                    };
                    ui.label(lbl);
                }
                ui.separator();

                if ui.button(tr.pick("◀ 上一块", "◀ Prev Block")).clicked()
                    && state.reader.prev_block()
                {
                    state.refresh_page();
                }
                let blk_total = state.reader.block_count();
                let mut cur_blk = state.reader.current_block() + 1;
                let blk_lbl = if tr.is_zh() {
                    format!("数据块 {cur_blk} / {blk_total}")
                } else {
                    format!("Block {cur_blk} / {blk_total}")
                };
                ui.label(blk_lbl);
                if ui.button(tr.pick("下一块 ▶", "Next Block ▶")).clicked()
                    && state.reader.next_block()
                {
                    state.refresh_page();
                }

                // Outer block progress slider (Notepad-- dual-scrollbar concept!)
                if blk_total > 1 {
                    let resp = ui.add(
                        egui::Slider::new(&mut cur_blk, 1..=blk_total)
                            .show_value(false)
                            .text(tr.pick("全文件", "Full File")),
                    );
                    if resp.changed() {
                        state.reader.set_block(cur_blk.saturating_sub(1));
                        state.refresh_page();
                    }
                }

                ui.separator();
                ui.label(tr.pick("跳转:", "Goto:"));
                let goto_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.goto_input)
                        .desired_width(96.0)
                        .hint_text(tr.pick("行号或 0x偏移", "Line or 0xOff")),
                );
                if ui.button(tr.pick("跳转", "Go")).clicked()
                    || (goto_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    let trimmed = state.goto_input.trim();
                    if let Some(hex_s) = trimmed
                        .strip_prefix("0x")
                        .or_else(|| trimmed.strip_prefix("0X"))
                    {
                        if let Ok(off) = u64::from_str_radix(hex_s, 16) {
                            state.reader.goto_offset(off);
                            state.refresh_page();
                        }
                    } else if let Ok(line) = trimmed.parse::<usize>() {
                        if state.reader.goto_line(line).is_some() {
                            state.highlight_line = Some(line);
                            state.refresh_page();
                        } else {
                            state.reader.goto_offset(line as u64);
                            state.refresh_page();
                        }
                    }
                }

                ui.separator();
                egui::ComboBox::from_id_salt(("bigfile_enc", &state.title))
                    .selected_text(state.reader.encoding.display_name())
                    .show_ui(ui, |ui| {
                        for &enc in TextEncoding::ALL {
                            if ui
                                .selectable_label(state.reader.encoding == enc, enc.display_name())
                                .clicked()
                            {
                                state.reader.encoding = enc;
                                state.refresh_page();
                            }
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label(tr.pick("大文件搜索:", "Search Big File:"));
                let sresp = ui.add(
                    egui::TextEdit::singleline(&mut state.search_query)
                        .desired_width(220.0)
                        .hint_text(tr.pick("全文件搜索内容...", "Query across entire file...")),
                );
                ui.checkbox(&mut state.search_case, tr.pick("区分大小写", "Case"));
                ui.checkbox(&mut state.search_regex, tr.pick("正则", "Regex"));
                if ui
                    .button(tr.pick("查找 (最多 500 条)", "Find (up to 500 hits)"))
                    .clicked()
                    || (sresp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    actions.push(ViewAction::StartBigFileSearch {
                        query: state.search_query.clone(),
                        match_case: state.search_case,
                        use_regex: state.search_regex,
                    });
                }
                if !state.search_hits.is_empty()
                    && ui.button(tr.pick("清空结果", "Clear Hits")).clicked()
                {
                    state.search_hits.clear();
                }
            });
        });

    // Optional search hits strip
    if !state.search_hits.is_empty() {
        egui::Frame::NONE
            .fill(to_color32(p.panel_bg))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(("bigfile_hits", &state.title))
                    .max_height(120.0)
                    .show(ui, |ui| {
                        let hits = state.search_hits.clone();
                        for hit in hits {
                            let hit_lbl = if tr.is_zh() {
                                format!(
                                    "第 {} 块  第 {} 行:  {}",
                                    hit.block_index + 1,
                                    hit.line_num,
                                    hit.preview
                                )
                            } else {
                                format!(
                                    "Block {}  L{}:  {}",
                                    hit.block_index + 1,
                                    hit.line_num,
                                    hit.preview
                                )
                            };
                            if ui
                                .selectable_label(
                                    state.highlight_line == Some(hit.line_num),
                                    hit_lbl,
                                )
                                .clicked()
                            {
                                state.reader.set_block(hit.block_index);
                                state.highlight_line = Some(hit.line_num);
                                state.refresh_page();
                            }
                        }
                    });
            });
    }

    let loading = state.poll_page(ui.ctx());
    if loading || state.page_error.is_some() {
        ui.horizontal_wrapped(|ui| {
            if let Some(err) = &state.page_error {
                ui.colored_label(ui.visuals().error_fg_color, err);
                if ui.button(tr.loc("重试", "Retry", "Повторить")).clicked() {
                    state.refresh_page();
                    ui.ctx().request_repaint();
                }
            } else {
                ui.label(tr.loc("正在读取…", "Loading…", "Загрузка…"));
            }
            if !state.cached_lines.is_empty() {
                let block = state.cached_block + 1;
                ui.label(if tr.is_zh() {
                    format!("仍显示缓存的第 {block} 块")
                } else if tr.is_ru() {
                    format!("Показан блок {block} из кеша")
                } else {
                    format!("Showing cached block {block}")
                });
            }
        });
    }

    // Main virtualized block line view
    egui::Frame::NONE.fill(to_color32(p.bg)).show(ui, |ui| {
        let row_h = (font_size * 1.42).max(16.0);
        let total = state.cached_lines.len();
        ScrollArea::both()
            .id_salt(("bigfile_lines", &state.title, state.cached_block))
            .auto_shrink([false, false])
            .show_rows(ui, row_h, total, |ui, row_range| {
                for idx in row_range {
                    let (line_no, ref text) = state.cached_lines[idx];
                    let is_hl = state.highlight_line == Some(line_no);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{line_no:>8} "))
                                .monospace()
                                .size(font_size * 0.9)
                                .color(to_color32(p.gutter_fg)),
                        );
                        let mut rt = RichText::new(text)
                            .monospace()
                            .size(font_size)
                            .color(to_color32(p.fg));
                        if is_hl {
                            rt = rt.background_color(to_color32(p.find_match_bg));
                        }
                        ui.label(rt);
                    });
                }
            });
    });

    actions
}

pub fn render_hex_view(
    ui: &mut Ui,
    state: &mut HexTabState,
    theme: &Theme,
    tr: I18n,
    font_size: f32,
) -> Vec<ViewAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    egui::Frame::NONE
        .fill(to_color32(p.toolbar_bg))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let hdr = if tr.is_zh() {
                    format!(
                        "十六进制  |  大小: {}  |  偏移: 0x{:08X}",
                        format_bytes(state.hex.file_size),
                        state.hex.page_offset
                    )
                } else {
                    format!(
                        "HEX  |  Size: {}  |  Offset: 0x{:08X}",
                        format_bytes(state.hex.file_size),
                        state.hex.page_offset
                    )
                };
                ui.label(RichText::new(hdr).strong().color(to_color32(p.accent)));
                ui.separator();
                if ui.button(tr.pick("◀ 上一页", "◀ Prev Page")).clicked() {
                    state.hex.prev_page();
                }
                if ui.button(tr.pick("下一页 ▶", "Next Page ▶")).clicked() {
                    state.hex.next_page();
                }
                ui.separator();

                ui.label(tr.pick("跳转地址:", "Goto Addr:"));
                let go_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.goto_input)
                        .desired_width(104.0)
                        .hint_text(tr.pick("0x100 或十进制", "0x100 or dec")),
                );
                if ui.button(tr.pick("跳转", "Go")).clicked()
                    || (go_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    let s = state.goto_input.trim();
                    let parsed = if let Some(h) =
                        s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))
                    {
                        u64::from_str_radix(h, 16).ok()
                    } else {
                        s.parse::<u64>().ok()
                    };
                    if let Some(addr) = parsed {
                        state.hex.goto_address(addr);
                        if let Some(b) = state.hex.byte_at(state.hex.cursor_offset) {
                            state.edit_byte_input = format!("{b:02X}");
                        }
                    }
                }

                ui.separator();
                ui.label(tr.pick("查找:", "Find:"));
                ui.add(
                    egui::TextEdit::singleline(&mut state.search_input)
                        .desired_width(130.0)
                        .hint_text(tr.pick("4D 5A 或文本", "4D 5A or text")),
                );
                ui.checkbox(&mut state.search_as_hex, tr.pick("十六进制", "Hex"));
                if ui.button(tr.pick("查找下一个", "Find Next")).clicked() {
                    let needle = if state.search_as_hex {
                        parse_hex_pattern(&state.search_input).ok()
                    } else {
                        Some(state.search_input.as_bytes().to_vec())
                    };
                    if let Some(bytes) = needle {
                        let start = state.hex.cursor_offset.saturating_add(1);
                        if let Some(found) = state
                            .hex
                            .search_bytes(&bytes, start)
                            .or_else(|| state.hex.search_bytes(&bytes, 0))
                        {
                            state.hex.goto_address(found);
                            state.status_msg = if tr.is_zh() {
                                format!("找到匹配位置: 0x{found:08X}")
                            } else {
                                format!("Found at 0x{found:08X}")
                            };
                        } else {
                            state.status_msg = tr
                                .pick("未找到匹配的字节序列", "Pattern not found")
                                .to_owned();
                        }
                    } else {
                        state.status_msg = tr
                            .pick("无效的十六进制字节", "Invalid hex bytes")
                            .to_owned();
                    }
                }

                ui.separator();
                if ui.button(tr.pick("撤销", "Undo")).clicked() {
                    state.hex.undo();
                }
                if ui.button(tr.pick("重做", "Redo")).clicked() {
                    state.hex.redo();
                }
                if ui
                    .add_enabled(
                        state.hex.is_modified(),
                        egui::Button::new(tr.pick("保存修改", "Save Changes")),
                    )
                    .clicked()
                {
                    match state.hex.save() {
                        Ok(()) => {
                            state.status_msg = tr
                                .pick("十六进制修改已保存", "Hex changes saved")
                                .to_owned();
                            actions.push(ViewAction::Notify(
                                tr.pick("十六进制文件已保存", "Hex file saved").to_owned(),
                            ));
                        }
                        Err(e) => {
                            state.status_msg = if tr.is_zh() {
                                format!("保存失败: {e}")
                            } else {
                                format!("Save error: {e}")
                            };
                        }
                    }
                }
            });

            // Interactive byte editor bar for selected byte offset
            ui.horizontal(|ui| {
                let off = state.hex.cursor_offset;
                let cur_b = state.hex.byte_at(off).unwrap_or(0);
                let byte_info = if tr.is_zh() {
                    format!(
                        "当前字节 @ 0x{off:08X} ({off}):  0x{cur_b:02X}  十进制={cur_b}  二进制={cur_b:08b}"
                    )
                } else {
                    format!(
                        "Selected Byte @ 0x{off:08X} ({off}):  0x{cur_b:02X}  dec={cur_b}  bin={cur_b:08b}"
                    )
                };
                ui.label(RichText::new(byte_info).monospace().size(12.0));
                ui.separator();
                ui.label(tr.pick("修改字节:", "Edit Hex Byte:"));
                let eb = ui.add(
                    egui::TextEdit::singleline(&mut state.edit_byte_input)
                        .desired_width(44.0)
                        .hint_text("FF"),
                );
                if ui.button(tr.pick("应用", "Apply Byte")).clicked()
                    || (eb.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    if let Ok(val) = u8::from_str_radix(state.edit_byte_input.trim(), 16) {
                        state.hex.set_byte(off, val);
                        state.status_msg = if tr.is_zh() {
                            format!("已修改 0x{off:08X} → 0x{val:02X}")
                        } else {
                            format!("Updated 0x{off:08X} -> 0x{val:02X}")
                        };
                    } else {
                        state.status_msg = tr
                            .pick(
                                "请输入有效的 2 位十六进制字节 (00..FF)",
                                "Enter a valid 2-digit hex byte (00..FF)",
                            )
                            .to_owned();
                    }
                }
                if !state.status_msg.is_empty() {
                    ui.label(RichText::new(&state.status_msg).color(to_color32(p.accent)));
                }
            });
        });

    // Hex + ASCII table
    egui::Frame::NONE
        .fill(to_color32(p.bg))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let cell_w = (font_size * 1.95).max(24.0);
            let off_w = (font_size * 6.8).max(82.0);
            let row_h = (font_size * 1.55).max(18.0);

            // Pixel-aligned header row matching every byte column below
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.add_sized(
                    vec2(off_w, row_h),
                    egui::Label::new(
                        RichText::new(tr.pick("偏移量", "Offset"))
                            .monospace()
                            .strong()
                            .size(font_size * 0.9)
                            .color(to_color32(p.gutter_fg)),
                    ),
                );
                for col in 0..16usize {
                    if col == 8 {
                        ui.add_space(8.0);
                    }
                    ui.add_sized(
                        vec2(cell_w, row_h),
                        egui::Label::new(
                            RichText::new(format!("{col:02X}"))
                                .monospace()
                                .strong()
                                .size(font_size * 0.9)
                                .color(to_color32(p.gutter_fg)),
                        ),
                    );
                }
                ui.add_space(12.0);
                ui.label(
                    RichText::new("ASCII")
                        .monospace()
                        .strong()
                        .size(font_size * 0.9)
                        .color(to_color32(p.gutter_fg)),
                );
            });
            ui.separator();

            let rows = state.hex.visible_rows();
            ScrollArea::both()
                .id_salt(("hex_scroll", &state.hex.title, state.hex.page_offset))
                .auto_shrink([false, false])
                .show_rows(ui, row_h, rows.len(), |ui, range| {
                    for r_idx in range {
                        let row = &rows[r_idx];
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.add_sized(
                                vec2(off_w, row_h),
                                egui::Label::new(
                                    RichText::new(format!("{:08X}", row.offset))
                                        .monospace()
                                        .size(font_size * 0.92)
                                        .color(to_color32(p.gutter_fg)),
                                ),
                            );
                            let mut ascii = String::with_capacity(16);
                            for col in 0..16usize {
                                if col == 8 {
                                    ui.add_space(8.0);
                                }
                                if let Some(&(byte, modified)) = row.bytes.get(col) {
                                    let cell_off = row.offset + col as u64;
                                    let is_cur = cell_off == state.hex.cursor_offset;
                                    let color = if modified {
                                        to_color32(p.modified_bar)
                                    } else if byte == 0 {
                                        to_color32(p.gutter_fg)
                                    } else {
                                        to_color32(p.fg)
                                    };
                                    let mut rt = RichText::new(format!("{byte:02X}"))
                                        .monospace()
                                        .size(font_size * 0.92)
                                        .color(color);
                                    if is_cur {
                                        rt = rt
                                            .background_color(to_color32(p.selection_bg))
                                            .strong();
                                    }
                                    if ui
                                        .add_sized(
                                            vec2(cell_w, row_h),
                                            egui::SelectableLabel::new(is_cur, rt),
                                        )
                                        .clicked()
                                    {
                                        state.hex.cursor_offset = cell_off;
                                        state.edit_byte_input = format!("{byte:02X}");
                                    }
                                    ascii.push(if byte.is_ascii_graphic() || byte == b' ' {
                                        byte as char
                                    } else {
                                        '.'
                                    });
                                } else {
                                    ui.add_sized(vec2(cell_w, row_h), egui::Label::new("  "));
                                    ascii.push(' ');
                                }
                            }
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(ascii)
                                    .monospace()
                                    .size(font_size * 0.92)
                                    .color(to_color32(p.string)),
                            );
                        });
                    }
                });
        });

    actions
}

pub fn render_file_compare_view(
    ui: &mut Ui,
    state: &mut FileCompareTabState,
    theme: &Theme,
    tr: I18n,
    font_size: f32,
) -> Vec<ViewAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    // Toolbar
    egui::Frame::NONE
        .fill(to_color32(p.toolbar_bg))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let hunk_total = state.diff.hunks.len();
                let summary_lbl = if tr.is_zh() {
                    format!(
                        "差异块: {hunk_total}  |  修改: {}  仅左: {}  仅右: {}  相同: {}",
                        state.diff.modified_lines,
                        state.diff.left_only_lines,
                        state.diff.right_only_lines,
                        state.diff.equal_lines
                    )
                } else {
                    format!(
                        "Diffs: {hunk_total}  |  Mod: {}  Left+: {}  Right+: {}  Eq: {}",
                        state.diff.modified_lines,
                        state.diff.left_only_lines,
                        state.diff.right_only_lines,
                        state.diff.equal_lines
                    )
                };
                ui.label(RichText::new(summary_lbl).strong());
                ui.separator();

                if ui.button(tr.pick("▲ 上一处差异", "▲ Prev Diff")).clicked() && hunk_total > 0
                {
                    state.current_hunk = if state.current_hunk == 0 {
                        hunk_total - 1
                    } else {
                        state.current_hunk - 1
                    };
                    state.scroll_to_row = Some(state.diff.hunks[state.current_hunk].start_row);
                }
                if ui.button(tr.pick("▼ 下一处差异", "▼ Next Diff")).clicked() && hunk_total > 0
                {
                    state.current_hunk = (state.current_hunk + 1) % hunk_total;
                    state.scroll_to_row = Some(state.diff.hunks[state.current_hunk].start_row);
                }
                ui.separator();

                // Quick whitespace rule selector
                let mut rule_changed = false;
                let ws_label = |rule: WhitespaceRule| match rule {
                    WhitespaceRule::Exact => tr.pick("精确匹配空白", "Exact Whitespace"),
                    WhitespaceRule::IgnoreLeading => tr.pick("忽略行首空白", "Ignore Leading WS"),
                    WhitespaceRule::IgnoreTrailing => tr.pick("忽略行尾空白", "Ignore Trailing WS"),
                    WhitespaceRule::IgnoreAll => tr.pick("忽略全部空白", "Ignore All WS"),
                };
                egui::ComboBox::from_id_salt(("cmp_ws", &state.title))
                    .selected_text(ws_label(state.rules.whitespace))
                    .show_ui(ui, |ui| {
                        for rule in [
                            WhitespaceRule::Exact,
                            WhitespaceRule::IgnoreLeading,
                            WhitespaceRule::IgnoreTrailing,
                            WhitespaceRule::IgnoreAll,
                        ] {
                            if ui
                                .selectable_label(state.rules.whitespace == rule, ws_label(rule))
                                .clicked()
                            {
                                state.rules.whitespace = rule;
                                rule_changed = true;
                            }
                        }
                    });
                if ui
                    .checkbox(
                        &mut state.rules.case_sensitive,
                        tr.pick("区分大小写", "Match Case"),
                    )
                    .changed()
                {
                    rule_changed = true;
                }
                if ui
                    .checkbox(
                        &mut state.rules.blank_lines_participate,
                        tr.pick("空行参与匹配", "Match Blanks"),
                    )
                    .changed()
                {
                    rule_changed = true;
                }
                if rule_changed {
                    state.recompute();
                }

                ui.separator();
                ui.toggle_value(
                    &mut state.edit_paste_mode,
                    tr.pick("粘贴/编辑模式", "Paste/Edit Mode"),
                );
                if ui.button(tr.pick("重新对比", "Re-Compare")).clicked() {
                    state.recompute();
                }

                if state.left_dirty
                    && state.left_path.is_some()
                    && ui.button(tr.pick("保存左侧", "Save Left")).clicked()
                {
                    if let Some(ref lp) = state.left_path {
                        let bytes = encode_str(&state.left_text, state.left_encoding);
                        if std::fs::write(lp, bytes).is_ok() {
                            state.left_dirty = false;
                            let msg = if tr.is_zh() {
                                format!("已保存左侧文件: {}", lp.display())
                            } else {
                                format!("Saved left file: {}", lp.display())
                            };
                            actions.push(ViewAction::Notify(msg));
                        }
                    }
                }
                if state.right_dirty
                    && state.right_path.is_some()
                    && ui.button(tr.pick("保存右侧", "Save Right")).clicked()
                {
                    if let Some(ref rp) = state.right_path {
                        let bytes = encode_str(&state.right_text, state.right_encoding);
                        if std::fs::write(rp, bytes).is_ok() {
                            state.right_dirty = false;
                            let msg = if tr.is_zh() {
                                format!("已保存右侧文件: {}", rp.display())
                            } else {
                                format!("Saved right file: {}", rp.display())
                            };
                            actions.push(ViewAction::Notify(msg));
                        }
                    }
                }
            });
        });

    // Optional direct paste/edit mode (matching Notepad-- v1.18 paste-to-compare!)
    if state.edit_paste_mode {
        ui.columns(2, |cols| {
            cols[0].label(
                RichText::new(tr.pick("左侧文本（可编辑）", "Left Text (Editable)")).strong(),
            );
            if cols[0]
                .add(
                    egui::TextEdit::multiline(&mut state.left_text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(26),
                )
                .changed()
            {
                state.left_dirty = true;
            }
            cols[1].label(
                RichText::new(tr.pick("右侧文本（可编辑）", "Right Text (Editable)")).strong(),
            );
            if cols[1]
                .add(
                    egui::TextEdit::multiline(&mut state.right_text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(26),
                )
                .changed()
            {
                state.right_dirty = true;
            }
        });
        return actions;
    }

    // Side-by-side aligned rows + right-edge visual Diff Minimap
    let total_rows = state.diff.rows.len();
    let row_h = (font_size * 1.48).max(18.0);
    let mut pending_sync: Option<(usize, bool)> = None;
    let mut pending_start_edit: Option<(bool, usize, String)> = None;
    let mut pending_commit_edit: Option<(bool, usize, String)> = None;
    let mut pending_cancel_edit = false;

    egui::Frame::NONE.fill(to_color32(p.bg)).show(ui, |ui| {
        let avail = ui.available_size();
        let minimap_w = 18.0;
        let sync_w = 60.0;
        let main_w = (avail.x - minimap_w - 8.0).max(200.0);
        let half_w = (main_w - sync_w - 16.0) * 0.5;

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(main_w, avail.y),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    // Column headers
                    ui.horizontal(|ui| {
                        let l_label = state
                            .left_path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| tr.pick("左侧缓冲区", "Left Buffer").to_owned());
                        let r_label = state
                            .right_path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| tr.pick("右侧缓冲区", "Right Buffer").to_owned());
                        ui.add_sized(
                            vec2(half_w, 20.0),
                            egui::Label::new(RichText::new(l_label).strong().small()).truncate(),
                        )
                        .on_hover_text(tr.pick(
                            "双击任意行可直接原地编辑",
                            "Double-click any line to edit inline",
                        ));
                        ui.add_sized(
                            vec2(sync_w, 20.0),
                            egui::Label::new(tr.pick("同步", "Sync")),
                        );
                        ui.add_sized(
                            vec2(half_w, 20.0),
                            egui::Label::new(RichText::new(r_label).strong().small()).truncate(),
                        )
                        .on_hover_text(tr.pick(
                            "双击任意行可直接原地编辑",
                            "Double-click any line to edit inline",
                        ));
                    });
                    ui.separator();

                    let mut scroll = ScrollArea::both()
                        .id_salt(("file_diff_scroll", &state.title))
                        .auto_shrink([false, false]);
                    if let Some(target) = state.scroll_to_row.take() {
                        scroll =
                            scroll.vertical_scroll_offset((target as f32 * row_h - 80.0).max(0.0));
                    }

                    scroll.show_rows(ui, row_h, total_rows, |ui, range| {
                        // Lazily compute inline char diffs ONLY for visible rows!
                        state.diff.ensure_inline_range(range.clone());
                        let font_id = FontId::monospace(font_size * 0.92);
                        for idx in range {
                            let row = &state.diff.rows[idx];
                            let is_hunk_start = row
                                .hunk_id
                                .and_then(|id| state.diff.hunks.get(id))
                                .map(|h| h.start_row == idx)
                                .unwrap_or(false);

                            let (l_bg, r_bg) = match row.kind {
                                DiffRowKind::Equal => (Color32::TRANSPARENT, Color32::TRANSPARENT),
                                DiffRowKind::Modified => {
                                    (to_color32(p.diff_mod_bg), to_color32(p.diff_mod_bg))
                                }
                                DiffRowKind::LeftOnly => {
                                    (to_color32(p.diff_del_bg), to_color32(p.gutter_bg))
                                }
                                DiffRowKind::RightOnly => {
                                    (to_color32(p.gutter_bg), to_color32(p.diff_add_bg))
                                }
                            };

                            let editing_left = matches!(
                                state.editing_cell,
                                Some((true, r_idx, _)) if r_idx == idx
                            );
                            let editing_right = matches!(
                                state.editing_cell,
                                Some((false, r_idx, _)) if r_idx == idx
                            );

                            ui.horizontal(|ui| {
                                // Left side (double-click any row to edit in-place!)
                                egui::Frame::NONE.fill(l_bg).show(ui, |ui| {
                                    ui.set_min_width(half_w);
                                    ui.set_max_width(half_w);
                                    ui.horizontal(|ui| {
                                        let ln = row
                                            .left_line_no
                                            .map(|n| format!("{n:>5} "))
                                            .unwrap_or_else(|| "      ".into());
                                        ui.label(
                                            RichText::new(ln)
                                                .monospace()
                                                .size(font_size * 0.85)
                                                .color(to_color32(p.gutter_fg)),
                                        );
                                        if editing_left {
                                            if let Some((_, _, ref mut buf)) = state.editing_cell {
                                                let ed = ui.add(
                                                    egui::TextEdit::singleline(buf)
                                                        .font(font_id.clone())
                                                        .desired_width((half_w - 110.0).max(80.0)),
                                                );
                                                if ui.small_button("✓").clicked()
                                                    || (ed.lost_focus()
                                                        && ui.input(|i| {
                                                            i.key_pressed(egui::Key::Enter)
                                                        }))
                                                {
                                                    pending_commit_edit =
                                                        Some((true, idx, buf.clone()));
                                                }
                                                if ui.small_button("×").clicked()
                                                    || ui
                                                        .input(|i| i.key_pressed(egui::Key::Escape))
                                                {
                                                    pending_cancel_edit = true;
                                                }
                                            }
                                        } else {
                                            let job = build_inline_diff_job(
                                                &row.left_inline,
                                                &font_id,
                                                to_color32(p.fg),
                                                to_color32_alpha(p.modified_bar, 110),
                                            );
                                            let resp = ui.add(
                                                egui::Label::new(job).sense(egui::Sense::click()),
                                            );
                                            if resp.double_clicked() {
                                                pending_start_edit =
                                                    Some((true, idx, row.left_text.clone()));
                                            }
                                        }
                                    });
                                });

                                // Center sync gutter (fixed width so right column stays pixel-aligned)
                                ui.allocate_ui_with_layout(
                                    vec2(sync_w, row_h),
                                    egui::Layout::centered_and_justified(
                                        egui::Direction::LeftToRight,
                                    ),
                                    |ui| {
                                        ui.set_min_width(sync_w);
                                        ui.set_max_width(sync_w);
                                        if is_hunk_start {
                                            if let Some(hid) = row.hunk_id {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                    if ui
                                                        .small_button("→")
                                                        .on_hover_text(tr.pick(
                                                            "同步差异块 左 → 右",
                                                            "Sync chunk Left → Right",
                                                        ))
                                                        .clicked()
                                                    {
                                                        pending_sync = Some((hid, true));
                                                    }
                                                    if ui
                                                        .small_button("←")
                                                        .on_hover_text(tr.pick(
                                                            "同步差异块 右 → 左",
                                                            "Sync chunk Right → Left",
                                                        ))
                                                        .clicked()
                                                    {
                                                        pending_sync = Some((hid, false));
                                                    }
                                                });
                                            }
                                        }
                                    },
                                );

                                // Right side (double-click any row to edit in-place!)
                                egui::Frame::NONE.fill(r_bg).show(ui, |ui| {
                                    ui.set_min_width(half_w);
                                    ui.set_max_width(half_w);
                                    ui.horizontal(|ui| {
                                        let ln = row
                                            .right_line_no
                                            .map(|n| format!("{n:>5} "))
                                            .unwrap_or_else(|| "      ".into());
                                        ui.label(
                                            RichText::new(ln)
                                                .monospace()
                                                .size(font_size * 0.85)
                                                .color(to_color32(p.gutter_fg)),
                                        );
                                        if editing_right {
                                            if let Some((_, _, ref mut buf)) = state.editing_cell {
                                                let ed = ui.add(
                                                    egui::TextEdit::singleline(buf)
                                                        .font(font_id.clone())
                                                        .desired_width((half_w - 110.0).max(80.0)),
                                                );
                                                if ui.small_button("✓").clicked()
                                                    || (ed.lost_focus()
                                                        && ui.input(|i| {
                                                            i.key_pressed(egui::Key::Enter)
                                                        }))
                                                {
                                                    pending_commit_edit =
                                                        Some((false, idx, buf.clone()));
                                                }
                                                if ui.small_button("×").clicked()
                                                    || ui
                                                        .input(|i| i.key_pressed(egui::Key::Escape))
                                                {
                                                    pending_cancel_edit = true;
                                                }
                                            }
                                        } else {
                                            let job = build_inline_diff_job(
                                                &row.right_inline,
                                                &font_id,
                                                to_color32(p.fg),
                                                to_color32_alpha(p.saved_bar, 110),
                                            );
                                            let resp = ui.add(
                                                egui::Label::new(job).sense(egui::Sense::click()),
                                            );
                                            if resp.double_clicked() {
                                                pending_start_edit =
                                                    Some((false, idx, row.right_text.clone()));
                                            }
                                        }
                                    });
                                });
                            });
                        }
                    });
                },
            );

            // Visual Diff Overview Minimap (matching Notepad-- v1.19 diff map!)
            let (map_rect, map_resp) =
                ui.allocate_exact_size(vec2(minimap_w, avail.y - 8.0), egui::Sense::click());
            let painter = ui.painter();
            painter.rect_filled(map_rect, CornerRadius::same(3), to_color32(p.gutter_bg));
            if total_rows > 0 {
                for (idx, row) in state.diff.rows.iter().enumerate() {
                    if row.kind == DiffRowKind::Equal {
                        continue;
                    }
                    let y = map_rect.top() + (idx as f32 / total_rows as f32) * map_rect.height();
                    let col = match row.kind {
                        DiffRowKind::Modified => to_color32(p.modified_bar),
                        DiffRowKind::LeftOnly => Color32::from_rgb(230, 80, 80),
                        DiffRowKind::RightOnly => to_color32(p.saved_bar),
                        DiffRowKind::Equal => Color32::TRANSPARENT,
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            pos2(map_rect.left() + 2.0, y),
                            vec2(minimap_w - 4.0, 2.5),
                        ),
                        CornerRadius::ZERO,
                        col,
                    );
                }
                if map_resp.clicked() {
                    if let Some(pos) = map_resp.interact_pointer_pos() {
                        let frac = ((pos.y - map_rect.top()) / map_rect.height()).clamp(0.0, 1.0);
                        state.scroll_to_row = Some((frac * total_rows as f32) as usize);
                    }
                }
            }
        });
    });

    if pending_cancel_edit {
        state.editing_cell = None;
    } else if let Some((is_left, row_idx, new_line)) = pending_commit_edit {
        state.apply_inline_line_edit(is_left, row_idx, new_line);
    } else if let Some(start) = pending_start_edit {
        state.editing_cell = Some(start);
    }

    if let Some((hid, left_to_right)) = pending_sync {
        state.editing_cell = None;
        if left_to_right {
            state.right_text = sync_hunk_left_to_right(&state.diff, hid);
            state.right_dirty = true;
        } else {
            state.left_text = sync_hunk_right_to_left(&state.diff, hid);
            state.left_dirty = true;
        }
        state.recompute();
    }

    actions
}

fn build_inline_diff_job(
    segs: &[ndd_diff::InlineSegment],
    font_id: &FontId,
    fg: Color32,
    changed_bg: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for seg in segs {
        job.append(
            &seg.text,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: fg,
                background: if seg.changed {
                    changed_bg
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    job
}

pub fn render_dir_compare_view(
    ui: &mut Ui,
    state: &mut DirCompareTabState,
    theme: &Theme,
    tr: I18n,
) -> Vec<ViewAction> {
    let mut actions = Vec::new();
    let p = &theme.palette;

    egui::Frame::NONE
        .fill(to_color32(p.toolbar_bg))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let paths_lbl = if tr.is_zh() {
                    format!(
                        "左侧目录: {}   ↔   右侧目录: {}",
                        state.left_dir.display(),
                        state.right_dir.display()
                    )
                } else {
                    format!(
                        "Left: {}   ↔   Right: {}",
                        state.left_dir.display(),
                        state.right_dir.display()
                    )
                };
                ui.label(RichText::new(paths_lbl).strong());
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr.pick("文件名正则:", "Filename Regex:"));
                ui.add(
                    egui::TextEdit::singleline(&mut state.regex_input)
                        .desired_width(150.0)
                        .hint_text(r".*\.rs$"),
                );
                if ui.button(tr.pick("刷新对比", "Refresh Compare")).clicked() {
                    state.options.filename_regex = if state.regex_input.trim().is_empty() {
                        None
                    } else {
                        Some(state.regex_input.trim().to_owned())
                    };
                    actions.push(ViewAction::RefreshDirCompare {
                        left: state.left_dir.clone(),
                        right: state.right_dir.clone(),
                        options: state.options.clone(),
                    });
                }
                ui.separator();
                let diff_lbl = if tr.is_zh() {
                    format!("差异 ({})", state.summary.different_count)
                } else {
                    format!("Diff ({})", state.summary.different_count)
                };
                let lo_lbl = if tr.is_zh() {
                    format!("仅左侧 ({})", state.summary.left_only_count)
                } else {
                    format!("Left Only ({})", state.summary.left_only_count)
                };
                let ro_lbl = if tr.is_zh() {
                    format!("仅右侧 ({})", state.summary.right_only_count)
                } else {
                    format!("Right Only ({})", state.summary.right_only_count)
                };
                let eq_lbl = if tr.is_zh() {
                    format!("相同 ({})", state.summary.equal_count)
                } else {
                    format!("Equal ({})", state.summary.equal_count)
                };
                ui.toggle_value(&mut state.show_diff, diff_lbl);
                ui.toggle_value(&mut state.show_left_only, lo_lbl);
                ui.toggle_value(&mut state.show_right_only, ro_lbl);
                ui.toggle_value(&mut state.show_equal, eq_lbl);
                ui.separator();

                if ui
                    .button(tr.pick("删除仅左侧文件", "Delete Left-Only Files"))
                    .clicked()
                {
                    match delete_unique_entries(&state.summary.entries, true) {
                        Ok(n) => {
                            state.status_msg = if tr.is_zh() {
                                format!("已删除 {n} 个仅左侧条目")
                            } else {
                                format!("Deleted {n} left-only entries")
                            };
                            if let Ok(sum) = compare_directories(
                                &state.left_dir,
                                &state.right_dir,
                                &state.options,
                            ) {
                                state.summary = sum;
                            }
                        }
                        Err(e) => {
                            state.status_msg = if tr.is_zh() {
                                format!("删除失败: {e}")
                            } else {
                                format!("Delete failed: {e}")
                            };
                        }
                    }
                }
                if ui
                    .button(tr.pick("删除仅右侧文件", "Delete Right-Only Files"))
                    .clicked()
                {
                    match delete_unique_entries(&state.summary.entries, false) {
                        Ok(n) => {
                            state.status_msg = if tr.is_zh() {
                                format!("已删除 {n} 个仅右侧条目")
                            } else {
                                format!("Deleted {n} right-only entries")
                            };
                            if let Ok(sum) = compare_directories(
                                &state.left_dir,
                                &state.right_dir,
                                &state.options,
                            ) {
                                state.summary = sum;
                            }
                        }
                        Err(e) => {
                            state.status_msg = if tr.is_zh() {
                                format!("删除失败: {e}")
                            } else {
                                format!("Delete failed: {e}")
                            };
                        }
                    }
                }
                if !state.status_msg.is_empty() {
                    ui.label(RichText::new(&state.status_msg).color(to_color32(p.accent)));
                }
            });
        });

    egui::Frame::NONE
        .fill(to_color32(p.bg))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let mut need_refresh = false;
            ScrollArea::both()
                .id_salt(("dir_cmp_table", &state.title))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new(("dir_cmp_grid", &state.title))
                        .striped(true)
                        .min_col_width(80.0)
                        .show(ui, |ui| {
                            ui.strong(tr.pick("状态", "Status"));
                            ui.strong(tr.pick("相对路径", "Relative Path"));
                            ui.strong(tr.pick("左侧大小", "Left Size"));
                            ui.strong(tr.pick("右侧大小", "Right Size"));
                            ui.strong(tr.pick("操作", "Actions"));
                            ui.end_row();

                            for (idx, entry) in state.summary.entries.iter().enumerate() {
                                let visible = match entry.status {
                                    DirEntryStatus::Equal => state.show_equal,
                                    DirEntryStatus::Different => state.show_diff,
                                    DirEntryStatus::LeftOnly => state.show_left_only,
                                    DirEntryStatus::RightOnly => state.show_right_only,
                                };
                                if !visible {
                                    continue;
                                }
                                let (badge, col) = match entry.status {
                                    DirEntryStatus::Equal => {
                                        (tr.pick("相同", "Equal"), to_color32(p.gutter_fg))
                                    }
                                    DirEntryStatus::Different => {
                                        (tr.pick("有差异", "Different"), to_color32(p.modified_bar))
                                    }
                                    DirEntryStatus::LeftOnly => (
                                        tr.pick("仅左侧", "Left Only"),
                                        Color32::from_rgb(220, 85, 85),
                                    ),
                                    DirEntryStatus::RightOnly => {
                                        (tr.pick("仅右侧", "Right Only"), to_color32(p.saved_bar))
                                    }
                                };
                                ui.label(RichText::new(badge).color(col).strong());

                                let label_txt = if entry.is_dir {
                                    format!(
                                        "{} {}",
                                        tr.pick("[目录]", "[DIR]"),
                                        entry.relative_path.display()
                                    )
                                } else {
                                    entry.relative_path.display().to_string()
                                };
                                let resp =
                                    ui.selectable_label(state.selected_idx == Some(idx), label_txt);
                                if resp.clicked() {
                                    state.selected_idx = Some(idx);
                                }
                                if resp.double_clicked() && !entry.is_dir {
                                    if entry.left_path.exists() && entry.right_path.exists() {
                                        actions.push(ViewAction::OpenFileCompare(
                                            entry.left_path.clone(),
                                            entry.right_path.clone(),
                                        ));
                                    } else if entry.left_path.exists() {
                                        actions.push(ViewAction::OpenFileInEditor(
                                            entry.left_path.clone(),
                                        ));
                                    } else if entry.right_path.exists() {
                                        actions.push(ViewAction::OpenFileInEditor(
                                            entry.right_path.clone(),
                                        ));
                                    }
                                }

                                ui.label(
                                    entry
                                        .left_size
                                        .map(format_bytes)
                                        .unwrap_or_else(|| "-".into()),
                                );
                                ui.label(
                                    entry
                                        .right_size
                                        .map(format_bytes)
                                        .unwrap_or_else(|| "-".into()),
                                );

                                ui.horizontal(|ui| {
                                    if !entry.is_dir
                                        && entry.left_path.exists()
                                        && entry.right_path.exists()
                                        && ui.small_button(tr.pick("对比", "Diff")).clicked()
                                    {
                                        actions.push(ViewAction::OpenFileCompare(
                                            entry.left_path.clone(),
                                            entry.right_path.clone(),
                                        ));
                                    }
                                    if entry.left_path.exists()
                                        && ui.small_button(tr.pick("左 → 右", "L → R")).clicked()
                                        && copy_entry_left_to_right(entry).is_ok()
                                    {
                                        need_refresh = true;
                                    }
                                    if entry.right_path.exists()
                                        && ui.small_button(tr.pick("右 → 左", "R → L")).clicked()
                                        && copy_entry_right_to_left(entry).is_ok()
                                    {
                                        need_refresh = true;
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });

            if need_refresh {
                if let Ok(sum) =
                    compare_directories(&state.left_dir, &state.right_dir, &state.options)
                {
                    state.summary = sum;
                    state.status_msg = tr.pick("已同步所选条目", "Synchronized entry").to_owned();
                }
            }
        });

    actions
}

pub fn render_bin_compare_view(
    ui: &mut Ui,
    state: &mut BinCompareTabState,
    theme: &Theme,
    tr: I18n,
    font_size: f32,
) {
    let p = &theme.palette;

    egui::Frame::NONE
        .fill(to_color32(p.toolbar_bg))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let hdr = if tr.is_zh() {
                    format!(
                        "二进制对比  |  差异字节: {}  |  左侧: {}  右侧: {}",
                        state.result.total_diff_bytes,
                        format_bytes(state.result.left_size),
                        format_bytes(state.result.right_size)
                    )
                } else {
                    format!(
                        "Binary Compare  |  Diff Bytes: {}  |  Left: {}  Right: {}",
                        state.result.total_diff_bytes,
                        format_bytes(state.result.left_size),
                        format_bytes(state.result.right_size)
                    )
                };
                ui.label(RichText::new(hdr).strong());
                ui.separator();
                ui.label(tr.pick("起始偏移:", "Range Start:"));
                ui.add(
                    egui::TextEdit::singleline(&mut state.range_start_input).desired_width(80.0),
                );
                ui.label(tr.pick("字节数:", "Bytes:"));
                ui.add(egui::TextEdit::singleline(&mut state.range_len_input).desired_width(80.0));
                if ui.button(tr.pick("应用范围", "Apply Range")).clicked() {
                    let start = parse_u64_flexible(&state.range_start_input).unwrap_or(0);
                    let len = (parse_u64_flexible(&state.range_len_input).unwrap_or(65_536)
                        as usize)
                        .clamp(16, 2 * 1024 * 1024);
                    if let Ok(res) =
                        compare_binary_files(&state.left_path, &state.right_path, start, len)
                    {
                        state.range_start = start;
                        state.range_len = len;
                        state.result = res;
                        state.current_diff_idx = 0;
                    }
                }
                ui.separator();
                let diff_cnt = state.result.diff_row_indices.len();
                if ui
                    .button(tr.pick("▲ 上一差异行", "▲ Prev Diff Row"))
                    .clicked()
                    && diff_cnt > 0
                {
                    state.current_diff_idx = if state.current_diff_idx == 0 {
                        diff_cnt - 1
                    } else {
                        state.current_diff_idx - 1
                    };
                    state.scroll_to_row =
                        Some(state.result.diff_row_indices[state.current_diff_idx]);
                }
                if ui
                    .button(tr.pick("▼ 下一差异行", "▼ Next Diff Row"))
                    .clicked()
                    && diff_cnt > 0
                {
                    state.current_diff_idx = (state.current_diff_idx + 1) % diff_cnt;
                    state.scroll_to_row =
                        Some(state.result.diff_row_indices[state.current_diff_idx]);
                }
            });
        });

    egui::Frame::NONE
        .fill(to_color32(p.bg))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            let row_h = (font_size * 1.45).max(17.0);
            let mut scroll = ScrollArea::both()
                .id_salt(("bin_cmp_scroll", &state.title))
                .auto_shrink([false, false]);
            if let Some(target) = state.scroll_to_row.take() {
                scroll = scroll.vertical_scroll_offset((target as f32 * row_h - 60.0).max(0.0));
            }

            scroll.show_rows(ui, row_h, state.result.rows.len(), |ui, range| {
                let font_id = FontId::monospace(font_size * 0.9);
                for idx in range {
                    let row = &state.result.rows[idx];
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:08X}  ", row.offset))
                                .monospace()
                                .size(font_size * 0.9)
                                .color(to_color32(p.gutter_fg)),
                        );
                        ui.label(format_bin_side(
                            &row.left,
                            &row.differs,
                            &font_id,
                            to_color32(p.fg),
                            to_color32(p.diff_del_bg),
                        ));
                        ui.label(
                            RichText::new("  |  ")
                                .monospace()
                                .color(to_color32(p.border)),
                        );
                        ui.label(format_bin_side(
                            &row.right,
                            &row.differs,
                            &font_id,
                            to_color32(p.fg),
                            to_color32(p.diff_add_bg),
                        ));
                    });
                }
            });
        });
}

fn format_bin_side(
    bytes: &[Option<u8>],
    differs: &[bool],
    font_id: &FontId,
    fg: Color32,
    diff_bg: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for i in 0..16usize {
        let s = match bytes.get(i).copied().flatten() {
            Some(b) => format!("{b:02X} "),
            None => "-- ".into(),
        };
        let bg = if differs.get(i).copied().unwrap_or(false) {
            diff_bg
        } else {
            Color32::TRANSPARENT
        };
        job.append(
            &s,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: fg,
                background: bg,
                ..Default::default()
            },
        );
    }
    job
}

fn parse_u64_flexible(s: &str) -> Option<u64> {
    let trimmed = s.trim();
    if let Some(h) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u64::from_str_radix(h, 16).ok()
    } else {
        trimmed.parse::<u64>().ok()
    }
}

pub fn format_bytes(size: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let s = size as f64;
    if s >= GB {
        format!("{:.2} GB", s / GB)
    } else if s >= MB {
        format!("{:.2} MB", s / MB)
    } else if s >= KB {
        format!("{:.1} KB", s / KB)
    } else {
        format!("{size} B")
    }
}
