//! Notepad-- RS (`notepad-rs`) — Cross-platform Rust reimplementation of Notepad--.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod app;
mod chrome;
mod dialogs;
mod editor_widget;
mod fonts;
mod icons;
mod jobs;
mod panels;
mod tabs;
mod views;

use clap::Parser;
use ndd_config::UiLanguage;
use std::path::PathBuf;

/// Command-line interface matching Notepad--'s CLI flags (`--line`, `--hex`, `--diff`, `--dir-diff`).
#[derive(Debug, Parser)]
#[command(
    name = "notepad-rs",
    version,
    about = "Notepad-- RS: Cross-platform high-performance Rust text editor"
)]
pub struct CliArgs {
    /// Files to open on startup.
    pub files: Vec<PathBuf>,

    /// Jump to 1-based line number in the first opened file.
    #[arg(short = 'l', long = "line")]
    pub line: Option<usize>,

    /// Open supplied files in Binary / Hex mode.
    #[arg(long = "hex")]
    pub hex: bool,

    /// Launch side-by-side File Compare for two files.
    #[arg(long = "diff", num_args = 2, value_names = ["LEFT", "RIGHT"])]
    pub diff: Option<Vec<PathBuf>>,

    /// Launch recursive Directory Compare for two folders.
    #[arg(long = "dir-diff", num_args = 2, value_names = ["LEFT_DIR", "RIGHT_DIR"])]
    pub dir_diff: Option<Vec<PathBuf>>,

    /// Override UI theme by name (e.g. monokai, deep-black, default, obsidian).
    #[arg(long = "theme")]
    pub theme: Option<String>,

    /// Override UI language (zh, en, ru).
    #[arg(long = "lang")]
    pub lang: Option<String>,

    /// Open a workspace folder in the Explorer sidebar.
    #[arg(long = "folder")]
    pub folder: Option<PathBuf>,

    /// Skip loading persisted session/config (useful for clean runs or demos).
    #[arg(long = "clean")]
    pub clean: bool,

    /// Force launching a separate new window instead of forwarding files to an existing instance.
    #[arg(long = "new-window")]
    pub new_window: bool,
}

impl CliArgs {
    pub fn parsed_ui_lang(&self) -> Option<UiLanguage> {
        match self.lang.as_deref()?.to_ascii_lowercase().as_str() {
            "zh" | "cn" | "chinese" => Some(UiLanguage::Chinese),
            "en" | "english" => Some(UiLanguage::English),
            "ru" | "russian" => Some(UiLanguage::Russian),
            _ => None,
        }
    }
}

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let cli = CliArgs::parse();

    // Forward files to an already-running Notepad-- RS instance unless --clean or --new-window is set.
    if !cli.clean
        && !cli.new_window
        && cli.diff.is_none()
        && cli.dir_diff.is_none()
        && !cli.hex
        && ndd_config::try_send_to_existing_instance(&cli.files)
    {
        return Ok(());
    }

    let viewport = egui::ViewportBuilder::default()
        .with_title("Notepad-- RS")
        .with_inner_size([1380.0, 860.0])
        .with_min_inner_size([900.0, 560.0])
        .with_drag_and_drop(true)
        .with_icon(fonts::build_app_icon());

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Notepad-- RS",
        native_options,
        Box::new(move |cc| Ok(Box::new(app::NotepadApp::new(cc, cli)))),
    )
}
