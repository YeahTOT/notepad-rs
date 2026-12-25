//! Customizable shortcut key manager matching Notepad--'s `ShortcutKeyMgr`
//! (all 45+ shortcuts, user rebinding, conflict check, and persistence).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

impl KeyCombo {
    pub fn new(ctrl: bool, shift: bool, alt: bool, key: impl Into<String>) -> Self {
        Self {
            ctrl,
            shift,
            alt,
            key: key.into(),
        }
    }

    /// Parse human-readable key string such as `"Ctrl+Shift+D"`, `"F8"`, `"Alt+1"`.
    pub fn parse(spec: &str) -> Option<Self> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return None;
        }
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut key = String::new();
        for part in trimmed.split('+') {
            let p = part.trim();
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" => ctrl = true,
                "shift" => shift = true,
                "alt" | "option" => alt = true,
                _ => key = p.to_owned(),
            }
        }
        if key.is_empty() {
            return None;
        }
        Some(Self {
            ctrl,
            shift,
            alt,
            key,
        })
    }
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(&self.key);
        f.write_str(&parts.join("+"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShortcutAction {
    NewFile,
    OpenFile,
    SaveFile,
    SaveAs,
    SaveAll,
    CloseTab,
    CloseAll,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    DuplicateLine,
    MoveLineUp,
    MoveLineDown,
    ColumnEdit,
    Find,
    FindNext,
    FindPrev,
    Replace,
    FindInDir,
    GotoLine,
    ToggleBookmark,
    NextBookmark,
    PrevBookmark,
    WordHighlight,
    ClearHighlights,
    ZoomIn,
    ZoomOut,
    ToggleWrap,
    ToggleWhitespace,
    ToggleIndentGuide,
    ToggleLineComment,
    AddBlockComment,
    RemoveBlockComment,
    FormatJson,
    FormatXml,
    FoldLevel(u8),
    UnfoldLevel(u8),
    PreHexPage,
    NextHexPage,
    FileCompare,
    DirCompare,
    BinCompare,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub label: String,
    pub combo: Option<KeyCombo>,
    pub modifiable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutManager {
    pub bindings: Vec<ShortcutBinding>,
}

impl Default for ShortcutManager {
    fn default() -> Self {
        let mut list = Vec::new();
        let mut add = |action: ShortcutAction, label: &str, spec: &str, modifiable: bool| {
            list.push(ShortcutBinding {
                action,
                label: label.into(),
                combo: KeyCombo::parse(spec),
                modifiable,
            });
        };

        add(ShortcutAction::NewFile, "New File", "Ctrl+N", true);
        add(ShortcutAction::OpenFile, "Open File", "Ctrl+O", true);
        add(ShortcutAction::SaveFile, "Save File", "Ctrl+S", false);
        add(ShortcutAction::SaveAs, "Save As", "Ctrl+Alt+S", true);
        add(
            ShortcutAction::SaveAll,
            "Save All Files",
            "Ctrl+Shift+S",
            true,
        );
        add(ShortcutAction::CloseTab, "Close Tab", "Ctrl+W", true);
        add(
            ShortcutAction::CloseAll,
            "Close All Tabs",
            "Ctrl+Shift+W",
            true,
        );
        add(ShortcutAction::Undo, "Undo", "Ctrl+Z", false);
        add(ShortcutAction::Redo, "Redo", "Ctrl+Y", false);
        add(ShortcutAction::Cut, "Cut", "Ctrl+X", false);
        add(ShortcutAction::Copy, "Copy", "Ctrl+C", false);
        add(ShortcutAction::Paste, "Paste", "Ctrl+V", false);
        add(ShortcutAction::SelectAll, "Select All", "Ctrl+A", false);
        add(
            ShortcutAction::DuplicateLine,
            "Duplicate Current Line",
            "Ctrl+D",
            true,
        );
        add(
            ShortcutAction::MoveLineUp,
            "Move Line Up",
            "Ctrl+Shift+Up",
            true,
        );
        add(
            ShortcutAction::MoveLineDown,
            "Move Line Down",
            "Ctrl+Shift+Down",
            true,
        );
        add(
            ShortcutAction::ColumnEdit,
            "Column Block Editor",
            "Alt+X",
            true,
        );
        add(ShortcutAction::Find, "Find", "Ctrl+F", false);
        add(ShortcutAction::FindNext, "Find Next", "F3", true);
        add(ShortcutAction::FindPrev, "Find Previous", "F4", true);
        add(ShortcutAction::Replace, "Replace", "Ctrl+H", true);
        add(
            ShortcutAction::FindInDir,
            "Find in Directory",
            "Ctrl+Shift+D",
            true,
        );
        add(
            ShortcutAction::GotoLine,
            "Go to Line / Offset",
            "Ctrl+G",
            true,
        );
        add(
            ShortcutAction::ToggleBookmark,
            "Toggle Bookmark",
            "Ctrl+F2",
            true,
        );
        add(ShortcutAction::NextBookmark, "Next Bookmark", "F2", true);
        add(
            ShortcutAction::PrevBookmark,
            "Previous Bookmark",
            "Shift+F2",
            true,
        );
        add(ShortcutAction::WordHighlight, "Highlight Word", "F8", true);
        add(
            ShortcutAction::ClearHighlights,
            "Clear All Highlights",
            "F7",
            true,
        );
        add(ShortcutAction::ZoomIn, "Zoom In", "Ctrl+=", true);
        add(ShortcutAction::ZoomOut, "Zoom Out", "Ctrl+-", true);
        add(
            ShortcutAction::ToggleWrap,
            "Toggle Word Wrap",
            "Alt+Z",
            true,
        );
        add(
            ShortcutAction::ToggleWhitespace,
            "Toggle Whitespace",
            "",
            true,
        );
        add(
            ShortcutAction::ToggleIndentGuide,
            "Toggle Indent Guide",
            "",
            true,
        );
        add(
            ShortcutAction::ToggleLineComment,
            "Toggle Line Comment",
            "Ctrl+Q",
            true,
        );
        add(
            ShortcutAction::AddBlockComment,
            "Add Block Comment",
            "Ctrl+K",
            true,
        );
        add(
            ShortcutAction::RemoveBlockComment,
            "Remove Block Comment",
            "Ctrl+Shift+K",
            true,
        );
        add(
            ShortcutAction::FormatJson,
            "Format JSON",
            "Ctrl+Alt+J",
            true,
        );
        add(ShortcutAction::FormatXml, "Format XML", "Ctrl+Alt+X", true);
        for level in 1..=8u8 {
            add(
                ShortcutAction::FoldLevel(level),
                &format!("Fold Level {level}"),
                &format!("Alt+{level}"),
                true,
            );
            add(
                ShortcutAction::UnfoldLevel(level),
                &format!("Unfold Level {level}"),
                &format!("Alt+Shift+{level}"),
                true,
            );
        }
        add(
            ShortcutAction::PreHexPage,
            "Previous Hex Page",
            "Alt+PageUp",
            true,
        );
        add(
            ShortcutAction::NextHexPage,
            "Next Hex Page",
            "Alt+PageDown",
            true,
        );
        add(ShortcutAction::FileCompare, "File Compare", "", true);
        add(ShortcutAction::DirCompare, "Directory Compare", "", true);
        add(ShortcutAction::BinCompare, "Binary Compare", "", true);

        Self { bindings: list }
    }
}

impl ShortcutManager {
    pub fn shortcut_text(&self, action: ShortcutAction) -> String {
        self.bindings
            .iter()
            .find(|b| b.action == action)
            .and_then(|b| b.combo.as_ref().map(ToString::to_string))
            .unwrap_or_default()
    }

    /// Rebind an action's shortcut, checking for conflicts against other bindings.
    pub fn rebind(
        &mut self,
        action: ShortcutAction,
        new_combo: Option<KeyCombo>,
    ) -> Result<(), String> {
        if let Some(ref combo) = new_combo {
            if let Some(conflict) = self
                .bindings
                .iter()
                .find(|b| b.action != action && b.combo.as_ref() == Some(combo))
            {
                return Err(format!(
                    "Shortcut '{}' conflicts with '{}'",
                    combo, conflict.label
                ));
            }
        }
        if let Some(binding) = self.bindings.iter_mut().find(|b| b.action == action) {
            if !binding.modifiable {
                return Err(format!("Shortcut '{}' cannot be modified", binding.label));
            }
            binding.combo = new_combo;
        }
        Ok(())
    }

    pub fn lookup_map(&self) -> HashMap<KeyCombo, ShortcutAction> {
        self.bindings
            .iter()
            .filter_map(|b| b.combo.clone().map(|c| (c, b.action)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shortcuts_and_conflict_check() {
        let mut mgr = ShortcutManager::default();
        assert_eq!(mgr.shortcut_text(ShortcutAction::Find), "Ctrl+F");
        assert_eq!(
            mgr.shortcut_text(ShortcutAction::ToggleLineComment),
            "Ctrl+Q"
        );
        assert!(mgr
            .rebind(ShortcutAction::FindNext, KeyCombo::parse("Ctrl+S"))
            .is_err());
        assert!(mgr
            .rebind(ShortcutAction::FindNext, KeyCombo::parse("Ctrl+Alt+F3"))
            .is_ok());
    }
}
