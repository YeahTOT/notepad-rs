//! Execution methods for all NotepadRS actions: file I/O, tiered big-file opening,
//! hex & compare tabs, search/replace/batch/dir-find, macros, Lua plugins, folding,
//! commenting, encoding conversion, clipboard, and dialog command dispatch.

use crate::app::{open_in_os, NotepadApp, PendingCloseAction, SplitMode};
use crate::dialogs::{DialogCommand, FindTab};
use crate::fonts::apply_theme_visuals;
use crate::jobs::JobCompletion;
use crate::panels::SearchResultGroup;
use crate::tabs::{
    BigFileTabState, BinCompareTabState, DirCompareTabState, FileCompareTabState, HexTabState,
    TabContent, TextTabState,
};
use egui::Context;
use ndd_bigfile::{apply_universal_op_text, recommend_open_mode, BigFileReader, OpenMode};
use ndd_config::ShortcutAction;
use ndd_core::{
    decode_bytes, detect_encoding, format_js, format_json, format_xml, minify_js, minify_json,
    minify_xml, normalize_to_lf, Document, LineEnding, Position, Selection, TextEncoding,
};
use ndd_diff::{DirCompareOptions, FileDiffRules};
use ndd_hex::{compare_binary_files, HexDocument};
use ndd_search::{
    batch_find, batch_mark, batch_replace, count_matches_in_document, find_all_in_document,
    find_next_in_document, replace_all_in_document, replace_single_in_document,
    DirectorySearchOptions,
};
use ndd_syntax::{render_document_html, Theme};
use std::path::PathBuf;

impl NotepadApp {
    pub fn active_text(&self) -> Option<&TextTabState> {
        let idx = self.focused_tab_index();
        self.tabs.get(idx).and_then(TabContent::as_text)
    }

    pub fn active_text_mut(&mut self) -> Option<&mut TextTabState> {
        let idx = self.focused_tab_index();
        self.tabs.get_mut(idx).and_then(TabContent::as_text_mut)
    }

    pub fn set_split_mode(&mut self, mode: SplitMode) {
        self.split_mode = mode;
        if mode == SplitMode::None {
            self.secondary_tab = None;
            self.active_pane_is_secondary = false;
        } else if self.secondary_tab.is_none() {
            let fallback = if self.tabs.len() > 1 {
                (self.active_tab + 1) % self.tabs.len()
            } else {
                self.active_tab
            };
            self.secondary_tab = Some(fallback);
        }
    }

    pub fn open_tab_in_split(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.split_mode == SplitMode::None {
            self.split_mode = SplitMode::Horizontal;
        }
        self.secondary_tab = Some(idx);
        self.active_pane_is_secondary = true;
    }

    pub fn reorder_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let item = self.tabs.remove(from);
        self.tabs.insert(to, item);
        let remap = |cur: usize| -> usize {
            if cur == from {
                to
            } else if from < to && cur > from && cur <= to {
                cur - 1
            } else if to < from && cur >= to && cur < from {
                cur + 1
            } else {
                cur
            }
        };
        self.active_tab = remap(self.active_tab);
        if let Some(sec) = self.secondary_tab {
            self.secondary_tab = Some(remap(sec));
        }
    }

    pub fn new_untitled_tab(&mut self) {
        let tr = self.i18n();
        let title = if tr.is_zh() {
            format!("新建 {}", self.next_untitled_id)
        } else {
            format!("New {}", self.next_untitled_id)
        };
        self.next_untitled_id += 1;
        let doc = Document::new_untitled(title, self.config.default_new_lang.clone());
        self.tabs
            .push(TabContent::Text(Box::new(TextTabState::new(doc, false))));
        self.active_tab = self.tabs.len() - 1;
    }

    pub fn action_open_dialog(&mut self, force_mode_prompt: bool) {
        let tr = self.i18n();
        let mut dlg = rfd::FileDialog::new().set_title(tr.pick("打开文件", "Open File"));
        if let Some(ref dir) = self.config.last_open_dir {
            dlg = dlg.set_directory(dir);
        }
        if let Some(files) = dlg.pick_files() {
            if let Some(first_parent) = files.first().and_then(|p| p.parent()) {
                self.config.last_open_dir = Some(first_parent.to_path_buf());
                self.persist_config();
            }
            for path in files {
                if force_mode_prompt {
                    if let Ok(rec) = recommend_open_mode(&path, self.config.big_file_threshold_mb) {
                        self.dialogs.big_prompt.selected_mode = rec.recommended;
                        self.dialogs.big_prompt.recommendation = Some(rec);
                        self.dialogs.big_prompt.path = Some(path);
                        self.dialogs.big_prompt.open = true;
                        break;
                    }
                } else {
                    self.open_path_auto(path);
                }
            }
        }
    }

    /// Open a path using Notepad--'s tiered recommendation strategy.
    pub fn open_path_auto(&mut self, path: PathBuf) {
        let tr = self.i18n();
        // Focus existing tab if already open.
        if let Some(existing) = self.tabs.iter().position(|t| t.file_path() == Some(&path)) {
            self.active_tab = existing;
            return;
        }
        match recommend_open_mode(&path, self.config.big_file_threshold_mb) {
            Ok(rec) => match rec.recommended {
                OpenMode::Normal => {
                    self.open_path_in_mode(path, OpenMode::Normal, rec.disable_highlight_and_wrap)
                }
                OpenMode::Hex => self.open_path_in_hex(path),
                mode @ (OpenMode::BigTextIndexed
                | OpenMode::SuperBigStreaming
                | OpenMode::HugeLineChunked) => {
                    self.dialogs.big_prompt.selected_mode = mode;
                    self.dialogs.big_prompt.recommendation = Some(rec);
                    self.dialogs.big_prompt.path = Some(path);
                    self.dialogs.big_prompt.open = true;
                }
            },
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("无法读取文件 {}: {e}", path.display())
                } else {
                    format!("Failed to inspect {}: {e}", path.display())
                };
                self.notify(msg);
            }
        }
    }

    pub fn open_path_in_mode(
        &mut self,
        path: PathBuf,
        mode: OpenMode,
        disable_syntax_for_perf: bool,
    ) {
        let tr = self.i18n();
        match mode {
            OpenMode::Normal => {
                let lang = self.catalog.detect_for_path(&path);
                match Document::open_file(&path, None, lang) {
                    Ok((doc, _)) => {
                        self.config.push_recent_file(path);
                        self.persist_config();
                        let tab = TabContent::Text(Box::new(TextTabState::new(
                            doc,
                            disable_syntax_for_perf,
                        )));
                        self.replace_single_clean_untitled_or_push(tab);
                    }
                    Err(e) => {
                        let msg = if tr.is_zh() {
                            format!("打开失败: {e}")
                        } else {
                            format!("Open failed: {e}")
                        };
                        self.notify(msg);
                    }
                }
            }
            OpenMode::BigTextIndexed => {
                let lbl = tr
                    .loc(
                        "正在索引大文件...",
                        "Indexing big file...",
                        "Индексация файла...",
                    )
                    .to_owned();
                self.jobs.spawn_big_file_open(lbl, path);
            }
            OpenMode::SuperBigStreaming => match BigFileReader::open_super_big(&path, None) {
                Ok(reader) => {
                    self.config.push_recent_file(path);
                    self.persist_config();
                    self.replace_single_clean_untitled_or_push(TabContent::BigFile(Box::new(
                        BigFileTabState::new(reader),
                    )));
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("超大文件打开失败: {e}")
                    } else {
                        format!("Super-big open failed: {e}")
                    };
                    self.notify(msg);
                }
            },
            OpenMode::HugeLineChunked => {
                match BigFileReader::open_huge_line_chunked(&path, None, 4096) {
                    Ok(reader) => {
                        self.config.push_recent_file(path);
                        self.persist_config();
                        self.replace_single_clean_untitled_or_push(TabContent::BigFile(Box::new(
                            BigFileTabState::new(reader),
                        )));
                    }
                    Err(e) => {
                        let msg = if tr.is_zh() {
                            format!("超长行文件打开失败: {e}")
                        } else {
                            format!("Huge-line open failed: {e}")
                        };
                        self.notify(msg);
                    }
                }
            }
            OpenMode::Hex => self.open_path_in_hex(path),
        }
    }

    pub fn open_path_in_hex(&mut self, path: PathBuf) {
        let tr = self.i18n();
        match HexDocument::open_file(&path) {
            Ok(hex) => {
                self.config.push_recent_file(path);
                self.persist_config();
                self.replace_single_clean_untitled_or_push(TabContent::Hex(Box::new(
                    HexTabState::new(hex),
                )));
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("十六进制打开失败: {e}")
                } else {
                    format!("Hex open failed: {e}")
                };
                self.notify(msg);
            }
        }
    }

    fn replace_single_clean_untitled_or_push(&mut self, new_tab: TabContent) {
        let replace_first = self.tabs.len() == 1
            && matches!(&self.tabs[0], TabContent::Text(tx) if tx.doc.path.is_none() && !tx.doc.modified && tx.doc.len_chars() == 0);
        if replace_first {
            self.tabs[0] = new_tab;
            self.active_tab = 0;
        } else {
            self.tabs.push(new_tab);
            self.active_tab = self.tabs.len() - 1;
        }
    }

    pub fn reopen_active_as_text(&mut self) {
        let tr = self.i18n();
        let Some(path) = self
            .tabs
            .get(self.active_tab)
            .and_then(|t| t.file_path())
            .cloned()
        else {
            self.notify(tr.pick(
                "当前标签页未关联磁盘文件",
                "Current tab has no file on disk",
            ));
            return;
        };
        let lang = self.catalog.detect_for_path(&path);
        match Document::open_file(&path, None, lang) {
            Ok((doc, _)) => {
                self.tabs[self.active_tab] =
                    TabContent::Text(Box::new(TextTabState::new(doc, false)));
                self.notify(tr.pick("已以文本模式重新打开", "Reopened in Text mode"));
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("重新打开失败: {e}")
                } else {
                    format!("Reopen failed: {e}")
                };
                self.notify(msg);
            }
        }
    }

    pub fn reopen_active_as_hex(&mut self) {
        let tr = self.i18n();
        let Some(path) = self
            .tabs
            .get(self.active_tab)
            .and_then(|t| t.file_path())
            .cloned()
        else {
            self.notify(tr.pick(
                "请先保存文档后再以十六进制模式查看",
                "Save the document first to view in Hex mode",
            ));
            return;
        };
        match HexDocument::open_file(&path) {
            Ok(hex) => {
                self.tabs[self.active_tab] = TabContent::Hex(Box::new(HexTabState::new(hex)));
                self.notify(tr.pick("已以十六进制模式重新打开", "Reopened in Hex mode"));
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("十六进制模式打开失败: {e}")
                } else {
                    format!("Hex reopen failed: {e}")
                };
                self.notify(msg);
            }
        }
    }

    pub fn action_save_current(&mut self) {
        let tr = self.i18n();
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Text(tx)) => {
                if let Some(path) = tx.doc.path.clone() {
                    match tx.doc.save_to(&path) {
                        Ok(()) => {
                            let msg = if tr.is_zh() {
                                format!("已保存 {}", path.display())
                            } else {
                                format!("Saved {}", path.display())
                            };
                            self.notify(msg);
                        }
                        Err(e) => {
                            let msg = if tr.is_zh() {
                                format!("保存失败: {e}")
                            } else {
                                format!("Save error: {e}")
                            };
                            self.notify(msg);
                        }
                    }
                } else {
                    self.action_save_as_current();
                }
            }
            Some(TabContent::Hex(hx)) => match hx.hex.save() {
                Ok(()) => self.notify(tr.pick("已保存十六进制修改", "Saved Hex changes")),
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("十六进制保存失败: {e}")
                    } else {
                        format!("Hex save error: {e}")
                    };
                    self.notify(msg);
                }
            },
            _ => {}
        }
    }

    pub fn action_save_as_current(&mut self) {
        let tr = self.i18n();
        let suggested = self
            .tabs
            .get(self.active_tab)
            .map(TabContent::title)
            .unwrap_or_else(|| tr.pick("未命名.txt", "untitled.txt").to_owned());
        if let Some(target) = rfd::FileDialog::new()
            .set_title(tr.pick("另存为", "Save As"))
            .set_file_name(&suggested)
            .save_file()
        {
            if let Some(TabContent::Text(tx)) = self.tabs.get_mut(self.active_tab) {
                let lang = self.catalog.detect_for_path(&target);
                tx.doc.language_id = lang;
                match tx.doc.save_to(&target) {
                    Ok(()) => {
                        self.config.push_recent_file(target.clone());
                        self.persist_config();
                        let msg = if tr.is_zh() {
                            format!("已另存为 {}", target.display())
                        } else {
                            format!("Saved as {}", target.display())
                        };
                        self.notify(msg);
                    }
                    Err(e) => {
                        let msg = if tr.is_zh() {
                            format!("另存为失败: {e}")
                        } else {
                            format!("Save As error: {e}")
                        };
                        self.notify(msg);
                    }
                }
            }
        }
    }

    pub fn save_all_file_backed(&mut self) {
        let tr = self.i18n();
        let mut count = 0usize;
        for tab in &mut self.tabs {
            if let TabContent::Text(tx) = tab {
                if tx.doc.modified {
                    if let Some(path) = tx.doc.path.clone() {
                        if tx.doc.save_to(&path).is_ok() {
                            count += 1;
                        }
                    }
                }
            } else if let TabContent::Hex(hx) = tab {
                if hx.hex.is_modified() && hx.hex.save().is_ok() {
                    count += 1;
                }
            }
        }
        if count > 0 {
            let msg = if tr.is_zh() {
                format!("已保存 {count} 个文件")
            } else {
                format!("Saved {count} file(s)")
            };
            self.notify(msg);
        }
    }

    pub fn action_export_html(&mut self) {
        let tr = self.i18n();
        let Some((title, lang, lines)) = self.active_text().map(|tx| {
            let lines: Vec<String> = (0..tx.doc.line_count())
                .map(|i| tx.doc.line_text(i))
                .collect();
            (tx.doc.title.clone(), tx.doc.language_id.clone(), lines)
        }) else {
            return;
        };
        let suggested = format!("{title}.html");
        if let Some(target) = rfd::FileDialog::new()
            .set_title(tr.pick("导出 HTML 文件", "Export HTML"))
            .set_file_name(&suggested)
            .add_filter("HTML", &["html", "htm"])
            .save_file()
        {
            let html = render_document_html(
                &title,
                &lines,
                &lang,
                &self.syntax,
                &self.catalog,
                &self.theme,
            );
            match std::fs::write(&target, html) {
                Ok(()) => {
                    let msg = if tr.is_zh() {
                        format!("已导出 HTML: {}", target.display())
                    } else if tr.is_ru() {
                        format!("HTML экспортирован: {}", target.display())
                    } else {
                        format!("Exported HTML: {}", target.display())
                    };
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("导出 HTML 失败: {e}")
                    } else {
                        format!("Export HTML error: {e}")
                    };
                    self.notify(msg);
                }
            }
        }
    }

    pub fn action_print_via_browser(&mut self) {
        let tr = self.i18n();
        let Some((title, lang, lines)) = self.active_text().map(|tx| {
            let lines: Vec<String> = (0..tx.doc.line_count())
                .map(|i| tx.doc.line_text(i))
                .collect();
            (tx.doc.title.clone(), tx.doc.language_id.clone(), lines)
        }) else {
            return;
        };
        let html = render_document_html(
            &title,
            &lines,
            &lang,
            &self.syntax,
            &self.catalog,
            &self.theme,
        )
        .replace(
            "</body>",
            "<script>window.addEventListener('load', () => window.print());</script></body>",
        );
        let safe_name: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let tmp_path = std::env::temp_dir().join(format!("notepad-rs-print-{safe_name}.html"));
        match std::fs::write(&tmp_path, html) {
            Ok(()) => {
                let _ = open_in_os(&tmp_path.display().to_string());
                self.notify(tr.pick(
                    "已在浏览器中打开可打印页面",
                    "Opened printable HTML in browser",
                ));
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("生成打印页面失败: {e}")
                } else {
                    format!("Print preview error: {e}")
                };
                self.notify(msg);
            }
        }
    }

    // ---- Unsaved Changes Confirmation & Tab Closing ----

    pub fn dirty_indices_for_action(&self, action: PendingCloseAction) -> Vec<usize> {
        let range: Vec<usize> = match action {
            PendingCloseAction::CloseTab(i) => {
                if i < self.tabs.len() {
                    vec![i]
                } else {
                    Vec::new()
                }
            }
            PendingCloseAction::CloseAll | PendingCloseAction::ExitApp => {
                (0..self.tabs.len()).collect()
            }
            PendingCloseAction::CloseOthers(keep) => {
                (0..self.tabs.len()).filter(|&i| i != keep).collect()
            }
            PendingCloseAction::CloseLeft(idx) => (0..idx.min(self.tabs.len())).collect(),
            PendingCloseAction::CloseRight(idx) => {
                ((idx + 1).min(self.tabs.len())..self.tabs.len()).collect()
            }
        };
        range
            .into_iter()
            .filter(|&i| self.tabs.get(i).is_some_and(TabContent::is_modified))
            .collect()
    }

    pub fn dirty_titles_for_action(&self, action: PendingCloseAction) -> Vec<String> {
        let tr = self.i18n();
        self.dirty_indices_for_action(action)
            .into_iter()
            .filter_map(|i| self.tabs.get(i).map(|t| t.title_localized(tr)))
            .collect()
    }

    fn request_close_action(&mut self, action: PendingCloseAction) {
        if self.dirty_indices_for_action(action).is_empty() {
            self.execute_close_action_now(action);
        } else {
            self.pending_close = Some(action);
        }
    }

    pub fn request_close_tab(&mut self, idx: usize) {
        self.request_close_action(PendingCloseAction::CloseTab(idx));
    }

    pub fn request_close_all(&mut self) {
        self.request_close_action(PendingCloseAction::CloseAll);
    }

    pub fn request_close_others(&mut self, keep_idx: usize) {
        self.request_close_action(PendingCloseAction::CloseOthers(keep_idx));
    }

    pub fn request_close_left(&mut self, idx: usize) {
        self.request_close_action(PendingCloseAction::CloseLeft(idx));
    }

    pub fn request_close_right(&mut self, idx: usize) {
        self.request_close_action(PendingCloseAction::CloseRight(idx));
    }

    pub fn complete_pending_close(&mut self, save_first: bool, ctx: &Context) {
        let Some(action) = self.pending_close.take() else {
            return;
        };
        if save_first {
            let dirty_indices = self.dirty_indices_for_action(action);
            for idx in dirty_indices {
                self.active_tab = idx;
                self.action_save_current();
                // If the user cancelled a Save As dialog and the tab is still dirty, abort closing.
                if self.tabs.get(idx).is_some_and(TabContent::is_modified) {
                    return;
                }
            }
        }
        if action == PendingCloseAction::ExitApp {
            self.allow_exit_now = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.execute_close_action_now(action);
        }
    }

    fn execute_close_action_now(&mut self, action: PendingCloseAction) {
        match action {
            PendingCloseAction::CloseTab(i) => self.close_tab(i),
            PendingCloseAction::CloseAll => self.close_all_tabs(),
            PendingCloseAction::CloseOthers(i) => self.close_other_tabs(i),
            PendingCloseAction::CloseLeft(i) => self.close_left_tabs(i),
            PendingCloseAction::CloseRight(i) => self.close_right_tabs(i),
            PendingCloseAction::ExitApp => {}
        }
    }

    fn clamp_pane_indices(&mut self) {
        if self.tabs.is_empty() {
            self.new_untitled_tab();
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        if let Some(sec) = self.secondary_tab {
            if sec >= self.tabs.len() {
                self.secondary_tab = Some(self.tabs.len() - 1);
            }
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab > idx {
            self.active_tab -= 1;
        }
        if let Some(sec) = self.secondary_tab {
            if sec > idx {
                self.secondary_tab = Some(sec - 1);
            }
        }
        self.clamp_pane_indices();
    }

    pub fn close_all_tabs(&mut self) {
        self.tabs.clear();
        self.split_mode = SplitMode::None;
        self.secondary_tab = None;
        self.active_pane_is_secondary = false;
        self.new_untitled_tab();
    }

    pub fn close_other_tabs(&mut self, keep_idx: usize) {
        if keep_idx >= self.tabs.len() {
            return;
        }
        let kept = self.tabs.remove(keep_idx);
        self.tabs.clear();
        self.tabs.push(kept);
        self.active_tab = 0;
        if self.secondary_tab.is_some() {
            self.secondary_tab = Some(0);
        }
    }

    pub fn close_left_tabs(&mut self, idx: usize) {
        if idx == 0 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.drain(0..idx);
        self.active_tab = self.active_tab.saturating_sub(idx);
        if let Some(sec) = self.secondary_tab {
            self.secondary_tab = Some(sec.saturating_sub(idx));
        }
        self.clamp_pane_indices();
    }

    pub fn close_right_tabs(&mut self, idx: usize) {
        if idx + 1 >= self.tabs.len() {
            return;
        }
        self.tabs.truncate(idx + 1);
        self.clamp_pane_indices();
    }

    // ---- Clipboard & Basic Edit ----

    pub fn write_clipboard(&mut self, text: &str) {
        self.clipboard_fallback = text.to_owned();
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(text.to_owned());
        }
    }

    pub fn read_clipboard(&self) -> String {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            if let Ok(s) = cb.get_text() {
                return s;
            }
        }
        self.clipboard_fallback.clone()
    }

    pub fn action_undo(&mut self) {
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Text(tx)) => {
                tx.doc.undo();
            }
            Some(TabContent::Hex(hx)) => {
                hx.hex.undo();
            }
            _ => {}
        }
    }

    pub fn action_redo(&mut self) {
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Text(tx)) => {
                tx.doc.redo();
            }
            Some(TabContent::Hex(hx)) => {
                hx.hex.redo();
            }
            _ => {}
        }
    }

    pub fn action_copy(&mut self) {
        let sel = self
            .active_text()
            .map(|tx| tx.doc.selected_text())
            .unwrap_or_default();
        if !sel.is_empty() {
            self.write_clipboard(&sel);
            self.macro_rec.record(ndd_core::MacroAction::Copy);
        }
    }

    pub fn action_cut(&mut self) {
        let sel = self
            .active_text()
            .map(|tx| tx.doc.selected_text())
            .unwrap_or_default();
        if !sel.is_empty() {
            self.write_clipboard(&sel);
            if let Some(tx) = self.active_text_mut() {
                tx.doc.delete_forward();
            }
            self.macro_rec.record(ndd_core::MacroAction::Cut);
        }
    }

    pub fn action_paste(&mut self) {
        let clip = self.read_clipboard();
        if !clip.is_empty() {
            if let Some(tx) = self.active_text_mut() {
                tx.doc.insert_text(&clip);
            }
            self.macro_rec.record(ndd_core::MacroAction::Paste);
        }
    }

    // ---- Encoding, EOL, Language, Zoom, Comment, Fold ----

    pub fn set_active_eol(&mut self, eol: LineEnding) {
        let tr = self.i18n();
        if let Some(tx) = self.active_text_mut() {
            tx.doc.line_ending = eol;
            tx.doc.modified = true;
            let msg = if tr.is_zh() {
                format!("换行符已切换为 {}", tr.eol_name(eol))
            } else {
                format!("Line ending set to {}", tr.eol_name(eol))
            };
            self.notify(msg);
        }
    }

    pub fn action_reload_with_encoding(&mut self, enc: TextEncoding) {
        let tr = self.i18n();
        let res = self
            .active_text_mut()
            .map(|tx| tx.doc.reload_with_encoding(enc));
        match res {
            Some(Ok(())) => {
                let msg = if tr.is_zh() {
                    format!("已以 {} 编码重新加载", enc.display_name())
                } else {
                    format!("Reloaded as {}", enc.display_name())
                };
                self.notify(msg);
            }
            Some(Err(e)) => {
                let msg = if tr.is_zh() {
                    format!("重新加载失败: {e}")
                } else {
                    format!("Reload failed: {e}")
                };
                self.notify(msg);
            }
            None => {}
        }
    }

    pub fn action_convert_encoding(&mut self, enc: TextEncoding) {
        let tr = self.i18n();
        if let Some(tx) = self.active_text_mut() {
            tx.doc.encoding = enc;
            tx.doc.modified = true;
            let msg = if tr.is_zh() {
                format!("编码已转换为 {}（保存后生效）", enc.display_name())
            } else {
                format!(
                    "Encoding converted to {} (save to write)",
                    enc.display_name()
                )
            };
            self.notify(msg);
        }
    }

    pub fn set_active_language(&mut self, lang_id: &str) {
        if let Some(tx) = self.active_text_mut() {
            tx.doc.language_id = lang_id.to_owned();
            tx.invalidate_caches();
        }
    }

    pub fn zoom_in(&mut self) {
        self.config.font_size = (self.config.font_size + 1.5).min(36.0);
        self.persist_config();
    }

    pub fn zoom_out(&mut self) {
        self.config.font_size = (self.config.font_size - 1.5).max(8.0);
        self.persist_config();
    }

    pub fn action_toggle_line_comment(&mut self) {
        let tr = self.i18n();
        let lang = self
            .active_text()
            .map(|tx| tx.doc.language_id.clone())
            .unwrap_or_default();
        let (lc, _, _) = self.catalog.comment_delimiters(&lang);
        if lc.is_empty() {
            self.notify(tr.pick(
                "当前语言不支持行注释语法",
                "Current language has no line comment syntax",
            ));
            return;
        }
        if let Some(tx) = self.active_text_mut() {
            tx.doc.toggle_line_comment(&lc);
            self.macro_rec
                .record(ndd_core::MacroAction::ToggleLineComment(lc));
        }
    }

    pub fn action_block_comment(&mut self, add: bool) {
        let tr = self.i18n();
        let lang = self
            .active_text()
            .map(|tx| tx.doc.language_id.clone())
            .unwrap_or_default();
        let (_, open, close) = self.catalog.comment_delimiters(&lang);
        if open.is_empty() || close.is_empty() {
            self.notify(tr.pick(
                "当前语言不支持块注释语法",
                "Current language has no block comment syntax",
            ));
            return;
        }
        if let Some(tx) = self.active_text_mut() {
            if add {
                tx.doc.add_block_comment(&open, &close);
            } else {
                tx.doc.remove_block_comment(&open, &close);
            }
        }
    }

    pub fn action_fold_level(&mut self, level: u8, fold: bool) {
        if let Some(tx) = self.active_text_mut() {
            let lvl = level as usize;
            if fold {
                for reg in &tx.fold_regions {
                    if reg.level >= lvl {
                        tx.doc.folded_lines.insert(reg.start_line);
                    }
                }
            } else {
                for reg in &tx.fold_regions {
                    if reg.level >= lvl {
                        tx.doc.folded_lines.remove(&reg.start_line);
                    }
                }
            }
        }
    }

    // ---- Formatters ----

    pub fn action_format_json(&mut self, minify: bool) {
        let tr = self.i18n();
        let indent = self.config.tab_width;
        let Some(tx) = self.active_text_mut() else {
            return;
        };
        let src = tx.doc.text();
        let res = if minify {
            minify_json(&src)
        } else {
            format_json(&src, indent)
        };
        match res {
            Ok(out) => {
                tx.doc.set_full_text(&out);
                self.notify(if minify {
                    tr.pick("已压缩 JSON", "Minified JSON")
                } else {
                    tr.pick("已格式化 JSON", "Formatted JSON")
                });
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("JSON 格式错误: {e}")
                } else {
                    format!("JSON error: {e}")
                };
                self.notify(msg);
            }
        }
    }

    pub fn action_format_xml(&mut self, minify: bool) {
        let tr = self.i18n();
        let indent = self.config.tab_width;
        let Some(tx) = self.active_text_mut() else {
            return;
        };
        let src = tx.doc.text();
        let res = if minify {
            minify_xml(&src)
        } else {
            format_xml(&src, indent)
        };
        match res {
            Ok(out) => {
                tx.doc.set_full_text(&out);
                self.notify(if minify {
                    tr.pick("已压缩 XML", "Minified XML")
                } else {
                    tr.pick("已格式化 XML", "Formatted XML")
                });
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("XML 格式错误: {e}")
                } else {
                    format!("XML error: {e}")
                };
                self.notify(msg);
            }
        }
    }

    pub fn action_format_js(&mut self, minify: bool) {
        let tr = self.i18n();
        let indent = self.config.tab_width;
        let Some(tx) = self.active_text_mut() else {
            return;
        };
        let src = tx.doc.text();
        let out = if minify {
            minify_js(&src)
        } else {
            format_js(&src, indent)
        };
        tx.doc.set_full_text(&out);
        self.notify(if minify {
            tr.pick("已压缩 JS", "Minified JS")
        } else {
            tr.pick("已格式化 JS", "Formatted JS")
        });
    }

    // ---- Search / Replace / Mark / Bookmarks ----

    pub fn open_find_dialog(&mut self, tab: FindTab) {
        self.dialogs.find.tab = tab;
        self.dialogs.find.open = true;
        // Auto-fill selected word just like Notepad-- v1.21.1!
        let info = self.active_text().map(|tx| {
            (
                tx.doc.selected_text(),
                tx.doc
                    .path
                    .as_ref()
                    .and_then(|p| p.parent().map(PathBuf::from)),
            )
        });
        if let Some((sel, parent_dir)) = info {
            if !sel.is_empty() && !sel.contains('\n') {
                self.dialogs.find.opts.query = sel;
            }
            if tab == FindTab::FindInDir && self.dialogs.find.dir_path_str.is_empty() {
                if let Some(dir) = self.config.workspace_folder.clone().or(parent_dir) {
                    self.dialogs.find.dir_path_str = dir.display().to_string();
                }
            }
        }
    }

    pub fn action_find_step(&mut self, backward: bool) {
        let tr = self.i18n();
        // Quick F3/F4 on selected text if search query is empty (Notepad-- v3.7 3.18!).
        if self.dialogs.find.opts.query.is_empty() {
            if let Some(tx) = self.active_text() {
                let sel = tx.doc.selected_text();
                if !sel.is_empty() && !sel.contains('\n') {
                    self.dialogs.find.opts.query = sel;
                }
            }
        }
        let mut opts = self.dialogs.find.opts.clone();
        if opts.query.is_empty() {
            self.open_find_dialog(FindTab::Find);
            return;
        }
        self.config.push_find_history(opts.query.clone());
        opts.backward = backward;

        let Some(tx) = self.active_text_mut() else {
            return;
        };
        let (a, b) = tx.doc.selection.ordered();
        let from_char = if backward {
            tx.doc.pos_to_char(a)
        } else {
            tx.doc.pos_to_char(b)
        };
        match find_next_in_document(&tx.doc, from_char, &opts) {
            Ok(Some(m)) => {
                let start = Position::new(m.line, m.col);
                let end = tx.doc.char_to_pos(m.char_end);
                tx.doc.selection = Selection {
                    anchor: start,
                    head: end,
                };
                tx.scroll_to_line = Some(m.line);
                let mut all_opts = opts.clone();
                all_opts.in_selection = false;
                if let Ok(all) = find_all_in_document(&tx.doc, &all_opts) {
                    tx.find_matches = all.iter().map(|x| (x.char_start, x.char_end)).collect();
                    self.dialogs.find.status_msg = if tr.is_zh() {
                        format!(
                            "在第 {} 行，第 {} 列找到匹配（共 {} 处）",
                            m.line + 1,
                            m.col + 1,
                            all.len()
                        )
                    } else if tr.is_ru() {
                        format!(
                            "Найдено: стр. {}, стлб. {} (всего {})",
                            m.line + 1,
                            m.col + 1,
                            all.len()
                        )
                    } else {
                        format!(
                            "Found at line {}, col {} ({} total)",
                            m.line + 1,
                            m.col + 1,
                            all.len()
                        )
                    };
                }
            }
            Ok(None) => {
                let msg = tr.pick("未找到匹配项", "No match found").to_owned();
                self.dialogs.find.status_msg = msg.clone();
                self.notify(msg);
            }
            Err(e) => {
                self.dialogs.find.status_msg = if tr.is_zh() {
                    format!("查找出错: {e}")
                } else {
                    format!("Search error: {e}")
                };
            }
        }
    }

    pub fn action_highlight_word(&mut self) {
        let tr = self.i18n();
        let style = self.active_mark_style;
        let Some(tx) = self.active_text_mut() else {
            return;
        };
        let word = {
            let sel = tx.doc.selected_text();
            if !sel.is_empty() && !sel.contains('\n') {
                sel
            } else {
                tx.doc.word_at_cursor().unwrap_or_default()
            }
        };
        if word.is_empty() {
            return;
        }
        let n = tx.doc.mark_word_occurrences(&word, style);
        let msg = if tr.is_zh() {
            format!("已高亮标记 {n} 处 '{word}'")
        } else {
            format!("Highlighted {n} occurrences of '{word}'")
        };
        self.notify(msg);
    }

    pub fn action_clear_highlights(&mut self) {
        let tr = self.i18n();
        if let Some(tx) = self.active_text_mut() {
            tx.doc.clear_all_marks();
            tx.find_matches.clear();
            self.notify(tr.pick("已清除全部高亮标记", "Cleared all highlights"));
        }
    }

    pub fn action_jump_bookmark(&mut self, next: bool) {
        let tr = self.i18n();
        if let Some(tx) = self.active_text_mut() {
            let cur = tx.doc.selection.head.line;
            let target = if next {
                tx.doc.next_bookmark(cur)
            } else {
                tx.doc.prev_bookmark(cur)
            };
            if let Some(line) = target {
                tx.doc.set_cursor(Position::new(line, 0), false);
                tx.scroll_to_line = Some(line);
            } else {
                self.notify(tr.pick(
                    "当前文档尚未设置书签",
                    "No bookmarks set in current document",
                ));
            }
        }
    }

    pub fn goto_line_in_active(&mut self, line_1based: usize) {
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Text(tx)) => {
                let target = line_1based.saturating_sub(1);
                tx.doc.set_cursor(Position::new(target, 0), false);
                tx.scroll_to_line = Some(target);
            }
            Some(TabContent::BigFile(bf)) => {
                if bf.reader.goto_line(line_1based).is_some() {
                    bf.highlight_line = Some(line_1based);
                    bf.refresh_page();
                }
            }
            _ => {}
        }
    }

    pub fn action_paged_prev(&mut self) {
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Hex(hx)) => {
                hx.hex.prev_page();
            }
            Some(TabContent::BigFile(bf)) => {
                if bf.reader.prev_block() {
                    bf.refresh_page();
                }
            }
            _ => {}
        }
    }

    pub fn action_paged_next(&mut self) {
        match self.tabs.get_mut(self.active_tab) {
            Some(TabContent::Hex(hx)) => {
                hx.hex.next_page();
            }
            Some(TabContent::BigFile(bf)) => {
                if bf.reader.next_block() {
                    bf.refresh_page();
                }
            }
            _ => {}
        }
    }

    // ---- Compare Tabs ----

    pub fn action_pick_file_compare(&mut self) {
        let tr = self.i18n();
        let Some(left) = rfd::FileDialog::new()
            .set_title(tr.pick("选择左侧对比文件", "Select Left File to Compare"))
            .pick_file()
        else {
            return;
        };
        let Some(right) = rfd::FileDialog::new()
            .set_title(tr.pick("选择右侧对比文件", "Select Right File to Compare"))
            .pick_file()
        else {
            return;
        };
        self.open_file_compare_paths(left, right);
    }

    pub fn open_file_compare_paths(&mut self, left: PathBuf, right: PathBuf) {
        let tr = self.i18n();
        let Ok(lb) = std::fs::read(&left) else {
            let msg = if tr.is_zh() {
                format!("无法读取文件 {}", left.display())
            } else {
                format!("Cannot read {}", left.display())
            };
            self.notify(msg);
            return;
        };
        let Ok(rb) = std::fs::read(&right) else {
            let msg = if tr.is_zh() {
                format!("无法读取文件 {}", right.display())
            } else {
                format!("Cannot read {}", right.display())
            };
            self.notify(msg);
            return;
        };
        let ldet = detect_encoding(&lb);
        let rdet = detect_encoding(&rb);
        let ltxt = normalize_to_lf(&decode_bytes(&lb, ldet.encoding));
        let rtxt = normalize_to_lf(&decode_bytes(&rb, rdet.encoding));
        let prefix = tr.pick("文件对比", "Diff");
        let title = format!(
            "{prefix}: {} ↔ {}",
            left.file_name().unwrap_or_default().to_string_lossy(),
            right.file_name().unwrap_or_default().to_string_lossy()
        );
        self.config
            .recent_compares
            .retain(|(a, b)| !(a == &left && b == &right));
        self.config
            .recent_compares
            .insert(0, (left.clone(), right.clone()));
        self.config.recent_compares.truncate(10);
        self.persist_config();

        let state = FileCompareTabState::new(
            title,
            Some(left),
            Some(right),
            ltxt,
            rtxt,
            ldet.encoding,
            rdet.encoding,
            FileDiffRules::default(),
        );
        self.tabs.push(TabContent::FileCompare(Box::new(state)));
        self.active_tab = self.tabs.len() - 1;
    }

    pub fn open_empty_paste_compare(&mut self) {
        let tr = self.i18n();
        let mut state = FileCompareTabState::new(
            tr.pick("粘贴对比", "Paste Compare").to_owned(),
            None,
            None,
            String::new(),
            String::new(),
            TextEncoding::Utf8,
            TextEncoding::Utf8,
            FileDiffRules::default(),
        );
        state.edit_paste_mode = true;
        self.tabs.push(TabContent::FileCompare(Box::new(state)));
        self.active_tab = self.tabs.len() - 1;
    }

    pub fn action_pick_dir_compare(&mut self) {
        let tr = self.i18n();
        let Some(left) = rfd::FileDialog::new()
            .set_title(tr.pick("选择左侧对比文件夹", "Select Left Directory"))
            .pick_folder()
        else {
            return;
        };
        let Some(right) = rfd::FileDialog::new()
            .set_title(tr.pick("选择右侧对比文件夹", "Select Right Directory"))
            .pick_folder()
        else {
            return;
        };
        self.open_dir_compare_paths(left, right);
    }

    pub fn open_dir_compare_paths(&mut self, left: PathBuf, right: PathBuf) {
        self.action_start_dir_compare_bg(left, right, DirCompareOptions::default(), None);
    }

    pub fn action_start_dir_compare_bg(
        &mut self,
        left: PathBuf,
        right: PathBuf,
        options: DirCompareOptions,
        target_tab: Option<usize>,
    ) {
        let tr = self.i18n();
        let lbl = tr
            .loc(
                "正在对比文件夹...",
                "Comparing directories...",
                "Сравнение каталогов...",
            )
            .to_owned();
        self.jobs
            .spawn_dir_compare(lbl, left, right, options, target_tab);
    }

    pub fn action_start_bigfile_search(
        &mut self,
        tab_idx: usize,
        query: String,
        match_case: bool,
        use_regex: bool,
    ) {
        let tr = self.i18n();
        if query.is_empty() {
            return;
        }
        let Some(TabContent::BigFile(bf)) = self.tabs.get(tab_idx) else {
            return;
        };
        let path = bf.reader.path.clone();
        let mode = bf.reader.mode;
        let encoding = bf.reader.encoding;
        let lbl = tr
            .loc(
                "正在后台搜索大文件...",
                "Searching big file...",
                "Поиск в большом файле...",
            )
            .to_owned();
        self.jobs.spawn_big_file_search(
            lbl, tab_idx, path, mode, encoding, query, match_case, use_regex, 500,
        );
    }

    pub fn handle_job_completion(&mut self, comp: JobCompletion) {
        let tr = self.i18n();
        match comp {
            JobCompletion::DirSearch { query, result } => match result {
                Ok(results) => {
                    let total: usize = results.iter().map(|r| r.matches.len()).sum();
                    let files = results.len();
                    self.search_results = results
                        .into_iter()
                        .map(|r| SearchResultGroup {
                            title: r.path.display().to_string(),
                            path: Some(r.path),
                            tab_index: None,
                            matches: r.matches,
                        })
                        .collect();
                    self.search_dock_query = query;
                    self.search_dock_collapsed.clear();
                    self.search_dock_open = true;
                    let msg = if tr.is_zh() {
                        format!("在 {files} 个文件中找到 {total} 处匹配")
                    } else if tr.is_ru() {
                        format!("Найдено {total} совпадений в {files} файлах")
                    } else {
                        format!("Found {total} hits in {files} file(s)")
                    };
                    self.dialogs.find.status_msg = msg.clone();
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if e.contains("cancelled") {
                        tr.pick("已取消目录查找", "Cancelled").to_owned()
                    } else if tr.is_zh() {
                        format!("目录查找出错: {e}")
                    } else {
                        format!("Dir search error: {e}")
                    };
                    self.dialogs.find.status_msg = msg.clone();
                    self.notify(msg);
                }
            },
            JobCompletion::DirReplace { result } => match result {
                Ok(sum) => {
                    let msg = if tr.is_zh() {
                        format!(
                            "共扫描 {} 个文件，修改了 {} 个文件，累计替换 {} 处",
                            sum.files_scanned, sum.files_modified, sum.total_replacements
                        )
                    } else if tr.is_ru() {
                        format!(
                            "Заменено {} совп. в {} из {} файлов",
                            sum.total_replacements, sum.files_modified, sum.files_scanned
                        )
                    } else {
                        format!(
                            "Replaced {} occurrence(s) across {} of {} scanned files",
                            sum.total_replacements, sum.files_modified, sum.files_scanned
                        )
                    };
                    self.dialogs.find.status_msg = msg.clone();
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("目录替换出错: {e}")
                    } else {
                        format!("Dir replace error: {e}")
                    };
                    self.dialogs.find.status_msg = msg.clone();
                    self.notify(msg);
                }
            },
            JobCompletion::DirCompare {
                left,
                right,
                options,
                target_tab,
                result,
            } => match result {
                Ok(summary) => {
                    if let Some(idx) = target_tab {
                        if let Some(TabContent::DirCompare(dc)) = self.tabs.get_mut(idx) {
                            dc.summary = summary;
                            dc.status_msg = tr
                                .pick("已刷新文件夹对比结果", "Refreshed directory comparison")
                                .to_owned();
                            return;
                        }
                    }
                    let prefix = tr.pick("目录对比", "DirDiff");
                    let title = format!(
                        "{prefix}: {} ↔ {}",
                        left.file_name().unwrap_or_default().to_string_lossy(),
                        right.file_name().unwrap_or_default().to_string_lossy()
                    );
                    let state = DirCompareTabState {
                        title,
                        left_dir: left,
                        right_dir: right,
                        options,
                        regex_input: String::new(),
                        summary,
                        show_equal: true,
                        show_diff: true,
                        show_left_only: true,
                        show_right_only: true,
                        selected_idx: None,
                        status_msg: String::new(),
                    };
                    self.tabs.push(TabContent::DirCompare(Box::new(state)));
                    self.active_tab = self.tabs.len() - 1;
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("目录对比失败: {e}")
                    } else {
                        format!("Dir compare failed: {e}")
                    };
                    self.notify(msg);
                }
            },
            JobCompletion::BigFileOpen { path, result } => match result {
                Ok(reader) => {
                    self.config.push_recent_file(path);
                    self.persist_config();
                    self.replace_single_clean_untitled_or_push(TabContent::BigFile(Box::new(
                        BigFileTabState::new(reader),
                    )));
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("大文件打开失败: {e}")
                    } else {
                        format!("Big file open failed: {e}")
                    };
                    self.notify(msg);
                }
            },
            JobCompletion::BigFileSearch { tab_idx, result } => match result {
                Ok(hits) => {
                    let count = hits.len();
                    if let Some(TabContent::BigFile(bf)) = self.tabs.get_mut(tab_idx) {
                        bf.search_hits = hits;
                    }
                    let msg = if tr.is_zh() {
                        format!("大文件搜索找到 {count} 处匹配")
                    } else if tr.is_ru() {
                        format!("Поиск в большом файле: найдено {count}")
                    } else {
                        format!("Big file search found {count} hit(s)")
                    };
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("大文件搜索出错: {e}")
                    } else {
                        format!("Big file search error: {e}")
                    };
                    self.notify(msg);
                }
            },
            JobCompletion::BigFileConvert { result } => match result {
                Ok(sum) => {
                    let msg = if tr.is_zh() {
                        format!(
                            "流式处理完成：共 {} 行，替换 {} 处，写入 {}。",
                            sum.lines_in,
                            sum.replacements,
                            crate::views::format_bytes(sum.bytes_written)
                        )
                    } else {
                        format!(
                            "Success: {} lines processed, {} replacements, {} written.",
                            sum.lines_in,
                            sum.replacements,
                            crate::views::format_bytes(sum.bytes_written)
                        )
                    };
                    self.dialogs.big_processor.status_msg = msg.clone();
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("流式处理失败: {e}")
                    } else {
                        format!("Failed: {e}")
                    };
                    self.dialogs.big_processor.status_msg = msg.clone();
                    self.notify(msg);
                }
            },
            JobCompletion::BigFileUniversal { result } => match result {
                Ok(sum) => {
                    let msg = if tr.is_zh() {
                        format!("文件处理完成：{} 行 → {} 行", sum.lines_in, sum.lines_out)
                    } else {
                        format!(
                            "Processed file: {} -> {} lines",
                            sum.lines_in, sum.lines_out
                        )
                    };
                    self.dialogs.big_processor.status_msg = msg.clone();
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("文件处理失败: {e}")
                    } else {
                        format!("File processing failed: {e}")
                    };
                    self.dialogs.big_processor.status_msg = msg.clone();
                    self.notify(msg);
                }
            },
            JobCompletion::FileHash { algo, result } => match result {
                Ok(hash) => {
                    self.dialogs.hash.result_hex = hash;
                    let msg = if tr.is_zh() {
                        format!("已完成文件的 {} 计算", algo.display_name())
                    } else {
                        format!("{} of file computed", algo.display_name())
                    };
                    self.dialogs.hash.status_msg = msg.clone();
                    self.notify(msg);
                }
                Err(e) => {
                    let msg = if tr.is_zh() {
                        format!("哈希计算失败: {e}")
                    } else {
                        format!("Hash error: {e}")
                    };
                    self.dialogs.hash.status_msg = msg.clone();
                    self.notify(msg);
                }
            },
            JobCompletion::UpdateDownload { version, result } => match result {
                Ok(outcome) => {
                    let verified = outcome.sha256_verified;
                    self.dialogs.update.phase = crate::dialogs::UpdatePhase::Downloaded(outcome);
                    self.dialogs.update.open = true;
                    let msg = if verified {
                        if tr.is_zh() {
                            format!("NotepadRS v{version} 更新包已下载并通过 SHA-256 校验")
                        } else if tr.is_ru() {
                            format!(
                                "Обновление NotepadRS v{version} загружено и проверено по SHA-256"
                            )
                        } else {
                            format!("NotepadRS v{version} downloaded and verified via SHA-256")
                        }
                    } else if tr.is_zh() {
                        format!("NotepadRS v{version} 更新包下载完成")
                    } else if tr.is_ru() {
                        format!("Обновление NotepadRS v{version} загружено")
                    } else {
                        format!("NotepadRS v{version} download complete")
                    };
                    self.notify(msg);
                }
                Err(e) => {
                    if e == "Cancelled" {
                        self.dialogs.update.phase = if self.dialogs.update.available.is_some() {
                            crate::dialogs::UpdatePhase::Available
                        } else {
                            crate::dialogs::UpdatePhase::Idle
                        };
                    } else {
                        self.dialogs.update.phase = crate::dialogs::UpdatePhase::Error(e.clone());
                        let prefix = tr.pick("下载更新失败", "Update download failed");
                        self.notify(format!("{prefix}: {e}"));
                    }
                }
            },
        }
    }

    /// Trigger a non-blocking GitHub Releases update check (`manual = true` opens dialog immediately).
    pub fn action_check_for_updates(&mut self, manual: bool) {
        if manual {
            self.dialogs.update.open = true;
            self.update_banner_visible = false;
        }
        if self.update_check_rx.is_some()
            || matches!(
                self.dialogs.update.phase,
                crate::dialogs::UpdatePhase::Downloading { .. }
            )
        {
            return;
        }
        if manual {
            self.dialogs.update.phase = crate::dialogs::UpdatePhase::Checking;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("ndd-update-check".into())
            .spawn(move || {
                let outcome = crate::updater::check_for_updates_blocking();
                let _ = tx.send(outcome);
            });
        self.update_check_rx = Some((manual, rx));
    }

    pub fn handle_update_check_outcome(
        &mut self,
        manual: bool,
        outcome: crate::updater::UpdateCheckOutcome,
    ) {
        self.config.last_update_check_unix = crate::updater::now_unix_secs();
        self.persist_config();

        match outcome {
            crate::updater::UpdateCheckOutcome::UpToDate { latest_tag } => {
                self.dialogs.update.available = None;
                self.update_banner_visible = false;
                if manual || self.dialogs.update.open {
                    self.dialogs.update.phase = crate::dialogs::UpdatePhase::UpToDate(latest_tag);
                }
            }
            crate::updater::UpdateCheckOutcome::Available(info) => {
                let is_skipped = self
                    .config
                    .skipped_update_version
                    .as_deref()
                    .is_some_and(|s| s == info.version);
                self.dialogs.update.available = Some(*info);
                self.dialogs.update.phase = crate::dialogs::UpdatePhase::Available;
                if !manual && !is_skipped && self.config.auto_check_updates {
                    self.update_banner_visible = true;
                }
            }
            crate::updater::UpdateCheckOutcome::Error(err) => {
                if manual || self.dialogs.update.open {
                    self.dialogs.update.phase = crate::dialogs::UpdatePhase::Error(err);
                }
            }
        }
    }

    pub fn action_pick_bin_compare(&mut self) {
        let tr = self.i18n();
        let Some(left) = rfd::FileDialog::new()
            .set_title(tr.pick("选择左侧二进制文件", "Select Left Binary File"))
            .pick_file()
        else {
            return;
        };
        let Some(right) = rfd::FileDialog::new()
            .set_title(tr.pick("选择右侧二进制文件", "Select Right Binary File"))
            .pick_file()
        else {
            return;
        };
        match compare_binary_files(&left, &right, 0, 65_536) {
            Ok(result) => {
                let prefix = tr.pick("二进制对比", "BinDiff");
                let title = format!(
                    "{prefix}: {} ↔ {}",
                    left.file_name().unwrap_or_default().to_string_lossy(),
                    right.file_name().unwrap_or_default().to_string_lossy()
                );
                let state = BinCompareTabState {
                    title,
                    left_path: left,
                    right_path: right,
                    range_start: 0,
                    range_len: 65_536,
                    range_start_input: "0x0".into(),
                    range_len_input: "65536".into(),
                    result,
                    current_diff_idx: 0,
                    scroll_to_row: None,
                };
                self.tabs.push(TabContent::BinCompare(Box::new(state)));
                self.active_tab = self.tabs.len() - 1;
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("二进制对比失败: {e}")
                } else {
                    format!("Binary compare failed: {e}")
                };
                self.notify(msg);
            }
        }
    }

    // ---- Macros & Plugins ----

    pub fn action_play_macro(&mut self, saved_name: Option<&str>, count: usize) {
        let tr = self.i18n();
        let actions = if let Some(name) = saved_name {
            self.macro_rec
                .saved_macros()
                .iter()
                .find(|m| m.name == name)
                .map(|m| m.actions.clone())
                .unwrap_or_default()
        } else {
            self.macro_rec.last_actions().to_vec()
        };
        if actions.is_empty() {
            self.notify(tr.pick("没有可回放的宏操作", "No macro actions to play"));
            return;
        }
        let tw = self.config.tab_width;
        let spaces = self.config.replace_tab_with_spaces;
        let mut clip = self.read_clipboard();
        if let Some(tx) = self.active_text_mut() {
            tx.doc.begin_undo_group();
            for _ in 0..count {
                for act in &actions {
                    tx.doc.replay_macro_action(act, tw, spaces, &mut clip);
                }
            }
            tx.doc.end_undo_group();
        }
        self.write_clipboard(&clip);
        let msg = if tr.is_zh() {
            format!("已回放宏 {count} 次")
        } else {
            format!("Played macro {count} time(s)")
        };
        self.notify(msg);
    }

    pub fn action_run_plugin(&mut self, plugin_id: &str, action_id: &str) {
        let tr = self.i18n();
        let outcome = if let Some(TabContent::Text(tx)) = self.tabs.get_mut(self.active_tab) {
            self.plugins.run_action(plugin_id, action_id, &mut tx.doc)
        } else {
            self.notify(tr.pick(
                "插件仅支持在文本文档标签页中运行",
                "Plugins operate on text document tabs",
            ));
            return;
        };
        self.apply_plugin_outcome(outcome);
    }

    fn apply_plugin_outcome(
        &mut self,
        res: Result<ndd_plugin::PluginRunOutcome, ndd_plugin::PluginError>,
    ) {
        let tr = self.i18n();
        match res {
            Ok(out) => {
                for (title, content) in out.new_tabs {
                    let lang = self.catalog.detect_for_path(std::path::Path::new(&title));
                    let mut doc = Document::from_text(title, &content, lang);
                    doc.modified = true;
                    self.tabs
                        .push(TabContent::Text(Box::new(TextTabState::new(doc, false))));
                    self.active_tab = self.tabs.len() - 1;
                }
                if let Some(last) = out.notifications.last() {
                    self.notify(last.clone());
                    self.dialogs.plugins.status_msg = last.clone();
                } else {
                    self.notify(tr.pick("插件执行完成", "Plugin action completed"));
                }
            }
            Err(e) => {
                let msg = if tr.is_zh() {
                    format!("插件执行出错: {e}")
                } else {
                    format!("Plugin error: {e}")
                };
                self.dialogs.plugins.status_msg = msg.clone();
                self.notify(msg);
            }
        }
    }

    // ---- Global Shortcut Dispatch ----

    pub fn execute_shortcut_action(&mut self, action: ShortcutAction, _ctx: &Context) {
        match action {
            ShortcutAction::NewFile => self.new_untitled_tab(),
            ShortcutAction::OpenFile => self.action_open_dialog(false),
            ShortcutAction::SaveFile => self.action_save_current(),
            ShortcutAction::SaveAs => self.action_save_as_current(),
            ShortcutAction::SaveAll => self.save_all_file_backed(),
            ShortcutAction::CloseTab => self.request_close_tab(self.focused_tab_index()),
            ShortcutAction::CloseAll => self.request_close_all(),
            ShortcutAction::Undo => self.action_undo(),
            ShortcutAction::Redo => self.action_redo(),
            ShortcutAction::Cut => self.action_cut(),
            ShortcutAction::Copy => self.action_copy(),
            ShortcutAction::Paste => self.action_paste(),
            ShortcutAction::SelectAll => {
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.select_all();
                }
            }
            ShortcutAction::DuplicateLine => {
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.duplicate_current_line();
                }
            }
            ShortcutAction::MoveLineUp => {
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.move_current_line_up();
                }
            }
            ShortcutAction::MoveLineDown => {
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.move_current_line_down();
                }
            }
            ShortcutAction::ColumnEdit => self.dialogs.column_edit.open = true,
            ShortcutAction::Find => self.open_find_dialog(FindTab::Find),
            ShortcutAction::FindNext => self.action_find_step(false),
            ShortcutAction::FindPrev => self.action_find_step(true),
            ShortcutAction::Replace => self.open_find_dialog(FindTab::Replace),
            ShortcutAction::FindInDir => self.open_find_dialog(FindTab::FindInDir),
            ShortcutAction::GotoLine => self.dialogs.goto.open = true,
            ShortcutAction::ToggleBookmark => {
                if let Some(tx) = self.active_text_mut() {
                    let l = tx.doc.selection.head.line;
                    tx.doc.toggle_bookmark(l);
                }
            }
            ShortcutAction::NextBookmark => self.action_jump_bookmark(true),
            ShortcutAction::PrevBookmark => self.action_jump_bookmark(false),
            ShortcutAction::WordHighlight => self.action_highlight_word(),
            ShortcutAction::ClearHighlights => self.action_clear_highlights(),
            ShortcutAction::ZoomIn => self.zoom_in(),
            ShortcutAction::ZoomOut => self.zoom_out(),
            ShortcutAction::ToggleWrap => {
                self.config.word_wrap = !self.config.word_wrap;
                self.persist_config();
            }
            ShortcutAction::ToggleWhitespace => {
                let next = !(self.config.show_spaces || self.config.show_eol);
                self.config.show_spaces = next;
                self.config.show_eol = next;
                self.persist_config();
            }
            ShortcutAction::ToggleIndentGuide => {
                self.config.show_indent_guide = !self.config.show_indent_guide;
                self.persist_config();
            }
            ShortcutAction::ToggleLineComment => self.action_toggle_line_comment(),
            ShortcutAction::AddBlockComment => self.action_block_comment(true),
            ShortcutAction::RemoveBlockComment => self.action_block_comment(false),
            ShortcutAction::FormatJson => self.action_format_json(false),
            ShortcutAction::FormatXml => self.action_format_xml(false),
            ShortcutAction::FoldLevel(l) => self.action_fold_level(l, true),
            ShortcutAction::UnfoldLevel(l) => self.action_fold_level(l, false),
            ShortcutAction::PreHexPage => self.action_paged_prev(),
            ShortcutAction::NextHexPage => self.action_paged_next(),
            ShortcutAction::FileCompare => self.action_pick_file_compare(),
            ShortcutAction::DirCompare => self.action_pick_dir_compare(),
            ShortcutAction::BinCompare => self.action_pick_bin_compare(),
        }
    }

    // ---- Dialog Command Dispatcher ----

    pub fn handle_dialog_command(&mut self, cmd: DialogCommand, ctx: &Context) {
        let tr = self.i18n();
        match cmd {
            DialogCommand::FindNext => self.action_find_step(false),
            DialogCommand::FindPrev => self.action_find_step(true),
            DialogCommand::FindCount => {
                let opts = self.dialogs.find.opts.clone();
                if let Some(tx) = self.active_text() {
                    match count_matches_in_document(&tx.doc, &opts) {
                        Ok(n) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("共找到 {n} 处匹配")
                            } else if tr.is_ru() {
                                format!("Всего совпадений: {n}")
                            } else {
                                format!("Total matches: {n}")
                            };
                        }
                        Err(e) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::FindAllCurrent => {
                let opts = self.dialogs.find.opts.clone();
                self.config.push_find_history(opts.query.clone());
                let active_idx = self.focused_tab_index();
                if let Some(tx) = self.active_text_mut() {
                    match find_all_in_document(&tx.doc, &opts) {
                        Ok(matches) => {
                            tx.find_matches =
                                matches.iter().map(|m| (m.char_start, m.char_end)).collect();
                            let title = tx.doc.title.clone();
                            let path = tx.doc.path.clone();
                            let n = matches.len();
                            self.search_results = vec![SearchResultGroup {
                                title,
                                path,
                                tab_index: Some(active_idx),
                                matches,
                            }];
                            self.search_dock_query = opts.query;
                            self.search_dock_collapsed.clear();
                            self.search_dock_open = true;
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("在当前文档中找到 {n} 处匹配")
                            } else if tr.is_ru() {
                                format!("Найдено {n} совпадений в текущем документе")
                            } else {
                                format!("Found {n} match(es) in current doc")
                            };
                        }
                        Err(e) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::FindAllOpen => {
                let mut opts = self.dialogs.find.opts.clone();
                opts.in_selection = false;
                self.config.push_find_history(opts.query.clone());
                let mut groups = Vec::new();
                let mut total = 0usize;
                for (idx, tab) in self.tabs.iter_mut().enumerate() {
                    if let TabContent::Text(tx) = tab {
                        if let Ok(matches) = find_all_in_document(&tx.doc, &opts) {
                            if !matches.is_empty() {
                                total += matches.len();
                                tx.find_matches =
                                    matches.iter().map(|m| (m.char_start, m.char_end)).collect();
                                groups.push(SearchResultGroup {
                                    title: tx.doc.title.clone(),
                                    path: tx.doc.path.clone(),
                                    tab_index: Some(idx),
                                    matches,
                                });
                            }
                        }
                    }
                }
                self.search_dock_query = opts.query;
                self.search_results = groups;
                self.search_dock_collapsed.clear();
                self.search_dock_open = true;
                self.dialogs.find.status_msg = if tr.is_zh() {
                    format!("在所有打开文档中共找到 {total} 处匹配")
                } else if tr.is_ru() {
                    format!("Найдено {total} совпадений во всех открытых документах")
                } else {
                    format!("Found {total} match(es) across open documents")
                };
            }
            DialogCommand::CopyRegexMatches => {
                let opts = self.dialogs.find.opts.clone();
                if let Some(tx) = self.active_text() {
                    match find_all_in_document(&tx.doc, &opts) {
                        Ok(matches) => {
                            let joined: String = matches
                                .iter()
                                .map(|m| m.matched_text.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            self.write_clipboard(&joined);
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("已复制 {} 处匹配结果到剪贴板", matches.len())
                            } else {
                                format!("Copied {} matches to clipboard", matches.len())
                            };
                        }
                        Err(e) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::ReplaceOne => {
                let opts = self.dialogs.find.opts.clone();
                self.config.push_find_history(opts.query.clone());
                self.config.push_replace_history(opts.replace.clone());
                if let Some(tx) = self.active_text_mut() {
                    let (a, _) = tx.doc.selection.ordered();
                    let from = tx.doc.pos_to_char(a);
                    if let Ok(Some(m)) = find_next_in_document(&tx.doc, from, &opts) {
                        let _ = replace_single_in_document(&mut tx.doc, &m, &opts);
                        self.dialogs.find.status_msg = tr
                            .pick("已替换 1 处匹配", "Replaced 1 occurrence")
                            .to_owned();
                    }
                }
                self.action_find_step(false);
            }
            DialogCommand::ReplaceAllCurrent => {
                let opts = self.dialogs.find.opts.clone();
                self.config.push_find_history(opts.query.clone());
                self.config.push_replace_history(opts.replace.clone());
                if let Some(tx) = self.active_text_mut() {
                    match replace_all_in_document(&mut tx.doc, &opts) {
                        Ok(n) => {
                            tx.find_matches.clear();
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("已替换 {n} 处匹配")
                            } else if tr.is_ru() {
                                format!("Заменено {n} совпадений")
                            } else {
                                format!("Replaced {n} occurrence(s)")
                            };
                        }
                        Err(e) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::ReplaceAllOpen => {
                let mut opts = self.dialogs.find.opts.clone();
                opts.in_selection = false;
                let mut total = 0usize;
                for tab in &mut self.tabs {
                    if let TabContent::Text(tx) = tab {
                        if let Ok(n) = replace_all_in_document(&mut tx.doc, &opts) {
                            total += n;
                        }
                    }
                }
                self.dialogs.find.status_msg = if tr.is_zh() {
                    format!("已在所有打开标签页中替换 {total} 处匹配")
                } else {
                    format!("Replaced {total} occurrence(s) across all open tabs")
                };
            }
            DialogCommand::FindInDir => {
                let dir_opts = self.build_dir_search_opts();
                let lbl = tr
                    .loc(
                        "正在目录中查找...",
                        "Searching directory...",
                        "Поиск в файлах...",
                    )
                    .to_owned();
                self.dialogs.find.status_msg = lbl.clone();
                self.jobs.spawn_dir_search(lbl, dir_opts);
            }
            DialogCommand::ReplaceInDir => {
                let dir_opts = self.build_dir_search_opts();
                let lbl = tr
                    .loc(
                        "正在目录中替换...",
                        "Replacing in directory...",
                        "Замена в файлах...",
                    )
                    .to_owned();
                self.dialogs.find.status_msg = lbl.clone();
                self.jobs.spawn_dir_replace(lbl, dir_opts);
            }
            DialogCommand::MarkAll { with_bookmark } => {
                let opts = self.dialogs.find.opts.clone();
                let style = self.active_mark_style;
                if let Some(tx) = self.active_text_mut() {
                    match find_all_in_document(&tx.doc, &opts) {
                        Ok(matches) => {
                            let ranges: Vec<(usize, usize)> =
                                matches.iter().map(|m| (m.char_start, m.char_end)).collect();
                            if with_bookmark {
                                for m in &matches {
                                    tx.doc.bookmarks.insert(m.line);
                                }
                            }
                            let n = ranges.len();
                            tx.doc.add_mark_ranges(style, ranges);
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("已标记 {n} 处匹配")
                            } else {
                                format!("Marked {n} match(es)")
                            };
                        }
                        Err(e) => {
                            self.dialogs.find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::ClearMark => {
                let style = self.active_mark_style;
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.clear_mark_style(style);
                    self.dialogs.find.status_msg = tr
                        .pick("已清除当前标记颜色", "Cleared active mark color")
                        .to_owned();
                }
            }
            DialogCommand::ClearAllMarks => {
                self.action_clear_highlights();
                self.dialogs.find.status_msg =
                    tr.pick("已清除全部标记", "Cleared all marks").to_owned();
            }
            DialogCommand::BatchFind => {
                let kws = ndd_search::batch::parse_keywords(&self.dialogs.batch_find.find_text);
                let mc = self.dialogs.batch_find.match_case;
                if let Some(tx) = self.active_text() {
                    if let Ok(res) = batch_find(&tx.doc.text(), &kws, mc) {
                        let total: usize = res.iter().map(|b| b.matches.len()).sum();
                        let kw_prefix = tr.pick("关键字", "Keyword");
                        self.search_results = res
                            .into_iter()
                            .map(|b| SearchResultGroup {
                                title: format!("{kw_prefix}: {}", b.keyword),
                                path: tx.doc.path.clone(),
                                tab_index: Some(self.active_tab),
                                matches: b.matches,
                            })
                            .collect();
                        self.search_dock_query = tr.pick("批量查找", "Batch Find").to_owned();
                        self.search_dock_collapsed.clear();
                        self.search_dock_open = true;
                        self.dialogs.batch_find.status_msg = if tr.is_zh() {
                            format!("共找到 {total} 处匹配")
                        } else {
                            format!("Found {total} hits")
                        };
                    }
                }
            }
            DialogCommand::BatchReplace => {
                let finds = ndd_search::batch::parse_keywords(&self.dialogs.batch_find.find_text);
                let repls =
                    ndd_search::batch::parse_keywords(&self.dialogs.batch_find.replace_text);
                let mc = self.dialogs.batch_find.match_case;
                if let Some(tx) = self.active_text_mut() {
                    match batch_replace(&mut tx.doc, &finds, &repls, mc) {
                        Ok(n) => {
                            self.dialogs.batch_find.status_msg = if tr.is_zh() {
                                format!("已批量替换 {n} 处匹配")
                            } else {
                                format!("Batch replaced {n} hits")
                            };
                        }
                        Err(e) => {
                            self.dialogs.batch_find.status_msg = if tr.is_zh() {
                                format!("出错: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
            }
            DialogCommand::BatchMark => {
                let kws = ndd_search::batch::parse_keywords(&self.dialogs.batch_find.find_text);
                if let Some(tx) = self.active_text_mut() {
                    let n = batch_mark(&mut tx.doc, &kws);
                    self.dialogs.batch_find.status_msg = if tr.is_zh() {
                        format!("已标记 {n} 处匹配")
                    } else {
                        format!("Marked {n} occurrences")
                    };
                }
            }
            DialogCommand::BatchClearMark => {
                self.action_clear_highlights();
                self.dialogs.batch_find.status_msg =
                    tr.pick("已清除标记", "Cleared marks").to_owned();
            }
            DialogCommand::GotoLineOrOffset(input) => {
                let trimmed = input.trim();
                match self.tabs.get_mut(self.active_tab) {
                    Some(TabContent::Hex(hx)) => {
                        let addr = if let Some(h) = trimmed
                            .strip_prefix("0x")
                            .or_else(|| trimmed.strip_prefix("0X"))
                        {
                            u64::from_str_radix(h, 16).ok()
                        } else {
                            trimmed.parse::<u64>().ok()
                        };
                        if let Some(a) = addr {
                            hx.hex.goto_address(a);
                        }
                    }
                    _ => {
                        if let Ok(line) = trimmed.parse::<usize>() {
                            self.goto_line_in_active(line);
                        }
                    }
                }
            }
            DialogCommand::ApplyColumnEdit(mode) => {
                if let Some(tx) = self.active_text_mut() {
                    tx.doc.column_edit_from_cursor(&mode);
                    self.notify(tr.pick("已应用列块编辑", "Applied column block edit"));
                }
            }
            DialogCommand::OpenWithChosenMode(path, mode) => {
                self.open_path_in_mode(path, mode, false);
            }
            DialogCommand::ApplyUniversalOpToActiveDoc(op) => {
                if let Some(tx) = self.active_text_mut() {
                    match apply_universal_op_text(&tx.doc.text(), &op) {
                        Ok(next) => {
                            tx.doc.set_full_text(&next);
                            self.notify(tr.pick(
                                "已应用万能文本处理操作",
                                "Applied Universal Text Processor transform",
                            ));
                        }
                        Err(e) => {
                            let msg = if tr.is_zh() {
                                format!("文本处理出错: {e}")
                            } else {
                                format!("Transform error: {e}")
                            };
                            self.notify(msg);
                        }
                    }
                }
            }
            DialogCommand::RunBigFileConvert {
                src,
                dst,
                src_encoding,
                dst_encoding,
                target_eol,
                find_pattern,
                replace_with,
                use_regex,
                match_case,
            } => {
                let lbl = tr
                    .loc(
                        "正在流式转换文件...",
                        "Converting file...",
                        "Конвертация файла...",
                    )
                    .to_owned();
                self.jobs.spawn_big_file_convert(
                    lbl,
                    src,
                    dst,
                    src_encoding,
                    dst_encoding,
                    target_eol,
                    find_pattern,
                    replace_with,
                    use_regex,
                    match_case,
                );
            }
            DialogCommand::RunBigFileUniversal {
                src,
                dst,
                src_encoding,
                dst_encoding,
                op,
            } => {
                let lbl = tr
                    .loc(
                        "正在处理文件...",
                        "Processing file...",
                        "Обработка файла...",
                    )
                    .to_owned();
                self.jobs
                    .spawn_big_file_universal(lbl, src, dst, src_encoding, dst_encoding, op);
            }
            DialogCommand::RunFileHash { path, algo } => {
                let lbl = tr
                    .loc(
                        "正在计算文件哈希...",
                        "Hashing file...",
                        "Хеширование файла...",
                    )
                    .to_owned();
                self.jobs.spawn_file_hash(lbl, path, algo);
            }
            DialogCommand::CopyToClipboard(s) => self.write_clipboard(&s),
            DialogCommand::ThemeChanged(tid) => {
                self.theme = Theme::builtin(tid);
                apply_theme_visuals(ctx, &self.theme);
                self.persist_config();
            }
            DialogCommand::CustomThemeImported(custom) => {
                self.theme = custom;
                apply_theme_visuals(ctx, &self.theme);
            }
            DialogCommand::RunPluginAction {
                plugin_id,
                action_id,
            } => self.action_run_plugin(&plugin_id, &action_id),
            DialogCommand::RunScratchLua(script) => {
                let res = if let Some(TabContent::Text(tx)) = self.tabs.get_mut(self.active_tab) {
                    self.plugins.run_inline_script(&script, &mut tx.doc)
                } else {
                    self.notify(tr.pick(
                        "请切换到文本文档标签页后再运行 Lua 脚本",
                        "Switch to a text document tab to run Lua",
                    ));
                    return;
                };
                self.apply_plugin_outcome(res);
            }
            DialogCommand::ReloadPlugins => {
                self.plugins.reload();
                let n = self.plugins.plugins.len();
                let msg = if tr.is_zh() {
                    format!("已加载 {n} 个插件")
                } else {
                    format!("Loaded {n} plugin(s)")
                };
                self.notify(msg);
            }
            DialogCommand::PlayMacroTimes { saved_name, count } => {
                self.action_play_macro(saved_name.as_deref(), count);
            }
            DialogCommand::SaveMacro(name) => {
                if self.macro_rec.save_last(name.clone()) {
                    self.config.saved_macros = self.macro_rec.saved_macros().to_vec();
                    self.persist_config();
                    self.dialogs.macro_dlg.status_msg = if tr.is_zh() {
                        format!("已保存宏 '{name}'")
                    } else {
                        format!("Saved macro '{name}'")
                    };
                } else {
                    self.dialogs.macro_dlg.status_msg = tr
                        .pick("请先录制一个宏再保存", "Record a macro first before saving")
                        .to_owned();
                }
            }
            DialogCommand::DeleteMacro(name) => {
                self.macro_rec.delete_saved(&name);
                self.config.saved_macros = self.macro_rec.saved_macros().to_vec();
                self.persist_config();
            }
            DialogCommand::ConfigChanged => {
                if !self.config.auto_check_updates {
                    self.update_banner_visible = false;
                }
                self.persist_config();
            }
            DialogCommand::CheckForUpdatesNow => {
                self.action_check_for_updates(true);
            }
            DialogCommand::DownloadAvailableUpdate => {
                if let Some(info) = self.dialogs.update.available.clone() {
                    if let Some(asset) = info.asset {
                        let label = if tr.is_zh() {
                            format!("正在下载 NotepadRS {}...", info.tag_name)
                        } else if tr.is_ru() {
                            format!("Загрузка NotepadRS {}...", info.tag_name)
                        } else {
                            format!("Downloading NotepadRS {}...", info.tag_name)
                        };
                        let (current, total, cancel) = self.jobs.spawn_update_download(
                            label,
                            info.version,
                            asset,
                            info.sha256sums_url,
                        );
                        self.dialogs.update.phase = crate::dialogs::UpdatePhase::Downloading {
                            current,
                            total,
                            cancel,
                        };
                    }
                }
            }
            DialogCommand::LaunchDownloadedUpdate(path) => {
                match crate::updater::launch_downloaded_update(&path) {
                    Ok(should_exit) => {
                        self.notify(tr.pick(
                            "已启动安装程序，请按向导完成更新",
                            "Installer launched; follow the prompt to finish updating",
                        ));
                        if should_exit {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Err(e) => {
                        self.notify(e);
                    }
                }
            }
            DialogCommand::OpenDownloadFolder(path) => {
                if let Err(e) = crate::updater::open_download_folder(&path) {
                    self.notify(e);
                }
            }
            DialogCommand::OpenExternalUrl(url) => {
                if let Err(e) = crate::app::open_in_os(&url) {
                    self.notify(e.to_string());
                }
            }
            DialogCommand::SkipUpdateVersion(ver) => {
                self.update_banner_visible = false;
                self.config.skipped_update_version = Some(ver);
                self.persist_config();
                self.notify(tr.pick("已跳过该版本更新提醒", "Skipped reminder for this version"));
            }
        }
    }

    fn build_dir_search_opts(&self) -> DirectorySearchOptions {
        let st = &self.dialogs.find;
        DirectorySearchOptions {
            root_dir: PathBuf::from(st.dir_path_str.trim()),
            search: st.opts.clone(),
            skip_dirs: st
                .skip_dirs_str
                .split([';', ',', ' '])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            file_types: if st.file_types_str.trim().is_empty() {
                Vec::new()
            } else {
                vec![st.file_types_str.clone()]
            },
            filename_regex: if st.filename_regex_str.trim().is_empty() {
                None
            } else {
                Some(st.filename_regex_str.trim().to_owned())
            },
            skip_child_dirs: st.dir_opts.skip_child_dirs,
            skip_hidden: st.dir_opts.skip_hidden,
            skip_binary: st.dir_opts.skip_binary,
            max_file_size_mb: st.max_mb_str.trim().parse().ok(),
        }
    }
}
