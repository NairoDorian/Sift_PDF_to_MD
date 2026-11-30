# Security Policy

## Supported Versions

Security fixes are provided for the latest stable release (`1.0.x`) on the **Releases** lane.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (such as path traversal in archive extraction, command/IPC injection, updater signature bypasses, or PDFium/parser memory safety bugs).

Instead, please report them privately through **GitHub Security Advisories** (**Security → Advisories → Report a vulnerability** on this repository).

When reporting, please include:
- A description of the vulnerability and its potential impact
- Steps to reproduce or a minimal proof of concept
- Affected version(s) and platform(s)

## Verifying Official Releases

Every official release artifact (`.exe`, `.zip`, `.deb`, `.AppImage`, `.dmg`) and `sift-release.json` is:
1. Signed with **Minisign (Ed25519)** using public key ID `AC1428C2C05F94EE` (committed in [`crates/sift-core/release-key.pub`](crates/sift-core/release-key.pub)):
   ```bash
   minisign -Vm <artifact> -p crates/sift-core/release-key.pub
   ```
2. Attested via **GitHub Build Provenance Attestations** (SLSA):
   ```bash
   gh attestation verify <artifact> --repo NairoDorian/Sift_PDF_to_MD
   ```

Sift's in-app self-updater (`sift update`) enforces both SHA-256 checksums and Minisign Ed25519 signatures (including signed filename and version binding) before extracting or swapping any binary.
