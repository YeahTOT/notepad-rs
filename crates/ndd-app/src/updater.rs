//! Non-blocking cross-platform GitHub Releases auto-updater for NotepadRS.
//!
//! - Zero additional TLS/HTTP crate dependencies (uses OS-native `curl` / `wget` / PowerShell,
//!   inheriting system proxies & root certificates, with `CREATE_NO_WINDOW` on Windows).
//! - Numeric SemVer comparison (`v0.10.0 > v0.2.0`, pre-release handling).
//! - Platform-specific asset selection (Windows `.exe`/`.zip`, Ubuntu `.deb`/`.tar.gz`,
//!   macOS `arm64`/`x64` `.dmg`).
//! - Streaming download with atomic progress counters, cooperative cancellation, and strict
//!   SHA-256 verification against the release's `SHA256SUMS.txt` using `ndd-tools`.

use ndd_tools::{hash_file_with_progress, HashAlgorithm};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/YeahTOT/notepad-rs/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/YeahTOT/notepad-rs/releases/latest";
/// Minimum interval between automatic startup checks (12 hours).
pub const AUTO_CHECK_INTERVAL_SECS: u64 = 12 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub release_notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset: Option<ReleaseAsset>,
    pub sha256sums_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate { latest_tag: String },
    Available(Box<UpdateInfo>),
    Error(String),
}

#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub path: PathBuf,
    pub sha256_verified: bool,
    pub sha256_hex: String,
}

#[derive(Debug, Deserialize)]
struct GhReleasePayload {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAssetPayload>,
}

#[derive(Debug, Deserialize)]
struct GhAssetPayload {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Return true if automatic check should run now given `last_check_unix`.
pub fn should_run_auto_check(auto_enabled: bool, last_check_unix: u64, now_unix: u64) -> bool {
    if !auto_enabled {
        return false;
    }
    now_unix.saturating_sub(last_check_unix) >= AUTO_CHECK_INTERVAL_SECS
}

/// Strip leading `v`/`V` and surrounding whitespace from a version tag.
pub fn normalize_version(raw: &str) -> &str {
    raw.trim().trim_start_matches(['v', 'V'])
}

/// Parse `(major, minor, patch, is_prerelease)` from a SemVer-like string.
fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let cleaned = normalize_version(raw);
    if cleaned.is_empty() {
        return None;
    }
    let (core, is_pre) = match cleaned.split_once(['-', '+']) {
        Some((c, rest)) => (c, cleaned.contains('-') && !rest.is_empty()),
        None => (cleaned, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Some((major, minor, patch, is_pre))
}

/// Return `true` when `candidate` is strictly newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver_tuple(current), parse_semver_tuple(candidate))
    else {
        return false;
    };
    match (cand.0, cand.1, cand.2).cmp(&(cur.0, cur.1, cur.2)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cur.3 && !cand.3,
    }
}

/// Select the best matching release asset for the given `(os, arch)`.
pub fn select_platform_asset_for(
    assets: &[ReleaseAsset],
    os: &str,
    arch: &str,
) -> Option<ReleaseAsset> {
    let find_suffix = |suffix: &str| {
        assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(suffix))
            .cloned()
    };

    match os {
        "windows" => find_suffix("-windows-x64-setup.exe")
            .or_else(|| find_suffix("-setup.exe"))
            .or_else(|| find_suffix("-windows-x64-portable.zip"))
            .or_else(|| find_suffix(".exe")),
        "linux" => find_suffix("-ubuntu-amd64.deb")
            .or_else(|| find_suffix(".deb"))
            .or_else(|| find_suffix("-linux-amd64.tar.gz"))
            .or_else(|| find_suffix(".tar.gz")),
        "macos" => {
            if arch == "aarch64" {
                find_suffix("-macos-arm64.dmg")
                    .or_else(|| find_suffix("-macos-x64.dmg"))
                    .or_else(|| find_suffix(".dmg"))
            } else {
                find_suffix("-macos-x64.dmg")
                    .or_else(|| find_suffix("-macos-arm64.dmg"))
                    .or_else(|| find_suffix(".dmg"))
            }
        }
        _ => None,
    }
}

/// Parse a `SHA256SUMS.txt` file and return the lowercase hex digest matching `asset_name`.
pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// Parse GitHub `/releases/latest` JSON payload into an `UpdateCheckOutcome`.
pub fn parse_github_release_json(
    json_str: &str,
    current_version: &str,
) -> Result<UpdateCheckOutcome, String> {
    let payload: GhReleasePayload =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid release JSON: {e}"))?;

    if payload.draft || payload.prerelease {
        return Ok(UpdateCheckOutcome::UpToDate {
            latest_tag: format!("v{}", normalize_version(current_version)),
        });
    }

    let version = normalize_version(&payload.tag_name).to_owned();
    if !is_newer_version(current_version, &version) {
        return Ok(UpdateCheckOutcome::UpToDate {
            latest_tag: payload.tag_name,
        });
    }

    let assets: Vec<ReleaseAsset> = payload
        .assets
        .into_iter()
        .map(|a| ReleaseAsset {
            name: a.name,
            download_url: a.browser_download_url,
            size: a.size,
        })
        .collect();

    let sha256sums_url = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.download_url.clone());

    let matched = select_platform_asset_for(&assets, std::env::consts::OS, std::env::consts::ARCH);

    Ok(UpdateCheckOutcome::Available(Box::new(UpdateInfo {
        tag_name: payload.tag_name.clone(),
        version,
        title: payload
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(payload.tag_name),
        release_notes: payload.body.unwrap_or_default(),
        html_url: payload
            .html_url
            .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned()),
        published_at: payload.published_at.unwrap_or_default(),
        asset: matched,
        sha256sums_url,
    })))
}

#[cfg(target_os = "windows")]
fn configure_hidden(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn configure_hidden(_cmd: &mut Command) {}

/// Fetch a UTF-8 HTTPS response body using the OS-native client (`curl`, with fallback).
fn http_get_text(url: &str) -> Result<String, String> {
    let ua = format!("NotepadRS/{CURRENT_VERSION}");
    let curl_bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };

    let mut cmd = Command::new(curl_bin);
    configure_hidden(&mut cmd);
    cmd.args([
        "-fsSL",
        "--connect-timeout",
        "8",
        "--max-time",
        "15",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        &format!("User-Agent: {ua}"),
        url,
    ]);

    match cmd.output() {
        Ok(out) if out.status.success() => {
            return String::from_utf8(out.stdout)
                .map_err(|e| format!("Invalid UTF-8 response: {e}"));
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            if !cfg!(target_os = "linux") {
                return Err(if err.is_empty() {
                    format!("HTTP request failed ({})", out.status)
                } else {
                    err
                });
            }
        }
        Err(_) => {
            // Fall through to platform fallback below.
        }
    }

    #[cfg(target_os = "linux")]
    {
        let out = Command::new("wget")
            .args([
                "-qO-",
                "--timeout=15",
                &format!("--header=User-Agent: {ua}"),
                "--header=Accept: application/vnd.github+json",
                url,
            ])
            .output()
            .map_err(|e| format!("Neither curl nor wget available: {e}"))?;
        if out.status.success() {
            return String::from_utf8(out.stdout)
                .map_err(|e| format!("Invalid UTF-8 response: {e}"));
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if err.is_empty() {
            format!("HTTP request failed ({})", out.status)
        } else {
            err
        })
    }

    #[cfg(target_os = "windows")]
    {
        let escaped_url = url.replace('\'', "''");
        let ps = format!(
            "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             (Invoke-WebRequest -UseBasicParsing -TimeoutSec 15 -Headers @{{'User-Agent'='{ua}'; 'Accept'='application/vnd.github+json'}} -Uri '{escaped_url}').Content"
        );
        let mut cmd = Command::new("powershell");
        configure_hidden(&mut cmd);
        let out = cmd
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .output()
            .map_err(|e| format!("Unable to invoke curl.exe or PowerShell: {e}"))?;
        if out.status.success() {
            return String::from_utf8(out.stdout)
                .map_err(|e| format!("Invalid UTF-8 response: {e}"));
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(if err.is_empty() {
            format!("HTTP request failed ({})", out.status)
        } else {
            err
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err("Unable to run curl to check for updates".into())
    }
}

/// Check GitHub Releases for a newer version of NotepadRS (blocking; run on a background thread).
pub fn check_for_updates_blocking() -> UpdateCheckOutcome {
    match http_get_text(RELEASES_LATEST_API) {
        Ok(body) => match parse_github_release_json(&body, CURRENT_VERSION) {
            Ok(outcome) => outcome,
            Err(e) => UpdateCheckOutcome::Error(e),
        },
        Err(e) => UpdateCheckOutcome::Error(e),
    }
}

/// Download a release asset to `%TEMP%/notepad-rs-updates/<asset.name>`, tracking byte progress,
/// supporting cancellation, and verifying its SHA-256 checksum when `SHA256SUMS.txt` is available.
pub fn download_update_with_progress(
    asset: &ReleaseAsset,
    sha256sums_url: Option<&str>,
    cancel: &Arc<AtomicBool>,
    progress: &Arc<AtomicU64>,
    total: &Arc<AtomicU64>,
) -> Result<DownloadOutcome, String> {
    if !asset.download_url.starts_with("https://") {
        return Err("Refusing non-HTTPS download URL".into());
    }
    let safe_name = Path::new(&asset.name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid asset filename".to_owned())?;

    let update_dir = std::env::temp_dir().join("notepad-rs-updates");
    fs::create_dir_all(&update_dir)
        .map_err(|e| format!("Failed to create temp update dir: {e}"))?;

    let final_path = update_dir.join(safe_name);
    let part_path = update_dir.join(format!("{safe_name}.part"));
    let _ = fs::remove_file(&part_path);

    total.store(asset.size.max(1), Ordering::Relaxed);
    progress.store(0, Ordering::Relaxed);

    let curl_bin = if cfg!(target_os = "windows") {
        "curl.exe"
    } else {
        "curl"
    };
    let ua = format!("NotepadRS/{CURRENT_VERSION}");
    let mut cmd = Command::new(curl_bin);
    configure_hidden(&mut cmd);
    cmd.args([
        "-fSL",
        "--connect-timeout",
        "12",
        "-H",
        &format!("User-Agent: {ua}"),
        "-o",
    ])
    .arg(&part_path)
    .arg(&asset.download_url)
    .stdout(Stdio::null())
    .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {curl_bin}: {e}"))?;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&part_path);
            return Err("Cancelled".into());
        }
        if let Ok(meta) = fs::metadata(&part_path) {
            let downloaded = meta.len();
            progress.store(downloaded, Ordering::Relaxed);
            if downloaded > total.load(Ordering::Relaxed) {
                total.store(downloaded, Ordering::Relaxed);
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let _ = fs::remove_file(&part_path);
                    return Err(format!("Download failed ({status})"));
                }
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(&part_path);
                return Err(format!("Download wait error: {e}"));
            }
        }
    }

    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(&part_path);
        return Err("Cancelled".into());
    }

    let _ = fs::remove_file(&final_path);
    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Failed to finalize downloaded file: {e}"))?;

    if let Ok(meta) = fs::metadata(&final_path) {
        total.store(meta.len().max(1), Ordering::Relaxed);
        progress.store(meta.len(), Ordering::Relaxed);
    }

    // Compute SHA-256 digest and verify against SHA256SUMS.txt if published.
    let hash_cur = Arc::new(AtomicU64::new(0));
    let hash_tot = Arc::new(AtomicU64::new(0));
    let actual_sha256 = hash_file_with_progress(
        &final_path,
        HashAlgorithm::Sha256,
        cancel,
        &hash_cur,
        &hash_tot,
    )
    .map_err(|e| format!("SHA-256 calculation failed: {e}"))?
    .to_ascii_lowercase();

    let mut sha256_verified = false;
    if let Some(sums_url) = sha256sums_url {
        if let Ok(sums_text) = http_get_text(sums_url) {
            if let Some(expected) = parse_sha256_for_asset(&sums_text, safe_name) {
                if expected != actual_sha256 {
                    let _ = fs::remove_file(&final_path);
                    return Err(format!(
                        "SHA-256 mismatch: expected {expected}, got {actual_sha256}"
                    ));
                }
                sha256_verified = true;
            }
        }
    }

    Ok(DownloadOutcome {
        path: final_path,
        sha256_verified,
        sha256_hex: actual_sha256,
    })
}

/// Launch the downloaded installer (or open its containing folder for portable archives).
/// Returns `Ok(true)` if the caller should gracefully request closing the editor (e.g. Windows Setup).
pub fn launch_downloaded_update(path: &Path) -> Result<bool, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    #[cfg(target_os = "windows")]
    {
        if ext == "exe" {
            Command::new(path)
                .args(["/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
                .spawn()
                .map_err(|e| format!("Failed to launch installer: {e}"))?;
            return Ok(true);
        }
        Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| format!("Failed to open Explorer: {e}"))?;
        Ok(false)
    }

    #[cfg(target_os = "macos")]
    {
        if ext == "dmg" {
            Command::new("open")
                .arg(path)
                .spawn()
                .map_err(|e| format!("Failed to open DMG: {e}"))?;
        } else {
            Command::new("open")
                .args(["-R"])
                .arg(path)
                .spawn()
                .map_err(|e| format!("Failed to reveal download in Finder: {e}"))?;
        }
        Ok(false)
    }

    #[cfg(target_os = "linux")]
    {
        let target: &Path = if ext == "deb" {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open downloaded update: {e}"))?;
        Ok(false)
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = ext;
        Err("Unsupported OS for launching update installer".into())
    }
}

/// Reveal the folder containing the downloaded update file.
pub fn open_download_folder(path: &Path) -> Result<(), String> {
    let dir = path.parent().unwrap_or(path);
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
        let _ = dir;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R"])
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        let _ = dir;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = dir;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_multi_digit_and_prerelease() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(is_newer_version("0.1.0-rc.1", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "0.1.0-beta.1"));
    }

    #[test]
    fn auto_check_interval_and_disable_respected() {
        assert!(!should_run_auto_check(false, 0, 100_000));
        assert!(should_run_auto_check(true, 0, AUTO_CHECK_INTERVAL_SECS));
        assert!(!should_run_auto_check(
            true,
            100_000,
            100_000 + AUTO_CHECK_INTERVAL_SECS - 1
        ));
        assert!(should_run_auto_check(
            true,
            100_000,
            100_000 + AUTO_CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn platform_asset_selection_and_sha256_parsing() {
        let assets = vec![
            ReleaseAsset {
                name: "notepad-rs-0.2.0-windows-x64-setup.exe".into(),
                download_url: "https://example.com/setup.exe".into(),
                size: 6_100_000,
            },
            ReleaseAsset {
                name: "notepad-rs-0.2.0-ubuntu-amd64.deb".into(),
                download_url: "https://example.com/app.deb".into(),
                size: 5_900_000,
            },
            ReleaseAsset {
                name: "notepad-rs-0.2.0-macos-arm64.dmg".into(),
                download_url: "https://example.com/arm64.dmg".into(),
                size: 5_900_000,
            },
            ReleaseAsset {
                name: "notepad-rs-0.2.0-macos-x64.dmg".into(),
                download_url: "https://example.com/x64.dmg".into(),
                size: 6_300_000,
            },
        ];

        assert_eq!(
            select_platform_asset_for(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "notepad-rs-0.2.0-windows-x64-setup.exe"
        );
        assert_eq!(
            select_platform_asset_for(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "notepad-rs-0.2.0-ubuntu-amd64.deb"
        );
        assert_eq!(
            select_platform_asset_for(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "notepad-rs-0.2.0-macos-arm64.dmg"
        );
        assert_eq!(
            select_platform_asset_for(&assets, "macos", "x86_64")
                .unwrap()
                .name,
            "notepad-rs-0.2.0-macos-x64.dmg"
        );

        let sums = "\
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  notepad-rs-0.2.0-windows-x64-setup.exe
fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210  notepad-rs-0.2.0-ubuntu-amd64.deb
";
        assert_eq!(
            parse_sha256_for_asset(sums, "notepad-rs-0.2.0-windows-x64-setup.exe").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(parse_sha256_for_asset(sums, "missing.exe"), None);
    }

    #[test]
    fn parse_github_release_detects_update_and_uptodate() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "name": "NotepadRS v0.2.0",
            "body": "- Added auto-updater",
            "html_url": "https://github.com/YeahTOT/notepad-rs/releases/tag/v0.2.0",
            "published_at": "2026-12-26T00:00:00Z",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "notepad-rs-0.2.0-ubuntu-amd64.deb",
                    "browser_download_url": "https://example.com/notepad-rs-0.2.0-ubuntu-amd64.deb",
                    "size": 5900000
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://example.com/SHA256SUMS.txt",
                    "size": 600
                }
            ]
        }"#;

        match parse_github_release_json(json, "0.1.0").unwrap() {
            UpdateCheckOutcome::Available(info) => {
                assert_eq!(info.version, "0.2.0");
                assert!(info.sha256sums_url.is_some());
                assert!(info.release_notes.contains("auto-updater"));
            }
            other => panic!("expected Available, got {other:?}"),
        }

        match parse_github_release_json(json, "0.2.0").unwrap() {
            UpdateCheckOutcome::UpToDate { latest_tag } => assert_eq!(latest_tag, "v0.2.0"),
            other => panic!("expected UpToDate, got {other:?}"),
        }
    }
}
