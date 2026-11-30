# Changelog

Sift's releases follow **Semantic Versioning 2.0.0 (`MAJOR.MINOR.PATCH`)** starting from `1.0.0`:
- **MAJOR** (`2.0.0`): breaking changes to CLI, settings, or output format
- **MINOR** (`1.1.0`): new backward-compatible features
- **PATCH** (`1.0.1`): bug fixes, accuracy/UI polish, and small improvements
- **Dev builds lane** (`X.Y.Z-dev.N`, e.g. `1.0.1-dev.1`, `1.1.0-dev.1`): preview builds ahead of the
  next numbered release (no `alpha`/`beta` tags going forward; matches the **Dev builds** lane)

The release workflow (`.github/workflows/release.yml`) takes a release's notes from its section here.

## 1.0.1-dev.1 (2026-11-30)

First Dev builds preview ahead of `1.0.1`, focused on UI animation fixes, UX clarity, built-in
Rendered Markdown preview, and system diagnostics accuracy.

**Conversion animation & live feedback**
- Cleaned up `SiftFlow` by removing the external guide lines around the sieve and fixing the PDF
  feed bars so they drop centered and straight vertically into the sieve mesh without horizontal
  drift.
- Replaced static progress lines with a stage-aware `LiveAssembly` panel showing live text
  extraction, Surya table verification grid checks, an always-mounted `LLM pass` row, and Gemma's
  `300 DPI` figure scanning and streaming `> Image description:` output.
- Tightened the middle sieve column so `Tables, formulas, scans` never truncates at standard window
  widths.

**Built-in Raw & Rendered Markdown viewer**
- Upgraded the finished conversion card with a **Raw `.md` / Rendered** switcher: newly finished
  conversions display the clean raw Markdown source first, then automatically switch to a
  zero-dependency, XSS-safe Rendered view after 3.5 seconds (canceled immediately if you click
  either tab) showing headings, pipe tables, merged-cell HTML tables, and extracted 300 DPI figures
  side-by-side with their `> Image description:` blockquotes.
- `md_preview` now returns local images strictly scoped to `<md_dir>/images/` via canonical path
  verification (up to 10 images, size-bounded) using the existing workspace `base64` crate.

**Conversion options, hover explanations & UI fixes**
- Surfaced additional saved conversion controls on **Convert** while keeping all existing defaults
  unchanged: **Read figure labels**, **Description thinking**, **LLM thinking**, **Join split
  tables**, and **Refine headings**.
- Added accessible hover/focus `?` info bubbles (`InfoTip`) explaining every parameter, its
  default, and its accuracy/speed tradeoff across **Convert**, **Settings**, **Engine**, and
  **Models**.
- Replaced the trash icon on **Roll back** buttons in **Settings** and **Engine** with a circular
  counter-clockwise rollback arrow icon.

**Diagnostics & release hygiene**
- Fixed `sift doctor --online` CUDA toolkit version comparison: Sift now reads NVIDIA's installed
  SDK `version.json` alongside `nvcc`'s component build version (`cuda_nvcc.version` from NVIDIA's
  live redist manifest), preventing false *"13.5.37 is newer than NVIDIA's listed 13.5.0"* reports.
- Gated `env!("CARGO_MANIFEST_DIR")` lookup fallbacks in `paths::prompts_dir` and
  `paths::catalog_dir` behind `#[cfg(debug_assertions)]` so release binaries never embed build-host
  source paths.

Dependencies: zero new crates or npm packages added (`base64` was already in `[workspace.dependencies]`).
Conversion output is 14/14 byte-identical on the golden suite.

## 1.0.0 (2026-11-30)

First stable public release of **Sift**: local-only PDF-to-Markdown conversion checked against the
PDF's own text layer, with extracted 300 DPI images, grounded figure descriptions, a verification
report, one-line installation, and one-click in-app self-updates.

**Core pipeline & accuracy**
- Rust core + CLI (`sift`) + desktop app (`Sift`, Tauri 3 + SolidJS 2) running two local model
  families on official `ggml-org/llama.cpp` builds: **Surya 2.5** (+ `rf-detr` layout) and
  **Gemma 4 E2B (Q4)** by default (~4.6 GB total models, lighter and faster) or optional
  **Gemma 4 E4B (Q4)** for maximum accuracy (both always `UD-Q4_K_XL`, never Q2).
- Ahead of `marker` across all seven reference hardware datasheets (515 pages), guarded by a
  14/14 byte-identical golden suite.
- Fits comfortably in 8 GB VRAM with sequential model scheduling, immediate cancellation, and
  kill-on-close process supervision so no model server outlives Sift.

**Cryptographic release signing & build provenance**
- Every release artifact (`.exe`, `.zip`, `.deb`, `.AppImage`, `.dmg`) and `sift-release.json` is
  cryptographically signed with **Minisign (Ed25519)** (`.minisig` sidecars; public key committed
  in `crates/sift-core/release-key.pub`, key ID `AC1428C2C05F94EE`) and ships with **GitHub Build
  Provenance Attestations** (SLSA) verifiable via `gh attestation verify`.
- Sift's in-app self-updater strictly enforces both SHA-256 and Minisign Ed25519 signature checks
  (including signed filename and version binding) before extracting or applying any update.

**In-app self-updater, two update lanes & one-line installers**
- **Two update lanes (`Settings > App updates`):** Choose **Releases** (official Semantic
  Versioning releases: `1.0.0`, `1.0.1`, `1.1.0`) or **Dev builds** (early preview builds
  `X.Y.Z-dev.N` ahead of stable releases).
- **One-click update & 15-second crash rollback:** SHA-256 + Minisign Ed25519 verified download,
  out-of-tree helper, atomic swap preserving `.previous`, `uninstall.exe`, `portable`, and `Data/`,
  automatic rollback on startup crash, inline **Roll back**, session restore, and post-restart
  outcome banner.
- **Windows *Installed apps* sync:** Automatically keeps `DisplayVersion` and `EstimatedSize` in
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Sift` in sync after updates and on
  startup (strictly guarded by `InstallLocation` so tests and portable installs never touch the
  registry).
- **One-line installers:** `scripts/install/install.ps1` (Windows per-user, no admin) and
  `scripts/install/install.sh` (Linux/macOS), verified against `sift-release.json`.
- **Live verified:** Tested end-to-end from `1.0.0-beta.3` → `1.0.0-beta.4` → `1.0.0` through
  GitHub Releases and the real desktop UI.

**System health diagnostics (`sift doctor`) & UI polish**
- Added `sift doctor [--online]` and **About > System health & drivers** showing release signing
  status (`AC1428C2C05F94EE`) and on-demand NVIDIA WHQL driver and CUDA toolkit update advisories
  (reports only, never auto-installs).
- Centered symmetrical `SiftFlow` live sifting animation, subtle UI micro-animations, live
  CPU/RAM/GPU/VRAM meters, typed `tauri-specta` IPC, and cross-platform builds (Windows primary,
  Linux `.deb`/`.AppImage`, macOS Apple Silicon `.dmg`).

Dependencies: added `minisign-verify` (0.3.0, zero transitive dependencies) in `sift-core` for
in-app signature verification and `minisign` (0.10.0) in the build/CI-only `sift-sign` helper and
dev-dependencies (`docs/DEPENDENCIES.md`). Conversion output is 14/14 byte-identical on the golden
suite.

## 1.0.0-beta.4 (2026-11-30)

Release candidate verification build for live end-to-end GUI auto-update testing (`1.0.0-beta.3`
→ `1.0.0-beta.4`) across both update lanes (**Releases** and **Dev builds**), ahead of the final
`1.0.0` release.

- Verified live one-line Windows installation (`scripts/install/install.ps1` → `sift-release.json`
  SHA-256 verification → `%LOCALAPPDATA%\Sift`) and in-app one-click self-update with 15-second
  automatic crash rollback.
- Zero new dependencies; conversion pipeline unchanged (14/14 byte-identical golden test).

## 1.0.0-beta.3 (2026-11-30)

In-app two-lane self-updater and per-user auto-installer, one-line PowerShell and shell installers,
compile-time build provenance, and `sift doctor` system health + on-demand NVIDIA driver and CUDA
toolkit advisories — with zero new dependencies added.

**In-app self-updater & crash rollback**
- **Settings > App updates:** Check GitHub Releases on demand (or opt-in at startup), choose
  between two update lanes (**Releases** for official Semantic Versioning releases, or **Dev
  builds** for preview/dev builds), optionally download and SHA-256 verify updates quietly in the
  background, and click **Update & restart** (or **Restart to install**) for a ~0.3 s swap.
- **Out-of-tree helper & 15-second crash rollback:** Sift copies its updater helper outside the
  install folder, waits for the window to exit (checking both PID and OS process creation time so a
  recycled PID never fools the wait), swaps files atomically while preserving `.previous`,
  `uninstall.exe`, `portable`, and `Data/`, watches the new build for 15 seconds on startup, and
  automatically rolls back to `.previous` if the new build exits non-zero.
- **One-click rollback & session restore:** Roll back to `.previous` right from **Settings**, view
  a post-restart outcome banner at the top of the window, and reopen on the same page with your
  selected PDF/folder and run options intact (`reopen_after_restart`).
- **Safety guards:** Refuses to restart during an active conversion, engine install, or model
  download; refuses same-channel downgrades and unverified archives; development builds running from
  `target/` can check releases but never self-overwrite.

**One-line installers & release manifest**
- Added `scripts/install/install.ps1` (Windows per-user one-liner via `irm ... | iex`, SHA-256
  verified against `sift-release.json`, installing into `%LOCALAPPDATA%\Sift` with Start Menu and
  Installed Apps registration via `sift install`) and `scripts/install/install.sh` (Linux `.AppImage`
  and macOS `.dmg`).
- Release workflow now ships `Sift_<version>_win-x64.zip` (matching the exact NSIS install layout)
  and a unified `sift-release.json` manifest with SHA-256 checksums for every platform artifact.

**System health diagnostics & GPU/CUDA advisories (`sift doctor`)**
- Added `sift doctor` (`--online`, `--json`) and a **System health & drivers** section on the
  **About** page checking Sift install status, PDFium, bundled prompts/catalog, engine, models,
  CPU/RAM/GPU, and (on explicit click or `--online`) querying NVIDIA's public lookup APIs to report
  newer WHQL drivers and CUDA toolkit releases without ever installing them automatically.
- Embedded compile-time build provenance (git commit SHA, channel, target triple) shown in **About**,
  **Settings**, and `sift doctor`.
- Added CLI parity: `sift update status|check|download|install|rollback`, `sift doctor [--online]`,
  `sift install`, and `sift uninstall`.

Zero new crates or npm packages added. The conversion pipeline is unchanged: the golden test is
14/14 byte-identical.

## 1.0.0-beta.2 (2026-11-30)

Public beta with selectable **Gemma 4 E4B (Q4)** or **Gemma 4 E2B (Q4)** models, an upgraded
centered symmetrical sifting animation and minimalist UI polish, Audit Round 4 & 5 fixes, typed IPC
bindings, and installers for Windows (primary, tested), Linux, and macOS (Apple Silicon).

**Gemma 4 E4B (Q4) & E2B (Q4) selection**
- Added pinned `catalog/gemma-4-e2b-qat.toml` (`unsloth/gemma-4-E2B-it-qat-GGUF`, `UD-Q4_K_XL` +
  `mmproj-F16` + `mtp-gemma-4-E2B-it.gguf`, all SHA-256 verified, ~3.67 GB). Both E4B and E2B
  always use Q4_K_XL quantization (never Q2).
- **Models page:** Added an **Active Gemma model (Q4)** selector (`E4B (Q4)` | `E2B (Q4)`), a
  symmetrical 2x2 model card layout, `Active` / `Optional` badges, one-click **Download** for the
  optional Gemma variant, and a **Use** button to switch between installed variants.
- **Setup page:** New users can choose `E4B (Q4)` or `E2B (Q4)` before downloading; "Download
  models" fetches Surya 2.5, Surya layout, and only the selected Gemma variant.
- **CLI & settings:** Added `sift models use e4b|e2b`, `--gemma e4b|e2b` on `sift convert` and
  `sift setup`, strict validation on `sift config set gemma.model`, and separate `.sift-options` /
  `--answers` tracking for `e2b`.

**Sifting animation & UI polish**
- Upgraded the live sifting animation (`SiftFlow`) with strictly centered, mirror-symmetrical guide
  rails, intake fragments, orbital sifting motion, sweeping amber mesh shimmer, dual-depth 7-column
  Markdown output cascade, stage-aware pacing, and a crisp emerald completion ring and checkmark.
- Added subtle, minimalist micro-animations across the app (page fade-in, checkmark pop-in,
  progress sheen, active server halos, pulsing conversion indicator, tactile button press) with
  full `prefers-reduced-motion` and `Motion: Off` support.
- Fixed UI discrepancies: selecting a new PDF clears stale previous results, the missing-model
  callout on Convert now links directly to Models when folders/engine are ready, unified the
  single-PDF completion timer, added equal-width 4-column stat bars and auto-scroll on Logs, and
  tightened Convert spacing to fit cleanly without scrolling on 1080p displays.

**Conversion & stability**
- Sequential folder mode now unloads Surya before Gemma loads and unloads Gemma before the next
  file starts, preventing VRAM overlap on 8 GB GPUs when converting folders of PDFs.
- Cancel now stops immediately during Gemma's startup, table review, image description, heading,
  and table-merge stages as well as layout and Surya.
- Missing bundled prompt files now return a clear error up front instead of panicking worker
  threads.
- Leaving the Pages field blank in the window always converts all pages (never inheriting a stale
  saved page filter), and invalid page ranges are rejected with a clear message before starting.

**The window, engine, & cross-platform**
- Commands and events are typed from Rust (`app/src/lib/bindings.ts` generated by `tauri-specta`),
  preventing frontend/backend drift.
- Fixed the Engine page's "Open log file" button, eliminated Windows console flashes from
  `nvidia-smi` probes, hardened concurrency across downloads/deletes/conversions, fixed `<select>`
  reactivity, and polished English copy across every page.
- Switching Engine backend at the same llama.cpp build tag now properly offers Install/Update;
  finishing an engine install, update, or build switch immediately reconciles the update status
  and automatically re-checks GitHub after a download in case a newer build arrived during
  download; `engine::status` and `rollback` validate build directories; `.part` handling fixed for
  extensionless model files (`LICENSE`).
- Added Linux (`.deb`, `.AppImage`) and macOS Apple Silicon (`.dmg`) packaging and runtime support:
  standard OS config folders, bundled resource lookup, `.tar.gz` extraction with path-traversal
  checks, `LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH`, Linux `PR_SET_PDEATHSIG` process supervision,
  Linux `/proc` CPU/RAM meters, and macOS Metal backend selection.
- Updated dependencies to their latest versions (`bun scripts/update-deps.ts`) with zero new
  dependencies added.

The default E4B conversion output is unchanged: the golden test is 14/14 byte-identical.

## 1.0.0-alpha.3 (2026-11-25)

Fixes from the audit of alpha.2 (docs/AUDIT.md, rounds 1 to 3), among them one to update for:
in alpha.2, Cancel could write a degraded Markdown over a good one. Also new: the Engine page's
server panels, the footer's meters and the strainer-only mark.

**Conversion**
- Cancel no longer writes anything for the PDF in progress. Before, it carried on with every
  model request failing, wrote a degraded Markdown and report over the earlier good ones, and
  marked them up to date, so a later folder run skipped the PDF. Cancel now also stops the
  layout at its next batch instead of the last page.
- A model answer can no longer crash or hang a run: surya's HTML is cut off past 256 nested
  tags (a looping answer overflowed the stack), and merged-cell spans are capped at the HTML
  standard's limits (a made-up `colspan="99999999"` hung the run).
- Folder mode keeps the options each Markdown was made with (`.sift-options`): a quick test run
  (`--pages 1-2 --no-llm`) no longer counts as the real conversion on the next run.
- An unreadable PDF says why in words; a missing pdfium says where it belongs and where Sift
  looked (it pointed to a command that does not exist).

**The window**
- Engine page: for each model server, the command Sift starts it with (read-only, with Copy)
  and the end of its log, followed live while it runs.
- The footer shows the machine's load: CPU, RAM, and with an NVIDIA driver the GPU and its
  memory (where surya and Gemma load), once a second while the window shows.
- After Cancel the stages stay where the work was (they used to tick the ones whose requests
  failed at once), and the result card says what was kept.
- The window opens only what Sift writes (folders, `.md`, `.txt`).
- The mark and the app icon are the strainer alone: the two amber lines under it are gone.

**Engine and models**
- Names from the llama.cpp release list and a build name given to Use must be plain names
  inside the engine folder, never a path.
- A download already complete (stopped while being checked) is checked instead of downloaded
  again.
- `sift config show` lists the `SIFT_` environment variables that override the file shown.
- `scripts\build-cuda.cmd` (the layout on the GPU) finds Visual Studio again.

**Development**
- `bun scripts/precommit.ts` runs the routine's checks in one command (`--full` adds the release
  build and the golden test); git runs it on commit once `bun run hooks:install` turned it on.
- Unused code removed; clippy runs with warnings as errors.

**Dependencies**: sha2 0.11.2; everything else was already at its newest (Rust 1.102 nightly,
Bun 1.4.6, Solid 2.0.4, Tauri 3 alpha).

**Measured** on the reference machine (RTX 4070 Laptop GPU, cold, LLM pass on, llama.cpp b12728)
with this installer's build: LR20xx (250 pages) in 367 s and Wio (23 pages) in 87 s; 46.58 and
122.26 errors per 1,000 PDF words (marker: 56.13 and 136.38).

The conversion is unchanged where nothing was cancelled: the golden test is 14/14 identical.

## 1.0.0-alpha.2 (2026-11-25)

The first release with an installer, and a new window.

**The window**
- Redesigned on ZER0's design language (sharp corners, hairlines, mono numbers) in Sift's own
  palette, with a dark and a light theme (or the system's).
- The Convert page reads like the job: the PDF on top, the sieve under it with the pipeline's
  stages and Convert, the Markdown at the bottom. While Sift works the sieve shakes and Markdown
  pours out of its net into the document; at the end the card shows the file, its numbers and its
  first lines, with Open, Show in folder and Report. Drop a PDF or a folder anywhere on the
  window, or choose one (a PDF picker is new).
- Every setting lives in one place. Before, the engine and models folders were on three pages
  each, the start-up check on three, and image descriptions, the LLM pass and page headers on
  two (where the Convert page's switches ignored the saved defaults, and an unchecked "Keep page
  headers" could not override a saved one). Now the conversion options are on Convert and saved,
  the engine's settings on Engine, the models' folder on Models; Settings keeps the theme, motion
  and how the two models share the GPU.
- Engine page: the release list is read only when you press Check (or at start-up, when turned
  on); opening the page no longer contacts GitHub.
- Deleting a model or an engine build asks once, inline.
- Progress for image descriptions and the LLM pass (the `describe` and `refine` stages of
  docs/events.md were documented but never sent).
- Motion follows Windows' "Animation effects": with them off the sieve moves gently; Settings can
  force it on or off.
- A new mark and app icon: a strainer over two lines of text.

**Release**
- A Windows installer (NSIS, per user, no administrator rights) with the window, `sift.exe`,
  pdfium (chromium/7891) and its licenses, the prompts and the model catalog.
- The window binary's command-line mode prints to the console it was started from.

**Dependencies** (all at their newest, `bun scripts/update-deps.ts`)
- Solid 2.0.4 (stable; was 2.0.0-rc.23), Vite 8.4.0-beta.2, TypeScript 7.1 dev build of
  2026-11-25, anyhow 1.0.105, clap 4.6.10, zip 9.8.2, toml 1.2.3, tauri-plugin-dialog at its `v3`
  branch tip, and the whole Cargo.lock and bun.lock. Validated on Rust 1.102 nightly and Bun
  1.4.6; the crates now inherit the workspace's `rust-version` (1.99), so an older Rust stops
  with a clear message.
- The updater follows Solid's `latest` tag as well as `next` (it had stopped at the release
  candidate), refreshes the npm lockfile's sub-dependencies (`bun update`), and reports the
  toolchain (Rust, Bun) and GitHub Actions with a newer release.

The conversion itself is unchanged: the golden test is 14/14 byte-identical.

## 1.0.0-alpha.1 (2026-11-19)

The first public commit: the Rust converter, the command line and the first window. No binaries.
