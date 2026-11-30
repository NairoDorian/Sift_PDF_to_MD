//! Sift's window (MASTER_PLAN section 9): Tauri 3 + SolidJS 2, the ZER0 way.
//!
//! - With a subcommand (`sift-app convert ...`, `sift-app engine update`), the binary runs
//!   headless: the very same command line as `sift`, no window.
//! - Without one it opens the window. Commands never block the webview (ZER0's rule): long work
//!   runs on its own thread and reports through events (`ipc.rs`; `sift-event` is docs/events.md).
//! - The commands and events are typed: tauri-specta writes them into `app/src/lib/bindings.ts`
//!   (a debug start-up rewrites it when it changed; the `bindings_are_current` test checks it).
//! - Settings: the one `settings.toml` shared with the command line (`sift_core::paths`); the
//!   engine and the models live only in the folders the user picks here.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ipc;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use ipc::*;
use sift_core::config::Config;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;

static BUSY: AtomicBool = AtomicBool::new(false);
static APP_UPDATE_BUSY: AtomicBool = AtomicBool::new(false);
static CANCEL: LazyLock<Mutex<Option<Arc<AtomicBool>>>> = LazyLock::new(|| Mutex::new(None));
static DOWNLOADING_MODELS: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

fn err(e: anyhow::Error) -> String {
    format!("{e:#}")
}

struct BusyGuard;
impl Drop for BusyGuard {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

struct AppUpdateBusyGuard;
impl Drop for AppUpdateBusyGuard {
    fn drop(&mut self) {
        APP_UPDATE_BUSY.store(false, Ordering::SeqCst);
    }
}

struct CancelGuard;
impl Drop for CancelGuard {
    fn drop(&mut self) {
        *CANCEL.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

struct ModelDownloadGuard(Vec<String>);
impl Drop for ModelDownloadGuard {
    fn drop(&mut self) {
        let mut set = DOWNLOADING_MODELS.lock().unwrap_or_else(|p| p.into_inner());
        for id in &self.0 {
            set.remove(id);
        }
    }
}

fn any_model_downloading() -> bool {
    !DOWNLOADING_MODELS.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
}

/// Run `job` on its own thread unless another long job (conversion, engine install) or model
/// download is already running. A drop guard guarantees `BUSY` clears even on panic.
fn exclusive(job: impl FnOnce() + Send + 'static) -> Result<(), String> {
    if any_model_downloading() {
        return Err("Wait for model downloads to finish first.".into());
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Busy: wait for the current job to finish.".into());
    }
    if any_model_downloading() {
        BUSY.store(false, Ordering::SeqCst);
        return Err("Wait for model downloads to finish first.".into());
    }
    std::thread::spawn(move || {
        let _busy = BusyGuard;
        job();
    });
    Ok(())
}

/// Validate a 1-based page selection such as `1-5, 137`, `249-`, or `-10`.
fn validate_pages_spec(spec: &str) -> Result<(), String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    for raw in trimmed.split(',') {
        let part = raw.trim();
        if part.is_empty() {
            return Err(format!("Invalid page range {spec:?}: remove extra commas."));
        }
        let ok = match part.split_once('-') {
            Some((a, b)) => {
                let a = a.trim();
                let b = b.trim();
                let a_ok = a.is_empty() || a.parse::<usize>().is_ok_and(|n| n >= 1);
                let b_ok = b.is_empty() || b.parse::<usize>().is_ok_and(|n| n >= 1);
                let order_ok = match (a.parse::<usize>().ok(), b.parse::<usize>().ok()) {
                    (Some(lo), Some(hi)) => lo <= hi,
                    _ => true,
                };
                (!a.is_empty() || !b.is_empty()) && a_ok && b_ok && order_ok
            }
            None => part.parse::<usize>().is_ok_and(|n| n >= 1),
        };
        if !ok {
            return Err(format!("Invalid page range {part:?}: use numbers like 1-5, 12."));
        }
    }
    Ok(())
}

// ---- conversion ------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
fn start_convert(app: AppHandle, req: ConvertRequest) -> Result<(), String> {
    let pages = req.pages.as_deref().unwrap_or("").trim().to_string();
    validate_pages_spec(&pages)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    exclusive(move || {
        *CANCEL.lock().unwrap_or_else(|p| p.into_inner()) = Some(c2.clone());
        let _cancel_guard = CancelGuard;
        let r = (|| -> anyhow::Result<i32> {
            let mut cfg = Config::load(None)?;
            // set, never merged: an option switched off (or blank pages) on the page applies as-is
            cfg.convert.pages = pages;
            cfg.convert.mode = req.mode;
            cfg.convert.tables = req.tables;
            cfg.convert.keep_headers = req.keep_headers;
            cfg.convert.describer = req.describer.clone();
            if let Some(dpi) = req.image_dpi.filter(|d| (72..=1200).contains(d)) {
                cfg.convert.image_dpi = dpi;
            }
            cfg.llm.enabled = req.llm;
            if let Some(v) = req.llm_reasoning {
                cfg.llm.reasoning = v;
            }
            if let Some(v) = req.llm_headings {
                cfg.llm.headings = v;
            }
            if let Some(v) = req.llm_table_merge {
                cfg.llm.table_merge = v;
            }
            if let Some(r) = req.gemma_reasoning.as_deref() {
                cfg.gemma.reasoning = if r.eq_ignore_ascii_case("on") { "on".into() } else { "off".into() };
            }
            if let Some(v) = req.figure_ocr {
                cfg.describe.figure_ocr = v;
            }
            let events = Arc::new(sift_core::events::Events::new(false));
            let a2 = app.clone();
            events.sinks.lock().unwrap().push(Box::new(move |v| {
                let _ = ConvertEvent(v.clone()).emit(&a2);
            }));
            let store = Arc::new(sift_core::answers::AnswerStore::new(None, vec![], false));
            let opts = sift_core::batch::BatchOptions {
                output: req.output.filter(|o| !o.trim().is_empty()).map(Into::into),
                recursive: req.recursive,
                force: req.force,
                pipeline: sift_core::pipeline::Options {
                    use_surya: true,
                    describer: req.describer.clone(),
                    layout_replay: None,
                    profile: false,
                    mask_text_layer: false,
                },
                cancel: Some(c2.clone()),
            };
            Ok(sift_core::batch::run(cfg, Path::new(&req.input), opts, events, store)?.0)
        })();
        let cancelled = c2.load(Ordering::Relaxed);
        let done = match r {
            Ok(code) => ConvertDone { ok: code == 0 && !cancelled, cancelled, error: None },
            Err(e) => ConvertDone { ok: false, cancelled, error: Some(format!("{e:#}")) },
        };
        let _ = done.emit(&app);
    })
}

/// Cancel: queued work stops first, then the model servers; no model starts afterwards.
#[tauri::command]
#[specta::specta]
fn cancel_convert() -> bool {
    match CANCEL.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        Some(c) => {
            c.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

// ---- settings and folders ------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
async fn settings_get() -> Result<Config, String> {
    Config::load_saved().map_err(err)
}

#[tauri::command]
#[specta::specta]
async fn settings_save(mut settings: Config) -> Result<(), String> {
    settings.gemma.model = sift_core::brain::normalize_model(&settings.gemma.model).into();
    settings.save().map_err(err)
}

/// A folder picker (the dialog plugin, called from Rust: the page needs no plugin permission).
#[tauri::command]
#[specta::specta]
async fn pick_folder(app: AppHandle, title: String) -> Option<String> {
    app.dialog()
        .file()
        .set_title(title)
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// A one-PDF picker for the Convert page.
#[tauri::command]
#[specta::specta]
async fn pick_pdf(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose a PDF")
        .add_filter("PDF", &["pdf"])
        .blocking_pick_file()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

/// What the Convert page shows about its input: a PDF (pages, size) or a folder (how many PDFs,
/// at its top level and with its subfolders: the same list a conversion walks, `batch::find_pdfs`).
#[tauri::command]
#[specta::specta]
async fn input_info(path: String) -> Result<InputInfo, String> {
    let p = PathBuf::from(path.trim());
    tauri::async_runtime::spawn_blocking(move || {
        let meta = std::fs::metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
        let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let path = p.display().to_string();
        if meta.is_dir() {
            let pdfs = sift_core::batch::find_pdfs(&p, false).len();
            let pdfs_all = sift_core::batch::find_pdfs(&p, true).len();
            return Ok(InputInfo::Folder { name, dir, path, pdfs, pdfs_all });
        }
        if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            return Err(format!("{name} is not a PDF"));
        }
        // the page count is a nicety: a PDF pdfium cannot open still goes to the converter,
        // which reports the reason
        let pages = sift_core::pdf::pdfium::Document::open(&p, false).ok().map(|d| d.page_count);
        Ok(InputInfo::Pdf { name, dir, path, size: meta.len(), pages })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Extract relative `images/<file>` targets referenced in a Markdown preview slice.
fn referenced_preview_images(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(idx) = rest.find("](") {
        rest = &rest[idx + 2..];
        let Some(end) = rest.find(')') else { break };
        let raw = rest[..end].trim();
        rest = &rest[end + 1..];
        if !raw.starts_with("images/") || raw.contains("..") || raw.contains('\\') || raw.contains(':') {
            continue;
        }
        let lower = raw.to_ascii_lowercase();
        if !(lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".webp"))
        {
            continue;
        }
        if seen.insert(raw.to_string()) {
            out.push(raw.to_string());
            if out.len() >= 10 {
                break;
            }
        }
    }
    out
}

/// The first lines of a converted Markdown file plus its referenced `images/*` as `data:` URIs,
/// for the result card's Raw / Rendered preview switcher. Strictly scoped to `<md_dir>/images/`.
#[tauri::command]
#[specta::specta]
async fn md_preview(path: String, max_bytes: Option<usize>) -> Result<MdPreview, String> {
    let p = PathBuf::from(&path);
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) {
        return Err("not a Markdown file".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine as _;
        use std::io::Read;
        let limit = max_bytes.unwrap_or(24_000).min(96_000) as u64;
        let mut bytes = Vec::new();
        std::fs::File::open(&p)
            .and_then(|f| f.take(limit).read_to_end(&mut bytes))
            .map_err(|e| format!("{}: {e}", p.display()))?;
        // a cut inside a multi-byte character leaves a replacement character at the end: drop it
        let text = String::from_utf8_lossy(&bytes).trim_end_matches('\u{FFFD}').to_string();

        let mut images = Vec::new();
        if let Some(parent) = p.parent()
            && let Ok(images_root) = std::fs::canonicalize(parent.join("images"))
        {
            const MAX_IMAGE_BYTES: u64 = 2_500_000;
            const MAX_TOTAL_BYTES: usize = 12_000_000;
            let mut total_bytes = 0usize;
            for rel in referenced_preview_images(&text) {
                let candidate = parent.join(&rel);
                let Ok(canon) = std::fs::canonicalize(&candidate) else { continue };
                if !canon.starts_with(&images_root) {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&canon) else { continue };
                if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_IMAGE_BYTES {
                    continue;
                }
                if total_bytes.saturating_add(meta.len() as usize) > MAX_TOTAL_BYTES {
                    break;
                }
                let Ok(raw) = std::fs::read(&canon) else { continue };
                total_bytes += raw.len();
                let mime = match canon.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
                    Some("jpg" | "jpeg") => "image/jpeg",
                    Some("webp") => "image/webp",
                    _ => "image/png",
                };
                let b64 = base64::engine::general_purpose::STANDARD.encode(&raw);
                images.push(PreviewImage { path: rel, data_url: format!("data:{mime};base64,{b64}") });
            }
        }
        Ok(MdPreview { text, images })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Set the engine or models folder. `move_files`: move what the current folder holds into the
/// new one (same drive: a rename); otherwise the new folder is used as it is. The old folder is
/// never deleted here.
#[tauri::command]
#[specta::specta]
async fn set_folder(kind: FolderKind, path: String, move_files: bool) -> Result<FolderMove, String> {
    if BUSY.load(Ordering::SeqCst) {
        return Err("Wait for the current job to finish before changing folders.".into());
    }
    if kind == FolderKind::Models && any_model_downloading() {
        return Err("Wait for model downloads to finish before changing the models folder.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let new = PathBuf::from(path.trim());
        std::fs::create_dir_all(&new).map_err(|e| format!("cannot use {}: {e}", new.display()))?;
        let probe = new.join(".sift-write-test");
        std::fs::write(&probe, b"").map_err(|e| format!("{} is not writable: {e}", new.display()))?;
        let _ = std::fs::remove_file(&probe);
        let mut cfg = Config::load_saved().map_err(err)?;
        let old = match kind {
            FolderKind::Engine => cfg.folders.engine_dir.clone(),
            FolderKind::Models => cfg.folders.models_dir.clone(),
        };
        let mut moved = Vec::new();
        if move_files && !old.trim().is_empty() && Path::new(&old) != new.as_path() {
            for e in std::fs::read_dir(&old).map_err(|e| e.to_string())?.flatten() {
                let to = new.join(e.file_name());
                if to.exists() {
                    continue;
                }
                std::fs::rename(e.path(), &to).map_err(|x| {
                    format!(
                        "cannot move {} to {} ({x}); move the files yourself, then choose 'Use as-is'",
                        e.path().display(),
                        to.display()
                    )
                })?;
                moved.push(e.file_name().to_string_lossy().to_string());
            }
        }
        let s = new.display().to_string();
        match kind {
            FolderKind::Engine => cfg.folders.engine_dir = s,
            FolderKind::Models => cfg.folders.models_dir = s,
        }
        cfg.save().map_err(err)?;
        Ok(FolderMove { moved, old })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The model servers' command lines as Sift would start them now (Engine page, read-only).
#[tauri::command]
#[specta::specta]
async fn server_commands() -> Result<Vec<ServerCommand>, String> {
    let cfg = Config::load(None).map_err(err)?;
    let lines = sift_core::pipeline::server_command_lines(&cfg).map_err(err)?;
    Ok(lines.into_iter().map(|(model, args)| ServerCommand { model, args }).collect())
}

/// The end of a model server's newest log in a run's output folder (`<output>\.sift\logs`): the
/// Engine page shows it while a server runs, and the last run's afterwards.
#[tauri::command]
#[specta::specta]
async fn server_log(model: String, output: String) -> Result<ServerLog, String> {
    use std::io::{Read, Seek, SeekFrom};
    if model != "surya" && model != "gemma" {
        return Err(format!("no model server named {model}"));
    }
    let dir = Path::new(&output).join(".sift").join("logs");
    let newest = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with(&format!("{model}-")) && n.ends_with(".log")
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(entry) = newest else { return Ok(ServerLog { file: None, lines: vec![] }) };
    let mut f = std::fs::File::open(entry.path()).map_err(|e| e.to_string())?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    // the last 48 KB is plenty for the lines shown, whatever the log's size
    f.seek(SeekFrom::Start(len.saturating_sub(48_000))).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    if len > 48_000 && !lines.is_empty() {
        lines.remove(0); // a partial first line
    }
    let tail = lines.iter().rev().take(80).rev().map(|l| l.to_string()).collect();
    Ok(ServerLog { file: Some(entry.path().display().to_string()), lines: tail })
}

/// Open a folder in the file manager, or a file with its default app: only what Sift writes
/// (the converted `.md`, `.txt` reports, and `.log` server logs). On Windows, Explorer *runs*
/// executables handed to it, so nothing else goes through here.
#[tauri::command]
#[specta::specta]
async fn open_path(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err(format!("{path} does not exist"));
    }
    let ours = p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("log")
    });
    if !p.is_dir() && !ours {
        return Err(format!("{path}: only folders, Markdown, reports, and logs can be opened from here"));
    }
    #[cfg(windows)]
    let res = std::process::Command::new("explorer").arg(&path).spawn();
    #[cfg(target_os = "macos")]
    let res = std::process::Command::new("open").arg(&path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let res = std::process::Command::new("xdg-open").arg(&path).spawn();
    res.map(|_| ()).map_err(|e| e.to_string())
}

/// Show a file selected in its folder.
#[tauri::command]
#[specta::specta]
async fn reveal_path(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err(format!("{path} does not exist"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if path.contains(['"', '\r', '\n']) {
            return Err("invalid characters in path".into());
        }
        // explorer parses `/select,"<path>"` itself: the argument goes as written, not re-quoted
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{path}\""))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").args(["-R", &path]).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
        std::process::Command::new("xdg-open").arg(target).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/// The About page's links (the repository, the licenses), in the default browser.
#[tauri::command]
#[specta::specta]
async fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("only valid https links can be opened".into());
    }
    #[cfg(windows)]
    let res = std::process::Command::new("explorer").arg(&url).spawn();
    #[cfg(target_os = "macos")]
    let res = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let res = std::process::Command::new("xdg-open").arg(&url).spawn();
    res.map(|_| ()).map_err(|e| e.to_string())
}

/// What the window needs to know at a glance (onboarding, footer, menu dot).
#[tauri::command]
#[specta::specta]
async fn overview() -> Overview {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = Config::load_saved().unwrap_or_default();
        Overview {
            version: sift_core::build_info::VERSION.to_string(),
            short_commit: sift_core::build_info::short_commit().to_string(),
            lane: sift_core::build_info::LANE.to_string(),
            settings_file: sift_core::paths::settings_file().display().to_string(),
            portable: sift_core::paths::portable_dir().is_some(),
            engine_dir: cfg.folders.engine_dir,
            models_dir: cfg.folders.models_dir,
            engine_active: sift_core::engine::status().active,
            models: sift_core::models::all().unwrap_or_default().iter().map(|m| m.status()).collect(),
            check_at_startup: cfg.engine.check_at_startup,
            app_check_at_startup: cfg.updates.check_at_startup,
            app_download_in_background: cfg.updates.download_in_background,
        }
    })
    .await
    .unwrap_or_else(|_| Overview {
        version: sift_core::build_info::VERSION.to_string(),
        short_commit: sift_core::build_info::short_commit().to_string(),
        lane: sift_core::build_info::LANE.to_string(),
        settings_file: String::new(),
        portable: false,
        engine_dir: String::new(),
        models_dir: String::new(),
        engine_active: None,
        models: vec![],
        check_at_startup: false,
        app_check_at_startup: false,
        app_download_in_background: false,
    })
}

// ---- the engine (ZER0's llama.cpp page) ----------------------------------------------------

#[tauri::command]
#[specta::specta]
async fn engine_status() -> EngineStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let s = sift_core::engine::status();
        let cfg = Config::load_saved().unwrap_or_default();
        let cuda = if cfg.engine.backend.starts_with("cuda-") { cfg.engine.backend.as_str() } else { "cuda-13.5" };
        let drv = sift_core::engine::driver_cuda();
        EngineStatus {
            active: s.active,
            previous: s.previous,
            version: s.version,
            dir: s.dir.map(|d| d.display().to_string()),
            detected: sift_core::engine::detect_backend_with_cuda(drv),
            driver_cuda: drv.map(|(a, b)| format!("{a}.{b}")),
            toolkit: sift_core::engine::system_cudart_dir(cuda).map(|p| p.display().to_string()),
            builds: sift_core::engine::list().unwrap_or_default(),
            backend: cfg.engine.backend,
            include_cudart: cfg.engine.include_cudart,
            check_at_startup: cfg.engine.check_at_startup,
            platform: sift_core::engine::platform_name().to_string(),
        }
    })
    .await
    .unwrap_or_else(|_| EngineStatus {
        active: None,
        previous: None,
        version: None,
        dir: None,
        backend: Config::default().engine.backend,
        detected: "cpu".into(),
        driver_cuda: None,
        toolkit: None,
        include_cudart: "auto".into(),
        check_at_startup: false,
        builds: vec![],
        platform: sift_core::engine::platform_name().to_string(),
    })
}

/// Read the release list (no download) and tell the window whether a newer build exists.
#[tauri::command]
#[specta::specta]
async fn engine_check(app: AppHandle) -> Result<sift_core::engine::Check, String> {
    let backend = Config::load_saved().map_err(err)?.engine.backend;
    let c = tauri::async_runtime::spawn_blocking(move || sift_core::engine::check(&backend))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)?;
    let _ = EngineChecked(c.clone()).emit(&app);
    Ok(c)
}

/// Install or update: download, verify, switch (`tag`: a given build instead of the newest).
#[tauri::command]
#[specta::specta]
fn engine_install(app: AppHandle, tag: Option<String>) -> Result<(), String> {
    let cfg = Config::load_saved().map_err(err)?;
    sift_core::paths::engine_dir().map_err(err)?;
    exclusive(move || {
        let a = app.clone();
        let log = move |s: &str| {
            let _ = EngineLog { message: s.to_string() }.emit(&a);
        };
        let a2 = app.clone();
        let progress = move |done: u64, total: u64| {
            let _ = EngineProgress { done, total }.emit(&a2);
        };
        let backend = sift_core::engine::wanted_backend(&cfg.engine.backend);
        let r = sift_core::engine::install(
            tag.as_deref(),
            Some(&backend),
            cfg.engine.include_cudart == "always",
            &log,
            &progress,
        );
        let done = match r {
            Ok(p) => EngineDone { ok: true, build: Some(p.display().to_string()), message: None, error: None },
            Err(e) => EngineDone { ok: false, build: None, message: None, error: Some(format!("{e:#}")) },
        };
        let _ = done.emit(&app);
    })
}

/// Use / Roll back / Delete / Remove the bundled CUDA runtime of an installed build.
#[tauri::command]
#[specta::specta]
fn engine_action(app: AppHandle, action: EngineAction, build: Option<String>) -> Result<(), String> {
    exclusive(move || {
        let a = app.clone();
        let log = move |s: &str| {
            let _ = EngineLog { message: s.to_string() }.emit(&a);
        };
        let b = build.unwrap_or_default();
        let r: anyhow::Result<String> = match action {
            EngineAction::Use => sift_core::engine::use_build(&b, &log).map(|_| format!("{b} is active")),
            EngineAction::Rollback => sift_core::engine::rollback(&log).map(|p| format!("{} is active", p.display())),
            EngineAction::Remove => sift_core::engine::remove(&b).map(|_| format!("deleted {b}")),
            EngineAction::RemoveRuntime => {
                sift_core::engine::remove_cuda_runtime(&b).map(|mb| format!("freed {mb} MB from {b}"))
            }
        };
        let done = match r {
            Ok(m) => EngineDone { ok: true, build: None, message: Some(m), error: None },
            Err(e) => EngineDone { ok: false, build: None, message: None, error: Some(format!("{e:#}")) },
        };
        let _ = done.emit(&app);
    })
}

// ---- the models ------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
fn model_download(app: AppHandle, id: String) -> Result<(), String> {
    if BUSY.load(Ordering::SeqCst) {
        return Err("Wait for the current conversion or engine task to finish first.".into());
    }
    sift_core::paths::models_dir().map_err(err)?;
    let entries: Vec<sift_core::models::Entry> = if id == "all" {
        let cfg = Config::load_saved().map_err(err)?;
        sift_core::models::required(&cfg).map_err(err)?.into_iter().filter(|e| !e.missing().is_empty()).collect()
    } else {
        vec![sift_core::models::get(&id).map_err(err)?]
    };
    if entries.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
    {
        let mut active = DOWNLOADING_MODELS.lock().unwrap_or_else(|p| p.into_inner());
        if ids.iter().any(|x| active.contains(x)) {
            return Err("That model is already downloading.".into());
        }
        for x in &ids {
            active.insert(x.clone());
        }
    }
    std::thread::spawn(move || {
        let _guard = ModelDownloadGuard(ids);
        for e in entries {
            let a = app.clone();
            let last = Mutex::new(u64::MAX);
            let r = sift_core::models::download(&e, None, &|file, phase, done, total| {
                let step = done / 2_000_000;
                let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
                if *l != step || done == total {
                    *l = step;
                    let p = ModelProgress {
                        id: e.id.clone(),
                        file: file.to_string(),
                        phase: phase.to_string(),
                        done,
                        total,
                    };
                    let _ = p.emit(&a);
                }
            });
            DOWNLOADING_MODELS.lock().unwrap_or_else(|p| p.into_inner()).remove(&e.id);
            let _ = ModelDone { id: e.id.clone(), ok: r.is_ok(), error: r.err().map(|x| format!("{x:#}")) }.emit(&app);
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
async fn model_verify(id: String) -> Result<Vec<ModelFile>, String> {
    let e = sift_core::models::get(&id).map_err(err)?;
    let r = tauri::async_runtime::spawn_blocking(move || sift_core::models::verify(&e, &|_, _, _, _| {}))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)?;
    Ok(r.into_iter().map(|(file, ok)| ModelFile { file, ok }).collect())
}

#[tauri::command]
#[specta::specta]
async fn model_delete(id: String) -> Result<(), String> {
    if BUSY.load(Ordering::SeqCst) {
        return Err("Wait for the current job to finish before deleting models.".into());
    }
    if DOWNLOADING_MODELS.lock().unwrap_or_else(|p| p.into_inner()).contains(&id) {
        return Err("Wait for the model download to finish first.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        sift_core::models::delete(&sift_core::models::get(&id).map_err(err)?).map_err(err)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
async fn models_check() -> Result<Vec<ModelRevision>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        sift_core::models::all().map(|all| {
            all.iter()
                .map(|e| ModelRevision {
                    id: e.id.clone(),
                    pinned: e.revision.clone(),
                    upstream: sift_core::models::upstream_revision(e).ok(),
                })
                .collect::<Vec<_>>()
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)
}

// ---- about -----------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
async fn about_info() -> AboutInfo {
    tauri::async_runtime::spawn_blocking(|| {
        let mut gpus = Vec::new();
        let mut cmd = std::process::Command::new("nvidia-smi");
        cmd.args(["--query-gpu=name,memory.total,memory.used,driver_version", "--format=csv,noheader,nounits"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        if let Ok(o) = cmd.output() {
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                let f: Vec<&str> = l.split(',').map(str::trim).collect();
                if f.len() >= 4 {
                    gpus.push(Gpu {
                        name: f[0].to_string(),
                        total_mib: f[1].parse().unwrap_or(0),
                        used_mib: f[2].parse().unwrap_or(0),
                        driver: f[3].to_string(),
                    });
                }
            }
        }
        let inst = sift_core::updater::install_status();
        AboutInfo {
            version: sift_core::build_info::VERSION.to_string(),
            short_commit: sift_core::build_info::short_commit().to_string(),
            commit: sift_core::build_info::COMMIT.to_string(),
            lane: sift_core::build_info::LANE.to_string(),
            target: sift_core::build_info::TARGET.to_string(),
            install_mode: inst.install_mode,
            release_key_id: sift_core::updater::release_key_id(),
            settings: sift_core::paths::settings_file().display().to_string(),
            exe_dir: std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.display().to_string()))
                .unwrap_or_default(),
            gpus,
            driver_cuda: sift_core::engine::driver_cuda().map(|(a, b)| format!("{a}.{b}")),
            cpu_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        }
    })
    .await
    .unwrap_or_else(|_| AboutInfo {
        version: sift_core::build_info::VERSION.to_string(),
        short_commit: sift_core::build_info::short_commit().to_string(),
        commit: sift_core::build_info::COMMIT.to_string(),
        lane: sift_core::build_info::LANE.to_string(),
        target: sift_core::build_info::TARGET.to_string(),
        install_mode: "system".into(),
        release_key_id: sift_core::updater::release_key_id(),
        settings: String::new(),
        exe_dir: String::new(),
        gpus: vec![],
        driver_cuda: None,
        cpu_threads: 1,
    })
}

// ---- app self-updates & system health diagnostics ------------------------------------------

#[tauri::command]
#[specta::specta]
async fn app_update_status() -> sift_core::updater::InstallStatus {
    tauri::async_runtime::spawn_blocking(sift_core::updater::install_status)
        .await
        .unwrap_or_else(|_| sift_core::updater::install_status())
}

#[tauri::command]
#[specta::specta]
async fn app_update_check(app: AppHandle) -> Result<sift_core::updater::UpdateCheck, String> {
    let lane = Config::load_saved().map_err(err)?.updates.lane;
    let c = tauri::async_runtime::spawn_blocking(move || sift_core::updater::check(&lane))
        .await
        .map_err(|e| e.to_string())?
        .map_err(err)?;
    let _ = AppUpdateChecked(c.clone()).emit(&app);
    Ok(c)
}

#[tauri::command]
#[specta::specta]
fn app_update_download(app: AppHandle) -> Result<(), String> {
    let status = sift_core::updater::install_status();
    if !status.can_self_update {
        return Err(status.reason.unwrap_or_else(|| "Self-update is not available for this build.".into()));
    }
    if APP_UPDATE_BUSY.swap(true, Ordering::SeqCst) {
        return Err("An app update download is already in progress.".into());
    }
    let lane = Config::load_saved().map(|c| c.updates.lane).unwrap_or_else(|_| "auto".into());
    std::thread::spawn(move || {
        let _guard = AppUpdateBusyGuard;
        let res: anyhow::Result<String> = (|| {
            let check = sift_core::updater::check(&lane)?;
            let _ = AppUpdateChecked(check.clone()).emit(&app);
            if !check.update_available && !sift_core::updater::is_sandbox() {
                return Ok(check.current_version);
            }
            let a = app.clone();
            sift_core::updater::stage(&check, &|phase, done, total| {
                let _ = AppUpdateProgress { phase: phase.to_string(), done, total }.emit(&a);
            })?;
            Ok(check.latest_version)
        })();
        let done = match res {
            Ok(v) => AppUpdateDone { ok: true, version: Some(v), error: None },
            Err(e) => AppUpdateDone { ok: false, version: None, error: Some(format!("{e:#}")) },
        };
        let _ = done.emit(&app);
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
async fn app_update_install(app: AppHandle, session: Option<sift_core::updater::RestartSession>) -> Result<(), String> {
    if BUSY.load(Ordering::SeqCst) || any_model_downloading() {
        return Err(
            "Wait for the active conversion, engine task, or model download to finish before restarting Sift.".into()
        );
    }
    if APP_UPDATE_BUSY.load(Ordering::SeqCst) {
        return Err("Wait for the update download to finish first.".into());
    }
    let cfg = Config::load_saved().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let status = sift_core::updater::install_status();
        if !status.can_self_update {
            anyhow::bail!("{}", status.reason.unwrap_or_else(|| "Self-update is not available for this build.".into()));
        }
        let updates_dir = sift_core::updater::updates_dir();
        let (version, staged_dir) = sift_core::updater::find_staged(&updates_dir)
            .ok_or_else(|| anyhow::anyhow!("No staged update is ready to install. Download the update first."))?;
        if cfg.updates.reopen_after_restart
            && let Some(sess) = session
        {
            let _ = sift_core::updater::save_restart_session(&updates_dir, &sess);
        }
        let install_dir = sift_core::updater::active_install_dir();
        let helper = sift_core::updater::helper_copy(&install_dir, &updates_dir)?;
        let pid = std::process::id();
        let plan = sift_core::updater::ApplyPlan {
            action: sift_core::updater::ApplyAction::Swap,
            install_dir,
            updates_dir,
            staged_dir: Some(staged_dir),
            wait_pid: Some(pid),
            wait_started: sift_core::updater::process_started(pid),
            version,
            previous_version: Some(status.version),
            relaunch: true,
            watch_seconds: sift_core::updater::START_WATCH.as_secs(),
        };
        let args = sift_core::updater::helper_args(&plan);
        sift_core::updater::spawn_detached(&helper, &args)?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;

    // Let the IPC response reach the frontend before exiting cleanly so the helper can swap.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
async fn app_update_rollback(
    app: AppHandle,
    session: Option<sift_core::updater::RestartSession>,
) -> Result<(), String> {
    if BUSY.load(Ordering::SeqCst) || any_model_downloading() || APP_UPDATE_BUSY.load(Ordering::SeqCst) {
        return Err("Wait for active tasks to finish before rolling back Sift.".into());
    }
    let cfg = Config::load_saved().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        let status = sift_core::updater::install_status();
        if !status.can_self_update {
            anyhow::bail!("{}", status.reason.unwrap_or_else(|| "Rollback is not available for this build.".into()));
        }
        let prev = status
            .previous_version
            .ok_or_else(|| anyhow::anyhow!("No previous version is available to roll back to."))?;
        let updates_dir = sift_core::updater::updates_dir();
        if cfg.updates.reopen_after_restart
            && let Some(sess) = session
        {
            let _ = sift_core::updater::save_restart_session(&updates_dir, &sess);
        }
        let install_dir = sift_core::updater::active_install_dir();
        let helper = sift_core::updater::helper_copy(&install_dir, &updates_dir)?;
        let pid = std::process::id();
        let plan = sift_core::updater::ApplyPlan {
            action: sift_core::updater::ApplyAction::Rollback,
            install_dir,
            updates_dir,
            staged_dir: None,
            wait_pid: Some(pid),
            wait_started: sift_core::updater::process_started(pid),
            version: prev,
            previous_version: Some(status.version),
            relaunch: true,
            watch_seconds: 0,
        };
        let args = sift_core::updater::helper_args(&plan);
        sift_core::updater::spawn_detached(&helper, &args)?;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(err)?;

    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        app.exit(0);
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
async fn take_update_outcome() -> Option<sift_core::updater::UpdateOutcome> {
    tauri::async_runtime::spawn_blocking(|| sift_core::updater::take_outcome(&sift_core::updater::updates_dir()))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
#[specta::specta]
async fn take_restart_session() -> Option<sift_core::updater::RestartSession> {
    tauri::async_runtime::spawn_blocking(
        || sift_core::updater::take_restart_session(&sift_core::updater::updates_dir()),
    )
    .await
    .ok()
    .flatten()
}

#[tauri::command]
#[specta::specta]
async fn doctor_check(online: bool) -> Result<sift_core::doctor::DoctorReport, String> {
    tauri::async_runtime::spawn_blocking(move || sift_core::doctor::report(online)).await.map_err(|e| e.to_string())
}

/// The footer's meters (ZER0's `system_monitor.rs`): one thread for the app's lifetime, a sample
/// a second while the window shows, one event each; while it is hidden or minimized only a 3 s
/// wake to look again (and keep the CPU baseline fresh): no query, no event.
fn start_meters(app: AppHandle) {
    let run = move || {
        let mut sampler = sift_core::meters::Sampler::new();
        loop {
            let shown = app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
            if shown {
                let _ = MetersUpdate(sampler.sample()).emit(&app);
                std::thread::sleep(std::time::Duration::from_secs(1));
            } else {
                sampler.refresh_cpu();
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("meters".into()).spawn(run) {
        eprintln!("meters: {e}");
    }
}

// ---- the typed bindings ------------------------------------------------------------------

/// The page code's view of the commands and events (`app/src/lib/bindings.ts`).
#[cfg(any(debug_assertions, test))]
const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bindings.ts");

/// Every command and event the window uses, for the invoke handler and the bindings alike.
fn ipc_builder() -> tauri_specta::Builder<tauri::DynRuntime> {
    tauri_specta::Builder::<tauri::DynRuntime>::new()
        // byte counts (a model is 5 GB) and counters: far below 2^53, exact as numbers
        .dangerously_cast_bigints_to_number()
        // `mockCommands`, typed against the commands: the browser preview (lib/mock.ts)
        .mocks()
        .commands(tauri_specta::collect_commands![
            start_convert,
            cancel_convert,
            settings_get,
            settings_save,
            pick_folder,
            pick_pdf,
            input_info,
            md_preview,
            server_commands,
            server_log,
            set_folder,
            open_path,
            reveal_path,
            open_url,
            overview,
            engine_status,
            engine_check,
            engine_install,
            engine_action,
            model_download,
            model_verify,
            model_delete,
            models_check,
            about_info,
            app_update_status,
            app_update_check,
            app_update_download,
            app_update_install,
            app_update_rollback,
            take_update_outcome,
            take_restart_session,
            doctor_check,
        ])
        .events(tauri_specta::collect_events![
            ConvertEvent,
            ConvertDone,
            MetersUpdate,
            EngineLog,
            EngineProgress,
            EngineDone,
            EngineChecked,
            ModelProgress,
            ModelDone,
            AppUpdateChecked,
            AppUpdateProgress,
            AppUpdateDone,
        ])
}

/// The bindings as `builder` writes them.
#[cfg(any(debug_assertions, test))]
fn render_bindings(builder: &tauri_specta::Builder<tauri::DynRuntime>) -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!("sift-bindings-{}.ts", std::process::id()));
    builder.export(specta_typescript::Typescript::default(), &tmp).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&tmp);
    text
}

// A release build is a window program (no console of its own), so its command-line mode borrows
// the console it was started from; without this every line it prints is lost.
#[cfg(all(windows, not(debug_assertions)))]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
}

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.len() > 1 {
        // headless: the `sift` command line
        #[cfg(all(windows, not(debug_assertions)))]
        unsafe {
            const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
        match sift_cli::run_cli(args) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("error: {e:#}");
                std::process::exit(2);
            }
        }
    }
    sift_core::layout::init_threads();
    let ipc = ipc_builder();
    // development: the page code always sees the commands as they are (an unchanged file is not
    // rewritten, so Vite does not reload)
    #[cfg(debug_assertions)]
    match render_bindings(&ipc) {
        Ok(fresh) if std::fs::read_to_string(BINDINGS).ok().as_deref() != Some(fresh.as_str()) => {
            if let Err(e) = std::fs::write(BINDINGS, fresh) {
                eprintln!("bindings: {e}");
            }
        }
        Ok(_) => {}
        Err(e) => panic!("the typed bindings cannot be written: {e}"),
    }
    let handler = ipc.invoke_handler();
    tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(handler)
        .setup(move |app| {
            // Register Tauri's bundled resource directory so prompts, catalog and pdfium are
            // found across Windows NSIS, Linux .deb/.AppImage, and macOS .app/.dmg installs.
            if let Ok(dir) = app.path().resource_dir() {
                sift_core::paths::set_resource_dir(dir);
            }
            // Keep Windows Installed apps DisplayVersion in sync with the running per-user install.
            sift_core::updater::sync_installed_version();
            // before any event: a typed event finds its name through what is mounted here
            ipc.mount_events(app);
            start_meters(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Sift");
}

#[cfg(test)]
mod tests {
    /// `app/src/lib/bindings.ts` is what the commands and events generate. After changing one,
    /// start the window once in a debug build (`bun run tauri dev`), or run this test with
    /// `SIFT_WRITE_BINDINGS=1`.
    #[test]
    fn bindings_are_current() {
        let fresh = super::render_bindings(&super::ipc_builder()).expect("export");
        if std::env::var_os("SIFT_WRITE_BINDINGS").is_some() {
            std::fs::write(super::BINDINGS, &fresh).expect("write bindings.ts");
            return;
        }
        let committed = std::fs::read_to_string(super::BINDINGS).unwrap_or_default();
        assert!(
            committed == fresh,
            "app/src/lib/bindings.ts is out of date: start the window once in a debug build, or run \
             `SIFT_WRITE_BINDINGS=1 cargo test -p sift-app bindings_are_current`"
        );
    }

    #[test]
    fn pages_spec_validation() {
        for ok in ["", "   ", "1", "1-5", "1-5, 12, 20-", "-10", "3-3"] {
            assert!(super::validate_pages_spec(ok).is_ok(), "{ok:?}");
        }
        for bad in ["abc", "0", "0-5", "5-2", "1,,2", "-", "1-2-3", "1, "] {
            assert!(super::validate_pages_spec(bad).is_err(), "{bad:?}");
        }
    }
}
