//! Search, replace, mark, batch find/replace, and parallel directory search
//! engine with 1:1 parity to Notepad--'s Find/Replace/Find-in-Dir/Mark/BatchFind.

pub mod batch;
pub mod dir_search;
pub mod engine;

pub use batch::{
    batch_find, batch_mark, batch_replace, export_batch_pairs, import_batch_pairs, BatchMatch,
};
pub use dir_search::{
    find_in_directory, find_in_directory_with_progress, replace_in_directory,
    replace_in_directory_with_progress, DirReplaceSummary, DirectorySearchOptions,
    FileSearchResult,
};
pub use engine::{
    apply_preserve_case, build_regex, count_matches, count_matches_in_document, expand_extended,
    find_all, find_all_in_document, find_next, find_next_in_document, replace_all_in_document,
    replace_all_in_text, replace_single_in_document, SearchError, SearchMatch, SearchMode,
    SearchOptions,
};
