//! Embeds build provenance (git commit, commit timestamp, target triple, release lane)
//! into `sift-core` at compile time without adding any build dependencies.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn main() {
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    println!("cargo:rerun-if-env-changed=SIFT_BUILD_LANE");
    println!("cargo:rerun-if-env-changed=SIFT_BUILD_CHANNEL");

    let git_dir = Path::new("../../.git");
    let head = git_dir.join("HEAD");
    if head.is_file() {
        println!("cargo:rerun-if-changed={}", head.display());
        if let Ok(text) = std::fs::read_to_string(&head)
            && let Some(r) = text.trim().strip_prefix("ref:")
        {
            let ref_path = git_dir.join(r.trim());
            if ref_path.is_file() {
                println!("cargo:rerun-if-changed={}", ref_path.display());
            }
        }
    }

    let commit = std::env::var("GITHUB_SHA")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());

    let commit_time = git(&["show", "-s", "--format=%ct", "HEAD"]).unwrap_or_else(|| "0".into());

    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".into());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let lane = std::env::var("SIFT_BUILD_LANE")
        .or_else(|_| std::env::var("SIFT_BUILD_CHANNEL"))
        .ok()
        .map(|s| match s.trim().to_ascii_lowercase().as_str() {
            "release" | "stable" => "release".to_string(),
            "dev" | "beta" => "dev".to_string(),
            _ => String::new(),
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| if version.contains('-') { "dev".into() } else { "release".into() });

    println!("cargo:rustc-env=SIFT_GIT_COMMIT={commit}");
    println!("cargo:rustc-env=SIFT_GIT_COMMIT_TIME={commit_time}");
    println!("cargo:rustc-env=SIFT_TARGET={target}");
    println!("cargo:rustc-env=SIFT_BUILD_LANE={lane}");
}
