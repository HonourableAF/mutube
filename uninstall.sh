#!/usr/bin/env bash
# Remove the Mutube desktop app (leaves your config and library cache alone).
set -euo pipefail

rm -fv "$HOME/.local/bin/mutube" \
       "$HOME/.local/share/applications/mutube.desktop" \
       "$HOME/.local/share/icons/hicolor/scalable/apps/mutube.svg"

command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
command -v kbuildsycoca6           >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true

echo "Removed. Config/playlists are still in ~/.config/mutube and caches in ~/.cache/mutube."
