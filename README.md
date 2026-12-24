<img src="assets/icon.svg" width="64" height="64" alt="">

# voxelrender

Brickstorm, a path-traced voxel renderer in Rust for Macs with Apple silicon. It has no dependencies: not one crate, only macOS's own frameworks. [PLAN.md](PLAN.md) covers the design and what comes next.

```
cargo run --release
```

| Input | Action |
|---|---|
| Mouse | Look around |
| W A S D | Walk |
| Space, Shift, C | Jump, sprint, sneak |
| G | Switch between walking and flying, with Space, C and Shift for up, down and fast |
| Esc | Pause, with settings and the way out |
| Tab | Debug menu on seven pages: shape of the world and presets, biomes on and off and travel to them, quick time of day and weather, debug views, player tools, sound, and an info page with a biome map. Presets saved there go to `presets.cfg` |
| F | Full screen |
| H | Toggle the statistics |
| P | Save a screenshot |

Settings are saved to `brickstorm.cfg` when a menu closes. For the highest frame rate, choose the quality Niedrig and turn VSync off. Shaders in `crates/brick-render/shaders` reload as you save them.

The look of the world is in these files, which the running game picks up as you save them:

| File | Contents |
|---|---|
| `assets/materials.cfg` | Color, glow and reflection of every material |
| `assets/biomes.cfg` | Climate, ground, trees, plants, animals to be heard, water, sky and mood of every biome |
| `assets/trees.cfg` | Shape, size and colors of every kind of tree and bush |
| `assets/presets.cfg` | Presets in the debug menu |

All sounds are recordings in `assets/sounds`. To replace one, put another file in its place, in any format that macOS knows. [SOURCES.md](assets/sounds/SOURCES.md) says where they come from. The debug menu plays each of them.

Work on a branch, not on `main`. Each thread uses its own worktree. Run `scripts/install-hooks.sh` once, then `scripts/check.sh` before committing. GitHub only runs `scripts/lint.sh`, on Linux, so the tests have to pass on your Mac.

To render an image without opening a window:

```
cargo run --release -- --screenshot out.png --size 1920x1080 --biome zauberwald
```

Created in [T3 Code](https://t3.codes).
