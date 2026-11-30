//! The pinned models (MASTER_PLAN section 7): surya 2.5, surya's layout model, and Gemma 4
//! (E4B or E2B, always QAT Q4_K_XL — never Q2). Each is pinned in `catalog/<id>.toml`
//! (repository, revision, every file with its size and sha256) and lives in
//! `<models folder>\<folder>\`. Downloads come from the model's own Hugging Face repository at the
//! pinned revision, resume after an interruption and are checked against sha256; nothing is
//! downloaded before the user chose the models folder.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRef {
    /// path inside the repository (subfolders kept on disk, e.g. `order/order_ar.pt`)
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// a variant downloaded only on request (e.g. surya's BF16 weights)
    #[serde(default)]
    pub quant: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// what Sift uses it for
    pub role: String,
    #[serde(default)]
    pub maker: String,
    #[serde(default)]
    pub license: String,
    pub repo: String,
    pub revision: String,
    /// folder name inside the models folder
    pub folder: String,
    pub files: Vec<FileRef>,
    #[serde(default)]
    pub optional: Vec<FileRef>,
}

/// What `status` found on disk.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type), serde(rename = "ModelStatus"))]
pub struct Status {
    pub id: String,
    pub name: String,
    pub role: String,
    pub license: String,
    pub revision: String,
    pub folder: Option<String>,
    pub size: u64,
    /// files missing or of the wrong size
    pub missing: Vec<String>,
    pub installed: bool,
}

impl Entry {
    pub fn dir(&self) -> Result<PathBuf> {
        crate::paths::find_model_dir(&self.folder)
    }
    pub fn local(&self, file: &str) -> Result<PathBuf> {
        Ok(self.dir()?.join(file))
    }
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    /// The required files plus the optional ones asked for (`quant`).
    pub fn wanted(&self, quant: Option<&str>) -> Vec<&FileRef> {
        let mut v: Vec<&FileRef> = self.files.iter().collect();
        if let Some(q) = quant {
            v.extend(self.optional.iter().filter(|f| f.quant.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(q))));
        }
        v
    }
    /// Required files missing or of the wrong size (sizes are cheap; sha256: `verify`).
    pub fn missing(&self) -> Vec<String> {
        let Ok(dir) = self.dir() else { return self.files.iter().map(|f| f.file.clone()).collect() };
        self.files
            .iter()
            .filter(|f| std::fs::metadata(dir.join(&f.file)).map(|m| m.len() != f.size).unwrap_or(true))
            .map(|f| f.file.clone())
            .collect()
    }
    pub fn status(&self) -> Status {
        let missing = self.missing();
        Status {
            id: self.id.clone(),
            name: self.name.clone(),
            role: self.role.clone(),
            license: self.license.clone(),
            revision: self.revision.clone(),
            folder: self.dir().ok().map(|d| d.display().to_string()),
            size: self.size(),
            installed: missing.is_empty(),
            missing,
        }
    }
}

fn display_order(id: &str) -> (u8, &str) {
    let rank = match id {
        "surya-2.5" => 0,
        "surya-layout" => 1,
        "gemma-4-e4b-qat" => 2,
        "gemma-4-e2b-qat" => 3,
        _ => 4,
    };
    (rank, id)
}

pub fn all() -> Result<Vec<Entry>> {
    let dir = crate::paths::catalog_dir();
    let mut out = Vec::new();
    let mut entries: Vec<_> =
        std::fs::read_dir(&dir).with_context(|| format!("model catalog in {}", dir.display()))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("toml") {
            continue;
        }
        let s = std::fs::read_to_string(&p)?;
        out.push(toml::from_str::<Entry>(&s).with_context(|| format!("catalog entry {}", p.display()))?);
    }
    out.sort_by(|a, b| display_order(&a.id).cmp(&display_order(&b.id)));
    Ok(out)
}

pub fn get(id: &str) -> Result<Entry> {
    all()?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| anyhow!("no model '{id}' (have: surya-2.5, surya-layout, gemma-4-e4b-qat, gemma-4-e2b-qat)"))
}

/// The three models needed for the active `[gemma] model` choice: surya 2.5, surya's layout model,
/// and the selected Gemma 4 Q4 variant (E4B or E2B).
pub fn required_ids(cfg: &crate::config::Config) -> [&'static str; 3] {
    ["surya-2.5", "surya-layout", crate::brain::catalog_id(&cfg.gemma.model)]
}

/// Catalog entries for [`required_ids`], in display order.
pub fn required(cfg: &crate::config::Config) -> Result<Vec<Entry>> {
    let ids = required_ids(cfg);
    let all = all()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let e = all
            .iter()
            .find(|x| x.id == id)
            .cloned()
            .ok_or_else(|| anyhow!("required model '{id}' missing from catalog"))?;
        out.push(e);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------
// downloads: resumable, sha256-checked
// ---------------------------------------------------------------------------------------

fn http_download() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("sift-models")
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(None)
        .build()
        .expect("http client")
}

fn http_meta() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("sift-models")
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("http client")
}

/// `<dest>.part` without mangling extensionless filenames (e.g. `LICENSE` -> `LICENSE.part`).
fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(".part");
    PathBuf::from(s)
}

pub fn file_url(repo: &str, revision: &str, file: &str) -> String {
    format!("https://huggingface.co/{repo}/resolve/{revision}/{file}")
}

fn sha256_file(p: &Path, progress: &dyn Fn(&str, u64, u64)) -> Result<String> {
    let mut f = std::fs::File::open(p)?;
    let total = f.metadata()?.len();
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    let mut done = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        done += n as u64;
        progress("verify", done, total);
    }
    Ok(crate::imaging::hex(&h.finalize()))
}

/// Download one file into `dest`, resuming a `.part` file, then check size and sha256.
pub fn download_file(
    repo: &str,
    revision: &str,
    file: &str,
    size: u64,
    sha256: &str,
    dest: &Path,
    progress: &dyn Fn(&str, u64, u64),
) -> Result<()> {
    if std::fs::metadata(dest).map(|m| m.len() == size).unwrap_or(false) {
        return Ok(());
    }
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let part = part_path(dest);
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have == size {
        // complete already (a run stopped while checking it): straight to the size and sha256 check
        return finish_part(&part, dest, file, size, sha256, progress);
    }
    if have > size {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    let url = file_url(repo, revision, file);
    let mut req = http_download().get(&url);
    if have > 0 && have < size {
        req = req.header("Range", format!("bytes={have}-"));
    }
    let mut r = req.send().with_context(|| url.clone())?;
    let status = r.status();
    let mut f = if status.as_u16() == 206 {
        let mut f = std::fs::OpenOptions::new().append(true).open(&part)?;
        f.seek(SeekFrom::End(0))?;
        f
    } else if status.is_success() {
        std::fs::File::create(&part)?
    } else {
        bail!("{url}: HTTP {status}");
    };
    let mut done = if status.as_u16() == 206 { have } else { 0 };
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])?;
        done += n as u64;
        progress("download", done, size);
    }
    f.flush()?;
    drop(f);
    finish_part(&part, dest, file, size, sha256, progress)
}

/// A downloaded `.part` becomes the model file only with the pinned size and sha256.
fn finish_part(
    part: &Path,
    dest: &Path,
    file: &str,
    size: u64,
    sha256: &str,
    progress: &dyn Fn(&str, u64, u64),
) -> Result<()> {
    let got = std::fs::metadata(part)?.len();
    if got != size {
        bail!("{file}: got {got} bytes, expected {size} (run the download again to resume)");
    }
    let h = sha256_file(part, progress)?;
    if !h.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(part);
        bail!("{file}: sha256 {h} does not match the pinned {sha256}; the file was removed");
    }
    std::fs::rename(part, dest)?;
    Ok(())
}

/// Download every required file (and the optional `quant`), then record the revision.
pub fn download(e: &Entry, quant: Option<&str>, progress: &dyn Fn(&str, &str, u64, u64)) -> Result<()> {
    for f in e.wanted(quant) {
        let dest = e.local(&f.file)?;
        let name = f.file.clone();
        download_file(&e.repo, &e.revision, &f.file, f.size, &f.sha256, &dest, &|phase, d, t| {
            progress(&name, phase, d, t)
        })?;
    }
    std::fs::write(e.dir()?.join("REVISION.txt"), &e.revision)?;
    Ok(())
}

/// Re-check the sha256 of every file present: (file, ok). Missing files are reported as not ok.
pub fn verify(e: &Entry, progress: &dyn Fn(&str, &str, u64, u64)) -> Result<Vec<(String, bool)>> {
    let mut out = Vec::new();
    for f in e.files.iter().chain(e.optional.iter()) {
        let p = e.local(&f.file)?;
        if !p.exists() {
            if f.quant.is_none() {
                out.push((f.file.clone(), false));
            }
            continue;
        }
        let name = f.file.clone();
        let h = sha256_file(&p, &|phase, d, t| progress(&name, phase, d, t))?;
        out.push((f.file.clone(), h.eq_ignore_ascii_case(&f.sha256)));
    }
    Ok(out)
}

/// Delete a model's folder (only the files Sift put there, any `.part` files, and the folder).
pub fn delete(e: &Entry) -> Result<()> {
    let dir = e.dir()?;
    for f in e.files.iter().chain(e.optional.iter()) {
        let p = dir.join(&f.file);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(part_path(&p));
    }
    let _ = std::fs::remove_file(dir.join("REVISION.txt"));
    let _ = std::fs::remove_dir(dir.join("order"));
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

/// The repository's newest revision on Hugging Face (shown only; adopting it is a development
/// change: golden test + scorecard, MASTER_PLAN VD10).
pub fn upstream_revision(e: &Entry) -> Result<String> {
    let url = format!("https://huggingface.co/api/models/{}", e.repo);
    let r = http_meta().get(&url).send().with_context(|| url.clone())?;
    if !r.status().is_success() {
        bail!("{url}: HTTP {}", r.status());
    }
    let v: serde_json::Value = r.json()?;
    v["sha"].as_str().map(String::from).ok_or_else(|| anyhow!("{url}: no revision in the answer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_and_gemma_is_q4_only() {
        let entries = all().expect("load catalog");
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["surya-2.5", "surya-layout", "gemma-4-e4b-qat", "gemma-4-e2b-qat"]);

        for e in &entries {
            for f in e.files.iter().chain(e.optional.iter()) {
                assert_eq!(f.sha256.len(), 64, "bad sha256 length for {}/{}", e.id, f.file);
                assert!(f.sha256.chars().all(|c| c.is_ascii_hexdigit()), "non-hex sha256 for {}/{}", e.id, f.file);
                assert!(
                    !f.file.to_ascii_lowercase().contains("q2"),
                    "Q2 quantization is forbidden in catalog: {}/{}",
                    e.id,
                    f.file
                );
            }
            if e.id.starts_with("gemma-") {
                assert!(e.files.iter().any(|f| f.file.contains("UD-Q4_K_XL.gguf")), "expected UD-Q4_K_XL in {}", e.id);
                assert!(e.optional.is_empty(), "no optional quants expected in {}", e.id);
            }
        }

        let mut cfg = crate::config::Config::default();
        assert_eq!(required_ids(&cfg), ["surya-2.5", "surya-layout", "gemma-4-e4b-qat"]);
        cfg.gemma.model = "e2b".into();
        assert_eq!(required_ids(&cfg), ["surya-2.5", "surya-layout", "gemma-4-e2b-qat"]);
    }
}
