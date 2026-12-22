#!/usr/bin/env bash
set -euo pipefail

bundle="${1:-dmg}"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

case "$bundle" in
  dmg|nsis) ;;
  *) echo "usage: $0 [dmg|nsis]" >&2; exit 2 ;;
esac

command -v node >/dev/null || { echo "Node.js is required" >&2; exit 1; }
command -v pnpm >/dev/null || { echo "pnpm is required to bundle the desktop app" >&2; exit 1; }

bash "$repo/scripts/check-main-ancestry.sh"

pnpm --dir "$repo" install --frozen-lockfile
pnpm --dir "$repo" exec tauri build --bundles "$bundle"
