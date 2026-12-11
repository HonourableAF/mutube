#!/usr/bin/env bash
# Remove Mutube (leaves your config, playlists and caches alone).
set -euo pipefail
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"

rm -fv "$HOME/.local/bin/mutube" \
       "$HOME/.local/bin/mutube-scratch" \
       "$HOME/.local/bin/mutube-notify" \
       "$HOME/.local/share/applications/mutube.desktop" \
       "$HOME/.local/share/icons/hicolor/scalable/apps/mutube.svg" \
       "$HYPR_DIR/mutube.lua" "$HYPR_DIR/mutube.conf" "$HYPR_DIR/mutube.lua.new" "$HYPR_DIR/mutube.conf.new"

command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true

echo "Removed. If you added the dofile(...) / source = ... line for mutube to your Hyprland config, delete it too."
echo "Config/playlists are still in ~/.config/mutube and caches in ~/.cache/mutube."
