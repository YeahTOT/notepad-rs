//! Persistent application preferences (`config.toml`) and session/crash recovery
//! (`session.json` + dirty scratch backups), matching Notepad--'s full settings suite.

use crate::i18n::UiLanguage;
use crate::shortcuts::ShortcutManager;
use ndd_core::{LineEnding, SavedMacro, TextEncoding};
use ndd_syntax::{ThemeId, UserDefinedLanguage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToolbarIconSize {
    #[default]
    Small24,
    Medium36,
    Large48,
}

impl ToolbarIconSize {
    pub fn px(self) -> f32 {
        match self {
            Self::Small24 => 22.0,
            Self::Medium36 => 30.0,
            Self::Large48 => 38.0,
        }
    }
}

/// Complete persistent user settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ui_language: UiLanguage,
    pub theme: ThemeId,
    pub font_size: f32,
    pub tab_width: usize,
    pub replace_tab_with_spaces: bool,
    pub auto_indent: bool,
    pub auto_close_brackets: bool,
    pub enable_autocomplete: bool,
    pub watch_external_changes: bool,
    pub auto_check_updates: bool,
    pub skipped_update_version: Option<String>,
    pub last_update_check_unix: u64,
    pub word_wrap: bool,
    pub show_spaces: bool,
    pub show_eol: bool,
    pub show_indent_guide: bool,
    pub show_toolbar: bool,
    pub show_file_list: bool,
    pub show_folder_tree: bool,
    pub show_web_addr: bool,
    pub icon_size: ToolbarIconSize,
    pub big_file_threshold_mb: u64,
    pub restore_last_session: bool,
    pub clear_recent_on_close: bool,
    pub auto_save_enabled: bool,
    pub auto_save_interval_secs: u64,
    pub default_new_lang: String,
    pub last_open_dir: Option<PathBuf>,
    pub workspace_folder: Option<PathBuf>,
    pub recent_files: Vec<PathBuf>,
    pub recent_compares: Vec<(PathBuf, PathBuf)>,
    pub find_history: Vec<String>,
    pub replace_history: Vec<String>,
    pub custom_ext_overrides: HashMap<String, String>,
    pub user_languages: Vec<UserDefinedLanguage>,
    pub saved_macros: Vec<SavedMacro>,
    pub shortcuts: ShortcutManager,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ui_language: UiLanguage::Chinese,
            theme: ThemeId::Default,
            font_size: 14.0,
            tab_width: 4,
            replace_tab_with_spaces: false,
            auto_indent: true,
            auto_close_brackets: true,
            enable_autocomplete: true,
            watch_external_changes: true,
            auto_check_updates: true,
            skipped_update_version: None,
            last_update_check_unix: 0,
            word_wrap: false,
            show_spaces: false,
            show_eol: false,
            show_indent_guide: true,
            show_toolbar: true,
            show_file_list: false,
            show_folder_tree: false,
            show_web_addr: false,
            icon_size: ToolbarIconSize::Small24,
            big_file_threshold_mb: 100,
            restore_last_session: true,
            clear_recent_on_close: false,
            auto_save_enabled: false,
            auto_save_interval_secs: 60,
            default_new_lang: "txt".into(),
            last_open_dir: None,
            workspace_folder: None,
            recent_files: Vec::new(),
            recent_compares: Vec::new(),
            find_history: Vec::new(),
            replace_history: Vec::new(),
            custom_ext_overrides: HashMap::new(),
            user_languages: Vec::new(),
            saved_macros: Vec::new(),
            shortcuts: ShortcutManager::default(),
        }
    }
}

impl AppConfig {
    /// Standard per-user config directory (`~/.config/notepad-rs` on Linux, AppData on Windows, etc.).
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("notepad-rs")
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    pub fn session_dir() -> PathBuf {
        Self::config_dir().join("session")
    }

    pub fn user_plugins_dir() -> PathBuf {
        Self::config_dir().join("plugins")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> io::Result<Self> {
        let content = fs::read_to_string(path)?;
        toml::from_str(&content).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = toml::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(path, data)
    }

    pub fn push_recent_file(&mut self, path: PathBuf) {
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(20);
    }

    pub fn push_find_history(&mut self, query: String) {
        if query.is_empty() {
            return;
        }
        self.find_history.retain(|q| q != &query);
        self.find_history.insert(0, query);
        self.find_history.truncate(25);
    }

    pub fn push_replace_history(&mut self, repl: String) {
        if repl.is_empty() {
            return;
        }
        self.replace_history.retain(|r| r != &repl);
        self.replace_history.insert(0, repl);
        self.replace_history.truncate(25);
    }
}

/// Snapshot of a single open tab persisted for session / crash recovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTabSession {
    pub title: String,
    pub path: Option<PathBuf>,
    pub language_id: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub dirty_backup_file: Option<PathBuf>,
}

/// Full open-tabs session saved on close or periodic auto-backup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub active_tab: usize,
    pub tabs: Vec<SavedTabSession>,
}

impl SessionSnapshot {
    pub fn save_to_dir(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(dir.join("session.json"), json)
    }

    pub fn load_from_dir(dir: &Path) -> io::Result<Self> {
        let json = fs::read_to_string(dir.join("session.json"))?;
        serde_json::from_str(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn config_and_session_roundtrip() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.toml");
        let mut cfg = AppConfig {
            theme: ThemeId::Monokai,
            tab_width: 2,
            auto_check_updates: false,
            skipped_update_version: Some("0.2.0".into()),
            last_update_check_unix: 1_700_000_000,
            ..Default::default()
        };
        cfg.push_recent_file(PathBuf::from("/tmp/demo.rs"));
        cfg.save_to(&cfg_path).unwrap();

        let loaded = AppConfig::load_from(&cfg_path).unwrap();
        assert_eq!(loaded.theme, ThemeId::Monokai);
        assert_eq!(loaded.tab_width, 2);
        assert!(!loaded.auto_check_updates);
        assert_eq!(loaded.skipped_update_version.as_deref(), Some("0.2.0"));
        assert_eq!(loaded.last_update_check_unix, 1_700_000_000);
        assert_eq!(loaded.recent_files.len(), 1);

        let snap = SessionSnapshot {
            active_tab: 0,
            tabs: vec![SavedTabSession {
                title: "New 1".into(),
                path: None,
                language_id: "rust".into(),
                encoding: TextEncoding::Utf8,
                line_ending: LineEnding::Lf,
                cursor_line: 3,
                cursor_col: 5,
                dirty_backup_file: None,
            }],
        };
        snap.save_to_dir(dir.path()).unwrap();
        let loaded_snap = SessionSnapshot::load_from_dir(dir.path()).unwrap();
        assert_eq!(loaded_snap.tabs.len(), 1);
        assert_eq!(loaded_snap.tabs[0].cursor_line, 3);
    }
}
