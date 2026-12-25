//! Built-in File Diff and Directory Compare engine (1:1 with Notepad-- CCompare):
//! - Side-by-side aligned line diff + character-level inline highlights
//! - Whitespace rules, blank-line matching, similarity threshold
//! - Left <-> Right hunk synchronization
//! - Recursive Directory Compare with regex filter, copy/sync, and unique-file deletion

pub mod dir_diff;
pub mod file_diff;

pub use dir_diff::{
    compare_directories, compare_directories_with_progress, copy_entry_left_to_right,
    copy_entry_right_to_left, delete_unique_entries, DirCompareOptions, DirDiffEntry,
    DirDiffSummary, DirEntryStatus,
};
pub use file_diff::{
    diff_texts, sync_hunk_left_to_right, sync_hunk_right_to_left, AlignedDiffRow, DiffHunk,
    DiffRowKind, FileDiffResult, FileDiffRules, InlineSegment, WhitespaceRule,
    MAX_INLINE_DIFF_CHARS,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DiffError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid regex: {0}")]
    Regex(#[from] regex::Error),
    #[error("Operation cancelled")]
    Cancelled,
}
