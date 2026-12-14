#!/usr/bin/env bash
# Build Mutube and install it for the current user (no root needed).
# Works on any Arch Linux desktop - GNOME, KDE Plasma, Xfce, Cinnamon, MATE, i3, sway, Hyprland, niri ... - on
# Wayland or X11. Prefer a proper package? See packaging/arch/PKGBUILD  (cd packaging/arch && makepkg -si).
set -euo pipefail
cd "$(dirname "$0")"

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
DESKTOP_NAME="$(printf '%s' "${XDG_CURRENT_DESKTOP:-}" | tr '[:upper:]' '[:lower:]')"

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
    warn "Install them with:  sudo pacman -S --needed ${missing[*]}"
    exit 1
fi

# ---- runtime tools (optional, but YouTube needs the first three) -------------------------------------------------
command -v ffmpeg >/dev/null || warn "ffmpeg not found - YouTube streaming and some formats need it:  sudo pacman -S ffmpeg"
command -v yt-dlp >/dev/null || warn "yt-dlp not found - YouTube needs it:  sudo pacman -S yt-dlp   (or use Settings > Update yt-dlp inside Mutube)"
if ! command -v deno >/dev/null && ! command -v node >/dev/null && ! command -v bun >/dev/null && ! command -v qjs >/dev/null; then
    warn "no JavaScript runtime found - YouTube now requires one (otherwise: \"Sign in to confirm you're not a bot\"):  sudo pacman -S deno"
fi
if [ -n "${WAYLAND_DISPLAY:-}" ] && [[ "$DESKTOP_NAME" != *gnome* ]] && ! command -v wl-copy >/dev/null; then
    warn "wl-clipboard not found - copy/paste with other apps needs it on Wayland:  sudo pacman -S wl-clipboard"
fi
command -v jq >/dev/null || warn "jq not found - only needed for the optional mutube-notify helper:  sudo pacman -S jq libnotify"

say "Building release binary"
cargo build --release

say "Installing"
mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"
install -m 755 target/release/mutube "$BIN_DIR/mutube"
install -m 755 contrib/bin/mutube-notify "$BIN_DIR/mutube-notify"
install -m 644 assets/mutube.svg "$ICON_DIR/mutube.svg"

# Absolute path, so the launcher works even where ~/.local/bin is not on the desktop session's PATH
sed "s|^Exec=mutube|Exec=$BIN_DIR/mutube|" mutube.desktop > "$APP_DIR/mutube.desktop"
chmod 644 "$APP_DIR/mutube.desktop"

say "Refreshing desktop caches"
command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" || true
command -v gtk-update-icon-cache   >/dev/null && gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" || true

# ---- compositor-specific extras (never edits your own config) -----------------------------------------------------
if [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] || [ -d "$HYPR_DIR" ]; then
    install -m 755 contrib/hypr/mutube-scratch "$BIN_DIR/mutube-scratch"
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
if [ -n "${SWAYSOCK:-}" ] || [ -n "${I3SOCK:-}" ] || [[ "$DESKTOP_NAME" == *sway* ]] || [[ "$DESKTOP_NAME" == *i3* ]]; then
    say "sway / i3: window rule and key binds to copy into your config are in $(pwd)/contrib/sway/mutube.conf"
fi

echo
echo "Done. Mutube is now in your application launcher (search \"Mutube\"), or run:  mutube"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Note: $BIN_DIR is not in your PATH. For the command line (mutube --toggle ...):"
     echo "  bash/zsh:  export PATH=\"$BIN_DIR:\$PATH\""
     echo "  fish:      fish_add_path $BIN_DIR" ;;
esac
