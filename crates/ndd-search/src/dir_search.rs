//! Parallel Find-in-Files and Replace-in-Files engine matching Notepad--'s
//! `Find In Dir` tab (skip dirs, file types, filename regex, skip child dirs,
//! skip hidden, skip binary, max file size MB).

use crate::engine::{find_all, replace_all_in_text, SearchError, SearchMatch, SearchOptions};
use ndd_core::{
    apply_line_ending, decode_bytes, detect_encoding, detect_line_ending, encode_str,
    normalize_to_lf,
};
use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectorySearchOptions {
    pub root_dir: PathBuf,
    pub search: SearchOptions,
    pub skip_dirs: Vec<String>,
    pub file_types: Vec<String>,
    pub filename_regex: Option<String>,
    pub skip_child_dirs: bool,
    pub skip_hidden: bool,
    pub skip_binary: bool,
    pub max_file_size_mb: Option<u64>,
}

impl Default for DirectorySearchOptions {
    fn default() -> Self {
        Self {
            root_dir: PathBuf::new(),
            search: SearchOptions::default(),
            skip_dirs: vec![".git".into(), "target".into(), "node_modules".into()],
            file_types: Vec::new(),
            filename_regex: None,
            skip_child_dirs: false,
            skip_hidden: true,
            skip_binary: true,
            max_file_size_mb: Some(50),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileSearchResult {
    pub path: PathBuf,
    pub matches: Vec<SearchMatch>,
}

#[derive(Debug, Clone, Default)]
pub struct DirReplaceSummary {
    pub files_scanned: usize,
    pub files_modified: usize,
    pub total_replacements: usize,
    pub modified_paths: Vec<PathBuf>,
}

fn collect_candidate_files(opts: &DirectorySearchOptions) -> Result<Vec<PathBuf>, SearchError> {
    let fname_re = match &opts.filename_regex {
        Some(pat) if !pat.trim().is_empty() => Some(Regex::new(pat.trim())?),
        _ => None,
    };

    let max_bytes = opts
        .max_file_size_mb
        .map(|mb| mb.saturating_mul(1024 * 1024));
    let mut walker = WalkDir::new(&opts.root_dir);
    if opts.skip_child_dirs {
        walker = walker.max_depth(1);
    }

    let normalized_exts: Vec<String> = opts
        .file_types
        .iter()
        .flat_map(|s| s.split([';', ',', ' ']))
        .map(|s| {
            s.trim()
                .trim_start_matches('*')
                .trim_start_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();

    let mut files = Vec::new();
    let iter = walker.into_iter().filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        let name = entry.file_name().to_string_lossy();
        if opts.skip_hidden && name.starts_with('.') {
            return false;
        }
        if entry.file_type().is_dir() && opts.skip_dirs.iter().any(|d| d == name.as_ref()) {
            return false;
        }
        true
    });

    for entry in iter.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if let Some(limit) = max_bytes {
            if let Ok(meta) = entry.metadata() {
                if meta.len() > limit {
                    continue;
                }
            }
        }
        if !normalized_exts.is_empty() {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !normalized_exts.iter().any(|wanted| wanted == &ext) {
                continue;
            }
        }
        if let Some(ref re) = fname_re {
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            if !re.is_match(&fname) {
                continue;
            }
        }
        files.push(path.to_path_buf());
    }
    Ok(files)
}

/// Parallel search across all matching files in `opts.root_dir`.
pub fn find_in_directory(
    opts: &DirectorySearchOptions,
) -> Result<Vec<FileSearchResult>, SearchError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    let total = AtomicUsize::new(0);
    find_in_directory_with_progress(opts, &cancel, &progress, &total)
}

/// Cancellable parallel search across all matching files in `opts.root_dir`, reporting
/// per-file progress via `progress`/`total`.
pub fn find_in_directory_with_progress(
    opts: &DirectorySearchOptions,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
    total: &AtomicUsize,
) -> Result<Vec<FileSearchResult>, SearchError> {
    // Validate search query upfront before scanning files.
    let _ = crate::engine::build_regex(&opts.search)?;
    let files = collect_candidate_files(opts)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(SearchError::Cancelled);
    }
    total.store(files.len(), Ordering::Relaxed);

    let mut results: Vec<FileSearchResult> = files
        .par_iter()
        .filter_map(|path| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let hit = search_single_file(path, opts);
            progress.fetch_add(1, Ordering::Relaxed);
            hit
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return Err(SearchError::Cancelled);
    }
    results.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(results)
}

fn search_single_file(path: &Path, opts: &DirectorySearchOptions) -> Option<FileSearchResult> {
    let bytes = fs::read(path).ok()?;
    let det = detect_encoding(&bytes);
    if opts.skip_binary && det.is_likely_binary {
        return None;
    }
    let decoded = decode_bytes(&bytes, det.encoding);
    let normalized = normalize_to_lf(&decoded);
    let matches = find_all(&normalized, &opts.search).ok()?;
    if matches.is_empty() {
        None
    } else {
        Some(FileSearchResult {
            path: path.to_path_buf(),
            matches,
        })
    }
}

/// Parallel replace across all matching files in `opts.root_dir`, preserving original
/// file encoding and line endings.
pub fn replace_in_directory(
    opts: &DirectorySearchOptions,
) -> Result<DirReplaceSummary, SearchError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    let total = AtomicUsize::new(0);
    replace_in_directory_with_progress(opts, &cancel, &progress, &total)
}

/// Cancellable parallel replace across all matching files in `opts.root_dir`, reporting
/// progress via `progress`/`total`.
pub fn replace_in_directory_with_progress(
    opts: &DirectorySearchOptions,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
    total: &AtomicUsize,
) -> Result<DirReplaceSummary, SearchError> {
    let _ = crate::engine::build_regex(&opts.search)?;
    let files = collect_candidate_files(opts)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(SearchError::Cancelled);
    }
    let files_scanned = files.len();
    total.store(files_scanned, Ordering::Relaxed);

    let per_file: Vec<(PathBuf, usize)> = files
        .par_iter()
        .filter_map(|path| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let res = (|| {
                let bytes = fs::read(path).ok()?;
                let det = detect_encoding(&bytes);
                if opts.skip_binary && det.is_likely_binary {
                    return None;
                }
                let decoded = decode_bytes(&bytes, det.encoding);
                let eol = detect_line_ending(&decoded);
                let normalized = normalize_to_lf(&decoded);
                let (replaced, count) = replace_all_in_text(&normalized, &opts.search).ok()?;
                if count == 0 {
                    return None;
                }
                let restored = apply_line_ending(&replaced, eol);
                let out_bytes = encode_str(&restored, det.encoding);
                fs::write(path, out_bytes).ok()?;
                Some((path.clone(), count))
            })();
            progress.fetch_add(1, Ordering::Relaxed);
            res
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return Err(SearchError::Cancelled);
    }
    let mut summary = DirReplaceSummary {
        files_scanned,
        ..Default::default()
    };
    for (p, count) in per_file {
        summary.files_modified += 1;
        summary.total_replacements += count;
        summary.modified_paths.push(p);
    }
    summary.modified_paths.sort();
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn dir_find_and_replace_filters() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a.rs"), "let foo = 1;\nlet bar = foo;").unwrap();
        fs::write(dir.path().join("b.txt"), "foo in txt").unwrap();
        fs::write(dir.path().join("bin.dat"), b"\x00\x01foo\x00").unwrap();
        fs::create_dir(dir.path().join("skipme")).unwrap();
        fs::write(dir.path().join("skipme/c.rs"), "foo in skipped").unwrap();

        let opts = DirectorySearchOptions {
            root_dir: dir.path().to_path_buf(),
            search: SearchOptions {
                query: "foo".into(),
                replace: "baz".into(),
                ..Default::default()
            },
            skip_dirs: vec!["skipme".into()],
            file_types: vec!["*.rs".into()],
            ..Default::default()
        };

        let found = find_in_directory(&opts).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].matches.len(), 2);

        let summary = replace_in_directory(&opts).unwrap();
        assert_eq!(summary.files_modified, 1);
        assert_eq!(summary.total_replacements, 2);
        let updated = fs::read_to_string(dir.path().join("a.rs")).unwrap();
        assert_eq!(updated, "let baz = 1;\nlet bar = baz;");
    }
}
