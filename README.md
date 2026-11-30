<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/brand/banner-dark.svg">
  <img alt="Sift: PDFs to Markdown MD for Free on your own Computer — Linux, MacOS & Windows" src="docs/brand/banner-light.svg" width="100%">
</picture>

<p align="center">
  <a href="https://github.com/NairoDorian/Sift_PDF_to_MD/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/NairoDorian/Sift_PDF_to_MD?include_prereleases&style=flat-square&color=d97706&label=release"></a>
  <a href="LICENSE"><img alt="License Apache-2.0" src="https://img.shields.io/badge/license-Apache--2.0-52525b?style=flat-square"></a>
  <img alt="Platforms: Windows, Linux, macOS" src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20macOS-52525b?style=flat-square">
  <img alt="Built with Rust, Tauri 3, SolidJS 2" src="https://img.shields.io/badge/stack-Rust%20%C2%B7%20Tauri%203%20%C2%B7%20SolidJS%202-52525b?style=flat-square">
  <img alt="100% Local" src="https://img.shields.io/badge/privacy-100%25%20local-2e7d32?style=flat-square">
</p>

<p align="center">
  <a href="#install">Install</a> &middot;
  <a href="#what-you-get">What you get</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#the-desktop-app">The desktop app</a> &middot;
  <a href="#how-it-works">How it works</a> &middot;
  <a href="#command-line">Command line</a> &middot;
  <a href="#build-from-source">Build from source</a>
</p>

---

# Sift

**PDFs to Markdown you can trust: every value checked against the PDF itself, every image kept
and described, everything local.**

Sift turns a PDF — or an entire folder of PDFs — into clean Markdown with its figures extracted at
high DPI, a structured description of every image, and a plain-text report listing anything it could
not verify automatically. It is built for technical documents full of tables, register maps,
formulas, and diagrams, where a wrong number is worse than a missing one.

It began as the simplest possible job: converting a PDF to Markdown so an AI can read it. `marker`
did that for a while, but grew heavy (Docker, a large Python stack, an online model for the best
results), so Sift started over from scratch in Rust: simple, accurate, fast, local and FREE, as in FREE PALESTINE!

Two local models do the work on your GPU through official `ggml-org/llama.cpp` builds:
- **Surya 2.5** reads what the PDF's text layer cannot give: tables, formulas, scanned or broken
  text, and labels inside figures (its `rf-detr` layout model finds every block and reading order
  on each page).
- **Gemma 4 (E2B or E4B, Q4)** describes extracted figures using their own labels as context,
  refines heading levels, merges tables split across pages, restores missing formulas, and runs a
  guarded review of tables that checks could not verify. Uses **E2B (Q4)** by default (lighter and
  faster, lower VRAM) or optional **E4B (Q4)** (higher accuracy) in the **Models** menu — both
  always use `UD-Q4_K_XL` quantization.

![Sift converting a 7-page RF diplexer datasheet locally in dark theme: live sieve animation, Surya 2.5 table verification, Gemma 4 LLM pass and figure descriptions, and automatic Raw-to-Rendered Markdown preview](docs/brand/demo.gif)

> **Release `v1.0.0` (Stable) & `v1.0.1-dev.1` (Dev builds lane):** Windows x64 is the primary
> tested platform (one-line per-user installer, NSIS installer, and one-click two-lane in-app
> self-updater with 15-second crash rollback). Linux x64 (`.deb` and `.AppImage`) and macOS Apple
> Silicon (`.dmg`) installers are also built and shipped with every release. Sift follows **Semantic
> Versioning 2.0.0 (`MAJOR.MINOR.PATCH`)** — patches and small fixes ship as `1.0.1`, new features
> as `1.1.0`, breaking changes as `2.0.0`, and preview builds on the **Dev builds** lane ship as
> `X.Y.Z-dev.N` (switch to **Dev builds** in **Settings &rarr; App updates** to try `1.0.1-dev.1`
> with the redesigned conversion animation, built-in Raw/Rendered Markdown viewer, and hover option
> guides).

---

## Why Sift?

- **The PDF's own text is the ground truth.** Body text comes straight from the PDF text layer —
  exact and instant. Surya runs only where the text layer falls short, and every number or
  identifier it reads inside a table is checked against the PDF's text at that position: exact
  match &rarr; kept; one close PDF candidate &rarr; replaced by the exact PDF value; anything else
  &rarr; kept and flagged in `<name>.sift-report.txt`.
- **100% local and private.** No cloud APIs, no accounts, no API keys, no telemetry. Converting
  never touches the network; the network is only used when *you* ask to install/update `llama.cpp`
  or download/check models.
- **Your folders, your control.** You pick where the `llama.cpp` engine and the models live. Sift
  never downloads gigabytes into a hidden app-data folder (only a small `settings.toml` lives in
  the app's config directory).
- **Fits comfortably in 8 GB VRAM.** Models run sequentially by default (Surya, then Gemma), using
  ~2.2 GB VRAM instead of ~5.8 GB concurrently — and running faster on an 8 GB GPU. A model with no
  work is never started, and servers shut down automatically as soon as their stage finishes.
- **Measured and regression-tested.** Ahead of `marker` on all seven reference hardware datasheets
  (515 pages), and every pipeline change is guarded by a 14/14 byte-identical golden suite before
  it lands.

---

## What you get

Converting `Wio-LR2021 Module Datasheet.pdf` produces a self-contained folder ready for **Obsidian**, version control, reading, or feeding to an AI assistant:

```text
Wio-LR2021 Module Datasheet/
├── Wio-LR2021 Module Datasheet.md               # Clean Markdown, verified tables, described figures
├── Wio-LR2021 Module Datasheet.sift-report.txt  # Every unresolved value or token, by page
└── images/
    ├── p003-picture-01.png                      # Extracted figures at 300 DPI
    ├── p005-diagram-01.png
    └── ...
```

### Before & After: Tables, Plots, Split Pages & Diagrams

**1. Messy PDF page with merged headers & plot &rarr; searchable Obsidian note (100% local):**

![Before and after: a datasheet page with merged headers and a plot converted locally into a searchable Obsidian note](docs/brand/before-after-obsidian.png)

**2. Split-page table across pages 4–5 &rarr; unified raw Markdown pipe table &rarr; rendered note (3-step view):**

![3-step view: a 22-pin table split across two PDF pages merged into a single raw Markdown pipe table and rendered cleanly in Obsidian](docs/brand/before-after-markdown.png)

**3. Unsearchable raster diagrams &rarr; 300 DPI images + searchable component/connection descriptions + verification audit trail:**

![Before and after: unsearchable PDF schematics extracted at 300 DPI with searchable component and connection descriptions plus the verification report](docs/brand/before-after-diagram.png)

> **Obsidian & local vaults:** Drop any converted folder (or convert a whole PDF library with `sift convert folder/ -o vault/ --recursive`) straight into your Obsidian vault. Images use relative `images/...` links, running headers/footers are stripped, and pipe tables are emitted by default (select **Tables &rarr; Pipe** or `--tables markdown` if you want pure pipe tables even for merged cells). Everything stays 100% offline.

**Real excerpt from `Wio-LR2021 Module Datasheet.md`:**

````markdown
### 3.3. Digital I/O Characteristics

|   | Min | Typical | Max | Units | Remark |
| --- | --- | --- | --- | --- | --- |
| Output Logic 1 (VOH) | 0.9×VCC | - | VCC | V | I<sub>max</sub>=2.5mA |
| Output Logic 0 (VOL) | 0 | - | 0.1×VCC | V | I<sub>max</sub>=-2.5mA |
| Input Logic 1 (VIH) | 0.7×VCC | - | VCC+0.3 | V |   |
| Input Logic 0 (VIL) | -0.3 | - | 0.3×VCC | V |   |
| Internal pull-up/pull-down resistors | - | 40 | - | kΩ |   |

![Figure 1 Wio-LR2021 Schematic Diagram](images/p005-diagram-01.png)

> **Image description:** Block diagram of the Wio-LR2021 Schematic Diagram.
>
> Blocks and Components: LR2021, MCU, SIMO / LDO, 2.4GHz RF, Sub_GHz RF, 32 MHz TCXO, ...
>
> Connections:
> MCU connects to VCC (output arrow), VCC_IN (output arrow), SPI (bidirectional arrow), ...
> XTAL connects to 32 MHz TCXO (bidirectional arrow).
>
> Numbers and Values:
> 32 MHz is associated with TCXO.
````

*(Pipe tables are used wherever possible; HTML `<table>` is used only when cells merge across rows
or columns, unless `--tables markdown` / `Pipe` is selected.)*

**Real excerpt from `Wio-LR2021 Module Datasheet.sift-report.txt`:**

```text
Sift report for Wio-LR2021 Module Datasheet.pdf
Items Sift could not resolve automatically. Everything else was verified or corrected.

page 11, images/p011-figure-01.png: please check these description numbers, not found in the PDF text or surya's reading of the image: 10, 15, 19.4, 38.5
page 21, table: LLM review suggested changes that are not in the PDF text; kept the checked version
page 21, table: PDF text not in surya's table: 'S0', 'EIA-481-D', 'standard.'
```

---

## Install

### One-line install (Windows — no administrator needed)

```powershell
irm https://raw.githubusercontent.com/NairoDorian/Sift_PDF_to_MD/main/scripts/install/install.ps1 | iex
```

Downloads the newest verified stable Windows archive (`sift-release.json` + SHA-256 check),
installs Sift per-user into `%LOCALAPPDATA%\Sift` with a Start Menu shortcut and *Installed apps*
entry, and opens Sift. Future updates happen in one click from **Settings &rarr; App updates**
(~0.3 s swap with automatic 15-second crash rollback and one-click **Roll back**), with a choice
of two update lanes: **Releases** (official Semantic Versioning builds: `1.0.0`, `1.0.1`, `1.1.0`)
or **Dev builds** (`X.Y.Z-dev.N`, e.g. `1.0.1-dev.1`; opt in via `$env:SIFT_LANE = 'dev'` in the
one-liner or from **Settings**).

*(Linux / macOS one-liner: `curl -fsSL https://raw.githubusercontent.com/NairoDorian/Sift_PDF_to_MD/main/scripts/install/install.sh | sh`.)*

### Direct installers

Or download the installer for your platform from the
[**Releases page (`v1.0.0`)**](https://github.com/NairoDorian/Sift_PDF_to_MD/releases)
(every artifact ships with a `.sha256` checksum, a **Minisign Ed25519** `.minisig` signature,
a signed `sift-release.json` manifest, **GitHub Build Provenance Attestations**, and the bundled
`sift` CLI binary — the **About** page shows its path and signing key ID `AC1428C2C05F94EE`):

| Platform | Package | Status | Notes |
|---|---|---|---|
| **Windows (x64)** | `Sift_1.0.0_x64-setup.exe` · `Sift_1.0.0_win-x64.zip` | Primary / tested | Per-user NSIS installer or portable zip; both support signed one-click two-lane self-updates |
| **Linux (x64)** | `Sift_1.0.0_amd64.deb` · `Sift_1.0.0_amd64.AppImage` | Community preview | Debian/Ubuntu `.deb` or portable `.AppImage` |
| **macOS (Apple Silicon)** | `Sift_1.0.0_aarch64.dmg` | Community preview | Drag `Sift.app` to Applications |

### First-run setup

1. Run the installer and open **Sift**.
2. On first launch, the **Setup** page asks you to choose folders for the `llama.cpp` engine
   (~0.6 GB) and the models (~4.6 GB with Gemma 4 E2B Q4 by default, or ~6.2 GB with optional
   Gemma 4 E4B Q4), then downloads the latest official `llama.cpp` release and verifies every model
   file by SHA-256. Nothing is downloaded until you pick folders and click the buttons.
3. Drop a PDF — or a folder of PDFs — onto the **Convert** page and click **Convert**.

### Hardware requirements

- **Windows / Linux:** An NVIDIA GPU with 8 GB VRAM (CUDA 13.5 driver supported) or a Vulkan GPU is
  recommended (Gemma 4 E2B Q4 is the default for fast, low-VRAM runs; optional Gemma 4 E4B Q4 is
  available in the **Models** menu for maximum accuracy).
- **macOS:** Apple Silicon (M-series); `llama.cpp` uses Metal automatically.
- **Disk space:** ~5.2 GB with Gemma 4 E2B (Q4, default) or ~6.8 GB with Gemma 4 E4B (Q4), placed
  in the folders you choose.
- **Layout device:** Release installers run the `rf-detr` layout model on the CPU (about 3% slower
  end-to-end on a 250-page PDF because Surya reads tables in parallel with layout); building with
  CUDA layout on Windows is documented in [Build from source](#build-from-source).

<details>
<summary>Release verification & platform install notes (Minisign, build provenance, SmartScreen, Gatekeeper)</summary>

- **Cryptographic release verification:** Every release binary, archive, and `sift-release.json`
  is signed with **Minisign (Ed25519)** using key ID `AC1428C2C05F94EE` (public key in
  [`crates/sift-core/release-key.pub`](crates/sift-core/release-key.pub)) and attested with
  **GitHub Build Provenance Attestations** (SLSA). Sift's in-app updater verifies both SHA-256 and
  the Minisign Ed25519 signature before extracting any update, and you can verify downloads
  independently with `minisign -Vm <file> -p crates/sift-core/release-key.pub` or
  `gh attestation verify <file> --repo NairoDorian/Sift_PDF_to_MD`.
- **Windows:** Release artifacts are Minisign-signed and provenance-attested, though not
  Authenticode-signed yet. If Windows SmartScreen warns about an unrecognized app, click
  **More info &rarr; Run anyway** after verifying the `.minisig` / `.sha256` file or GitHub
  attestation.
- **Linux (`.deb`):** `sudo apt install ./Sift_1.0.0_amd64.deb`
- **Linux (`.AppImage`):** `chmod +x Sift_1.0.0_amd64.AppImage && ./Sift_1.0.0_amd64.AppImage`
- **macOS:** The `.dmg` is Minisign-signed and provenance-attested, though not notarized with an
  Apple Developer ID yet. After dragging `Sift.app` to `/Applications`, if macOS reports the app
  is damaged or from an unidentified developer, clear the quarantine flag once:
  ```bash
  xattr -cr /Applications/Sift.app
  ```

</details>

---

## The desktop app

The **Convert** page reads like the pipeline itself: the input PDF or folder on top, the sieve in
the middle (live pipeline stages on the left, **Convert** on the right), and the Markdown output
card at the bottom. While Sift runs, the sieve sifts pages into a live stage-aware assembly view
(text extraction, Surya table verification grid, Gemma LLM pass, and `300 DPI` figure scanning into
streaming `> Image description:` lines). When finished, the card displays counts (pages, tables,
images described, table values fixed/flagged), a **Raw `.md` / Rendered** preview that shows the
clean Markdown source first and automatically switches to the rendered view after 3.5 seconds, and
**Open Markdown**, **Show in folder**, and **Report** buttons. Every option includes an inline `?`
hover tooltip explaining what it does, its default, and its accuracy/speed tradeoff.

**Finished conversion view (counts, Rendered Markdown viewer with 300 DPI figure + Gemma description, and conversion options):**

![Sift finished converting a 7-page RF diplexer datasheet in dark theme: counts, Rendered Markdown viewer with extracted package drawing and Gemma description, and hoverable conversion options](docs/brand/screenshot-done.png)

| Page | What it manages |
|---|---|
| **Setup** | First run: choose the engine and models folders, install `llama.cpp`, download the three models (hides automatically once ready) |
| **Convert** | Input PDF or folder, per-run options (page ranges, **Include subfolders**, **Reconvert existing**), and saved conversion defaults |
| **Engine** | Official `llama.cpp` builds: check, install or update with progress, switch, roll back, remove; backend; **Check at startup**; model servers |
| **Models** | Choose **Gemma 4 E2B (Q4, default)** or **E4B (Q4)**; resumable downloads with progress, SHA-256 verification, delete, upstream revision check |
| **Settings** | In-app Sift updates (Releases / Dev builds lane, one-click update & restart, rollback), theme, motion, GPU model scheduling, and storage links |
| **Logs** | Live session events, filterable and copyable |
| **About** | App/build provenance, system health checks & on-demand NVIDIA driver/CUDA advisory, bundled CLI path, credits, and licenses |

Every setting lives in one place: conversion defaults on **Convert** (saved to `settings.toml` and
shared with the CLI), engine folder/backend/startup check on **Engine**, and the models folder on
**Models**. Motion follows your OS reduced-motion setting (such as Windows "Animation effects")
unless overridden in **Settings**.

---

## Benchmarks

Measured on an RTX 4070 Laptop (8 GB VRAM), i9-13900H, 32 GB RAM, Windows 11, official `llama.cpp`
`b12728`, using **Gemma 4 E4B (Q4)** (the golden reference configuration) across seven public
hardware datasheets (515 pages total). Full methodology and notes are in
[docs/LEARNINGS.md](docs/LEARNINGS.md) and [docs/GOLDEN.md](docs/GOLDEN.md).

### Accuracy vs `marker` (Scorecard v2)

Errors per 1,000 PDF words against the PDF text layer (**lower is better**):

| Datasheet | Pages | Sift (golden) | Sift (live `b12728`) | `marker` |
|---|---:|---:|---:|---:|
| `LR20xx` RF transceiver datasheet | 250 | **46.76** | **46.58** | 56.13 |
| `Wio-LR2021` module datasheet | 23 | **121.52** | **122.26** | 136.38 |

Sift is ahead of `marker` across **all seven** reference datasheets — on table values, register
identifiers, heading hierarchy, lists, and grounded figure descriptions.

- **Table verification (`LR20xx`, 15,644 checked table tokens):** **99.58%** (15,579) of Surya's
  tokens matched the PDF text layer verbatim; the remaining **0.42%** (65) were corrected directly
  from the PDF, with **0 unresolved**.

### Cold conversion speed (LLM pass + image descriptions enabled)

| Datasheet | Pages | Installer build (CPU layout) | CUDA layout build |
|---|---:|---:|---:|
| `LR20xx` | 250 | **367.0 s** (Surya 206 s, Gemma 152 s) | **359.8 s** (Surya 191 s, Gemma 165 s) |
| `Wio-LR2021` | 23 | **87.1 s** (Surya 24 s, Gemma 56 s) | **89.3 s** (Surya 21 s, Gemma 63 s) |

### Storage & model footprint

| Component | Source | Disk size | Role |
|---|---|---:|---|
| **Surya 2.5** (`Q8_0` + `mmproj`) | `datalab-to/surya-ocr-2.5-gguf` | ~0.84 GB | Tables, formulas, scans, figure labels (optional `BF16` weights: ~1.18 GB) |
| **Surya layout** (`rf-detr` + order) | `datalab-to/surya_layout2` | ~0.14 GB | Page blocks, labels, reading order (runs in-process via `candle`) |
| **Gemma 4 E2B QAT** (`UD-Q4_K_XL` + `mmproj` + MTP) | `unsloth/gemma-4-E2B-it-qat-GGUF` | ~3.67 GB | Default: figure descriptions and guarded LLM pass (lighter & faster, always Q4, never Q2) |
| **Gemma 4 E4B QAT** (`UD-Q4_K_XL` + `mmproj` + MTP) | `unsloth/gemma-4-E4B-it-qat-GGUF` | ~5.27 GB | Optional: higher-accuracy variant (always Q4, never Q2) |
| **Official `llama.cpp`** | `ggml-org/llama.cpp` | ~0.60 GB | Local model server (CUDA 13.5 / Vulkan / Metal) |

---

## How it works

```text
PDF ─┬─► 1. Text layer (pdfium + pdftext) ─────────────────────┐
     │                                                         ▼
     └─► 2. Layout (rf-detr) ─► 3. Surya 2.5 (tables/scans) ─► 4. Ground-truth checks
                                                               │
                                                               ▼
                                          5. Gemma 4 (descriptions + guarded LLM pass)
                                                               │
                                                               ▼
                                          6. Markdown + 300 DPI images + .sift-report.txt
```

1. **Text layer** (`pdfium` + `pdftext`'s algorithm): extracts characters, fonts, positions,
   super-/subscripts, and the document's own vocabulary (joining `appli-` + `cations` while keeping
   `on-chip`, with no hardcoded word lists).
2. **Layout** (Surya's `rf-detr` + reading-order model in Rust via `candle`): detects paragraphs,
   headings, lists, tables, formulas, figures, page furniture, and reading order in parallel across
   pages.
3. **Surya 2.5**: reads tables, formulas, scanned or broken text, and labels inside raster figures.
4. **Ground-truth checks**: verifies every table value against the PDF text layer, restores missing
   cell text, resolves merged cells, and checks structure against page geometry.
5. **Gemma 4 (`E2B` default or `E4B`)**: writes figure descriptions grounded with the figure's own
   text and Surya's labels, refines heading levels, merges split tables, restores missing formulas,
   and runs a guarded review on unverified tables (refusing any edit not supported by the PDF).
6. **Output**: writes clean LF Markdown (pipe tables by default, HTML only for merged cells),
   300 DPI PNG figures, and `<name>.sift-report.txt` for anything left unresolved.

### Documentation

| Document | Contents |
|---|---|
| [CURRENT_ARCHITECTURE.md](CURRENT_ARCHITECTURE.md) | Step-by-step pipeline architecture and module details |
| [MASTER_PLAN.md](MASTER_PLAN.md) | Living roadmap and design decisions |
| [docs/LEARNINGS.md](docs/LEARNINGS.md) | Measurements, timings, and engineering findings |
| [docs/GOLDEN.md](docs/GOLDEN.md) | The 14/14 byte-identical golden test and reference PDF hashes |
| [docs/settings.md](docs/settings.md) | Every `settings.toml` key and environment variable override |
| [docs/events.md](docs/events.md) | Structured JSONL progress event format (`--json`) |
| [docs/AUDIT.md](docs/AUDIT.md) | Code review and audit checklist |
| [AGENTS.md](AGENTS.md) | Hard rules, conventions, and the pre-commit development routine |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Contributor setup, rules, and pre-commit checks |
| [SECURITY.md](SECURITY.md) | Vulnerability reporting and release signature verification |

---

## Command line

Every installer bundles the `sift` binary, and `sift-app` also runs the exact same CLI headlessly
when given a subcommand (`sift-app convert file.pdf`). Both read the same `settings.toml`.

```bash
# First-time setup (chooses folders, installs official llama.cpp + the three pinned models)
sift setup --engine-dir /path/to/engine --models-dir /path/to/models

# Convert one PDF or a whole folder
sift convert datasheet.pdf -o out/               # out/datasheet/datasheet.md + images/ + report
sift convert folder/ -o out/ --recursive         # mirror subfolders; skips already-converted PDFs

# Manage Sift updates, health diagnostics, official llama.cpp builds, and models
sift update check                                # check GitHub for a newer Sift build (exit 10 = available)
sift update install                              # download, verify SHA-256 + Minisign, swap with 15 s crash rollback
sift update rollback                             # restore the previous Sift version from .previous
sift doctor --online                             # check install health, signing key, NVIDIA driver, and CUDA toolkit
sift engine check                                # check for a newer official llama.cpp release
sift engine update                               # download, verify, switch (previous build kept)
sift engine rollback                             # switch back to the previous engine build
sift models status                               # installed status, active Gemma, sizes, SHA-256
sift models use e4b                              # switch active Gemma model (e2b default or e4b, both Q4)
sift models download gemma-4-e4b-qat             # download the optional higher-accuracy Gemma 4 E4B (Q4) model
sift config show                                 # inspect active settings (docs/settings.md)
```

| Flag | Effect |
|---|---|
| `--pages 1-5,137` | Convert only specific 1-based pages or ranges |
| `--gemma e2b\|e4b` | Override the Gemma 4 Q4 model for this run (`e2b` default, `e4b` higher accuracy) |
| `--no-llm` | Skip Gemma's LLM pass (keep figure descriptions) |
| `--describer off` | Skip figure descriptions |
| `--mode full-ocr` | Have Surya read every page via OCR, ignoring the text layer |
| `--tables markdown` | Always emit Markdown pipe tables (never HTML) |
| `--keep-headers` | Keep running page headers and footers in the output |
| `--json` | Emit structured JSONL progress events ([docs/events.md](docs/events.md)) |
| `--profile` | Print per-stage timing breakdown |
| `--answers <dir>` | Cache every model answer for reproducible re-runs |

---

## Build from source

### Prerequisites

- [Rust](https://rustup.rs/) **1.99+** and [Bun](https://bun.sh/) **1.4+**.
- **`pdfium`** from [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) build
  **`chromium/7891`** (the exact build matters — the golden test expects its characters and pixels).
  Place the library in `runtime/pdfium/` (or next to the binary, or set `SIFT_PDFIUM`):
  - **Windows (x64):** `pdfium-win-x64` &rarr; `bin/pdfium.dll`
  - **Linux (x64):** `pdfium-linux-x64` &rarr; `lib/libpdfium.so` (plus Tauri WebKit/GTK dev packages:
    `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`)
  - **macOS (arm64):** `pdfium-mac-arm64` &rarr; `lib/libpdfium.dylib`
- Optional (for the golden test and scorers): [uv](https://docs.astral.sh/uv/) (scripts use only
  Python's standard library) and `bash` (Git Bash on Windows).

### Development

```bash
# Build the CLI
cargo build --release -p sift-cli

# Run the Tauri 3 + SolidJS 2 desktop app in development (hot reload)
cd app && bun install && bun run tauri dev

# Preview the UI alone in a browser on sample data (http://localhost:1430)
cd app && bun run dev
# Query params: ?demo=running|done|folder|setup  ?page=engine  ?theme=dark|light  ?motion=on
```

### Building installers & brand assets

Place the OS `pdfium` library together with `LICENSE` and `licenses/` from the `chromium/7891`
archive into `runtime/pdfium/`, then run from `app/`:

```bash
# Windows (NSIS .exe)
bun x tauri build --config src-tauri/tauri.release.conf.json

# Linux (.deb and .AppImage)
bun x tauri build --config src-tauri/tauri.release.linux.conf.json

# macOS (.dmg and .app)
bun x tauri build --config src-tauri/tauri.release.macos.conf.json
```

The [Release workflow](.github/workflows/release.yml) builds all three platforms on GitHub Actions
and attaches the installers with `.sha256` checksums. On Windows, `scripts\build-cuda.cmd` builds
the optional GPU layout binary (`sift-core/cuda`, requires CUDA toolkit 13.4 + MSVC) into
`target-cuda\`. App icons and `docs/brand/` SVGs are generated from a single source
(`app/src/lib/brand.ts`) via `bun scripts/gen-icons.ts`.

### Measuring quality

- `bash bench/golden/run.sh`: runs the 14/14 byte-identical golden suite (7 datasheets, with and
  without the LLM pass, replaying stored answers and layouts; [docs/GOLDEN.md](docs/GOLDEN.md)).
- `uv run --no-project python -I bench/score.py <pdf> sift=out.md marker=marker.md`: Scorecard v2 —
  scores any number of Markdown outputs against a PDF's text layer (words/lines recovered, reading
  order, invented words/numbers, errors per 1,000 PDF words).

---

## Contributing & security

Contributions, bug reports, and accuracy benchmarks are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, and include `sift doctor` output and logs from `<output>/.sift/logs/` when filing a [bug report](../../issues/new?template=bug_report.yml). For security vulnerabilities or release signature verification, see [SECURITY.md](SECURITY.md).

---

## Licenses

Sift's own code is licensed under **Apache-2.0** ([LICENSE](LICENSE)). Ported code keeps its
origin's terms ([NOTICE](NOTICE)): `surya`, `marker`, `pdftext`, `rf-detr` (Apache-2.0, Datalab /
Roboflow), Pillow's Lanczos resampling (MIT-CMU), and ZER0 / Handy (MIT).

Model weights are downloaded directly from their upstream repositories under their own licenses
(**Surya 2.5** and its layout model: Datalab's modified OpenRAIL-M; **Gemma 4 E2B / E4B**: Gemma
Terms of Use); using Sift implies accepting those licenses.
