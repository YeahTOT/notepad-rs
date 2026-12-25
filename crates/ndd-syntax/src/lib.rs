//! Syntax highlighting, 65+ Notepad-- language definitions, user-defined languages,
//! 18 authentic Notepad-- themes with import/export, brace matching, and code folding.

pub mod highlight;
pub mod languages;
pub mod themes;

pub use highlight::{
    compute_fold_regions, find_matching_brace, render_document_html, DocumentSyntaxCache,
    FoldRegion, HighlightSpan, LineParseState, SyntaxEngine, TokenKind,
};
pub use languages::{LanguageCatalog, LanguageSpec, UserDefinedLanguage, UserLangMother};
pub use themes::{RgbColor, Theme, ThemeId, ThemePalette};
