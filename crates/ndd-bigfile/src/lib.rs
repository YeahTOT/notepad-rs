//! Tiered big-file / super-big-file mmap & streaming reader plus Notepad--'s
//! Big Text Processor (streaming encoding conversion & replace) and Universal Text Processor.

pub mod processor;
pub mod reader;

pub use processor::{
    apply_universal_op_text, preview_file_head, process_file_streaming,
    process_file_streaming_with_progress, stream_convert_and_replace,
    stream_convert_and_replace_with_progress, ProcessSummary, UniversalTextOp,
};
pub use reader::{
    recommend_open_mode, BigFileError, BigFileMatch, BigFileReader, BlockIndex, OpenMode,
    OpenRecommendation,
};
