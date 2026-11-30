//! Compile-time build provenance: version, git commit, target triple, and update lane.

/// Workspace package version (e.g. `1.0.0`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Full 40-character git commit SHA, or `"unknown"` outside a git checkout.
pub const COMMIT: &str = env!("SIFT_GIT_COMMIT");

/// Target triple this binary was compiled for (e.g. `x86_64-pc-windows-msvc`).
pub const TARGET: &str = env!("SIFT_TARGET");

/// Update lane for this build (`"dev"` for prerelease/dev builds, `"release"` for stable releases).
pub const LANE: &str = env!("SIFT_BUILD_LANE");

/// True when compiled with debug assertions (a local development build).
pub const IS_DEV_BUILD: bool = cfg!(debug_assertions);

/// First 7 characters of [`COMMIT`], or `"dev"` when git metadata is unavailable.
pub fn short_commit() -> &'static str {
    if COMMIT.is_empty() || COMMIT == "unknown" {
        return "dev";
    }
    let end = COMMIT.len().min(7);
    if COMMIT.is_char_boundary(end) { &COMMIT[..end] } else { COMMIT }
}

/// Unix epoch seconds of [`COMMIT`], or `0` when git metadata is unavailable.
pub fn commit_time() -> u64 {
    env!("SIFT_GIT_COMMIT_TIME").parse().unwrap_or(0)
}

/// Resolve a configured update lane (`"auto"`, `"release"`, or `"dev"`, plus legacy `"stable"`/`"beta"`)
/// to `"release"` or `"dev"`.
pub fn effective_lane(configured: &str) -> &'static str {
    match configured.trim().to_ascii_lowercase().as_str() {
        "release" | "stable" => "release",
        "dev" | "beta" => "dev",
        _ => {
            if LANE == "release" {
                "release"
            } else {
                "dev"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_resolution_defaults_to_build_lane() {
        assert_eq!(effective_lane("release"), "release");
        assert_eq!(effective_lane("stable"), "release");
        assert_eq!(effective_lane("DEV"), "dev");
        assert_eq!(effective_lane("beta"), "dev");
        assert_eq!(effective_lane("auto"), LANE);
        assert_eq!(effective_lane(""), LANE);
        assert!(!VERSION.is_empty());
        assert!(!short_commit().is_empty());
    }
}
