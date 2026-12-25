---
name: ui-check
description: Capture the real screens of the game in several biomes and look at them. Always use after changing anything on screen (brick-ui, screens, menus, HUD, map, icons, theme, text), before saying the change is done.
argument-hint: "[screen or biome]"
---

# UI check

The interface is built from the world, with its colors and land, so one screen in one biome proves
nothing. Tests do not see what a screen looks like.

## Capture

Run from an empty folder, so that no own settings, waypoints or `.cfg` files apply. Put it in the
scratch or temp folder, not in the repository.

```sh
root=$(git rev-parse --show-toplevel)
cargo build --release --bin brickstorm
out=$(mktemp -d) && cd "$out"
game="$root/target/release/brickstorm"
for biome in wiese schnee wüste zauber; do
    for screen in title pause loading graphics image sound controls hearing; do
        "$game" --biome "$biome" --screen "$screen" --size 1280x720 --frames 8 \
            --screenshot "$biome-$screen.png"
    done
    "$game" --biome "$biome" --map 700 --size 1280x720 --screenshot "$biome-map.png"
done
echo "$out"
```

The debug menu: `--menu-page NAME` with `welt`, `land`, `biome`, `himmel`, `bild`, `spieler`, `ton`,
`info` or `ablauf`. The way to a target is `--screen guide`, which only shows one if `waypoints.cfg` in that
folder has a target; without one the picture has no interface.

With an argument, capture only that screen or biome. To spend less, look first at the screens the change
touches, in two biomes that differ a lot (`schnee` and `zauber`), then at the rest.

## Look

Open every captured image. Check:

- Text is readable against its background, also on snow and at night.
- Nothing overlaps, is cut off or runs out of its panel.
- Colors and shapes come from the biome, with no plain dark panels.
- Icons are there and sharp.

To compare before and after, run the same commands on `origin/main` in another worktree.

## Report

Show the images that have a problem, or one or two representative ones, and list each problem with its
screen and biome. Say which screens were not captured. A screenshot shows no hover, typing or
animation: those need the running game.
