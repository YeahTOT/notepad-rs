//! Persistent configuration, session crash-recovery, customizable shortcuts,
//! and Chinese / English / Russian i18n matching Notepad--.

pub mod i18n;
pub mod settings;
pub mod shortcuts;
pub mod single_instance;

pub use i18n::{I18n, UiLanguage};
pub use settings::{AppConfig, SavedTabSession, SessionSnapshot, ToolbarIconSize};
pub use shortcuts::{KeyCombo, ShortcutAction, ShortcutBinding, ShortcutManager};
pub use single_instance::{
    try_send_to_existing_instance, SingleInstanceMessage, SingleInstanceServer,
};
