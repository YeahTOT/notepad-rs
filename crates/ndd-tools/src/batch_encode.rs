//! Batch directory character-encoding converter (matching Notepad-- `EncodeConvert`).

use crate::ToolsError;
use ndd_core::{decode_bytes, detect_encoding, encode_str, TextEncoding};
use std::fs;
use std::path::PathBuf;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct BatchEncodeOptions {
    pub root_dir: PathBuf,
    pub target_encoding: TextEncoding,
    pub extensions: Vec<String>,
    pub recursive: bool,
}

#[derive(Debug, Clone)]
pub struct FileEncodeStatus {
    pub path: PathBuf,
    pub original: TextEncoding,
    pub target: TextEncoding,
    pub converted: bool,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct BatchEncodeReport {
    pub entries: Vec<FileEncodeStatus>,
    pub converted_count: usize,
    pub skipped_count: usize,
}

pub fn batch_convert_encoding(opts: &BatchEncodeOptions) -> Result<BatchEncodeReport, ToolsError> {
    let mut report = BatchEncodeReport::default();
    let exts: Vec<String> = opts
        .extensions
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

    let mut walker = WalkDir::new(&opts.root_dir);
    if !opts.recursive {
        walker = walker.max_depth(1);
    }

    for entry in walker.into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        if !exts.is_empty() {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !exts.iter().any(|wanted| wanted == &ext) {
                continue;
            }
        }
        let bytes = fs::read(&path)?;
        let det = detect_encoding(&bytes);
        if det.is_likely_binary {
            report.skipped_count += 1;
            report.entries.push(FileEncodeStatus {
                path,
                original: det.encoding,
                target: opts.target_encoding,
                converted: false,
                note: "Skipped binary file".into(),
            });
            continue;
        }
        if det.encoding == opts.target_encoding {
            report.skipped_count += 1;
            report.entries.push(FileEncodeStatus {
                path,
                original: det.encoding,
                target: opts.target_encoding,
                converted: false,
                note: "Already target encoding".into(),
            });
            continue;
        }
        let text = decode_bytes(&bytes, det.encoding);
        let encoded = encode_str(&text, opts.target_encoding);
        fs::write(&path, encoded)?;
        report.converted_count += 1;
        report.entries.push(FileEncodeStatus {
            path,
            original: det.encoding,
            target: opts.target_encoding,
            converted: true,
            note: "Converted".into(),
        });
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn batch_convert_gbk_dir_to_utf8() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("demo.txt");
        fs::write(&file, encode_str("中文批处理测试", TextEncoding::Gbk)).unwrap();

        let report = batch_convert_encoding(&BatchEncodeOptions {
            root_dir: dir.path().to_path_buf(),
            target_encoding: TextEncoding::Utf8,
            extensions: vec!["txt".into()],
            recursive: true,
        })
        .unwrap();
        assert_eq!(report.converted_count, 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), "中文批处理测试");
    }
}
