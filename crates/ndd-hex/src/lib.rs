//! Binary / Hex viewer, byte-level editor with undo/redo, paginated mmap
//! support for large files (>1 MB), hex/ASCII search, and binary range comparison.

use memmap2::Mmap;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Files <= 1 MB load fully into memory; larger files use paginated mmap (matches Notepad--).
pub const FULL_LOAD_LIMIT: u64 = 1_024_000;
pub const DEFAULT_BYTES_PER_ROW: usize = 16;
pub const DEFAULT_ROWS_PER_PAGE: usize = 64;

#[derive(Debug, Error)]
pub enum HexError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Invalid hex string: {0}")]
    InvalidHex(String),
}

#[derive(Debug, Clone, Copy)]
struct ByteEdit {
    offset: u64,
    old_val: u8,
    new_val: u8,
}

/// Formatted single row of hex view.
#[derive(Debug, Clone)]
pub struct HexRow {
    pub offset: u64,
    pub bytes: Vec<(u8, bool /* modified */)>,
}

/// Binary file viewer and in-place / save-as byte editor.
pub struct HexDocument {
    pub path: Option<PathBuf>,
    pub title: String,
    pub file_size: u64,
    pub bytes_per_row: usize,
    pub rows_per_page: usize,
    pub page_offset: u64,
    pub cursor_offset: u64,
    pub is_full_load: bool,
    full_buf: Vec<u8>,
    mmap: Option<Mmap>,
    patches: BTreeMap<u64, u8>,
    undo_stack: Vec<ByteEdit>,
    redo_stack: Vec<ByteEdit>,
}

impl HexDocument {
    pub fn open_file(path: impl AsRef<Path>) -> Result<Self, HexError> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        let file_size = file.metadata()?.len();
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());

        if file_size <= FULL_LOAD_LIMIT {
            let full_buf = fs::read(&path)?;
            Ok(Self {
                path: Some(path),
                title,
                file_size,
                bytes_per_row: DEFAULT_BYTES_PER_ROW,
                rows_per_page: DEFAULT_ROWS_PER_PAGE,
                page_offset: 0,
                cursor_offset: 0,
                is_full_load: true,
                full_buf,
                mmap: None,
                patches: BTreeMap::new(),
                undo_stack: Vec::new(),
                redo_stack: Vec::new(),
            })
        } else {
            #[allow(unsafe_code)]
            let mmap = Some(unsafe { Mmap::map(&file)? });
            Ok(Self {
                path: Some(path),
                title,
                file_size,
                bytes_per_row: DEFAULT_BYTES_PER_ROW,
                rows_per_page: DEFAULT_ROWS_PER_PAGE,
                page_offset: 0,
                cursor_offset: 0,
                is_full_load: false,
                full_buf: Vec::new(),
                mmap,
                patches: BTreeMap::new(),
                undo_stack: Vec::new(),
                redo_stack: Vec::new(),
            })
        }
    }

    pub fn from_bytes(title: impl Into<String>, bytes: Vec<u8>) -> Self {
        let file_size = bytes.len() as u64;
        Self {
            path: None,
            title: title.into(),
            file_size,
            bytes_per_row: DEFAULT_BYTES_PER_ROW,
            rows_per_page: DEFAULT_ROWS_PER_PAGE,
            page_offset: 0,
            cursor_offset: 0,
            is_full_load: true,
            full_buf: bytes,
            mmap: None,
            patches: BTreeMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn page_size_bytes(&self) -> u64 {
        (self.bytes_per_row * self.rows_per_page) as u64
    }

    pub fn is_modified(&self) -> bool {
        !self.patches.is_empty()
    }

    pub fn raw_byte(&self, offset: u64) -> Option<u8> {
        if offset >= self.file_size {
            return None;
        }
        if self.is_full_load {
            self.full_buf.get(offset as usize).copied()
        } else {
            self.mmap.as_ref()?.get(offset as usize).copied()
        }
    }

    pub fn byte_at(&self, offset: u64) -> Option<u8> {
        if offset >= self.file_size {
            return None;
        }
        if let Some(&patched) = self.patches.get(&offset) {
            return Some(patched);
        }
        self.raw_byte(offset)
    }

    /// Modify a single byte at `offset` (undoable).
    pub fn set_byte(&mut self, offset: u64, new_val: u8) -> bool {
        let Some(old_val) = self.byte_at(offset) else {
            return false;
        };
        if old_val == new_val {
            return false;
        }
        if self.raw_byte(offset) == Some(new_val) {
            self.patches.remove(&offset);
        } else {
            self.patches.insert(offset, new_val);
        }
        self.undo_stack.push(ByteEdit {
            offset,
            old_val,
            new_val,
        });
        self.redo_stack.clear();
        self.cursor_offset = offset;
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo_stack.pop() else {
            return false;
        };
        if self.raw_byte(edit.offset) == Some(edit.old_val) {
            self.patches.remove(&edit.offset);
        } else {
            self.patches.insert(edit.offset, edit.old_val);
        }
        self.cursor_offset = edit.offset;
        self.redo_stack.push(edit);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo_stack.pop() else {
            return false;
        };
        if self.raw_byte(edit.offset) == Some(edit.new_val) {
            self.patches.remove(&edit.offset);
        } else {
            self.patches.insert(edit.offset, edit.new_val);
        }
        self.cursor_offset = edit.offset;
        self.undo_stack.push(edit);
        true
    }

    pub fn next_page(&mut self) -> bool {
        let step = self.page_size_bytes();
        if self.page_offset + step < self.file_size {
            self.page_offset += step;
            self.cursor_offset = self.page_offset;
            true
        } else {
            false
        }
    }

    pub fn prev_page(&mut self) -> bool {
        if self.page_offset == 0 {
            return false;
        }
        let step = self.page_size_bytes();
        self.page_offset = self.page_offset.saturating_sub(step);
        self.cursor_offset = self.page_offset;
        true
    }

    /// Jump to an arbitrary byte address (aligned to row boundary for display).
    pub fn goto_address(&mut self, addr: u64) {
        if self.file_size == 0 {
            self.page_offset = 0;
            self.cursor_offset = 0;
            return;
        }
        let clamped = addr.min(self.file_size - 1);
        self.cursor_offset = clamped;
        let row_bytes = self.bytes_per_row.max(1) as u64;
        self.page_offset = (clamped / row_bytes) * row_bytes;
    }

    /// Read rows visible on the current page.
    pub fn visible_rows(&self) -> Vec<HexRow> {
        let bpr = self.bytes_per_row.max(1);
        let mut rows = Vec::with_capacity(self.rows_per_page);
        let start = if self.is_full_load && self.file_size <= 64 * 1024 {
            0
        } else {
            self.page_offset
        };
        let max_rows = if self.is_full_load && self.file_size <= 64 * 1024 {
            (self.file_size as usize).div_ceil(bpr)
        } else {
            self.rows_per_page
        };

        for r in 0..max_rows {
            let row_off = start + (r * bpr) as u64;
            if row_off >= self.file_size {
                break;
            }
            let mut bytes = Vec::with_capacity(bpr);
            for c in 0..bpr {
                let off = row_off + c as u64;
                if let Some(b) = self.byte_at(off) {
                    bytes.push((b, self.patches.contains_key(&off)));
                } else {
                    break;
                }
            }
            rows.push(HexRow {
                offset: row_off,
                bytes,
            });
        }
        rows
    }

    /// Search for a raw byte pattern starting at `from_offset`.
    pub fn search_bytes(&self, needle: &[u8], from_offset: u64) -> Option<u64> {
        if needle.is_empty() || self.file_size < needle.len() as u64 {
            return None;
        }
        let end_limit = self.file_size - needle.len() as u64;
        for start in from_offset..=end_limit {
            let mut matched = true;
            for (i, &want) in needle.iter().enumerate() {
                if self.byte_at(start + i as u64) != Some(want) {
                    matched = false;
                    break;
                }
            }
            if matched {
                return Some(start);
            }
        }
        None
    }

    /// Persist patched bytes back to disk (in-place for mmap files or full write for small files).
    pub fn save(&mut self) -> Result<(), HexError> {
        let Some(path) = self.path.clone() else {
            return Err(HexError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "No target file path",
            )));
        };
        if self.is_full_load {
            for (&off, &val) in &self.patches {
                if let Some(slot) = self.full_buf.get_mut(off as usize) {
                    *slot = val;
                }
            }
            fs::write(&path, &self.full_buf)?;
        } else {
            // Drop mmap before writing on Windows/Linux cleanliness, apply patches, re-mmap.
            self.mmap = None;
            {
                let mut f = OpenOptions::new().read(true).write(true).open(&path)?;
                for (&off, &val) in &self.patches {
                    f.seek(SeekFrom::Start(off))?;
                    f.write_all(&[val])?;
                }
                f.flush()?;
            }
            let f = File::open(&path)?;
            #[allow(unsafe_code)]
            {
                self.mmap = Some(unsafe { Mmap::map(&f)? });
            }
        }
        self.patches.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(())
    }
}

/// Parse space-separated hex string (e.g. `"4D 5A 90 00"` or `"4d5a"`) into bytes.
pub fn parse_hex_pattern(input: &str) -> Result<Vec<u8>, HexError> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = cleaned.as_bytes();
    if bytes.is_empty() || (bytes.len() & 1) != 0 {
        return Err(HexError::InvalidHex(input.to_owned()));
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for idx in (0..bytes.len()).step_by(2) {
        let s = std::str::from_utf8(&bytes[idx..idx + 2])
            .map_err(|_| HexError::InvalidHex(input.to_owned()))?;
        let b = u8::from_str_radix(s, 16).map_err(|_| HexError::InvalidHex(input.to_owned()))?;
        out.push(b);
    }
    Ok(out)
}

/// Row in a side-by-side binary comparison.
#[derive(Debug, Clone)]
pub struct BinaryDiffRow {
    pub offset: u64,
    pub left: Vec<Option<u8>>,
    pub right: Vec<Option<u8>>,
    pub differs: Vec<bool>,
    pub row_has_diff: bool,
}

#[derive(Debug, Clone)]
pub struct BinaryDiffResult {
    pub rows: Vec<BinaryDiffRow>,
    pub total_diff_bytes: usize,
    pub diff_row_indices: Vec<usize>,
    pub left_size: u64,
    pub right_size: u64,
}

/// Compare two binary files across `[range_start .. range_start + max_bytes]` (matches Notepad-- BinCompare + HexCmpRangeWin).
pub fn compare_binary_files(
    left_path: impl AsRef<Path>,
    right_path: impl AsRef<Path>,
    range_start: u64,
    max_bytes: usize,
) -> Result<BinaryDiffResult, HexError> {
    let left = HexDocument::open_file(left_path)?;
    let right = HexDocument::open_file(right_path)?;
    Ok(compare_binary_docs(&left, &right, range_start, max_bytes))
}

pub fn compare_binary_docs(
    left: &HexDocument,
    right: &HexDocument,
    range_start: u64,
    max_bytes: usize,
) -> BinaryDiffResult {
    let max_size = left.file_size.max(right.file_size);
    let end = (range_start + max_bytes as u64).min(max_size);
    let bpr = 16usize;
    let mut rows = Vec::new();
    let mut diff_row_indices = Vec::new();
    let mut total_diff_bytes = 0usize;

    let mut off = range_start;
    while off < end {
        let mut lvec = Vec::with_capacity(bpr);
        let mut rvec = Vec::with_capacity(bpr);
        let mut dvec = Vec::with_capacity(bpr);
        let mut row_diff = false;
        for c in 0..bpr {
            let cur = off + c as u64;
            if cur >= end {
                break;
            }
            let lb = left.byte_at(cur);
            let rb = right.byte_at(cur);
            let diff = lb != rb;
            if diff {
                row_diff = true;
                total_diff_bytes += 1;
            }
            lvec.push(lb);
            rvec.push(rb);
            dvec.push(diff);
        }
        if row_diff {
            diff_row_indices.push(rows.len());
        }
        rows.push(BinaryDiffRow {
            offset: off,
            left: lvec,
            right: rvec,
            differs: dvec,
            row_has_diff: row_diff,
        });
        off += bpr as u64;
    }

    BinaryDiffResult {
        rows,
        total_diff_bytes,
        diff_row_indices,
        left_size: left.file_size,
        right_size: right.file_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn hex_edit_undo_search_save_and_diff() {
        let tmp = NamedTempFile::new().unwrap();
        fs::write(tmp.path(), b"HELLO_NOTEPAD_RS").unwrap();

        let mut hex = HexDocument::open_file(tmp.path()).unwrap();
        assert_eq!(hex.search_bytes(b"NOTE", 0), Some(6));
        assert!(hex.set_byte(0, b'J'));
        assert!(hex.is_modified());
        assert_eq!(hex.byte_at(0), Some(b'J'));
        assert!(hex.undo());
        assert_eq!(hex.byte_at(0), Some(b'H'));
        assert!(hex.redo());
        hex.save().unwrap();
        assert_eq!(fs::read(tmp.path()).unwrap(), b"JELLO_NOTEPAD_RS");

        let right = HexDocument::from_bytes("r", b"HELLO_NOTEPAD_RS".to_vec());
        let diff = compare_binary_docs(&hex, &right, 0, 64);
        assert_eq!(diff.total_diff_bytes, 1);
        assert_eq!(diff.diff_row_indices, vec![0]);
    }
}
