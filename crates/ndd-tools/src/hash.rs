//! Cryptographic hash calculator supporting all 6 algorithms in Notepad--'s `Md5hash` dialog:
//! MD4, MD5, SHA-1, SHA-256, SHA3-256, and Keccak-256.

use crate::ToolsError;
use md4::Md4;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::Sha256;
use sha3::{Keccak256, Sha3_256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HashAlgorithm {
    Md4,
    #[default]
    Md5,
    Sha1,
    Sha256,
    Sha3_256,
    Keccak256,
}

impl HashAlgorithm {
    pub const ALL: &'static [HashAlgorithm] = &[
        HashAlgorithm::Md4,
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha3_256,
        HashAlgorithm::Keccak256,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Md4 => "MD4",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha3_256 => "SHA3-256",
            Self::Keccak256 => "Keccak-256",
        }
    }
}

/// Compute lowercase hexadecimal digest of an in-memory byte slice.
pub fn hash_bytes(data: &[u8], algo: HashAlgorithm) -> String {
    match algo {
        HashAlgorithm::Md4 => hex::encode(Md4::digest(data)),
        HashAlgorithm::Md5 => hex::encode(Md5::digest(data)),
        HashAlgorithm::Sha1 => hex::encode(Sha1::digest(data)),
        HashAlgorithm::Sha256 => hex::encode(Sha256::digest(data)),
        HashAlgorithm::Sha3_256 => hex::encode(Sha3_256::digest(data)),
        HashAlgorithm::Keccak256 => hex::encode(Keccak256::digest(data)),
    }
}

/// Stream-hash a file in 256 KiB chunks so arbitrarily large files use constant memory.
pub fn hash_file(path: impl AsRef<Path>, algo: HashAlgorithm) -> Result<String, ToolsError> {
    let cancel = AtomicBool::new(false);
    let progress = AtomicU64::new(0);
    let total = AtomicU64::new(0);
    hash_file_with_progress(path, algo, &cancel, &progress, &total)
}

/// Cancellable stream-hash of a file in 256 KiB chunks, updating byte progress.
pub fn hash_file_with_progress(
    path: impl AsRef<Path>,
    algo: HashAlgorithm,
    cancel: &AtomicBool,
    progress_bytes: &AtomicU64,
    total_bytes: &AtomicU64,
) -> Result<String, ToolsError> {
    let mut file = File::open(path)?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    total_bytes.store(size, Ordering::Relaxed);
    let mut buf = vec![0u8; 256 * 1024];

    macro_rules! stream_digest {
        ($hasher:ty) => {{
            let mut h = <$hasher>::new();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(ToolsError::Cancelled);
                }
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
                progress_bytes.fetch_add(n as u64, Ordering::Relaxed);
            }
            Ok(hex::encode(h.finalize()))
        }};
    }

    match algo {
        HashAlgorithm::Md4 => stream_digest!(Md4),
        HashAlgorithm::Md5 => stream_digest!(Md5),
        HashAlgorithm::Sha1 => stream_digest!(Sha1),
        HashAlgorithm::Sha256 => stream_digest!(Sha256),
        HashAlgorithm::Sha3_256 => stream_digest!(Sha3_256),
        HashAlgorithm::Keccak256 => stream_digest!(Keccak256),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(
            hash_bytes(b"hello", HashAlgorithm::Md5),
            "5d41402abc4b2a76b9719d911017c592"
        );
        assert_eq!(
            hash_bytes(b"hello", HashAlgorithm::Sha1),
            "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"
        );
        assert_eq!(
            hash_bytes(b"hello", HashAlgorithm::Sha256),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(hash_bytes(b"hello", HashAlgorithm::Md4).len(), 32);
        assert_eq!(hash_bytes(b"hello", HashAlgorithm::Sha3_256).len(), 64);
        assert_eq!(hash_bytes(b"hello", HashAlgorithm::Keccak256).len(), 64);
    }
}
