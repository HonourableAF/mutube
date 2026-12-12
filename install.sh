#!/usr/bin/env bash
# Build Mutube and install it for the current user (no root needed). Made for Hyprland on Arch/EndeavourOS,
# but nothing here is Hyprland-only: the Hyprland snippet is only written when Hyprland is detected.
set -euo pipefail
cd "$(dirname "$0")"

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"

say()  { printf '==> %s\n' "$*"; }
warn() { printf '!!  %s\n' "$*" >&2; }

# ---- build dependencies ------------------------------------------------------------------------------------------
missing=()
command -v cargo      >/dev/null || missing+=("rust")
command -v pkg-config >/dev/null || missing+=("pkgconf")
pkg-config --exists alsa 2>/dev/null || missing+=("alsa-lib")
command -v cc         >/dev/null || missing+=("base-devel")
if [ "${#missing[@]}" -gt 0 ]; then
    warn "Missing build dependencies: ${missing[*]}"
    warn "On Arch / EndeavourOS:  sudo pacman -S --needed ${missing[*]}"
    exit 1
fi

# ---- runtime tools (optional, but YouTube and some formats need them) --------------------------------------------
command -v ffmpeg >/dev/null || warn "ffmpeg not found - YouTube playback and some formats need it:  sudo pacman -S ffmpeg"
command -v yt-dlp >/dev/null || warn "yt-dlp not found - YouTube needs it:  sudo pacman -S yt-dlp"
command -v wl-copy >/dev/null || warn "wl-clipboard not found - copy/paste to and from other apps needs it:  sudo pacman -S wl-clipboard"
command -v jq     >/dev/null || warn "jq not found - only needed for contrib/bin/mutube-notify:  sudo pacman -S jq"

say "Building release binary"
cargo build --release

say "Installing"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 target/release/mutube "$BIN_DIR/mutube"
install -m 755 contrib/bin/mutube-scratch "$BIN_DIR/mutube-scratch"
install -m 755 contrib/bin/mutube-notify  "$BIN_DIR/mutube-notify"
install -m 644 assets/mutube.svg "$ICON_DIR/mutube.svg"

# Use absolute paths so the launcher works even if ~/.local/bin is not on the compositor's PATH
sed "s|^Exec=mutube|Exec=$BIN_DIR/mutube|" mutube.desktop > "$APP_DIR/mutube.desktop"
chmod 644 "$APP_DIR/mutube.desktop"

say "Refreshing desktop caches"
command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" || true
command -v gtk-update-icon-cache   >/dev/null && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" || true

# ---- Hyprland snippet (never edits your own config) -------------------------------------------------------------
if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] || [ -d "$HYPR_DIR" ]; then
    mkdir -p "$HYPR_DIR"
    if [ -f "$HYPR_DIR/hyprland.lua" ]; then
        kind=lua;  load='dofile(os.getenv("HOME") .. "/.config/hypr/mutube.lua")'
    else
        kind=conf; load='source = ~/.config/hypr/mutube.conf'
    fi
    dest="$HYPR_DIR/mutube.$kind"
    if [ -e "$dest" ] && ! cmp -s "contrib/hypr/mutube.$kind" "$dest"; then
        dest="$dest.new"
        warn "$HYPR_DIR/mutube.$kind already exists and differs - wrote the new one to $dest instead"
    fi
    install -m 644 "contrib/hypr/mutube.$kind" "$dest"
    say "Hyprland snippet written to $dest"
    echo "    Add this line to your Hyprland config to load it:"
    echo "        $load"
fi

echo
echo "Done. Mutube is now in your launcher (search \"Mutube\")."
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Note: $BIN_DIR is not in your PATH. For the CLI (mutube --toggle etc.):"
     echo "  fish:  fish_add_path $BIN_DIR"
     echo "  bash/zsh:  export PATH=\"$BIN_DIR:\$PATH\"" ;;
esac
