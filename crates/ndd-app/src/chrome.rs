//! Desktop UI chrome:
//! - Complete 12-menu Notepad-- Menu Bar (File, Edit, Search, View, Encoding, Language A-Z,
//!   Compare, Macro, Tools, Settings, Plugins, Help)
//! - Scalable Vector Icon Toolbar (24 / 36 / 48 px) with live zoom badge
//! - Closable Document Tab Strip with dirty dots, middle-click close, double-click new tab,
//!   and full Tab Right-Click Context Menu
//! - Interactive Status Bar with clickable Encoding, EOL, Language, and Zoom popups

use crate::app::{open_in_os, NotepadApp, SplitMode};
use crate::dialogs::FindTab;
use crate::fonts::{apply_theme_visuals, to_color32};
use crate::icons::{icon_button, ToolIcon};
use crate::tabs::{open_mode_name, TabContent};
use egui::{Context, CornerRadius, RichText, ScrollArea, Sense, Stroke};
use ndd_config::{ToolbarIconSize, UiLanguage};
use ndd_core::{CaseMode, LineEnding, MarkStyle, SortMode, SpaceTabMode, TextEncoding};
use ndd_syntax::{Theme, ThemeId};
use std::sync::atomic::Ordering;

impl NotepadApp {
    pub fn render_menu_bar(&mut self, ctx: &Context) {
        let tr = self.i18n();
        let p = self.theme.palette.clone();

        egui::TopBottomPanel::top("top_menu_bar")
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(p.panel_bg))
                    .inner_margin(egui::Margin::symmetric(8, 3)),
            )
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    // ---- 1. FILE ----
                    ui.menu_button(tr.tr("menu.file"), |ui| {
                        if ui
                            .button(format!("{}  (Ctrl+N)", tr.tr("file.new")))
                            .clicked()
                        {
                            self.new_untitled_tab();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+O)", tr.tr("file.open")))
                            .clicked()
                        {
                            self.action_open_dialog(false);
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("file.open_with_mode")).clicked() {
                            self.action_open_dialog(true);
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("file.open_folder")).clicked() {
                            if let Some(dir) = rfd::FileDialog::new()
                                .set_title(tr.pick("打开文件夹", "Open Folder"))
                                .pick_folder()
                            {
                                self.config.workspace_folder = Some(dir);
                                self.config.show_folder_tree = true;
                                self.persist_config();
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button(format!("{}  (Ctrl+S)", tr.tr("file.save")))
                            .clicked()
                        {
                            self.action_save_current();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+Alt+S)", tr.tr("file.save_as")))
                            .clicked()
                        {
                            self.action_save_as_current();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+Shift+S)", tr.tr("file.save_all")))
                            .clicked()
                        {
                            self.save_all_file_backed();
                            ui.close_menu();
                        }
                        if ui
                            .checkbox(&mut self.config.auto_save_enabled, tr.tr("file.auto_save"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        ui.separator();
                        if ui.button(tr.tr("file.export_html")).clicked() {
                            self.action_export_html();
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("file.print_browser")).clicked() {
                            self.action_print_via_browser();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button(format!("{}  (Ctrl+W)", tr.tr("file.close")))
                            .clicked()
                        {
                            self.request_close_tab(self.active_tab);
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+Shift+W)", tr.tr("file.close_all")))
                            .clicked()
                        {
                            self.request_close_all();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(tr.tr("file.recent"), |ui| {
                            if self.config.recent_files.is_empty() {
                                ui.label(tr.pick("(空)", "(Empty)"));
                            } else {
                                let list = self.config.recent_files.clone();
                                for path in list {
                                    if ui.button(path.display().to_string()).clicked() {
                                        self.open_path_auto(path);
                                        ui.close_menu();
                                    }
                                }
                            }
                        });
                        if ui.button(tr.tr("file.clear_history")).clicked() {
                            self.config.recent_files.clear();
                            self.persist_config();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(tr.tr("file.quit")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });

                    // ---- 2. EDIT ----
                    ui.menu_button(tr.tr("menu.edit"), |ui| {
                        if ui
                            .button(format!("{}  (Ctrl+Z)", tr.tr("edit.undo")))
                            .clicked()
                        {
                            self.action_undo();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+Y)", tr.tr("edit.redo")))
                            .clicked()
                        {
                            self.action_redo();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button(format!("{}  (Ctrl+X)", tr.tr("edit.cut")))
                            .clicked()
                        {
                            self.action_cut();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+C)", tr.tr("edit.copy")))
                            .clicked()
                        {
                            self.action_copy();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+V)", tr.tr("edit.paste")))
                            .clicked()
                        {
                            self.action_paste();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .button(format!("{}  (Ctrl+A)", tr.tr("edit.select_all")))
                            .clicked()
                        {
                            if let Some(tx) = self.active_text_mut() {
                                tx.doc.select_all();
                            }
                            ui.close_menu();
                        }
                        let mut ro = self
                            .active_text()
                            .map(|tx| tx.doc.read_only)
                            .unwrap_or(false);
                        if ui.checkbox(&mut ro, tr.tr("edit.read_only")).changed() {
                            if let Some(tx) = self.active_text_mut() {
                                tx.doc.read_only = ro;
                            }
                        }
                        ui.menu_button(tr.tr("edit.eol"), |ui| {
                            for eol in [LineEnding::Crlf, LineEnding::Lf, LineEnding::Cr] {
                                let active = self
                                    .active_text()
                                    .map(|tx| tx.doc.line_ending == eol)
                                    .unwrap_or(false);
                                if ui.selectable_label(active, tr.eol_name(eol)).clicked() {
                                    self.set_active_eol(eol);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        if ui.button(tr.tr("edit.open_in_text")).clicked() {
                            self.reopen_active_as_text();
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("edit.open_in_hex")).clicked() {
                            self.reopen_active_as_hex();
                            ui.close_menu();
                        }
                        ui.separator();

                        // 6 Blank Operations
                        ui.menu_button(tr.tr("edit.blank_ops"), |ui| {
                            if ui
                                .button(tr.pick("移除行首空白", "Remove Leading Blank"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_leading_blank();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("移除行尾空白", "Remove Trailing Blank"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_trailing_blank();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(
                                    tr.pick(
                                        "移除行首与行尾空白",
                                        "Remove Leading & Trailing Blank",
                                    ),
                                )
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_leading_and_trailing_blank();
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            let tw = self.config.tab_width;
                            if ui
                                .button(tr.pick("制表符 (TAB) 转空格", "TAB to Space"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.convert_space_tab(SpaceTabMode::TabToSpace, tw);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("全部空格转制表符 (TAB)", "Space to TAB (All)"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.convert_space_tab(SpaceTabMode::SpaceToTabAll, tw);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("行首空格转制表符 (TAB)", "Space to TAB (Leading)"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc
                                        .convert_space_tab(SpaceTabMode::SpaceToTabLeading, tw);
                                }
                                ui.close_menu();
                            }
                        });

                        // 8 Case Conversions
                        ui.menu_button(tr.tr("edit.case_ops"), |ui| {
                            for (mode, zh_lbl, en_lbl) in [
                                (CaseMode::Uppercase, "全部大写 (UPPERCASE)", "UPPERCASE"),
                                (CaseMode::Lowercase, "全部小写 (lowercase)", "lowercase"),
                                (CaseMode::ProperCase, "单词首字母大写", "Proper Case"),
                                (
                                    CaseMode::ProperCaseBlend,
                                    "单词首字母大写 (保留原大写)",
                                    "Proper Case (blend)",
                                ),
                                (CaseMode::SentenceCase, "句首字母大写", "Sentence case"),
                                (
                                    CaseMode::SentenceCaseBlend,
                                    "句首字母大写 (保留原大写)",
                                    "Sentence case (blend)",
                                ),
                                (CaseMode::InvertCase, "大小写反转", "Invert Case"),
                                (CaseMode::RandomCase, "随机大小写", "Random Case"),
                            ] {
                                if ui.button(tr.pick(zh_lbl, en_lbl)).clicked() {
                                    if let Some(tx) = self.active_text_mut() {
                                        tx.doc.convert_case(mode);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });

                        // 15 Line Operations
                        ui.menu_button(tr.tr("edit.line_ops"), |ui| {
                            if ui
                                .button(tr.pick(
                                    "复制当前行  (Ctrl+D)",
                                    "Duplicate Current Line  (Ctrl+D)",
                                ))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.duplicate_current_line();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("删除当前行", "Delete Current Line"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.delete_current_line();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("移除重复行", "Remove Duplicate Lines"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_duplicate_lines();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("按 80 列分割行", "Split Lines (80 cols)"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.split_lines(80);
                                }
                                ui.close_menu();
                            }
                            if ui.button(tr.pick("合并行", "Join Lines")).clicked() {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.join_lines();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick(
                                    "上移当前行  (Ctrl+Shift+Up)",
                                    "Move Up Current Line  (Ctrl+Shift+Up)",
                                ))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.move_current_line_up();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick(
                                    "下移当前行  (Ctrl+Shift+Down)",
                                    "Move Down Current Line  (Ctrl+Shift+Down)",
                                ))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.move_current_line_down();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("移除空行", "Remove Empty Lines"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_empty_lines(false);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick(
                                    "移除空行 (含空白字符)",
                                    "Remove Empty Lines (Containing Blank)",
                                ))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.remove_empty_lines(true);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("在上方插入空行", "Insert Blank Line Above"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.insert_blank_line_above();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("在下方插入空行", "Insert Blank Line Below"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.insert_blank_line_below();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("反转行顺序", "Reverse Line Order"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.sort_lines(SortMode::ReverseOrder);
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            for (mode, zh_lbl, en_lbl) in [
                                (
                                    SortMode::LexAsc,
                                    "按字典序升序排列",
                                    "Sort Lines Lex. Ascending",
                                ),
                                (
                                    SortMode::LexAscIgnoreCase,
                                    "按字典序升序排列 (忽略大小写)",
                                    "Sort Lines Lex. Asc (Ignore Case)",
                                ),
                                (
                                    SortMode::LexDesc,
                                    "按字典序降序排列",
                                    "Sort Lines Lex. Descending",
                                ),
                                (
                                    SortMode::LexDescIgnoreCase,
                                    "按字典序降序排列 (忽略大小写)",
                                    "Sort Lines Lex. Desc (Ignore Case)",
                                ),
                            ] {
                                if ui.button(tr.pick(zh_lbl, en_lbl)).clicked() {
                                    if let Some(tx) = self.active_text_mut() {
                                        tx.doc.sort_lines(mode);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });

                        // Commenting
                        ui.menu_button(tr.tr("edit.comment_ops"), |ui| {
                            if ui
                                .button(
                                    tr.pick(
                                        "切换行注释  (Ctrl+Q)",
                                        "Toggle Line Comment  (Ctrl+Q)",
                                    ),
                                )
                                .clicked()
                            {
                                self.action_toggle_line_comment();
                                ui.close_menu();
                            }
                            if ui
                                .button(
                                    tr.pick("添加块注释  (Ctrl+K)", "Add Block Comment  (Ctrl+K)"),
                                )
                                .clicked()
                            {
                                self.action_block_comment(true);
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick(
                                    "取消块注释  (Ctrl+Shift+K)",
                                    "Remove Block Comment  (Ctrl+Shift+K)",
                                ))
                                .clicked()
                            {
                                self.action_block_comment(false);
                                ui.close_menu();
                            }
                        });

                        ui.separator();
                        let mut col_mode = self
                            .active_text()
                            .map(|tx| tx.doc.column_mode)
                            .unwrap_or(false);
                        if ui
                            .checkbox(&mut col_mode, tr.tr("edit.column_mode"))
                            .changed()
                        {
                            if let Some(tx) = self.active_text_mut() {
                                tx.doc.column_mode = col_mode;
                            }
                        }
                        if ui
                            .button(format!("{}  (Alt+X)", tr.tr("edit.column_edit")))
                            .clicked()
                        {
                            self.dialogs.column_edit.open = true;
                            ui.close_menu();
                        }
                    });

                    // ---- 3. SEARCH ----
                    ui.menu_button(tr.tr("menu.search"), |ui| {
                        if ui
                            .button(format!("{}  (Ctrl+F)", tr.tr("search.find")))
                            .clicked()
                        {
                            self.open_find_dialog(FindTab::Find);
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (F3)", tr.tr("search.find_next")))
                            .clicked()
                        {
                            self.action_find_step(false);
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (F4)", tr.tr("search.find_prev")))
                            .clicked()
                        {
                            self.action_find_step(true);
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+H)", tr.tr("search.replace")))
                            .clicked()
                        {
                            self.open_find_dialog(FindTab::Replace);
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+Shift+D)", tr.tr("search.find_in_dir")))
                            .clicked()
                        {
                            self.open_find_dialog(FindTab::FindInDir);
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("search.mark")).clicked() {
                            self.open_find_dialog(FindTab::Mark);
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("search.batch_find")).clicked() {
                            self.dialogs.batch_find.open = true;
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+G)", tr.tr("search.goto_line")))
                            .clicked()
                        {
                            self.dialogs.goto.open = true;
                            ui.close_menu();
                        }
                        ui.separator();

                        // All 10 Bookmark Operations
                        ui.menu_button(tr.tr("search.bookmarks"), |ui| {
                            if ui
                                .button(
                                    tr.pick("切换书签  (Ctrl+F2)", "Toggle Bookmark  (Ctrl+F2)"),
                                )
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    let l = tx.doc.selection.head.line;
                                    tx.doc.toggle_bookmark(l);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("下一个书签  (F2)", "Next Bookmark  (F2)"))
                                .clicked()
                            {
                                self.action_jump_bookmark(true);
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick(
                                    "上一个书签  (Shift+F2)",
                                    "Previous Bookmark  (Shift+F2)",
                                ))
                                .clicked()
                            {
                                self.action_jump_bookmark(false);
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("清除全部书签", "Clear All Bookmarks"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.clear_bookmarks();
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .button(tr.pick("复制书签行", "Copy Bookmarked Lines"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text() {
                                    let s = tx.doc.copy_bookmarked_lines();
                                    self.write_clipboard(&s);
                                    self.notify(tr.pick("已复制书签行", "Copied bookmarked lines"));
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("剪切书签行", "Cut Bookmarked Lines"))
                                .clicked()
                            {
                                let cut = self
                                    .active_text_mut()
                                    .map(|tx| tx.doc.cut_bookmarked_lines());
                                if let Some(s) = cut {
                                    self.write_clipboard(&s);
                                    self.notify(tr.pick("已剪切书签行", "Cut bookmarked lines"));
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(
                                    tr.pick(
                                        "粘贴以替换书签行",
                                        "Paste to Replace Bookmarked Lines",
                                    ),
                                )
                                .clicked()
                            {
                                let clip = self.read_clipboard();
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.paste_to_bookmarked_lines(&clip);
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("删除书签行", "Delete Bookmarked Lines"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.delete_bookmarked_lines();
                                }
                                ui.close_menu();
                            }
                            if ui
                                .button(tr.pick("删除未标记书签的行", "Delete Unbookmarked Lines"))
                                .clicked()
                            {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.delete_unbookmarked_lines();
                                }
                                ui.close_menu();
                            }
                            if ui.button(tr.pick("反选书签", "Invert Bookmarks")).clicked() {
                                if let Some(tx) = self.active_text_mut() {
                                    tx.doc.invert_bookmarks();
                                }
                                ui.close_menu();
                            }
                        });

                        // 5 Mark Colors
                        ui.menu_button(tr.tr("search.mark_color"), |ui| {
                            for (idx, &style) in MarkStyle::USER_STYLES.iter().enumerate() {
                                let style_lbl = if tr.is_zh() {
                                    format!("标记高亮颜色 {}", idx + 1)
                                } else {
                                    format!("Mark Style Color {}", idx + 1)
                                };
                                if ui
                                    .selectable_label(self.active_mark_style == style, style_lbl)
                                    .clicked()
                                {
                                    self.active_mark_style = style;
                                    self.action_highlight_word();
                                    ui.close_menu();
                                }
                            }
                        });

                        if ui
                            .button(format!("{}  (F8)", tr.tr("search.word_highlight")))
                            .clicked()
                        {
                            self.action_highlight_word();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (F7)", tr.tr("search.clear_highlight")))
                            .clicked()
                        {
                            self.action_clear_highlights();
                            ui.close_menu();
                        }
                    });

                    // ---- 4. VIEW ----
                    ui.menu_button(tr.tr("menu.view"), |ui| {
                        ui.menu_button(tr.tr("view.symbols"), |ui| {
                            if ui
                                .checkbox(&mut self.config.show_spaces, tr.tr("view.show_spaces"))
                                .changed()
                            {
                                self.persist_config();
                            }
                            if ui
                                .checkbox(&mut self.config.show_eol, tr.tr("view.show_eol"))
                                .changed()
                            {
                                self.persist_config();
                            }
                            let mut all = self.config.show_spaces && self.config.show_eol;
                            if ui.checkbox(&mut all, tr.tr("view.show_all")).changed() {
                                self.config.show_spaces = all;
                                self.config.show_eol = all;
                                self.persist_config();
                            }
                        });
                        if ui
                            .checkbox(
                                &mut self.config.show_indent_guide,
                                tr.tr("view.indent_guide"),
                            )
                            .changed()
                        {
                            self.persist_config();
                        }
                        if ui
                            .checkbox(&mut self.config.word_wrap, tr.tr("view.word_wrap"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        if ui
                            .checkbox(&mut self.config.show_web_addr, tr.tr("view.show_web_addr"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        ui.menu_button(tr.tr("view.split"), |ui| {
                            if ui
                                .selectable_label(
                                    self.split_mode == SplitMode::None,
                                    tr.pick("关闭分屏", "Close Split"),
                                )
                                .clicked()
                            {
                                self.set_split_mode(SplitMode::None);
                                ui.close_menu();
                            }
                            if ui
                                .selectable_label(
                                    self.split_mode == SplitMode::Horizontal,
                                    tr.pick("左右分屏 (水平)", "Horizontal Split (Left / Right)"),
                                )
                                .clicked()
                            {
                                self.set_split_mode(SplitMode::Horizontal);
                                ui.close_menu();
                            }
                            if ui
                                .selectable_label(
                                    self.split_mode == SplitMode::Vertical,
                                    tr.pick("上下分屏 (垂直)", "Vertical Split (Top / Bottom)"),
                                )
                                .clicked()
                            {
                                self.set_split_mode(SplitMode::Vertical);
                                ui.close_menu();
                            }
                        });
                        ui.separator();
                        if ui
                            .checkbox(&mut self.config.show_toolbar, tr.tr("view.toolbar"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        ui.menu_button(tr.tr("view.icon_size"), |ui| {
                            for (sz, zh_lbl, en_lbl) in [
                                (ToolbarIconSize::Small24, "24×24 (小)", "24x24"),
                                (ToolbarIconSize::Medium36, "36×36 (中)", "36x36"),
                                (ToolbarIconSize::Large48, "48×48 (大)", "48x48"),
                            ] {
                                if ui
                                    .selectable_label(
                                        self.config.icon_size == sz,
                                        tr.pick(zh_lbl, en_lbl),
                                    )
                                    .clicked()
                                {
                                    self.config.icon_size = sz;
                                    self.persist_config();
                                    ui.close_menu();
                                }
                            }
                        });
                        if ui
                            .checkbox(&mut self.config.show_folder_tree, tr.tr("view.folder_tree"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        if ui
                            .checkbox(&mut self.config.show_file_list, tr.tr("view.file_list"))
                            .changed()
                        {
                            self.persist_config();
                        }
                        ui.checkbox(&mut self.search_dock_open, tr.tr("view.search_result"));

                        let mut md_prev = self
                            .active_text()
                            .map(|tx| tx.show_markdown_preview)
                            .unwrap_or(false);
                        if ui
                            .checkbox(&mut md_prev, tr.tr("view.markdown_preview"))
                            .changed()
                        {
                            if let Some(tx) = self.active_text_mut() {
                                tx.show_markdown_preview = md_prev;
                            }
                        }

                        let mut tail = self
                            .active_text()
                            .map(|tx| tx.doc.tail_mode)
                            .unwrap_or(false);
                        if ui.checkbox(&mut tail, tr.tr("view.tail_f")).changed() {
                            if let Some(tx) = self.active_text_mut() {
                                tx.doc.tail_mode = tail;
                            }
                        }

                        ui.separator();
                        ui.menu_button(tr.tr("view.fold"), |ui| {
                            if ui.button(tr.pick("全部折叠", "Fold All")).clicked() {
                                self.action_fold_level(1, true);
                                ui.close_menu();
                            }
                            if ui.button(tr.pick("全部展开", "Unfold All")).clicked() {
                                self.action_fold_level(1, false);
                                ui.close_menu();
                            }
                            ui.separator();
                            for lvl in 1..=8u8 {
                                ui.horizontal(|ui| {
                                    let fold_lbl = if tr.is_zh() {
                                        format!("折叠第 {lvl} 级 (Alt+{lvl})")
                                    } else {
                                        format!("Fold L{lvl} (Alt+{lvl})")
                                    };
                                    let unfold_lbl = if tr.is_zh() {
                                        format!("展开第 {lvl} 级 (Alt+Shift+{lvl})")
                                    } else {
                                        format!("Unfold L{lvl} (Alt+Shift+{lvl})")
                                    };
                                    if ui.button(fold_lbl).clicked() {
                                        self.action_fold_level(lvl, true);
                                        ui.close_menu();
                                    }
                                    if ui.button(unfold_lbl).clicked() {
                                        self.action_fold_level(lvl, false);
                                        ui.close_menu();
                                    }
                                });
                            }
                        });
                        ui.separator();
                        if ui
                            .button(format!("{}  (Ctrl+=)", tr.tr("view.zoom_in")))
                            .clicked()
                        {
                            self.zoom_in();
                            ui.close_menu();
                        }
                        if ui
                            .button(format!("{}  (Ctrl+-)", tr.tr("view.zoom_out")))
                            .clicked()
                        {
                            self.zoom_out();
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("view.zoom_reset")).clicked() {
                            self.config.font_size = 14.0;
                            self.persist_config();
                            ui.close_menu();
                        }
                    });

                    // ---- 5. ENCODING ----
                    ui.menu_button(tr.tr("menu.encoding"), |ui| {
                        let cur_enc = self.active_text().map(|tx| tx.doc.encoding);
                        ui.label(
                            RichText::new(
                                tr.pick("以指定编码重新解码显示:", "Reload / Interpret As:"),
                            )
                            .small()
                            .weak(),
                        );
                        for &enc in TextEncoding::ALL {
                            let lbl = if tr.is_zh() {
                                format!("以 {} 编码打开", enc.display_name())
                            } else {
                                format!("Encode in {}", enc.display_name())
                            };
                            if ui.selectable_label(cur_enc == Some(enc), lbl).clicked() {
                                self.action_reload_with_encoding(enc);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        ui.label(
                            RichText::new(
                                tr.pick("转换当前文档编码:", "Convert Document Encoding:"),
                            )
                            .small()
                            .weak(),
                        );
                        for &enc in TextEncoding::ALL {
                            let lbl = if tr.is_zh() {
                                format!("转换为 {} 编码", enc.display_name())
                            } else {
                                format!("Convert to {}", enc.display_name())
                            };
                            if ui.button(lbl).clicked() {
                                self.action_convert_encoding(enc);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        if ui.button(tr.tr("tools.batch_encode")).clicked() {
                            self.dialogs.batch_encode.open = true;
                            ui.close_menu();
                        }
                    });

                    // ---- 6. LANGUAGE (All 65+ languages A..Z + Top-level + UserDefine) ----
                    ui.menu_button(tr.tr("menu.language"), |ui| {
                        let cur_lang = self
                            .active_text()
                            .map(|tx| tx.doc.language_id.clone())
                            .unwrap_or_default();
                        for (id, label) in [
                            ("txt", tr.pick("纯文本 (TXT)", "Plain Text (TXT)")),
                            ("xml", "XML"),
                            ("yaml", "YAML"),
                            ("toml", "TOML"),
                            ("json", "JSON"),
                            ("markdown", "Markdown"),
                            ("rust", "Rust"),
                            ("cpp", "C++"),
                            ("python", "Python"),
                        ] {
                            if ui.selectable_label(cur_lang == id, label).clicked() {
                                self.set_active_language(id);
                                ui.close_menu();
                            }
                        }
                        ui.separator();
                        let groups = self.catalog.grouped_by_letter();
                        let owned_groups: Vec<(char, Vec<(String, String)>)> = groups
                            .into_iter()
                            .map(|(ch, specs)| {
                                (
                                    ch,
                                    specs
                                        .into_iter()
                                        .map(|s| (s.id.clone(), s.display_name.clone()))
                                        .collect(),
                                )
                            })
                            .collect();
                        for (letter, items) in owned_groups {
                            ui.menu_button(letter.to_string(), |ui| {
                                for (id, name) in items {
                                    let disp = tr.language_name(&id, &name);
                                    if ui.selectable_label(cur_lang == id, disp).clicked() {
                                        self.set_active_language(&id);
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                        if !self.catalog.user_languages.is_empty() {
                            ui.separator();
                            let ulangs: Vec<String> = self
                                .catalog
                                .user_languages
                                .iter()
                                .map(|u| u.name.clone())
                                .collect();
                            ui.menu_button(tr.pick("自定义语言", "User-Defined"), |ui| {
                                for name in ulangs {
                                    let uid = format!("user:{name}");
                                    if ui.selectable_label(cur_lang == uid, &name).clicked() {
                                        self.set_active_language(&uid);
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });

                    // ---- 7. COMPARE ----
                    ui.menu_button(tr.tr("menu.compare"), |ui| {
                        if ui.button(tr.tr("compare.file")).clicked() {
                            self.action_pick_file_compare();
                            ui.close_menu();
                        }
                        if ui
                            .button(tr.pick("新建空白粘贴对比", "New Empty Paste-to-Compare"))
                            .clicked()
                        {
                            self.open_empty_paste_compare();
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("compare.dir")).clicked() {
                            self.action_pick_dir_compare();
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("compare.bin")).clicked() {
                            self.action_pick_bin_compare();
                            ui.close_menu();
                        }
                        if !self.config.recent_compares.is_empty() {
                            ui.separator();
                            let pairs = self.config.recent_compares.clone();
                            ui.menu_button(tr.pick("最近对比记录", "Recent Compares"), |ui| {
                                for (l, r) in pairs {
                                    let lbl = format!(
                                        "{} ↔ {}",
                                        l.file_name().unwrap_or_default().to_string_lossy(),
                                        r.file_name().unwrap_or_default().to_string_lossy()
                                    );
                                    if ui.button(lbl).clicked() {
                                        self.open_file_compare_paths(l, r);
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    });

                    // ---- 8. MACRO ----
                    ui.menu_button(tr.tr("menu.macro"), |ui| {
                        let rec = self.macro_rec.is_recording();
                        if ui
                            .add_enabled(!rec, egui::Button::new(tr.tr("macro.start")))
                            .clicked()
                        {
                            self.macro_rec.start();
                            self.notify(tr.pick("已开始录制宏", "Macro recording started"));
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(rec, egui::Button::new(tr.tr("macro.stop")))
                            .clicked()
                        {
                            let n = self.macro_rec.stop().len();
                            let msg = if tr.is_zh() {
                                format!("已停止录制宏 (共 {n} 个操作)")
                            } else {
                                format!("Macro recording stopped ({n} actions)")
                            };
                            self.notify(msg);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(tr.tr("macro.play")).clicked() {
                            self.action_play_macro(None, 1);
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("macro.play_multi")).clicked() {
                            self.dialogs.macro_dlg.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("macro.save")).clicked() {
                            self.dialogs.macro_dlg.open = true;
                            ui.close_menu();
                        }
                    });

                    // ---- 9. TOOLS ----
                    ui.menu_button(tr.tr("menu.tools"), |ui| {
                        if ui.button(tr.tr("tools.md5")).clicked() {
                            self.dialogs.hash.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("tools.base64")).clicked() {
                            if let Some(tx) = self.active_text() {
                                let sel = tx.doc.selected_text();
                                if !sel.is_empty() {
                                    self.dialogs.base64_url.input = sel;
                                }
                            }
                            self.dialogs.base64_url.open = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(
                            tr.pick("代码格式化 / 压缩", "Format / Minify"),
                            |ui| {
                                if ui.button(tr.tr("tools.format_json")).clicked() {
                                    self.action_format_json(false);
                                    ui.close_menu();
                                }
                                if ui.button(tr.tr("tools.minify_json")).clicked() {
                                    self.action_format_json(true);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(tr.tr("tools.format_xml")).clicked() {
                                    self.action_format_xml(false);
                                    ui.close_menu();
                                }
                                if ui.button(tr.tr("tools.minify_xml")).clicked() {
                                    self.action_format_xml(true);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(tr.tr("tools.format_js")).clicked() {
                                    self.action_format_js(false);
                                    ui.close_menu();
                                }
                                if ui.button(tr.tr("tools.minify_js")).clicked() {
                                    self.action_format_js(true);
                                    ui.close_menu();
                                }
                            },
                        );
                        ui.separator();
                        if ui.button(tr.tr("search.batch_find")).clicked() {
                            self.dialogs.batch_find.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("tools.batch_encode")).clicked() {
                            self.dialogs.batch_encode.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("tools.batch_rename")).clicked() {
                            self.dialogs.batch_rename.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("tools.big_processor")).clicked() {
                            self.dialogs.big_processor.open = true;
                            ui.close_menu();
                        }
                    });

                    // ---- 10. SETTINGS ----
                    ui.menu_button(tr.tr("menu.settings"), |ui| {
                        if ui.button(tr.tr("settings.options")).clicked() {
                            self.dialogs.options_open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("settings.theme")).clicked() {
                            self.dialogs.theme_open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("settings.user_lang")).clicked() {
                            self.dialogs.user_lang.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("settings.lang_ext")).clicked() {
                            self.dialogs.lang_ext.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("settings.shortcuts")).clicked() {
                            self.dialogs.shortcuts.open = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button(tr.tr("settings.ui_lang"), |ui| {
                            for lang in [
                                UiLanguage::Chinese,
                                UiLanguage::English,
                                UiLanguage::Russian,
                            ] {
                                if ui
                                    .selectable_label(
                                        self.config.ui_language == lang,
                                        lang.display_name(),
                                    )
                                    .clicked()
                                {
                                    self.config.ui_language = lang;
                                    self.persist_config();
                                    ui.close_menu();
                                }
                            }
                        });
                    });

                    // ---- 11. PLUGINS ----
                    ui.menu_button(tr.tr("menu.plugin"), |ui| {
                        if ui.button(tr.tr("plugin.manager")).clicked() {
                            self.dialogs.plugins.open = true;
                            ui.close_menu();
                        }
                        if ui.button(tr.tr("plugin.reload")).clicked() {
                            self.plugins.reload();
                            let n = self.plugins.plugins.len();
                            let msg = if tr.is_zh() {
                                format!("已重新加载 {n} 个 Lua 插件")
                            } else {
                                format!("Reloaded {n} Lua plugins")
                            };
                            self.notify(msg);
                            ui.close_menu();
                        }
                        if !self.plugins.plugins.is_empty() {
                            ui.separator();
                            let enabled_plugins: Vec<_> = self
                                .plugins
                                .plugins
                                .iter()
                                .filter(|pl| pl.enabled)
                                .cloned()
                                .collect();
                            for plug in enabled_plugins {
                                let plug_name = tr.plugin_name(&plug.id, &plug.name);
                                ui.menu_button(plug_name, |ui| {
                                    for act in &plug.actions {
                                        let act_lbl =
                                            tr.plugin_action_label(&plug.id, &act.id, &act.label);
                                        if ui.button(act_lbl).clicked() {
                                            self.action_run_plugin(&plug.id, &act.id);
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }
                        }
                    });

                    // ---- 12. HELP ----
                    ui.menu_button(tr.tr("menu.help"), |ui| {
                        if ui.button(tr.tr("help.check_updates")).clicked() {
                            self.action_check_for_updates(true);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button(tr.tr("help.about")).clicked() {
                            self.dialogs.about_open = true;
                            ui.close_menu();
                        }
                    });
                });
            });
    }

    pub fn render_toolbar(&mut self, ctx: &Context) {
        let tr = self.i18n();
        let p = self.theme.palette.clone();
        let sz = self.config.icon_size.px();

        egui::TopBottomPanel::top("main_toolbar")
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(p.toolbar_bg))
                    .stroke(Stroke::new(0.5_f32, to_color32(p.border)))
                    .inner_margin(egui::Margin::symmetric(8, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;

                    if icon_button(
                        ui,
                        ToolIcon::NewFile,
                        sz,
                        false,
                        true,
                        tr.pick("新建文件 (Ctrl+N)", "New File (Ctrl+N)"),
                    )
                    .clicked()
                    {
                        self.new_untitled_tab();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::OpenFile,
                        sz,
                        false,
                        true,
                        tr.pick("打开文件 (Ctrl+O)", "Open File (Ctrl+O)"),
                    )
                    .clicked()
                    {
                        self.action_open_dialog(false);
                    }
                    let dirty = self
                        .tabs
                        .get(self.active_tab)
                        .map(TabContent::is_modified)
                        .unwrap_or(false);
                    if icon_button(
                        ui,
                        ToolIcon::Save,
                        sz,
                        dirty,
                        true,
                        tr.pick("保存 (Ctrl+S)", "Save (Ctrl+S)"),
                    )
                    .clicked()
                    {
                        self.action_save_current();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::SaveAll,
                        sz,
                        false,
                        true,
                        tr.pick("全部保存 (Ctrl+Shift+S)", "Save All (Ctrl+Shift+S)"),
                    )
                    .clicked()
                    {
                        self.save_all_file_backed();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Close,
                        sz,
                        false,
                        true,
                        tr.pick("关闭标签页 (Ctrl+W)", "Close Tab (Ctrl+W)"),
                    )
                    .clicked()
                    {
                        self.request_close_tab(self.active_tab);
                    }

                    ui.separator();
                    let can_undo = self
                        .active_text()
                        .map(|t| t.doc.can_undo())
                        .unwrap_or(false);
                    let can_redo = self
                        .active_text()
                        .map(|t| t.doc.can_redo())
                        .unwrap_or(false);
                    if icon_button(
                        ui,
                        ToolIcon::Undo,
                        sz,
                        false,
                        can_undo,
                        tr.pick("撤销 (Ctrl+Z)", "Undo (Ctrl+Z)"),
                    )
                    .clicked()
                    {
                        self.action_undo();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Redo,
                        sz,
                        false,
                        can_redo,
                        tr.pick("重做 (Ctrl+Y)", "Redo (Ctrl+Y)"),
                    )
                    .clicked()
                    {
                        self.action_redo();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Cut,
                        sz,
                        false,
                        true,
                        tr.pick("剪切 (Ctrl+X)", "Cut (Ctrl+X)"),
                    )
                    .clicked()
                    {
                        self.action_cut();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Copy,
                        sz,
                        false,
                        true,
                        tr.pick("复制 (Ctrl+C)", "Copy (Ctrl+C)"),
                    )
                    .clicked()
                    {
                        self.action_copy();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Paste,
                        sz,
                        false,
                        true,
                        tr.pick("粘贴 (Ctrl+V)", "Paste (Ctrl+V)"),
                    )
                    .clicked()
                    {
                        self.action_paste();
                    }

                    ui.separator();
                    if icon_button(
                        ui,
                        ToolIcon::Find,
                        sz,
                        false,
                        true,
                        tr.pick("查找 (Ctrl+F)", "Find (Ctrl+F)"),
                    )
                    .clicked()
                    {
                        self.open_find_dialog(FindTab::Find);
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Replace,
                        sz,
                        false,
                        true,
                        tr.pick("替换 (Ctrl+H)", "Replace (Ctrl+H)"),
                    )
                    .clicked()
                    {
                        self.open_find_dialog(FindTab::Replace);
                    }
                    if icon_button(
                        ui,
                        ToolIcon::Mark,
                        sz,
                        false,
                        true,
                        tr.pick("高亮选中单词 (F8)", "Highlight Selected Word (F8)"),
                    )
                    .clicked()
                    {
                        self.action_highlight_word();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::ClearMark,
                        sz,
                        false,
                        true,
                        tr.pick("清除全部高亮 (F7)", "Clear Highlights (F7)"),
                    )
                    .clicked()
                    {
                        self.action_clear_highlights();
                    }

                    ui.separator();
                    if icon_button(
                        ui,
                        ToolIcon::ZoomIn,
                        sz,
                        false,
                        true,
                        tr.pick("放大字体 (Ctrl+=)", "Zoom In (Ctrl+=)"),
                    )
                    .clicked()
                    {
                        self.zoom_in();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::ZoomOut,
                        sz,
                        false,
                        true,
                        tr.pick("缩小字体 (Ctrl+-)", "Zoom Out (Ctrl+-)"),
                    )
                    .clicked()
                    {
                        self.zoom_out();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::WordWrap,
                        sz,
                        self.config.word_wrap,
                        true,
                        tr.pick("自动换行 (Alt+Z)", "Word Wrap (Alt+Z)"),
                    )
                    .clicked()
                    {
                        self.config.word_wrap = !self.config.word_wrap;
                        self.persist_config();
                    }
                    let ws_on = self.config.show_spaces || self.config.show_eol;
                    if icon_button(
                        ui,
                        ToolIcon::Whitespace,
                        sz,
                        ws_on,
                        true,
                        tr.pick("显示空格与行尾符", "Show Whitespace & EOL"),
                    )
                    .clicked()
                    {
                        let next = !ws_on;
                        self.config.show_spaces = next;
                        self.config.show_eol = next;
                        self.persist_config();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::IndentGuide,
                        sz,
                        self.config.show_indent_guide,
                        true,
                        tr.pick("缩进参考线", "Indent Guide"),
                    )
                    .clicked()
                    {
                        self.config.show_indent_guide = !self.config.show_indent_guide;
                        self.persist_config();
                    }
                    let tail_on = self.active_text().map(|t| t.doc.tail_mode).unwrap_or(false);
                    if icon_button(
                        ui,
                        ToolIcon::TailF,
                        sz,
                        tail_on,
                        true,
                        tr.pick("实时监控刷新 (Tail -f)", "Live Tail -f Monitoring"),
                    )
                    .clicked()
                    {
                        if let Some(tx) = self.active_text_mut() {
                            tx.doc.tail_mode = !tx.doc.tail_mode;
                        }
                    }

                    ui.separator();
                    let is_rec = self.macro_rec.is_recording();
                    if icon_button(
                        ui,
                        ToolIcon::MacroRec,
                        sz,
                        is_rec,
                        !is_rec,
                        tr.pick("开始录制宏", "Start Recording Macro"),
                    )
                    .clicked()
                    {
                        self.macro_rec.start();
                        self.notify(tr.pick("已开始录制宏", "Macro recording started"));
                    }
                    if icon_button(
                        ui,
                        ToolIcon::MacroStop,
                        sz,
                        false,
                        is_rec,
                        tr.pick("停止录制宏", "Stop Recording Macro"),
                    )
                    .clicked()
                    {
                        let n = self.macro_rec.stop().len();
                        let msg = if tr.is_zh() {
                            format!("已停止录制宏 (共 {n} 个操作)")
                        } else {
                            format!("Macro stopped ({n} actions)")
                        };
                        self.notify(msg);
                    }
                    if icon_button(
                        ui,
                        ToolIcon::MacroPlay,
                        sz,
                        false,
                        !self.macro_rec.last_actions().is_empty(),
                        tr.pick("回放上次宏", "Play Last Macro"),
                    )
                    .clicked()
                    {
                        self.action_play_macro(None, 1);
                    }

                    ui.separator();
                    if icon_button(
                        ui,
                        ToolIcon::FileCompare,
                        sz,
                        false,
                        true,
                        tr.pick("文件对比", "File Compare"),
                    )
                    .clicked()
                    {
                        self.action_pick_file_compare();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::DirCompare,
                        sz,
                        false,
                        true,
                        tr.pick("文件夹对比", "Directory Compare"),
                    )
                    .clicked()
                    {
                        self.action_pick_dir_compare();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::BinCompare,
                        sz,
                        false,
                        true,
                        tr.pick("二进制对比", "Binary Compare"),
                    )
                    .clicked()
                    {
                        self.action_pick_bin_compare();
                    }

                    ui.separator();
                    if icon_button(
                        ui,
                        ToolIcon::FolderTree,
                        sz,
                        self.config.show_folder_tree,
                        true,
                        tr.pick("切换文件夹资源管理器", "Toggle Folder Explorer"),
                    )
                    .clicked()
                    {
                        self.config.show_folder_tree = !self.config.show_folder_tree;
                        self.persist_config();
                    }
                    if icon_button(
                        ui,
                        ToolIcon::FileList,
                        sz,
                        self.config.show_file_list,
                        true,
                        tr.pick("切换打开文件列表面板", "Toggle Open File List"),
                    )
                    .clicked()
                    {
                        self.config.show_file_list = !self.config.show_file_list;
                        self.persist_config();
                    }
                    let md_on = self
                        .active_text()
                        .map(|t| t.show_markdown_preview)
                        .unwrap_or(false);
                    if icon_button(
                        ui,
                        ToolIcon::Markdown,
                        sz,
                        md_on,
                        true,
                        tr.pick("切换 Markdown 实时预览", "Toggle Markdown Live Preview"),
                    )
                    .clicked()
                    {
                        if let Some(tx) = self.active_text_mut() {
                            tx.show_markdown_preview = !tx.show_markdown_preview;
                        }
                    }

                    // Hex / BigFile page navigation shortcuts right in toolbar (matching Notepad--!)
                    let is_paged = matches!(
                        self.tabs.get(self.active_tab),
                        Some(TabContent::Hex(_) | TabContent::BigFile(_))
                    );
                    if is_paged {
                        ui.separator();
                        if icon_button(
                            ui,
                            ToolIcon::HexPrev,
                            sz,
                            false,
                            true,
                            tr.pick("上一页 / 上一数据块", "Previous Hex/BigFile Page"),
                        )
                        .clicked()
                        {
                            self.action_paged_prev();
                        }
                        if icon_button(
                            ui,
                            ToolIcon::HexNext,
                            sz,
                            false,
                            true,
                            tr.pick("下一页 / 下一数据块", "Next Hex/BigFile Page"),
                        )
                        .clicked()
                        {
                            self.action_paged_next();
                        }
                        if icon_button(
                            ui,
                            ToolIcon::HexGoto,
                            sz,
                            false,
                            true,
                            tr.pick("跳转到地址 / 行号 (Ctrl+G)", "Goto Address/Line (Ctrl+G)"),
                        )
                        .clicked()
                        {
                            self.dialogs.goto.open = true;
                        }
                    }
                });
            });
    }

    pub fn render_tab_bar(&mut self, ctx: &Context) {
        let tr = self.i18n();
        let p = self.theme.palette.clone();
        let mut switch_to: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut close_others: Option<usize> = None;
        let mut close_left: Option<usize> = None;
        let mut close_right: Option<usize> = None;
        let mut reopen_text_idx: Option<usize> = None;
        let mut reopen_hex_idx: Option<usize> = None;
        let mut set_cmp_left_idx: Option<usize> = None;
        let mut set_cmp_right_idx: Option<usize> = None;
        let mut save_as_idx: Option<usize> = None;
        let mut open_explorer_idx: Option<usize> = None;
        let mut toggle_ro_idx: Option<usize> = None;
        let mut open_split_idx: Option<usize> = None;
        let mut swap_tabs: Option<(usize, usize)> = None;
        let mut create_new = false;
        let mut tab_rects: Vec<(usize, egui::Rect)> = Vec::with_capacity(self.tabs.len());

        egui::TopBottomPanel::top("document_tab_bar")
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(p.panel_bg))
                    .stroke(Stroke::new(0.5_f32, to_color32(p.border)))
                    .inner_margin(egui::Margin::symmetric(6, 3)),
            )
            .show(ctx, |ui| {
                ScrollArea::horizontal()
                    .id_salt("tabs_hscroll")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for idx in 0..self.tabs.len() {
                                let tab = &self.tabs[idx];
                                let is_active = idx == self.active_tab;
                                let is_dragging = self.dragging_tab == Some(idx);
                                let dirty = tab.is_modified();
                                let title = tab.title_localized(tr);
                                let hover_path = tab
                                    .file_path()
                                    .map(|fp| fp.display().to_string())
                                    .unwrap_or_else(|| title.clone());
                                let is_text_tab = tab.as_text().is_some();
                                let is_read_only =
                                    tab.as_text().map(|t| t.doc.read_only).unwrap_or(false);

                                let fill = if is_dragging {
                                    to_color32(p.current_line_bg)
                                } else if is_active {
                                    to_color32(p.bg)
                                } else {
                                    to_color32(p.toolbar_bg)
                                };
                                let stroke = if is_active || is_dragging {
                                    Stroke::new(1.2_f32, to_color32(p.accent))
                                } else {
                                    Stroke::new(0.8_f32, to_color32(p.border))
                                };

                                let frame_resp = egui::Frame::NONE
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius {
                                        nw: 6,
                                        ne: 6,
                                        sw: 2,
                                        se: 2,
                                    })
                                    .inner_margin(egui::Margin::symmetric(9, 4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            if dirty {
                                                ui.label(
                                                    RichText::new("●")
                                                        .size(9.0)
                                                        .color(to_color32(p.modified_bar)),
                                                );
                                            }
                                            let label_text = if is_active {
                                                RichText::new(&title).strong()
                                            } else {
                                                RichText::new(&title)
                                            };
                                            let lbl_resp = ui
                                                .add(
                                                    egui::Label::new(label_text)
                                                        .sense(Sense::click_and_drag()),
                                                )
                                                .on_hover_text(&hover_path);
                                            if lbl_resp.clicked() {
                                                switch_to = Some(idx);
                                            }
                                            if lbl_resp.drag_started() {
                                                self.dragging_tab = Some(idx);
                                            }
                                            if lbl_resp.drag_stopped() {
                                                self.dragging_tab = None;
                                            }
                                            if lbl_resp.middle_clicked() {
                                                close_idx = Some(idx);
                                            }

                                            // Full Notepad-- Tab Right-Click Context Menu!
                                            lbl_resp.context_menu(|ui| {
                                                if ui
                                                    .button(tr.pick(
                                                        "关闭当前文档",
                                                        "Close Current Document",
                                                    ))
                                                    .clicked()
                                                {
                                                    close_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(tr.pick(
                                                        "关闭其他文档",
                                                        "Close Non-Current Documents",
                                                    ))
                                                    .clicked()
                                                {
                                                    close_others = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(
                                                        tr.pick("关闭左侧全部", "Close Left All"),
                                                    )
                                                    .clicked()
                                                {
                                                    close_left = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(
                                                        tr.pick("关闭右侧全部", "Close Right All"),
                                                    )
                                                    .clicked()
                                                {
                                                    close_right = Some(idx);
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                if ui
                                                    .button(
                                                        tr.pick(
                                                            "在分屏中打开",
                                                            "Open in Split Pane",
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    open_split_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if is_text_tab {
                                                    let mut ro_flag = is_read_only;
                                                    if ui
                                                        .checkbox(
                                                            &mut ro_flag,
                                                            tr.tr("edit.read_only"),
                                                        )
                                                        .clicked()
                                                    {
                                                        toggle_ro_idx = Some(idx);
                                                        ui.close_menu();
                                                    }
                                                }
                                                ui.separator();
                                                if ui.button(tr.tr("file.save_as")).clicked() {
                                                    save_as_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(tr.pick(
                                                        "在文件管理器中显示...",
                                                        "Show File in Explorer...",
                                                    ))
                                                    .clicked()
                                                {
                                                    open_explorer_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                if ui
                                                    .button(tr.pick(
                                                        "以文本模式重新打开",
                                                        "Reload With Text Mode",
                                                    ))
                                                    .clicked()
                                                {
                                                    reopen_text_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(tr.pick(
                                                        "以十六进制模式重新打开",
                                                        "Reload With Hex Mode",
                                                    ))
                                                    .clicked()
                                                {
                                                    reopen_hex_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                if ui
                                                    .button(tr.pick(
                                                        "设为左侧对比文件",
                                                        "Select Left Compare File",
                                                    ))
                                                    .clicked()
                                                {
                                                    set_cmp_left_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui
                                                    .button(tr.pick(
                                                        "设为右侧对比文件并开始对比",
                                                        "Select Right Compare File & Diff",
                                                    ))
                                                    .clicked()
                                                {
                                                    set_cmp_right_idx = Some(idx);
                                                    ui.close_menu();
                                                }
                                            });

                                            if ui
                                                .small_button("×")
                                                .on_hover_text(tr.pick("关闭标签页", "Close tab"))
                                                .clicked()
                                            {
                                                close_idx = Some(idx);
                                            }
                                        });
                                    });

                                tab_rects.push((idx, frame_resp.response.rect));
                                if frame_resp.response.middle_clicked() {
                                    close_idx = Some(idx);
                                }
                            }

                            if ui
                                .small_button(" + ")
                                .on_hover_text(tr.pick("新建标签页 (Ctrl+N)", "New Tab (Ctrl+N)"))
                                .clicked()
                            {
                                create_new = true;
                            }
                        });
                    });
            });

        // Complete drag-and-drop tab reordering smoothly when dragging over a sibling tab.
        if let Some(drag_idx) = self.dragging_tab {
            if ctx.input(|i| !i.pointer.primary_down()) {
                self.dragging_tab = None;
            } else if let Some(ptr) = ctx.input(|i| i.pointer.interact_pos()) {
                for (target_idx, rect) in tab_rects {
                    if target_idx != drag_idx && rect.contains(ptr) {
                        swap_tabs = Some((drag_idx, target_idx));
                        break;
                    }
                }
            }
        }
        if let Some((from, to)) = swap_tabs {
            self.reorder_tab(from, to);
            self.dragging_tab = Some(to);
        }

        if let Some(i) = switch_to {
            self.active_tab = i;
            self.active_pane_is_secondary = false;
        }
        if let Some(i) = open_split_idx {
            self.open_tab_in_split(i);
        }
        if let Some(i) = toggle_ro_idx {
            if let Some(TabContent::Text(tx)) = self.tabs.get_mut(i) {
                tx.doc.read_only = !tx.doc.read_only;
            }
        }
        if let Some(i) = close_idx {
            self.request_close_tab(i);
        }
        if let Some(i) = close_others {
            self.request_close_others(i);
        }
        if let Some(i) = close_left {
            self.request_close_left(i);
        }
        if let Some(i) = close_right {
            self.request_close_right(i);
        }
        if let Some(i) = save_as_idx {
            self.active_tab = i;
            self.action_save_as_current();
        }
        if let Some(i) = open_explorer_idx {
            if let Some(parent) = self
                .tabs
                .get(i)
                .and_then(|t| t.file_path())
                .and_then(|p| p.parent())
            {
                let _ = open_in_os(&parent.display().to_string());
            }
        }
        if let Some(i) = reopen_text_idx {
            self.active_tab = i;
            self.reopen_active_as_text();
        }
        if let Some(i) = reopen_hex_idx {
            self.active_tab = i;
            self.reopen_active_as_hex();
        }
        if let Some(i) = set_cmp_left_idx {
            if let Some(path) = self.tabs.get(i).and_then(|t| t.file_path()).cloned() {
                self.pending_cmp_left = Some(path.clone());
                let msg = if tr.is_zh() {
                    format!("已设为左侧对比文件: {}", path.display())
                } else {
                    format!("Selected Left Compare File: {}", path.display())
                };
                self.notify(msg);
            }
        }
        if let Some(i) = set_cmp_right_idx {
            if let Some(right) = self.tabs.get(i).and_then(|t| t.file_path()).cloned() {
                if let Some(left) = self.pending_cmp_left.clone() {
                    self.open_file_compare_paths(left, right);
                } else {
                    self.notify(tr.pick(
                        "请先通过标签右键选择左侧对比文件",
                        "Select a Left Compare File first via tab right-click",
                    ));
                }
            }
        }
        if create_new {
            self.new_untitled_tab();
        }
    }

    pub fn render_status_bar(&mut self, ctx: &Context) {
        let tr = self.i18n();
        let p = self.theme.palette.clone();
        let zoom_pct = ((self.config.font_size / 14.0) * 100.0).round() as i32;

        egui::TopBottomPanel::bottom("main_status_bar")
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(p.panel_bg))
                    .stroke(Stroke::new(0.5_f32, to_color32(p.border)))
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Left side: Mode + Cursor/Lines/Sel stats + transient toast
                    match self.tabs.get(self.active_tab) {
                        Some(TabContent::Text(tx)) => {
                            let head = tx.doc.selection.head;
                            let sel_len = tx.doc.selected_text().chars().count();
                            let sel_lines = if sel_len > 0 {
                                tx.doc.selected_text().matches('\n').count() + 1
                            } else {
                                0
                            };
                            let col_badge = if tx.doc.column_mode {
                                tr.pick(" [列块]", " [COL]")
                            } else {
                                ""
                            };
                            let tail_badge = if tx.doc.tail_mode {
                                tr.pick(" [实时监控]", " [TAIL-F]")
                            } else {
                                ""
                            };
                            let ro_badge = if tx.doc.read_only {
                                tr.pick(" [只读]", " [RO]")
                            } else {
                                ""
                            };
                            let multi_badge = if tx.doc.has_extra_cursors() {
                                let n = tx.doc.extra_cursors.len() + 1;
                                if tr.is_zh() {
                                    format!(" [多光标×{n}]")
                                } else if tr.is_ru() {
                                    format!(" [Курсоров×{n}]")
                                } else {
                                    format!(" [Cursors×{n}]")
                                }
                            } else {
                                String::new()
                            };
                            let stats = if tr.is_zh() {
                                format!(
                                    "行 {}, 列 {}   |   选中 {} ({} 行)   |   总行数: {}   总字符: {}{}{}{}{}",
                                    head.line + 1,
                                    head.col + 1,
                                    sel_len,
                                    sel_lines,
                                    tx.doc.line_count(),
                                    tx.doc.len_chars(),
                                    col_badge,
                                    tail_badge,
                                    ro_badge,
                                    multi_badge
                                )
                            } else if tr.is_ru() {
                                format!(
                                    "Стр {}, Стлб {}   |   Выд {} ({} стр)   |   Строк: {}   Симв: {}{}{}{}{}",
                                    head.line + 1,
                                    head.col + 1,
                                    sel_len,
                                    sel_lines,
                                    tx.doc.line_count(),
                                    tx.doc.len_chars(),
                                    col_badge,
                                    tail_badge,
                                    ro_badge,
                                    multi_badge
                                )
                            } else {
                                format!(
                                    "Ln {}, Col {}   |   Sel {} ({} ln)   |   Lines: {}   Chars: {}{}{}{}{}",
                                    head.line + 1,
                                    head.col + 1,
                                    sel_len,
                                    sel_lines,
                                    tx.doc.line_count(),
                                    tx.doc.len_chars(),
                                    col_badge,
                                    tail_badge,
                                    ro_badge,
                                    multi_badge
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        Some(TabContent::BigFile(bf)) => {
                            let stats = if tr.is_zh() {
                                format!(
                                    "{}   |   数据块 {}/{}   |   {}",
                                    open_mode_name(bf.reader.mode, tr),
                                    bf.reader.current_block() + 1,
                                    bf.reader.block_count(),
                                    crate::views::format_bytes(bf.reader.file_size)
                                )
                            } else {
                                format!(
                                    "{}   |   Block {}/{}   |   {}",
                                    open_mode_name(bf.reader.mode, tr),
                                    bf.reader.current_block() + 1,
                                    bf.reader.block_count(),
                                    crate::views::format_bytes(bf.reader.file_size)
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        Some(TabContent::Hex(hx)) => {
                            let stats = if tr.is_zh() {
                                format!(
                                    "十六进制   |   光标偏移: 0x{:08X}   |   大小: {}",
                                    hx.hex.cursor_offset,
                                    crate::views::format_bytes(hx.hex.file_size)
                                )
                            } else {
                                format!(
                                    "HEX   |   Cursor: 0x{:08X}   |   Size: {}",
                                    hx.hex.cursor_offset,
                                    crate::views::format_bytes(hx.hex.file_size)
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        Some(TabContent::FileCompare(fc)) => {
                            let stats = if tr.is_zh() {
                                format!(
                                    "文件对比   |   差异块: {}   修改行: {}   仅左: {}   仅右: {}",
                                    fc.diff.hunks.len(),
                                    fc.diff.modified_lines,
                                    fc.diff.left_only_lines,
                                    fc.diff.right_only_lines
                                )
                            } else {
                                format!(
                                    "File Compare   |   Hunks: {}   Mod: {}   Left+: {}   Right+: {}",
                                    fc.diff.hunks.len(),
                                    fc.diff.modified_lines,
                                    fc.diff.left_only_lines,
                                    fc.diff.right_only_lines
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        Some(TabContent::DirCompare(dc)) => {
                            let stats = if tr.is_zh() {
                                format!(
                                    "目录对比   |   差异: {}   仅左: {}   仅右: {}   相同: {}",
                                    dc.summary.different_count,
                                    dc.summary.left_only_count,
                                    dc.summary.right_only_count,
                                    dc.summary.equal_count
                                )
                            } else {
                                format!(
                                    "Dir Compare   |   Diff: {}   Left+: {}   Right+: {}   Eq: {}",
                                    dc.summary.different_count,
                                    dc.summary.left_only_count,
                                    dc.summary.right_only_count,
                                    dc.summary.equal_count
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        Some(TabContent::BinCompare(bc)) => {
                            let stats = if tr.is_zh() {
                                format!("二进制对比   |   差异字节数: {}", bc.result.total_diff_bytes)
                            } else {
                                format!(
                                    "Binary Compare   |   Diff Bytes: {}",
                                    bc.result.total_diff_bytes
                                )
                            };
                            ui.label(RichText::new(stats).small());
                        }
                        None => {}
                    }

                    if let Some((job_label, frac, cancel_flag)) = self.jobs.primary_status() {
                        ui.separator();
                        ui.label(
                            RichText::new(job_label)
                                .small()
                                .color(to_color32(p.accent)),
                        );
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(90.0)
                                .show_percentage(),
                        );
                        if ui.small_button(tr.pick("取消", "Cancel")).clicked() {
                            cancel_flag.store(true, Ordering::Relaxed);
                        }
                    } else if !self.status_toast.is_empty() {
                        ui.separator();
                        ui.label(
                            RichText::new(&self.status_toast)
                                .small()
                                .strong()
                                .color(to_color32(p.accent)),
                        );
                    }

                    // Right side: clickable Zoom, Theme, Language, EOL, Encoding
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Zoom clickable reset
                        if ui
                            .small_button(format!("{zoom_pct}%"))
                            .on_hover_text(tr.pick(
                                "点击重置缩放为 100%",
                                "Click to reset zoom to 100%",
                            ))
                            .clicked()
                        {
                            self.config.font_size = 14.0;
                            self.persist_config();
                        }

                        // Quick theme selector
                        let theme_label = if self.theme.name == self.config.theme.display_name() {
                            tr.theme_name(self.config.theme)
                        } else {
                            self.theme.name.as_str()
                        };
                        ui.menu_button(RichText::new(theme_label).small(), |ui| {
                            for &tid in ThemeId::ALL {
                                if ui
                                    .selectable_label(self.config.theme == tid, tr.theme_name(tid))
                                    .clicked()
                                {
                                    self.config.theme = tid;
                                    self.theme = Theme::builtin(tid);
                                    apply_theme_visuals(ctx, &self.theme);
                                    self.persist_config();
                                    ui.close_menu();
                                }
                            }
                        });

                        if let Some((lang_id, lang_name, eol, enc)) = self.active_text().map(|tx| {
                            (
                                tx.doc.language_id.clone(),
                                self.catalog.display_name(&tx.doc.language_id),
                                tx.doc.line_ending,
                                tx.doc.encoding,
                            )
                        }) {
                            // Clickable Encoding switcher
                            ui.menu_button(RichText::new(enc.display_name()).small(), |ui| {
                                for &e in TextEncoding::ALL {
                                    let lbl = if tr.is_zh() {
                                        format!("转换为 {} 编码", e.display_name())
                                    } else {
                                        format!("Convert to {}", e.display_name())
                                    };
                                    if ui.selectable_label(enc == e, lbl).clicked() {
                                        self.action_convert_encoding(e);
                                        ui.close_menu();
                                    }
                                }
                            });

                            // Clickable EOL switcher
                            ui.menu_button(RichText::new(eol.short_name()).small(), |ui| {
                                for opt in [LineEnding::Crlf, LineEnding::Lf, LineEnding::Cr] {
                                    if ui
                                        .selectable_label(eol == opt, tr.eol_name(opt))
                                        .clicked()
                                    {
                                        self.set_active_eol(opt);
                                        ui.close_menu();
                                    }
                                }
                            });

                            // Clickable Language switcher
                            let cur_lang_disp = tr.language_name(&lang_id, &lang_name);
                            ui.menu_button(RichText::new(cur_lang_disp).small(), |ui| {
                                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                    let langs: Vec<(String, String)> = self
                                        .catalog
                                        .languages
                                        .iter()
                                        .map(|l| (l.id.clone(), l.display_name.clone()))
                                        .collect();
                                    for (id, name) in langs {
                                        let disp = tr.language_name(&id, &name);
                                        if ui.button(disp).clicked() {
                                            self.set_active_language(&id);
                                            ui.close_menu();
                                        }
                                    }
                                });
                            });
                        }
                    });
                });
            });
    }
}
