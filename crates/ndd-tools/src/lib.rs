//! Built-in productivity tools matching Notepad--:
//! - File & Text Hash Calculator (MD4, MD5, SHA-1, SHA-256, SHA3-256, Keccak-256)
//! - Base64 & URL Encoder/Decoder
//! - Batch Directory Encoding Converter
//! - Batch File Renamer with dry-run preview
//! - Markdown AST block builder for live preview pane

pub mod batch_encode;
pub mod batch_rename;
pub mod encode_tools;
pub mod hash;
pub mod markdown;

pub use batch_encode::{
    batch_convert_encoding, BatchEncodeOptions, BatchEncodeReport, FileEncodeStatus,
};
pub use batch_rename::{
    execute_batch_rename, preview_batch_rename, BatchRenameOptions, RenamePreview,
};
pub use encode_tools::{base64_decode, base64_encode, url_decode, url_encode};
pub use hash::{hash_bytes, hash_file, hash_file_with_progress, HashAlgorithm};
pub use markdown::{parse_markdown_blocks, MarkdownBlock};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ToolsError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("URL decode error: {0}")]
    UrlDecode(String),
    #[error("Operation cancelled")]
    Cancelled,
}
