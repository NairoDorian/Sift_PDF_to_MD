# Contributing to Sift

Thank you for your interest in contributing to **Sift**!

Before opening an issue or pull request, please read [AGENTS.md](AGENTS.md) and [MASTER_PLAN.md](MASTER_PLAN.md) — they document Sift's design constraints, module layout, and verification workflow.

## Core design principles

To keep Sift fast, verifiable, and maintainable, changes must respect these rules:

- **Two model families only:** **Surya 2.5** (plus its `rf-detr` layout model) and **Gemma 4** (`E2B` default or optional `E4B`, always `UD-Q4_K_XL`). We do not add extra OCR model backends, Q2 quantizations, or generic model hubs.
- **100% local conversion:** Converting a PDF must never make network calls or require API keys. Network requests happen only on explicit user actions (engine/model/app update checks and downloads).
- **Official `llama.cpp` builds only:** Engine management uses official `ggml-org/llama.cpp` releases without community patches or forks.
- **Accuracy first:** Changes between the PDF text layer and the final Markdown must keep the 14/14 byte-identical golden suite passing (`bash bench/golden/run.sh`), or update the golden baseline intentionally alongside measurements in [docs/LEARNINGS.md](docs/LEARNINGS.md).
- **User-chosen folders:** Never store models or engine binaries in hidden default/app-data folders (`settings.toml` only).
- **Plain language:** Keep UI text, error messages, and docs clear and free of unnecessary jargon.

## Development setup

1. **Prerequisites:**
   - [Rust](https://rustup.rs/) **1.99+** and [Bun](https://bun.sh/) **1.4+**
   - `pdfium` from [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) build **`chromium/7891`** placed in `runtime/pdfium/` (or set `SIFT_PDFIUM`)
   - On Linux: Tauri GTK/WebKit dev libraries (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`)
2. **Run checks before opening a PR:**
   ```bash
   bun scripts/precommit.ts          # fmt, clippy (warnings fail), unit tests, bindings, tsc, vite build
   ```
   If you modify anything between the PDF text layer and the Markdown output, also run the release build and golden suite (requires the reference PDFs listed in [docs/GOLDEN.md](docs/GOLDEN.md)):
   ```bash
   bun scripts/precommit.ts --full
   ```
3. **If you modify Tauri commands or IPC types** (`app/src-tauri/src/main.rs` or `ipc.rs`):
   Regenerate `app/src/lib/bindings.ts` before committing:
   ```bash
   SIFT_WRITE_BINDINGS=1 cargo test -p sift-app bindings_are_current
   ```
4. **If you change the desktop UI:**
   Run `cd app && bun run tauri dev` (or `bun run dev` for the browser mock preview) and walk every page you touched.

## Reporting bugs or suggesting features

- Use the [Bug Report](../../issues/new?template=bug_report.yml) template and include `sift doctor` output and logs when possible.
- Use the [Feature Request](../../issues/new?template=feature_request.yml) template for enhancements.
- For security issues, see [SECURITY.md](SECURITY.md).
