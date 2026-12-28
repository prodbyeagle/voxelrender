---
name: ui-check
description: Capture the real screens of the game over several biomes and look at them. Always use after changing anything on screen (brick-ui, screens, menus, HUD, map, icons, theme, text), before saying the change is done.
argument-hint: "[screen or biome]"
---

# UI check

The interface looks the same everywhere, but what is behind it does not: snow, bright grass, night. And
windows are small or large. Tests do not see what a screen looks like. `docs/ui.md` has the rules of
the look.

## Capture

With options, the game reads no settings and no worlds of the player. Put the pictures in the scratch or
temp folder, not in the repository.

```sh
root=$(git rev-parse --show-toplevel)
cargo build --release --bin brickstorm
out=$(mktemp -d) && cd "$out"
game="$root/target/release/brickstorm"
for biome in wiese schnee wüste zauber; do
    for screen in title worlds delete pause loading graphics image sound controls keys hearing components; do
        "$game" --biome "$biome" --screen "$screen" --size 1280x720 --frames 8 \
            --screenshot "$biome-$screen.png"
    done
    "$game" --biome "$biome" --map 700 --size 1280x720 --screenshot "$biome-map.png"
done
echo "$out"
```

The debug menu: `--menu-page NAME` with `welt`, `land`, `biome`, `himmel`, `bild`, `spieler`, `ton`,
`info` or `ablauf`. The way to a target is `--saves FOLDER --screen guide`, which only shows one if
`waypoints.cfg` of the last world in that folder has a target; without one the picture has no interface.

`components` shows every component. To see one that is open or lit up, click on it:
`cargo run -p brick-ui --example gallery -- gallery.png 0 300 371` (page, x and y).

Menus are dark by default. `--set ui_dark=0` shows the light ones: capture at least one screen of each.

Also capture at `--size 2560x1600 --set ui_scale=2`, which is what a Retina screen shows. The size above
is a small window.

With an argument, capture only that screen or biome. To spend less, look first at the screens the change
touches, in two biomes that differ a lot (`schnee` and `zauber`), then at the rest.

## Look

Open every captured image. Check:

- Text is readable against its background, also on snow and at night.
- Nothing overlaps, is cut off or runs out of its panel.
- Everything is on one grid: letters and outlines have pixels of the same size.
- Controls below each other begin and end at the same place.
- Only one button in sight is light, and brass only marks what is chosen.
- There are no icons, and nothing else that is colorful without a reason.

To compare before and after, run the same commands on `origin/main` in another worktree.

## Report

Show the images that have a problem, or one or two representative ones, and list each problem with its
screen and biome. Say which screens were not captured. A screenshot shows no hover, typing or
animation: those need the running game.
