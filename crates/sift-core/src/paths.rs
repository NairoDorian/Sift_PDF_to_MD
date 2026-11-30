//! Where Sift keeps things (MASTER_PLAN section 5).
//!
//! - **Engine folder** and **models folder**: chosen by the user (settings `[folders]`, the
//!   window's folder pickers, `sift engine folder` / `sift models folder`). There is no default:
//!   nothing is downloaded before a folder is chosen, and never into `%APPDATA%`.
//! - **Settings file**: `%APPDATA%\com.nairodorian.sift\settings.toml` (the app's config folder),
//!   or `Data\settings.toml` next to the executable when a file named `portable` is there
//!   (ZER0's portable mode). `SIFT_SETTINGS` overrides it (the golden test points it at nothing).
//! - Development overrides for one process: `SIFT_ENGINE_DIR`, `SIFT_MODELS_DIR`.

use std::path::PathBuf;
use std::sync::OnceLock;

use anyhow::{Result, anyhow};

/// The app's identifier (tauri.conf.json): the name of its config folder.
pub const APP_ID: &str = "com.nairodorian.sift";

/// Bundled resource directory registered by the window at startup (Tauri's `resource_dir`).
static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Register the app's bundled resource folder so `prompts/`, `catalog/` and pdfium are always
/// found across Windows NSIS, Linux `.deb`/`.AppImage`, and macOS `.app`/`.dmg` bundles.
pub fn set_resource_dir(dir: PathBuf) {
    let _ = RESOURCE_DIR.set(dir);
}

/// The bundled resource folder if registered by the window.
pub fn resource_dir() -> Option<&'static PathBuf> {
    RESOURCE_DIR.get()
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from))
}

/// Portable mode: a file named `portable` next to the executable.
pub fn portable_dir() -> Option<PathBuf> {
    exe_dir().filter(|d| d.join("portable").exists()).map(|d| d.join("Data"))
}

/// The folder of the settings file (and the window's session log).
pub fn config_dir() -> PathBuf {
    if let Some(d) = portable_dir() {
        return d;
    }
    #[cfg(windows)]
    {
        match std::env::var_os("APPDATA") {
            Some(a) => PathBuf::from(a).join(APP_ID),
            None => exe_dir().unwrap_or_default().join("Data"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h).join("Library").join("Application Support").join(APP_ID),
            None => exe_dir().unwrap_or_default().join("Data"),
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(x).join(APP_ID);
        }
        match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h).join(".config").join(APP_ID),
            None => exe_dir().unwrap_or_default().join("Data"),
        }
    }
}

pub fn settings_file() -> PathBuf {
    match std::env::var_os("SIFT_SETTINGS") {
        Some(p) => PathBuf::from(p),
        None => config_dir().join("settings.toml"),
    }
}

/// The saved `[folders]` (environment overrides first).
fn folder(
    env: &str,
    pick: impl Fn(&crate::config::Folders) -> String,
    what: &str,
    page: &str,
    cmd: &str,
) -> Result<PathBuf> {
    if let Some(p) = std::env::var_os(env).filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    let saved = crate::config::Config::load_saved().map(|c| pick(&c.folders)).unwrap_or_default();
    if saved.trim().is_empty() {
        return Err(anyhow!(
            "No {what} folder set. Choose one in the app (Setup or {page}), or run: sift {cmd} folder <path>"
        ));
    }
    Ok(PathBuf::from(saved.trim()))
}

/// The folder holding the llama.cpp builds (`<tag>-<backend>\`, `current.txt`, `previous.txt`).
pub fn engine_dir() -> Result<PathBuf> {
    folder("SIFT_ENGINE_DIR", |f| f.engine_dir.clone(), "engine", "Engine", "engine")
}

/// The folder holding the models (`surya-ocr-2.5-gguf\`, `surya_layout2\`, `gemma-4-E4B-it-qat-GGUF\`,
/// and optionally `gemma-4-E2B-it-qat-GGUF\`).
pub fn models_dir() -> Result<PathBuf> {
    folder("SIFT_MODELS_DIR", |f| f.models_dir.clone(), "models", "Models", "models")
}

/// One model's folder inside the models folder.
pub fn find_model_dir(folder: &str) -> Result<PathBuf> {
    Ok(models_dir()?.join(folder))
}

/// Candidate base directories for bundled assets (`prompts/`, `catalog/`).
fn bundle_bases() -> Vec<PathBuf> {
    let mut bases = Vec::new();
    if let Some(r) = resource_dir() {
        bases.push(r.clone());
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(d) = exe.parent()
    {
        bases.push(d.to_path_buf());
        if let Some(parent) = d.parent() {
            bases.push(parent.join("Resources"));
            bases.push(parent.join("lib").join("Sift"));
            bases.push(parent.join("lib").join("sift"));
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            bases.push(PathBuf::from("/usr/lib/Sift"));
            bases.push(PathBuf::from("/usr/lib/sift"));
        }
        for anc in d.ancestors().skip(1).take(5) {
            bases.push(anc.to_path_buf());
        }
    }
    bases
}

/// Shipped prompts (surya's prompts word for word, description prompts): `SIFT_PROMPTS_DIR`,
/// else `prompts/` in the app's resource folder, next to the executable, or in an ancestor folder
/// (development: the repository's `prompts/`). Never embeds a build-machine path in release builds.
pub fn prompts_dir() -> PathBuf {
    if let Ok(p) = std::env::var("SIFT_PROMPTS_DIR") {
        return PathBuf::from(p);
    }
    for base in bundle_bases() {
        let p = base.join("prompts");
        if p.join("surya-2.5").is_dir() {
            return p;
        }
    }
    #[cfg(debug_assertions)]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../prompts")
    }
    #[cfg(not(debug_assertions))]
    {
        exe_dir().unwrap_or_default().join("prompts")
    }
}

/// The model catalog (`catalog/*.toml`: pinned files of surya, its layout model and Gemma).
/// Never embeds a build-machine path in release builds.
pub fn catalog_dir() -> PathBuf {
    if let Ok(p) = std::env::var("SIFT_CATALOG_DIR") {
        return PathBuf::from(p);
    }
    for base in bundle_bases() {
        let p = base.join("catalog");
        if p.join("surya-2.5.toml").is_file() {
            return p;
        }
    }
    #[cfg(debug_assertions)]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../catalog")
    }
    #[cfg(not(debug_assertions))]
    {
        exe_dir().unwrap_or_default().join("catalog")
    }
}

/// Read a text file as Python's `read_text` does (universal newlines: CRLF and CR -> LF).
pub fn read_text(p: &std::path::Path) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(p)?.replace("\r\n", "\n").replace('\r', "\n"))
}
