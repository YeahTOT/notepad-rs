//! Core text document, encoding, transformation, formatting, and macro engine
//! for Notepad-- RS.

pub mod document;
pub mod encoding;
pub mod formatter;
pub mod macro_rec;
pub mod transforms;

pub use document::{
    adjust_char_ranges_for_edit, ColumnSelection, Document, EditEvent, ExternalFileChange,
    LineChangeState, MarkStyle, Position, Selection,
};
pub use encoding::{
    apply_line_ending, decode_bytes, detect_encoding, detect_line_ending, encode_str,
    normalize_to_lf, LineEnding, TextEncoding,
};
pub use formatter::{
    detect_urls, format_js, format_json, format_xml, minify_js, minify_json, minify_xml,
    FormatError,
};
pub use macro_rec::{MacroAction, MacroRecorder, SavedMacro};
pub use transforms::{
    convert_case, generate_column_values, CaseMode, ColumnInsertMode, ColumnNumberFormat,
    ColumnNumberSpec, SortMode, SpaceTabMode,
};
