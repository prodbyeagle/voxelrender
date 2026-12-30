<img src="assets/icon.svg" width="64" height="64" alt="">

# voxelrender

Brickstorm, a path-traced voxel renderer in Rust for Macs with Apple silicon. It has no dependencies: not one crate, only macOS's own frameworks. [PLAN.md](PLAN.md) covers what is still open. [docs/history.md](docs/history.md) covers what was built.

```
cargo run --release
```

Or download `Brickstorm.app` from the [latest release](https://github.com/prodbyeagle/voxelrender/releases/latest), for macOS 26 or later. [All releases](https://github.com/prodbyeagle/voxelrender/releases) also have the nightly of every merge and its debug build, `Brickstorm Dev.app`. All three share the saved worlds. None is notarized, so macOS blocks them at first: allow them in System Settings under Privacy & Security.

| Input | Action |
|---|---|
| Mouse | Look around |
| W A S D | Walk |
| Space, Shift, C | Jump, sprint, sneak |
| G | Switch between walking and flying, with Space, C and Shift for up, down and fast |
| M | Map, see below |
| N | Mark the place where you stand |
| Esc | Pause, with settings and the way out |
| Tab | Debug menu on nine pages: the world and presets, the shape of the land, biomes on and off and travel to them, quick time of day and weather, the image and debug views, player tools, sound, an info page with a biome map, and a timeline of the work in each frame. Presets saved there go to `presets.cfg`. Changed land is only to try out, until **Neue Welt** makes a world of it |
| F | Full screen |
| H | Toggle the statistics |
| P | Save a screenshot on the desktop |

### The world

It has no end, and every seed makes another one. Around the start there are meadows, forests, deserts and snow. Go further, and you may find weird land: turquoise groves between towers of rock, red steppe, glaciers. It is rare, so you have to search for it. The further out, the weirder it can get, up to seas of lava and a jungle that glows in the dark. **Weirdness** in the debug menu sets how soon that begins.

### The map

A round piece of the world as a model made of blocks, from 45 m to 14 km wide. The closer you look, the finer it gets, down to single trees. It has the light of the time of day.

A switch on the map chooses between two kinds. In **Survival**, land that you have not seen lies under fog. You see further from mountains. In **Creative**, everything is there from the start. What you explored is kept for every world.

| Input | Action |
|---|---|
| Drag, or W A S D | Move, faster with Shift |
| Wheel | Zoom towards the mouse |
| Drag with the right button | Turn and tilt |
| Q and E | Turn |
| Double click, or N | Set a waypoint. Its color and name fit the place, and both can be changed |
| Click on a waypoint | Walk there, travel there at once if you know the place, or remove it |
| Space | Back to where you are |
| Click on the compass | North up |
| H, Tab | Statistics on and off |
| M, Esc | Close |

On the way to a waypoint, a column of light stands over it in the world, a strip at the top shows the direction, and a mark in its color shows where it is and how far. Waypoints are kept for every world.

![The map](docs/map.jpg)

Settings and worlds are kept in `~/Library/Application Support/Brickstorm`, with a folder for each world. [PLAN.md](PLAN.md#saving-worlds) says what is in there. Files from older versions are copied on the first start, if the game is started from the folder they are in. With options, such as `--fullscreen`, the game starts from the defaults and saves nothing, unless `--saves FOLDER` says where. For the highest frame rate, choose the quality Niedrig and turn VSync off. Shaders in `crates/brick-render/shaders` reload as you save them.

The look of the world is in these files, which the running game picks up as you save them:

| File | Contents |
|---|---|
| `assets/materials.cfg` | Color, glow and reflection of every material |
| `assets/biomes.cfg` | Climate, ground, trees, plants, animals to be heard, water, sky and mood of every biome |
| `assets/trees.cfg` | Shape, size and colors of every kind of tree and bush |
| `assets/particles/*.cfg` | Effects made of particles, like snow and fire. [README.md](assets/particles/README.md) explains them, `cargo run --release -- --stage` shows them all on a testing ground, and `--editor` changes them in the game |
| `assets/presets.cfg` | Presets in the debug menu |

Menus and the HUD are built from components, such as buttons, cards and dropdowns. [docs/ui.md](docs/ui.md) lists them with their properties, and the debug menu shows all of them under **UI-Bausteine**.

All sounds are recordings in `assets/sounds`. To replace one, put another file in its place, in any format that macOS knows. [SOURCES.md](assets/sounds/SOURCES.md) says where they come from. The debug menu plays each of them.

Work on a branch, not on `main`. Each thread uses its own worktree. Run `scripts/install-hooks.sh` once, then `scripts/check.sh` before committing. GitHub only runs `scripts/lint.sh`, on Linux, so the tests have to pass on your Mac.

To render an image without opening a window:

```
cargo run --release -- --screenshot out.png --size 1920x1080 --biome zauberwald
```

The same for the map around that place, with 700 m of land: `--map 700` instead of `--biome`, or along with it.

Created in [T3 Code](https://t3.codes).
