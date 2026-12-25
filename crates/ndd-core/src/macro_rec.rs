//! Macro recording, playback, and serialization matching Notepad-- v3.7's macro feature.

use crate::transforms::CaseMode;
use serde::{Deserialize, Serialize};

/// Discrete editor command recorded in a macro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroAction {
    InsertText(String),
    Backspace,
    DeleteForward,
    Newline,
    Tab,
    MoveLeft { extend: bool },
    MoveRight { extend: bool },
    MoveUp { extend: bool },
    MoveDown { extend: bool },
    MoveLineStart { extend: bool },
    MoveLineEnd { extend: bool },
    SelectAll,
    DuplicateLine,
    DeleteCurrentLine,
    MoveLineUp,
    MoveLineDown,
    ConvertCase(CaseMode),
    ToggleLineComment(String),
    Copy,
    Cut,
    Paste,
}

/// Named, persisted macro sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedMacro {
    pub name: String,
    pub actions: Vec<MacroAction>,
}

/// Stateful macro recorder & library.
#[derive(Debug, Default, Clone)]
pub struct MacroRecorder {
    recording: bool,
    current: Vec<MacroAction>,
    last_recorded: Vec<MacroAction>,
    saved: Vec<SavedMacro>,
}

impl MacroRecorder {
    pub fn new(saved: Vec<SavedMacro>) -> Self {
        Self {
            recording: false,
            current: Vec::new(),
            last_recorded: Vec::new(),
            saved,
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }

    pub fn start(&mut self) {
        self.current.clear();
        self.recording = true;
    }

    pub fn stop(&mut self) -> &[MacroAction] {
        self.recording = false;
        if !self.current.is_empty() {
            self.last_recorded = self.current.clone();
        }
        &self.last_recorded
    }

    pub fn record(&mut self, action: MacroAction) {
        if !self.recording {
            return;
        }
        // Coalesce consecutive InsertText actions for cleaner macros.
        if let MacroAction::InsertText(ref s) = action {
            if let Some(MacroAction::InsertText(last)) = self.current.last_mut() {
                last.push_str(s);
                return;
            }
        }
        self.current.push(action);
    }

    pub fn last_actions(&self) -> &[MacroAction] {
        &self.last_recorded
    }

    pub fn saved_macros(&self) -> &[SavedMacro] {
        &self.saved
    }

    pub fn save_last(&mut self, name: impl Into<String>) -> bool {
        if self.last_recorded.is_empty() {
            return false;
        }
        let name = name.into();
        if let Some(existing) = self.saved.iter_mut().find(|m| m.name == name) {
            existing.actions = self.last_recorded.clone();
        } else {
            self.saved.push(SavedMacro {
                name,
                actions: self.last_recorded.clone(),
            });
        }
        true
    }

    pub fn delete_saved(&mut self, name: &str) -> bool {
        let len = self.saved.len();
        self.saved.retain(|m| m.name != name);
        self.saved.len() != len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_coalesce_and_save() {
        let mut rec = MacroRecorder::default();
        rec.start();
        assert!(rec.is_recording());
        rec.record(MacroAction::InsertText("a".into()));
        rec.record(MacroAction::InsertText("b".into()));
        rec.record(MacroAction::Newline);
        let actions = rec.stop().to_vec();
        assert!(!rec.is_recording());
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0], MacroAction::InsertText("ab".into()));
        assert!(rec.save_last("insert_ab"));
        assert_eq!(rec.saved_macros().len(), 1);
    }
}
