//! Updates from GitHub: asks for the latest release, downloads it and puts the new `texflow.exe`
//! in the place of this one. TexFlow is portable, so there is no installer: Windows does not let a
//! running program be overwritten, but it does let it be renamed, so the running file becomes
//! `texflow.exe.old` (deleted the next time TexFlow opens) and the new one takes its name.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use anyhow::{Context, Result, bail};

pub const REPO_URL: &str = "https://github.com/Johnny360/TexFlow";
const LATEST_API: &str = "https://api.github.com/repos/Johnny360/TexFlow/releases/latest";
const AGENT_NAME: &str = "TexFlow-updater";

/// A release on GitHub.
#[derive(Clone, Debug)]
pub struct Release {
    /// Without the "v": "0.3.0".
    pub version: String,
    /// Its page on GitHub.
    pub page: String,
    /// What changed (Markdown).
    pub notes: String,
    /// The download for this computer, when there is one.
    pub asset: Option<Asset>,
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// Hex SHA-256 given by GitHub, to check the download.
    pub sha256: Option<String>,
}

pub fn current() -> &'static str {
    // Debug builds can pretend to be older, to try the update window: TEXFLOW_PRETEND_VERSION=0.1.0
    #[cfg(debug_assertions)]
    {
        static FAKE: OnceLock<Option<String>> = OnceLock::new();
        if let Some(v) = FAKE.get_or_init(|| std::env::var("TEXFLOW_PRETEND_VERSION").ok()) {
            return v;
        }
    }
    env!("CARGO_PKG_VERSION")
}

fn parse_version(s: &str) -> Option<[u64; 3]> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split(['-', '+']).next()?;
    let mut parts = s.split('.').map(|p| p.parse::<u64>().ok());
    let v = [parts.next()??, parts.next().flatten().unwrap_or(0), parts.next().flatten().unwrap_or(0)];
    Some(v)
}

/// `remote` is a later version than `local`.
pub fn is_newer(remote: &str, local: &str) -> bool {
    match (parse_version(remote), parse_version(local)) {
        (Some(r), Some(l)) => r > l,
        _ => false,
    }
}

/// Name of the download for this computer, when the releases have one.
fn asset_suffix() -> Option<&'static str> {
    (cfg!(windows) && cfg!(target_arch = "x86_64")).then_some("windows-x64.zip")
}

fn agent(body_timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(body_timeout))
        .build()
        .into()
}

fn parse_release(json: &str) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let tag = v["tag_name"].as_str().context("no tag_name")?;
    let asset = asset_suffix().and_then(|suffix| {
        v["assets"].as_array()?.iter().find_map(|a| {
            let name = a["name"].as_str()?;
            name.to_ascii_lowercase().ends_with(suffix).then(|| Asset {
                url: a["browser_download_url"].as_str().unwrap_or_default().to_owned(),
                size: a["size"].as_u64().unwrap_or(0),
                sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_ascii_lowercase()),
            })
        })
    });
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_owned(),
        page: v["html_url"].as_str().map_or_else(|| format!("{REPO_URL}/releases/latest"), str::to_owned),
        notes: v["body"].as_str().unwrap_or_default().replace("\r\n", "\n"),
        asset: asset.filter(|a| a.url.starts_with("https://")),
    })
}

/// Asks GitHub for the latest release (blocking).
pub fn fetch_latest() -> Result<Release> {
    let mut resp = agent(Duration::from_secs(30))
        .get(LATEST_API)
        .header("User-Agent", AGENT_NAME)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    parse_release(&resp.body_mut().read_to_string()?)
}

/// Looks for a newer version in the background.
pub struct Checker {
    rx: Option<mpsc::Receiver<Result<Release>>>,
    /// The user asked (Help menu): say so also when there is nothing new.
    pub manual: bool,
}

impl Checker {
    pub fn start(manual: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fetch_latest());
        });
        Self { rx: Some(rx), manual }
    }

    /// The answer, once it has arrived.
    pub fn poll(&mut self) -> Option<Result<Release>> {
        let r = self.rx.as_ref()?.try_recv().ok()?;
        self.rx = None;
        Some(r)
    }
}

// ------------------------------------------------------------------------------------ install

/// Where this program was started from (kept from the start: after the swap the running file
/// has another name).
fn exe_path() -> Option<&'static Path> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok().and_then(|p| p.canonicalize().ok().or(Some(p)))).as_deref()
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Deletes what an earlier update left next to the program (`.old`: the previous version, which
/// may still be closing, so this keeps trying for a while).
pub fn clean_leftovers() {
    let Some(exe) = exe_path() else { return };
    let (old, new) = (with_suffix(exe, ".old"), with_suffix(exe, ".new"));
    let _ = std::fs::remove_file(&new);
    if old.exists() {
        std::thread::spawn(move || {
            for _ in 0..60 {
                if std::fs::remove_file(&old).is_ok() || !old.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

/// Puts `new` in the place of `exe`. The running file becomes `exe.old`; if the second step fails
/// the first one is undone, so the program is never missing.
pub fn swap(exe: &Path, new: &Path) -> std::io::Result<()> {
    let old = with_suffix(exe, ".old");
    if old.exists() {
        std::fs::remove_file(&old)?;
    }
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e);
    }
    Ok(())
}

/// Takes the program out of a release zip.
fn exe_from_zip(zip: &[u8]) -> Result<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    let want = if cfg!(windows) { "texflow.exe" } else { "texflow" };
    let i = (0..z.len())
        .find(|&i| z.by_index(i).is_ok_and(|f| f.is_file() && f.name().is_ok_and(|n| n.rsplit(['/', '\\']).next().is_some_and(|n| n.eq_ignore_ascii_case(want)))))
        .context("the download does not contain TexFlow")?;
    let mut out = Vec::new();
    z.by_index(i)?.read_to_end(&mut out)?;
    if out.len() < 100_000 {
        bail!("the program in the download is too small");
    }
    Ok(out)
}

/// A download in progress, shared with its thread.
#[derive(Default)]
pub struct Download {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    result: Mutex<Option<Result<(), InstallError>>>,
}

impl Download {
    /// Its end: `None` while it runs.
    pub fn result(&self) -> Option<Result<(), InstallError>> {
        self.result.lock().ok()?.take()
    }
}

#[derive(Debug)]
pub enum InstallError {
    Cancelled,
    /// The folder of the program cannot be written (Program Files, read-only drive…).
    NoPermission(String),
    Other(String),
}

/// Downloads and installs `asset` in a thread.
pub fn start_install(asset: Asset) -> Arc<Download> {
    let dl = Arc::new(Download::default());
    dl.total.store(asset.size, Ordering::Relaxed);
    let d = dl.clone();
    std::thread::spawn(move || {
        let r = match exe_path() {
            Some(exe) => install(exe, &asset, &d),
            None => Err(InstallError::Other("where is TexFlow?".into())),
        };
        if let Ok(mut slot) = d.result.lock() {
            *slot = Some(r);
        }
    });
    dl
}

fn install(exe: &Path, asset: &Asset, dl: &Download) -> Result<(), InstallError> {
    let other = |e: &dyn std::fmt::Display| InstallError::Other(e.to_string());
    let new = with_suffix(exe, ".new");
    // Can the folder be written? Asked before downloading anything.
    let mut file = std::fs::File::create(&new).map_err(|e| InstallError::NoPermission(e.to_string()))?;
    let r = (|| {
        let mut resp = agent(Duration::from_secs(600)).get(&asset.url).header("User-Agent", AGENT_NAME).call().map_err(|e| other(&e))?;
        if let Some(n) = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()) {
            dl.total.store(n, Ordering::Relaxed);
        }
        let mut reader = resp.body_mut().with_config().limit(512 * 1024 * 1024).reader();
        let mut data = Vec::with_capacity(asset.size as usize);
        let mut buf = [0u8; 64 * 1024];
        loop {
            if dl.cancel.load(Ordering::Relaxed) {
                return Err(InstallError::Cancelled);
            }
            let n = reader.read(&mut buf).map_err(|e| other(&e))?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n]);
            dl.done.store(data.len() as u64, Ordering::Relaxed);
        }
        if let Some(want) = &asset.sha256 {
            use sha2::Digest;
            let got: String = sha2::Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
            if &got != want {
                return Err(other(&"the download is damaged (its checksum does not match)"));
            }
        }
        let program = exe_from_zip(&data).map_err(|e| other(&e))?;
        if dl.cancel.load(Ordering::Relaxed) {
            return Err(InstallError::Cancelled);
        }
        std::io::Write::write_all(&mut file, &program).map_err(|e| other(&e))?;
        file.sync_all().map_err(|e| other(&e))?;
        drop(file);
        swap(exe, &new).map_err(|e| InstallError::NoPermission(e.to_string()))
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    r
}

/// Opens the (new) program again with these files, after this one closes.
pub fn restart(files: &[PathBuf]) -> std::io::Result<()> {
    let exe = exe_path().ok_or_else(|| std::io::Error::other("where is TexFlow?"))?;
    std::process::Command::new(exe).args(files).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v0.3.0", "0.2.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1", "0.9.0"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("nightly", "0.2.0"));
        assert!(is_newer("0.2.1-beta", "0.2.0"));
    }

    #[test]
    fn reads_a_github_release() {
        let json = r#"{"tag_name":"v0.3.0","html_url":"https://github.com/Johnny360/TexFlow/releases/tag/v0.3.0","body":"Hi\r\nthere",
            "assets":[{"name":"TexFlow-v0.3.0-windows-x64.zip","browser_download_url":"https://github.com/x.zip","size":123,"digest":"sha256:ABCD"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "0.3.0");
        assert_eq!(r.notes, "Hi\nthere");
        if cfg!(all(windows, target_arch = "x86_64")) {
            let a = r.asset.unwrap();
            assert_eq!((a.size, a.sha256.as_deref()), (123, Some("abcd")));
        }
    }

    #[test]
    fn swap_replaces_the_program_and_keeps_the_old_one_aside() {
        let dir = std::env::temp_dir().join(format!("texflow-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("texflow.exe");
        let new = with_suffix(&exe, ".new");
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(with_suffix(&exe, ".old")).unwrap(), "old");
        assert!(!new.exists());
        // A second update over the leftovers of the first.
        std::fs::write(&new, "newer").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "newer");
        // Nothing to put in place: the program stays.
        assert!(swap(&exe, &new).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "newer");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_the_program_in_the_zip() {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("README.md", o).unwrap();
            std::io::Write::write_all(&mut z, b"readme").unwrap();
            z.start_file(if cfg!(windows) { "TexFlow/texflow.exe" } else { "TexFlow/texflow" }, o).unwrap();
            std::io::Write::write_all(&mut z, &vec![7u8; 200_000]).unwrap();
            z.finish().unwrap();
        }
        assert_eq!(exe_from_zip(buf.get_ref()).unwrap().len(), 200_000);
    }

    /// Asks the real GitHub (network): `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn github_has_a_release_with_a_download() {
        let r = fetch_latest().unwrap();
        assert!(parse_version(&r.version).is_some(), "{r:?}");
        if cfg!(all(windows, target_arch = "x86_64")) {
            let a = r.asset.expect("a Windows download");
            assert!(a.size > 1_000_000);
            println!("{} {} {:?}", r.version, a.url, a.sha256);
        }
    }

    /// Downloads the real release over a stand-in program (network).
    #[test]
    #[ignore]
    fn downloads_and_puts_the_release_in_place() {
        let r = fetch_latest().unwrap();
        let Some(asset) = r.asset else { return };
        let dir = std::env::temp_dir().join(format!("texflow-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("texflow.exe");
        std::fs::write(&exe, "stand-in").unwrap();
        let dl = Download::default();
        install(&exe, &asset, &dl).unwrap();
        assert!(std::fs::metadata(&exe).unwrap().len() > 1_000_000);
        assert_eq!(std::fs::read_to_string(with_suffix(&exe, ".old")).unwrap(), "stand-in");
        assert!(!with_suffix(&exe, ".new").exists());
        assert_eq!(dl.done.load(Ordering::Relaxed), asset.size);
        // A damaged download is refused and the program stays.
        let bad = Asset { sha256: Some("00".repeat(32)), ..asset };
        let before = std::fs::read(&exe).unwrap();
        assert!(matches!(install(&exe, &bad, &Download::default()), Err(InstallError::Other(_))));
        assert_eq!(std::fs::read(&exe).unwrap(), before);
        assert!(!with_suffix(&exe, ".new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}