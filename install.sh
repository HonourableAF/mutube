#!/usr/bin/env bash
# Build Mutube and install it as a desktop app for the current user (no root needed).
set -euo pipefail
cd "$(dirname "$0")"

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"

echo "==> Building release binary"
cargo build --release

echo "==> Installing"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 target/release/mutube "$BIN_DIR/mutube"
install -m 644 assets/mutube.svg "$ICON_DIR/mutube.svg"

# Use absolute paths so the launcher works even if ~/.local/bin is not on the desktop's PATH
sed "s|^Exec=mutube|Exec=$BIN_DIR/mutube|" mutube.desktop > "$APP_DIR/mutube.desktop"
chmod 644 "$APP_DIR/mutube.desktop"

echo "==> Refreshing desktop caches"
command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" || true
command -v gtk-update-icon-cache   >/dev/null && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" || true
command -v kbuildsycoca6           >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true

echo
echo "Done. Mutube is now in your app launcher (search \"Mutube\")."
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Note: $BIN_DIR is not in your PATH. For the CLI (mutube --toggle etc.) in fish run:"
     echo "  fish_add_path $BIN_DIR" ;;
esac
