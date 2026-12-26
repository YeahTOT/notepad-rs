//! Non-blocking background worker manager for long-running operations:
//! - Parallel Directory Search & Replace
//! - Recursive Directory Compare
//! - BigFile Indexed Open & Full-File Search
//! - Streaming BigFile Convert/Replace & Universal File Processor
//! - Streaming File Cryptographic Hashing
//!
//! Each job exposes atomic progress counters (`current`, `total`) and a cooperative
//! cancellation flag (`cancel`) rendered directly in the status bar with a Cancel button.

use ndd_bigfile::{
    process_file_streaming_with_progress, stream_convert_and_replace_with_progress, BigFileMatch,
    BigFileReader, OpenMode, ProcessSummary, UniversalTextOp,
};
use ndd_core::{document::FileChangeCheck, ExternalFileChange, LineEnding, TextEncoding};
use ndd_diff::{compare_directories_with_progress, DirCompareOptions, DirDiffSummary};
use ndd_search::{
    find_in_directory_with_progress, replace_in_directory_with_progress, DirReplaceSummary,
    DirectorySearchOptions, FileSearchResult,
};
use ndd_tools::{hash_file_with_progress, HashAlgorithm};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

/// A sleeping or disconnected drive may block metadata calls indefinitely.
/// Keep one worker and at most one queued batch, even across long stalls.
pub struct FileMonitor {
    requests: mpsc::SyncSender<Vec<FileChangeCheck>>,
    pub changes: Receiver<(FileChangeCheck, ExternalFileChange)>,
}

impl FileMonitor {
    pub fn start(ctx: egui::Context) -> Option<Self> {
        let (requests, batches) = mpsc::sync_channel::<Vec<FileChangeCheck>>(1);
        let (tx, changes) = mpsc::channel();
        thread::Builder::new()
            .name("ndd-file-monitor".into())
            .spawn(move || {
                for batch in batches {
                    for check in batch {
                        let change = check.check();
                        if change != ExternalFileChange::None {
                            if tx.send((check, change)).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                    }
                }
            })
            .ok()?;
        Some(Self { requests, changes })
    }

    pub fn submit(&self, batch: Vec<FileChangeCheck>) {
        // A busy worker will catch up on the next periodic check.
        let _ = self.requests.try_send(batch);
    }
}

pub enum JobCompletion {
    DirSearch {
        query: String,
        result: Result<Vec<FileSearchResult>, String>,
    },
    DirReplace {
        result: Result<DirReplaceSummary, String>,
    },
    DirCompare {
        left: PathBuf,
        right: PathBuf,
        options: DirCompareOptions,
        target_tab: Option<usize>,
        result: Result<DirDiffSummary, String>,
    },
    BigFileOpen {
        path: PathBuf,
        result: Result<BigFileReader, String>,
    },
    BigFileSearch {
        tab_idx: usize,
        result: Result<Vec<BigFileMatch>, String>,
    },
    BigFileConvert {
        result: Result<ProcessSummary, String>,
    },
    BigFileUniversal {
        result: Result<ProcessSummary, String>,
    },
    FileHash {
        algo: HashAlgorithm,
        result: Result<String, String>,
    },
    UpdateDownload {
        version: String,
        result: Result<crate::updater::DownloadOutcome, String>,
    },
}

struct ActiveJob {
    label: String,
    current_u64: Arc<AtomicU64>,
    total_u64: Arc<AtomicU64>,
    current_usize: Arc<AtomicUsize>,
    total_usize: Arc<AtomicUsize>,
    use_u64: bool,
    cancel: Arc<AtomicBool>,
    rx: Receiver<JobCompletion>,
}

impl ActiveJob {
    fn fraction(&self) -> f32 {
        let (cur, tot) = if self.use_u64 {
            (
                self.current_u64.load(Ordering::Relaxed) as f64,
                self.total_u64.load(Ordering::Relaxed) as f64,
            )
        } else {
            (
                self.current_usize.load(Ordering::Relaxed) as f64,
                self.total_usize.load(Ordering::Relaxed) as f64,
            )
        };
        if tot > 0.0 {
            (cur / tot).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

#[derive(Default)]
pub struct BackgroundJobManager {
    jobs: Vec<ActiveJob>,
}

impl BackgroundJobManager {
    pub fn has_active(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Return `(label, progress_fraction, cancel_handle)` for the primary active job.
    pub fn primary_status(&self) -> Option<(&str, f32, Arc<AtomicBool>)> {
        let job = self.jobs.first()?;
        Some((job.label.as_str(), job.fraction(), Arc::clone(&job.cancel)))
    }

    /// Non-blocking drain of any finished background jobs.
    pub fn poll_completed(&mut self) -> Vec<JobCompletion> {
        let mut done = Vec::new();
        let mut idx = 0;
        while idx < self.jobs.len() {
            match self.jobs[idx].rx.try_recv() {
                Ok(comp) => {
                    done.push(comp);
                    self.jobs.remove(idx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.jobs.remove(idx);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    idx += 1;
                }
            }
        }
        done
    }

    fn push_usize_job<F>(&mut self, label: String, worker: F)
    where
        F: FnOnce(Arc<AtomicBool>, Arc<AtomicUsize>, Arc<AtomicUsize>) -> JobCompletion
            + Send
            + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cur = Arc::new(AtomicUsize::new(0));
        let tot = Arc::new(AtomicUsize::new(0));
        let c_bg = Arc::clone(&cancel);
        let cur_bg = Arc::clone(&cur);
        let tot_bg = Arc::clone(&tot);
        let _ = thread::Builder::new()
            .name("ndd-bg-job".into())
            .spawn(move || {
                let comp = worker(c_bg, cur_bg, tot_bg);
                let _ = tx.send(comp);
            });
        self.jobs.push(ActiveJob {
            label,
            current_u64: Arc::new(AtomicU64::new(0)),
            total_u64: Arc::new(AtomicU64::new(0)),
            current_usize: cur,
            total_usize: tot,
            use_u64: false,
            cancel,
            rx,
        });
    }

    fn push_u64_job<F>(&mut self, label: String, worker: F)
    where
        F: FnOnce(Arc<AtomicBool>, Arc<AtomicU64>, Arc<AtomicU64>) -> JobCompletion
            + Send
            + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cur = Arc::new(AtomicU64::new(0));
        let tot = Arc::new(AtomicU64::new(0));
        let c_bg = Arc::clone(&cancel);
        let cur_bg = Arc::clone(&cur);
        let tot_bg = Arc::clone(&tot);
        let _ = thread::Builder::new()
            .name("ndd-bg-job".into())
            .spawn(move || {
                let comp = worker(c_bg, cur_bg, tot_bg);
                let _ = tx.send(comp);
            });
        self.jobs.push(ActiveJob {
            label,
            current_u64: cur,
            total_u64: tot,
            current_usize: Arc::new(AtomicUsize::new(0)),
            total_usize: Arc::new(AtomicUsize::new(0)),
            use_u64: true,
            cancel,
            rx,
        });
    }

    pub fn spawn_dir_search(&mut self, label: String, opts: DirectorySearchOptions) {
        let query = opts.search.query.clone();
        self.push_usize_job(label, move |cancel, progress, total| {
            let result = find_in_directory_with_progress(&opts, &cancel, &progress, &total)
                .map_err(|e| e.to_string());
            JobCompletion::DirSearch { query, result }
        });
    }

    pub fn spawn_dir_replace(&mut self, label: String, opts: DirectorySearchOptions) {
        self.push_usize_job(label, move |cancel, progress, total| {
            let result = replace_in_directory_with_progress(&opts, &cancel, &progress, &total)
                .map_err(|e| e.to_string());
            JobCompletion::DirReplace { result }
        });
    }

    pub fn spawn_dir_compare(
        &mut self,
        label: String,
        left: PathBuf,
        right: PathBuf,
        options: DirCompareOptions,
        target_tab: Option<usize>,
    ) {
        self.push_usize_job(label, move |cancel, progress, total| {
            let result = compare_directories_with_progress(
                &left, &right, &options, &cancel, &progress, &total,
            )
            .map_err(|e| e.to_string());
            JobCompletion::DirCompare {
                left,
                right,
                options,
                target_tab,
                result,
            }
        });
    }

    pub fn spawn_big_file_open(&mut self, label: String, path: PathBuf) {
        self.push_u64_job(label, move |cancel, progress, total| {
            let result =
                BigFileReader::open_indexed_with_progress(&path, None, &cancel, &progress, &total)
                    .map_err(|e| e.to_string());
            JobCompletion::BigFileOpen { path, result }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_big_file_search(
        &mut self,
        label: String,
        tab_idx: usize,
        path: PathBuf,
        mode: OpenMode,
        encoding: TextEncoding,
        query: String,
        match_case: bool,
        use_regex: bool,
        max_hits: usize,
    ) {
        self.push_usize_job(label, move |cancel, progress, total| {
            let reader_res = match mode {
                OpenMode::BigTextIndexed => BigFileReader::open_indexed(&path, Some(encoding)),
                OpenMode::HugeLineChunked => {
                    BigFileReader::open_huge_line_chunked(&path, Some(encoding), 4096)
                }
                _ => BigFileReader::open_super_big(&path, Some(encoding)),
            };
            let result = reader_res
                .and_then(|reader| {
                    reader.search_with_progress(
                        &query, match_case, use_regex, max_hits, &cancel, &progress, &total,
                    )
                })
                .map_err(|e| e.to_string());
            JobCompletion::BigFileSearch { tab_idx, result }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_big_file_convert(
        &mut self,
        label: String,
        src: PathBuf,
        dst: PathBuf,
        src_encoding: TextEncoding,
        dst_encoding: TextEncoding,
        target_eol: LineEnding,
        find_pattern: Option<String>,
        replace_with: String,
        use_regex: bool,
        match_case: bool,
    ) {
        self.push_u64_job(label, move |cancel, progress, total| {
            let result = stream_convert_and_replace_with_progress(
                &src,
                &dst,
                src_encoding,
                dst_encoding,
                target_eol,
                find_pattern.as_deref(),
                &replace_with,
                use_regex,
                match_case,
                &cancel,
                &progress,
                &total,
            )
            .map_err(|e| e.to_string());
            JobCompletion::BigFileConvert { result }
        });
    }

    pub fn spawn_big_file_universal(
        &mut self,
        label: String,
        src: PathBuf,
        dst: PathBuf,
        src_encoding: TextEncoding,
        dst_encoding: TextEncoding,
        op: UniversalTextOp,
    ) {
        self.push_u64_job(label, move |cancel, progress, total| {
            let result = process_file_streaming_with_progress(
                &src,
                &dst,
                src_encoding,
                dst_encoding,
                &op,
                &cancel,
                &progress,
                &total,
            )
            .map_err(|e| e.to_string());
            JobCompletion::BigFileUniversal { result }
        });
    }

    pub fn spawn_file_hash(&mut self, label: String, path: PathBuf, algo: HashAlgorithm) {
        self.push_u64_job(label, move |cancel, progress, total| {
            let result = hash_file_with_progress(&path, algo, &cancel, &progress, &total)
                .map_err(|e| e.to_string());
            JobCompletion::FileHash { algo, result }
        });
    }

    /// Download a release update in the background with byte progress & cancellation handles.
    pub fn spawn_update_download(
        &mut self,
        label: String,
        version: String,
        asset: crate::updater::ReleaseAsset,
        sha256sums_url: Option<String>,
    ) -> (Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicBool>) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cur = Arc::new(AtomicU64::new(0));
        let tot = Arc::new(AtomicU64::new(asset.size.max(1)));
        let c_bg = Arc::clone(&cancel);
        let cur_bg = Arc::clone(&cur);
        let tot_bg = Arc::clone(&tot);
        let _ = thread::Builder::new()
            .name("ndd-update-dl".into())
            .spawn(move || {
                let result = crate::updater::download_update_with_progress(
                    &asset,
                    sha256sums_url.as_deref(),
                    &c_bg,
                    &cur_bg,
                    &tot_bg,
                );
                let _ = tx.send(JobCompletion::UpdateDownload { version, result });
            });
        self.jobs.push(ActiveJob {
            label,
            current_u64: Arc::clone(&cur),
            total_u64: Arc::clone(&tot),
            current_usize: Arc::new(AtomicUsize::new(0)),
            total_usize: Arc::new(AtomicUsize::new(0)),
            use_u64: true,
            cancel: Arc::clone(&cancel),
            rx,
        });
        (cur, tot, cancel)
    }
}
