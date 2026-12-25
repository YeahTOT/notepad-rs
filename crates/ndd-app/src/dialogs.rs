//! All floating/modal dialogs matching Notepad-- 1:1:
//! 1. Find / Replace / Find-in-Files / Mark (4-tab floating window, Esc to close)
//! 2. Batch Find / Replace / Mark (multi-keyword pairs, import/export/swap)
//! 3. Go to Line / Offset (Ctrl+G)
//! 4. Column Block Editor (Alt+X: text or dec/hex/oct/bin number generator)
//! 5. Big File Open Mode selector
//! 6. Big Text & Universal Text Processor (preview encoding, safe convert/replace, 18+ transforms)
//! 7. MD5 / SHA Hash Calculator (6 algorithms, file or text)
//! 8. Base64 / URL Encoder & Decoder
//! 9. Batch Directory Encoding Converter
//! 10. Batch File Renamer (with dry-run preview)
//! 11. Theme & Style Configurator (all 18 themes + TOML import/export)
//! 12. User-Defined Language Editor
//! 13. Language File Extension Mapping Editor
//! 14. Shortcut Key Manager (45+ shortcuts with conflict check)
//! 15. Preferences / Options Dialog
//! 16. Plugin Manager + Scratch Lua Console
//! 17. Macro Multi-Run & Save Dialog
//! 18. About Dialog

use crate::tabs::open_mode_name;
use crate::updater::{DownloadOutcome, UpdateInfo, CURRENT_VERSION, RELEASES_PAGE_URL};
use crate::views::format_bytes;
use egui::{Context, Id, RichText, ScrollArea, Window};
use ndd_bigfile::{preview_file_head, OpenMode, OpenRecommendation, UniversalTextOp};
use ndd_config::{AppConfig, I18n, KeyCombo, ShortcutAction, ToolbarIconSize, UiLanguage};
use ndd_core::{
    CaseMode, ColumnInsertMode, ColumnNumberFormat, ColumnNumberSpec, LineEnding, MacroRecorder,
    SortMode, TextEncoding,
};
use ndd_plugin::PluginManager;
use ndd_search::{DirectorySearchOptions, SearchMode, SearchOptions};
use ndd_syntax::{LanguageCatalog, Theme, ThemeId, UserDefinedLanguage, UserLangMother};
use ndd_tools::{
    base64_decode, base64_encode, batch_convert_encoding, execute_batch_rename, hash_bytes,
    preview_batch_rename, url_decode, url_encode, BatchEncodeOptions, BatchEncodeReport,
    BatchRenameOptions, HashAlgorithm, RenamePreview,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FindTab {
    #[default]
    Find,
    Replace,
    FindInDir,
    Mark,
}

#[derive(Default)]
pub struct FindDialogState {
    pub open: bool,
    pub tab: FindTab,
    pub opts: SearchOptions,
    pub dir_opts: DirectorySearchOptions,
    pub dir_path_str: String,
    pub skip_dirs_str: String,
    pub file_types_str: String,
    pub filename_regex_str: String,
    pub max_mb_str: String,
    pub status_msg: String,
}

impl FindDialogState {
    pub fn new() -> Self {
        Self {
            skip_dirs_str: ".git;target;node_modules".into(),
            max_mb_str: "50".into(),
            ..Default::default()
        }
    }
}

#[derive(Default)]
pub struct BatchFindDialogState {
    pub open: bool,
    pub find_text: String,
    pub replace_text: String,
    pub match_case: bool,
    pub status_msg: String,
}

#[derive(Default)]
pub struct GotoDialogState {
    pub open: bool,
    pub input: String,
}

pub struct ColumnEditDialogState {
    pub open: bool,
    pub is_number_mode: bool,
    pub text_to_insert: String,
    pub initial_str: String,
    pub increment_str: String,
    pub repetitions_str: String,
    pub prefix: String,
    pub format: ColumnNumberFormat,
    pub uppercase: bool,
}

impl Default for ColumnEditDialogState {
    fn default() -> Self {
        Self {
            open: false,
            is_number_mode: false,
            text_to_insert: String::new(),
            initial_str: "1".into(),
            increment_str: "1".into(),
            repetitions_str: "1".into(),
            prefix: String::new(),
            format: ColumnNumberFormat::Decimal,
            uppercase: false,
        }
    }
}

pub struct BigFilePromptState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub recommendation: Option<OpenRecommendation>,
    pub selected_mode: OpenMode,
}

impl Default for BigFilePromptState {
    fn default() -> Self {
        Self {
            open: false,
            path: None,
            recommendation: None,
            selected_mode: OpenMode::BigTextIndexed,
        }
    }
}

pub struct BigProcessorDialogState {
    pub open: bool,
    pub active_tab: usize, // 0 = Big File Convert/Replace, 1 = Universal Text Processor
    pub src_path: String,
    pub dst_path: String,
    pub src_encoding: TextEncoding,
    pub dst_encoding: TextEncoding,
    pub target_eol: LineEnding,
    pub preview_text: String,
    pub find_pat: String,
    pub replace_str: String,
    pub use_regex: bool,
    pub match_case: bool,
    // Universal processor controls
    pub op_index: usize,
    pub op_arg1: String,
    pub apply_to_active_doc: bool,
    pub status_msg: String,
}

impl Default for BigProcessorDialogState {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: 0,
            src_path: String::new(),
            dst_path: String::new(),
            src_encoding: TextEncoding::Utf8,
            dst_encoding: TextEncoding::Utf8,
            target_eol: LineEnding::Lf,
            preview_text: String::new(),
            find_pat: String::new(),
            replace_str: String::new(),
            use_regex: false,
            match_case: true,
            op_index: 0,
            op_arg1: String::new(),
            apply_to_active_doc: true,
            status_msg: String::new(),
        }
    }
}

pub struct HashDialogState {
    pub open: bool,
    pub input_text: String,
    pub file_path: String,
    pub algo: HashAlgorithm,
    pub result_hex: String,
    pub status_msg: String,
}

impl Default for HashDialogState {
    fn default() -> Self {
        Self {
            open: false,
            input_text: String::new(),
            file_path: String::new(),
            algo: HashAlgorithm::Md5,
            result_hex: String::new(),
            status_msg: String::new(),
        }
    }
}

#[derive(Default)]
pub struct Base64UrlDialogState {
    pub open: bool,
    pub input: String,
    pub output: String,
    pub status_msg: String,
}

pub struct BatchEncodeDialogState {
    pub open: bool,
    pub root_dir: String,
    pub extensions: String,
    pub target_encoding: TextEncoding,
    pub recursive: bool,
    pub report: Option<BatchEncodeReport>,
    pub status_msg: String,
}

impl Default for BatchEncodeDialogState {
    fn default() -> Self {
        Self {
            open: false,
            root_dir: String::new(),
            extensions: "txt;cpp;h;rs;py".into(),
            target_encoding: TextEncoding::Utf8,
            recursive: true,
            report: None,
            status_msg: String::new(),
        }
    }
}

#[derive(Default)]
pub struct BatchRenameDialogState {
    pub open: bool,
    pub root_dir: String,
    pub add_prefix: String,
    pub del_prefix: String,
    pub add_suffix: String,
    pub del_suffix: String,
    pub lower_name: bool,
    pub upper_name: bool,
    pub modify_ext_to: String,
    pub filter_exts: String,
    pub recursive: bool,
    pub previews: Vec<RenamePreview>,
    pub status_msg: String,
}

#[derive(Default)]
pub struct UserLangDialogState {
    pub open: bool,
    pub name: String,
    pub mother: UserLangMother,
    pub extensions: String,
    pub keywords: String,
    pub line_comment: String,
    pub status_msg: String,
}

#[derive(Default)]
pub struct LangExtDialogState {
    pub open: bool,
    pub new_ext: String,
    pub selected_lang: String,
    pub status_msg: String,
}

#[derive(Default)]
pub struct ShortcutDialogState {
    pub open: bool,
    pub filter: String,
    pub editing_action: Option<ShortcutAction>,
    pub edit_combo_str: String,
    pub status_msg: String,
}

#[derive(Default)]
pub struct PluginDialogState {
    pub open: bool,
    pub scratch_lua: String,
    pub status_msg: String,
}

pub struct MacroDialogState {
    pub open: bool,
    pub repeat_times: usize,
    pub save_name: String,
    pub status_msg: String,
}

impl Default for MacroDialogState {
    fn default() -> Self {
        Self {
            open: false,
            repeat_times: 5,
            save_name: String::new(),
            status_msg: String::new(),
        }
    }
}

#[derive(Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    Available,
    Downloading {
        current: Arc<AtomicU64>,
        total: Arc<AtomicU64>,
        cancel: Arc<AtomicBool>,
    },
    Downloaded(DownloadOutcome),
    Error(String),
}

#[derive(Default)]
pub struct UpdateDialogState {
    pub open: bool,
    pub phase: UpdatePhase,
    pub available: Option<UpdateInfo>,
}

/// Container holding all dialog states in `NotepadApp`.
pub struct AllDialogs {
    pub find: FindDialogState,
    pub batch_find: BatchFindDialogState,
    pub goto: GotoDialogState,
    pub column_edit: ColumnEditDialogState,
    pub big_prompt: BigFilePromptState,
    pub big_processor: BigProcessorDialogState,
    pub hash: HashDialogState,
    pub base64_url: Base64UrlDialogState,
    pub batch_encode: BatchEncodeDialogState,
    pub batch_rename: BatchRenameDialogState,
    pub theme_open: bool,
    pub theme_status: String,
    pub user_lang: UserLangDialogState,
    pub lang_ext: LangExtDialogState,
    pub shortcuts: ShortcutDialogState,
    pub options_open: bool,
    pub plugins: PluginDialogState,
    pub macro_dlg: MacroDialogState,
    pub update: UpdateDialogState,
    pub about_open: bool,
}

impl Default for AllDialogs {
    fn default() -> Self {
        Self {
            find: FindDialogState::new(),
            batch_find: BatchFindDialogState::default(),
            goto: GotoDialogState::default(),
            column_edit: ColumnEditDialogState::default(),
            big_prompt: BigFilePromptState::default(),
            big_processor: BigProcessorDialogState::default(),
            hash: HashDialogState::default(),
            base64_url: Base64UrlDialogState::default(),
            batch_encode: BatchEncodeDialogState::default(),
            batch_rename: BatchRenameDialogState::default(),
            theme_open: false,
            theme_status: String::new(),
            user_lang: UserLangDialogState::default(),
            lang_ext: LangExtDialogState::default(),
            shortcuts: ShortcutDialogState::default(),
            options_open: false,
            plugins: PluginDialogState {
                open: false,
                scratch_lua: "-- Lua 脚本控制台（支持完整 ndd 宿主 API）\nlocal txt = ndd.get_text()\nndd.notify('行数 / Lines: ' .. tostring(ndd.line_count()))\n".into(),
                status_msg: String::new(),
            },
            macro_dlg: MacroDialogState::default(),
            update: UpdateDialogState::default(),
            about_open: false,
        }
    }
}

impl AllDialogs {
    /// True if any text-entry dialog is open (helps avoid hijacking typing from editor).
    pub fn any_open(&self) -> bool {
        self.find.open
            || self.batch_find.open
            || self.goto.open
            || self.column_edit.open
            || self.big_prompt.open
            || self.big_processor.open
            || self.hash.open
            || self.base64_url.open
            || self.batch_encode.open
            || self.batch_rename.open
            || self.theme_open
            || self.user_lang.open
            || self.lang_ext.open
            || self.shortcuts.open
            || self.options_open
            || self.plugins.open
            || self.macro_dlg.open
            || self.update.open
            || self.about_open
    }

    /// Close floating dialogs on Escape (Notepad-- v1.23 improvement!).
    pub fn close_on_escape(&mut self) {
        self.find.open = false;
        self.batch_find.open = false;
        self.goto.open = false;
        self.column_edit.open = false;
        self.big_prompt.open = false;
        self.hash.open = false;
        self.base64_url.open = false;
        self.update.open = false;
        self.about_open = false;
    }
}

/// Commands emitted from dialogs back to `NotepadApp`.
pub enum DialogCommand {
    FindNext,
    FindPrev,
    FindCount,
    FindAllCurrent,
    FindAllOpen,
    CopyRegexMatches,
    ReplaceOne,
    ReplaceAllCurrent,
    ReplaceAllOpen,
    FindInDir,
    ReplaceInDir,
    MarkAll {
        with_bookmark: bool,
    },
    ClearMark,
    ClearAllMarks,
    BatchFind,
    BatchReplace,
    BatchMark,
    BatchClearMark,
    GotoLineOrOffset(String),
    ApplyColumnEdit(ColumnInsertMode),
    OpenWithChosenMode(PathBuf, OpenMode),
    ApplyUniversalOpToActiveDoc(UniversalTextOp),
    RunBigFileConvert {
        src: PathBuf,
        dst: PathBuf,
        src_encoding: TextEncoding,
        dst_encoding: TextEncoding,
        target_eol: LineEnding,
        find_pattern: Option<String>,
        replace_with: String,
        use_regex: bool,
        match_case: bool,
    },
    RunBigFileUniversal {
        src: PathBuf,
        dst: PathBuf,
        src_encoding: TextEncoding,
        dst_encoding: TextEncoding,
        op: UniversalTextOp,
    },
    RunFileHash {
        path: PathBuf,
        algo: HashAlgorithm,
    },
    CopyToClipboard(String),
    ThemeChanged(ThemeId),
    CustomThemeImported(Theme),
    RunPluginAction {
        plugin_id: String,
        action_id: String,
    },
    RunScratchLua(String),
    ReloadPlugins,
    PlayMacroTimes {
        saved_name: Option<String>,
        count: usize,
    },
    SaveMacro(String),
    DeleteMacro(String),
    ConfigChanged,
    CheckForUpdatesNow,
    DownloadAvailableUpdate,
    LaunchDownloadedUpdate(PathBuf),
    OpenDownloadFolder(PathBuf),
    OpenExternalUrl(String),
    SkipUpdateVersion(String),
}

#[allow(clippy::too_many_arguments)]
pub fn render_all_dialogs(
    ctx: &Context,
    dialogs: &mut AllDialogs,
    config: &mut AppConfig,
    active_theme: &Theme,
    catalog: &mut LanguageCatalog,
    plugins: &mut PluginManager,
    macro_rec: &MacroRecorder,
) -> Vec<DialogCommand> {
    let mut cmds = Vec::new();

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        dialogs.close_on_escape();
    }

    let tr = I18n::new(config.ui_language);

    render_find_dialog(ctx, &mut dialogs.find, config, tr, &mut cmds);
    render_batch_find_dialog(ctx, &mut dialogs.batch_find, tr, &mut cmds);
    render_goto_dialog(ctx, &mut dialogs.goto, tr, &mut cmds);
    render_column_edit_dialog(ctx, &mut dialogs.column_edit, tr, &mut cmds);
    render_big_file_prompt(ctx, &mut dialogs.big_prompt, tr, &mut cmds);
    render_big_processor_dialog(ctx, &mut dialogs.big_processor, tr, &mut cmds);
    render_hash_dialog(ctx, &mut dialogs.hash, tr, &mut cmds);
    render_base64_url_dialog(ctx, &mut dialogs.base64_url, tr, &mut cmds);
    render_batch_encode_dialog(ctx, &mut dialogs.batch_encode, tr);
    render_batch_rename_dialog(ctx, &mut dialogs.batch_rename, tr);
    render_theme_dialog(
        ctx,
        &mut dialogs.theme_open,
        &mut dialogs.theme_status,
        config,
        active_theme,
        tr,
        &mut cmds,
    );
    render_user_lang_dialog(ctx, &mut dialogs.user_lang, config, catalog, tr, &mut cmds);
    render_lang_ext_dialog(ctx, &mut dialogs.lang_ext, config, catalog, tr, &mut cmds);
    render_shortcut_dialog(ctx, &mut dialogs.shortcuts, config, tr, &mut cmds);
    render_options_dialog(
        ctx,
        &mut dialogs.options_open,
        config,
        catalog,
        tr,
        &mut cmds,
    );
    render_plugin_dialog(ctx, &mut dialogs.plugins, plugins, tr, &mut cmds);
    render_macro_dialog(ctx, &mut dialogs.macro_dlg, macro_rec, tr, &mut cmds);
    render_update_dialog(ctx, &mut dialogs.update, config, tr, &mut cmds);
    render_about_dialog(ctx, &mut dialogs.about_open, tr);

    cmds
}

fn render_find_dialog(
    ctx: &Context,
    st: &mut FindDialogState,
    config: &AppConfig,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick(
        "查找 / 替换 / 目录查找 / 标记",
        "Find / Replace / Find in Files / Mark",
    ))
    .id(Id::new("dlg_find"))
    .open(&mut open)
    .default_width(560.0)
    .resizable(true)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut st.tab, FindTab::Find, tr.pick("查找", "Find"));
            ui.selectable_value(&mut st.tab, FindTab::Replace, tr.pick("替换", "Replace"));
            ui.selectable_value(
                &mut st.tab,
                FindTab::FindInDir,
                tr.pick("在文件中查找", "Find in Files"),
            );
            ui.selectable_value(&mut st.tab, FindTab::Mark, tr.pick("标记", "Mark"));
        });
        ui.separator();

        // Shared Find What input + history dropdown
        ui.horizontal(|ui| {
            ui.label(tr.pick("查找内容:", "Find what:    "));
            let r = ui.add(
                egui::TextEdit::singleline(&mut st.opts.query)
                    .desired_width(340.0)
                    .hint_text(tr.pick(
                        "输入查找关键字或正则表达式...",
                        "Search keyword or regex...",
                    )),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                match st.tab {
                    FindTab::Find | FindTab::Replace => cmds.push(DialogCommand::FindNext),
                    FindTab::FindInDir => cmds.push(DialogCommand::FindInDir),
                    FindTab::Mark => cmds.push(DialogCommand::MarkAll {
                        with_bookmark: false,
                    }),
                }
            }
            if !config.find_history.is_empty() {
                egui::ComboBox::from_id_salt("find_hist_cb")
                    .selected_text(tr.pick("历史", "Hist"))
                    .width(64.0)
                    .show_ui(ui, |ui| {
                        for item in &config.find_history {
                            if ui.selectable_label(false, item).clicked() {
                                st.opts.query = item.clone();
                            }
                        }
                    });
            }
        });

        if matches!(st.tab, FindTab::Replace | FindTab::FindInDir) {
            ui.horizontal(|ui| {
                ui.label(tr.pick("替换为:  ", "Replace with:"));
                ui.add(
                    egui::TextEdit::singleline(&mut st.opts.replace)
                        .desired_width(340.0)
                        .hint_text(tr.pick(
                            "输入替换文本（正则模式下支持 $1, $2）...",
                            "Replacement text (supports $1, $2 in Regex)...",
                        )),
                );
                if !config.replace_history.is_empty() {
                    egui::ComboBox::from_id_salt("repl_hist_cb")
                        .selected_text(tr.pick("历史", "Hist"))
                        .width(64.0)
                        .show_ui(ui, |ui| {
                            for item in &config.replace_history {
                                if ui.selectable_label(false, item).clicked() {
                                    st.opts.replace = item.clone();
                                }
                            }
                        });
                }
            });
        }

        if st.tab == FindTab::FindInDir {
            ui.horizontal(|ui| {
                ui.label(tr.pick("目标目录:", "Directory:     "));
                ui.add(
                    egui::TextEdit::singleline(&mut st.dir_path_str)
                        .desired_width(310.0)
                        .hint_text(tr.pick("输入或选择要查找的目录路径", "/path/to/search")),
                );
                if ui.button(tr.pick("浏览...", "Browse...")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择查找目录", "Select Search Directory"))
                        .pick_folder()
                    {
                        st.dir_path_str = dir.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("文件类型:", "File Types:    "));
                ui.add(
                    egui::TextEdit::singleline(&mut st.file_types_str)
                        .desired_width(160.0)
                        .hint_text("*.rs;*.cpp;*.txt"),
                );
                ui.label(tr.pick("跳过目录:", "Skip Dirs:"));
                ui.add(egui::TextEdit::singleline(&mut st.skip_dirs_str).desired_width(145.0));
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("文件名正则:", "Name Regex:"));
                ui.add(
                    egui::TextEdit::singleline(&mut st.filename_regex_str)
                        .desired_width(160.0)
                        .hint_text(tr.pick("可选正则表达式", "optional regex")),
                );
                ui.label(tr.pick("最大 MB:", "Max MB:"));
                ui.add(egui::TextEdit::singleline(&mut st.max_mb_str).desired_width(50.0));
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut st.dir_opts.skip_child_dirs,
                    tr.pick("不搜索子目录", "Skip child dirs"),
                );
                ui.checkbox(
                    &mut st.dir_opts.skip_hidden,
                    tr.pick("跳过隐藏文件", "Skip hidden"),
                );
                ui.checkbox(
                    &mut st.dir_opts.skip_binary,
                    tr.pick("跳过二进制文件", "Skip binary"),
                );
            });
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut st.opts.match_case, tr.pick("区分大小写", "Match case"));
            ui.checkbox(
                &mut st.opts.match_whole_word,
                tr.pick("全字匹配", "Whole word"),
            );
            if matches!(st.tab, FindTab::Find | FindTab::Replace) {
                ui.checkbox(&mut st.opts.wrap_around, tr.pick("循环查找", "Wrap around"));
                ui.checkbox(&mut st.opts.backward, tr.pick("反向查找", "Backward"));
                ui.checkbox(
                    &mut st.opts.in_selection,
                    tr.pick("仅在选区内", "In Selection"),
                );
            }
            if matches!(st.tab, FindTab::Replace | FindTab::FindInDir) {
                ui.checkbox(
                    &mut st.opts.preserve_case,
                    tr.pick("保留大小写", "Preserve Case"),
                );
            }
        });

        ui.horizontal(|ui| {
            ui.label(tr.pick("查找模式:", "Mode:"));
            ui.radio_value(
                &mut st.opts.mode,
                SearchMode::Normal,
                tr.pick("普通", "Normal"),
            );
            ui.radio_value(
                &mut st.opts.mode,
                SearchMode::Extended,
                tr.pick(
                    r"扩展 (\n, \r, \t, \0, \x)",
                    r"Extended (\n, \r, \t, \0, \x)",
                ),
            );
            ui.radio_value(
                &mut st.opts.mode,
                SearchMode::Regex,
                tr.pick("正则表达式", "Regex"),
            );
        });

        ui.separator();
        ui.horizontal_wrapped(|ui| match st.tab {
            FindTab::Find => {
                if ui
                    .button(tr.pick("查找下一个 (F3)", "Find Next (F3)"))
                    .clicked()
                {
                    cmds.push(DialogCommand::FindNext);
                }
                if ui
                    .button(tr.pick("查找上一个 (F4)", "Find Prev (F4)"))
                    .clicked()
                {
                    cmds.push(DialogCommand::FindPrev);
                }
                if ui.button(tr.pick("计数", "Count")).clicked() {
                    cmds.push(DialogCommand::FindCount);
                }
                if ui
                    .button(tr.pick("在当前文档查找全部", "Find All in Current"))
                    .clicked()
                {
                    cmds.push(DialogCommand::FindAllCurrent);
                }
                if ui
                    .button(tr.pick("在所有打开文档查找全部", "Find All in Open Docs"))
                    .clicked()
                {
                    cmds.push(DialogCommand::FindAllOpen);
                }
                if ui
                    .button(tr.pick("复制正则匹配结果", "Copy Regex Matches"))
                    .clicked()
                {
                    cmds.push(DialogCommand::CopyRegexMatches);
                }
            }
            FindTab::Replace => {
                if ui.button(tr.pick("查找下一个", "Find Next")).clicked() {
                    cmds.push(DialogCommand::FindNext);
                }
                if ui.button(tr.pick("替换", "Replace")).clicked() {
                    cmds.push(DialogCommand::ReplaceOne);
                }
                if ui.button(tr.pick("全部替换", "Replace All")).clicked() {
                    cmds.push(DialogCommand::ReplaceAllCurrent);
                }
                if ui
                    .button(tr.pick("在所有打开文档全部替换", "Replace All in Open Docs"))
                    .clicked()
                {
                    cmds.push(DialogCommand::ReplaceAllOpen);
                }
            }
            FindTab::FindInDir => {
                if ui
                    .button(tr.pick("在目录中查找全部", "Find All in Directory"))
                    .clicked()
                {
                    cmds.push(DialogCommand::FindInDir);
                }
                if ui
                    .button(tr.pick("在文件中全部替换", "Replace in Files"))
                    .clicked()
                {
                    cmds.push(DialogCommand::ReplaceInDir);
                }
            }
            FindTab::Mark => {
                if ui.button(tr.pick("全部标记", "Mark All")).clicked() {
                    cmds.push(DialogCommand::MarkAll {
                        with_bookmark: false,
                    });
                }
                if ui
                    .button(tr.pick("标记并加书签", "Mark & Bookmark"))
                    .clicked()
                {
                    cmds.push(DialogCommand::MarkAll {
                        with_bookmark: true,
                    });
                }
                if ui.button(tr.pick("清除当前标记", "Clear Mark")).clicked() {
                    cmds.push(DialogCommand::ClearMark);
                }
                if ui
                    .button(tr.pick("清除全部标记", "Clear All Marks"))
                    .clicked()
                {
                    cmds.push(DialogCommand::ClearAllMarks);
                }
            }
        });

        if !st.status_msg.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&st.status_msg).strong());
        }
    });
    st.open = open;
}

fn render_batch_find_dialog(
    ctx: &Context,
    st: &mut BatchFindDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("批量查找与替换", "Batch Find & Replace"))
        .id(Id::new("dlg_batch_find"))
        .open(&mut open)
        .default_width(540.0)
        .show(ctx, |ui| {
            ui.label(tr.pick(
                "输入多个查找关键字（以空格或换行分隔）:",
                "Enter multiple find keywords (separated by whitespace or newline):",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut st.find_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5),
            );
            ui.label(tr.pick(
                "输入对应的替换关键字:",
                "Enter corresponding replace keywords:",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut st.replace_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5),
            );
            ui.checkbox(&mut st.match_case, tr.pick("区分大小写", "Match case"));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr.pick("查找", "Find")).clicked() {
                    cmds.push(DialogCommand::BatchFind);
                }
                if ui.button(tr.pick("替换", "Replace")).clicked() {
                    cmds.push(DialogCommand::BatchReplace);
                }
                if ui.button(tr.pick("标记", "Mark")).clicked() {
                    cmds.push(DialogCommand::BatchMark);
                }
                if ui.button(tr.pick("清除标记", "Clear Mark")).clicked() {
                    cmds.push(DialogCommand::BatchClearMark);
                }
                if ui.button(tr.pick("互换", "Swap")).clicked() {
                    std::mem::swap(&mut st.find_text, &mut st.replace_text);
                }
                if ui.button(tr.pick("导入...", "Import...")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(tr.pick("导入批量关键字文件", "Import Batch Keywords"))
                        .pick_file()
                    {
                        if let Ok(content) = std::fs::read_to_string(path) {
                            let (f, r) = ndd_search::import_batch_pairs(&content);
                            st.find_text = f.join("\n");
                            st.replace_text = r.join("\n");
                            st.status_msg = if tr.is_zh() {
                                format!("已导入 {} 组关键字", f.len())
                            } else {
                                format!("Imported {} pairs", f.len())
                            };
                        }
                    }
                }
                if ui.button(tr.pick("导出...", "Export...")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(tr.pick("导出批量关键字文件", "Export Batch Keywords"))
                        .set_file_name("batch_pairs.txt")
                        .save_file()
                    {
                        let finds = ndd_search::batch::parse_keywords(&st.find_text);
                        let repls = ndd_search::batch::parse_keywords(&st.replace_text);
                        let data = ndd_search::export_batch_pairs(&finds, &repls);
                        if std::fs::write(path, data).is_ok() {
                            st.status_msg = tr
                                .pick("已导出关键字对", "Exported keyword pairs")
                                .to_owned();
                        }
                    }
                }
            });
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_goto_dialog(
    ctx: &Context,
    st: &mut GotoDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    let mut submit = false;
    let mut close_req = false;
    Window::new(tr.pick(
        "跳转到行号 / 十六进制地址 (Ctrl+G)",
        "Go to Line / Hex Address (Ctrl+G)",
    ))
    .id(Id::new("dlg_goto"))
    .open(&mut open)
    .default_width(340.0)
    .resizable(false)
    .show(ctx, |ui| {
        ui.label(tr.pick(
            "输入行号（从 1 开始），或在十六进制/大文件模式下输入 0x 地址:",
            "Enter 1-based line number (or 0xAddress in Hex/BigFile mode):",
        ));
        let r = ui.add(
            egui::TextEdit::singleline(&mut st.input)
                .desired_width(f32::INFINITY)
                .hint_text(tr.pick("例如: 120 或 0x400", "e.g. 120 or 0x400")),
        );
        r.request_focus();
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit = true;
        }
        ui.horizontal(|ui| {
            if ui.button(tr.pick("跳转", "Go")).clicked() {
                submit = true;
            }
            if ui.button(tr.pick("取消", "Cancel")).clicked() {
                close_req = true;
            }
        });
    });
    if submit {
        cmds.push(DialogCommand::GotoLineOrOffset(st.input.clone()));
        close_req = true;
    }
    st.open = open && !close_req;
}

fn render_column_edit_dialog(
    ctx: &Context,
    st: &mut ColumnEditDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    let mut close_req = false;
    Window::new(tr.pick("列块编辑器 (Alt+X)", "Column Block Editor (Alt+X)"))
        .id(Id::new("dlg_column_edit"))
        .open(&mut open)
        .default_width(380.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(
                    &mut st.is_number_mode,
                    false,
                    tr.pick("插入文本", "Insert Text"),
                );
                ui.radio_value(
                    &mut st.is_number_mode,
                    true,
                    tr.pick("插入数字序列", "Insert Numbers"),
                );
            });
            ui.separator();

            if !st.is_number_mode {
                ui.label(tr.pick(
                    "在当前列（选中行或以下所有行）插入的文本:",
                    "Text to insert at column across selected/remaining lines:",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut st.text_to_insert).desired_width(f32::INFINITY),
                );
            } else {
                egui::Grid::new("col_num_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label(tr.pick("初始值:", "Initial value:"));
                        ui.text_edit_singleline(&mut st.initial_str);
                        ui.end_row();
                        ui.label(tr.pick("增量:", "Increment:"));
                        ui.text_edit_singleline(&mut st.increment_str);
                        ui.end_row();
                        ui.label(tr.pick("重复次数:", "Repetitions:"));
                        ui.text_edit_singleline(&mut st.repetitions_str);
                        ui.end_row();
                        ui.label(tr.pick("前缀字符串:", "Prefix string:"));
                        ui.text_edit_singleline(&mut st.prefix);
                        ui.end_row();
                    });
                ui.horizontal(|ui| {
                    ui.label(tr.pick("格式:", "Format:"));
                    ui.radio_value(
                        &mut st.format,
                        ColumnNumberFormat::Decimal,
                        tr.pick("十进制", "Dec"),
                    );
                    ui.radio_value(
                        &mut st.format,
                        ColumnNumberFormat::Hex,
                        tr.pick("十六进制", "Hex"),
                    );
                    ui.radio_value(
                        &mut st.format,
                        ColumnNumberFormat::Octal,
                        tr.pick("八进制", "Oct"),
                    );
                    ui.radio_value(
                        &mut st.format,
                        ColumnNumberFormat::Binary,
                        tr.pick("二进制", "Bin"),
                    );
                });
                if st.format == ColumnNumberFormat::Hex {
                    ui.checkbox(
                        &mut st.uppercase,
                        tr.pick("十六进制大写 (A-F)", "Uppercase Hex (A-F)"),
                    );
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr.pick("应用", "Apply")).clicked() {
                    let mode = if !st.is_number_mode {
                        ColumnInsertMode::Text(st.text_to_insert.clone())
                    } else {
                        ColumnInsertMode::Number(ColumnNumberSpec {
                            initial: st.initial_str.trim().parse().unwrap_or(1),
                            increment: st.increment_str.trim().parse().unwrap_or(1),
                            repetitions: st.repetitions_str.trim().parse().unwrap_or(1).max(1),
                            prefix: st.prefix.clone(),
                            format: st.format,
                            uppercase: st.uppercase,
                        })
                    };
                    cmds.push(DialogCommand::ApplyColumnEdit(mode));
                    close_req = true;
                }
                if ui.button(tr.pick("关闭", "Close")).clicked() {
                    close_req = true;
                }
            });
        });
    st.open = open && !close_req;
}

fn render_big_file_prompt(
    ctx: &Context,
    st: &mut BigFilePromptState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    let mut close_req = false;
    Window::new(tr.pick("选择文件打开方式", "Select File Open Mode"))
        .id(Id::new("dlg_big_prompt"))
        .open(&mut open)
        .default_width(460.0)
        .show(ctx, |ui| {
            if let Some(ref path) = st.path {
                ui.label(RichText::new(path.display().to_string()).strong());
            }
            if let Some(ref rec) = st.recommendation {
                let info = if tr.is_zh() {
                    format!(
                        "大小: {}  |  检测到编码: {}  |  推荐模式: {}",
                        crate::views::format_bytes(rec.file_size),
                        rec.detected_encoding.display_name(),
                        open_mode_name(rec.recommended, tr)
                    )
                } else {
                    format!(
                        "Size: {}  |  Detected Encoding: {}  |  Recommended: {}",
                        crate::views::format_bytes(rec.file_size),
                        rec.detected_encoding.display_name(),
                        open_mode_name(rec.recommended, tr)
                    )
                };
                ui.label(info);
                if rec.has_huge_line {
                    ui.label(
                        RichText::new(tr.pick(
                            "检测到超长单行（超过 64 KB 无换行符）。",
                            "Detected huge single line (>64 KB without newline).",
                        ))
                        .italics(),
                    );
                }
            }
            ui.separator();
            for mode in [
                OpenMode::Normal,
                OpenMode::BigTextIndexed,
                OpenMode::SuperBigStreaming,
                OpenMode::HugeLineChunked,
                OpenMode::Hex,
            ] {
                ui.radio_value(&mut st.selected_mode, mode, open_mode_name(mode, tr));
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(tr.pick("打开", "Open")).clicked() {
                    if let Some(path) = st.path.clone() {
                        cmds.push(DialogCommand::OpenWithChosenMode(path, st.selected_mode));
                    }
                    close_req = true;
                }
                if ui.button(tr.pick("取消", "Cancel")).clicked() {
                    close_req = true;
                }
            });
        });
    st.open = open && !close_req;
}

fn render_big_processor_dialog(
    ctx: &Context,
    st: &mut BigProcessorDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick(
        "大文本与万能文本处理器",
        "Big Text & Universal Text Processor",
    ))
    .id(Id::new("dlg_big_processor"))
    .open(&mut open)
    .default_width(680.0)
    .resizable(true)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut st.active_tab,
                0,
                tr.pick("大文件编码转换与替换", "Big File Encoding & Replace"),
            );
            ui.selectable_value(
                &mut st.active_tab,
                1,
                tr.pick("万能文本处理器", "Universal Text Processor"),
            );
        });
        ui.separator();

        if st.active_tab == 0 {
            ui.horizontal(|ui| {
                ui.label(tr.pick("源文件:", "Source File:"));
                ui.add(egui::TextEdit::singleline(&mut st.src_path).desired_width(400.0));
                if ui.button(tr.pick("选择...", "Select...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择源文件", "Select Source File"))
                        .pick_file()
                    {
                        st.src_path = p.display().to_string();
                        if let Ok(rec) = ndd_bigfile::recommend_open_mode(&p, 100) {
                            st.src_encoding = rec.detected_encoding;
                        }
                        if let Ok(prev) = preview_file_head(&p, st.src_encoding, 4096) {
                            st.preview_text = prev;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("输出文件:", "Output File:"));
                ui.add(egui::TextEdit::singleline(&mut st.dst_path).desired_width(400.0));
                if ui.button(tr.pick("另存为...", "Save As...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择输出文件", "Select Output File"))
                        .save_file()
                    {
                        st.dst_path = p.display().to_string();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr.pick("源编码:", "Source Encoding:"));
                egui::ComboBox::from_id_salt("bp_src_enc")
                    .selected_text(st.src_encoding.display_name())
                    .show_ui(ui, |ui| {
                        for &enc in TextEncoding::ALL {
                            if ui
                                .selectable_label(st.src_encoding == enc, enc.display_name())
                                .clicked()
                            {
                                st.src_encoding = enc;
                                if !st.src_path.is_empty() {
                                    if let Ok(prev) =
                                        preview_file_head(&st.src_path, st.src_encoding, 4096)
                                    {
                                        st.preview_text = prev;
                                    }
                                }
                            }
                        }
                    });
                ui.label(tr.pick("目标编码:", "Target Encoding:"));
                egui::ComboBox::from_id_salt("bp_dst_enc")
                    .selected_text(st.dst_encoding.display_name())
                    .show_ui(ui, |ui| {
                        for &enc in TextEncoding::ALL {
                            ui.selectable_value(&mut st.dst_encoding, enc, enc.display_name());
                        }
                    });
                ui.label(tr.pick("换行符:", "EOL:"));
                egui::ComboBox::from_id_salt("bp_eol")
                    .selected_text(st.target_eol.short_name())
                    .show_ui(ui, |ui| {
                        for eol in [LineEnding::Lf, LineEnding::Crlf, LineEnding::Cr] {
                            ui.selectable_value(&mut st.target_eol, eol, tr.eol_name(eol));
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label(tr.pick("查找 (可选):", "Find (optional):"));
                ui.add(egui::TextEdit::singleline(&mut st.find_pat).desired_width(160.0));
                ui.label(tr.pick("替换为:", "Replace:"));
                ui.add(egui::TextEdit::singleline(&mut st.replace_str).desired_width(160.0));
                ui.checkbox(&mut st.use_regex, tr.pick("正则", "Regex"));
                ui.checkbox(&mut st.match_case, tr.pick("区分大小写", "Case"));
            });

            ui.label(tr.pick(
                "编码校验预览（前 4 KiB）:",
                "Encoding Verification Preview (first 4 KiB):",
            ));
            ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut st.preview_text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .interactive(false),
                );
            });

            if ui
                .button(tr.pick("开始流式转换 / 替换", "Run Streaming Convert & Replace"))
                .clicked()
            {
                if st.src_path.is_empty() || st.dst_path.is_empty() {
                    st.status_msg = tr
                        .pick(
                            "请同时选择源文件和输出文件路径。",
                            "Please select both source and output file paths.",
                        )
                        .to_owned();
                } else {
                    cmds.push(DialogCommand::RunBigFileConvert {
                        src: PathBuf::from(&st.src_path),
                        dst: PathBuf::from(&st.dst_path),
                        src_encoding: st.src_encoding,
                        dst_encoding: st.dst_encoding,
                        target_eol: st.target_eol,
                        find_pattern: if st.find_pat.is_empty() {
                            None
                        } else {
                            Some(st.find_pat.clone())
                        },
                        replace_with: st.replace_str.clone(),
                        use_regex: st.use_regex,
                        match_case: st.match_case,
                    });
                    st.status_msg = tr
                        .loc(
                            "已在后台启动流式转换任务...",
                            "Started background streaming conversion...",
                            "Запущена фоновая потоковая конвертация...",
                        )
                        .to_owned();
                }
            }
        } else {
            // Universal Text Processor tab
            let op_labels = if tr.is_zh() {
                [
                    "移除行首空白",
                    "移除行尾空白",
                    "移除行首与行尾空白",
                    "移除空行",
                    "移除空白行",
                    "移除重复行",
                    "按行升序排列",
                    "按行降序排列",
                    "反转行顺序",
                    "添加行前缀",
                    "添加行后缀",
                    "添加行号",
                    "保留匹配行",
                    "删除匹配行",
                    "移除全部数字",
                    "移除非 ASCII 字符",
                    "转换为全部大写",
                    "转换为全部小写",
                    "提取正则匹配结果",
                ]
            } else {
                [
                    "Trim Leading Whitespace",
                    "Trim Trailing Whitespace",
                    "Trim Both Leading & Trailing",
                    "Remove Empty Lines",
                    "Remove Blank Lines",
                    "Remove Duplicate Lines",
                    "Sort Lines Ascending",
                    "Sort Lines Descending",
                    "Reverse Line Order",
                    "Add Line Prefix",
                    "Add Line Suffix",
                    "Add Line Numbers",
                    "Keep Lines Matching Pattern",
                    "Delete Lines Matching Pattern",
                    "Strip All Digits",
                    "Strip Non-ASCII Characters",
                    "Convert to UPPERCASE",
                    "Convert to lowercase",
                    "Extract Regex Matches",
                ]
            };
            ui.horizontal(|ui| {
                ui.label(tr.pick("处理操作:", "Operation:"));
                egui::ComboBox::from_id_salt("univ_op_cb")
                    .selected_text(op_labels[st.op_index])
                    .width(280.0)
                    .show_ui(ui, |ui| {
                        for (i, label) in op_labels.iter().enumerate() {
                            ui.selectable_value(&mut st.op_index, i, *label);
                        }
                    });
            });

            if matches!(st.op_index, 9 | 10 | 11 | 12 | 13 | 18) {
                ui.horizontal(|ui| {
                    let lbl = match st.op_index {
                        9 => tr.pick("前缀:", "Prefix:"),
                        10 => tr.pick("后缀:", "Suffix:"),
                        11 => tr.pick("分隔符:", "Separator:"),
                        _ => tr.pick("匹配模式:", "Pattern:"),
                    };
                    ui.label(lbl);
                    ui.add(egui::TextEdit::singleline(&mut st.op_arg1).desired_width(240.0));
                    if matches!(st.op_index, 12 | 13) {
                        ui.checkbox(&mut st.use_regex, tr.pick("正则", "Regex"));
                        ui.checkbox(&mut st.match_case, tr.pick("区分大小写", "Case"));
                    }
                });
            }

            ui.checkbox(
                &mut st.apply_to_active_doc,
                tr.pick(
                    "直接应用到当前活动文档（否则按源文件 → 输出文件流式处理）",
                    "Apply directly to Active Document tab (otherwise use Source -> Output files)",
                ),
            );
            if !st.apply_to_active_doc {
                ui.horizontal(|ui| {
                    ui.label(tr.pick("源文件:", "Src:"));
                    ui.add(egui::TextEdit::singleline(&mut st.src_path).desired_width(220.0));
                    if ui.button("...").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title(tr.pick("选择源文件", "Select Source File"))
                            .pick_file()
                        {
                            st.src_path = p.display().to_string();
                        }
                    }
                    ui.label(tr.pick("输出文件:", "Dst:"));
                    ui.add(egui::TextEdit::singleline(&mut st.dst_path).desired_width(220.0));
                    if ui.button("... ").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_title(tr.pick("选择输出文件", "Select Output File"))
                            .save_file()
                        {
                            st.dst_path = p.display().to_string();
                        }
                    }
                });
            }

            if ui
                .button(tr.pick("执行处理", "Execute Operation"))
                .clicked()
            {
                let op = match st.op_index {
                    0 => UniversalTextOp::TrimLeading,
                    1 => UniversalTextOp::TrimTrailing,
                    2 => UniversalTextOp::TrimBoth,
                    3 => UniversalTextOp::RemoveEmptyLines,
                    4 => UniversalTextOp::RemoveBlankLines,
                    5 => UniversalTextOp::RemoveDuplicateLines,
                    6 => UniversalTextOp::SortLines(SortMode::LexAsc),
                    7 => UniversalTextOp::SortLines(SortMode::LexDesc),
                    8 => UniversalTextOp::SortLines(SortMode::ReverseOrder),
                    9 => UniversalTextOp::AddPrefix(st.op_arg1.clone()),
                    10 => UniversalTextOp::AddSuffix(st.op_arg1.clone()),
                    11 => UniversalTextOp::AddLineNumbers {
                        start: 1,
                        separator: if st.op_arg1.is_empty() {
                            ": ".into()
                        } else {
                            st.op_arg1.clone()
                        },
                    },
                    12 => UniversalTextOp::KeepLinesMatching {
                        pattern: st.op_arg1.clone(),
                        use_regex: st.use_regex,
                        match_case: st.match_case,
                    },
                    13 => UniversalTextOp::DeleteLinesMatching {
                        pattern: st.op_arg1.clone(),
                        use_regex: st.use_regex,
                        match_case: st.match_case,
                    },
                    14 => UniversalTextOp::StripDigits,
                    15 => UniversalTextOp::StripNonAscii,
                    16 => UniversalTextOp::ConvertCase(CaseMode::Uppercase),
                    17 => UniversalTextOp::ConvertCase(CaseMode::Lowercase),
                    _ => UniversalTextOp::ExtractRegexMatches {
                        pattern: st.op_arg1.clone(),
                        match_case: st.match_case,
                    },
                };

                if st.apply_to_active_doc {
                    cmds.push(DialogCommand::ApplyUniversalOpToActiveDoc(op));
                    st.status_msg = tr
                        .pick(
                            "已将文本处理操作应用到当前文档",
                            "Applied operation to active document",
                        )
                        .to_owned();
                } else if st.src_path.is_empty() || st.dst_path.is_empty() {
                    st.status_msg = tr
                        .pick(
                            "请同时选择源文件和输出文件路径。",
                            "Please select both source and output file paths.",
                        )
                        .to_owned();
                } else {
                    cmds.push(DialogCommand::RunBigFileUniversal {
                        src: PathBuf::from(&st.src_path),
                        dst: PathBuf::from(&st.dst_path),
                        src_encoding: st.src_encoding,
                        dst_encoding: st.dst_encoding,
                        op,
                    });
                    st.status_msg = tr
                        .loc(
                            "已在后台启动文件处理任务...",
                            "Started background file processing...",
                            "Запущена фоновая обработка файла...",
                        )
                        .to_owned();
                }
            }
        }

        if !st.status_msg.is_empty() {
            ui.separator();
            ui.label(RichText::new(&st.status_msg).strong());
        }
    });
    st.open = open;
}

fn render_hash_dialog(
    ctx: &Context,
    st: &mut HashDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("MD5 / SHA 哈希计算器", "MD5 / SHA Hash Calculator"))
        .id(Id::new("dlg_hash"))
        .open(&mut open)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label(tr.pick("文本输入:", "Text Input:"));
            ui.add(
                egui::TextEdit::multiline(&mut st.input_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(4),
            );
            ui.horizontal(|ui| {
                ui.label(tr.pick("或选择文件:", "Or File:"));
                ui.add(egui::TextEdit::singleline(&mut st.file_path).desired_width(320.0));
                if ui
                    .button(tr.pick("选择文件...", "Select File..."))
                    .clicked()
                {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择要计算哈希的文件", "Select File to Hash"))
                        .pick_file()
                    {
                        st.file_path = p.display().to_string();
                    }
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(tr.pick("哈希算法:", "Algorithm:"));
                for &algo in HashAlgorithm::ALL {
                    ui.radio_value(&mut st.algo, algo, algo.display_name());
                }
            });

            ui.horizontal(|ui| {
                if ui
                    .button(tr.pick("计算文本哈希", "Compute Text Hash"))
                    .clicked()
                {
                    st.result_hex = hash_bytes(st.input_text.as_bytes(), st.algo);
                    st.status_msg = if tr.is_zh() {
                        format!("已完成文本的 {} 计算", st.algo.display_name())
                    } else {
                        format!("{} of text computed", st.algo.display_name())
                    };
                }
                if ui
                    .button(tr.pick("计算文件哈希", "Compute File Hash"))
                    .clicked()
                {
                    if st.file_path.trim().is_empty() {
                        st.status_msg = tr
                            .loc(
                                "请先选择文件",
                                "Select a file first",
                                "Сначала выберите файл",
                            )
                            .to_owned();
                    } else {
                        cmds.push(DialogCommand::RunFileHash {
                            path: PathBuf::from(st.file_path.trim()),
                            algo: st.algo,
                        });
                        st.status_msg = tr
                            .loc(
                                "正在后台计算文件哈希...",
                                "Computing file hash in background...",
                                "Вычисление хеша файла в фоне...",
                            )
                            .to_owned();
                    }
                }
                if !st.result_hex.is_empty()
                    && ui
                        .button(tr.pick("复制结果", "Copy to Clipboard"))
                        .clicked()
                {
                    cmds.push(DialogCommand::CopyToClipboard(st.result_hex.clone()));
                    st.status_msg = tr
                        .pick("已复制哈希值到剪贴板", "Copied hash to clipboard")
                        .to_owned();
                }
            });

            ui.add(
                egui::TextEdit::singleline(&mut st.result_hex)
                    .code_editor()
                    .desired_width(f32::INFINITY),
            );
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_base64_url_dialog(
    ctx: &Context,
    st: &mut Base64UrlDialogState,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("Base64 / URL 编解码工具", "Base64 / URL Encoder & Decoder"))
        .id(Id::new("dlg_base64_url"))
        .open(&mut open)
        .default_width(540.0)
        .show(ctx, |ui| {
            ui.label(tr.pick("输入:", "Input:"));
            ui.add(
                egui::TextEdit::multiline(&mut st.input)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(5),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr.pick("Base64 编码", "Base64 Encode")).clicked() {
                    st.output = base64_encode(&st.input);
                    st.status_msg = tr.pick("已完成 Base64 编码", "Base64 encoded").to_owned();
                }
                if ui.button(tr.pick("Base64 解码", "Base64 Decode")).clicked() {
                    match base64_decode(&st.input) {
                        Ok(s) => {
                            st.output = s;
                            st.status_msg =
                                tr.pick("已完成 Base64 解码", "Base64 decoded").to_owned();
                        }
                        Err(e) => {
                            st.status_msg = if tr.is_zh() {
                                format!("解码失败: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
                if ui.button(tr.pick("URL 编码", "URL Encode")).clicked() {
                    st.output = url_encode(&st.input);
                    st.status_msg = tr.pick("已完成 URL 编码", "URL encoded").to_owned();
                }
                if ui.button(tr.pick("URL 解码", "URL Decode")).clicked() {
                    match url_decode(&st.input) {
                        Ok(s) => {
                            st.output = s;
                            st.status_msg = tr.pick("已完成 URL 解码", "URL decoded").to_owned();
                        }
                        Err(e) => {
                            st.status_msg = if tr.is_zh() {
                                format!("解码失败: {e}")
                            } else {
                                format!("Error: {e}")
                            };
                        }
                    }
                }
                if ui.button(tr.pick("互换", "Swap")).clicked() {
                    std::mem::swap(&mut st.input, &mut st.output);
                }
                if ui.button(tr.pick("复制输出", "Copy Output")).clicked() {
                    cmds.push(DialogCommand::CopyToClipboard(st.output.clone()));
                    st.status_msg = tr.pick("已复制到剪贴板", "Copied to clipboard").to_owned();
                }
            });
            ui.label(tr.pick("输出:", "Output:"));
            ui.add(
                egui::TextEdit::multiline(&mut st.output)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(5),
            );
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_batch_encode_dialog(ctx: &Context, st: &mut BatchEncodeDialogState, tr: I18n) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("批量编码转换", "Batch Encoding Converter"))
        .id(Id::new("dlg_batch_encode"))
        .open(&mut open)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.pick("目录:", "Directory:"));
                ui.add(egui::TextEdit::singleline(&mut st.root_dir).desired_width(340.0));
                if ui.button(tr.pick("选择目录...", "Select Dir...")).clicked() {
                    if let Some(d) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择目录", "Select Directory"))
                        .pick_folder()
                    {
                        st.root_dir = d.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("文件后缀:", "Extensions:"));
                ui.add(egui::TextEdit::singleline(&mut st.extensions).desired_width(180.0));
                ui.label(tr.pick("目标编码:", "Target:"));
                egui::ComboBox::from_id_salt("batch_enc_target")
                    .selected_text(st.target_encoding.display_name())
                    .show_ui(ui, |ui| {
                        for &enc in TextEncoding::ALL {
                            ui.selectable_value(&mut st.target_encoding, enc, enc.display_name());
                        }
                    });
                ui.checkbox(&mut st.recursive, tr.pick("包含子目录", "Recursive"));
            });
            if ui
                .button(tr.pick("开始批量转换", "Start Batch Conversion"))
                .clicked()
            {
                let opts = BatchEncodeOptions {
                    root_dir: PathBuf::from(&st.root_dir),
                    target_encoding: st.target_encoding,
                    extensions: vec![st.extensions.clone()],
                    recursive: st.recursive,
                };
                match batch_convert_encoding(&opts) {
                    Ok(rep) => {
                        st.status_msg = if tr.is_zh() {
                            format!(
                                "已转换 {} 个文件，跳过 {} 个",
                                rep.converted_count, rep.skipped_count
                            )
                        } else {
                            format!(
                                "Converted {} files, skipped {}",
                                rep.converted_count, rep.skipped_count
                            )
                        };
                        st.report = Some(rep);
                    }
                    Err(e) => {
                        st.status_msg = if tr.is_zh() {
                            format!("转换失败: {e}")
                        } else {
                            format!("Error: {e}")
                        };
                    }
                }
            }
            if !st.status_msg.is_empty() {
                ui.label(RichText::new(&st.status_msg).strong());
            }
            if let Some(ref rep) = st.report {
                ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for entry in &rep.entries {
                        let note = if tr.is_zh() {
                            match entry.note.as_str() {
                                "Skipped binary file" => "已跳过二进制文件",
                                "Already target encoding" => "已是目标编码",
                                "Converted" => "已转换",
                                other => other,
                            }
                        } else {
                            entry.note.as_str()
                        };
                        ui.label(format!(
                            "[{note}] {} ({} -> {})",
                            entry.path.display(),
                            entry.original,
                            entry.target
                        ));
                    }
                });
            }
        });
    st.open = open;
}

fn render_batch_rename_dialog(ctx: &Context, st: &mut BatchRenameDialogState, tr: I18n) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("批量文件重命名", "Batch File Renamer"))
        .id(Id::new("dlg_batch_rename"))
        .open(&mut open)
        .default_width(600.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.pick("目录:", "Directory:"));
                ui.add(egui::TextEdit::singleline(&mut st.root_dir).desired_width(360.0));
                if ui.button(tr.pick("浏览...", "Browse...")).clicked() {
                    if let Some(d) = rfd::FileDialog::new()
                        .set_title(tr.pick("选择目录", "Select Directory"))
                        .pick_folder()
                    {
                        st.root_dir = d.display().to_string();
                    }
                }
            });
            egui::Grid::new("rename_grid")
                .num_columns(4)
                .show(ui, |ui| {
                    ui.label(tr.pick("添加前缀:", "Add Prefix:"));
                    ui.text_edit_singleline(&mut st.add_prefix);
                    ui.label(tr.pick("删除前缀:", "Del Prefix:"));
                    ui.text_edit_singleline(&mut st.del_prefix);
                    ui.end_row();
                    ui.label(tr.pick("添加后缀:", "Add Suffix:"));
                    ui.text_edit_singleline(&mut st.add_suffix);
                    ui.label(tr.pick("删除后缀:", "Del Suffix:"));
                    ui.text_edit_singleline(&mut st.del_suffix);
                    ui.end_row();
                    ui.label(tr.pick("修改扩展名为:", "Modify Ext To:"));
                    ui.text_edit_singleline(&mut st.modify_ext_to);
                    ui.label(tr.pick("筛选扩展名:", "Filter Exts:"));
                    ui.text_edit_singleline(&mut st.filter_exts);
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui
                    .checkbox(
                        &mut st.lower_name,
                        tr.pick("文件名转小写", "Lowercase Name"),
                    )
                    .changed()
                    && st.lower_name
                {
                    st.upper_name = false;
                }
                if ui
                    .checkbox(
                        &mut st.upper_name,
                        tr.pick("文件名转大写", "Uppercase Name"),
                    )
                    .changed()
                    && st.upper_name
                {
                    st.lower_name = false;
                }
                ui.checkbox(
                    &mut st.recursive,
                    tr.pick("包含子目录", "Include Child Dirs"),
                );
            });
            ui.horizontal(|ui| {
                if ui.button(tr.pick("预览更改", "Preview Changes")).clicked() {
                    let opts = BatchRenameOptions {
                        root_dir: PathBuf::from(&st.root_dir),
                        add_prefix: st.add_prefix.clone(),
                        del_prefix: st.del_prefix.clone(),
                        add_suffix: st.add_suffix.clone(),
                        del_suffix: st.del_suffix.clone(),
                        lower_name: st.lower_name,
                        upper_name: st.upper_name,
                        modify_ext_to: if st.modify_ext_to.trim().is_empty() {
                            None
                        } else {
                            Some(st.modify_ext_to.clone())
                        },
                        filter_exts: if st.filter_exts.trim().is_empty() {
                            Vec::new()
                        } else {
                            vec![st.filter_exts.clone()]
                        },
                        recursive: st.recursive,
                    };
                    st.previews = preview_batch_rename(&opts);
                    st.status_msg = if tr.is_zh() {
                        format!("将重命名 {} 个文件", st.previews.len())
                    } else {
                        format!("{} file(s) will be renamed", st.previews.len())
                    };
                }
                if ui
                    .add_enabled(
                        !st.previews.is_empty(),
                        egui::Button::new(tr.pick("执行重命名", "Execute Rename")),
                    )
                    .clicked()
                {
                    match execute_batch_rename(&st.previews) {
                        Ok(n) => {
                            st.status_msg = if tr.is_zh() {
                                format!("已成功重命名 {n} 个文件")
                            } else {
                                format!("Successfully renamed {n} file(s)")
                            };
                            st.previews.clear();
                        }
                        Err(e) => {
                            st.status_msg = if tr.is_zh() {
                                format!("重命名失败: {e}")
                            } else {
                                format!("Rename error: {e}")
                            };
                        }
                    }
                }
            });
            if !st.status_msg.is_empty() {
                ui.label(RichText::new(&st.status_msg).strong());
            }
            if !st.previews.is_empty() {
                ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    for p in &st.previews {
                        ui.label(format!(
                            "{}  →  {}",
                            p.original.file_name().unwrap_or_default().to_string_lossy(),
                            p.target.file_name().unwrap_or_default().to_string_lossy()
                        ));
                    }
                });
            }
        });
    st.open = open;
}

fn render_theme_dialog(
    ctx: &Context,
    open_flag: &mut bool,
    status: &mut String,
    config: &mut AppConfig,
    active_theme: &Theme,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !*open_flag {
        return;
    }
    let mut open = *open_flag;
    Window::new(tr.pick(
        "主题与配色设置（18 套内置主题）",
        "Theme & Style Configurator (18 Built-in Themes)",
    ))
    .id(Id::new("dlg_theme"))
    .open(&mut open)
    .default_width(500.0)
    .show(ctx, |ui| {
        ui.label(tr.pick(
            "选择内置主题（实时预览）:",
            "Select a Notepad-- built-in theme (live preview):",
        ));
        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            egui::Grid::new("theme_grid").num_columns(2).show(ui, |ui| {
                for (idx, &tid) in ThemeId::ALL.iter().enumerate() {
                    let t = Theme::builtin(tid);
                    let p = &t.palette;
                    ui.horizontal(|ui| {
                        let sw = egui::Color32::from_rgb(p.bg.r, p.bg.g, p.bg.b);
                        let ac = egui::Color32::from_rgb(p.accent.r, p.accent.g, p.accent.b);
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(26.0, 16.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, egui::CornerRadius::same(3), sw);
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(r.min, egui::vec2(7.0, 16.0)),
                            egui::CornerRadius::same(2),
                            ac,
                        );
                        if ui
                            .selectable_label(config.theme == tid, tr.theme_name(tid))
                            .clicked()
                        {
                            config.theme = tid;
                            cmds.push(DialogCommand::ThemeChanged(tid));
                        }
                    });
                    if idx % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });

        ui.separator();
        ui.horizontal(|ui| {
            if ui
                .button(tr.pick("导出主题 (TOML)...", "Export Theme (TOML)..."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(tr.pick("导出主题文件", "Export Theme File"))
                    .set_file_name("theme.toml")
                    .save_file()
                {
                    if let Ok(toml_str) = active_theme.export_toml() {
                        if std::fs::write(path, toml_str).is_ok() {
                            *status = tr
                                .pick("已导出主题 TOML 文件", "Exported theme TOML")
                                .to_owned();
                        }
                    }
                }
            }
            if ui
                .button(tr.pick("导入主题 (TOML)...", "Import Theme (TOML)..."))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(tr.pick("导入主题文件", "Import Theme File"))
                    .pick_file()
                {
                    if let Ok(content) = std::fs::read_to_string(path) {
                        match Theme::import_toml(&content) {
                            Ok(t) => {
                                *status = if tr.is_zh() {
                                    format!("已导入主题 '{}'", t.name)
                                } else {
                                    format!("Imported theme '{}'", t.name)
                                };
                                cmds.push(DialogCommand::CustomThemeImported(t));
                            }
                            Err(e) => {
                                *status = if tr.is_zh() {
                                    format!("导入失败: {e}")
                                } else {
                                    format!("Import error: {e}")
                                };
                            }
                        }
                    }
                }
            }
        });
        if !status.is_empty() {
            ui.label(status.as_str());
        }
    });
    *open_flag = open;
}

fn render_user_lang_dialog(
    ctx: &Context,
    st: &mut UserLangDialogState,
    config: &mut AppConfig,
    catalog: &mut LanguageCatalog,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("自定义语言高亮", "User-Defined Language Highlighter"))
        .id(Id::new("dlg_user_lang"))
        .open(&mut open)
        .default_width(500.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.pick("语言名称:", "Language Name:"));
                ui.text_edit_singleline(&mut st.name);
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("基础语法风格:", "Mother Language:"));
                ui.radio_value(
                    &mut st.mother,
                    UserLangMother::None,
                    tr.pick("无 (纯文本)", "None (Plain)"),
                );
                ui.radio_value(
                    &mut st.mother,
                    UserLangMother::Cpp,
                    tr.pick("C/C++ 风格", "C/C++ Style"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick(
                    "关联文件后缀（空格分隔）:",
                    "File Extensions (space separated):",
                ));
                ui.text_edit_singleline(&mut st.extensions);
            });
            ui.horizontal(|ui| {
                ui.label(tr.pick("行注释前缀:", "Line Comment Prefix:"));
                ui.add(egui::TextEdit::singleline(&mut st.line_comment).desired_width(80.0));
            });
            ui.label(tr.pick(
                "关键字列表（空格或换行分隔）:",
                "Keywords (space or newline separated):",
            ));
            ui.add(
                egui::TextEdit::multiline(&mut st.keywords)
                    .desired_width(f32::INFINITY)
                    .desired_rows(5),
            );
            ui.horizontal(|ui| {
                if ui.button(tr.pick("保存语言", "Save Language")).clicked() {
                    let name = st.name.trim().to_owned();
                    if name.is_empty() {
                        st.status_msg = tr
                            .pick("语言名称不能为空", "Name cannot be empty")
                            .to_owned();
                    } else {
                        let spec = UserDefinedLanguage {
                            name: name.clone(),
                            mother: st.mother,
                            extensions: st
                                .extensions
                                .split_whitespace()
                                .map(|s| s.trim_start_matches('.').to_owned())
                                .collect(),
                            keywords: st.keywords.split_whitespace().map(str::to_owned).collect(),
                            line_comment: st.line_comment.trim().to_owned(),
                            block_comment_open: "/*".into(),
                            block_comment_close: "*/".into(),
                        };
                        config.user_languages.retain(|u| u.name != name);
                        config.user_languages.push(spec);
                        catalog.user_languages = config.user_languages.clone();
                        st.status_msg = if tr.is_zh() {
                            format!("已保存自定义语言 '{name}'")
                        } else {
                            format!("Saved user language '{name}'")
                        };
                        cmds.push(DialogCommand::ConfigChanged);
                    }
                }
            });

            if !config.user_languages.is_empty() {
                ui.separator();
                ui.label(tr.pick("已定义的自定义语言:", "Defined User Languages:"));
                let mut to_delete = None;
                for u in &config.user_languages {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} (.{})", u.name, u.extensions.join(", .")));
                        if ui.small_button(tr.pick("删除", "Delete")).clicked() {
                            to_delete = Some(u.name.clone());
                        }
                    });
                }
                if let Some(del) = to_delete {
                    config.user_languages.retain(|u| u.name != del);
                    catalog.user_languages = config.user_languages.clone();
                    cmds.push(DialogCommand::ConfigChanged);
                }
            }
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_lang_ext_dialog(
    ctx: &Context,
    st: &mut LangExtDialogState,
    config: &mut AppConfig,
    catalog: &mut LanguageCatalog,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    if st.selected_lang.is_empty() {
        st.selected_lang = "rust".into();
    }
    Window::new(tr.pick("语言与文件后缀关联", "Language File Extension Bindings"))
        .id(Id::new("dlg_lang_ext"))
        .open(&mut open)
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.pick("后缀名（不含点号）:", "Extension (no dot):"));
                ui.add(egui::TextEdit::singleline(&mut st.new_ext).desired_width(90.0));
                ui.label(tr.pick("语言:", "Language:"));
                let cur_disp =
                    tr.language_name(&st.selected_lang, &catalog.display_name(&st.selected_lang));
                egui::ComboBox::from_id_salt("lang_ext_cb")
                    .selected_text(cur_disp)
                    .show_ui(ui, |ui| {
                        for lang in &catalog.languages {
                            let disp = tr.language_name(&lang.id, &lang.display_name);
                            ui.selectable_value(&mut st.selected_lang, lang.id.clone(), disp);
                        }
                    });
                if ui.button(tr.pick("绑定", "Bind")).clicked() {
                    let ext = st
                        .new_ext
                        .trim()
                        .trim_start_matches('.')
                        .to_ascii_lowercase();
                    if !ext.is_empty() {
                        config
                            .custom_ext_overrides
                            .insert(ext.clone(), st.selected_lang.clone());
                        catalog.custom_ext_overrides = config.custom_ext_overrides.clone();
                        st.status_msg = if tr.is_zh() {
                            format!("已绑定 .{ext} → {}", st.selected_lang)
                        } else {
                            format!("Bound .{ext} -> {}", st.selected_lang)
                        };
                        st.new_ext.clear();
                        cmds.push(DialogCommand::ConfigChanged);
                    }
                }
            });
            ui.separator();
            let mut remove_key = None;
            ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for (ext, lang) in &config.custom_ext_overrides {
                    ui.horizontal(|ui| {
                        ui.label(format!(".{ext}  →  {lang}"));
                        if ui.small_button(tr.pick("移除", "Remove")).clicked() {
                            remove_key = Some(ext.clone());
                        }
                    });
                }
            });
            if let Some(k) = remove_key {
                config.custom_ext_overrides.remove(&k);
                catalog.custom_ext_overrides = config.custom_ext_overrides.clone();
                cmds.push(DialogCommand::ConfigChanged);
            }
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_shortcut_dialog(
    ctx: &Context,
    st: &mut ShortcutDialogState,
    config: &mut AppConfig,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("快捷键管理", "Shortcut Key Manager"))
        .id(Id::new("dlg_shortcuts"))
        .open(&mut open)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr.pick("筛选:", "Filter:"));
                ui.add(
                    egui::TextEdit::singleline(&mut st.filter)
                        .desired_width(240.0)
                        .hint_text(tr.pick("输入操作名称筛选...", "Filter actions...")),
                );
                if ui
                    .button(tr.pick("全部恢复默认", "Reset All to Defaults"))
                    .clicked()
                {
                    config.shortcuts = ndd_config::ShortcutManager::default();
                    st.status_msg = tr
                        .pick(
                            "已将所有快捷键恢复为默认值",
                            "Reset all shortcuts to defaults",
                        )
                        .to_owned();
                    cmds.push(DialogCommand::ConfigChanged);
                }
            });

            if let Some(action) = st.editing_action {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(tr.pick(
                        "新快捷键组合（例如 Ctrl+Shift+M，留空则解绑）:",
                        "New Key Combo (e.g. Ctrl+Shift+M, blank to unbind):",
                    ));
                    ui.add(egui::TextEdit::singleline(&mut st.edit_combo_str).desired_width(140.0));
                    if ui.button(tr.pick("保存", "Save")).clicked() {
                        let combo = KeyCombo::parse(&st.edit_combo_str);
                        let conflict_action = combo.as_ref().and_then(|c| {
                            config
                                .shortcuts
                                .bindings
                                .iter()
                                .find(|b| b.action != action && b.combo.as_ref() == Some(c))
                                .map(|b| (c.clone(), b.action))
                        });
                        if let Some((c, ca)) = conflict_action {
                            st.status_msg = if tr.is_zh() {
                                format!("快捷键 '{}' 与「{}」冲突", c, tr.shortcut_label(ca))
                            } else {
                                format!(
                                    "Shortcut '{}' conflicts with '{}'",
                                    c,
                                    tr.shortcut_label(ca)
                                )
                            };
                        } else {
                            match config.shortcuts.rebind(action, combo) {
                                Ok(()) => {
                                    st.status_msg =
                                        tr.pick("快捷键已更新", "Shortcut updated").to_owned();
                                    st.editing_action = None;
                                    cmds.push(DialogCommand::ConfigChanged);
                                }
                                Err(_) => {
                                    st.status_msg = if tr.is_zh() {
                                        format!(
                                            "快捷键「{}」已锁定，无法修改",
                                            tr.shortcut_label(action)
                                        )
                                    } else {
                                        format!(
                                            "Shortcut '{}' cannot be modified",
                                            tr.shortcut_label(action)
                                        )
                                    };
                                }
                            }
                        }
                    }
                    if ui.button(tr.pick("取消", "Cancel")).clicked() {
                        st.editing_action = None;
                    }
                });
            }

            ui.separator();
            let fl = st.filter.to_ascii_lowercase();
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                egui::Grid::new("sc_grid").striped(true).show(ui, |ui| {
                    ui.strong(tr.pick("操作", "Action"));
                    ui.strong(tr.pick("快捷键", "Shortcut"));
                    ui.strong(tr.pick("编辑", "Edit"));
                    ui.end_row();

                    for b in &config.shortcuts.bindings {
                        let disp = tr.shortcut_label(b.action);
                        if !fl.is_empty()
                            && !disp.to_ascii_lowercase().contains(&fl)
                            && !b.label.to_ascii_lowercase().contains(&fl)
                        {
                            continue;
                        }
                        ui.label(&disp);
                        ui.label(
                            RichText::new(
                                b.combo
                                    .as_ref()
                                    .map(ToString::to_string)
                                    .unwrap_or_else(|| "-".into()),
                            )
                            .monospace(),
                        );
                        if b.modifiable {
                            if ui.small_button(tr.pick("修改", "Modify")).clicked() {
                                st.editing_action = Some(b.action);
                                st.edit_combo_str = b
                                    .combo
                                    .as_ref()
                                    .map(ToString::to_string)
                                    .unwrap_or_default();
                            }
                        } else {
                            ui.label(RichText::new(tr.pick("已锁定", "Locked")).weak());
                        }
                        ui.end_row();
                    }
                });
            });

            if !st.status_msg.is_empty() {
                ui.label(RichText::new(&st.status_msg).strong());
            }
        });
    st.open = open;
}

fn render_options_dialog(
    ctx: &Context,
    open_flag: &mut bool,
    config: &mut AppConfig,
    catalog: &LanguageCatalog,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !*open_flag {
        return;
    }
    let mut open = *open_flag;
    let mut changed = false;
    Window::new(tr.pick("首选项 / 选项", "Preferences / Options"))
        .id(Id::new("dlg_options"))
        .open(&mut open)
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.heading(tr.pick("编辑器设置", "Editor"));
            egui::Grid::new("opt_grid").num_columns(2).show(ui, |ui| {
                ui.label(tr.pick("字体大小:", "Font Size:"));
                if ui
                    .add(egui::Slider::new(&mut config.font_size, 9.0..=32.0))
                    .changed()
                {
                    changed = true;
                }
                ui.end_row();

                ui.label(tr.pick("制表符宽度:", "Tab Width:"));
                if ui
                    .add(egui::Slider::new(&mut config.tab_width, 1..=16))
                    .changed()
                {
                    changed = true;
                }
                ui.end_row();

                ui.label(tr.pick("大文本提示阈值 (MB):", "Big Text Threshold (MB):"));
                if ui
                    .add(egui::Slider::new(
                        &mut config.big_file_threshold_mb,
                        20..=600,
                    ))
                    .changed()
                {
                    changed = true;
                }
                ui.end_row();

                ui.label(tr.pick("自动保存间隔 (秒):", "Auto-Save Interval (sec):"));
                if ui
                    .add(egui::Slider::new(
                        &mut config.auto_save_interval_secs,
                        10..=600,
                    ))
                    .changed()
                {
                    changed = true;
                }
                ui.end_row();

                ui.label(tr.pick("新建文件默认语言:", "Default New File Language:"));
                let def_disp = tr.language_name(
                    &config.default_new_lang,
                    &catalog.display_name(&config.default_new_lang),
                );
                egui::ComboBox::from_id_salt("opt_def_lang")
                    .selected_text(def_disp)
                    .show_ui(ui, |ui| {
                        for lang in &catalog.languages {
                            let disp = tr.language_name(&lang.id, &lang.display_name);
                            if ui
                                .selectable_value(
                                    &mut config.default_new_lang,
                                    lang.id.clone(),
                                    disp,
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label(tr.pick("界面语言:", "Interface Language:"));
                egui::ComboBox::from_id_salt("opt_ui_lang")
                    .selected_text(config.ui_language.display_name())
                    .show_ui(ui, |ui| {
                        for lang in [
                            UiLanguage::Chinese,
                            UiLanguage::English,
                            UiLanguage::Russian,
                        ] {
                            if ui
                                .selectable_value(
                                    &mut config.ui_language,
                                    lang,
                                    lang.display_name(),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();

                ui.label(tr.pick("工具栏图标大小:", "Toolbar Icon Size:"));
                let icon_sz_label = match config.icon_size {
                    ToolbarIconSize::Small24 => tr.pick("24×24 (小)", "24x24"),
                    ToolbarIconSize::Medium36 => tr.pick("36×36 (中)", "36x36"),
                    ToolbarIconSize::Large48 => tr.pick("48×48 (大)", "48x48"),
                };
                egui::ComboBox::from_id_salt("opt_icon_sz")
                    .selected_text(icon_sz_label)
                    .show_ui(ui, |ui| {
                        for (sz, zh_lbl, en_lbl) in [
                            (ToolbarIconSize::Small24, "24×24 (小)", "24x24"),
                            (ToolbarIconSize::Medium36, "36×36 (中)", "36x36"),
                            (ToolbarIconSize::Large48, "48×48 (大)", "48x48"),
                        ] {
                            if ui
                                .selectable_value(
                                    &mut config.icon_size,
                                    sz,
                                    tr.pick(zh_lbl, en_lbl),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();
            });

            ui.separator();
            changed |= ui
                .checkbox(
                    &mut config.replace_tab_with_spaces,
                    tr.pick("用空格替代制表符 (Tab)", "Replace Tab with Spaces"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.auto_indent,
                    tr.pick("回车时自动缩进", "Auto-Indent on Enter"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.auto_close_brackets,
                    tr.pick("自动闭合括号与引号", "Auto-close brackets & quotes"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.enable_autocomplete,
                    tr.pick("启用代码自动补全 (Ctrl+Space)", "Enable word autocomplete"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.watch_external_changes,
                    tr.pick("监控磁盘外部文件变更", "Watch external file changes"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.restore_last_session,
                    tr.pick(
                        "启动时恢复上次打开的文件和未保存草稿",
                        "Restore last opened files & dirty drafts on startup",
                    ),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.clear_recent_on_close,
                    tr.pick(
                        "退出时清空最近打开文件列表",
                        "Clear recent file list on exit",
                    ),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.auto_save_enabled,
                    tr.pick("启用定时自动保存", "Enable periodic Auto-Save"),
                )
                .changed();
            changed |= ui
                .checkbox(
                    &mut config.show_web_addr,
                    tr.pick("高亮可点击的网页链接", "Highlight clickable Web URLs"),
                )
                .changed();

            ui.separator();
            ui.strong(tr.pick("软件更新", "Software Updates"));
            changed |= ui
                .checkbox(
                    &mut config.auto_check_updates,
                    tr.pick(
                        "启动时自动检查更新",
                        "Automatically check for updates on startup",
                    ),
                )
                .changed();
            ui.horizontal(|ui| {
                if ui
                    .button(tr.pick("立即检查更新", "Check for Updates Now"))
                    .clicked()
                {
                    cmds.push(DialogCommand::CheckForUpdatesNow);
                }
                if let Some(skipped) = config.skipped_update_version.clone() {
                    if ui
                        .button(tr.pick("清除已跳过版本", "Reset skipped version"))
                        .clicked()
                    {
                        config.skipped_update_version = None;
                        changed = true;
                    }
                    ui.small(format!("(v{skipped})"));
                }
            });
        });
    if changed {
        cmds.push(DialogCommand::ConfigChanged);
    }
    *open_flag = open;
}

fn render_plugin_dialog(
    ctx: &Context,
    st: &mut PluginDialogState,
    plugins: &mut PluginManager,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick(
        "插件管理器与 Lua 脚本控制台",
        "Plugin Manager & Lua Script Console",
    ))
    .id(Id::new("dlg_plugins"))
    .open(&mut open)
    .default_width(600.0)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            let title = if tr.is_zh() {
                format!("已发现的 Lua 插件 ({})", plugins.plugins.len())
            } else {
                format!("Discovered Lua Plugins ({})", plugins.plugins.len())
            };
            ui.label(RichText::new(title).strong());
            if ui
                .button(tr.pick("重新加载插件", "Reload Plugins"))
                .clicked()
            {
                cmds.push(DialogCommand::ReloadPlugins);
            }
        });
        ui.separator();

        ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for plug in &mut plugins.plugins {
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut plug.enabled, "");
                        ui.strong(tr.plugin_name(&plug.id, &plug.name));
                        let meta = if tr.is_zh() {
                            format!("v{}  作者: {}", plug.version, plug.author)
                        } else {
                            format!("v{}  by {}", plug.version, plug.author)
                        };
                        ui.label(meta);
                    });
                    if !plug.comment.is_empty() {
                        ui.label(RichText::new(tr.plugin_comment(&plug.id, &plug.comment)).small());
                    }
                    if plug.enabled {
                        ui.horizontal_wrapped(|ui| {
                            for act in &plug.actions {
                                let act_lbl = tr.plugin_action_label(&plug.id, &act.id, &act.label);
                                if ui.small_button(act_lbl).clicked() {
                                    cmds.push(DialogCommand::RunPluginAction {
                                        plugin_id: plug.id.clone(),
                                        action_id: act.id.clone(),
                                    });
                                }
                            }
                        });
                    }
                });
            }
        });

        ui.separator();
        ui.label(
            RichText::new(tr.pick(
                "临时 Lua 脚本控制台（支持 ndd API）:",
                "Scratch Lua Script Console (`ndd` API):",
            ))
            .strong(),
        );
        ui.add(
            egui::TextEdit::multiline(&mut st.scratch_lua)
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(6),
        );
        if ui
            .button(tr.pick("在当前文档运行脚本", "Run Scratch Lua on Active Document"))
            .clicked()
        {
            cmds.push(DialogCommand::RunScratchLua(st.scratch_lua.clone()));
        }
        if !st.status_msg.is_empty() {
            ui.label(&st.status_msg);
        }
    });
    st.open = open;
}

fn render_macro_dialog(
    ctx: &Context,
    st: &mut MacroDialogState,
    macro_rec: &MacroRecorder,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    Window::new(tr.pick("宏管理与多次回放", "Macro Manager & Multi-Run"))
        .id(Id::new("dlg_macro"))
        .open(&mut open)
        .default_width(420.0)
        .show(ctx, |ui| {
            let last_info = if tr.is_zh() {
                format!("上次录制的宏：共 {} 个操作", macro_rec.last_actions().len())
            } else {
                format!(
                    "Last recorded macro: {} action(s)",
                    macro_rec.last_actions().len()
                )
            };
            ui.label(last_info);
            ui.horizontal(|ui| {
                ui.label(tr.pick("将上次宏另存为:", "Save Last Macro As:"));
                ui.text_edit_singleline(&mut st.save_name);
                if ui.button(tr.pick("保存", "Save")).clicked() && !st.save_name.trim().is_empty()
                {
                    cmds.push(DialogCommand::SaveMacro(st.save_name.trim().to_owned()));
                    st.save_name.clear();
                }
            });
            ui.separator();

            ui.horizontal(|ui| {
                ui.label(tr.pick("运行次数:", "Run Times:"));
                ui.add(egui::DragValue::new(&mut st.repeat_times).range(1..=10_000));
                if ui.button(tr.pick("运行上次宏", "Run Last Macro")).clicked() {
                    cmds.push(DialogCommand::PlayMacroTimes {
                        saved_name: None,
                        count: st.repeat_times,
                    });
                }
            });

            if !macro_rec.saved_macros().is_empty() {
                ui.separator();
                ui.label(tr.pick("已保存的宏:", "Saved Macros:"));
                for m in macro_rec.saved_macros() {
                    ui.horizontal(|ui| {
                        let item_lbl = if tr.is_zh() {
                            format!("{}（{} 步）", m.name, m.actions.len())
                        } else {
                            format!("{} ({} steps)", m.name, m.actions.len())
                        };
                        ui.label(item_lbl);
                        if ui.small_button(tr.pick("运行 ×N", "Run xN")).clicked() {
                            cmds.push(DialogCommand::PlayMacroTimes {
                                saved_name: Some(m.name.clone()),
                                count: st.repeat_times,
                            });
                        }
                        if ui.small_button(tr.pick("删除", "Delete")).clicked() {
                            cmds.push(DialogCommand::DeleteMacro(m.name.clone()));
                        }
                    });
                }
            }
            if !st.status_msg.is_empty() {
                ui.label(&st.status_msg);
            }
        });
    st.open = open;
}

fn render_update_dialog(
    ctx: &Context,
    st: &mut UpdateDialogState,
    config: &mut AppConfig,
    tr: I18n,
    cmds: &mut Vec<DialogCommand>,
) {
    if !st.open {
        return;
    }
    let mut open = st.open;
    let mut close_now = false;
    let mut cfg_changed = false;
    Window::new(tr.pick("检查更新", "Check for Updates"))
        .id(Id::new("dlg_updates"))
        .open(&mut open)
        .default_width(480.0)
        .resizable(true)
        .show(ctx, |ui| {
            let cur_lbl = if tr.is_zh() {
                format!("当前版本：NotepadRS v{CURRENT_VERSION}")
            } else if tr.is_ru() {
                format!("Текущая версия: NotepadRS v{CURRENT_VERSION}")
            } else {
                format!("Current version: NotepadRS v{CURRENT_VERSION}")
            };
            ui.label(RichText::new(cur_lbl).strong());
            ui.separator();

            match &st.phase {
                UpdatePhase::Idle => {
                    if ui
                        .button(tr.pick("立即检查更新", "Check for Updates Now"))
                        .clicked()
                    {
                        cmds.push(DialogCommand::CheckForUpdatesNow);
                    }
                }
                UpdatePhase::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr.pick(
                            "正在从 GitHub 检查最新版本...",
                            "Checking GitHub Releases for updates...",
                        ));
                    });
                }
                UpdatePhase::UpToDate(latest) => {
                    ui.label(
                        RichText::new(tr.pick(
                            "当前已是最新版本！",
                            "You are already on the latest version!",
                        ))
                        .strong(),
                    );
                    if !latest.is_empty() {
                        ui.small(format!("GitHub Releases: {latest}"));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr.pick("重新检查", "Check Again")).clicked() {
                            cmds.push(DialogCommand::CheckForUpdatesNow);
                        }
                        if ui
                            .button(tr.pick("打开发布页", "Open Release Page"))
                            .clicked()
                        {
                            cmds.push(DialogCommand::OpenExternalUrl(RELEASES_PAGE_URL.into()));
                        }
                    });
                }
                UpdatePhase::Available => {
                    if let Some(info) = st.available.clone() {
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                tr.pick("发现新版本", "New Version Available"),
                                info.title
                            ))
                            .strong(),
                        );
                        if !info.published_at.is_empty() {
                            let date = info.published_at.get(..10).unwrap_or(&info.published_at);
                            ui.small(format!("{} ({date})", info.tag_name));
                        }
                        if !info.release_notes.trim().is_empty() {
                            ui.add_space(4.0);
                            ui.label(tr.pick("更新内容:", "Release Notes:"));
                            ScrollArea::vertical()
                                .max_height(180.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&info.release_notes).monospace().small(),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                        ui.add_space(6.0);
                        if let Some(ref asset) = info.asset {
                            ui.small(format!("{} ({})", asset.name, format_bytes(asset.size)));
                        } else {
                            ui.small(tr.pick(
                                "未找到当前系统对应的安装包，请打开发布页手动下载。",
                                "No matching installer package found for this OS; open the release page to download manually.",
                            ));
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if info.asset.is_some()
                                && ui
                                    .button(tr.pick("下载并安装更新", "Download & Install Update"))
                                    .clicked()
                            {
                                cmds.push(DialogCommand::DownloadAvailableUpdate);
                            }
                            if ui
                                .button(tr.pick("打开发布页", "Open Release Page"))
                                .clicked()
                            {
                                cmds.push(DialogCommand::OpenExternalUrl(info.html_url.clone()));
                            }
                            if ui
                                .button(tr.pick("跳过此版本", "Skip This Version"))
                                .clicked()
                            {
                                cmds.push(DialogCommand::SkipUpdateVersion(info.version.clone()));
                                close_now = true;
                            }
                        });
                    }
                }
                UpdatePhase::Downloading {
                    current,
                    total,
                    cancel,
                } => {
                    let cur = current.load(Ordering::Relaxed);
                    let tot = total.load(Ordering::Relaxed).max(1);
                    let frac = (cur as f64 / tot as f64).clamp(0.0, 1.0) as f32;
                    ui.label(tr.pick("正在下载更新包...", "Downloading update package..."));
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .text(format!(
                                "{} / {} ({:.0}%)",
                                format_bytes(cur),
                                format_bytes(tot),
                                frac * 100.0
                            ))
                            .animate(true),
                    );
                    ui.add_space(6.0);
                    if ui.button(tr.pick("取消下载", "Cancel Download")).clicked() {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                UpdatePhase::Downloaded(outcome) => {
                    let path = outcome.path.clone();
                    let status = if outcome.sha256_verified {
                        tr.pick(
                            "下载完成并已通过 SHA-256 完整性校验！",
                            "Download complete and verified via SHA-256!",
                        )
                    } else {
                        tr.pick(
                            "下载完成（无 SHA-256 校验文件）",
                            "Download complete (no SHA-256 checksum published)",
                        )
                    };
                    ui.label(RichText::new(status).strong());
                    ui.small(path.display().to_string());
                    ui.small(format!("SHA-256: {}", outcome.sha256_hex));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(tr.pick("立即运行安装程序", "Run Installer Now"))
                            .clicked()
                        {
                            cmds.push(DialogCommand::LaunchDownloadedUpdate(path.clone()));
                        }
                        if ui
                            .button(tr.pick("打开安装包目录", "Open Download Folder"))
                            .clicked()
                        {
                            cmds.push(DialogCommand::OpenDownloadFolder(path));
                        }
                    });
                }
                UpdatePhase::Error(err) => {
                    ui.label(
                        RichText::new(tr.pick("检查更新失败", "Update check failed"))
                            .strong(),
                    );
                    ui.small(err);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(tr.pick("重新检查", "Check Again")).clicked() {
                            cmds.push(DialogCommand::CheckForUpdatesNow);
                        }
                        if ui
                            .button(tr.pick("打开发布页", "Open Release Page"))
                            .clicked()
                        {
                            cmds.push(DialogCommand::OpenExternalUrl(RELEASES_PAGE_URL.into()));
                        }
                    });
                }
            }

            ui.separator();
            cfg_changed |= ui
                .checkbox(
                    &mut config.auto_check_updates,
                    tr.pick(
                        "启动时自动检查更新",
                        "Automatically check for updates on startup",
                    ),
                )
                .changed();
        });
    if cfg_changed {
        cmds.push(DialogCommand::ConfigChanged);
    }
    st.open = open && !close_now;
}

fn render_about_dialog(ctx: &Context, open_flag: &mut bool, tr: I18n) {
    if !*open_flag {
        return;
    }
    let mut open = *open_flag;
    Window::new(tr.pick("关于 NotepadRS", "About NotepadRS"))
        .id(Id::new("dlg_about"))
        .open(&mut open)
        .default_width(440.0)
        .resizable(false)
        .show(ctx, |ui| {
            ui.heading(format!("NotepadRS v{CURRENT_VERSION}"));
            if tr.is_zh() {
                ui.label(
                    "基于纯 Rust 打造的跨平台 Notepad--（cxasm/notepad--）1:1 复刻版文本编辑器。",
                );
                ui.separator();
                ui.label("核心架构:");
                ui.label("• 纯 Rust 界面：eframe / egui（支持 Linux X11/Wayland、Windows、macOS）");
                ui.label("• 高性能文本与大文件引擎：ropey Rope + memmap2 分块索引与流式引擎");
                ui.label("• 65+ 编程语言高亮、18 套内置主题、自定义语言与多级代码折叠");
                ui.label("• 内置文件对比、文件夹对比与二进制对比，支持左右双向差异同步");
                ui.label("• 内嵌 Lua 5.4 插件系统、宏录制回放、万能文本处理器与批量工具");
                ui.separator();
                ui.label("开源协议：GNU General Public License v3.0 (GPL-3.0-or-later)");
            } else {
                ui.label(
                    "A 100% Rust, cross-platform reimplementation of Notepad-- (cxasm/notepad--).",
                );
                ui.separator();
                ui.label("Architecture:");
                ui.label("• Pure-Rust GUI: eframe / egui (OpenGL, X11, Wayland, Windows, macOS)");
                ui.label("• Rope text engine (ropey) + mmap big-file & hex engines (memmap2)");
                ui.label("• 65+ languages, 18 Notepad-- themes, custom languages & folding");
                ui.label("• Built-in File, Directory, and Binary Diff with Left ↔ Right sync");
                ui.label(
                    "• Embedded Lua 5.4 plugin system + Macro recorder + Universal Text Processor",
                );
                ui.separator();
                ui.label("License: GNU General Public License v3.0 (GPL-3.0-or-later)");
            }
        });
    *open_flag = open;
}
