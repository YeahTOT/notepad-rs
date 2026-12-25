//! Character encoding detection, decoding, encoding, and line-ending conversion.
//! Supports all encodings present in Notepad-- (UTF-8, UTF-8 BOM, UTF-16 LE/BE,
//! GBK/GB18030, Big5, Windows-1251, Shift-JIS, EUC-JP, EUC-KR, KOI8-R, Latin-1).

use chardetng::EncodingDetector;
use encoding_rs::{
    BIG5, EUC_JP, EUC_KR, GB18030, KOI8_R, SHIFT_JIS, UTF_16BE, UTF_16LE, UTF_8, WINDOWS_1251,
    WINDOWS_1252,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Supported text encodings matching Notepad--.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16LeBom,
    Utf16BeBom,
    Gbk,
    Big5,
    Windows1251,
    ShiftJis,
    EucJp,
    EucKr,
    Koi8R,
    Ansi,
}

impl TextEncoding {
    /// All selectable encodings in UI display order.
    pub const ALL: &'static [TextEncoding] = &[
        TextEncoding::Utf8,
        TextEncoding::Utf8Bom,
        TextEncoding::Utf16LeBom,
        TextEncoding::Utf16BeBom,
        TextEncoding::Gbk,
        TextEncoding::Big5,
        TextEncoding::Windows1251,
        TextEncoding::ShiftJis,
        TextEncoding::EucJp,
        TextEncoding::EucKr,
        TextEncoding::Koi8R,
        TextEncoding::Ansi,
    ];

    /// Short display label shown in status bar and menus.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8-BOM",
            Self::Utf16LeBom => "UTF-16 LE BOM",
            Self::Utf16BeBom => "UTF-16 BE BOM",
            Self::Gbk => "GBK",
            Self::Big5 => "Big5",
            Self::Windows1251 => "Windows-1251",
            Self::ShiftJis => "Shift-JIS",
            Self::EucJp => "EUC-JP",
            Self::EucKr => "EUC-KR",
            Self::Koi8R => "KOI8-R",
            Self::Ansi => "ANSI (Windows-1252)",
        }
    }

    /// BOM prefix bytes for this encoding, if any.
    pub fn bom_bytes(self) -> &'static [u8] {
        match self {
            Self::Utf8Bom => &[0xEF, 0xBB, 0xBF],
            Self::Utf16LeBom => &[0xFF, 0xFE],
            Self::Utf16BeBom => &[0xFE, 0xFF],
            _ => &[],
        }
    }

    /// Maps to the corresponding `encoding_rs::Encoding`.
    pub fn rs_encoding(self) -> &'static encoding_rs::Encoding {
        match self {
            Self::Utf8 | Self::Utf8Bom => UTF_8,
            Self::Utf16LeBom => UTF_16LE,
            Self::Utf16BeBom => UTF_16BE,
            Self::Gbk => GB18030,
            Self::Big5 => BIG5,
            Self::Windows1251 => WINDOWS_1251,
            Self::ShiftJis => SHIFT_JIS,
            Self::EucJp => EUC_JP,
            Self::EucKr => EUC_KR,
            Self::Koi8R => KOI8_R,
            Self::Ansi => WINDOWS_1252,
        }
    }

    /// Parse encoding from common label string.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "utf-8" | "utf8" => Some(Self::Utf8),
            "utf-8-bom" | "utf8-bom" | "utf8bom" => Some(Self::Utf8Bom),
            "utf-16le" | "utf-16 le" | "utf-16 le bom" | "ucs-2 le bom" => Some(Self::Utf16LeBom),
            "utf-16be" | "utf-16 be" | "utf-16 be bom" | "ucs-2 be bom" => Some(Self::Utf16BeBom),
            "gbk" | "gb2312" | "gb18030" => Some(Self::Gbk),
            "big5" => Some(Self::Big5),
            "windows-1251" | "cp1251" => Some(Self::Windows1251),
            "shift-jis" | "shift_jis" | "sjis" => Some(Self::ShiftJis),
            "euc-jp" => Some(Self::EucJp),
            "euc-kr" => Some(Self::EucKr),
            "koi8-r" => Some(Self::Koi8R),
            "ansi" | "windows-1252" | "latin1" => Some(Self::Ansi),
            _ => None,
        }
    }
}

impl fmt::Display for TextEncoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Line-ending conventions supported by Notepad--.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LineEnding {
    Crlf,
    #[default]
    Lf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Crlf => "\r\n",
            Self::Lf => "\n",
            Self::Cr => "\r",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Crlf => "Windows (CR LF)",
            Self::Lf => "Unix (LF)",
            Self::Cr => "Mac (CR)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Crlf => "CRLF",
            Self::Lf => "LF",
            Self::Cr => "CR",
        }
    }

    /// Default line ending for the current host platform.
    pub fn platform_default() -> Self {
        if cfg!(windows) {
            Self::Crlf
        } else {
            Self::Lf
        }
    }
}

impl fmt::Display for LineEnding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Result of inspecting raw file bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectionResult {
    pub encoding: TextEncoding,
    pub is_likely_binary: bool,
}

/// Detect character encoding and whether the payload appears to be binary.
/// Inspects up to the first 64 KiB for performance on large files.
pub fn detect_encoding(bytes: &[u8]) -> DetectionResult {
    if bytes.is_empty() {
        return DetectionResult {
            encoding: TextEncoding::Utf8,
            is_likely_binary: false,
        };
    }

    // 1. Check explicit BOM headers first.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return DetectionResult {
            encoding: TextEncoding::Utf8Bom,
            is_likely_binary: false,
        };
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return DetectionResult {
            encoding: TextEncoding::Utf16LeBom,
            is_likely_binary: false,
        };
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return DetectionResult {
            encoding: TextEncoding::Utf16BeBom,
            is_likely_binary: false,
        };
    }

    let sample_len = bytes.len().min(65_536);
    let sample = &bytes[..sample_len];

    // 2. Check UTF-16 without BOM heuristic (alternating NUL bytes on ASCII-heavy UTF-16).
    if sample.len() >= 4 {
        let mut even_zeros = 0usize;
        let mut odd_zeros = 0usize;
        let check_len = sample.len().min(1024);
        for (i, &b) in sample[..check_len].iter().enumerate() {
            if b == 0 {
                if i % 2 == 0 {
                    even_zeros += 1;
                } else {
                    odd_zeros += 1;
                }
            }
        }
        let pairs = check_len / 2;
        if pairs >= 4 {
            if odd_zeros * 10 >= pairs * 7 && even_zeros * 10 <= pairs {
                return DetectionResult {
                    encoding: TextEncoding::Utf16LeBom,
                    is_likely_binary: false,
                };
            }
            if even_zeros * 10 >= pairs * 7 && odd_zeros * 10 <= pairs {
                return DetectionResult {
                    encoding: TextEncoding::Utf16BeBom,
                    is_likely_binary: false,
                };
            }
        }
    }

    // 3. Binary heuristic: NUL bytes or excessive non-whitespace control bytes.
    let mut nul_count = 0usize;
    let mut ctrl_count = 0usize;
    for &b in sample {
        if b == 0 {
            nul_count += 1;
        } else if b < 0x09 || (b > 0x0D && b < 0x20 && b != 0x1B) {
            ctrl_count += 1;
        }
    }
    let is_likely_binary = nul_count > 0 || (ctrl_count * 100 / sample.len().max(1)) > 10;

    // 4. Valid UTF-8 check (fast path; handle trailing truncated multibyte char on sample slice).
    let utf8_slice = if sample_len < bytes.len() {
        trim_incomplete_utf8_tail(sample)
    } else {
        sample
    };
    if std::str::from_utf8(utf8_slice).is_ok() {
        return DetectionResult {
            encoding: TextEncoding::Utf8,
            is_likely_binary,
        };
    }

    // 5. Fallback to statistical detection via chardetng (tuned for CJK/Cyrillic/ANSI).
    let mut detector = EncodingDetector::new();
    detector.feed(sample, sample_len == bytes.len());
    let guessed = detector.guess(None, true);
    let encoding = if guessed == GB18030 {
        TextEncoding::Gbk
    } else if guessed == BIG5 {
        TextEncoding::Big5
    } else if guessed == WINDOWS_1251 {
        TextEncoding::Windows1251
    } else if guessed == SHIFT_JIS {
        TextEncoding::ShiftJis
    } else if guessed == EUC_JP {
        TextEncoding::EucJp
    } else if guessed == EUC_KR {
        TextEncoding::EucKr
    } else if guessed == KOI8_R {
        TextEncoding::Koi8R
    } else if guessed == UTF_8 {
        TextEncoding::Utf8
    } else {
        // For non-UTF-8 CJK/Chinese Windows texts where chardetng guesses Windows-1252,
        // verify if valid GB18030 with high-bit pairs is cleaner.
        if looks_like_gbk(sample) {
            TextEncoding::Gbk
        } else {
            TextEncoding::Ansi
        }
    };

    DetectionResult {
        encoding,
        is_likely_binary,
    }
}

fn trim_incomplete_utf8_tail(slice: &[u8]) -> &[u8] {
    let len = slice.len();
    if len == 0 {
        return slice;
    }
    // Walk back up to 3 bytes if the slice ends in the middle of a UTF-8 sequence.
    for back in 1..=3.min(len) {
        let idx = len - back;
        let b = slice[idx];
        if b & 0b1000_0000 == 0 {
            return slice;
        }
        if b & 0b1100_0000 == 0b1100_0000 {
            let expected = if b & 0b1111_1000 == 0b1111_0000 {
                4
            } else if b & 0b1111_0000 == 0b1110_0000 {
                3
            } else if b & 0b1110_0000 == 0b1100_0000 {
                2
            } else {
                1
            };
            if back < expected {
                return &slice[..idx];
            }
            return slice;
        }
    }
    slice
}

fn looks_like_gbk(sample: &[u8]) -> bool {
    let mut i = 0;
    let mut gbk_pairs = 0usize;
    let mut invalid_high = 0usize;
    while i < sample.len() {
        let b = sample[i];
        if b < 0x80 {
            i += 1;
        } else if (0x81..=0xFE).contains(&b) && i + 1 < sample.len() {
            let b2 = sample[i + 1];
            if (0x40..=0xFE).contains(&b2) && b2 != 0x7F {
                gbk_pairs += 1;
                i += 2;
            } else {
                invalid_high += 1;
                i += 1;
            }
        } else {
            invalid_high += 1;
            i += 1;
        }
    }
    gbk_pairs >= 2 && invalid_high == 0
}

/// Decode raw bytes using the specified encoding, stripping BOM if present.
pub fn decode_bytes(bytes: &[u8], encoding: TextEncoding) -> String {
    let payload = match encoding {
        TextEncoding::Utf8Bom if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) => &bytes[3..],
        TextEncoding::Utf16LeBom if bytes.starts_with(&[0xFF, 0xFE]) => &bytes[2..],
        TextEncoding::Utf16BeBom if bytes.starts_with(&[0xFE, 0xFF]) => &bytes[2..],
        _ => bytes,
    };
    let (cow, _, _) = encoding.rs_encoding().decode(payload);
    cow.into_owned()
}

/// Encode a UTF-8 string into bytes with the requested encoding (including BOM when applicable).
pub fn encode_str(text: &str, encoding: TextEncoding) -> Vec<u8> {
    match encoding {
        TextEncoding::Utf8 => text.as_bytes().to_vec(),
        TextEncoding::Utf8Bom => {
            let mut out = Vec::with_capacity(3 + text.len());
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(text.as_bytes());
            out
        }
        TextEncoding::Utf16LeBom => {
            let mut out = Vec::with_capacity(2 + text.len() * 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        }
        TextEncoding::Utf16BeBom => {
            let mut out = Vec::with_capacity(2 + text.len() * 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        }
        other => {
            let (cow, _, _) = other.rs_encoding().encode(text);
            cow.into_owned()
        }
    }
}

/// Detect dominant line ending in text.
pub fn detect_line_ending(text: &str) -> LineEnding {
    let bytes = text.as_bytes();
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut cr = 0usize;
    let mut i = 0;
    let limit = bytes.len().min(65_536);
    while i < limit {
        match bytes[i] {
            b'\r' => {
                if i + 1 < limit && bytes[i + 1] == b'\n' {
                    crlf += 1;
                    i += 2;
                } else {
                    cr += 1;
                    i += 1;
                }
            }
            b'\n' => {
                lf += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    if crlf == 0 && lf == 0 && cr == 0 {
        LineEnding::platform_default()
    } else if crlf >= lf && crlf >= cr {
        LineEnding::Crlf
    } else if lf >= cr {
        LineEnding::Lf
    } else {
        LineEnding::Cr
    }
}

/// Normalize CRLF and CR line endings into canonical LF (`\n`) for internal rope storage.
pub fn normalize_to_lf(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Convert internal LF text into the target line ending.
pub fn apply_line_ending(text: &str, eol: LineEnding) -> String {
    match eol {
        LineEnding::Lf => text.to_owned(),
        LineEnding::Crlf => {
            let mut out = String::with_capacity(text.len() + text.len() / 32);
            for ch in text.chars() {
                if ch == '\n' {
                    out.push_str("\r\n");
                } else {
                    out.push(ch);
                }
            }
            out
        }
        LineEnding::Cr => text.replace('\n', "\r"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_utf8_bom_and_utf16() {
        let sample = "你好，Notepad-- RS!\nLine 2";
        for enc in [
            TextEncoding::Utf8,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf16LeBom,
            TextEncoding::Utf16BeBom,
            TextEncoding::Gbk,
        ] {
            let encoded = encode_str(sample, enc);
            let detected = detect_encoding(&encoded);
            assert!(!detected.is_likely_binary);
            if matches!(
                enc,
                TextEncoding::Utf8
                    | TextEncoding::Utf8Bom
                    | TextEncoding::Utf16LeBom
                    | TextEncoding::Utf16BeBom
                    | TextEncoding::Gbk
            ) {
                assert_eq!(detected.encoding, enc, "failed detection for {:?}", enc);
            }
            assert_eq!(decode_bytes(&encoded, enc), sample);
        }
    }

    #[test]
    fn detect_binary_payload() {
        let bin = vec![0x7F, b'E', b'L', b'F', 0x00, 0x02, 0x01, 0x00];
        let res = detect_encoding(&bin);
        assert!(res.is_likely_binary);
    }

    #[test]
    fn line_ending_conversion() {
        assert_eq!(detect_line_ending("a\r\nb\r\nc"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\nb\nc"), LineEnding::Lf);
        assert_eq!(detect_line_ending("a\rb\rc"), LineEnding::Cr);
        let lf = normalize_to_lf("a\r\nb\rc\nd");
        assert_eq!(lf, "a\nb\nc\nd");
        assert_eq!(apply_line_ending(&lf, LineEnding::Crlf), "a\r\nb\r\nc\r\nd");
        assert_eq!(apply_line_ending(&lf, LineEnding::Cr), "a\rb\rc\rd");
    }
}
