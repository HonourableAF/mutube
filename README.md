# Mutube

**A sharp, themeable music player in pure Rust.** Your local library and YouTube in one queue, with artwork everywhere, a command palette, and hooks for your desktop rice.

Built with [egui](https://github.com/emilk/egui) / eframe. One binary, no web runtime, no account.

<!-- Add a screenshot: save it as assets/screenshot.png and uncomment the next line
![Mutube](assets/screenshot.png)
-->

Inspired by [anhsirk0/beatalvi](https://codeberg.org/anhsirk0/beatalvi), but it plays your **local files and YouTube**.

---

## Contents

- [Install](#install)
- [Features](#features)
- [Keyboard](#keyboard)
- [Themes](#themes)
- [Control it from your rice](#control-it-from-your-rice)
- [Setting up integrations](#setting-up-integrations)
- [Where things live](#where-things-live)
- [How it is built](#how-it-is-built)
- [Development](#development)
- [Why Mutube](#why-mutube)

---

## Install

A step-by-step guide for **EndeavourOS / Arch** (the commands are for the fish shell, and also work in bash unless noted). Other distros: see [other distros](#other-distros) below.

### 1. Install the requirements

```fish
sudo pacman -S --needed git rust alsa-lib yt-dlp ffmpeg noto-fonts noto-fonts-cjk
```

- `rust` and `alsa-lib` are needed to build and play audio.
- `yt-dlp` and `ffmpeg` are only needed for YouTube. Skip them if you only play local files.
- The Noto fonts make Bengali, Hindi and CJK titles render instead of showing boxes.

If the build later complains that your Rust is too old, update it (`rustup update`, or update the `rust` package).

### 2. Download Mutube

**Option A: git clone (recommended, easy to update later)**

```fish
cd ~/Projects          # or any folder you like
git clone https://github.com/HonourableAF/mutube.git
cd mutube
```

**Option B: download the zip**

1. Download [main.zip](https://github.com/HonourableAF/mutube/archive/refs/heads/main.zip).
2. Unzip it and open a terminal in the unzipped folder:

```fish
cd ~/Downloads
unzip main.zip
cd mutube-main
```

You should now be in the folder that contains `install.sh`, `Cargo.toml` and `src/`. Check with `ls`.

### 3. Try it without installing

```fish
cargo run --release
```

The first build takes a few minutes. Later runs start instantly.

### 4. Install it as an app (optional)

This puts Mutube in your app launcher so you can start it like any other program.

```fish
chmod +x install.sh uninstall.sh     # makes the scripts runnable (needed if they came from a zip)
./install.sh
```

What `install.sh` does (no root or `sudo` needed):

1. Builds the release version.
2. Copies the program to `~/.local/bin/mutube`.
3. Installs the icon and a launcher entry, with Play/Pause, Next and Previous in the right-click menu.

When it finishes, press your launcher key and search for **Mutube**. You can also start it from a terminal:

```fish
mutube
```

If the terminal says `command not found`, `~/.local/bin` isn't in your PATH. Add it once and open a new terminal:

```fish
fish_add_path ~/.local/bin                                  # fish
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc    # bash
```

### 5. First run

1. Mutube scans `~/Music` by default. To add other folders, open **Settings** (key `8`), go to **Music folders**, type the path and press **Add**.
2. Press **Rescan** if you add files later.
3. Open the **YouTube** tab (key `4`) to search and stream.
4. Press `Ctrl+K` for the command palette, or see [Keyboard](#keyboard) for all shortcuts.

### Update

```fish
cd ~/Projects/mutube      # wherever you cloned it
git pull
./install.sh              # rebuilds and reinstalls
```

If you used the zip, download the new zip and run `./install.sh` again from the new folder. Your settings and playlists are kept.

### Uninstall

```fish
cd ~/Projects/mutube
./uninstall.sh
```

This removes the program, icon and launcher entry. Your settings and caches stay in `~/.config/mutube` and `~/.cache/mutube`. Delete them too if you want a completely clean removal:

```fish
rm -rf ~/.config/mutube ~/.cache/mutube
```

### Prebuilt binary

If a prebuilt Linux (x86_64) binary is published on the [Releases page](https://github.com/HonourableAF/mutube/releases), you can skip the build:

```fish
tar xzf mutube-linux-x86_64.tar.gz
./mutube
```

You still need `alsa-lib`, and `yt-dlp` and `ffmpeg` for YouTube (step 1).

### Other distros

Install the same things with your package manager, plus a recent Rust from [rustup.rs](https://rustup.rs):

- **Debian / Ubuntu:** `sudo apt install git build-essential pkg-config libasound2-dev yt-dlp ffmpeg fonts-noto-core fonts-noto-cjk`
- **Fedora:** `sudo dnf install git gcc pkg-config alsa-lib-devel yt-dlp ffmpeg google-noto-sans-cjk-fonts`

Then follow steps 2 to 5 as above.

Local files: mp3, flac, ogg, wav, m4a / aac / alac. Works on Wayland and X11.

---

## Features

### Library and browsing

- **Library, Albums, Artists, YouTube, Playlists, Queue, Sound, Settings** as eight tabs.
- **Fuzzy multi-field search**: typing `ndrv` finds *Neon Drive*.
- Parallel, incremental scanning of your music folders, with a cached library for instant startup.
- Virtualized lists, skeleton loaders and a sticky group header, so large libraries stay smooth.
- Thumbnails everywhere, for local covers and YouTube results alike.

### Playback

- **Gapless playback**: the next track is queued on the same sink before the current one ends.
- Optional **crossfade** (0 to 12 s).
- **Sleep timer** with a 30 second fade-out.
- Buffering indicator, shuffle, repeat (off / all / one) and an **autoplay radio** that never repeats recent songs.
- Auto-advance runs on a background thread, so it keeps working when the window is on another workspace.

### YouTube

- **Streams instead of downloading**: yt-dlp fetches the audio and pipes it into ffmpeg, which decodes it live. Without ffmpeg it falls back to downloading each track first.
- While streaming, the track is also saved to the cache, so once saved, seeking in it is instant.
- **Fast seeking** on uncached streams: Mutube resolves a direct audio URL and lets ffmpeg use range requests, falling back to restarting the pipe. Rapid arrow-key seeks are coalesced into one jump, and the old audio keeps playing until the new position is ready.
- **Keep offline** with download progress: kept songs are never cleared and play without a network.
- Audio quality (Best / Balanced / Data saver), cache size limit, and optional browser cookies for yt-dlp.
- Optional **Invidious** or **Piped** backend for search, radio and streaming without yt-dlp (ffmpeg is still required).

### Now Playing

- Big cover with a glow, a status tag (NOW PLAYING / PAUSED / IDLE) and a live visualizer.
- A palette pulled from the artwork (hue histogram, dominant plus secondary colour) drives the whole accent.
- **Up next** queue with drag-to-reorder and *Clear upcoming*.
- Synced **lyrics** from [LRCLIB](https://lrclib.net), where clicking a line seeks to it.
- **Visualizer**: Spectrum, Bars, Mirror, LED, Glow, Circle, Waveform and Particles, plus a fullscreen mode.
- The cover and transport buttons pulse with the beat.

### Sound

- **10-band equalizer** with 8 presets and a live response curve.
- **Automatic volume levelling**, so loud and quiet songs sit at a similar level.

### Command palette (`Ctrl+K`)

- Fuzzy search across songs, albums, artists and playlists, with an inline cover and tracklist preview.
- Prefixes: `>` commands, `@` artists, `#` albums, `/` YouTube.
- Recent songs, `Shift+Enter` to add to the queue, `Alt+Enter` to play next, `Ctrl+N` / `Ctrl+P` to move.
- Actions such as *Radio from current song*, *Clear upcoming*, *Keep offline* and sleep timers.

### Integrations

- **MPRIS**: media keys, the KDE media widget and `playerctl` work.
- **ListenBrainz** and **Last.fm** scrobbling.
- **Discord Rich Presence**.
- A local control socket and a now-playing JSON file for status bars and scripts (see below).

### Responsive layout

The side panel narrows, then hides, in small windows. Toolbars wrap and long titles end in an ellipsis.

---

## Keyboard

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `N` / `P` | Next / previous |
| `←` / `→` | Seek 5 s |
| `↑` / `↓` | Volume |
| `S` / `R` | Shuffle / repeat |
| `V` | Toggle side panel |
| `Z` | Visualizer on / off |
| `C` | Cycle visualizer style |
| `F` | Fullscreen visualizer (`Esc` exits, `←` / `→` change style) |
| `/` | Search |
| `Ctrl+K` | Command palette |
| `1`–`8` | Jump to a tab (the numbers in the sidebar) |

---

## Themes

Mutube is sharp by design: every corner is square, and no setting changes that. Everything else is yours to change, live.

- **17 presets**: Mutube Night, Ink, Sakura Night, Nord, Gruvbox Dark, Catppuccin Mocha, Dracula, Tokyo Night, Rose Pine, Everforest, Solarized Dark, Brutal Dark, OLED Black, Brutal Light, Paper, Catppuccin Latte, Gruvbox Light.
- **Layered surfaces**: each dark preset is normalised so the background is the darkest layer, panels sit one step lighter, and hover / selected states one step above that. Borders stay quiet.
- **Accent**: pick from 10 colours, choose any custom colour, or let it **follow the current artwork** and glide between covers.
- Custom colours for background, surfaces, text, muted text and border; border thickness, hard shadow, font scale and an optional monospace UI font.
- Glass panels over a blurred copy of the cover, backdrop and animations, each switchable.
- **Theme preview cards** are miniature versions of the real UI, so you see the result before you pick it.
- **Export and import** themes as JSON (`~/.config/mutube/themes/`), with saved themes shown as cards.

---

## Control it from your rice

Mutube writes `$XDG_RUNTIME_DIR/mutube/now.json` and listens on `$XDG_RUNTIME_DIR/mutube/ctl.sock`.

```fish
mutube --toggle | --next | --prev | --stop | --shuffle | --repeat | --like | --viz
mutube --play | --pause
mutube --vol 60        # or +5 / -5
mutube --seek +10      # or -10 / 90
mutube --status        # JSON
mutube --status --format "{artist} - {title}  {pos}/{dur}"   # waybar-friendly
mutube --watch         # live JSON events: state changes + spectrum bars (~30 fps)
```

`now.json` contains: state, title, artist, album, duration, position, source, uid, **accent** (`#rrggbb`, follows the artwork), **cover** (file path), volume, shuffle, repeat, autoplay, queue, equalizer and levelling.

Example Waybar module:

```json
"custom/mutube": {
  "exec": "mutube --status --format '{artist} - {title}'",
  "interval": 2,
  "on-click": "mutube --toggle"
}
```

Because the accent and cover path are exposed, your bar, launcher or glow overlay can match whatever is playing.

---

## Setting up integrations

Everything is under **Settings → Scrobbling & Presence**.

- **ListenBrainz**: paste your user token from [listenbrainz.org/settings](https://listenbrainz.org/settings).
- **Last.fm**: create a free API account at last.fm/api/account/create, enter the key and secret, and log in once. The password is not stored; only the session key is.
- **Discord**: create an application at [discord.com/developers/applications](https://discord.com/developers/applications) and paste its Application ID. The Discord desktop app must be running.

Scrobbles follow Last.fm's rules: the song must be longer than 30 s, and it is scrobbled after half of it (max 4 min) of real listening time.

Tokens are stored in plain text in `state.json`, like the rest of your settings. Keep that in mind before sharing the file.

---

## Where things live

| What | Path |
| --- | --- |
| Config, playlists, queue | `~/.config/mutube/state.json` |
| Library cache | `~/.config/mutube/library.json` |
| Saved themes | `~/.config/mutube/themes/` |
| YouTube audio cache | `~/.cache/mutube/audio/` (clear it from Settings) |
| Control socket and now-playing file | `$XDG_RUNTIME_DIR/mutube/` |

If `state.json` can't be read, Mutube keeps a copy as `state.json.corrupt` instead of overwriting it, and saves are written to a temp file and renamed so a crash can't wipe your playlists.

---

## How it is built

About 10,000 lines of Rust across 31 files.

| Area | Files |
| --- | --- |
| App state and screens | `app.rs`, `app/albums.rs`, `app/np.rs`, `app/palette.rs`, `app/sound.rs`, `app/settings2.rs` |
| Background engine (gapless, crossfade, auto-advance) | `app/engine.rs`, `player.rs` |
| Audio pipeline | `pcm.rs` (yt-dlp → ffmpeg), `dsp.rs` (EQ and levelling), `viz.rs` (FFT), `viz2.rs` (waveform, particles) |
| YouTube | `youtube.rs`, `ytapi.rs` (Invidious / Piped), `app/yt.rs` |
| Library | `library.rs` (tags via lofty), `groups.rs`, `fuzzy.rs` |
| Look | `theme.rs`, `ui.rs` (hand-painted widgets), `thumbs.rs` (artwork, palette, blur), `app/fx.rs` (accent glide, beat, transitions), `fonts.rs` |
| Desktop integration | `ipc.rs`, `media.rs` (MPRIS), `scrobble.rs`, `discord.rs`, `lyrics.rs`, `app/integ.rs`, `app/integrations.rs` |

Main dependencies: `eframe` (glow, Wayland and X11), `rodio` with symphonia, `lofty`, `souvlaki`, `ureq`, `serde`.

Track rows, album cards, sliders and transport buttons are painted by hand rather than built from stock widgets. That keeps lists fast and the look consistent.

---

## Development

```fish
cargo test          # 36 unit tests
cargo run --release
```

The tests cover fuzzy search, the gapless and gain engine, scrobbling rules, Discord IPC framing, LRC parsing, Invidious / Piped parsing, the equalizer, the FFT analyzer, artwork palette extraction, the IPC socket and state migration.

Headless UI testing hooks (harmless in normal use):

- `MUTUBE_TEST_PALETTE="query"` opens the command palette at startup.
- `MUTUBE_TEST_TAB=settings|albums|artists|youtube|playlists|queue|sound` opens that tab at startup.

---

## Why Mutube

- **Local and YouTube in one place.** One library, one queue, one set of playlists. Mix a FLAC from your disk with a YouTube track and nothing treats them differently.
- **Streams without downloading.** YouTube plays live through yt-dlp and ffmpeg, caches as it goes, and lets you keep favourites offline.
- **Light and native.** A single Rust binary, no browser engine, no Electron. Lists are virtualized, so a big library stays smooth.
- **A look that is actually yours.** 17 presets, live editing, an accent that follows the cover, and import / export. The sharp, layered design is consistent from the sidebar to the theme previews.
- **Made for tiling and rice setups.** MPRIS, a control socket, a live JSON feed, a Waybar-friendly status command, and an accent colour your other tools can read.
- **Keyboard-first.** A fuzzy command palette and a short list of shortcuts mean you rarely need the mouse.
- **Real listening features.** Gapless playback, crossfade, a 10-band equalizer, volume levelling and synced lyrics, not just play and pause.
- **No account and no tracking.** Nothing is sent anywhere unless you use YouTube or lyrics, or switch on scrobbling or Discord yourself. Your settings are one readable JSON file.
- **Small enough to hack.** About 10,000 lines in clearly separated modules, with 36 tests behind the tricky parts like gapless handover, scrobbling rules and seeking.
