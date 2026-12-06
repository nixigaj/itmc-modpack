#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ $# -ne 1 ]]; then
  echo "Usage: $0 <version>   (e.g. $0 0.1.0)" >&2
  exit 1
fi

RAW_VER="$1"
VER="${RAW_VER#v}"

if [[ ! "$VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-.][A-Za-z0-9.]+)?$ ]]; then
  echo "Error: invalid version '$RAW_VER' (expected semver like 0.1.0)" >&2
  exit 1
fi

for cmd in git gh python3; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "Error: '$cmd' is required on PATH." >&2
    exit 1
  fi
done

if ! gh auth status >/dev/null 2>&1; then
  echo "Error: gh CLI is not authenticated. Run 'gh auth login' first." >&2
  exit 1
fi

if git rev-parse -q --verify "refs/tags/$VER" >/dev/null; then
  echo "Error: git tag '$VER' already exists." >&2
  exit 1
fi

echo "==> Updating VERSION and Containerfile to $VER"
printf '%s\n' "$VER" > VERSION
sed -i -E "s|^ARG VERSION=.*|ARG VERSION=${VER}|" Containerfile
sed -i -E "s|^\tmodpackVersion = \".*\"|\tmodpackVersion = \"${VER}\"|" overrides/common/config/bcc-common.toml

echo "==> Building native PrismLauncher client .zip for v$VER"
python3 scripts/build.py client

CLIENT_ZIP="dist/itmc-atm10-${VER}-prism.zip"
if [[ ! -f "$CLIENT_ZIP" ]]; then
  echo "Error: expected client zip not found at $CLIENT_ZIP" >&2
  exit 1
fi

SHA_FILE="${CLIENT_ZIP}.sha256"
sha256sum "$CLIENT_ZIP" > "$SHA_FILE"

echo "==> Committing version bump, tagging $VER, and pushing"
git add VERSION Containerfile overrides/common/config/bcc-common.toml
if ! git diff --cached --quiet; then
  git commit -m "Release $VER"
fi
git tag -a "$VER" -m "Release $VER"
git push -u origin HEAD
git push origin "$VER"

echo "==> Publishing GitHub Release v$VER with PrismLauncher client pack"
gh release create "$VER" \
  "$CLIENT_ZIP" \
  "$SHA_FILE" \
  --title "ITMC ATM10 v${VER}" \
  --generate-notes

echo "==> Done! GitHub Actions is now building ghcr.io/nixigaj/itmc-modpack:${VER} (and :latest)."
