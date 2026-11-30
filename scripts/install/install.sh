#!/usr/bin/env sh
# One-line installer helper for Sift on Linux (x64 AppImage) and macOS (Apple Silicon .dmg).
# Usage: curl -fsSL https://raw.githubusercontent.com/NairoDorian/Sift_PDF_to_MD/main/scripts/install/install.sh | sh
set -eu

REPO="NairoDorian/Sift_PDF_to_MD"
LANE="${SIFT_LANE:-${SIFT_CHANNEL:-release}}"
case "$LANE" in
  release|stable) LANE="release" ;;
  *) LANE="dev" ;;
esac

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS:$ARCH" in
  Linux:x86_64)  TARGET="linux-x64-appimage" ;;
  Darwin:arm64)  TARGET="macos-arm64-dmg" ;;
  *)
    echo "Unsupported platform: $OS $ARCH. See https://github.com/$REPO/releases" >&2
    exit 1
    ;;
esac

if ! command -v curl >/dev/null 2>&1; then
  echo "curl is required." >&2
  exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "python3 is required to parse sift-release.json." >&2
  exit 1
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

echo "Checking GitHub Releases for Sift ($LANE lane, $TARGET)..."
API_URL="https://api.github.com/repos/$REPO/releases?per_page=20"
RELEASES_JSON="$WORK/releases.json"
curl -fsSL -H "User-Agent: sift-install-script" -H "Accept: application/vnd.github+json" "$API_URL" -o "$RELEASES_JSON"

MANIFEST_URL="$(python3 - "$RELEASES_JSON" "$LANE" <<'PY'
import json, sys
releases = json.load(open(sys.argv[1]))
lane = sys.argv[2]
for r in releases:
    if r.get("draft"):
        continue
    if lane == "release" and (r.get("prerelease") or "-" in r.get("tag_name", "")):
        continue
    for a in r.get("assets", []):
        if a.get("name") == "sift-release.json":
            print(a["browser_download_url"])
            sys.exit(0)
sys.exit(1)
PY
)" || { echo "No release with sift-release.json found on $LANE lane." >&2; exit 1; }

MANIFEST_JSON="$WORK/sift-release.json"
curl -fsSL -H "User-Agent: sift-install-script" "$MANIFEST_URL" -o "$MANIFEST_JSON"

eval "$(python3 - "$MANIFEST_JSON" "$TARGET" <<'PY'
import json, shlex, sys
m = json.load(open(sys.argv[1]))
target = sys.argv[2]
for a in m.get("assets", []):
    if a.get("target") == target:
        print("VER=" + shlex.quote(m["version"]))
        print("FILE=" + shlex.quote(a["file"]))
        print("URL=" + shlex.quote(a["url"]))
        print("SHA=" + shlex.quote(a["sha256"].lower()))
        sys.exit(0)
sys.exit(1)
PY
)" || { echo "No $TARGET asset found in release manifest." >&2; exit 1; }

OUT="$WORK/$FILE"
echo "Downloading Sift v$VER ($FILE)..."
curl -fsSL -H "User-Agent: sift-install-script" "$URL" -o "$OUT"

echo "Verifying SHA-256 checksum..."
if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL="$(sha256sum "$OUT" | awk '{print tolower($1)}')"
else
  ACTUAL="$(shasum -a 256 "$OUT" | awk '{print tolower($1)}')"
fi
if [ "$ACTUAL" != "$SHA" ]; then
  echo "SHA-256 mismatch: expected $SHA, got $ACTUAL" >&2
  exit 1
fi

if [ "$TARGET" = "linux-x64-appimage" ]; then
  DEST_DIR="$HOME/.local/bin"
  mkdir -p "$DEST_DIR"
  cp "$OUT" "$DEST_DIR/sift"
  chmod +x "$DEST_DIR/sift"
  echo "Installed Sift v$VER to $DEST_DIR/sift"
  echo "Run: $DEST_DIR/sift"
else
  DEST="$HOME/Downloads/$FILE"
  cp "$OUT" "$DEST"
  echo "Verified Sift v$VER saved to $DEST"
  echo "Open it and drag Sift into Applications: open \"$DEST\""
fi
