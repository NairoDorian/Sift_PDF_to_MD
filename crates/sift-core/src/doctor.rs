//! System health diagnostics (`sift doctor`) and optional on-demand NVIDIA driver + CUDA toolkit
//! update advisories (using Sift's existing `reqwest`, `serde_json`, and `regex` — zero new crates).
//!
//! Offline by default: `report(false)` touches only the local machine. Passing `online = true`
//! (from `sift doctor --online` or the About page's "Check GPU driver & CUDA" button) queries
//! NVIDIA's public lookup APIs and reports findings only — Sift never installs drivers or toolkits.

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{build_info, config, engine, meters, models, paths, pdf, updater};

pub const CUDA_DOWNLOAD_URL: &str = "https://developer.nvidia.com/cuda-downloads";
const NVIDIA_PRODUCTS_URL: &str = "https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=3";
const NVIDIA_DRIVER_SERVICE: &str =
    "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php";
const CUDA_REDIST_INDEX: &str = "https://developer.download.nvidia.com/compute/cuda/redist/";
const UA: &str = "sift-doctor";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HealthItem {
    pub name: String,
    /// `"ok"` | `"warn"` | `"error"` | `"info"`
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DriverAdvisory {
    pub gpu_name: String,
    pub installed: String,
    pub latest_version: Option<String>,
    pub latest_name: Option<String>,
    pub released: Option<String>,
    pub details_url: Option<String>,
    /// `"up_to_date"` | `"update_available"` | `"newer_than_listed"` | `"offline"` | `"error"`
    pub status: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CudaAdvisory {
    pub installed_toolkit: Option<String>,
    pub driver_cuda: Option<String>,
    pub latest_version: Option<String>,
    pub released: Option<String>,
    pub download_url: String,
    /// `"up_to_date"` | `"update_available"` | `"newer_than_listed"` | `"not_installed"` | `"offline"` | `"error"`
    pub status: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DoctorReport {
    pub version: String,
    pub short_commit: String,
    pub lane: String,
    pub target: String,
    pub os: String,
    pub arch: String,
    pub cpu_threads: usize,
    pub ram_total_mb: Option<u64>,
    pub install_mode: String,
    pub install_dir: String,
    pub items: Vec<HealthItem>,
    pub drivers: Vec<DriverAdvisory>,
    pub cuda: CudaAdvisory,
    pub app_update_summary: Option<String>,
}

// ---- numeric dotted version comparison ------------------------------------------------------

/// Compare dotted numeric versions such as `"591.44"` vs `"621.24"` or `"13.4.0"` vs `"13.5.0"`.
pub fn compare_numeric_versions(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0))
            .collect()
    };
    let pa = parse(a);
    let pb = parse(b);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        if va != vb {
            return va.cmp(&vb);
        }
    }
    Ordering::Equal
}

// ---- local GPU & CUDA toolkit probes --------------------------------------------------------

struct DetectedGpu {
    name: String,
    total_mib: u64,
    driver: String,
}

fn detect_nvidia_gpus() -> Vec<DetectedGpu> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args(["--query-gpu=name,memory.total,driver_version", "--format=csv,noheader,nounits"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(o) = cmd.output() else { return Vec::new() };
    if !o.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(',').map(str::trim).collect();
            if f.len() < 3 || f[0].is_empty() {
                return None;
            }
            Some(DetectedGpu { name: f[0].to_string(), total_mib: f[1].parse().unwrap_or(0), driver: f[2].to_string() })
        })
        .collect()
}

/// Parse NVIDIA's CUDA Toolkit `version.json` (`{ "cuda": { "version": "13.5.0" }, "cuda_nvcc": { "version": "13.5.37" } }`).
fn parse_cuda_version_json(text: &str) -> (Option<String>, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return (None, None);
    };
    let sdk = v["cuda"]["version"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let nvcc = v["cuda_nvcc"]["version"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    (sdk, nvcc)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct InstalledCuda {
    /// CUDA Toolkit SDK version from `version.json` or `CUDA_PATH` (e.g. `"13.5.0"` or `"13.5"`).
    sdk_version: Option<String>,
    /// `nvcc` compiler component version (e.g. `"13.5.37"`), which has its own patch number distinct
    /// from the CUDA SDK release label (`"13.5.0"`).
    nvcc_version: Option<String>,
}

impl InstalledCuda {
    fn display_version(&self) -> Option<String> {
        self.sdk_version.clone().or_else(|| self.nvcc_version.clone())
    }
}

fn find_nvcc_root() -> Option<PathBuf> {
    let finder = if cfg!(windows) { "where" } else { "which" };
    let mut cmd = Command::new(finder);
    cmd.arg("nvcc");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let o = cmd.output().ok()?;
    if !o.status.success() {
        return None;
    }
    let first = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_string();
    if first.is_empty() {
        return None;
    }
    // `<root>/bin/nvcc(.exe)` -> `<root>`
    PathBuf::from(first).parent()?.parent().map(PathBuf::from)
}

fn detect_cuda_toolkit() -> Option<InstalledCuda> {
    let mut found = InstalledCuda::default();

    // 1. Prefer NVIDIA's official `version.json` in `CUDA_PATH` or next to `nvcc`: it carries the
    //    true CUDA SDK release version (`"cuda": { "version": "13.5.0" }`), unlike `nvcc --version`
    //    which reports the nvcc component build (`V13.5.37`).
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("CUDA_PATH").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(p));
    }
    if let Some(root) = find_nvcc_root()
        && !roots.contains(&root)
    {
        roots.push(root);
    }
    for root in &roots {
        if let Ok(text) = std::fs::read_to_string(root.join("version.json")) {
            let (sdk, nvcc) = parse_cuda_version_json(&text);
            if found.sdk_version.is_none() {
                found.sdk_version = sdk;
            }
            if found.nvcc_version.is_none() {
                found.nvcc_version = nvcc;
            }
            if found.sdk_version.is_some() {
                break;
            }
        }
    }

    // 2. Probe `nvcc --version` for the release major.minor and nvcc component build.
    let mut cmd = Command::new("nvcc");
    cmd.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if let Ok(o) = cmd.output()
        && o.status.success()
    {
        let out = String::from_utf8_lossy(&o.stdout);
        let re = Regex::new(r"release\s+(\d+\.\d+)(?:,\s*V(\d+\.\d+\.\d+))?").expect("cuda regex");
        if let Some(m) = re.captures(&out) {
            if found.nvcc_version.is_none() {
                found.nvcc_version = m.get(2).map(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from);
            }
            if found.sdk_version.is_none() {
                found.sdk_version = m.get(1).map(|x| x.as_str()).filter(|s| !s.is_empty()).map(String::from);
            }
        }
    }

    // 3. Fallback: inspect CUDA_PATH folder name (e.g. `...\CUDA\v13.5`).
    if found.sdk_version.is_none()
        && let Some(p) = std::env::var_os("CUDA_PATH").filter(|v| !v.is_empty())
    {
        let pb = PathBuf::from(p);
        if let Some(name) = pb.file_name().and_then(|n| n.to_str())
            && let Some(ver) = name.strip_prefix('v')
            && ver.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            found.sdk_version = Some(ver.to_string());
        }
    }

    if found.sdk_version.is_some() || found.nvcc_version.is_some() { Some(found) } else { None }
}

// ---- NVIDIA driver & CUDA toolkit online lookups --------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NvidiaDriver {
    pub version: String,
    pub name: String,
    pub released: String,
    pub details_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CudaRelease {
    pub version: String,
    pub nvcc_version: Option<String>,
    pub released: Option<String>,
}

fn http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .expect("doctor http client")
}

fn normalize_gpu_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower.strip_prefix("nvidia ").unwrap_or(&lower).trim().to_string()
}

fn xml_attr<'a>(entry: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let at = entry.find(&pat)? + pat.len();
    let len = entry[at..].find('"')?;
    Some(&entry[at..at + len])
}

fn xml_elem<'a>(entry: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let at = entry.find(&open)? + open.len();
    let len = entry[at..].find(&close)?;
    Some(&entry[at..at + len])
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extract `(pfid, psid)` from NVIDIA's `lookupValueSearch.aspx?TypeID=3` XML response
/// (`<LookupValue ParentID="..."><Name>...</Name><Value>...</Value></LookupValue>`).
pub fn match_nvidia_product(xml: &str, gpu_name: &str) -> Option<(u32, u32)> {
    let wanted = normalize_gpu_name(gpu_name);
    let mut rest = xml;
    while let Some(start) = rest.find("<LookupValue") {
        rest = &rest[start..];
        let end = rest.find("</LookupValue>")?;
        let entry = &rest[..end];
        rest = &rest[end..];
        let Some(series) = xml_attr(entry, "ParentID") else { continue };
        let (Some(name), Some(product)) = (xml_elem(entry, "Name"), xml_elem(entry, "Value")) else {
            continue;
        };
        if normalize_gpu_name(&xml_unescape(name)) == wanted {
            return Some((product.trim().parse().ok()?, series.trim().parse().ok()?));
        }
    }
    None
}

/// Parse NVIDIA's `AjaxDriverService.php` JSON response into [`NvidiaDriver`].
pub fn parse_nvidia_driver_json(json_text: &str) -> Result<NvidiaDriver> {
    let v: serde_json::Value = serde_json::from_str(json_text).context("parsing NVIDIA driver service JSON")?;
    let info = v["IDS"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("downloadInfo"))
        .ok_or_else(|| anyhow!("no driver entry returned by NVIDIA"))?;
    let text = |key: &str| info[key].as_str().map(|s| percent_decode(s.trim()));
    let version =
        text("Version").filter(|s| !s.is_empty()).ok_or_else(|| anyhow!("NVIDIA driver entry missing Version"))?;
    let name = text("Name").filter(|s| !s.is_empty()).unwrap_or_else(|| "NVIDIA Driver".into());
    let released = text("ReleaseDateTime").unwrap_or_default();
    let details_url = text("DetailsURL")
        .filter(|s| s.starts_with("https://"))
        .or_else(|| {
            info["ID"]
                .as_str()
                .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
                .map(|id| format!("https://www.nvidia.com/en-us/drivers/details/{id}/"))
        })
        .unwrap_or_else(|| "https://www.nvidia.com/en-us/drivers/".into());
    Ok(NvidiaDriver { version, name, released, details_url })
}

pub fn lookup_latest_nvidia_driver(gpu_name: &str) -> Result<NvidiaDriver> {
    let client = http_client();
    let xml = client
        .get(NVIDIA_PRODUCTS_URL)
        .send()
        .context("contacting NVIDIA product lookup")?
        .error_for_status()?
        .text()?;
    let (pfid, psid) = match_nvidia_product(&xml, gpu_name)
        .ok_or_else(|| anyhow!("GPU {gpu_name:?} not found in NVIDIA driver lookup table"))?;
    let os_id = if cfg!(windows) { "57" } else { "12" };
    let url = format!(
        "{NVIDIA_DRIVER_SERVICE}?func=DriverManualLookup&psid={psid}&pfid={pfid}&osID={os_id}&languageCode=1033&isWHQL=1&dch=1&upCRD=0&sort1=0&numberOfResults=1"
    );
    let body = client.get(&url).send().context("contacting NVIDIA driver service")?.error_for_status()?.text()?;
    parse_nvidia_driver_json(&body)
}

/// Find the highest `redistrib_<X.Y.Z>.json` filename in NVIDIA's CUDA redist index HTML.
pub fn parse_newest_cuda_redist_file(index_html: &str) -> Option<(String, String)> {
    let re = Regex::new(r"redistrib_(\d+\.\d+\.\d+)\.json").expect("cuda redist regex");
    let mut best: Option<(String, String)> = None;
    for caps in re.captures_iter(index_html) {
        let ver = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if ver.is_empty() {
            continue;
        }
        let file = format!("redistrib_{ver}.json");
        match &best {
            None => best = Some((ver.to_string(), file)),
            Some((cur, _)) if compare_numeric_versions(ver, cur) == Ordering::Greater => {
                best = Some((ver.to_string(), file));
            }
            _ => {}
        }
    }
    best
}

pub fn lookup_newest_cuda_toolkit() -> Result<CudaRelease> {
    let client = http_client();
    let html = client
        .get(CUDA_REDIST_INDEX)
        .send()
        .context("contacting NVIDIA CUDA redist index")?
        .error_for_status()?
        .text()?;
    let (mut version, file) = parse_newest_cuda_redist_file(&html)
        .ok_or_else(|| anyhow!("no redistrib_<version>.json found in CUDA index"))?;
    let mut released = None;
    let mut nvcc_version = None;
    if let Some(v) = client
        .get(format!("{CUDA_REDIST_INDEX}{file}"))
        .send()
        .ok()
        .and_then(|r| r.error_for_status().ok())
        .and_then(|r| r.json::<serde_json::Value>().ok())
    {
        if let Some(lbl) = v["release_label"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            version = lbl.to_string();
        }
        released = v["release_date"].as_str().map(String::from);
        nvcc_version = v["cuda_nvcc"]["version"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    }
    Ok(CudaRelease { version, nvcc_version, released })
}

fn evaluate_driver(gpu_name: &str, installed: &str, latest: &NvidiaDriver) -> DriverAdvisory {
    let (status, summary) = match compare_numeric_versions(installed, &latest.version) {
        Ordering::Equal => {
            ("up_to_date", format!("NVIDIA {installed} is up to date ({}, released {}).", latest.name, latest.released))
        }
        Ordering::Less => (
            "update_available",
            format!("NVIDIA {installed} is behind {} {} (released {}).", latest.name, latest.version, latest.released),
        ),
        Ordering::Greater => (
            "newer_than_listed",
            format!("NVIDIA {installed} is newer than listed {} ({}).", latest.name, latest.version),
        ),
    };
    DriverAdvisory {
        gpu_name: gpu_name.to_string(),
        installed: installed.to_string(),
        latest_version: Some(latest.version.clone()),
        latest_name: Some(latest.name.clone()),
        released: Some(latest.released.clone()),
        details_url: Some(latest.details_url.clone()),
        status: status.into(),
        summary,
    }
}

fn evaluate_cuda(
    installed: Option<InstalledCuda>,
    driver_cuda: Option<(u32, u32)>,
    newest: &CudaRelease,
) -> CudaAdvisory {
    let date_note = newest.released.as_deref().map(|d| format!(" (released {d})")).unwrap_or_default();
    let driver_str = driver_cuda.map(|(a, b)| format!("{a}.{b}"));
    let driver_note = match driver_cuda {
        Some((maj, min)) => {
            let mm: Vec<u32> = newest.version.split('.').take(2).map(|p| p.parse().unwrap_or(0)).collect();
            let nmaj = mm.first().copied().unwrap_or(0);
            let nmin = mm.get(1).copied().unwrap_or(0);
            if (nmaj, nmin) > (maj, min) {
                format!(" Needs a driver supporting CUDA {nmaj}.{nmin} (current driver supports {maj}.{min}).")
            } else {
                String::new()
            }
        }
        None => String::new(),
    };
    let installed_display = installed.as_ref().and_then(InstalledCuda::display_version);
    let (status, summary) = match installed.as_ref() {
        None => (
            "not_installed",
            format!(
                "No local CUDA toolkit installed (optional: Sift bundles llama.cpp's CUDA runtime automatically). Latest is {}{date_note}.",
                newest.version
            ),
        ),
        Some(inst) => {
            // If we have an exact nvcc component version match with NVIDIA's newest redist manifest,
            // it is definitively up to date (prevents nvcc build `13.5.37` from ever being flagged
            // as "newer than 13.5.0").
            let nvcc_matches = match (&inst.nvcc_version, &newest.nvcc_version) {
                (Some(a), Some(b)) => compare_numeric_versions(a, b) == Ordering::Equal,
                _ => false,
            };
            let cmp = if nvcc_matches {
                Ordering::Equal
            } else if let Some(sdk) = inst.sdk_version.as_deref() {
                compare_numeric_versions(sdk, &newest.version)
            } else if let (Some(a), Some(b)) = (inst.nvcc_version.as_deref(), newest.nvcc_version.as_deref()) {
                compare_numeric_versions(a, b)
            } else if let Some(v) = inst.nvcc_version.as_deref() {
                // Compare major.minor only when we only have nvcc's build number and no manifest nvcc version.
                let mm: String = v.split('.').take(2).collect::<Vec<_>>().join(".");
                let nmm: String = newest.version.split('.').take(2).collect::<Vec<_>>().join(".");
                compare_numeric_versions(&mm, &nmm)
            } else {
                Ordering::Equal
            };
            let shown = inst.sdk_version.as_deref().unwrap_or_else(|| {
                if nvcc_matches { newest.version.as_str() } else { inst.nvcc_version.as_deref().unwrap_or("") }
            });
            match cmp {
                Ordering::Less => (
                    "update_available",
                    format!("CUDA toolkit {shown} is behind {}{date_note}.{driver_note}", newest.version),
                ),
                Ordering::Equal => ("up_to_date", format!("CUDA toolkit {shown} is up to date{date_note}.")),
                Ordering::Greater => (
                    "newer_than_listed",
                    format!("CUDA toolkit {shown} is newer than NVIDIA's listed {}.", newest.version),
                ),
            }
        }
    };
    CudaAdvisory {
        installed_toolkit: installed_display,
        driver_cuda: driver_str,
        latest_version: Some(newest.version.clone()),
        released: newest.released.clone(),
        download_url: CUDA_DOWNLOAD_URL.into(),
        status: status.into(),
        summary,
    }
}

// ---- full doctor report ---------------------------------------------------------------------

/// Build Sift's machine and installation health report. With `online == true`, also checks NVIDIA
/// for newer WHQL drivers and CUDA toolkit releases (and Sift's release channel) — reporting only.
pub fn report(online: bool) -> DoctorReport {
    let inst = updater::install_status();
    let cfg = config::Config::load_saved().unwrap_or_default();
    let mut items = Vec::new();

    // 1. Sift install
    let mode_detail = match inst.install_mode.as_str() {
        "dev" => format!("Development build ({})", inst.install_dir),
        "portable" => format!("Portable mode ({})", inst.install_dir),
        "installed" => {
            let prev =
                inst.previous_version.as_deref().map(|v| format!(" · rollback available ({v})")).unwrap_or_default();
            format!("Per-user install ({}){prev}", inst.install_dir)
        }
        _ => format!("System package ({})", inst.install_dir),
    };
    items.push(HealthItem { name: "Sift install".into(), status: "ok".into(), detail: mode_detail });

    // 1b. Release signing
    items.push(HealthItem {
        name: "Release signing".into(),
        status: "ok".into(),
        detail: format!("Minisign Ed25519 verification active (key ID {}).", updater::release_key_id()),
    });

    // 2. PDFium
    match pdf::pdfium::locate_library() {
        Some(p) => items.push(HealthItem {
            name: "PDFium".into(),
            status: "ok".into(),
            detail: format!("Found ({})", p.display()),
        }),
        None => items.push(HealthItem {
            name: "PDFium".into(),
            status: "error".into(),
            detail: "PDFium library not found (set SIFT_PDFIUM or place pdfium.dll next to sift.exe).".into(),
        }),
    }

    // 3. Prompts & catalog
    let prompts = paths::prompts_dir();
    let catalog = paths::catalog_dir();
    if prompts.join("surya-2.5").is_dir() && catalog.join("surya-2.5.toml").is_file() {
        items.push(HealthItem {
            name: "Prompts & catalog".into(),
            status: "ok".into(),
            detail: "Bundled Surya 2.5 prompts and model catalog verified.".into(),
        });
    } else {
        items.push(HealthItem {
            name: "Prompts & catalog".into(),
            status: "error".into(),
            detail: format!("Missing bundled files (prompts: {}, catalog: {}).", prompts.display(), catalog.display()),
        });
    }

    // 4. Engine
    let eng = engine::status();
    let drv_cuda = engine::driver_cuda();
    let detected_backend = engine::detect_backend_with_cuda(drv_cuda);
    match (&eng.dir, &eng.active) {
        (None, _) => items.push(HealthItem {
            name: "llama.cpp engine".into(),
            status: "warn".into(),
            detail: "Engine folder not set yet (choose one in Setup or Engine).".into(),
        }),
        (Some(_), None) => items.push(HealthItem {
            name: "llama.cpp engine".into(),
            status: "warn".into(),
            detail: format!("No build installed yet (backend {}, detected {detected_backend}).", cfg.engine.backend),
        }),
        (Some(_), Some(active)) => items.push(HealthItem {
            name: "llama.cpp engine".into(),
            status: "ok".into(),
            detail: format!("{active} (backend {}, detected {detected_backend})", cfg.engine.backend),
        }),
    }

    // 5. Models
    let active_gemma = cfg.gemma.model.to_uppercase();
    match (paths::models_dir(), models::required(&cfg)) {
        (Err(_), _) => items.push(HealthItem {
            name: "Models".into(),
            status: "warn".into(),
            detail: format!("Models folder not set yet (active Gemma: {active_gemma} Q4)."),
        }),
        (Ok(_), Ok(req)) => {
            let missing: Vec<String> = req.iter().filter(|m| !m.missing().is_empty()).map(|m| m.id.clone()).collect();
            if missing.is_empty() {
                items.push(HealthItem {
                    name: "Models".into(),
                    status: "ok".into(),
                    detail: format!("All required models installed (Surya 2.5, layout, Gemma 4 {active_gemma} Q4)."),
                });
            } else {
                items.push(HealthItem {
                    name: "Models".into(),
                    status: "warn".into(),
                    detail: format!("Missing: {} (active Gemma: {active_gemma} Q4).", missing.join(", ")),
                });
            }
        }
        (Ok(_), Err(e)) => items.push(HealthItem {
            name: "Models".into(),
            status: "error".into(),
            detail: format!("Could not read model catalog: {e:#}"),
        }),
    }

    // 6. Hardware / GPU drivers / CUDA
    let sample = meters::Sampler::new().sample();
    let gpus = detect_nvidia_gpus();
    let drivers: Vec<DriverAdvisory> = gpus
        .iter()
        .map(|g| {
            if !online {
                return DriverAdvisory {
                    gpu_name: g.name.clone(),
                    installed: g.driver.clone(),
                    latest_version: None,
                    latest_name: None,
                    released: None,
                    details_url: None,
                    status: "offline".into(),
                    summary: format!(
                        "{} ({:.1} GB VRAM) · driver {} (not checked online).",
                        g.name,
                        g.total_mib as f64 / 1024.0,
                        g.driver
                    ),
                };
            }
            match lookup_latest_nvidia_driver(&g.name) {
                Ok(latest) => evaluate_driver(&g.name, &g.driver, &latest),
                Err(e) => DriverAdvisory {
                    gpu_name: g.name.clone(),
                    installed: g.driver.clone(),
                    latest_version: None,
                    latest_name: None,
                    released: None,
                    details_url: Some("https://www.nvidia.com/en-us/drivers/".into()),
                    status: "error".into(),
                    summary: format!("Driver {} installed; could not query NVIDIA: {e}", g.driver),
                },
            }
        })
        .collect();

    let installed_cuda = detect_cuda_toolkit();
    let installed_toolkit = installed_cuda.as_ref().and_then(InstalledCuda::display_version);
    let cuda = if !online {
        let summary = match (&installed_toolkit, drv_cuda) {
            (Some(tk), Some((a, b))) => {
                format!("Toolkit {tk} installed; driver supports CUDA {a}.{b} (not checked online).")
            }
            (Some(tk), None) => format!("Toolkit {tk} installed (not checked online)."),
            (None, Some((a, b))) => {
                format!("No local toolkit; driver supports CUDA {a}.{b} (llama.cpp runtime is bundled automatically).")
            }
            (None, None) => "No NVIDIA CUDA driver or toolkit detected.".into(),
        };
        CudaAdvisory {
            installed_toolkit,
            driver_cuda: drv_cuda.map(|(a, b)| format!("{a}.{b}")),
            latest_version: None,
            released: None,
            download_url: CUDA_DOWNLOAD_URL.into(),
            status: "offline".into(),
            summary,
        }
    } else {
        match lookup_newest_cuda_toolkit() {
            Ok(newest) => evaluate_cuda(installed_cuda, drv_cuda, &newest),
            Err(e) => CudaAdvisory {
                installed_toolkit,
                driver_cuda: drv_cuda.map(|(a, b)| format!("{a}.{b}")),
                latest_version: None,
                released: None,
                download_url: CUDA_DOWNLOAD_URL.into(),
                status: "error".into(),
                summary: format!("Could not query NVIDIA CUDA releases: {e}"),
            },
        }
    };

    let app_update_summary = if online {
        match updater::check(&cfg.updates.lane) {
            Ok(c) if c.update_available => Some(format!(
                "Update available: Sift v{} ({} lane, published {}). Run `sift update install` or update from Settings.",
                c.latest_version, c.lane, c.published
            )),
            Ok(c) => Some(format!("Sift v{} is up to date on the {} lane.", c.current_version, c.lane)),
            Err(e) => Some(format!("Could not check Sift releases: {e}")),
        }
    } else {
        None
    };

    DoctorReport {
        version: build_info::VERSION.into(),
        short_commit: build_info::short_commit().into(),
        lane: build_info::LANE.into(),
        target: build_info::TARGET.into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        cpu_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        ram_total_mb: sample.ram_total_mb,
        install_mode: inst.install_mode,
        install_dir: inst.install_dir,
        items,
        drivers,
        cuda,
        app_update_summary,
    }
}

/// Format a [`DoctorReport`] as clean, aligned plain text for `sift doctor`.
pub fn format_text(r: &DoctorReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Sift {} ({} · {}) — doctor", r.version, r.short_commit, r.lane);
    let _ = writeln!(out, "os:            {} {} ({})", r.os, r.arch, r.target);
    let ram =
        r.ram_total_mb.map(|m| format!("{:.1} GB RAM", m as f64 / 1024.0)).unwrap_or_else(|| "unknown RAM".into());
    let _ = writeln!(out, "hardware:      {} logical cores, {ram}", r.cpu_threads);
    for item in &r.items {
        let tag = match item.status.as_str() {
            "ok" => "OK   ",
            "warn" => "WARN ",
            "error" => "ERROR",
            _ => "INFO ",
        };
        let _ = writeln!(out, "{:<14} [{tag}] {}", format!("{}:", item.name), item.detail);
    }
    if r.drivers.is_empty() {
        let _ = writeln!(out, "gpu:           No NVIDIA GPU detected via nvidia-smi");
    } else {
        for d in &r.drivers {
            let prefix = if d.status == "update_available" { "UPDATE:       " } else { "gpu driver:   " };
            let _ = writeln!(out, "{prefix} {}", d.summary);
            if d.status == "update_available"
                && let Some(url) = &d.details_url
            {
                let _ = writeln!(out, "               Download: {url}");
            }
        }
    }
    let cuda_prefix = if r.cuda.status == "update_available" { "UPDATE:       " } else { "cuda toolkit: " };
    let _ = writeln!(out, "{cuda_prefix} {}", r.cuda.summary);
    if r.cuda.status == "update_available" {
        let _ = writeln!(out, "               Download: {}", r.cuda.download_url);
    }
    if let Some(app_upd) = &r.app_update_summary {
        let _ = writeln!(out, "sift release:  {app_upd}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_driver_lookup_xml_and_json_parsing() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><LookupValueSearch>
            <LookupValues>
                <LookupValue ParentID="127"><Name>NVIDIA GeForce RTX 4070</Name><Value>1015</Value></LookupValue>
                <LookupValue ParentID="129"><Name>GeForce RTX 4070 Laptop GPU</Name><Value>1006</Value></LookupValue>
                <LookupValue ParentID="127"><Name>NVIDIA GeForce RTX 4090</Name><Value>1001</Value></LookupValue>
            </LookupValues>
        </LookupValueSearch>"#;
        assert_eq!(match_nvidia_product(xml, "NVIDIA GeForce RTX 4070 Laptop GPU"), Some((1006, 129)));
        assert_eq!(match_nvidia_product(xml, "NVIDIA GeForce RTX 4090"), Some((1001, 127)));
        assert_eq!(match_nvidia_product(xml, "NVIDIA GeForce RTX 4070"), Some((1015, 127)));

        let json = r#"{
            "Success": "1",
            "IDS": [{
                "downloadInfo": {
                    "Version": "621.24",
                    "Name": "GeForce%20Game%20Ready%20Driver",
                    "ReleaseDateTime": "Thu Nov 12, 2026",
                    "DetailsURL": "https://www.nvidia.com/en-us/drivers/details/285321/"
                }
            }]
        }"#;
        let latest = parse_nvidia_driver_json(json).expect("driver json parses");
        assert_eq!(latest.version, "621.24");
        assert_eq!(latest.name, "GeForce Game Ready Driver");
        assert!(latest.details_url.contains("/285321/"));

        let behind = evaluate_driver("NVIDIA GeForce RTX 4070 Laptop GPU", "591.44", &latest);
        assert_eq!(behind.status, "update_available");
        let same = evaluate_driver("NVIDIA GeForce RTX 4070 Laptop GPU", "621.24", &latest);
        assert_eq!(same.status, "up_to_date");
        let newer = evaluate_driver("NVIDIA GeForce RTX 4070 Laptop GPU", "625.01", &latest);
        assert_eq!(newer.status, "newer_than_listed");
    }

    #[test]
    fn cuda_toolkit_index_and_version_comparison() {
        let html = r#"
            <a href="redistrib_12.8.0.json">redistrib_12.8.0.json</a>
            <a href="redistrib_13.4.0.json">redistrib_13.4.0.json</a>
            <a href="redistrib_13.5.0.json">redistrib_13.5.0.json</a>
        "#;
        let (ver, file) = parse_newest_cuda_redist_file(html).expect("newest cuda");
        assert_eq!(ver, "13.5.0");
        assert_eq!(file, "redistrib_13.5.0.json");

        // Verify NVIDIA's `version.json` parsing separates SDK version from nvcc component build.
        let vjson = r#"{"cuda":{"version":"13.5.0"},"cuda_nvcc":{"version":"13.5.37"}}"#;
        let (sdk, nvcc) = parse_cuda_version_json(vjson);
        assert_eq!(sdk.as_deref(), Some("13.5.0"));
        assert_eq!(nvcc.as_deref(), Some("13.5.37"));

        let newest_135 = CudaRelease {
            version: "13.5.0".into(),
            nvcc_version: Some("13.5.37".into()),
            released: Some("2026-11-04".into()),
        };
        // Neither version.json (13.5.0 + nvcc 13.5.37) nor nvcc-only (13.5.37) may report "newer than 13.5.0".
        let exact = evaluate_cuda(
            Some(InstalledCuda { sdk_version: Some("13.5.0".into()), nvcc_version: Some("13.5.37".into()) }),
            Some((13, 5)),
            &newest_135,
        );
        assert_eq!(exact.status, "up_to_date");
        assert!(exact.summary.contains("13.5.0 is up to date"));

        let nvcc_only = evaluate_cuda(
            Some(InstalledCuda { sdk_version: None, nvcc_version: Some("13.5.37".into()) }),
            Some((13, 5)),
            &newest_135,
        );
        assert_eq!(nvcc_only.status, "up_to_date");

        let newest = CudaRelease { version: "13.6.0".into(), nvcc_version: None, released: Some("2026-12-01".into()) };
        let old = evaluate_cuda(
            Some(InstalledCuda { sdk_version: Some("13.5.0".into()), nvcc_version: Some("13.5.37".into()) }),
            Some((13, 5)),
            &newest,
        );
        assert_eq!(old.status, "update_available");
        assert!(old.summary.contains("CUDA 13.6"));

        let ok = evaluate_cuda(
            Some(InstalledCuda { sdk_version: Some("13.6.0".into()), nvcc_version: None }),
            Some((13, 6)),
            &newest,
        );
        assert_eq!(ok.status, "up_to_date");

        let none = evaluate_cuda(None, Some((13, 5)), &newest);
        assert_eq!(none.status, "not_installed");
    }

    #[test]
    fn doctor_offline_report_includes_version_and_hardware() {
        let r = report(false);
        assert_eq!(r.version, build_info::VERSION);
        assert!(r.cpu_threads >= 1);
        assert!(!r.items.is_empty());
        let txt = format_text(&r);
        assert!(txt.starts_with("Sift "));
        assert!(txt.contains("logical cores"));
    }
}
