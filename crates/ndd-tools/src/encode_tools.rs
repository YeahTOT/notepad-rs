//! Base64 and URL percent-encoding / decoding tool (matching Notepad-- v3.7 `Base64/Url`).

use crate::ToolsError;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

pub fn base64_encode(input: &str) -> String {
    STANDARD.encode(input.as_bytes())
}

pub fn base64_decode(input: &str) -> Result<String, ToolsError> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = STANDARD.decode(cleaned)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Percent-encode a string for URLs (RFC 3986 unreserved characters remain intact).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

/// Percent-decode a URL-encoded string (handles `%XX` and `+` as space).
pub fn url_decode(input: &str) -> Result<String, ToolsError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return Err(ToolsError::UrlDecode("Incomplete % sequence".into()));
                }
                let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3])
                    .map_err(|_| ToolsError::UrlDecode("Invalid UTF-8 in % sequence".into()))?;
                let val = u8::from_str_radix(hex_str, 16)
                    .map_err(|_| ToolsError::UrlDecode(format!("Invalid hex: %{hex_str}")))?;
                out.push(val);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_url_roundtrip() {
        let s = "Hello 你好 Notepad-- RS!";
        let b64 = base64_encode(s);
        assert_eq!(base64_decode(&b64).unwrap(), s);

        let url = url_encode(s);
        assert!(!url.contains(' '));
        assert_eq!(url_decode(&url).unwrap(), s);
    }
}
