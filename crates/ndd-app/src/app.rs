//! Core application state, startup/session restoration, global keyboard shortcut
//! dispatch, periodic timers (Auto-Save, Tail-f, External File Watcher, Single-Instance IPC),
//! non-blocking Background Jobs, Split View, Unsaved Changes Modal, drag-and-drop, and layout.

use crate::dialogs::{render_all_dialogs, AllDialogs};
use crate::editor_widget::{render_code_editor, EditorContextEvent, EditorRenderConfig};
use crate::fonts::{apply_theme_visuals, configure_fonts, to_color32};
use crate::jobs::{BackgroundJobManager, FileMonitor};
use crate::panels::{
    render_file_list_panel, render_folder_tree_panel, render_markdown_preview,
    render_search_results_panel, PanelAction, SearchResultGroup,
};
use crate::tabs::{TabContent, TextTabState};
use crate::views::{
    render_big_file_view, render_bin_compare_view, render_dir_compare_view,
    render_file_compare_view, render_hex_view, ViewAction,
};
use crate::CliArgs;
use egui::{vec2, Context, Key, RichText, Stroke, Ui};
use ndd_config::{
    AppConfig, I18n, KeyCombo, SessionSnapshot, ShortcutAction, SingleInstanceServer,
};
use ndd_core::{Document, ExternalFileChange, MacroRecorder, MarkStyle, Position, Selection};
use ndd_plugin::PluginManager;
use ndd_syntax::{LanguageCatalog, SyntaxEngine, Theme, ThemeId};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitMode {
    #[default]
    None,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingCloseAction {
    CloseTab(usize),
    CloseAll,
    CloseOthers(usize),
    CloseLeft(usize),
    CloseRight(usize),
    ExitApp,
}

pub struct NotepadApp {
    pub config: AppConfig,
    pub theme: Theme,
    pub catalog: LanguageCatalog,
    pub syntax: SyntaxEngine,
    pub plugins: PluginManager,
    pub macro_rec: MacroRecorder,

    pub tabs: Vec<TabContent>,
    pub active_tab: usize,
    pub next_untitled_id: usize,
    last_window_title: String,

    // Split View & Tab drag reorder
    pub split_mode: SplitMode,
    pub secondary_tab: Option<usize>,
    pub active_pane_is_secondary: bool,
    pub dragging_tab: Option<usize>,

    // Unsaved changes confirmation modal
    pub pending_close: Option<PendingCloseAction>,
    pub allow_exit_now: bool,

    pub dialogs: AllDialogs,
    pub active_mark_style: MarkStyle,

    // Compare pending left file selection (Tab right-click -> Select Left/Right Cmp File)
    pub pending_cmp_left: Option<PathBuf>,

    // Sidebars & bottom panels
    pub folder_filter: String,
    pub expanded_dirs: HashSet<PathBuf>,
    pub search_dock_open: bool,
    pub search_dock_query: String,
    pub search_dock_filter: String,
    pub search_dock_expand_override: Option<bool>,
    pub search_dock_collapsed: HashSet<usize>,
    pub search_results: Vec<SearchResultGroup>,
    pub zoom_wheel_accum: f32,

    // Background async jobs & Single-Instance IPC server
    pub jobs: BackgroundJobManager,
    pub single_instance: Option<SingleInstanceServer>,

    // Auto-updater background check state & top banner
    pub update_check_rx: Option<(
        bool,
        std::sync::mpsc::Receiver<crate::updater::UpdateCheckOutcome>,
    )>,
    pub startup_update_check_done: bool,
    pub startup_time: Instant,
    pub update_banner_visible: bool,

    // Clipboard fallback + status toast
    pub clipboard_fallback: String,
    pub status_toast: String,
    pub status_toast_until: Option<Instant>,

    // Timers
    pub last_auto_save: Instant,
    pub last_tail_poll: Instant,
    pub last_external_poll: Instant,
    file_monitor: Option<FileMonitor>,
    pub clean_mode: bool,
}

impl NotepadApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cli: CliArgs) -> Self {
        configure_fonts(&cc.egui_ctx);

        let mut plugin_dirs = vec![AppConfig::user_plugins_dir()];
        let local_examples = PathBuf::from("plugins/examples");
        if local_examples.is_dir() {
            plugin_dirs.push(local_examples);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for candidate in [
                    dir.join("plugins/examples"),
                    dir.join("../Resources/plugins/examples"),
                    dir.join("../share/notepad-rs/plugins/examples"),
                ] {
                    if candidate.is_dir() {
                        plugin_dirs.push(candidate);
                    }
                }
            }
        }
        let system_examples = PathBuf::from("/usr/share/notepad-rs/plugins/examples");
        if system_examples.is_dir() {
            plugin_dirs.push(system_examples);
        }
        Self::with_plugins(&cc.egui_ctx, cli, PluginManager::new(plugin_dirs))
    }

    fn with_plugins(ctx: &Context, cli: CliArgs, plugins: PluginManager) -> Self {
        let mut config = if cli.clean {
            AppConfig::default()
        } else {
            AppConfig::load()
        };

        if let Some(lang) = cli.parsed_ui_lang() {
            config.ui_language = lang;
        }
        if let Some(ref theme_arg) = cli.theme {
            let norm = theme_arg.to_ascii_lowercase().replace(['-', '_', ' '], "");
            if let Some(&tid) = ThemeId::ALL.iter().find(|t| {
                t.display_name()
                    .to_ascii_lowercase()
                    .replace(['-', '_', ' ', '(', ')'], "")
                    .contains(&norm)
            }) {
                config.theme = tid;
            }
        }
        if let Some(ref folder) = cli.folder {
            config.workspace_folder = Some(folder.clone());
            config.show_folder_tree = true;
        }

        let theme = Theme::builtin(config.theme);
        apply_theme_visuals(ctx, &theme);
        // Let NotepadRS own Ctrl+= / Ctrl+- / Ctrl+0 editor font zooming instead of egui's global UI scaling.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);

        let mut catalog = LanguageCatalog::new();
        catalog.custom_ext_overrides = config.custom_ext_overrides.clone();
        catalog.user_languages = config.user_languages.clone();

        let macro_rec = MacroRecorder::new(config.saved_macros.clone());

        let single_instance = if cli.clean || cli.new_window {
            None
        } else {
            Self::listen_for_files(ctx, ndd_config::single_instance::default_endpoint_path())
        };

        let mut app = Self {
            config,
            theme,
            catalog,
            syntax: SyntaxEngine::new(),
            plugins,
            macro_rec,
            tabs: Vec::new(),
            active_tab: 0,
            next_untitled_id: 1,
            last_window_title: String::new(),
            split_mode: SplitMode::None,
            secondary_tab: None,
            active_pane_is_secondary: false,
            dragging_tab: None,
            pending_close: None,
            allow_exit_now: false,
            dialogs: AllDialogs::default(),
            active_mark_style: MarkStyle::Style1,
            pending_cmp_left: None,
            folder_filter: String::new(),
            expanded_dirs: HashSet::new(),
            search_dock_open: false,
            search_dock_query: String::new(),
            search_dock_filter: String::new(),
            search_dock_expand_override: None,
            search_dock_collapsed: HashSet::new(),
            search_results: Vec::new(),
            zoom_wheel_accum: 0.0,
            jobs: BackgroundJobManager::default(),
            single_instance,
            update_check_rx: None,
            startup_update_check_done: false,
            startup_time: Instant::now(),
            update_banner_visible: false,
            clipboard_fallback: String::new(),
            status_toast: String::new(),
            status_toast_until: None,
            last_auto_save: Instant::now(),
            last_tail_poll: Instant::now(),
            last_external_poll: Instant::now(),
            file_monitor: None,
            clean_mode: cli.clean,
        };

        // 1. Restore previous session if enabled and not clean mode.
        if !cli.clean && app.config.restore_last_session {
            app.restore_session();
        }

        // 2. Process CLI file arguments, --diff, --dir-diff, --hex, --line.
        if let Some(ref pair) = cli.diff {
            if pair.len() == 2 {
                app.open_file_compare_paths(pair[0].clone(), pair[1].clone());
            }
        }
        if let Some(ref pair) = cli.dir_diff {
            if pair.len() == 2 {
                app.open_dir_compare_paths(pair[0].clone(), pair[1].clone());
            }
        }
        for (idx, file) in cli.files.iter().enumerate() {
            if cli.hex {
                app.open_path_in_hex(file.clone());
            } else {
                app.open_path_auto(file.clone());
            }
            if idx == 0 {
                if let Some(line_1based) = cli.line {
                    app.goto_line_in_active(line_1based);
                }
            }
        }

        // 3. Ensure at least one untitled document tab exists.
        if app.tabs.is_empty() {
            app.new_untitled_tab();
        }

        app
    }

    pub fn i18n(&self) -> I18n {
        I18n::new(self.config.ui_language)
    }

    pub fn focused_tab_index(&self) -> usize {
        if self.split_mode != SplitMode::None && self.active_pane_is_secondary {
            if let Some(sec) = self.secondary_tab {
                if sec < self.tabs.len() {
                    return sec;
                }
            }
        }
        self.active_tab.min(self.tabs.len().saturating_sub(1))
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.status_toast = msg.into();
        self.status_toast_until = Some(Instant::now() + Duration::from_secs(5));
    }

    pub fn persist_config(&self) {
        if !self.clean_mode {
            let _ = self.config.save();
        }
    }

    fn render_update_banner(&mut self, ctx: &Context, tr: I18n) {
        if !self.update_banner_visible || self.dialogs.update.open {
            return;
        }
        let Some(info) = self.dialogs.update.available.clone() else {
            self.update_banner_visible = false;
            return;
        };
        let p = self.theme.palette.clone();
        let mut open_dialog = false;
        let mut skip_ver = false;
        let mut disable_auto = false;
        let mut dismiss = false;

        egui::TopBottomPanel::top("update_available_banner")
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(p.toolbar_bg))
                    .stroke(Stroke::new(1.0_f32, to_color32(p.accent)))
                    .inner_margin(egui::Margin::symmetric(12, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let notice = if tr.is_zh() {
                        format!("发现新版本 NotepadRS {}", info.tag_name)
                    } else if tr.is_ru() {
                        format!("Доступна новая версия NotepadRS {}", info.tag_name)
                    } else {
                        format!("New NotepadRS {} is available", info.tag_name)
                    };
                    ui.label(RichText::new(notice).strong().color(to_color32(p.accent)));
                    if ui
                        .small_button(tr.pick("查看更新", "View Update"))
                        .clicked()
                    {
                        open_dialog = true;
                    }
                    if ui
                        .small_button(tr.pick("跳过此版本", "Skip This Version"))
                        .clicked()
                    {
                        skip_ver = true;
                    }
                    if ui
                        .small_button(tr.pick("关闭自动检查", "Disable Auto-Check"))
                        .clicked()
                    {
                        disable_auto = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            dismiss = true;
                        }
                    });
                });
            });

        if open_dialog {
            self.update_banner_visible = false;
            self.dialogs.update.open = true;
        } else if skip_ver {
            self.update_banner_visible = false;
            self.config.skipped_update_version = Some(info.version);
            self.persist_config();
            self.notify(tr.pick("已跳过该版本更新提醒", "Skipped reminder for this version"));
        } else if disable_auto {
            self.update_banner_visible = false;
            self.config.auto_check_updates = false;
            self.persist_config();
            self.notify(tr.pick(
                "已关闭启动时自动检查更新（可在设置中重新开启）",
                "Automatic update checks disabled (re-enable anytime in Preferences)",
            ));
        } else if dismiss {
            self.update_banner_visible = false;
        }
    }

    fn listen_for_files(ctx: &Context, endpoint: PathBuf) -> Option<SingleInstanceServer> {
        let ctx = ctx.clone();
        SingleInstanceServer::start_at_with_wakeup(endpoint, move || ctx.request_repaint())
    }

    fn poll_background_timers(&mut self, ctx: &Context) {
        let now = Instant::now();

        // 1. Poll background async jobs (request snappy 80ms repaint while busy).
        if self.jobs.has_active() {
            ctx.request_repaint_after(Duration::from_millis(80));
            let completed = self.jobs.poll_completed();
            for comp in completed {
                self.handle_job_completion(comp);
            }
        }

        // 1b. Delayed silent startup auto-update check (respects config.auto_check_updates & 12h interval).
        if !self.startup_update_check_done {
            if self.clean_mode || !self.config.auto_check_updates {
                self.startup_update_check_done = true;
            } else if now.duration_since(self.startup_time) >= Duration::from_millis(1500) {
                self.startup_update_check_done = true;
                let now_unix = crate::updater::now_unix_secs();
                if crate::updater::should_run_auto_check(
                    self.config.auto_check_updates,
                    self.config.last_update_check_unix,
                    now_unix,
                ) {
                    self.action_check_for_updates(false);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }

        // 1c. Poll active background update check receiver.
        if let Some((manual, ref rx)) = self.update_check_rx {
            ctx.request_repaint_after(Duration::from_millis(120));
            match rx.try_recv() {
                Ok(outcome) => {
                    self.update_check_rx = None;
                    self.handle_update_check_outcome(manual, outcome);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.update_check_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        // 2. IPC wakes the window on delivery, so drain even just after the last frame.
        if let Some(server) = &self.single_instance {
            let messages = server.poll_messages();
            if !messages.is_empty() {
                for msg in messages {
                    for p in msg.files {
                        self.open_path_auto(p);
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        // 3. Only wake the UI for timers that actually have work. Skip missed
        // intervals after sleep instead of replaying them on the first input.
        // egui subtracts the predicted frame duration from delayed repaints.
        // Avoid a busy loop near a deadline and cap only the scheduled wait
        // (a manually edited auto-save interval may exceed Instant's range).
        let wake_after = |delay: Duration| {
            ctx.request_repaint_after(
                delay.clamp(Duration::from_millis(32), Duration::from_secs(600)),
            );
        };
        let tick = |last: &mut Instant, interval: Duration| {
            let elapsed = now.duration_since(*last);
            let due = elapsed >= interval;
            if due {
                *last = now;
            }
            let remaining = if due { interval } else { interval - elapsed };
            wake_after(remaining);
            due
        };
        let any_tail = self
            .tabs
            .iter()
            .any(|t| t.as_text().is_some_and(|tx| tx.doc.tail_mode));
        if any_tail && tick(&mut self.last_tail_poll, Duration::from_millis(600)) {
            for tab in &mut self.tabs {
                if let TabContent::Text(tx) = tab {
                    if tx.doc.tail_mode && matches!(tx.doc.append_tail_from_disk(), Ok(true)) {
                        tx.scroll_to_line = Some(tx.doc.line_count().saturating_sub(1));
                    }
                }
            }
        }

        // 4. Never wait on filesystem metadata in the input/paint thread.
        if let Some(monitor) = &self.file_monitor {
            for (check, change) in monitor.changes.try_iter() {
                for tx in self.tabs.iter_mut().filter_map(TabContent::as_text_mut) {
                    if self.config.watch_external_changes
                        && !tx.doc.tail_mode
                        && tx.external_change == ExternalFileChange::None
                        && check.still_applies(&tx.doc)
                    {
                        tx.external_change = change;
                    }
                }
            }
        }
        let mut watched = self
            .tabs
            .iter()
            .filter_map(TabContent::as_text)
            .filter(|tx| {
                !tx.doc.tail_mode
                    && tx.doc.path.is_some()
                    && tx.external_change == ExternalFileChange::None
            })
            .peekable();
        if self.config.watch_external_changes
            && watched.peek().is_some()
            && tick(&mut self.last_external_poll, Duration::from_millis(1500))
        {
            if self.file_monitor.is_none() {
                self.file_monitor = FileMonitor::start(ctx.clone());
            }
            if let Some(monitor) = &self.file_monitor {
                monitor.submit(
                    watched
                        .filter_map(|tx| tx.doc.file_change_check())
                        .collect(),
                );
            }
        }

        // 5. Periodic auto-save for modified file-backed documents.
        if self.config.auto_save_enabled
            && tick(
                &mut self.last_auto_save,
                Duration::from_secs(self.config.auto_save_interval_secs.max(10)),
            )
        {
            self.save_all_file_backed();
        }

        if let Some(until) = self.status_toast_until {
            if now >= until {
                self.status_toast.clear();
                self.status_toast_until = None;
            } else {
                wake_after(until - now);
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for path in dropped {
            if path.is_dir() {
                self.config.workspace_folder = Some(path);
                self.config.show_folder_tree = true;
            } else {
                self.open_path_auto(path);
            }
        }
    }

    fn handle_global_shortcuts(&mut self, ctx: &Context) {
        let zoom_steps = extract_ctrl_wheel_zoom_steps(ctx, &mut self.zoom_wheel_accum);
        if zoom_steps > 0 {
            for _ in 0..zoom_steps.min(6) {
                self.zoom_in();
            }
        } else if zoom_steps < 0 {
            for _ in 0..(-zoom_steps).min(6) {
                self.zoom_out();
            }
        }

        let lookup = self.config.shortcuts.lookup_map();
        let pressed_keys: Vec<(Key, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|ev| match ev {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });

        for (key, mods) in pressed_keys {
            let Some(key_name) = egui_key_to_name(key) else {
                continue;
            };
            let combo = KeyCombo {
                ctrl: mods.ctrl || mods.command,
                shift: mods.shift,
                alt: mods.alt,
                key: key_name.to_owned(),
            };
            if let Some(&action) = lookup.get(&combo) {
                if (self.dialogs.any_open() || self.pending_close.is_some())
                    && matches!(
                        action,
                        ShortcutAction::Copy
                            | ShortcutAction::Cut
                            | ShortcutAction::Paste
                            | ShortcutAction::SelectAll
                            | ShortcutAction::Undo
                            | ShortcutAction::Redo
                    )
                {
                    continue;
                }
                self.execute_shortcut_action(action, ctx);
            }
        }
    }

    fn update_window_title(&mut self, ctx: &Context) {
        let tr = self.i18n();
        let idx = self.focused_tab_index();
        let title = if let Some(tab) = self.tabs.get(idx) {
            let dirty = if tab.is_modified() { "*" } else { "" };
            let path_part = tab
                .file_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| tab.title_localized(tr));
            format!("{dirty}{path_part} — NotepadRS")
        } else {
            "NotepadRS".into()
        };
        // Every viewport command requests another frame, even for an unchanged title.
        if title != self.last_window_title {
            self.last_window_title.clone_from(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    /// Render a single pane (used both for full-screen CentralPanel and each half of Split View).
    fn render_workspace_pane(
        &mut self,
        ui: &mut Ui,
        tab_idx: usize,
        pane_id: &'static str,
        allow_kbd: bool,
        tr: I18n,
    ) -> (Vec<EditorContextEvent>, Vec<ViewAction>, bool) {
        let mut editor_events = Vec::new();
        let mut view_actions = Vec::new();
        let font_size = self.config.font_size;
        let pane_clicked = ui.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| ui.max_rect().contains(pos))
        });

        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return (editor_events, view_actions, pane_clicked);
        };

        // External file change banner above text editor
        if let TabContent::Text(tx) = tab {
            if tx.external_change != ExternalFileChange::None {
                let p = &self.theme.palette;
                let mut do_reload = false;
                let mut do_ignore = false;
                egui::Frame::NONE
                    .fill(to_color32(p.toolbar_bg))
                    .stroke(Stroke::new(1.0_f32, to_color32(p.modified_bar)))
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let notice = match tx.external_change {
                                ExternalFileChange::ModifiedOnDisk => tr.pick(
                                    "文件已在外部被修改，是否重新加载？",
                                    "File modified externally on disk",
                                ),
                                ExternalFileChange::DeletedOnDisk => {
                                    tr.pick("文件在磁盘上已被删除！", "File deleted on disk")
                                }
                                ExternalFileChange::None => "",
                            };
                            ui.label(
                                RichText::new(notice)
                                    .strong()
                                    .color(to_color32(p.modified_bar)),
                            );
                            if tx.external_change == ExternalFileChange::ModifiedOnDisk
                                && ui.small_button(tr.pick("重新加载", "Reload")).clicked()
                            {
                                do_reload = true;
                            }
                            if ui.small_button(tr.pick("忽略", "Ignore")).clicked() {
                                do_ignore = true;
                            }
                        });
                    });
                if do_reload {
                    let enc = tx.doc.encoding;
                    if tx.doc.reload_with_encoding(enc).is_ok() {
                        tx.invalidate_caches();
                        tx.external_change = ExternalFileChange::None;
                    }
                } else if do_ignore {
                    tx.doc.acknowledge_external_change();
                    tx.external_change = ExternalFileChange::None;
                }
            }
        }

        if let Some(tab) = self.tabs.get_mut(tab_idx) {
            match tab {
                TabContent::Text(tx) => {
                    let cfg = EditorRenderConfig {
                        theme: &self.theme,
                        i18n: tr,
                        font_size: self.config.font_size,
                        tab_width: self.config.tab_width,
                        replace_tab_with_spaces: self.config.replace_tab_with_spaces,
                        auto_indent: self.config.auto_indent,
                        auto_close_brackets: self.config.auto_close_brackets,
                        enable_autocomplete: self.config.enable_autocomplete,
                        word_wrap: self.config.word_wrap,
                        show_spaces: self.config.show_spaces,
                        show_eol: self.config.show_eol,
                        show_indent_guide: self.config.show_indent_guide,
                        show_web_addr: self.config.show_web_addr,
                        allow_keyboard_input: allow_kbd,
                        pane_id,
                    };
                    editor_events = render_code_editor(
                        ui,
                        tx,
                        &cfg,
                        &self.syntax,
                        &self.catalog,
                        &mut self.macro_rec,
                        &mut self.clipboard_fallback,
                    );
                }
                TabContent::BigFile(bf) => {
                    view_actions = render_big_file_view(ui, bf, &self.theme, tr, font_size);
                }
                TabContent::Hex(hx) => {
                    view_actions = render_hex_view(ui, hx, &self.theme, tr, font_size);
                }
                TabContent::FileCompare(fc) => {
                    view_actions = render_file_compare_view(ui, fc, &self.theme, tr, font_size);
                }
                TabContent::DirCompare(dc) => {
                    view_actions = render_dir_compare_view(ui, dc, &self.theme, tr);
                }
                TabContent::BinCompare(bc) => {
                    render_bin_compare_view(ui, bc, &self.theme, tr, font_size);
                }
            }
        }

        (editor_events, view_actions, pane_clicked)
    }

    fn render_unsaved_confirm_modal(&mut self, ctx: &Context) {
        let Some(action) = self.pending_close else {
            return;
        };
        let tr = self.i18n();
        let dirty_titles = self.dirty_titles_for_action(action);
        let is_multi = dirty_titles.len() > 1;
        let mut choice: Option<i8> = None; // 1 = save, 0 = discard, -1 = cancel

        egui::Window::new(tr.pick("未保存的更改", "Unsaved Changes"))
            .id(egui::Id::new("dlg_unsaved_confirm"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .default_width(420.0)
            .show(ctx, |ui| {
                let prompt = if is_multi {
                    tr.loc(
                        "以下文档有尚未保存的更改，关闭前是否保存？",
                        "The following documents have unsaved changes. Save before closing?",
                        "Следующие документы содержат несохранённые изменения. Сохранить перед закрытием?",
                    )
                } else {
                    tr.loc(
                        "当前文档有尚未保存的更改，关闭前是否保存？",
                        "This document has unsaved changes. Save before closing?",
                        "Документ содержит несохранённые изменения. Сохранить перед закрытием?",
                    )
                };
                ui.label(RichText::new(prompt).strong());
                ui.add_space(6.0);
                for name in dirty_titles.iter().take(8) {
                    ui.label(format!("  • {name}"));
                }
                if dirty_titles.len() > 8 {
                    ui.label(format!("  ... (+{})", dirty_titles.len() - 8));
                }
                ui.add_space(10.0);
                ui.separator();
                ui.horizontal(|ui| {
                    let save_lbl = if is_multi {
                        tr.pick("全部保存", "Save All")
                    } else {
                        tr.pick("保存", "Save")
                    };
                    let discard_lbl = if is_multi {
                        tr.pick("全部放弃", "Discard All")
                    } else {
                        tr.pick("不保存", "Don't Save")
                    };
                    if ui.button(save_lbl).clicked() {
                        choice = Some(1);
                    }
                    if ui.button(discard_lbl).clicked() {
                        choice = Some(0);
                    }
                    if ui.button(tr.pick("取消", "Cancel")).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        choice = Some(-1);
                    }
                });
            });

        match choice {
            Some(1) => self.complete_pending_close(true, ctx),
            Some(0) => self.complete_pending_close(false, ctx),
            Some(-1) => {
                self.pending_close = None;
            }
            _ => {}
        }
    }
}

impl eframe::App for NotepadApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Intercept OS window close button when dirty tabs exist!
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_exit_now
            && self.tabs.iter().any(TabContent::is_modified)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_close = Some(PendingCloseAction::ExitApp);
        }

        self.poll_background_timers(ctx);
        self.handle_dropped_files(ctx);
        self.handle_global_shortcuts(ctx);

        let tr = self.i18n();

        // 1. Top Menu Bar + Optional Vector Icon Toolbar + Document Tab Strip
        self.render_menu_bar(ctx);
        if self.config.show_toolbar {
            self.render_toolbar(ctx);
        }
        self.render_tab_bar(ctx);
        self.render_update_banner(ctx, tr);

        // 2. Bottom Status Bar (includes Background Job progress & Cancel button)
        self.render_status_bar(ctx);

        // 3. Dockable Bottom Search Results Panel (with Expand/Collapse All + Filter)
        if self.search_dock_open {
            let mut clear_clicked = false;
            let mut panel_actions = Vec::new();
            egui::TopBottomPanel::bottom("search_results_panel")
                .frame(
                    egui::Frame::side_top_panel(ctx.style().as_ref()).inner_margin(egui::Margin {
                        left: 8,
                        right: 8,
                        top: 5,
                        bottom: 4,
                    }),
                )
                .resizable(true)
                .default_height(190.0)
                .min_height(100.0)
                .show(ctx, |ui| {
                    panel_actions = render_search_results_panel(
                        ui,
                        &self.search_dock_query,
                        &self.search_results,
                        &mut self.search_dock_filter,
                        &mut self.search_dock_expand_override,
                        &mut self.search_dock_collapsed,
                        &self.theme,
                        tr,
                        &mut self.search_dock_open,
                        &mut clear_clicked,
                    );
                });
            if clear_clicked {
                self.search_results.clear();
                self.search_dock_collapsed.clear();
            }
            for act in panel_actions {
                self.handle_panel_action(act);
            }
        }

        // 4. Dockable Left Sidebars (Folder Explorer & Open File List)
        if self.config.show_folder_tree {
            let mut panel_actions = Vec::new();
            egui::SidePanel::left("folder_explorer_panel")
                .resizable(true)
                .default_width(230.0)
                .min_width(150.0)
                .show(ctx, |ui| {
                    panel_actions = render_folder_tree_panel(
                        ui,
                        self.config.workspace_folder.as_ref(),
                        &mut self.folder_filter,
                        &mut self.expanded_dirs,
                        &self.theme,
                        tr,
                    );
                });
            for act in panel_actions {
                self.handle_panel_action(act);
            }
        }

        if self.config.show_file_list {
            let mut panel_actions = Vec::new();
            egui::SidePanel::left("open_file_list_panel")
                .resizable(true)
                .default_width(200.0)
                .min_width(140.0)
                .show(ctx, |ui| {
                    panel_actions =
                        render_file_list_panel(ui, &self.tabs, self.active_tab, &self.theme, tr);
                });
            for act in panel_actions {
                self.handle_panel_action(act);
            }
        }

        // 5. Optional Right Markdown Live Preview Split Pane (revision-cached AST!)
        let focus_idx = self.focused_tab_index();
        let show_md = self
            .tabs
            .get(focus_idx)
            .and_then(TabContent::as_text)
            .is_some_and(|tx| tx.show_markdown_preview);
        if show_md {
            let (too_large, blocks) =
                if let Some(TabContent::Text(tx)) = self.tabs.get_mut(focus_idx) {
                    let large = tx.doc.len_bytes() > 10 * 1024 * 1024;
                    let b = if large {
                        Vec::new()
                    } else {
                        tx.ensure_markdown_blocks().to_vec()
                    };
                    (large, b)
                } else {
                    (false, Vec::new())
                };
            egui::SidePanel::right("markdown_preview_panel")
                .resizable(true)
                .default_width(420.0)
                .min_width(240.0)
                .show(ctx, |ui| {
                    render_markdown_preview(ui, too_large, &blocks, &self.theme, tr);
                });
        }

        // 6. Central Workspace (Single Pane or Horizontal / Vertical Split View)
        let mut all_editor_events: Vec<(usize, EditorContextEvent)> = Vec::new();
        let mut all_view_actions: Vec<(usize, ViewAction)> = Vec::new();
        let allow_kbd_base = !self.dialogs.any_open() && self.pending_close.is_none();

        let split_mode = self.split_mode;
        let primary_idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        let secondary_idx = self
            .secondary_tab
            .filter(|&i| i < self.tabs.len())
            .unwrap_or(primary_idx);

        // Reserve a non-overlapping edge strip equal to `resize_grab_radius_side` (4px) along
        // any edge bordered by an open resizable panel so CentralPanel's scrollbars and editor
        // canvas never fight the panel's resize handle for pointer hover on `LayerId::background`.
        let central_margin = egui::Margin {
            left: if self.config.show_folder_tree || self.config.show_file_list {
                4
            } else {
                0
            },
            right: if show_md { 4 } else { 0 },
            top: 0,
            bottom: if self.search_dock_open { 4 } else { 0 },
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(to_color32(self.theme.palette.bg))
                    .inner_margin(central_margin),
            )
            .show(ctx, |ui| match split_mode {
                SplitMode::None => {
                    let (ee, va, _) =
                        self.render_workspace_pane(ui, primary_idx, "primary", allow_kbd_base, tr);
                    for e in ee {
                        all_editor_events.push((primary_idx, e));
                    }
                    for v in va {
                        all_view_actions.push((primary_idx, v));
                    }
                }
                SplitMode::Horizontal | SplitMode::Vertical => {
                    let avail = ui.available_size();
                    let gap = 4.0;
                    let border_col = to_color32(self.theme.palette.border);
                    let accent_col = to_color32(self.theme.palette.accent);
                    let panel_bg = to_color32(self.theme.palette.panel_bg);
                    let sec_active = self.active_pane_is_secondary;
                    let mut close_split = false;
                    let mut new_sec_tab: Option<usize> = None;

                    let mut render_split_pair =
                        |this: &mut Self,
                         ui: &mut Ui,
                         pane1_size: egui::Vec2,
                         pane2_size: egui::Vec2| {
                            // Pane 1 (Primary)
                            let s1 = if !sec_active { accent_col } else { border_col };
                            ui.allocate_ui_with_layout(
                                pane1_size,
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::Frame::NONE.stroke(Stroke::new(1.0_f32, s1)).show(
                                        ui,
                                        |ui| {
                                            let (ee, va, clicked) = this.render_workspace_pane(
                                                ui,
                                                primary_idx,
                                                "split_primary",
                                                allow_kbd_base && !sec_active,
                                                tr,
                                            );
                                            if clicked {
                                                this.active_pane_is_secondary = false;
                                            }
                                            for e in ee {
                                                all_editor_events.push((primary_idx, e));
                                            }
                                            for v in va {
                                                all_view_actions.push((primary_idx, v));
                                            }
                                        },
                                    );
                                },
                            );

                            ui.add_space(gap);

                            // Pane 2 (Secondary with compact tab selector + close split button)
                            let s2 = if sec_active { accent_col } else { border_col };
                            ui.allocate_ui_with_layout(
                                pane2_size,
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::Frame::NONE.stroke(Stroke::new(1.0_f32, s2)).show(
                                        ui,
                                        |ui| {
                                            egui::Frame::NONE
                                                .fill(panel_bg)
                                                .inner_margin(egui::Margin::symmetric(8, 3))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(
                                                                tr.pick("分屏", "Split View"),
                                                            )
                                                            .small()
                                                            .strong()
                                                            .color(accent_col),
                                                        );
                                                        let sec_title = this
                                                            .tabs
                                                            .get(secondary_idx)
                                                            .map(|t| t.title_localized(tr))
                                                            .unwrap_or_default();
                                                        egui::ComboBox::from_id_salt(
                                                            "split_sec_tab_cb",
                                                        )
                                                        .selected_text(sec_title)
                                                        .show_ui(ui, |ui| {
                                                            for (i, t) in
                                                                this.tabs.iter().enumerate()
                                                            {
                                                                if ui
                                                                    .selectable_label(
                                                                        i == secondary_idx,
                                                                        t.title_localized(tr),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    new_sec_tab = Some(i);
                                                                }
                                                            }
                                                        });
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                if ui
                                                                    .small_button("×")
                                                                    .on_hover_text(tr.pick(
                                                                        "关闭分屏",
                                                                        "Close Split",
                                                                    ))
                                                                    .clicked()
                                                                {
                                                                    close_split = true;
                                                                }
                                                            },
                                                        );
                                                    });
                                                });
                                            let (ee, va, clicked) = this.render_workspace_pane(
                                                ui,
                                                secondary_idx,
                                                "split_secondary",
                                                allow_kbd_base && sec_active,
                                                tr,
                                            );
                                            if clicked {
                                                this.active_pane_is_secondary = true;
                                            }
                                            for e in ee {
                                                all_editor_events.push((secondary_idx, e));
                                            }
                                            for v in va {
                                                all_view_actions.push((secondary_idx, v));
                                            }
                                        },
                                    );
                                },
                            );
                        };

                    if split_mode == SplitMode::Horizontal {
                        let half_w = ((avail.x - gap) * 0.5).max(160.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            render_split_pair(
                                self,
                                ui,
                                vec2(half_w, avail.y),
                                vec2(half_w, avail.y),
                            );
                        });
                    } else {
                        let half_h = ((avail.y - gap) * 0.5).max(120.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            render_split_pair(
                                self,
                                ui,
                                vec2(avail.x, half_h),
                                vec2(avail.x, half_h),
                            );
                        });
                    }

                    if let Some(i) = new_sec_tab {
                        self.secondary_tab = Some(i);
                    }
                    if close_split {
                        self.set_split_mode(SplitMode::None);
                    }
                }
            });

        for (_, ev) in all_editor_events {
            self.handle_editor_event(ev);
        }
        for (tab_idx, va) in all_view_actions {
            match va {
                ViewAction::OpenFileCompare(l, r) => self.open_file_compare_paths(l, r),
                ViewAction::OpenFileInEditor(p) => self.open_path_auto(p),
                ViewAction::StartBigFileSearch {
                    query,
                    match_case,
                    use_regex,
                } => self.action_start_bigfile_search(tab_idx, query, match_case, use_regex),
                ViewAction::RefreshDirCompare {
                    left,
                    right,
                    options,
                } => self.action_start_dir_compare_bg(left, right, options, Some(tab_idx)),
                ViewAction::Notify(msg) => self.notify(msg),
            }
        }

        // 7. All Floating & Modal Dialogs + Unsaved Changes Confirmation Modal
        let dialog_cmds = render_all_dialogs(
            ctx,
            &mut self.dialogs,
            &mut self.config,
            &self.theme,
            &mut self.catalog,
            &mut self.plugins,
            &self.macro_rec,
        );
        for cmd in dialog_cmds {
            self.handle_dialog_command(cmd, ctx);
        }

        self.render_unsaved_confirm_modal(ctx);
        self.update_window_title(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.clean_mode {
            return;
        }
        if self.config.clear_recent_on_close {
            self.config.recent_files.clear();
        }
        self.config.saved_macros = self.macro_rec.saved_macros().to_vec();
        self.save_session();
        self.persist_config();
    }
}

impl NotepadApp {
    fn handle_panel_action(&mut self, action: PanelAction) {
        match action {
            PanelAction::OpenFile(p) => self.open_path_auto(p),
            PanelAction::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.active_pane_is_secondary = false;
                }
            }
            PanelAction::CloseTab(idx) => self.request_close_tab(idx),
            PanelAction::ChooseWorkspaceFolder => {
                let tr = self.i18n();
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title(tr.pick("选择工作区文件夹", "Select Workspace Folder"))
                    .pick_folder()
                {
                    self.config.workspace_folder = Some(dir);
                    self.config.show_folder_tree = true;
                    self.persist_config();
                }
            }
            PanelAction::JumpToMatch {
                path,
                tab_index,
                line,
                col,
                len,
            } => {
                if let Some(idx) = tab_index {
                    if idx < self.tabs.len() {
                        self.active_tab = idx;
                        self.active_pane_is_secondary = false;
                    }
                } else if let Some(p) = path {
                    self.open_path_auto(p);
                }
                if let Some(TabContent::Text(tx)) = self.tabs.get_mut(self.active_tab) {
                    let start = Position::new(line, col);
                    let end = Position::new(line, col + len);
                    tx.doc.selection = Selection {
                        anchor: start,
                        head: end,
                    };
                    tx.scroll_to_line = Some(line);
                }
            }
        }
    }

    fn handle_editor_event(&mut self, ev: EditorContextEvent) {
        let tr = self.i18n();
        match ev {
            EditorContextEvent::Copy => self.action_copy(),
            EditorContextEvent::Cut => self.action_cut(),
            EditorContextEvent::Paste => self.action_paste(),
            EditorContextEvent::FormatJson => self.action_format_json(false),
            EditorContextEvent::FormatXml => self.action_format_xml(false),
            EditorContextEvent::FormatJs => self.action_format_js(false),
            EditorContextEvent::ReadOnlyBlocked => {
                self.notify(tr.pick("当前文档为只读模式，无法编辑", "Document is read-only"));
            }
            EditorContextEvent::OpenUrl(url) => {
                let _ = open_in_os(&url);
                let msg = if tr.is_zh() {
                    format!("已打开链接: {url}")
                } else if tr.is_ru() {
                    format!("Открыта ссылка: {url}")
                } else {
                    format!("Opened URL: {url}")
                };
                self.notify(msg);
            }
            EditorContextEvent::Notify(msg) => self.notify(msg),
        }
    }

    fn restore_session(&mut self) {
        let dir = AppConfig::session_dir();
        let Ok(snap) = SessionSnapshot::load_from_dir(&dir) else {
            return;
        };
        for saved in snap.tabs {
            if let Some(ref backup) = saved.dirty_backup_file {
                if let Ok(content) = std::fs::read_to_string(backup) {
                    let mut doc = Document::from_text(&saved.title, &content, &saved.language_id);
                    doc.path = saved.path.clone();
                    doc.encoding = saved.encoding;
                    doc.line_ending = saved.line_ending;
                    doc.modified = true;
                    doc.set_cursor(Position::new(saved.cursor_line, saved.cursor_col), false);
                    self.tabs
                        .push(TabContent::Text(Box::new(TextTabState::new(doc, false))));
                    continue;
                }
            }
            if let Some(path) = saved.path {
                if path.exists() {
                    self.open_path_auto(path);
                    if let Some(TabContent::Text(tx)) = self.tabs.last_mut() {
                        tx.doc
                            .set_cursor(Position::new(saved.cursor_line, saved.cursor_col), false);
                    }
                }
            }
        }
        if !self.tabs.is_empty() {
            self.active_tab = snap.active_tab.min(self.tabs.len() - 1);
        }
    }

    fn save_session(&self) {
        if !self.config.restore_last_session {
            return;
        }
        let dir = AppConfig::session_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut saved_tabs = Vec::new();
        for (idx, tab) in self.tabs.iter().enumerate() {
            if let TabContent::Text(tx) = tab {
                let backup = if tx.doc.modified {
                    let p = dir.join(format!("draft_{idx}.swp"));
                    if std::fs::write(&p, tx.doc.text()).is_ok() {
                        Some(p)
                    } else {
                        None
                    }
                } else {
                    None
                };
                saved_tabs.push(ndd_config::SavedTabSession {
                    title: tx.doc.title.clone(),
                    path: tx.doc.path.clone(),
                    language_id: tx.doc.language_id.clone(),
                    encoding: tx.doc.encoding,
                    line_ending: tx.doc.line_ending,
                    cursor_line: tx.doc.selection.head.line,
                    cursor_col: tx.doc.selection.head.col,
                    dirty_backup_file: backup,
                });
            }
        }
        let snap = SessionSnapshot {
            active_tab: self.active_tab,
            tabs: saved_tabs,
        };
        let _ = snap.save_to_dir(&dir);
    }
}

pub fn open_in_os(target: &str) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(target).spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(target).spawn()?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .spawn()?;
    }
    Ok(())
}

fn egui_key_to_name(key: Key) -> Option<&'static str> {
    Some(match key {
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::ArrowUp => "UP",
        Key::ArrowDown => "DOWN",
        Key::ArrowLeft => "LEFT",
        Key::ArrowRight => "RIGHT",
        Key::Plus | Key::Equals => "=",
        Key::Minus => "-",
        Key::PageUp => "PAGEUP",
        Key::PageDown => "PAGEDOWN",
        _ => return None,
    })
}

/// Extract discrete font zoom steps (`+N` = zoom in, `-N` = zoom out) from `Ctrl/Cmd + MouseWheel`
/// and trackpad pinch (`Event::Zoom`) events.
///
/// Note: In egui 0.31+, `Ctrl/Cmd + MouseWheel` is routed away from `smooth_scroll_delta` into
/// `zoom_delta` / raw `Event::MouseWheel`, so reading `Event::MouseWheel` directly handles both
/// notched desktop mice (1 step per wheel tick) and smooth trackpads cleanly.
fn extract_ctrl_wheel_zoom_steps(ctx: &Context, smooth_accum: &mut f32) -> i32 {
    const SMOOTH_STEP_THRESHOLD: f32 = 18.0;
    let mut steps = 0i32;

    ctx.input(|i| {
        let global_ctrl = i.modifiers.ctrl || i.modifiers.command;
        for ev in &i.events {
            match ev {
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                } => {
                    let is_zoom = global_ctrl || modifiers.ctrl || modifiers.command;
                    if !is_zoom || delta.y.abs() <= f32::EPSILON {
                        continue;
                    }
                    let discrete = matches!(
                        unit,
                        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page
                    ) || delta.y.abs() >= 10.0;
                    if discrete {
                        steps += if delta.y > 0.0 { 1 } else { -1 };
                        *smooth_accum = 0.0;
                    } else {
                        *smooth_accum += delta.y;
                    }
                }
                egui::Event::Zoom(factor) if (*factor - 1.0).abs() > 1e-4 => {
                    *smooth_accum += factor.ln() * 90.0;
                }
                _ => {}
            }
        }
    });

    while *smooth_accum >= SMOOTH_STEP_THRESHOLD {
        *smooth_accum -= SMOOTH_STEP_THRESHOLD;
        steps += 1;
    }
    while *smooth_accum <= -SMOOTH_STEP_THRESHOLD {
        *smooth_accum += SMOOTH_STEP_THRESHOLD;
        steps -= 1;
    }
    steps
}

#[cfg(test)]
mod idle_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, CursorIcon, Event, Modifiers, MouseWheelUnit, RawInput, Rect, Sense};

    #[test]
    fn ctrl_wheel_and_pinch_zoom_steps() {
        let ctx = Context::default();
        let mut accum = 0.0f32;

        // 1. Ctrl + MouseWheel up (Line unit) -> +1 zoom step (even though smooth_scroll_delta.y == 0)
        let mut raw = RawInput {
            modifiers: Modifiers::CTRL,
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, 1.0),
                modifiers: Modifiers::CTRL,
            }],
            ..Default::default()
        };
        let mut got_step = 0;
        let mut smooth_y = -999.0;
        let _ = ctx.run(raw.clone(), |ctx| {
            smooth_y = ctx.input(|i| i.smooth_scroll_delta.y);
            got_step = extract_ctrl_wheel_zoom_steps(ctx, &mut accum);
        });
        assert_eq!(
            smooth_y, 0.0,
            "egui routes Ctrl+Wheel away from smooth_scroll_delta"
        );
        assert_eq!(got_step, 1);

        // 2. Ctrl + MouseWheel down -> -1 zoom step
        raw.events = vec![Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, -1.0),
            modifiers: Modifiers::CTRL,
        }];
        let _ = ctx.run(raw.clone(), |ctx| {
            got_step = extract_ctrl_wheel_zoom_steps(ctx, &mut accum);
        });
        assert_eq!(got_step, -1);

        // 3. Plain wheel without Ctrl -> 0 zoom steps
        raw.modifiers = Modifiers::NONE;
        raw.events = vec![Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, 2.0),
            modifiers: Modifiers::NONE,
        }];
        let _ = ctx.run(raw, |ctx| {
            got_step = extract_ctrl_wheel_zoom_steps(ctx, &mut accum);
        });
        assert_eq!(got_step, 0);

        // 4. Trackpad pinch Event::Zoom -> +1 step
        let pinch_raw = RawInput {
            events: vec![Event::Zoom(1.25)],
            ..Default::default()
        };
        let _ = ctx.run(pinch_raw, |ctx| {
            got_step = extract_ctrl_wheel_zoom_steps(ctx, &mut accum);
        });
        assert_eq!(got_step, 1);
    }

    #[test]
    fn bottom_panel_resize_edge_has_zero_cursor_flicker() {
        let ctx = Context::default();
        let theme = Theme::builtin(ThemeId::Default);
        apply_theme_visuals(&ctx, &theme);

        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let mut border_y = 0.0f32;

        // Warm up layout to learn exact bottom panel top border Y.
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                let resp = egui::TopBottomPanel::bottom("search_results_panel")
                    .resizable(true)
                    .default_height(190.0)
                    .min_height(100.0)
                    .show(ctx, |ui| {
                        ui.label("Search Results");
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .show_rows(ui, 19.0, 18_000, |ui, range| {
                                for r in range {
                                    ui.label(format!("Line {r}"));
                                }
                            });
                    });
                border_y = resp.response.rect.top();

                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::NONE
                            .fill(to_color32(theme.palette.bg))
                            .inner_margin(egui::Margin {
                                left: 0,
                                right: 0,
                                top: 0,
                                bottom: 4,
                            }),
                    )
                    .show(ctx, |ui| {
                        egui::ScrollArea::both()
                            .id_salt("test_editor_scroll")
                            .auto_shrink([false, false])
                            .show_viewport(ui, |ui, _| {
                                let (_r, resp) = ui.allocate_exact_size(
                                    vec2(2600.0, 3000.0),
                                    Sense::click_and_drag(),
                                );
                                if resp.hovered() {
                                    let cur = ui.ctx().output(|o| o.cursor_icon);
                                    if !matches!(
                                        cur,
                                        CursorIcon::ResizeVertical | CursorIcon::ResizeHorizontal
                                    ) {
                                        ui.ctx().set_cursor_icon(CursorIcon::Text);
                                    }
                                }
                            });
                    });
            });
        }

        // Hover motionless on every offset inside the panel resize handle and verify zero flicker.
        let mut sim_time = 1.0f64;
        for offset in [-3.0f32, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0] {
            let hover_pt = pos2(420.0, border_y + offset);
            let mut cursors = Vec::new();
            for _ in 0..10 {
                sim_time += 0.016;
                let raw = RawInput {
                    screen_rect: Some(screen),
                    time: Some(sim_time),
                    events: vec![Event::PointerMoved(hover_pt)],
                    ..Default::default()
                };
                let out = ctx.run(raw, |ctx| {
                    egui::TopBottomPanel::bottom("search_results_panel")
                        .resizable(true)
                        .default_height(190.0)
                        .min_height(100.0)
                        .show(ctx, |ui| {
                            ui.label("Search Results");
                            egui::ScrollArea::both()
                                .auto_shrink([false, false])
                                .show_rows(ui, 19.0, 18_000, |ui, range| {
                                    for r in range {
                                        ui.label(format!("Line {r}"));
                                    }
                                });
                        });
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(to_color32(theme.palette.bg))
                                .inner_margin(egui::Margin {
                                    left: 0,
                                    right: 0,
                                    top: 0,
                                    bottom: 4,
                                }),
                        )
                        .show(ctx, |ui| {
                            egui::ScrollArea::both()
                                .id_salt("test_editor_scroll")
                                .auto_shrink([false, false])
                                .show_viewport(ui, |ui, _| {
                                    let (_r, resp) = ui.allocate_exact_size(
                                        vec2(2600.0, 3000.0),
                                        Sense::click_and_drag(),
                                    );
                                    if resp.hovered() {
                                        let cur = ui.ctx().output(|o| o.cursor_icon);
                                        if !matches!(
                                            cur,
                                            CursorIcon::ResizeVertical
                                                | CursorIcon::ResizeHorizontal
                                        ) {
                                            ui.ctx().set_cursor_icon(CursorIcon::Text);
                                        }
                                    }
                                });
                        });
                });
                cursors.push(out.platform_output.cursor_icon);
            }
            for (f, &c) in cursors.iter().enumerate().skip(1) {
                assert_eq!(
                    c,
                    CursorIcon::ResizeVertical,
                    "flicker at offset={offset} frame={f}: cursors={cursors:?}"
                );
            }
        }
    }
}
