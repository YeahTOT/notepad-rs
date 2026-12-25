//! Cross-platform Single-Instance IPC so opening files from a shell or file manager
//! forwards paths to an already-running Notepad-- RS window instead of spawning duplicates.
//! - Unix (Linux/macOS): Unix domain socket (`~/.config/notepad-rs/notepad-rs.sock`)
//! - Windows: loopback TCP listener (`127.0.0.1:0`) with port recorded in `instance.lock`

use crate::AppConfig;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Incoming activation message from a secondary launch.
#[derive(Debug, Clone)]
pub struct SingleInstanceMessage {
    pub files: Vec<PathBuf>,
}

/// Default IPC endpoint path inside the user config directory.
pub fn default_endpoint_path() -> PathBuf {
    #[cfg(unix)]
    {
        AppConfig::config_dir().join("notepad-rs.sock")
    }
    #[cfg(not(unix))]
    {
        AppConfig::config_dir().join("instance.lock")
    }
}

/// Try sending file paths (or an empty focus signal) to an existing running instance.
/// Returns `true` if delivered successfully and the caller should exit immediately.
pub fn try_send_to_existing_instance(files: &[PathBuf]) -> bool {
    try_send_to_existing_at(&default_endpoint_path(), files)
}

/// Send `files` to a listener bound at `endpoint`.
pub fn try_send_to_existing_at(endpoint: &Path, files: &[PathBuf]) -> bool {
    let payload_strings: Vec<String> = files
        .iter()
        .map(|p| {
            fs::canonicalize(p)
                .unwrap_or_else(|_| p.clone())
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let Ok(mut line) = serde_json::to_string(&payload_strings) else {
        return false;
    };
    line.push('\n');

    #[cfg(unix)]
    {
        use std::os::unix::net::UnixStream;
        let Ok(mut stream) = UnixStream::connect(endpoint) else {
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
        stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok()
    }

    #[cfg(not(unix))]
    {
        use std::net::TcpStream;
        let Ok(content) = fs::read_to_string(endpoint) else {
            return false;
        };
        let Ok(port) = content.trim().parse::<u16>() else {
            return false;
        };
        let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
            return false;
        };
        let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
        stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok()
    }
}

/// Background IPC server receiving file-open requests from secondary invocations.
pub struct SingleInstanceServer {
    rx: Receiver<SingleInstanceMessage>,
    stop: Arc<AtomicBool>,
    endpoint: PathBuf,
}

impl SingleInstanceServer {
    /// Start listening at the default user-config IPC endpoint.
    pub fn start() -> Option<Self> {
        Self::start_at(default_endpoint_path())
    }

    /// Start listening at an explicit `endpoint` path (useful for isolated tests).
    pub fn start_at(endpoint: PathBuf) -> Option<Self> {
        if let Some(parent) = endpoint.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        #[cfg(unix)]
        {
            use std::os::unix::net::UnixListener;
            // Remove stale socket file left over by a previous crashed process.
            if endpoint.exists() {
                let _ = fs::remove_file(&endpoint);
            }
            let listener = UnixListener::bind(&endpoint).ok()?;
            let _ = listener.set_nonblocking(true);
            thread::Builder::new()
                .name("ndd-single-instance".into())
                .spawn(move || {
                    while !stop_bg.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let mut reader = BufReader::new(stream);
                                let mut line = String::new();
                                if reader.read_line(&mut line).is_ok() {
                                    if let Ok(paths) =
                                        serde_json::from_str::<Vec<String>>(line.trim())
                                    {
                                        let files = paths.into_iter().map(PathBuf::from).collect();
                                        let _ = tx.send(SingleInstanceMessage { files });
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(80));
                            }
                            Err(_) => break,
                        }
                    }
                })
                .ok()?;
        }

        #[cfg(not(unix))]
        {
            use std::net::TcpListener;
            let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
            let port = listener.local_addr().ok()?.port();
            fs::write(&endpoint, port.to_string()).ok()?;
            let _ = listener.set_nonblocking(true);
            thread::Builder::new()
                .name("ndd-single-instance".into())
                .spawn(move || {
                    while !stop_bg.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let mut reader = BufReader::new(stream);
                                let mut line = String::new();
                                if reader.read_line(&mut line).is_ok() {
                                    if let Ok(paths) =
                                        serde_json::from_str::<Vec<String>>(line.trim())
                                    {
                                        let files = paths.into_iter().map(PathBuf::from).collect();
                                        let _ = tx.send(SingleInstanceMessage { files });
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                thread::sleep(Duration::from_millis(80));
                            }
                            Err(_) => break,
                        }
                    }
                })
                .ok()?;
        }

        Some(Self { rx, stop, endpoint })
    }

    /// Non-blocking poll of any activation messages queued since the last check.
    pub fn poll_messages(&self) -> Vec<SingleInstanceMessage> {
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            out.push(msg);
        }
        out
    }
}

impl Drop for SingleInstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = fs::remove_file(&self.endpoint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn single_instance_ipc_roundtrip() {
        let dir = tempdir().unwrap();
        let endpoint = dir.path().join("test-ndd.sock");
        let server = SingleInstanceServer::start_at(endpoint.clone()).unwrap();

        let demo = dir.path().join("hello.rs");
        fs::write(&demo, "fn main() {}").unwrap();
        assert!(try_send_to_existing_at(
            &endpoint,
            std::slice::from_ref(&demo)
        ));

        let mut received = Vec::new();
        for _ in 0..20 {
            received = server.poll_messages();
            if !received.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].files.len(), 1);
        assert!(received[0].files[0].ends_with("hello.rs"));
    }
}
