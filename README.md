# mutube

Minimal, themeable pure-Rust music player (egui). Local library + YouTube streaming, with thumbnails everywhere.

Inspired by [anhsirk0/beatalvi](https://codeberg.org/anhsirk0/beatalvi), but plays your **local files AND YouTube**.

## Run (EndeavourOS / Arch)
```fish
sudo pacman -S --needed rust alsa-lib yt-dlp ffmpeg noto-fonts noto-fonts-cjk
cargo run --release
```
`yt-dlp` + `ffmpeg` are only needed for YouTube; the noto fonts make Bengali/Hindi/CJK titles render. Local files: mp3, flac, ogg, wav, m4a/aac/alac.

YouTube plays by **streaming**: yt-dlp fetches the audio and pipes it into ffmpeg, which decodes it live (no download).
While a track streams it is also saved to the cache (`~/.cache/mutube/audio`); once saved, seeking in it is instant.
**Seeking** a stream that is not cached yet resolves a direct audio URL and lets ffmpeg use range requests (fast); if that fails it falls back to restarting the pipe. Rapid arrow-key seeks are coalesced into one jump, and the old audio keeps playing until the new position is ready.
Without ffmpeg it falls back to downloading each track first.

## Install as a desktop app
```fish
./install.sh      # builds, installs to ~/.local, adds Mutube to your app launcher
./uninstall.sh    # removes it again
```
Installs the binary to `~/.local/bin/mutube`, the icon, and a `.desktop` entry (with Play/Pause, Next, Previous right-click actions). No root needed.

## Keys
space play/pause · N / P next/prev · Left/Right seek 5s · Up/Down volume · S shuffle · R repeat · V side panel · Z visualizer on/off · **F fullscreen visualizer** (Esc exits, ←/→ change style) · **C cycle visualizer style** · / search · Ctrl+K command palette · 1-8 tabs

## Where things live
- config + playlists + queue: `~/.config/mutube/state.json`
- library cache: `~/.config/mutube/library.json`
- YouTube audio cache: `~/.cache/mutube/audio/` (clear from Theme & Setup)

## Features
- **Library, Albums, Artists, YouTube (streaming + autoplay radio), Playlists, Queue**; fuzzy multi-field search ("ndrv" finds *Neon Drive*), parallel + incremental scanning, virtualized lists, skeleton loaders, sticky group header
- **Now Playing**: big beat-reactive cover with a palette gradient pulled from the artwork (hue-histogram dominant + secondary colour), frosted-glass panels over a blurred copy of the cover, drag-to-reorder up-next queue with *Clear upcoming*, synced **lyrics** from [LRCLIB](https://lrclib.net) (click a line to seek)
- **Visualizer**: Spectrum, Bars, Mirror, LED, Glow, Circle, **Waveform**, **Particles**; **fullscreen mode** (`F`); cover and transport buttons pulse with the beat
- **Responsive layout**: the side panel narrows and then hides in small windows, toolbars wrap, long titles end in an ellipsis (checked at 1100, 1300 and 1910 px with a monospace UI font)
- **Motion**: tab fade/slide, album-card lift + glow, animated accent bars, eased seek/volume bars, accent that glides between covers (all switchable)
- **Playback**: **gapless** (next track is queued on the same sink), optional **crossfade** (0-12 s), buffering indicator, sleep timer with a **30 s fade-out**
- **Command palette** (`Ctrl+K`): fuzzy search, `>` commands · `@` artists · `#` albums · `/` YouTube, recent songs, inline cover/tracklist preview, `Shift+Enter` add to queue, `Alt+Enter` play next, `Ctrl+N/P` move, actions like *Radio from current song*, *Clear upcoming*, *Keep offline*
- **Integrations**: **ListenBrainz** and **Last.fm** scrobbling, **Discord Rich Presence**, MPRIS (media keys, KDE widget, `playerctl`)
- **YouTube**: audio quality (Best / Balanced / Data saver), cache size limit, **Keep offline** with download progress (kept songs never get cleared and play without network), optional **Invidious / Piped** backend (search, radio and streaming without yt-dlp; ffmpeg still required), radio that never repeats recent songs and starts fetching earlier
- **Themes**: miniature-UI preview cards, **export / import as JSON** (`~/.config/mutube/themes/`)
- **Sound**: 10-band equalizer with presets + live response curve, automatic volume levelling

### Setting up integrations (Settings, bottom)
- **ListenBrainz**: paste your user token from listenbrainz.org/settings.
- **Last.fm**: create a free API account at last.fm/api/account/create, enter key + secret, log in once (the password is not stored; only the session key is).
- **Discord**: create an application at discord.com/developers/applications and paste its Application ID. Needs the Discord desktop app running.
- Scrobbles follow Last.fm's rules: song longer than 30 s, scrobbled after half of it (max 4 min) of real listening time.
- Tokens are stored in plain text in `state.json`, like the rest of your settings.

## Control it from your rice
Mutube writes `$XDG_RUNTIME_DIR/mutube/now.json` and listens on `$XDG_RUNTIME_DIR/mutube/ctl.sock`.

```fish
mutube --toggle | --next | --prev | --stop | --shuffle | --repeat | --like | --viz
mutube --vol 60        # or +5 / -5
mutube --seek +10      # or -10 / 90
mutube --status        # JSON
mutube --status --format "{artist} - {title}  {pos}/{dur}"   # waybar-friendly
mutube --watch         # live JSON events: state changes + spectrum bars (~30 fps)
```
`now.json` has: state, title, artist, album, duration, position, source, uid, **accent** (#rrggbb, follows the artwork),
**cover** (file path), volume, shuffle, repeat, autoplay, queue, equalizer, levelling.

Example waybar module:
```json
"custom/mutube": { "exec": "mutube --status --format '{artist} - {title}'", "interval": 2, "on-click": "mutube --toggle" }
```

## Development
```fish
cargo test          # unit tests: fuzzy search, gapless/gain engine, scrobbling rules, Discord IPC framing, LRC parsing, Invidious/Piped parsing, ...
```
Headless UI testing hooks: `MUTUBE_TEST_PALETTE="query"` and `MUTUBE_TEST_TAB=settings|albums|youtube` open the palette / a tab at startup.
