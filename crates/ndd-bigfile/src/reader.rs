//! High-performance mmap-backed big file reader supporting Notepad-- v3.7's tiered open modes:
//! - Normal (<= threshold, default 100 MB)
//! - BigTextIndexed (1 MB line-indexed blocks, O(log B) goto line, dual-scrollbar navigation)
//! - SuperBigStreaming (zero-index offset pagination for 8 GB+ / arbitrary-size files)
//! - HugeLineChunked (fixed-width slicing for minified single-line JSON/SQL files)

use memmap2::Mmap;
use ndd_core::{decode_bytes, detect_encoding, TextEncoding};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use thiserror::Error;

/// Default 1 MB block size (matching Notepad--'s `BigTextEditFileMgr::BLOCK_SIZE = 1`).
pub const DEFAULT_BLOCK_BYTES: usize = 1024 * 1024;
/// Default page size for super-big streaming mode (256 KiB per page).
pub const SUPER_BIG_PAGE_BYTES: usize = 256 * 1024;
/// Lines exceeding 64 KiB without a newline trigger HugeLineChunked recommendation.
pub const HUGE_LINE_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum BigFileError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Invalid regex: {0}")]
    Regex(#[from] regex::Error),
    #[error("Operation cancelled")]
    Cancelled,
}

/// File opening mode matching Notepad-- v3.7 Table 5.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpenMode {
    Normal,
    BigTextIndexed,
    SuperBigStreaming,
    HugeLineChunked,
    Hex,
}

impl OpenMode {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Normal => "Normal Mode",
            Self::BigTextIndexed => "Big Text Mode (Indexed)",
            Self::SuperBigStreaming => "Super Big Text Mode (Streaming)",
            Self::HugeLineChunked => "Huge-Line Chunked Mode",
            Self::Hex => "Binary / Hex Mode",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OpenRecommendation {
    pub file_size: u64,
    pub detected_encoding: TextEncoding,
    pub is_likely_binary: bool,
    pub has_huge_line: bool,
    pub recommended: OpenMode,
    pub disable_highlight_and_wrap: bool,
}

/// Inspect file header and size to recommend the optimal Notepad-- open mode.
pub fn recommend_open_mode(
    path: impl AsRef<Path>,
    big_file_threshold_mb: u64,
) -> Result<OpenRecommendation, BigFileError> {
    let path = path.as_ref();
    let mut f = File::open(path)?;
    let file_size = f.metadata()?.len();
    let probe_len = (file_size as usize).min(128 * 1024);
    let mut probe = vec![0u8; probe_len];
    f.read_exact(&mut probe)?;

    let det = detect_encoding(&probe);
    let has_huge_line = if !det.is_likely_binary && probe_len >= HUGE_LINE_BYTES {
        memchr::memchr(b'\n', &probe[..HUGE_LINE_BYTES]).is_none()
    } else {
        false
    };

    let normal_limit = big_file_threshold_mb.max(10) * 1024 * 1024;
    let super_big_limit = 8u64 * 1024 * 1024 * 1024;
    let highlight_limit = 40u64 * 1024 * 1024;

    let recommended = if det.is_likely_binary {
        OpenMode::Hex
    } else if has_huge_line {
        OpenMode::HugeLineChunked
    } else if file_size <= normal_limit {
        OpenMode::Normal
    } else if file_size <= super_big_limit {
        OpenMode::BigTextIndexed
    } else {
        OpenMode::SuperBigStreaming
    };

    Ok(OpenRecommendation {
        file_size,
        detected_encoding: det.encoding,
        is_likely_binary: det.is_likely_binary,
        has_huge_line,
        recommended,
        disable_highlight_and_wrap: file_size > highlight_limit,
    })
}

/// Metadata for a 1 MB newline-aligned block inside an indexed big file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockIndex {
    pub file_offset: u64,
    pub byte_len: usize,
    pub line_num_start: usize,
    pub line_count: usize,
}

/// Match location inside a big file.
#[derive(Debug, Clone)]
pub struct BigFileMatch {
    pub block_index: usize,
    pub line_num: usize,
    pub file_offset: u64,
    pub preview: String,
}

/// Big-file reader supporting Indexed (mmap), Super-Big Streaming, and Huge-Line Chunked modes.
/// Clones have independent cursors but share the immutable mapping and index.
#[derive(Clone)]
pub struct BigFileReader {
    pub path: PathBuf,
    pub mode: OpenMode,
    pub encoding: TextEncoding,
    pub file_size: u64,
    mmap: Option<Arc<Mmap>>,
    blocks: Arc<[BlockIndex]>,
    total_lines: usize,
    current_block: usize,
    stream_offset: u64,
    chunk_width: usize,
}

impl BigFileReader {
    /// Open a file in BigTextIndexed mode: mmaps the file and constructs 1 MB newline-aligned block indices.
    pub fn open_indexed(
        path: impl AsRef<Path>,
        encoding: Option<TextEncoding>,
    ) -> Result<Self, BigFileError> {
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let total = AtomicU64::new(0);
        Self::open_indexed_with_progress(path, encoding, &cancel, &progress, &total)
    }

    /// Open a file in BigTextIndexed mode with SIMD `memchr` newline scanning, byte progress,
    /// and cooperative cancellation.
    pub fn open_indexed_with_progress(
        path: impl AsRef<Path>,
        encoding: Option<TextEncoding>,
        cancel: &AtomicBool,
        progress_bytes: &AtomicU64,
        total_bytes: &AtomicU64,
    ) -> Result<Self, BigFileError> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        let file_size = file.metadata()?.len();
        total_bytes.store(file_size, Ordering::Relaxed);

        #[allow(unsafe_code)]
        let mmap = if file_size > 0 {
            Some(unsafe { Mmap::map(&file)? })
        } else {
            None
        };

        let detected = mmap
            .as_deref()
            .map(|m| detect_encoding(&m[..m.len().min(65_536)]).encoding)
            .unwrap_or(TextEncoding::Utf8);
        let enc = encoding.unwrap_or(detected);

        let mut blocks = Vec::new();
        let mut total_lines = 0usize;
        if let Some(ref map) = mmap {
            let bytes: &[u8] = map;
            let mut offset = 0usize;
            while offset < bytes.len() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(BigFileError::Cancelled);
                }
                let target_end = (offset + DEFAULT_BLOCK_BYTES).min(bytes.len());
                let mut end = target_end;
                if end < bytes.len() {
                    // Align block end to next newline using SIMD memchr.
                    if let Some(rel) = memchr::memchr(b'\n', &bytes[end..]) {
                        end += rel + 1;
                    } else {
                        end = bytes.len();
                    }
                }
                let slice = &bytes[offset..end];
                let mut lines = memchr::memchr_iter(b'\n', slice).count();
                if end == bytes.len() && !slice.ends_with(b"\n") && !slice.is_empty() {
                    lines += 1;
                }
                if lines == 0 {
                    lines = 1;
                }
                blocks.push(BlockIndex {
                    file_offset: offset as u64,
                    byte_len: end - offset,
                    line_num_start: total_lines + 1,
                    line_count: lines,
                });
                total_lines += lines;
                offset = end;
                progress_bytes.store(offset as u64, Ordering::Relaxed);
            }
        }
        if blocks.is_empty() {
            blocks.push(BlockIndex {
                file_offset: 0,
                byte_len: 0,
                line_num_start: 1,
                line_count: 1,
            });
            total_lines = 1;
        }

        Ok(Self {
            path,
            mode: OpenMode::BigTextIndexed,
            encoding: enc,
            file_size,
            mmap: mmap.map(Arc::new),
            blocks: blocks.into(),
            total_lines,
            current_block: 0,
            stream_offset: 0,
            chunk_width: 4096,
        })
    }

    /// Open in Super-Big streaming mode (instant O(1) open, no full-file scan).
    pub fn open_super_big(
        path: impl AsRef<Path>,
        encoding: Option<TextEncoding>,
    ) -> Result<Self, BigFileError> {
        let path = path.as_ref().to_path_buf();
        let mut f = File::open(&path)?;
        let file_size = f.metadata()?.len();
        let mut probe = vec![0u8; (file_size as usize).min(65_536)];
        if !probe.is_empty() {
            f.read_exact(&mut probe)?;
        }
        let enc = encoding.unwrap_or_else(|| detect_encoding(&probe).encoding);

        Ok(Self {
            path,
            mode: OpenMode::SuperBigStreaming,
            encoding: enc,
            file_size,
            mmap: None,
            blocks: Arc::default(),
            total_lines: 0,
            current_block: 0,
            stream_offset: 0,
            chunk_width: 4096,
        })
    }

    /// Open a huge single-line file (e.g. minified SQL/JSON) split into `chunk_width`-byte visual lines.
    pub fn open_huge_line_chunked(
        path: impl AsRef<Path>,
        encoding: Option<TextEncoding>,
        chunk_width: usize,
    ) -> Result<Self, BigFileError> {
        let mut reader = Self::open_super_big(path, encoding)?;
        reader.mode = OpenMode::HugeLineChunked;
        reader.chunk_width = chunk_width.clamp(128, 32_768);
        Ok(reader)
    }

    pub fn block_count(&self) -> usize {
        if self.mode == OpenMode::BigTextIndexed {
            self.blocks.len().max(1)
        } else {
            ((self.file_size as usize).div_ceil(SUPER_BIG_PAGE_BYTES)).max(1)
        }
    }

    pub fn current_block(&self) -> usize {
        self.current_block
    }

    pub fn total_lines(&self) -> Option<usize> {
        if self.mode == OpenMode::BigTextIndexed {
            Some(self.total_lines)
        } else {
            None
        }
    }

    pub fn stream_offset(&self) -> u64 {
        self.stream_offset
    }

    pub fn set_block(&mut self, block_idx: usize) {
        let max_idx = self.block_count().saturating_sub(1);
        self.current_block = block_idx.min(max_idx);
        if self.mode == OpenMode::BigTextIndexed {
            if let Some(blk) = self.blocks.get(self.current_block) {
                self.stream_offset = blk.file_offset;
            }
        } else {
            self.stream_offset = (self.current_block as u64) * (SUPER_BIG_PAGE_BYTES as u64);
        }
    }

    pub fn next_block(&mut self) -> bool {
        if self.current_block + 1 < self.block_count() {
            self.set_block(self.current_block + 1);
            true
        } else {
            false
        }
    }

    pub fn prev_block(&mut self) -> bool {
        if self.current_block > 0 {
            self.set_block(self.current_block - 1);
            true
        } else {
            false
        }
    }

    /// Jump to 1-based line number in BigTextIndexed mode in O(log B) time.
    /// Returns `(block_index, local_line_offset_in_block)`.
    pub fn goto_line(&mut self, line_1based: usize) -> Option<(usize, usize)> {
        if self.mode != OpenMode::BigTextIndexed || self.blocks.is_empty() {
            return None;
        }
        let target = line_1based.clamp(1, self.total_lines.max(1));
        let idx = self
            .blocks
            .partition_point(|b| b.line_num_start + b.line_count <= target)
            .min(self.blocks.len() - 1);
        self.current_block = idx;
        let blk = self.blocks[idx];
        self.stream_offset = blk.file_offset;
        Some((idx, target.saturating_sub(blk.line_num_start)))
    }

    /// Jump directly to byte offset in streaming or indexed mode.
    pub fn goto_offset(&mut self, byte_offset: u64) {
        let clamped = byte_offset.min(self.file_size.saturating_sub(1));
        self.stream_offset = clamped;
        if self.mode == OpenMode::BigTextIndexed {
            let idx = self
                .blocks
                .partition_point(|b| b.file_offset + b.byte_len as u64 <= clamped)
                .min(self.blocks.len().saturating_sub(1));
            self.current_block = idx;
        } else {
            self.current_block = (clamped / SUPER_BIG_PAGE_BYTES as u64) as usize;
        }
    }

    /// Read the currently selected block as `(1-based display line/chunk number, text)`.
    pub fn read_current_lines(&self) -> Result<Vec<(usize, String)>, BigFileError> {
        match self.mode {
            OpenMode::BigTextIndexed => {
                let Some(blk) = self.blocks.get(self.current_block) else {
                    return Ok(Vec::new());
                };
                let slice = match &self.mmap {
                    Some(map) => {
                        let start = blk.file_offset as usize;
                        let end = (start + blk.byte_len).min(map.len());
                        &map[start..end]
                    }
                    None => &[],
                };
                let text = decode_bytes(slice, self.encoding);
                let mut out = Vec::with_capacity(blk.line_count);
                for (i, line) in text.split('\n').enumerate() {
                    if i == blk.line_count {
                        break;
                    }
                    let clean = line.strip_suffix('\r').unwrap_or(line);
                    out.push((blk.line_num_start + i, clean.to_owned()));
                }
                Ok(out)
            }
            OpenMode::SuperBigStreaming | OpenMode::HugeLineChunked => {
                let mut f = File::open(&self.path)?;
                let offset = self.stream_offset.min(self.file_size);
                f.seek(SeekFrom::Start(offset))?;
                let to_read = ((self.file_size - offset) as usize).min(SUPER_BIG_PAGE_BYTES);
                let mut buf = vec![0u8; to_read];
                f.read_exact(&mut buf)?;
                let text = decode_bytes(&buf, self.encoding);
                if self.mode == OpenMode::HugeLineChunked {
                    let chars: Vec<char> = text.chars().collect();
                    let step = self.chunk_width.max(128);
                    let mut out = Vec::new();
                    for (idx, chunk) in chars.chunks(step).enumerate() {
                        out.push((idx + 1, chunk.iter().collect()));
                    }
                    Ok(out)
                } else {
                    let mut out = Vec::new();
                    for (idx, line) in text.split('\n').enumerate() {
                        let clean = line.strip_suffix('\r').unwrap_or(line);
                        out.push((idx + 1, clean.to_owned()));
                    }
                    Ok(out)
                }
            }
            OpenMode::Normal | OpenMode::Hex => Ok(Vec::new()),
        }
    }

    /// Search across the entire big file block-by-block up to `max_hits` without loading whole file into Strings.
    pub fn search(
        &self,
        query: &str,
        match_case: bool,
        use_regex: bool,
        max_hits: usize,
    ) -> Result<Vec<BigFileMatch>, BigFileError> {
        let cancel = AtomicBool::new(false);
        let progress = AtomicUsize::new(0);
        let total = AtomicUsize::new(0);
        self.search_with_progress(
            query, match_case, use_regex, max_hits, &cancel, &progress, &total,
        )
    }

    /// Cancellable block-by-block search with SIMD `memmem` block pre-filtering for UTF-8/ASCII
    /// case-sensitive literal queries and live block progress reporting.
    #[allow(clippy::too_many_arguments)]
    pub fn search_with_progress(
        &self,
        query: &str,
        match_case: bool,
        use_regex: bool,
        max_hits: usize,
        cancel: &AtomicBool,
        progress_blocks: &AtomicUsize,
        total_blocks: &AtomicUsize,
    ) -> Result<Vec<BigFileMatch>, BigFileError> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let pattern = if use_regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!match_case)
            .build()?;

        let simd_finder = if !use_regex
            && match_case
            && matches!(self.encoding, TextEncoding::Utf8 | TextEncoding::Utf8Bom)
        {
            Some(memchr::memmem::Finder::new(query.as_bytes()))
        } else {
            None
        };

        let mut hits = Vec::new();
        if self.mode == OpenMode::BigTextIndexed {
            let Some(ref map) = self.mmap else {
                return Ok(hits);
            };
            total_blocks.store(self.blocks.len(), Ordering::Relaxed);
            for (blk_idx, blk) in self.blocks.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(BigFileError::Cancelled);
                }
                let start = blk.file_offset as usize;
                let end = (start + blk.byte_len).min(map.len());
                let raw_slice = &map[start..end];
                if let Some(ref finder) = simd_finder {
                    if finder.find(raw_slice).is_none() {
                        progress_blocks.store(blk_idx + 1, Ordering::Relaxed);
                        continue;
                    }
                }
                let decoded = decode_bytes(raw_slice, self.encoding);
                for (i, line) in decoded.split('\n').enumerate() {
                    if i >= blk.line_count {
                        break;
                    }
                    let matched = match simd_finder {
                        Some(ref finder) => finder.find(line.as_bytes()).is_some(),
                        None => re.is_match(line),
                    };
                    if matched {
                        let clean = line.strip_suffix('\r').unwrap_or(line);
                        let preview: String = clean.chars().take(200).collect();
                        hits.push(BigFileMatch {
                            block_index: blk_idx,
                            line_num: blk.line_num_start + i,
                            file_offset: blk.file_offset,
                            preview,
                        });
                        if hits.len() >= max_hits {
                            progress_blocks.store(self.blocks.len(), Ordering::Relaxed);
                            return Ok(hits);
                        }
                    }
                }
                progress_blocks.store(blk_idx + 1, Ordering::Relaxed);
            }
        } else {
            let mut f = File::open(&self.path)?;
            let mut offset = 0u64;
            let mut page_idx = 0usize;
            let total_pages = self.block_count();
            total_blocks.store(total_pages, Ordering::Relaxed);
            let mut buf = vec![0u8; SUPER_BIG_PAGE_BYTES];
            let mut line_counter = 1usize;
            while offset < self.file_size {
                if cancel.load(Ordering::Relaxed) {
                    return Err(BigFileError::Cancelled);
                }
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                let chunk = &buf[..n];
                let skip_decode = simd_finder
                    .as_ref()
                    .is_some_and(|finder| finder.find(chunk).is_none());
                if skip_decode {
                    line_counter += memchr::memchr_iter(b'\n', chunk).count();
                } else {
                    let decoded = decode_bytes(chunk, self.encoding);
                    for line in decoded.split('\n') {
                        let matched = match simd_finder {
                            Some(ref finder) => finder.find(line.as_bytes()).is_some(),
                            None => re.is_match(line),
                        };
                        if matched {
                            let clean = line.strip_suffix('\r').unwrap_or(line);
                            let preview: String = clean.chars().take(200).collect();
                            hits.push(BigFileMatch {
                                block_index: page_idx,
                                line_num: line_counter,
                                file_offset: offset,
                                preview,
                            });
                            if hits.len() >= max_hits {
                                progress_blocks.store(total_pages, Ordering::Relaxed);
                                return Ok(hits);
                            }
                        }
                        line_counter += 1;
                    }
                }
                offset += n as u64;
                page_idx += 1;
                progress_blocks.store(page_idx, Ordering::Relaxed);
            }
        }
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn big_file_indexed_goto_and_search() {
        let mut tmp = NamedTempFile::new().unwrap();
        for i in 1..=50_000 {
            writeln!(tmp, "Log line {i:06}: payload data value={}", i * 3).unwrap();
        }
        tmp.flush().unwrap();

        let mut reader = BigFileReader::open_indexed(tmp.path(), None).unwrap();
        assert_eq!(reader.total_lines(), Some(50_000));
        assert!(reader.block_count() >= 2);

        let (blk, local) = reader.goto_line(35_000).unwrap();
        assert!(blk >= 1);
        let lines = reader.read_current_lines().unwrap();
        assert_eq!(lines[local].0, 35_000);
        assert!(lines[local].1.contains("Log line 035000"));

        let hits = reader.search("049999", true, false, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line_num, 49_999);

        // Verify cancellation works immediately
        let cancel = AtomicBool::new(true);
        let p = AtomicUsize::new(0);
        let t = AtomicUsize::new(0);
        assert!(matches!(
            reader.search_with_progress("049999", true, false, 10, &cancel, &p, &t),
            Err(BigFileError::Cancelled)
        ));
    }
}
