//! In-app self-updater and per-user installer for Sift (with Minisign Ed25519 signature checks).
//!
//! Lifecycle:
//! 1. `check` reads `sift-release.json` from the newest matching GitHub release on the selected
//!    lane (`release` for official Semantic Versioning releases, or `dev` for preview/dev builds),
//!    falling back to the GitHub Releases API + `.sha256`/`.minisig` sidecars or Atom feed.
//! 2. `stage` downloads the platform portable zip into `<updates_dir>/downloads`, verifies its
//!    SHA-256 while streaming AND verifies its Minisign (Ed25519) cryptographic signature against
//!    the embedded release public key (enforcing filename & version binding in the signed trusted
//!    comment), enforces same-lane downgrade protection, and extracts with zip-slip guards into
//!    `<updates_dir>/staged/<version>/`.
//! 3. `helper_copy` copies `sift.exe` (or `sift-app.exe`) outside the install folder so no running
//!    file locks the install directory during replacement.
//! 4. `apply` waits for the closing app (verifying PID + OS process creation time so a recycled PID
//!    never fools the wait), atomically swaps the new files in while keeping `.previous` (and
//!    preserving `uninstall.exe`, `portable`, and `Data/`), writes `last-update.toml` BEFORE
//!    launching, spawns the new app detached, watches it for 15 seconds (`START_WATCH`), and
//!    automatically rolls back to `.previous` if the new build exits non-zero during startup.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build_info;

pub const REPO: &str = "NairoDorian/Sift_PDF_to_MD";
pub const MANIFEST_ASSET: &str = "sift-release.json";
pub const RECORD_FILE: &str = "install.toml";
pub const PREVIOUS_DIR: &str = ".previous";
pub const OUTCOME_FILE: &str = "last-update.toml";
pub const SESSION_FILE: &str = "session.toml";
pub const START_WATCH: Duration = Duration::from_secs(15);
pub const EXIT_WAIT: Duration = Duration::from_secs(60);

/// Embedded Minisign (Ed25519) release public key used to verify every downloaded update archive.
pub const RELEASE_PUBLIC_KEY: &str = include_str!("../release-key.pub");

/// Short hex key ID of the embedded Minisign release public key (e.g. `AC1428C2C05F94EE`).
pub fn release_key_id() -> String {
    RELEASE_PUBLIC_KEY
        .lines()
        .next()
        .and_then(|l| l.rsplit(' ').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown")
        .to_string()
}

/// Metadata recovered from a cryptographically verified Minisign trusted comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedFacts {
    pub file: String,
    pub version: String,
    pub lane: String,
    pub commit: String,
    pub time: u64,
}

fn active_public_key() -> Result<String> {
    let has_url_override = std::env::var_os("SIFT_UPDATE_URL").is_some_and(|v| !v.is_empty());
    if has_url_override
        && let Ok(raw) = std::env::var("SIFT_RELEASE_PUBKEY")
        && !raw.trim().is_empty()
    {
        let trimmed = raw.trim();
        let p = Path::new(trimmed);
        if p.is_file() {
            return std::fs::read_to_string(p)
                .with_context(|| format!("reading SIFT_RELEASE_PUBKEY from {}", p.display()));
        }
        return Ok(trimmed.to_string());
    }
    Ok(RELEASE_PUBLIC_KEY.to_string())
}

/// Verify `bytes` against a Minisign Ed25519 signature (`sig_text`) using `pub_text`, and require
/// the signed trusted comment to bind `file:<expected_file>`.
pub fn verify_minisign_with(bytes: &[u8], sig_text: &str, pub_text: &str, expected_file: &str) -> Result<SignedFacts> {
    let pk = minisign_verify::PublicKey::decode(pub_text.trim())
        .map_err(|e| anyhow!("invalid release signing public key: {e}"))?;
    let sig =
        minisign_verify::Signature::decode(sig_text.trim()).map_err(|e| anyhow!("invalid Minisign signature: {e}"))?;
    pk.verify(bytes, &sig, false).map_err(|e| anyhow!("Minisign Ed25519 signature verification failed: {e}"))?;

    let mut file = String::new();
    let mut version = String::new();
    let mut lane = String::new();
    let mut commit = String::new();
    let mut time = 0u64;
    for tok in sig.trusted_comment().split_whitespace() {
        if let Some((k, v)) = tok.split_once(':') {
            match k {
                "file" => file = v.to_string(),
                "version" => version = v.to_string(),
                "lane" => lane = v.to_string(),
                "commit" => commit = v.to_string(),
                "time" => time = v.parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    if file != expected_file {
        bail!("Minisign signature is bound to file {file:?}, expected {expected_file:?}");
    }
    Ok(SignedFacts { file, version, lane, commit, time })
}

/// Verify `bytes` against a Minisign Ed25519 signature using Sift's embedded release public key
/// (or `SIFT_RELEASE_PUBKEY` when `SIFT_UPDATE_URL` is set for local sandbox testing).
pub fn verify_minisign(bytes: &[u8], sig_text: &str, expected_file: &str) -> Result<SignedFacts> {
    let pub_text = active_public_key()?;
    verify_minisign_with(bytes, sig_text, &pub_text, expected_file)
}

const UA: &str = "sift-app-updater";
const RETRY_DELAYS_MS: [u64; 3] = [200, 500, 1200];

/// Entries in an installation folder that belong to the user or installer and must NEVER be moved
/// into `.previous` or deleted when swapping builds.
const PRESERVED_NAMES: &[&str] =
    &[".previous", ".previous.old", ".rollback-failed", "uninstall.exe", "portable", "Data"];

/// Product files copied by `sift install` from an extracted portable zip or release bundle.
const PRODUCT_ENTRIES: &[&str] = &[
    "sift-app.exe",
    "sift.exe",
    "sift-app",
    "sift",
    "pdfium.dll",
    "libpdfium.so",
    "libpdfium.dylib",
    "prompts",
    "catalog",
    "licenses",
    "LICENSE.txt",
    "NOTICE.txt",
];

// ---- public types ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InstallStatus {
    pub version: String,
    pub commit: String,
    pub short_commit: String,
    /// `"release"` | `"dev"`
    pub lane: String,
    pub target: String,
    /// `"dev"` | `"portable"` | `"installed"` | `"system"`
    pub install_mode: String,
    pub can_self_update: bool,
    pub reason: Option<String>,
    pub install_dir: String,
    pub staged_version: Option<String>,
    pub previous_version: Option<String>,
    pub release_key_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub target: String,
    pub file: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub signature: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    pub tag: String,
    #[serde(default, alias = "channel")]
    pub lane: String,
    #[serde(default)]
    pub commit: String,
    #[serde(default)]
    pub published: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstallRecord {
    pub version: String,
    #[serde(alias = "channel")]
    pub lane: String,
    pub commit: String,
    pub time: u64,
    pub origin: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateCheck {
    pub current_version: String,
    pub current_commit: String,
    /// `"release"` | `"dev"`
    pub lane: String,
    pub latest_version: String,
    pub latest_tag: String,
    pub latest_commit: String,
    pub published: String,
    pub notes: String,
    pub release_url: String,
    pub asset_file: Option<String>,
    pub asset_url: Option<String>,
    pub asset_sha256: Option<String>,
    pub asset_signature: Option<String>,
    pub release_key_id: String,
    pub download_size: u64,
    pub update_available: bool,
    pub can_self_update: bool,
    pub already_staged: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateOutcome {
    pub ok: bool,
    /// `"updated"` | `"rolled_back"` | `"rollback_after_crash"` | `"failed"`
    pub action: String,
    pub version: String,
    pub previous_version: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct RestartSession {
    pub page: String,
    pub input: String,
    pub pages: String,
    pub recursive: bool,
    pub force: bool,
    pub output: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyAction {
    Swap,
    Rollback,
}

#[derive(Clone, Debug)]
pub struct ApplyPlan {
    pub action: ApplyAction,
    pub install_dir: PathBuf,
    pub updates_dir: PathBuf,
    pub staged_dir: Option<PathBuf>,
    pub wait_pid: Option<u32>,
    pub wait_started: Option<u64>,
    pub version: String,
    pub previous_version: Option<String>,
    pub relaunch: bool,
    pub watch_seconds: u64,
}

// ---- paths & environment guards -------------------------------------------------------------

/// Directory for small staging downloads, extracted updates, helper binary, outcome, and session.
pub fn updates_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SIFT_UPDATES_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    crate::paths::config_dir().join("updates")
}

/// Default per-user installation directory (`%LOCALAPPDATA%\Sift` on Windows).
pub fn default_install_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SIFT_INSTALL_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("Sift");
        }
        crate::paths::config_dir().join("install")
    }
    #[cfg(target_os = "macos")]
    {
        match std::env::var_os("HOME") {
            Some(h) => {
                PathBuf::from(h).join("Library").join("Application Support").join(crate::paths::APP_ID).join("install")
            }
            None => crate::paths::config_dir().join("install"),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(x).join("sift");
        }
        match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h).join(".local").join("share").join("sift"),
            None => crate::paths::config_dir().join("install"),
        }
    }
}

/// True when `SIFT_INSTALL_DIR` isolates the updater into a test sandbox.
pub fn is_sandbox() -> bool {
    std::env::var_os("SIFT_INSTALL_DIR").is_some_and(|v| !v.is_empty())
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from))
}

fn exe_is_in_cargo_target() -> bool {
    let Some(dir) = exe_dir() else { return false };
    for anc in dir.ancestors().take(4) {
        if anc.file_name().is_some_and(|n| n == "target" || n == "target-cuda")
            && anc.parent().is_some_and(|p| p.join("Cargo.toml").is_file())
        {
            return true;
        }
    }
    false
}

/// True when running from a debug build or a Cargo `target/` build directory (outside a sandbox).
pub fn is_dev_build() -> bool {
    !is_sandbox() && (build_info::IS_DEV_BUILD || exe_is_in_cargo_target())
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".sift-update-probe-{}", std::process::id()));
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// The active install directory this process updates when self-updating.
pub fn active_install_dir() -> PathBuf {
    if is_sandbox() {
        return default_install_dir();
    }
    exe_dir().unwrap_or_else(default_install_dir)
}

pub fn read_record(dir: &Path) -> Option<InstallRecord> {
    let text = std::fs::read_to_string(dir.join(RECORD_FILE)).ok()?;
    toml::from_str(&text).ok()
}

pub fn write_record(dir: &Path, rec: &InstallRecord) -> Result<()> {
    let text = toml::to_string_pretty(rec)?;
    std::fs::write(dir.join(RECORD_FILE), text).with_context(|| format!("writing {}", dir.join(RECORD_FILE).display()))
}

/// Find the newest valid staged update directory inside `<updates_dir>/staged/`.
pub fn find_staged(updates: &Path) -> Option<(String, PathBuf)> {
    let staged_root = updates.join("staged");
    let mut best: Option<(String, PathBuf)> = None;
    let Ok(rd) = std::fs::read_dir(&staged_root) else { return None };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Some(rec) = read_record(&path) else { continue };
        if !has_app_or_cli_binary(&path) {
            continue;
        }
        match &best {
            None => best = Some((rec.version, path)),
            Some((cur_ver, _)) if compare_versions(&rec.version, cur_ver) == Ordering::Greater => {
                best = Some((rec.version, path));
            }
            _ => {}
        }
    }
    best
}

/// Version stored in `<install_dir>/.previous`, if rollback is available.
pub fn previous_version(install_dir: &Path) -> Option<String> {
    let prev = install_dir.join(PREVIOUS_DIR);
    if !prev.is_dir() || !has_app_or_cli_binary(&prev) {
        return None;
    }
    read_record(&prev).map(|r| r.version).or_else(|| Some("previous version".into()))
}

/// Current installation and self-update capability summary.
pub fn install_status() -> InstallStatus {
    let install_dir = active_install_dir();
    let updates = updates_dir();
    let staged = find_staged(&updates).map(|(v, _)| v);
    let prev = previous_version(&install_dir);
    let rec = read_record(&install_dir);

    let (install_mode, can_self_update, reason) = if is_sandbox() {
        ("installed".to_string(), true, None)
    } else if is_dev_build() {
        (
            "dev".to_string(),
            false,
            Some("Development build — self-update is disabled so target/ is never modified.".into()),
        )
    } else if crate::paths::portable_dir().is_some() {
        if cfg!(windows) && dir_is_writable(&install_dir) {
            ("portable".to_string(), true, None)
        } else {
            (
                "portable".to_string(),
                false,
                Some("Portable folder is not writable — extract the new release archive manually.".into()),
            )
        }
    } else if cfg!(windows) {
        if dir_is_writable(&install_dir) {
            ("installed".to_string(), true, None)
        } else {
            (
                "system".to_string(),
                false,
                Some("Install folder requires elevated permissions — run the release installer.".into()),
            )
        }
    } else {
        ("system".to_string(), false, Some("Update using the release package for your platform.".into()))
    };

    let version = rec.as_ref().map(|r| r.version.clone()).unwrap_or_else(|| build_info::VERSION.into());
    let commit = rec.as_ref().map(|r| r.commit.clone()).unwrap_or_else(|| build_info::COMMIT.into());
    let short_commit =
        if commit == "unknown" || commit.is_empty() { "dev".to_string() } else { commit.chars().take(7).collect() };

    let lane = rec
        .as_ref()
        .map(|r| build_info::effective_lane(&r.lane).to_string())
        .unwrap_or_else(|| build_info::LANE.into());

    InstallStatus {
        version,
        commit,
        short_commit,
        lane,
        target: build_info::TARGET.into(),
        install_mode,
        can_self_update,
        reason,
        install_dir: install_dir.display().to_string(),
        staged_version: staged,
        previous_version: prev,
        release_key_id: release_key_id(),
    }
}

// ---- SemVer comparison ----------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<PreIdent>,
}

#[derive(Debug, PartialEq, Eq)]
enum PreIdent {
    Num(u64),
    Alpha(String),
}

impl Ord for PreIdent {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (PreIdent::Num(a), PreIdent::Num(b)) => a.cmp(b),
            (PreIdent::Num(_), PreIdent::Alpha(_)) => Ordering::Less,
            (PreIdent::Alpha(_), PreIdent::Num(_)) => Ordering::Greater,
            (PreIdent::Alpha(a), PreIdent::Alpha(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreIdent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_version(raw: &str) -> Option<ParsedVersion> {
    let s = raw.trim().strip_prefix('v').or_else(|| raw.trim().strip_prefix('V')).unwrap_or(raw.trim());
    let s = s.split('+').next().unwrap_or(s);
    let (core, pre_str) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => match s.split_once(".dev.") {
            Some((c, n)) => (c, Some(if n.is_empty() { "dev" } else { &s[c.len() + 1..] })),
            None => (s, None),
        },
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let pre = match pre_str {
        None => Vec::new(),
        Some(p) => p
            .split('.')
            .filter(|id| !id.is_empty())
            .map(|id| match id.parse::<u64>() {
                Ok(n) => PreIdent::Num(n),
                Err(_) => PreIdent::Alpha(id.to_ascii_lowercase()),
            })
            .collect(),
    };
    Some(ParsedVersion { major, minor, patch, pre })
}

/// SemVer 2.0 version comparison (`1.0.0-alpha.3 < 1.0.0-beta.2 < 1.0.0-beta.3 < 1.0.0 < 1.0.1`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    match (parse_version(a), parse_version(b)) {
        (Some(va), Some(vb)) => {
            let core = (va.major, va.minor, va.patch).cmp(&(vb.major, vb.minor, vb.patch));
            if core != Ordering::Equal {
                return core;
            }
            match (va.pre.is_empty(), vb.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => va.pre.cmp(&vb.pre),
            }
        }
        _ => a.cmp(b),
    }
}

// ---- HTTP & release discovery ---------------------------------------------------------------

fn http_meta() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client")
}

fn http_download() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(600))
        .build()
        .expect("http download client")
}

/// Fetch a URL with short retry backoff on transient 404 (release-swap window) or 5xx.
fn get_text_with_retry(url: &str, github_api: bool) -> Result<String> {
    let client = http_meta();
    let mut last_err = None;
    for (idx, delay) in std::iter::once(0u64).chain(RETRY_DELAYS_MS).enumerate() {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        let mut rq = client.get(url);
        if github_api {
            rq = rq.header("Accept", "application/vnd.github+json");
            if let Ok(t) = std::env::var("GITHUB_TOKEN")
                && !t.trim().is_empty()
            {
                rq = rq.bearer_auth(t.trim());
            }
        }
        match rq.send() {
            Ok(resp) if resp.status().is_success() => {
                return resp.text().with_context(|| format!("reading {url}"));
            }
            Ok(resp) => {
                let code = resp.status();
                let retryable = code.as_u16() == 404 || code.is_server_error();
                last_err = Some(anyhow!("{url}: HTTP {code}"));
                if !retryable || idx == RETRY_DELAYS_MS.len() {
                    break;
                }
            }
            Err(e) => {
                last_err = Some(anyhow!("{url}: {e}"));
                if idx == RETRY_DELAYS_MS.len() {
                    break;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("failed to fetch {url}")))
}

fn parse_sha256_sidecar(text: &str) -> Option<String> {
    let tok = text.split_whitespace().next()?;
    if tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit()) { Some(tok.to_ascii_lowercase()) } else { None }
}

fn classify_asset_target(name: &str) -> Option<&'static str> {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".sha256") || low.ends_with(".minisig") || low == MANIFEST_ASSET {
        return None;
    }
    if low.ends_with("_win-x64.zip") || (low.contains("win") && low.ends_with(".zip")) {
        Some("windows-x64-portable")
    } else if low.ends_with("-setup.exe") || low.ends_with(".exe") {
        Some("windows-x64-nsis")
    } else if low.ends_with(".deb") {
        Some("linux-x64-deb")
    } else if low.ends_with(".appimage") {
        Some("linux-x64-appimage")
    } else if low.ends_with(".dmg") {
        Some("macos-arm64-dmg")
    } else {
        None
    }
}

fn preferred_targets() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["windows-x64-portable", "windows-x64-nsis"]
    }
    #[cfg(target_os = "macos")]
    {
        &["macos-arm64-dmg"]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &["linux-x64-appimage", "linux-x64-deb"]
    }
}

fn pick_asset(manifest: &ReleaseManifest) -> Option<&ReleaseAsset> {
    for want in preferred_targets() {
        if let Some(a) = manifest.assets.iter().find(|a| a.target == *want) {
            return Some(a);
        }
    }
    manifest.assets.first()
}

fn synthesize_manifest_from_github(rel: &serde_json::Value) -> Result<ReleaseManifest> {
    let tag = rel["tag_name"].as_str().ok_or_else(|| anyhow!("release missing tag_name"))?.to_string();
    let version = tag.strip_prefix('v').unwrap_or(&tag).to_string();
    let prerelease = rel["prerelease"].as_bool().unwrap_or(false) || version.contains('-');
    let lane = if prerelease { "dev" } else { "release" }.to_string();
    let published = rel["published_at"].as_str().unwrap_or("").get(..10).unwrap_or("").to_string();
    let notes = rel["body"].as_str().unwrap_or("").trim().to_string();
    let url = rel["html_url"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/tag/{tag}"));
    let commit = rel["target_commitish"].as_str().filter(|s| s.len() == 40).unwrap_or("").to_string();

    let raw_assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let mut sha_urls = std::collections::HashMap::<String, String>::new();
    let mut sig_urls = std::collections::HashMap::<String, String>::new();
    for a in &raw_assets {
        if let (Some(name), Some(dl)) = (a["name"].as_str(), a["browser_download_url"].as_str()) {
            if let Some(base) = name.strip_suffix(".sha256") {
                sha_urls.insert(base.to_string(), dl.to_string());
            } else if let Some(base) = name.strip_suffix(".minisig") {
                sig_urls.insert(base.to_string(), dl.to_string());
            }
        }
    }

    let mut assets = Vec::new();
    for a in &raw_assets {
        let Some(name) = a["name"].as_str() else { continue };
        let Some(dl) = a["browser_download_url"].as_str() else { continue };
        let Some(target) = classify_asset_target(name) else { continue };
        let size = a["size"].as_u64().unwrap_or(0);
        let mut sha256 = String::new();
        let mut signature = String::new();
        if preferred_targets().contains(&target) {
            if let Some(sha_url) = sha_urls.get(name)
                && let Ok(text) = get_text_with_retry(sha_url, false)
                && let Some(hash) = parse_sha256_sidecar(&text)
            {
                sha256 = hash;
            }
            if let Some(sig_url) = sig_urls.get(name)
                && let Ok(text) = get_text_with_retry(sig_url, false)
            {
                signature = text.trim().to_string();
            }
        }
        assets.push(ReleaseAsset {
            target: target.to_string(),
            file: name.to_string(),
            url: dl.to_string(),
            size,
            sha256,
            signature,
        });
    }

    Ok(ReleaseManifest { version, tag, lane, commit, published, notes, url, assets })
}

fn fetch_manifest_from_atom(lane: &str) -> Result<ReleaseManifest> {
    let xml = get_text_with_retry(&format!("https://github.com/{REPO}/releases.atom"), false)?;
    let re = crate::py::Re::new(r#"releases/tag/([^<"/\s]+)"#);
    let mut tags: Vec<String> = re.find_all_group(&xml, 1).into_iter().map(String::from).collect();
    tags.sort();
    tags.dedup();
    let matching: Vec<String> = tags.into_iter().filter(|t| lane == "dev" || !t.contains('-')).collect();
    let best_tag = matching
        .into_iter()
        .max_by(|a, b| compare_versions(a, b))
        .ok_or_else(|| anyhow!("no {lane} release found in releases feed"))?;
    let manifest_url = format!("https://github.com/{REPO}/releases/download/{best_tag}/{MANIFEST_ASSET}");
    let text = get_text_with_retry(&manifest_url, false)
        .with_context(|| format!("release {best_tag} has no {MANIFEST_ASSET} manifest"))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("parsing {MANIFEST_ASSET} for {best_tag}"))
}

fn fetch_manifest(lane: &str) -> Result<ReleaseManifest> {
    if let Ok(base) = std::env::var("SIFT_UPDATE_URL")
        && !base.trim().is_empty()
    {
        let base = base.trim().trim_end_matches('/');
        let url = if base.ends_with(".json") { base.to_string() } else { format!("{base}/{MANIFEST_ASSET}") };
        let text = get_text_with_retry(&url, false)?;
        let mut m: ReleaseManifest =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).with_context(|| format!("parsing {url}"))?;
        // Allow relative asset URLs in local test servers.
        let root = base.trim_end_matches(&format!("/{MANIFEST_ASSET}"));
        for a in &mut m.assets {
            if !a.url.starts_with("http://") && !a.url.starts_with("https://") {
                a.url = format!("{root}/{}", a.url.trim_start_matches('/'));
            }
        }
        return Ok(m);
    }

    let api_url = format!("https://api.github.com/repos/{REPO}/releases?per_page=20");
    match get_text_with_retry(&api_url, true) {
        Ok(text) => {
            let list: Vec<serde_json::Value> = serde_json::from_str(&text).context("parsing GitHub releases")?;
            let chosen = list
                .into_iter()
                .filter(|r| !r["draft"].as_bool().unwrap_or(false))
                .filter(|r| {
                    if lane == "release" {
                        let pre = r["prerelease"].as_bool().unwrap_or(false);
                        let tag = r["tag_name"].as_str().unwrap_or("");
                        !pre && !tag.contains('-')
                    } else {
                        true
                    }
                })
                .max_by(|a, b| {
                    let ta = a["tag_name"].as_str().unwrap_or("");
                    let tb = b["tag_name"].as_str().unwrap_or("");
                    compare_versions(ta, tb)
                })
                .ok_or_else(|| anyhow!("no published {lane} release found on GitHub"))?;

            if let Some(assets) = chosen["assets"].as_array()
                && let Some(m_asset) = assets.iter().find(|a| a["name"].as_str() == Some(MANIFEST_ASSET))
                && let Some(dl) = m_asset["browser_download_url"].as_str()
                && let Ok(m_text) = get_text_with_retry(dl, false)
                && let Ok(manifest) = serde_json::from_str::<ReleaseManifest>(m_text.trim_start_matches('\u{feff}'))
            {
                return Ok(manifest);
            }
            synthesize_manifest_from_github(&chosen)
        }
        Err(_) => fetch_manifest_from_atom(lane),
    }
}

/// Check GitHub Releases (or `SIFT_UPDATE_URL`) for a newer Sift release on `configured_lane`
/// (`"release"` for official Semantic Versioning releases, `"dev"` for preview/dev builds, or `"auto"`).
pub fn check(configured_lane: &str) -> Result<UpdateCheck> {
    let lane = build_info::effective_lane(configured_lane);
    let manifest = fetch_manifest(lane)?;
    let status = install_status();
    let asset = pick_asset(&manifest).cloned();

    let cmp = compare_versions(&manifest.version, &status.version);
    let override_mode = std::env::var_os("SIFT_UPDATE_URL").is_some_and(|v| !v.is_empty());
    let update_available = cmp == Ordering::Greater
        || (lane != status.lane && cmp != Ordering::Equal)
        || (override_mode && cmp == Ordering::Equal && !manifest.commit.is_empty() && manifest.commit != status.commit);

    let can_self_update = status.can_self_update
        && asset.as_ref().is_some_and(|a| {
            a.target == "windows-x64-portable" && !a.sha256.is_empty() && !a.signature.trim().is_empty()
        });

    let updates = updates_dir();
    let already_staged =
        find_staged(&updates).is_some_and(|(v, _)| compare_versions(&v, &manifest.version) == Ordering::Equal);

    Ok(UpdateCheck {
        current_version: status.version,
        current_commit: status.short_commit,
        lane: lane.to_string(),
        latest_version: manifest.version,
        latest_tag: manifest.tag,
        latest_commit: manifest.commit.chars().take(7).collect(),
        published: manifest.published,
        notes: manifest.notes,
        release_url: if manifest.url.is_empty() { format!("https://github.com/{REPO}/releases") } else { manifest.url },
        asset_file: asset.as_ref().map(|a| a.file.clone()),
        asset_url: asset.as_ref().map(|a| a.url.clone()),
        asset_sha256: asset.as_ref().map(|a| a.sha256.clone()).filter(|s| !s.is_empty()),
        asset_signature: asset.as_ref().map(|a| a.signature.trim().to_string()).filter(|s| !s.is_empty()),
        release_key_id: release_key_id(),
        download_size: asset.as_ref().map(|a| a.size).unwrap_or(0),
        update_available,
        can_self_update,
        already_staged,
    })
}

// ---- verified staging & zip-slip safe extraction --------------------------------------------

fn is_allowed_download_url(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let has_override = std::env::var_os("SIFT_UPDATE_URL").is_some_and(|v| !v.is_empty());
    has_override && (url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:"))
}

fn plain_version_dir(v: &str) -> Result<String> {
    let clean = v.trim().strip_prefix('v').unwrap_or(v.trim());
    if clean.is_empty()
        || clean.starts_with('.')
        || !clean.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        bail!("unexpected release version {v:?}");
    }
    Ok(clean.to_string())
}

fn safe_rel_path(name: &str) -> Result<PathBuf> {
    let normalized = name.replace('\\', "/");
    let p = Path::new(&normalized);
    if p.is_absolute() {
        bail!("zip entry has absolute path: {name:?}");
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("zip entry escapes target directory: {name:?}");
            }
        }
    }
    Ok(out)
}

/// Extract a zip archive into `dest` with strict zip-slip protection. Strips a single common root
/// folder if every entry lives inside one.
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(zip_path).with_context(|| format!("opening {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file).with_context(|| format!("reading zip {}", zip_path.display()))?;

    let mut parsed = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let entry_name = entry.name().with_context(|| format!("reading entry name #{i}"))?.into_owned();
        if entry.is_symlink() {
            bail!("refusing symlink entry in release zip: {entry_name}");
        }
        let rel = safe_rel_path(&entry_name)?;
        parsed.push((i, rel, entry.is_dir()));
    }

    // Detect if every non-empty entry shares one top-level directory (e.g. `Sift-1.0.0-beta.3/...`).
    let first_top = parsed.iter().find_map(|(_, rel, _)| rel.components().next().map(|c| c.as_os_str().to_os_string()));
    let strip_root = first_top.as_ref().is_some_and(|top| {
        let has_nested = parsed.iter().any(|(_, rel, _)| rel.components().count() > 1);
        has_nested
            && parsed.iter().all(|(_, rel, _)| rel.components().next().is_none_or(|c| c.as_os_str() == top.as_os_str()))
    });

    std::fs::create_dir_all(dest)?;
    for (idx, rel, is_dir) in parsed {
        let rel = if strip_root { rel.components().skip(1).collect::<PathBuf>() } else { rel };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out_path = dest.join(&rel);
        if is_dir {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut entry = archive.by_index(idx)?;
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
    }
    Ok(())
}

fn has_app_or_cli_binary(dir: &Path) -> bool {
    #[cfg(windows)]
    {
        dir.join("sift-app.exe").is_file() || dir.join("sift.exe").is_file()
    }
    #[cfg(not(windows))]
    {
        dir.join("sift-app").is_file() || dir.join("sift").is_file()
    }
}

fn validate_staged_payload(dir: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        if !dir.join("sift-app.exe").is_file() || !dir.join("sift.exe").is_file() {
            bail!("release archive is missing sift-app.exe or sift.exe");
        }
        if !dir.join("pdfium.dll").is_file() {
            bail!("release archive is missing pdfium.dll");
        }
    }
    #[cfg(not(windows))]
    {
        if !has_app_or_cli_binary(dir) {
            bail!("release archive is missing sift executable");
        }
    }
    if !dir.join("prompts").join("surya-2.5").is_dir() {
        bail!("release archive is missing prompts/surya-2.5");
    }
    if !dir.join("catalog").join("surya-2.5.toml").is_file() {
        bail!("release archive is missing catalog/surya-2.5.toml");
    }
    Ok(())
}

/// Download, SHA-256 verify, and extract an update into `<updates_dir>/staged/<version>/`.
pub fn stage(check: &UpdateCheck, progress: &dyn Fn(&str, u64, u64)) -> Result<PathBuf> {
    let status = install_status();
    if !status.can_self_update {
        bail!("{}", status.reason.unwrap_or_else(|| "self-update is not available for this build".into()));
    }
    let cmp = compare_versions(&check.latest_version, &status.version);
    if cmp == Ordering::Less && !is_sandbox() && check.lane == status.lane {
        bail!("refusing to downgrade from {} to {} on the {} lane", status.version, check.latest_version, check.lane);
    }
    let url =
        check.asset_url.as_deref().ok_or_else(|| anyhow!("release has no portable zip asset for this platform"))?;
    if !is_allowed_download_url(url) {
        bail!("refusing non-HTTPS update URL: {url}");
    }
    let expected_sha = check
        .asset_sha256
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| anyhow!("release asset has no valid SHA-256 checksum; refusing unverified update"))?;
    let expected_sig = check
        .asset_signature
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("release asset has no Minisign signature; refusing unsigned update"))?;

    let ver_dir = plain_version_dir(&check.latest_version)?;
    let updates = updates_dir();
    let staged_root = updates.join("staged");
    let final_dir = staged_root.join(&ver_dir);
    if final_dir.join(RECORD_FILE).is_file() && validate_staged_payload(&final_dir).is_ok() {
        return Ok(final_dir);
    }

    let dl_dir = updates.join("downloads");
    std::fs::create_dir_all(&dl_dir)?;
    let file_name = check.asset_file.as_deref().unwrap_or("sift-update.zip");
    let part = dl_dir.join(format!("{file_name}.part"));
    let _ = std::fs::remove_file(&part);

    progress("downloading", 0, check.download_size);
    let mut resp = http_download().get(url).send().with_context(|| format!("downloading {url}"))?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    let total = resp.content_length().unwrap_or(check.download_size);
    let mut out = std::fs::File::create(&part)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut done = 0u64;
    let mut last_emit = 0u64;
    loop {
        let n = resp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        if done.saturating_sub(last_emit) >= 512 * 1024 || (total > 0 && done >= total) {
            last_emit = done;
            progress("downloading", done, total);
        }
    }
    out.flush()?;
    drop(out);

    progress("verifying", done, total);
    let actual_sha: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual_sha != expected_sha {
        let _ = std::fs::remove_file(&part);
        bail!("SHA-256 mismatch for {file_name}: expected {expected_sha}, got {actual_sha}");
    }
    let archive_bytes = std::fs::read(&part).with_context(|| format!("reading downloaded {}", part.display()))?;
    let signed_facts = match verify_minisign(&archive_bytes, expected_sig, file_name) {
        Ok(facts) => facts,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e).with_context(|| format!("Minisign signature check failed for {file_name}"));
        }
    };
    let expected_ver = check.latest_version.trim().trim_start_matches('v');
    let signed_ver = signed_facts.version.trim().trim_start_matches('v');
    if !signed_ver.is_empty() && signed_ver != expected_ver {
        let _ = std::fs::remove_file(&part);
        bail!("Minisign signature version mismatch for {file_name}: signed for {signed_ver}, expected {expected_ver}");
    }

    progress("extracting", 0, 0);
    std::fs::create_dir_all(&staged_root)?;
    let unpack = staged_root.join(format!(".unpack-{ver_dir}"));
    let _ = std::fs::remove_dir_all(&unpack);
    extract_zip_safe(&part, &unpack)?;
    let _ = std::fs::remove_file(&part);

    if let Err(e) = validate_staged_payload(&unpack) {
        let _ = std::fs::remove_dir_all(&unpack);
        return Err(e);
    }

    let rec = InstallRecord {
        version: check.latest_version.clone(),
        lane: check.lane.clone(),
        commit: check.latest_commit.clone(),
        time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        origin: "updater".into(),
    };
    write_record(&unpack, &rec)?;

    let _ = std::fs::remove_dir_all(&final_dir);
    std::fs::rename(&unpack, &final_dir)?;

    // Clean up any older staged versions.
    if let Ok(rd) = std::fs::read_dir(&staged_root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p != final_dir {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
    }
    Ok(final_dir)
}

// ---- atomic swap, rollback & helper copy ----------------------------------------------------

fn is_preserved(name: &std::ffi::OsStr) -> bool {
    let s = name.to_string_lossy();
    PRESERVED_NAMES.iter().any(|p| p.eq_ignore_ascii_case(&s))
}

fn copy_entry(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        std::fs::create_dir_all(dst)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_entry(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst).with_context(|| format!("copying {} -> {}", src.display(), dst.display()))?;
    }
    Ok(())
}

fn remove_entry(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn move_entry(src: &Path, dst: &Path) -> Result<()> {
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_entry(src, dst)?;
            remove_entry(src)
        }
    }
}

/// Atomically swap `staged` into `install`, saving the previous version in `install/.previous`
/// and preserving `uninstall.exe`, `portable`, and `Data/`. If copying fails for any reason, the
/// previous version is restored automatically.
pub fn swap_in(staged: &Path, install: &Path) -> Result<()> {
    if !has_app_or_cli_binary(staged) {
        bail!("staged update at {} is incomplete (missing executable)", staged.display());
    }
    std::fs::create_dir_all(install)?;
    let prev = install.join(PREVIOUS_DIR);
    let prev_old = install.join(".previous.old");

    if prev.exists() {
        let _ = std::fs::remove_dir_all(&prev_old);
        move_entry(&prev, &prev_old).context("archiving older .previous backup")?;
    }
    std::fs::create_dir_all(&prev)?;

    // Move current non-preserved entries into `.previous`.
    let mut moved_to_prev = Vec::new();
    for entry in std::fs::read_dir(install)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_preserved(&name) {
            continue;
        }
        let dst = prev.join(&name);
        if let Err(e) = move_entry(&entry.path(), &dst) {
            // Undo partial move so the installation remains intact.
            for n in moved_to_prev {
                let _ = move_entry(&prev.join(&n), &install.join(&n));
            }
            let _ = std::fs::remove_dir_all(&prev);
            if prev_old.exists() {
                let _ = move_entry(&prev_old, &prev);
            }
            return Err(e).with_context(|| format!("moving {} to .previous", entry.path().display()));
        }
        moved_to_prev.push(name);
    }

    // Copy every non-preserved entry from `staged` into `install`.
    let mut copied = Vec::new();
    let copy_result: Result<()> = (|| {
        for entry in std::fs::read_dir(staged)? {
            let entry = entry?;
            let name = entry.file_name();
            if is_preserved(&name) {
                continue;
            }
            let dst = install.join(&name);
            copy_entry(&entry.path(), &dst)?;
            copied.push(name);
        }
        Ok(())
    })();

    if let Err(e) = copy_result {
        for n in copied {
            let _ = remove_entry(&install.join(&n));
        }
        for n in moved_to_prev {
            let _ = move_entry(&prev.join(&n), &install.join(&n));
        }
        let _ = std::fs::remove_dir_all(&prev);
        if prev_old.exists() {
            let _ = move_entry(&prev_old, &prev);
        }
        return Err(e).context("copying staged update into install folder (previous version restored)");
    }

    if prev_old.exists() {
        let _ = std::fs::remove_dir_all(&prev_old);
    }
    Ok(())
}

/// Restore `install/.previous` back into `install`, preserving `uninstall.exe`, `portable`, and `Data/`.
pub fn roll_back(install: &Path) -> Result<Option<InstallRecord>> {
    let prev = install.join(PREVIOUS_DIR);
    if !prev.is_dir() || !has_app_or_cli_binary(&prev) {
        bail!("no previous version available to roll back to in {}", prev.display());
    }
    let failed = install.join(".rollback-failed");
    let _ = std::fs::remove_dir_all(&failed);
    std::fs::create_dir_all(&failed)?;

    let mut moved_cur = Vec::new();
    for entry in std::fs::read_dir(install)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_preserved(&name) {
            continue;
        }
        if let Err(e) = move_entry(&entry.path(), &failed.join(&name)) {
            for n in moved_cur {
                let _ = move_entry(&failed.join(&n), &install.join(&n));
            }
            let _ = std::fs::remove_dir_all(&failed);
            return Err(e).context("moving current version aside for rollback");
        }
        moved_cur.push(name);
    }

    let mut restored = Vec::new();
    let restore_res: Result<()> = (|| {
        for entry in std::fs::read_dir(&prev)? {
            let entry = entry?;
            let name = entry.file_name();
            if is_preserved(&name) {
                continue;
            }
            move_entry(&entry.path(), &install.join(&name))?;
            restored.push(name);
        }
        Ok(())
    })();

    if let Err(e) = restore_res {
        for n in restored {
            let _ = move_entry(&install.join(&n), &prev.join(&n));
        }
        for n in moved_cur {
            let _ = move_entry(&failed.join(&n), &install.join(&n));
        }
        let _ = std::fs::remove_dir_all(&failed);
        return Err(e).context("restoring previous version");
    }

    let _ = std::fs::remove_dir_all(&failed);
    let _ = std::fs::remove_dir_all(&prev);
    Ok(read_record(install))
}

/// Copy `sift.exe` (or `sift-app.exe` / current executable) outside `install_dir` so the update
/// helper never holds a file lock inside the folder it is replacing.
pub fn helper_copy(install_dir: &Path, updates: &Path) -> Result<PathBuf> {
    let helper_dir = updates.join("helper");
    std::fs::create_dir_all(&helper_dir)?;
    #[cfg(windows)]
    let (src_candidates, dst_name) = (["sift.exe", "sift-app.exe"], "sift-update-helper.exe");
    #[cfg(not(windows))]
    let (src_candidates, dst_name) = (["sift", "sift-app"], "sift-update-helper");

    let src = src_candidates
        .iter()
        .map(|n| install_dir.join(n))
        .find(|p| p.is_file())
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| anyhow!("cannot locate sift executable for update helper"))?;

    let dst = helper_dir.join(dst_name);
    // Try removing an older helper first; if busy, fall back to a PID-suffixed copy.
    let target = if dst.exists() && std::fs::remove_file(&dst).is_err() {
        helper_dir.join(format!("sift-update-helper-{}{}", std::process::id(), if cfg!(windows) { ".exe" } else { "" }))
    } else {
        dst
    };
    std::fs::copy(&src, &target)
        .with_context(|| format!("copying helper {} -> {}", src.display(), target.display()))?;
    Ok(target)
}

// ---- outcome & restart session persistence (read-once) --------------------------------------

pub fn write_outcome(updates: &Path, outcome: &UpdateOutcome) -> Result<()> {
    std::fs::create_dir_all(updates)?;
    let p = updates.join(OUTCOME_FILE);
    std::fs::write(&p, toml::to_string_pretty(outcome)?).with_context(|| format!("writing {}", p.display()))
}

pub fn take_outcome(updates: &Path) -> Option<UpdateOutcome> {
    let p = updates.join(OUTCOME_FILE);
    let text = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    toml::from_str(&text).ok()
}

pub fn save_restart_session(updates: &Path, session: &RestartSession) -> Result<()> {
    std::fs::create_dir_all(updates)?;
    let p = updates.join(SESSION_FILE);
    std::fs::write(&p, toml::to_string_pretty(session)?).with_context(|| format!("writing {}", p.display()))
}

pub fn take_restart_session(updates: &Path) -> Option<RestartSession> {
    let p = updates.join(SESSION_FILE);
    let text = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    toml::from_str(&text).ok()
}

// ---- OS process & Windows registration primitives -------------------------------------------

#[cfg(windows)]
mod os {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use anyhow::{Context, Result, bail};
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
    };

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Sift";
    /// CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS
    const DETACHED_FLAGS: u32 = 0x0800_0000 | 0x0000_0200 | 0x0000_0008;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn process_started(pid: u32) -> Option<u64> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut create, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
            let ok = GetProcessTimes(h, &mut create, &mut exit, &mut kernel, &mut user) != 0;
            CloseHandle(h);
            ok.then(|| ft_to_u64(create))
        }
    }

    pub fn wait_for_exit(pid: u32, expected_started: Option<u64>, timeout: Duration) -> Result<()> {
        unsafe {
            let h = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return Ok(());
            }
            if let Some(expected) = expected_started {
                let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                let (mut create, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
                if GetProcessTimes(h, &mut create, &mut exit, &mut kernel, &mut user) != 0
                    && ft_to_u64(create) != expected
                {
                    CloseHandle(h);
                    return Ok(());
                }
            }
            let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
            let wait = WaitForSingleObject(h, ms);
            CloseHandle(h);
            if wait == WAIT_OBJECT_0 {
                Ok(())
            } else if wait == WAIT_TIMEOUT {
                bail!("timed out waiting for Sift (pid {pid}) to exit")
            } else {
                Ok(())
            }
        }
    }

    pub fn spawn_detached(exe: &Path, args: &[std::ffi::OsString]) -> Result<Child> {
        Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_FLAGS)
            .spawn()
            .with_context(|| format!("spawning {}", exe.display()))
    }

    unsafe fn set_reg_sz(hkey: HKEY, name: &str, value: &str) {
        let wname = wide(name);
        let wval = wide(value);
        unsafe {
            RegSetValueExW(hkey, wname.as_ptr(), 0, REG_SZ, wval.as_ptr() as *const u8, (wval.len() * 2) as u32);
        }
    }

    unsafe fn set_reg_dword(hkey: HKEY, name: &str, value: u32) {
        let wname = wide(name);
        let bytes = value.to_le_bytes();
        unsafe {
            RegSetValueExW(hkey, wname.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4);
        }
    }

    fn dir_size_kb(dir: &Path) -> u32 {
        fn walk(p: &Path, skip_root_prev: bool) -> u64 {
            let Ok(rd) = std::fs::read_dir(p) else { return 0 };
            let mut sum = 0u64;
            for entry in rd.flatten() {
                if skip_root_prev && entry.file_name().to_string_lossy().eq_ignore_ascii_case(super::PREVIOUS_DIR) {
                    continue;
                }
                let path = entry.path();
                if path.is_dir() {
                    sum = sum.saturating_add(walk(&path, false));
                } else if let Ok(m) = entry.metadata() {
                    sum = sum.saturating_add(m.len());
                }
            }
            sum
        }
        (walk(dir, true) / 1024).min(u32::MAX as u64) as u32
    }

    fn normalize_win_path(p: &str) -> String {
        p.trim().trim_matches('"').trim_end_matches(['\\', '/']).to_ascii_lowercase()
    }

    unsafe fn read_reg_sz(hkey: HKEY, name: &str) -> Option<String> {
        let wname = wide(name);
        let mut ty: u32 = 0;
        let mut len: u32 = 0;
        if unsafe { RegQueryValueExW(hkey, wname.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut len) }
            != 0
            || ty != REG_SZ
            || len < 2
        {
            return None;
        }
        let mut buf = vec![0u16; (len as usize).div_ceil(2)];
        if unsafe {
            RegQueryValueExW(hkey, wname.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut len)
        } != 0
        {
            return None;
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..nul]))
    }

    /// Update `DisplayVersion` and `EstimatedSize` in HKCU Uninstall ONLY when the registered
    /// `InstallLocation` matches `install_dir` (so unit tests, sandboxes, and portable installs
    /// never clobber a per-user installation's Windows *Installed apps* entry).
    pub fn update_uninstall_version(install_dir: &Path, version: &str) {
        if cfg!(test) {
            return;
        }
        let subkey = wide(UNINSTALL_SUBKEY);
        let mut hkey: HKEY = std::ptr::null_mut();
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_QUERY_VALUE | KEY_SET_VALUE, &mut hkey) == 0 {
                let matches_location = read_reg_sz(hkey, "InstallLocation").is_some_and(|loc| {
                    normalize_win_path(&loc) == normalize_win_path(&install_dir.display().to_string())
                });
                if matches_location {
                    set_reg_sz(hkey, "DisplayVersion", version);
                    let kb = dir_size_kb(install_dir);
                    if kb > 0 {
                        set_reg_dword(hkey, "EstimatedSize", kb);
                    }
                }
                RegCloseKey(hkey);
            }
        }
    }

    fn start_menu_shortcut() -> Option<std::path::PathBuf> {
        let appdata = std::env::var_os("APPDATA")?;
        Some(
            std::path::PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Sift.lnk"),
        )
    }

    pub fn register_install(install_dir: &Path, version: &str) -> Vec<String> {
        if cfg!(test) {
            return Vec::new();
        }
        let mut notes = Vec::new();
        let subkey = wide(UNINSTALL_SUBKEY);
        let mut hkey: HKEY = std::ptr::null_mut();
        let mut disp: u32 = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut hkey,
                &mut disp,
            )
        };
        if rc == 0 {
            let app_exe = install_dir.join("sift-app.exe");
            let nsis_uninst = install_dir.join("uninstall.exe");
            let uninstall_cmd = if nsis_uninst.is_file() {
                format!("\"{}\"", nsis_uninst.display())
            } else {
                format!("\"{}\" uninstall", install_dir.join("sift.exe").display())
            };
            let kb = dir_size_kb(install_dir);
            unsafe {
                set_reg_sz(hkey, "DisplayName", "Sift");
                set_reg_sz(hkey, "DisplayVersion", version);
                set_reg_sz(hkey, "Publisher", "NairoDorian");
                set_reg_sz(hkey, "InstallLocation", &install_dir.display().to_string());
                set_reg_sz(hkey, "DisplayIcon", &format!("{},0", app_exe.display()));
                set_reg_sz(hkey, "URLInfoAbout", &format!("https://github.com/{}", super::REPO));
                set_reg_sz(hkey, "UninstallString", &uninstall_cmd);
                set_reg_dword(hkey, "NoModify", 1);
                set_reg_dword(hkey, "NoRepair", 1);
                if kb > 0 {
                    set_reg_dword(hkey, "EstimatedSize", kb);
                }
                RegCloseKey(hkey);
            }
        } else {
            notes.push(format!("could not register Installed Apps entry (error {rc})"));
        }

        if let Some(lnk) = start_menu_shortcut() {
            let target = install_dir.join("sift-app.exe");
            let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:SIFT_LNK_PATH);\
                          $s.TargetPath=$env:SIFT_LNK_TARGET;$s.WorkingDirectory=$env:SIFT_LNK_WORKDIR;\
                          $s.Description='Sift: PDFs to Markdown locally';$s.Save()";
            let ok = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
                .env("SIFT_LNK_PATH", &lnk)
                .env("SIFT_LNK_TARGET", &target)
                .env("SIFT_LNK_WORKDIR", install_dir)
                .creation_flags(0x0800_0000)
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                notes.push(format!("could not create Start Menu shortcut at {}", lnk.display()));
            }
        }
        notes
    }

    pub fn unregister_install() {
        if let Some(lnk) = start_menu_shortcut() {
            let _ = std::fs::remove_file(lnk);
        }
        let subkey = wide(UNINSTALL_SUBKEY);
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr());
        }
    }

    pub fn schedule_folder_delete(dir: &Path) {
        let dir_str = dir.display().to_string();
        if dir_str.contains(['"', '\r', '\n', '&', '|', ';']) {
            return;
        }
        let cmd = format!("ping 127.0.0.1 -n 3 >NUL & rmdir /S /Q \"{dir_str}\"");
        let _ = Command::new("cmd")
            .args(["/C", &cmd])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(DETACHED_FLAGS)
            .spawn();
    }
}

#[cfg(not(windows))]
mod os {
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};

    pub fn process_started(_pid: u32) -> Option<u64> {
        None
    }

    pub fn wait_for_exit(pid: u32, _expected_started: Option<u64>, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let alive = Path::new("/proc").join(pid.to_string()).exists();
            if !alive {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        bail!("timed out waiting for Sift (pid {pid}) to exit")
    }

    pub fn spawn_detached(exe: &Path, args: &[std::ffi::OsString]) -> Result<Child> {
        Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("spawning {}", exe.display()))
    }

    pub fn update_uninstall_version(_install_dir: &Path, _version: &str) {}
    pub fn register_install(_install_dir: &Path, _version: &str) -> Vec<String> {
        Vec::new()
    }
    pub fn unregister_install() {}
    pub fn schedule_folder_delete(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn process_started(pid: u32) -> Option<u64> {
    os::process_started(pid)
}

pub fn wait_for_exit(pid: u32, expected_started: Option<u64>, timeout: Duration) -> Result<()> {
    os::wait_for_exit(pid, expected_started, timeout)
}

pub fn spawn_detached(exe: &Path, args: &[OsString]) -> Result<Child> {
    os::spawn_detached(exe, args)
}

/// Keep Windows *Installed apps* (`DisplayVersion` and `EstimatedSize`) in sync with the running
/// per-user installation on startup. No-op in tests, sandboxes, dev builds, portable mode, and
/// non-Windows platforms.
pub fn sync_installed_version() {
    if cfg!(test) || is_sandbox() || is_dev_build() || crate::paths::portable_dir().is_some() {
        return;
    }
    os::update_uninstall_version(&active_install_dir(), build_info::VERSION);
}

// ---- apply (executed by the out-of-tree helper) ---------------------------------------------

fn app_binary_in(install_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    let candidates = ["sift-app.exe", "sift.exe"];
    #[cfg(not(windows))]
    let candidates = ["sift-app", "sift"];

    candidates
        .iter()
        .map(|n| install_dir.join(n))
        .find(|p| p.is_file())
        .unwrap_or_else(|| install_dir.join(candidates[0]))
}

/// Execute a staged swap or rollback from the out-of-tree helper process, with automatic 15-second
/// startup crash detection and rollback on forward updates.
pub fn apply(plan: &ApplyPlan) -> Result<()> {
    if let Some(pid) = plan.wait_pid {
        wait_for_exit(pid, plan.wait_started, EXIT_WAIT)?;
        std::thread::sleep(Duration::from_millis(250));
    }

    let mut last_err = None;
    let mut restored_version: Option<String> = None;
    for attempt in 0..5 {
        let res = match plan.action {
            ApplyAction::Swap => {
                let staged = plan.staged_dir.as_deref().ok_or_else(|| anyhow!("missing --staged directory"))?;
                swap_in(staged, &plan.install_dir).map(|()| None)
            }
            ApplyAction::Rollback => roll_back(&plan.install_dir).map(|rec| rec.map(|r| r.version)),
        };
        match res {
            Ok(v) => {
                restored_version = v;
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(400));
                }
            }
        }
    }

    if let Some(e) = last_err {
        let _ = write_outcome(
            &plan.updates_dir,
            &UpdateOutcome {
                ok: false,
                action: "failed".into(),
                version: plan.version.clone(),
                previous_version: plan.previous_version.clone(),
                message: format!("Update failed: {e:#}"),
            },
        );
        return Err(e);
    }

    let final_version = match plan.action {
        ApplyAction::Swap => plan.version.clone(),
        ApplyAction::Rollback => {
            restored_version.or_else(|| plan.previous_version.clone()).unwrap_or_else(|| plan.version.clone())
        }
    };

    if !cfg!(test) && !is_sandbox() {
        os::update_uninstall_version(&plan.install_dir, &final_version);
    }

    // Write outcome BEFORE launching so the reopened window reads it immediately.
    let (action_str, message) = match plan.action {
        ApplyAction::Swap => ("updated".to_string(), format!("Updated to Sift v{final_version}.")),
        ApplyAction::Rollback => ("rolled_back".to_string(), format!("Rolled back to Sift v{final_version}.")),
    };
    let _ = write_outcome(
        &plan.updates_dir,
        &UpdateOutcome {
            ok: true,
            action: action_str,
            version: final_version.clone(),
            previous_version: plan.previous_version.clone(),
            message,
        },
    );

    if plan.action == ApplyAction::Swap
        && let Some(staged) = &plan.staged_dir
    {
        let _ = std::fs::remove_dir_all(staged);
    }

    if !plan.relaunch {
        return Ok(());
    }

    let app_exe = app_binary_in(&plan.install_dir);
    let mut child = spawn_detached(&app_exe, &[])?;

    if plan.action == ApplyAction::Swap && plan.watch_seconds > 0 {
        let deadline = Instant::now() + Duration::from_secs(plan.watch_seconds);
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    // New build crashed during startup: automatically roll back to `.previous`.
                    let prev_ver = match roll_back(&plan.install_dir) {
                        Ok(Some(r)) => r.version,
                        Ok(None) => plan.previous_version.clone().unwrap_or_else(|| "previous version".into()),
                        Err(rb_err) => {
                            let _ = write_outcome(
                                &plan.updates_dir,
                                &UpdateOutcome {
                                    ok: false,
                                    action: "failed".into(),
                                    version: plan.version.clone(),
                                    previous_version: plan.previous_version.clone(),
                                    message: format!(
                                        "Sift v{} exited early ({status}) and automatic rollback failed: {rb_err:#}",
                                        plan.version
                                    ),
                                },
                            );
                            return Err(rb_err);
                        }
                    };
                    if !cfg!(test) && !is_sandbox() {
                        os::update_uninstall_version(&plan.install_dir, &prev_ver);
                    }
                    let _ = write_outcome(
                        &plan.updates_dir,
                        &UpdateOutcome {
                            ok: false,
                            action: "rollback_after_crash".into(),
                            version: prev_ver.clone(),
                            previous_version: Some(plan.version.clone()),
                            message: format!(
                                "Sift v{} exited unexpectedly ({status}) during startup and was automatically rolled back to v{prev_ver}.",
                                plan.version
                            ),
                        },
                    );
                    let fallback_exe = app_binary_in(&plan.install_dir);
                    let _ = spawn_detached(&fallback_exe, &[]);
                    return Ok(());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(250)),
                Err(_) => break,
            }
        }
    }
    Ok(())
}

/// Build CLI arguments for `sift update apply ...` so both the window and CLI invoke the helper
/// identically.
pub fn helper_args(plan: &ApplyPlan) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "update".into(),
        "apply".into(),
        "--action".into(),
        match plan.action {
            ApplyAction::Swap => "swap".into(),
            ApplyAction::Rollback => "rollback".into(),
        },
        "--install".into(),
        plan.install_dir.as_os_str().to_os_string(),
        "--updates".into(),
        plan.updates_dir.as_os_str().to_os_string(),
        "--version".into(),
        plan.version.clone().into(),
        "--watch-seconds".into(),
        plan.watch_seconds.to_string().into(),
    ];
    if let Some(s) = &plan.staged_dir {
        args.push("--staged".into());
        args.push(s.as_os_str().to_os_string());
    }
    if let Some(pid) = plan.wait_pid {
        args.push("--wait-pid".into());
        args.push(pid.to_string().into());
    }
    if let Some(started) = plan.wait_started {
        args.push("--wait-started".into());
        args.push(started.to_string().into());
    }
    if let Some(prev) = &plan.previous_version {
        args.push("--previous-version".into());
        args.push(prev.clone().into());
    }
    if plan.relaunch {
        args.push("--relaunch".into());
    }
    args
}

// ---- per-user install & uninstall (`sift install` / `sift uninstall`) -----------------------

/// Copy Sift's product files from `source` (an extracted portable zip) into `target`
/// (`%LOCALAPPDATA%\Sift`), write `install.toml`, and register Start Menu + Installed Apps.
pub fn install_from(source: &Path, target: &Path, record: &InstallRecord) -> Result<Vec<String>> {
    if !has_app_or_cli_binary(source) {
        bail!("{} does not contain Sift executables", source.display());
    }
    let stage_tmp = updates_dir().join(format!("installing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage_tmp);
    std::fs::create_dir_all(&stage_tmp)?;

    let mut copied = 0usize;
    for name in PRODUCT_ENTRIES {
        let src = source.join(name);
        if src.exists() {
            copy_entry(&src, &stage_tmp.join(name))?;
            copied += 1;
        }
    }
    if copied == 0 {
        let _ = std::fs::remove_dir_all(&stage_tmp);
        bail!("no Sift product files found in {}", source.display());
    }
    write_record(&stage_tmp, record)?;

    let res = swap_in(&stage_tmp, target);
    let _ = std::fs::remove_dir_all(&stage_tmp);
    res?;

    let notes = if is_sandbox() { Vec::new() } else { os::register_install(target, &record.version) };
    Ok(notes)
}

/// Remove Sift's Start Menu shortcut, Installed Apps entry, and installation folder (leaving
/// settings, engine folder, and models folder completely untouched).
pub fn uninstall(target: &Path) -> Result<()> {
    if !target.exists() {
        bail!("Sift is not installed at {}", target.display());
    }
    if !is_sandbox() {
        os::unregister_install();
    }
    let self_inside = std::env::current_exe().ok().is_some_and(|e| e.starts_with(target));
    if self_inside {
        os::schedule_folder_delete(target);
    } else {
        std::fs::remove_dir_all(target).with_context(|| format!("removing {}", target.display()))?;
    }
    Ok(())
}

// ---- unit tests -----------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "sift-updater-test-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_minimal_install(dir: &Path, version: &str) {
        std::fs::create_dir_all(dir.join("prompts/surya-2.5")).unwrap();
        std::fs::create_dir_all(dir.join("catalog")).unwrap();
        #[cfg(windows)]
        {
            std::fs::write(dir.join("sift-app.exe"), format!("app-{version}")).unwrap();
            std::fs::write(dir.join("sift.exe"), format!("cli-{version}")).unwrap();
            std::fs::write(dir.join("pdfium.dll"), b"pdfium").unwrap();
        }
        #[cfg(not(windows))]
        {
            std::fs::write(dir.join("sift-app"), format!("app-{version}")).unwrap();
            std::fs::write(dir.join("sift"), format!("cli-{version}")).unwrap();
        }
        std::fs::write(dir.join("catalog/surya-2.5.toml"), "id = \"surya-2.5\"\n").unwrap();
        write_record(
            dir,
            &InstallRecord {
                version: version.into(),
                lane: "dev".into(),
                commit: "1234567".into(),
                time: 1_700_000_000,
                origin: "test".into(),
            },
        )
        .unwrap();
    }

    #[test]
    fn semver_ordering_and_prereleases() {
        assert_eq!(compare_versions("1.0.0-alpha.3", "1.0.0-beta.2"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-beta.2", "1.0.0-beta.3"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-beta.2", "1.0.0-beta.10"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-beta.3", "1.0.0"), Ordering::Less);
        assert_eq!(compare_versions("v1.0.0", "1.0.0"), Ordering::Equal);
        assert_eq!(compare_versions("1.0.0", "1.0.1-dev.1"), Ordering::Less);
        assert_eq!(compare_versions("1.0.1-dev.1", "1.0.1-dev.2"), Ordering::Less);
        assert_eq!(compare_versions("1.0.1-dev.2", "1.0.1"), Ordering::Less);
        assert_eq!(compare_versions("1.0.1.dev.1", "1.0.1.dev.2"), Ordering::Less);
        assert_eq!(compare_versions("1.0.1.dev.2", "1.0.1"), Ordering::Less);
        assert_eq!(compare_versions("1.0.1", "1.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("1.0.1", "1.1.0-dev.1"), Ordering::Less);
        assert_eq!(compare_versions("1.1.0-dev.1", "1.1.0"), Ordering::Less);
        assert_eq!(compare_versions("2.0.0-alpha.1", "1.9.9"), Ordering::Greater);
    }

    #[test]
    fn manifest_parse_and_asset_lookup() {
        let json = r#"{
            "version": "1.0.0-beta.4",
            "tag": "v1.0.0-beta.4",
            "lane": "dev",
            "commit": "abcdef1234567890",
            "published": "2026-12-01",
            "notes": "Auto-update improvements",
            "url": "https://github.com/NairoDorian/Sift_PDF_to_MD/releases/tag/v1.0.0-beta.4",
            "assets": [
                {"target": "windows-x64-portable", "file": "Sift_1.0.0-beta.4_win-x64.zip", "url": "https://example.com/win.zip", "size": 25000000, "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},
                {"target": "linux-x64-appimage", "file": "Sift_1.0.0-beta.4_amd64.AppImage", "url": "https://example.com/linux.AppImage", "size": 30000000, "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},
                {"target": "macos-arm64-dmg", "file": "Sift_1.0.0-beta.4_aarch64.dmg", "url": "https://example.com/mac.dmg", "size": 28000000, "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"}
            ]
        }"#;
        let m: ReleaseManifest = serde_json::from_str(json).unwrap();
        assert_eq!(m.version, "1.0.0-beta.4");
        let picked = pick_asset(&m).expect("platform asset");
        #[cfg(windows)]
        assert_eq!(picked.target, "windows-x64-portable");
        #[cfg(target_os = "macos")]
        assert_eq!(picked.target, "macos-arm64-dmg");
        #[cfg(all(unix, not(target_os = "macos")))]
        assert_eq!(picked.target, "linux-x64-appimage");
    }

    #[test]
    fn zip_slip_entries_are_rejected() {
        assert!(safe_rel_path("../evil.exe").is_err());
        assert!(safe_rel_path("sub/../../evil.exe").is_err());
        assert!(safe_rel_path("/etc/passwd").is_err());
        assert!(safe_rel_path(r"C:\Windows\evil.dll").is_err());
        assert_eq!(safe_rel_path("prompts/surya-2.5/table.txt").unwrap(), PathBuf::from("prompts/surya-2.5/table.txt"));
    }

    #[test]
    fn swap_in_preserves_uninstall_portable_and_data_and_rolls_back() {
        let root = temp_dir("swap");
        let install = root.join("install");
        let staged = root.join("staged");
        write_minimal_install(&install, "1.0.0-beta.2");
        write_minimal_install(&staged, "1.0.0-beta.3");
        std::fs::write(install.join("uninstall.exe"), b"nsis-uninstaller").unwrap();
        std::fs::write(install.join("portable"), b"").unwrap();
        std::fs::create_dir_all(install.join("Data")).unwrap();
        std::fs::write(install.join("Data/settings.toml"), "keep = true\n").unwrap();

        swap_in(&staged, &install).expect("swap succeeds");
        assert_eq!(read_record(&install).unwrap().version, "1.0.0-beta.3");
        assert_eq!(read_record(&install.join(PREVIOUS_DIR)).unwrap().version, "1.0.0-beta.2");
        assert_eq!(std::fs::read(install.join("uninstall.exe")).unwrap(), b"nsis-uninstaller");
        assert!(install.join("portable").is_file());
        assert_eq!(std::fs::read_to_string(install.join("Data/settings.toml")).unwrap(), "keep = true\n");

        let restored = roll_back(&install).expect("rollback succeeds");
        assert_eq!(restored.unwrap().version, "1.0.0-beta.2");
        assert_eq!(read_record(&install).unwrap().version, "1.0.0-beta.2");
        assert!(!install.join(PREVIOUS_DIR).exists());
        assert_eq!(std::fs::read(install.join("uninstall.exe")).unwrap(), b"nsis-uninstaller");
        assert_eq!(std::fs::read_to_string(install.join("Data/settings.toml")).unwrap(), "keep = true\n");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn outcome_and_restart_session_are_read_once() {
        let dir = temp_dir("io");
        let out = UpdateOutcome {
            ok: true,
            action: "updated".into(),
            version: "1.0.0-beta.3".into(),
            previous_version: Some("1.0.0-beta.2".into()),
            message: "Updated cleanly".into(),
        };
        write_outcome(&dir, &out).unwrap();
        assert_eq!(take_outcome(&dir).as_ref(), Some(&out));
        assert!(take_outcome(&dir).is_none(), "outcome must be read-once");

        let sess = RestartSession {
            page: "convert".into(),
            input: r"C:\Docs\sample.pdf".into(),
            pages: "1-5".into(),
            recursive: false,
            force: true,
            output: String::new(),
        };
        save_restart_session(&dir, &sess).unwrap();
        assert_eq!(take_restart_session(&dir).as_ref(), Some(&sess));
        assert!(take_restart_session(&dir).is_none(), "session must be read-once");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn process_started_and_wait_handles_missing_and_mismatched_pid() {
        let me = std::process::id();
        let started = process_started(me);
        #[cfg(windows)]
        {
            let ts = started.expect("current process start time on Windows");
            // Mismatched start time simulates a recycled PID: must return immediately without waiting.
            wait_for_exit(me, Some(ts.wrapping_add(1)), Duration::from_secs(1))
                .expect("recycled PID returns immediately");
        }
        #[cfg(not(windows))]
        let _ = started;
        // Non-existent PID must return immediately.
        wait_for_exit(999_999_991, None, Duration::from_millis(200)).expect("exited PID returns immediately");
    }

    #[cfg(windows)]
    #[test]
    fn apply_rolls_back_automatically_when_new_binary_crashes_during_watch() {
        // Build a sandbox where the "old" app is a clean `cmd /C exit 0` copy? Even simpler:
        // copy `cmd.exe`? No — `cmd.exe` invoked with no args stays open; instead use
        // `where.exe` (exits non-zero when called with no args!) as the "crashing new build" and
        // `hostname.exe` (exits 0 immediately!) as the "good previous build". Both are tiny
        // built-in System32 executables!
        let sys32 =
            PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join("System32");
        let good_exe = sys32.join("hostname.exe");
        let bad_exe = sys32.join("where.exe");
        if !good_exe.is_file() || !bad_exe.is_file() {
            return;
        }
        let root = temp_dir("crash-rollback");
        let install = root.join("install");
        let staged = root.join("staged");
        let updates = root.join("updates");
        write_minimal_install(&install, "1.0.0-beta.2");
        write_minimal_install(&staged, "1.0.0-beta.3");
        std::fs::copy(&good_exe, install.join("sift-app.exe")).unwrap();
        std::fs::copy(&bad_exe, staged.join("sift-app.exe")).unwrap();

        let plan = ApplyPlan {
            action: ApplyAction::Swap,
            install_dir: install.clone(),
            updates_dir: updates.clone(),
            staged_dir: Some(staged),
            wait_pid: None,
            wait_started: None,
            version: "1.0.0-beta.3".into(),
            previous_version: Some("1.0.0-beta.2".into()),
            relaunch: true,
            watch_seconds: 5,
        };
        apply(&plan).expect("apply completes rollback");
        assert_eq!(read_record(&install).unwrap().version, "1.0.0-beta.2", "rolled back to beta.2");
        let outcome = take_outcome(&updates).expect("outcome written");
        assert!(!outcome.ok);
        assert_eq!(outcome.action, "rollback_after_crash");
        assert_eq!(outcome.version, "1.0.0-beta.2");

        let _ = std::fs::remove_dir_all(&root);
    }

    fn sign_ephemeral(pair: &minisign::KeyPair, bytes: &[u8], trusted: &str) -> (String, String) {
        let sig_box =
            minisign::sign(None, &pair.sk, std::io::Cursor::new(bytes), Some(trusted), Some("Sift test")).unwrap();
        let pub_box = pair.pk.to_box().unwrap().to_string();
        (sig_box.into_string(), pub_box)
    }

    #[test]
    fn embedded_release_public_key_parses_and_has_key_id() {
        let pk = minisign_verify::PublicKey::decode(RELEASE_PUBLIC_KEY.trim()).expect("embedded key parses");
        let _ = pk;
        assert_eq!(release_key_id(), "AC1428C2C05F94EE");
    }

    #[test]
    fn minisign_valid_signature_and_trusted_facts_pass() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let payload = b"sift-release-archive-bytes-v1.0.0";
        let trusted = "file:Sift_1.0.0_win-x64.zip version:1.0.0 lane:release commit:abc1234 time:1700000000";
        let (sig, pk) = sign_ephemeral(&pair, payload, trusted);

        let facts = verify_minisign_with(payload, &sig, &pk, "Sift_1.0.0_win-x64.zip").expect("signature verifies");
        assert_eq!(facts.file, "Sift_1.0.0_win-x64.zip");
        assert_eq!(facts.version, "1.0.0");
        assert_eq!(facts.lane, "release");
        assert_eq!(facts.commit, "abc1234");
        assert_eq!(facts.time, 1_700_000_000);
    }

    #[test]
    fn minisign_tampered_bytes_are_rejected() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let mut payload = b"sift-release-archive-bytes-v1.0.0".to_vec();
        let trusted = "file:Sift_1.0.0_win-x64.zip version:1.0.0 lane:release commit:abc1234 time:1700000000";
        let (sig, pk) = sign_ephemeral(&pair, &payload, trusted);

        payload[0] ^= 0xFF;
        assert!(verify_minisign_with(&payload, &sig, &pk, "Sift_1.0.0_win-x64.zip").is_err());
    }

    #[test]
    fn minisign_wrong_filename_replay_is_rejected() {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let payload = b"sift-release-archive-bytes-v1.0.0";
        let trusted = "file:other.zip version:1.0.0 lane:release commit:abc1234 time:1700000000";
        let (sig, pk) = sign_ephemeral(&pair, payload, trusted);

        let err = verify_minisign_with(payload, &sig, &pk, "Sift_1.0.0_win-x64.zip").unwrap_err();
        assert!(err.to_string().contains("bound to file"), "unexpected error: {err}");
    }

    #[test]
    fn minisign_wrong_public_key_is_rejected() {
        let pair_a = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pair_b = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let payload = b"sift-release-archive-bytes-v1.0.0";
        let trusted = "file:Sift_1.0.0_win-x64.zip version:1.0.0 lane:release commit:abc1234 time:1700000000";
        let (sig, _) = sign_ephemeral(&pair_a, payload, trusted);
        let pk_b = pair_b.pk.to_box().unwrap().to_string();

        assert!(verify_minisign_with(payload, &sig, &pk_b, "Sift_1.0.0_win-x64.zip").is_err());
    }
}
