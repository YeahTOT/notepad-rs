//! Recursive directory comparison (matching Notepad-- CompareDirs + v3.9.3 regex filter
//! and recursive unique-file deletion).

use crate::DiffError;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirCompareOptions {
    pub filename_regex: Option<String>,
    pub recursive: bool,
    pub ignore_hidden: bool,
    pub skip_dirs: Vec<String>,
}

impl Default for DirCompareOptions {
    fn default() -> Self {
        Self {
            filename_regex: None,
            recursive: true,
            ignore_hidden: true,
            skip_dirs: vec![".git".into(), "target".into(), "node_modules".into()],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirEntryStatus {
    Equal,
    Different,
    LeftOnly,
    RightOnly,
}

#[derive(Debug, Clone)]
pub struct DirDiffEntry {
    pub relative_path: PathBuf,
    pub is_dir: bool,
    pub status: DirEntryStatus,
    pub left_size: Option<u64>,
    pub right_size: Option<u64>,
    pub left_path: PathBuf,
    pub right_path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct DirDiffSummary {
    pub entries: Vec<DirDiffEntry>,
    pub equal_count: usize,
    pub different_count: usize,
    pub left_only_count: usize,
    pub right_only_count: usize,
}

fn scan_side(
    root: &Path,
    opts: &DirCompareOptions,
    fname_re: Option<&Regex>,
) -> Result<BTreeMap<PathBuf, (bool, u64)>, DiffError> {
    let mut map = BTreeMap::new();
    let mut walker = WalkDir::new(root);
    if !opts.recursive {
        walker = walker.max_depth(1);
    }
    let iter = walker.into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        if opts.ignore_hidden && name.starts_with('.') {
            return false;
        }
        if e.file_type().is_dir() && opts.skip_dirs.iter().any(|s| s == name.as_ref()) {
            return false;
        }
        true
    });

    for entry in iter.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let is_dir = entry.file_type().is_dir();
        if !is_dir {
            if let Some(re) = fname_re {
                let fname = entry.file_name().to_string_lossy();
                if !re.is_match(&fname) {
                    continue;
                }
            }
        }
        if let Ok(rel) = entry.path().strip_prefix(root) {
            let size = if is_dir {
                0
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            };
            map.insert(rel.to_path_buf(), (is_dir, size));
        }
    }
    Ok(map)
}

fn files_identical(a: &Path, b: &Path, cancel: &AtomicBool) -> bool {
    let Ok(ma) = fs::metadata(a) else {
        return false;
    };
    let Ok(mb) = fs::metadata(b) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    if ma.len() == 0 {
        return true;
    }
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let mut buf_a = [0u8; 64 * 1024];
    let mut buf_b = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let na = match fa.read(&mut buf_a) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match fb.read(&mut buf_b) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if buf_a[..na] != buf_b[..nb] {
            return false;
        }
    }
}

/// Compare two directory trees recursively and classify every entry.
pub fn compare_directories(
    left_root: impl AsRef<Path>,
    right_root: impl AsRef<Path>,
    opts: &DirCompareOptions,
) -> Result<DirDiffSummary, DiffError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicUsize::new(0);
    let total = AtomicUsize::new(0);
    compare_directories_with_progress(left_root, right_root, opts, &cancel, &progress, &total)
}

/// Cancellable recursive directory comparison using constant-memory 64 KiB streaming file compare.
pub fn compare_directories_with_progress(
    left_root: impl AsRef<Path>,
    right_root: impl AsRef<Path>,
    opts: &DirCompareOptions,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
    total: &AtomicUsize,
) -> Result<DirDiffSummary, DiffError> {
    let left_root = left_root.as_ref();
    let right_root = right_root.as_ref();
    let fname_re = match &opts.filename_regex {
        Some(pat) if !pat.trim().is_empty() => Some(Regex::new(pat.trim())?),
        _ => None,
    };

    if cancel.load(Ordering::Relaxed) {
        return Err(DiffError::Cancelled);
    }
    let left_map = scan_side(left_root, opts, fname_re.as_ref())?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DiffError::Cancelled);
    }
    let right_map = scan_side(right_root, opts, fname_re.as_ref())?;

    let mut all_keys: Vec<PathBuf> = left_map.keys().chain(right_map.keys()).cloned().collect();
    all_keys.sort();
    all_keys.dedup();
    total.store(all_keys.len(), Ordering::Relaxed);

    let mut summary = DirDiffSummary::default();
    for (idx, rel) in all_keys.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(DiffError::Cancelled);
        }
        let lp = left_root.join(&rel);
        let rp = right_root.join(&rel);
        match (left_map.get(&rel), right_map.get(&rel)) {
            (Some(&(ldir, lsz)), Some(&(rdir, rsz))) => {
                let is_dir = ldir && rdir;
                let status = if is_dir {
                    DirEntryStatus::Equal
                } else if ldir != rdir || !files_identical(&lp, &rp, cancel) {
                    DirEntryStatus::Different
                } else {
                    DirEntryStatus::Equal
                };
                match status {
                    DirEntryStatus::Equal => summary.equal_count += 1,
                    DirEntryStatus::Different => summary.different_count += 1,
                    _ => {}
                }
                summary.entries.push(DirDiffEntry {
                    relative_path: rel,
                    is_dir,
                    status,
                    left_size: if ldir { None } else { Some(lsz) },
                    right_size: if rdir { None } else { Some(rsz) },
                    left_path: lp,
                    right_path: rp,
                });
            }
            (Some(&(ldir, lsz)), None) => {
                summary.left_only_count += 1;
                summary.entries.push(DirDiffEntry {
                    relative_path: rel,
                    is_dir: ldir,
                    status: DirEntryStatus::LeftOnly,
                    left_size: if ldir { None } else { Some(lsz) },
                    right_size: None,
                    left_path: lp,
                    right_path: rp,
                });
            }
            (None, Some(&(rdir, rsz))) => {
                summary.right_only_count += 1;
                summary.entries.push(DirDiffEntry {
                    relative_path: rel,
                    is_dir: rdir,
                    status: DirEntryStatus::RightOnly,
                    left_size: None,
                    right_size: if rdir { None } else { Some(rsz) },
                    left_path: lp,
                    right_path: rp,
                });
            }
            (None, None) => {}
        }
        progress.store(idx + 1, Ordering::Relaxed);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DiffError::Cancelled);
    }
    Ok(summary)
}

/// Copy a file or directory entry from Left to Right.
pub fn copy_entry_left_to_right(entry: &DirDiffEntry) -> Result<(), DiffError> {
    copy_path_recursive(&entry.left_path, &entry.right_path)
}

/// Copy a file or directory entry from Right to Left.
pub fn copy_entry_right_to_left(entry: &DirDiffEntry) -> Result<(), DiffError> {
    copy_path_recursive(&entry.right_path, &entry.left_path)
}

/// Delete all entries unique to one side (`delete_left_only = true` deletes `LeftOnly`, else `RightOnly`).
pub fn delete_unique_entries(
    entries: &[DirDiffEntry],
    delete_left_only: bool,
) -> Result<usize, DiffError> {
    let target_status = if delete_left_only {
        DirEntryStatus::LeftOnly
    } else {
        DirEntryStatus::RightOnly
    };
    // Delete deepest paths first so child files are removed cleanly before parent dirs.
    let mut targets: Vec<&DirDiffEntry> = entries
        .iter()
        .filter(|e| e.status == target_status)
        .collect();
    targets.sort_by_key(|b| std::cmp::Reverse(b.relative_path.components().count()));

    let mut removed = 0usize;
    for entry in targets {
        let p = if delete_left_only {
            &entry.left_path
        } else {
            &entry.right_path
        };
        if p.exists() {
            if p.is_dir() {
                fs::remove_dir_all(p)?;
            } else {
                fs::remove_file(p)?;
            }
            removed += 1;
        }
    }
    Ok(removed)
}

fn copy_path_recursive(src: &Path, dst: &Path) -> Result<(), DiffError> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in WalkDir::new(src).into_iter().flatten() {
            let rel = entry.path().strip_prefix(src).unwrap_or(entry.path());
            if rel.as_os_str().is_empty() {
                continue;
            }
            let target = dst.join(rel);
            if entry.file_type().is_dir() {
                fs::create_dir_all(&target)?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(entry.path(), &target)?;
            }
        }
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn dir_compare_sync_and_delete_unique() {
        let left = tempdir().unwrap();
        let right = tempdir().unwrap();
        fs::write(left.path().join("same.txt"), "hello").unwrap();
        fs::write(right.path().join("same.txt"), "hello").unwrap();
        fs::write(left.path().join("diff.txt"), "v1").unwrap();
        fs::write(right.path().join("diff.txt"), "v2").unwrap();
        fs::write(left.path().join("only_l.txt"), "L").unwrap();
        fs::write(right.path().join("only_r.txt"), "R").unwrap();

        let sum =
            compare_directories(left.path(), right.path(), &DirCompareOptions::default()).unwrap();
        assert_eq!(sum.equal_count, 1);
        assert_eq!(sum.different_count, 1);
        assert_eq!(sum.left_only_count, 1);
        assert_eq!(sum.right_only_count, 1);

        let removed = delete_unique_entries(&sum.entries, true).unwrap();
        assert_eq!(removed, 1);
        assert!(!left.path().join("only_l.txt").exists());
    }
}
