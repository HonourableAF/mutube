-- Mutube for Hyprland, Lua config (Hyprland 0.55+).
-- Load it from hyprland.lua with:
--   dofile(os.getenv("HOME") .. "/.config/hypr/mutube.lua")

-- Open as a floating, centred 1280x800 window. Delete this rule if you would rather tile it
-- (and launch with MUTUBE_MIN_SIZE=900x560 so half-screen tiles are allowed).
hl.window_rule({
    name  = "mutube",
    match = { class = "^mutube$" },
    float = true,
    center = true,
    size  = "1280 800",
})

-- Transport keys. Your XF86Audio* keys already reach Mutube through MPRIS (playerctl);
-- these are extra shortcuts that talk to it directly. Change or remove as you like.
hl.bind("SUPER + ALT + space", hl.dsp.exec_cmd("mutube --toggle"))
hl.bind("SUPER + ALT + right", hl.dsp.exec_cmd("mutube --next"))
hl.bind("SUPER + ALT + left",  hl.dsp.exec_cmd("mutube --prev"))
hl.bind("SUPER + ALT + up",    hl.dsp.exec_cmd("mutube --vol +5"))
hl.bind("SUPER + ALT + down",  hl.dsp.exec_cmd("mutube --vol -5"))

-- OPTIONAL scratchpad: Mutube lives on a hidden "special" workspace and a key slides it in and out.
-- Playback and media keys keep working while it is hidden. To use it, uncomment this rule and the bind,
-- and remove the float rule above (a special workspace already floats it over your windows).
-- hl.window_rule({
--     name  = "mutube-scratch",
--     match = { class = "^mutube$" },
--     workspace = "special:mutube silent",
-- })
-- hl.bind("SUPER + SHIFT + M", hl.dsp.exec_cmd("mutube-scratch"))
