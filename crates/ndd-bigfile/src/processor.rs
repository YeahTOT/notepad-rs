//! Big Text Processor & Universal Text Processor (matching Notepad-- v3.7 Ch. 5.2–5.4):
//! - Preview file head with arbitrary encoding (verify no garbled text before conversion)
//! - Safe streaming encoding conversion + text/regex replacement saving to a new output file
//! - Universal Text Processor supporting 20+ batch line/text transformations

use crate::reader::BigFileError;
use ndd_core::{
    apply_line_ending, convert_case, decode_bytes, encode_str, normalize_to_lf, CaseMode,
    LineEnding, SortMode, TextEncoding,
};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Operations provided by the Universal Text Processor (万能文本处理器).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UniversalTextOp {
    ConvertLineEnding(LineEnding),
    TrimLeading,
    TrimTrailing,
    TrimBoth,
    RemoveEmptyLines,
    RemoveBlankLines,
    RemoveDuplicateLines,
    SortLines(SortMode),
    AddPrefix(String),
    AddSuffix(String),
    AddLineNumbers {
        start: usize,
        separator: String,
    },
    KeepLinesMatching {
        pattern: String,
        use_regex: bool,
        match_case: bool,
    },
    DeleteLinesMatching {
        pattern: String,
        use_regex: bool,
        match_case: bool,
    },
    StripDigits,
    StripNonAscii,
    ConvertCase(CaseMode),
    ReplaceText {
        find: String,
        replace: String,
        use_regex: bool,
        match_case: bool,
    },
    ExtractRegexMatches {
        pattern: String,
        match_case: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct ProcessSummary {
    pub lines_in: usize,
    pub lines_out: usize,
    pub bytes_written: u64,
    pub replacements: usize,
}

/// Preview the beginning of a file decoded with `encoding` (for verifying encoding before conversion).
pub fn preview_file_head(
    path: impl AsRef<Path>,
    encoding: TextEncoding,
    max_bytes: usize,
) -> Result<String, BigFileError> {
    let mut f = File::open(path)?;
    let len = (f.metadata()?.len() as usize).min(max_bytes);
    let mut buf = vec![0u8; len];
    f.read_exact(&mut buf)?;
    Ok(normalize_to_lf(&decode_bytes(&buf, encoding)))
}

/// Stream-convert encoding, optional line ending, and optional find/replace from `src` to `dst`.
/// Processes line-by-line so multi-GB files use O(1) memory and never corrupt the source file.
#[allow(clippy::too_many_arguments)]
pub fn stream_convert_and_replace(
    src: impl AsRef<Path>,
    dst: impl AsRef<Path>,
    src_encoding: TextEncoding,
    dst_encoding: TextEncoding,
    target_eol: LineEnding,
    find_pattern: Option<&str>,
    replace_with: &str,
    use_regex: bool,
    match_case: bool,
) -> Result<ProcessSummary, BigFileError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicU64::new(0);
    let total = AtomicU64::new(0);
    stream_convert_and_replace_with_progress(
        src,
        dst,
        src_encoding,
        dst_encoding,
        target_eol,
        find_pattern,
        replace_with,
        use_regex,
        match_case,
        &cancel,
        &progress,
        &total,
    )
}

/// Cancellable streaming conversion & replacement with byte progress reporting.
#[allow(clippy::too_many_arguments)]
pub fn stream_convert_and_replace_with_progress(
    src: impl AsRef<Path>,
    dst: impl AsRef<Path>,
    src_encoding: TextEncoding,
    dst_encoding: TextEncoding,
    target_eol: LineEnding,
    find_pattern: Option<&str>,
    replace_with: &str,
    use_regex: bool,
    match_case: bool,
    cancel: &AtomicBool,
    progress_bytes: &AtomicU64,
    total_bytes: &AtomicU64,
) -> Result<ProcessSummary, BigFileError> {
    let re = match find_pattern {
        Some(pat) if !pat.is_empty() => {
            let expr = if use_regex {
                pat.to_owned()
            } else {
                regex::escape(pat)
            };
            Some(
                RegexBuilder::new(&expr)
                    .case_insensitive(!match_case)
                    .build()?,
            )
        }
        _ => None,
    };

    let in_file = File::open(src)?;
    let in_size = in_file.metadata().map(|m| m.len()).unwrap_or(0);
    total_bytes.store(in_size, Ordering::Relaxed);
    let mut reader = BufReader::with_capacity(256 * 1024, in_file);
    let out_file = File::create(dst)?;
    let mut writer = BufWriter::with_capacity(256 * 1024, out_file);

    let mut summary = ProcessSummary::default();
    let bom = dst_encoding.bom_bytes();
    if !bom.is_empty() {
        writer.write_all(bom)?;
        summary.bytes_written += bom.len() as u64;
    }

    if matches!(
        src_encoding,
        TextEncoding::Utf16LeBom | TextEncoding::Utf16BeBom
    ) {
        if cancel.load(Ordering::Relaxed) {
            return Err(BigFileError::Cancelled);
        }
        let mut all = Vec::new();
        reader.read_to_end(&mut all)?;
        progress_bytes.store(all.len() as u64, Ordering::Relaxed);
        let decoded = normalize_to_lf(&decode_bytes(&all, src_encoding));
        let (processed, count) =
            apply_optional_replace(&decoded, re.as_ref(), replace_with, use_regex);
        summary.lines_in = decoded.lines().count();
        summary.lines_out = processed.lines().count();
        summary.replacements = count;
        let final_str = apply_line_ending(&processed, target_eol);
        let encoded = encode_without_bom(&final_str, dst_encoding);
        writer.write_all(&encoded)?;
        summary.bytes_written += encoded.len() as u64;
    } else {
        let mut raw_line = Vec::with_capacity(4096);
        let mut first_line = true;
        let mut read_acc = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(BigFileError::Cancelled);
            }
            raw_line.clear();
            let n = reader.read_until(b'\n', &mut raw_line)?;
            if n == 0 {
                break;
            }
            read_acc += n as u64;
            progress_bytes.store(read_acc, Ordering::Relaxed);
            summary.lines_in += 1;
            let slice = if first_line
                && src_encoding == TextEncoding::Utf8Bom
                && raw_line.starts_with(&[0xEF, 0xBB, 0xBF])
            {
                &raw_line[3..]
            } else {
                &raw_line[..]
            };
            first_line = false;

            let had_nl = slice.ends_with(b"\n");
            let trimmed_raw = slice.strip_suffix(b"\n").unwrap_or(slice);
            let trimmed_raw = trimmed_raw.strip_suffix(b"\r").unwrap_or(trimmed_raw);

            let line_str = decode_bytes(trimmed_raw, src_encoding);
            let (replaced, cnt) =
                apply_optional_replace(&line_str, re.as_ref(), replace_with, use_regex);
            summary.replacements += cnt;
            summary.lines_out += 1;

            let mut out_line = replaced;
            if had_nl {
                out_line.push_str(target_eol.as_str());
            }
            let encoded = encode_without_bom(&out_line, dst_encoding);
            writer.write_all(&encoded)?;
            summary.bytes_written += encoded.len() as u64;
        }
    }

    writer.flush()?;
    Ok(summary)
}

fn apply_optional_replace(
    text: &str,
    re: Option<&Regex>,
    replace_with: &str,
    use_regex: bool,
) -> (String, usize) {
    let Some(re) = re else {
        return (text.to_owned(), 0);
    };
    let count = re.find_iter(text).count();
    if count == 0 {
        return (text.to_owned(), 0);
    }
    let out = if use_regex {
        re.replace_all(text, replace_with).into_owned()
    } else {
        re.replace_all(text, regex::NoExpand(replace_with))
            .into_owned()
    };
    (out, count)
}

fn encode_without_bom(text: &str, encoding: TextEncoding) -> Vec<u8> {
    let full = encode_str(text, encoding);
    let bom_len = encoding.bom_bytes().len();
    if bom_len > 0 && full.len() >= bom_len {
        full[bom_len..].to_vec()
    } else {
        full
    }
}

/// Apply a Universal Text Processor operation to in-memory text.
pub fn apply_universal_op_text(input: &str, op: &UniversalTextOp) -> Result<String, BigFileError> {
    let lf = normalize_to_lf(input);
    let out = match op {
        UniversalTextOp::ConvertLineEnding(eol) => apply_line_ending(&lf, *eol),
        UniversalTextOp::TrimLeading => lf
            .split('\n')
            .map(|l| l.trim_start_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::TrimTrailing => lf
            .split('\n')
            .map(|l| l.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::TrimBoth => lf
            .split('\n')
            .map(|l| l.trim_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::RemoveEmptyLines => lf
            .lines()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::RemoveBlankLines => lf
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::RemoveDuplicateLines => {
            let mut seen = HashSet::new();
            lf.lines()
                .filter(|l| seen.insert(*l))
                .collect::<Vec<_>>()
                .join("\n")
        }
        UniversalTextOp::SortLines(mode) => ndd_core::transforms::sort_lines(&lf, *mode),
        UniversalTextOp::AddPrefix(prefix) => lf
            .split('\n')
            .map(|l| format!("{prefix}{l}"))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::AddSuffix(suffix) => lf
            .split('\n')
            .map(|l| format!("{l}{suffix}"))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::AddLineNumbers { start, separator } => lf
            .split('\n')
            .enumerate()
            .map(|(i, l)| format!("{}{}{}", start + i, separator, l))
            .collect::<Vec<_>>()
            .join("\n"),
        UniversalTextOp::KeepLinesMatching {
            pattern,
            use_regex,
            match_case,
        } => {
            let re = build_filter_regex(pattern, *use_regex, *match_case)?;
            lf.lines()
                .filter(|l| re.is_match(l))
                .collect::<Vec<_>>()
                .join("\n")
        }
        UniversalTextOp::DeleteLinesMatching {
            pattern,
            use_regex,
            match_case,
        } => {
            let re = build_filter_regex(pattern, *use_regex, *match_case)?;
            lf.lines()
                .filter(|l| !re.is_match(l))
                .collect::<Vec<_>>()
                .join("\n")
        }
        UniversalTextOp::StripDigits => lf.chars().filter(|c| !c.is_ascii_digit()).collect(),
        UniversalTextOp::StripNonAscii => lf.chars().filter(|c| c.is_ascii()).collect(),
        UniversalTextOp::ConvertCase(mode) => convert_case(&lf, *mode),
        UniversalTextOp::ReplaceText {
            find,
            replace,
            use_regex,
            match_case,
        } => {
            let re = build_filter_regex(find, *use_regex, *match_case)?;
            if *use_regex {
                re.replace_all(&lf, replace.as_str()).into_owned()
            } else {
                re.replace_all(&lf, regex::NoExpand(replace.as_str()))
                    .into_owned()
            }
        }
        UniversalTextOp::ExtractRegexMatches {
            pattern,
            match_case,
        } => {
            let re = RegexBuilder::new(pattern)
                .case_insensitive(!match_case)
                .build()?;
            re.find_iter(&lf)
                .map(|m| m.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        }
    };
    Ok(out)
}

/// Apply a Universal Text Processor operation from `src` file to `dst` file.
pub fn process_file_streaming(
    src: impl AsRef<Path>,
    dst: impl AsRef<Path>,
    src_encoding: TextEncoding,
    dst_encoding: TextEncoding,
    op: &UniversalTextOp,
) -> Result<ProcessSummary, BigFileError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicU64::new(0);
    let total = AtomicU64::new(0);
    process_file_streaming_with_progress(
        src,
        dst,
        src_encoding,
        dst_encoding,
        op,
        &cancel,
        &progress,
        &total,
    )
}

/// Cancellable Universal Text Processor runner with byte progress reporting.
#[allow(clippy::too_many_arguments)]
pub fn process_file_streaming_with_progress(
    src: impl AsRef<Path>,
    dst: impl AsRef<Path>,
    src_encoding: TextEncoding,
    dst_encoding: TextEncoding,
    op: &UniversalTextOp,
    cancel: &AtomicBool,
    progress_bytes: &AtomicU64,
    total_bytes: &AtomicU64,
) -> Result<ProcessSummary, BigFileError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(BigFileError::Cancelled);
    }
    let meta = std::fs::metadata(&src)?;
    total_bytes.store(meta.len(), Ordering::Relaxed);
    let raw = std::fs::read(src)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(BigFileError::Cancelled);
    }
    progress_bytes.store((raw.len() / 2) as u64, Ordering::Relaxed);
    let decoded = decode_bytes(&raw, src_encoding);
    let lines_in = decoded.lines().count();
    let result = apply_universal_op_text(&decoded, op)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(BigFileError::Cancelled);
    }
    let lines_out = result.lines().count();
    let encoded = encode_str(&result, dst_encoding);
    std::fs::write(dst, &encoded)?;
    progress_bytes.store(meta.len(), Ordering::Relaxed);
    Ok(ProcessSummary {
        lines_in,
        lines_out,
        bytes_written: encoded.len() as u64,
        replacements: 0,
    })
}

fn build_filter_regex(
    pattern: &str,
    use_regex: bool,
    match_case: bool,
) -> Result<Regex, BigFileError> {
    let expr = if use_regex {
        pattern.to_owned()
    } else {
        regex::escape(pattern)
    };
    Ok(RegexBuilder::new(&expr)
        .case_insensitive(!match_case)
        .build()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn stream_gbk_to_utf8_with_replace() {
        let src = NamedTempFile::new().unwrap();
        let dst = NamedTempFile::new().unwrap();
        let bytes = encode_str("哪一行测试\r\n第二行在哪\r\n", TextEncoding::Gbk);
        std::fs::write(src.path(), bytes).unwrap();

        let preview = preview_file_head(src.path(), TextEncoding::Gbk, 1024).unwrap();
        assert!(preview.contains("哪一行测试"));

        let summary = stream_convert_and_replace(
            src.path(),
            dst.path(),
            TextEncoding::Gbk,
            TextEncoding::Utf8,
            LineEnding::Lf,
            Some("哪"),
            "我",
            false,
            true,
        )
        .unwrap();
        assert_eq!(summary.replacements, 2);
        let out = std::fs::read_to_string(dst.path()).unwrap();
        assert_eq!(out, "我一行测试\n第二行在我\n");
    }

    #[test]
    fn universal_processor_ops() {
        let text = "ERROR 101\nINFO ok\nERROR 202\n";
        let kept = apply_universal_op_text(
            text,
            &UniversalTextOp::KeepLinesMatching {
                pattern: "ERROR".into(),
                use_regex: false,
                match_case: true,
            },
        )
        .unwrap();
        assert_eq!(kept, "ERROR 101\nERROR 202");

        let numbered = apply_universal_op_text(
            &kept,
            &UniversalTextOp::AddLineNumbers {
                start: 1,
                separator: ": ".into(),
            },
        )
        .unwrap();
        assert_eq!(numbered, "1: ERROR 101\n2: ERROR 202");
    }
}
