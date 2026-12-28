# Mutube

A minimal, themeable music player for Linux, written in Rust. Local library plus YouTube, with cover art, playlists,
equaliser, visualiser, lyrics, scrobbling (Last.fm, ListenBrainz), Discord presence and full MPRIS support.

It runs on **Wayland and X11** and is meant for **any Arch Linux desktop**: GNOME, KDE Plasma, Xfce, Cinnamon, MATE,
LXQt, Budgie, and tiling setups such as Hyprland, sway, niri, i3 and river. It picks the right window frame for
each (a normal title bar on regular desktops, none on tiling compositors), and media keys, shell media widgets and
`playerctl` work everywhere through MPRIS.

> Developed and tested on Hyprland with the Noctalia shell. Other desktops are expected to work but are less tested:
> if something misbehaves on yours, please open an issue.

## Install (Arch Linux)

**As a package (recommended):**

    cd packaging/arch
    makepkg -si

**Or straight from the source tree, for your user only (no root):**

    sudo pacman -S --needed rust pkgconf alsa-lib base-devel
    ./install.sh

`install.sh` warns about anything missing and never edits your own configuration. Remove it with `./uninstall.sh`.

### Runtime requirements

| Package | Needed for |
|---|---|
| `alsa-lib` (+ `pipewire-alsa` or `pulseaudio-alsa` for sound) | playback |
| `ffmpeg` | YouTube streaming, extra formats |
| `yt-dlp` | YouTube search and playback (Settings can also download its own up-to-date copy) |
| `deno` (or `nodejs`) | **YouTube now requires a JavaScript runtime**; without one yt-dlp fails with "Sign in to confirm you're not a bot" |
| `wl-clipboard` | copy/paste with other apps on Wayland (not needed on GNOME or X11) |
| `libnotify`, `jq` | optional `mutube-notify` |

    sudo pacman -S --needed ffmpeg yt-dlp deno wl-clipboard

## Four looks

Mutube has four looks. Switch with the **L** key (cycles through them), Settings > Look & motion, the Ctrl+K palette
("Look: ..."), or start with `MUTUBE_UI=classic|terminal|boxed|original mutube`.

| Look | What it is |
|---|---|
| **Classic player** | stacked player / equaliser / playlist windows and a library window, steel chrome and LED green |
| **Terminal** | electric-blue boxes with labelled borders, neon glow, a mini sidebar and a boot log |
| **Boxed cards** | Mutube's panels as separate cards with gaps |
| **Original** | Mutube's panels edge to edge with divider lines |

Each look keeps its own colours: change the accent in one and it is still there when you come back. Your theme from
before the classic look existed is saved as `before-classic` in Settings > Themes.

## Look

The default look is a classic 90s player: a main window (LED time, scrolling title, 19-bar spectrum, seek and
volume, transport), a 10-band equaliser with a response curve and presets, a playlist editor with its own scrollbar,
and a media-library window that holds the pages (Library, Albums, Artists, YouTube, Playlists, Preferences and a
Now Playing page with the cover and lyrics). Everything is drawn in bevelled steel chrome with striped title bars.

* **Main window:** click the time for time left, click or drag the seek bar (the seek happens on release), the
  volume bar turns from green to red as it rises. The eject button rescans the library. `EQ`, `PL` and `ML`
  show or hide the other windows; the roll-up button (or a double click on a title bar) collapses a window.
* **Playlist:** double-click plays, click / Ctrl+click / Shift+click selects, `Del` removes, `+ADD` jumps to the
  library, `MISC` clears, shuffles what comes next, saves the list or toggles autoplay.
* **Equaliser:** `ON`, `AUTO` (volume levelling), `PRESETS`; double-click a slider to reset it.
* **Sizes and colours:** Settings > Look & motion picks the pixel size (auto, 1x, 2x, 3x). The LED colour is the
  accent colour (LED Green, LED Amber and LED Cyan are included).
* **Switching looks:** see *Four looks* below.

The other look is the electric-blue terminal style (labelled borders, neon glow, mini sidebar, boot log). Monospace
text everywhere uses JetBrains Mono, DM Mono or Monocraft when installed.

## Layout

By default every section (sidebar, library, now-playing panel, player bar) is its own bordered card with a gap
around it. Prefer the classic edge-to-edge look with divider lines? Untick **Boxed layout** in Settings > Look & motion.

## Desktop notes

* **GNOME / KDE / Xfce / Cinnamon / MATE ...**: nothing to configure. Media keys work through MPRIS, and the window
  gets a normal title bar. Set `MUTUBE_DECORATIONS=0` if you do not want one.
* **Hyprland**: `install.sh` writes `~/.config/hypr/mutube.lua` (Lua config) or `mutube.conf` (hyprlang) and prints
  the one line that loads it. It floats the window and adds `SUPER+ALT` transport binds. An optional scratchpad
  (`mutube-scratch`) is described inside the snippet.
* **sway / i3**: copy what you want from `contrib/sway/mutube.conf` (window rule and key binds).
* **niri, river, bspwm, ...**: no title bar is drawn; use your compositor's window rules to float the window if you
  like. `MUTUBE_MIN_SIZE=900x560 mutube` lets it sit in a half-screen tile.

## YouTube troubleshooting

**"Sign in to confirm you're not a bot"** (the login check) is almost always one of these:

1. **No JavaScript runtime.** Install one: `sudo pacman -S deno`, then restart Mutube. The sidebar shows a
   `js runtime` indicator.
2. **yt-dlp is out of date.** YouTube changes constantly. Settings > YouTube > **Update yt-dlp** downloads the
   official build into `~/.local/share/mutube/bin` (no root) and uses it from then on. Mutube also does this once
   automatically the first time it sees the login check.
3. **IPv6.** YouTube distrusts many IPv6 addresses. **Force IPv4** (on by default) fixes this for most people.
4. **Still blocked?** *Extra yt-dlp arguments* lets you add anything, for example
   `--cookies-from-browser firefox` or `--extractor-args "youtube:player_client=tv"`.

## Cover art

* **Local files**: the embedded picture (front cover preferred), else an image in the album folder
  (`cover.jpg`, `folder.png`, `front.jpg`, `albumart*.jpg`, ...; also one folder up for `CD1/CD2` layouts).
* **YouTube**: downloaded with retries, a second image host and an IPv4 fallback, so a slow or flaky network no
  longer leaves a cover blank for the whole session.

## Scrobbling and Discord

Settings > *Scrobbling & Presence*: paste a ListenBrainz token, connect Last.fm (API key + secret from
last.fm/api/account/create, then your login, which is not stored), and enter a Discord application ID.

## Works while hidden

Mutube keeps responding when its window is on another workspace or a scratchpad, where compositors stop sending
frames. Play, pause, next, previous and seeking from a shell media widget, media keys, `playerctl` or the CLI all work
without bringing the window up. A background fallback keeps the widget's track, play state, cover and position
correct meanwhile. Seeking inside a streamed YouTube track while hidden reconnects the stream, so it takes a second or
two.

## CLI

    mutube --toggle | --play | --pause | --stop | --next | --prev
    mutube --vol 60 | --vol +5 | --vol -5
    mutube --seek 90 | --seek +10 | --seek -10
    mutube --shuffle | --repeat | --like | --viz
    mutube --status --format "{artist} - {title}"
    mutube --watch          live JSON events (state and spectrum bars)
    mutube --watch-state    live JSON events, state only (cheap; no spectrum bars)
    mutube --waybar         one status-bar JSON object per change (return-type: json)

## Helpers

* `mutube-notify`: track-change notifications with cover art. Needs `jq` and `libnotify`. Start it from your
  session, for example `exec-once = mutube-notify` (Hyprland), `exec mutube-notify` (sway / i3), or as a GNOME / KDE
  autostart entry.
* `mutube-scratch` (Hyprland): optional scratchpad on a special workspace.

## Status bars

`mutube --waybar` prints JSON for any bar that reads it (CSS classes `playing`, `paused`, `stopped`). Waybar:

    "custom/mutube": {
        "exec": "mutube --waybar",
        "return-type": "json",
        "restart-interval": 3,
        "on-click": "mutube --toggle",
        "on-click-right": "mutube --next",
        "on-scroll-up": "mutube --vol +5",
        "on-scroll-down": "mutube --vol -5",
        "max-length": 48
    }

Shells with a built-in MPRIS widget (GNOME, KDE, Noctalia and others) need no setup: Mutube publishes title,
artist, album, cover, duration and a live position. `$XDG_RUNTIME_DIR/mutube/now.json` always holds the current
track, cover path and accent colour, if you want a script to follow it.

## Environment variables

| Variable | Effect |
|---|---|
| `MUTUBE_DEBUG=1` | print media-key, MPRIS, clipboard and hidden-window activity to the terminal |
| `MUTUBE_MIN_SIZE=900x560` | lower the minimum window size (half-screen tiles) |
| `MUTUBE_DECORATIONS=0` or `1` | force the title bar off or on |
| `MUTUBE_NO_WL_CLIPBOARD=1` | do not use `wl-copy` / `wl-paste` |
| `MUTUBE_YTDLP=/path/to/yt-dlp` | use this yt-dlp binary |

Settings and playlists live in `~/.config/mutube`, caches in `~/.cache/mutube`, kept songs in
`~/.local/share/mutube`.
