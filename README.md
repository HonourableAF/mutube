# Mutube

A minimal, themeable music player for Hyprland, written in Rust. Local library plus YouTube, with thumbnails,
playlists, equaliser, visualiser, lyrics, scrobbling, Discord presence and full MPRIS support.

It is built for Wayland and for tiling setups: no client-side title bar, a status-bar-friendly CLI, and playback
controls that keep working while the window sits on another workspace.

## Install (Arch / EndeavourOS)

    sudo pacman -S --needed rust pkgconf alsa-lib base-devel ffmpeg yt-dlp wl-clipboard jq libnotify
    ./install.sh

`install.sh` builds the release binary, installs the launcher entry and helper scripts into `~/.local`, and writes a
Hyprland snippet to `~/.config/hypr/` (`mutube.lua` for the Lua config, `mutube.conf` for the hyprlang one).
**It never edits your own config.** It prints the one line to add:

    -- hyprland.lua
    dofile(os.getenv("HOME") .. "/.config/hypr/mutube.lua")

    # hyprland.conf
    source = ~/.config/hypr/mutube.conf

The snippet floats and centres the window at 1280x800 and adds `SUPER+ALT` transport binds
(space = play/pause, left/right = previous/next, up/down = volume). Your normal media keys (XF86Audio*) work
through MPRIS without any config.

Remove everything with `./uninstall.sh`.

## Works while hidden

Mutube keeps responding when its window is on another workspace or a scratchpad, where Wayland compositors stop
sending frames. Play, pause, next, previous and seeking from a shell media widget (Noctalia and similar), media
keys, `playerctl` or the CLI all work without bringing the window up. A background fallback keeps the
widget's track, play state, cover and position correct meanwhile.

Seeking inside a streamed YouTube track while hidden reconnects the stream, so it takes a second or two.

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

* `mutube-notify` - track-change notifications with cover art. Needs `jq` and `libnotify`. Autostart it:

      -- hyprland.lua
      hl.on("hyprland.start", function() hl.exec_cmd("mutube-notify") end)

      # hyprland.conf
      exec-once = mutube-notify

* `mutube-scratch` - optional scratchpad: Mutube on a hidden special workspace, one key to show and hide it,
  started automatically. Enable the commented-out blocks in the Hyprland snippet to use it.

## Status bars

`mutube --waybar` prints JSON for any bar that reads it (CSS classes `playing`, `paused`, `stopped`). Waybar example:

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

Shells with a built-in MPRIS widget (Noctalia and others) need no setup: Mutube publishes title, artist, album,
cover, duration and a live position.

`$XDG_RUNTIME_DIR/mutube/now.json` always holds the current track, cover path and accent colour, if you want a
script to follow it.

## Clipboard

Copy and paste with other apps go through `wl-clipboard` (`wl-copy` / `wl-paste`), so it has to be installed.

## Tips

* `MUTUBE_MIN_SIZE=900x560 mutube` lowers the minimum window size so Mutube fits a half-screen tile.
* `MUTUBE_DEBUG=1 mutube` prints media-key, MPRIS and hidden-window activity to the terminal.
* Config, playlists and state live in `~/.config/mutube`; caches in `~/.cache/mutube`.
