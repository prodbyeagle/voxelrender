<img src="assets/icon.svg" width="64" height="64" alt="">

# voxelrender

Brickstorm, a path-traced voxel renderer in Rust for Macs with Apple silicon. It has no dependencies: not one crate, only macOS's own frameworks. [PLAN.md](PLAN.md) covers the design and what comes next.

```
cargo run --release
```

| Input | Action |
|---|---|
| Click, then mouse | Look around |
| W A S D | Walk |
| Space, Shift, C | Jump, sprint, sneak |
| G | Switch between walking and flying, with Space, C and Shift for up, down and fast |
| Tab | Settings: time of day, weather, light, quality |
| F | Full screen |
| H | Toggle the statistics |
| P | Save a screenshot |
| Esc | Release the mouse, then quit |

Settings are saved to `brickstorm.cfg` when the menu closes. For the highest frame rate, set Beleuchtung to Einfach, Auflösung to 40 % and turn VSync off. Shaders in `crates/bs-render/shaders` reload as you save them.

The look of the world is in two files, which the running game picks up as you save them:

| File | Contents |
|---|---|
| `assets/materials.cfg` | Color, glow and reflection of every material |
| `assets/biomes.cfg` | Climate, ground, trees, plants, sky and mood of every biome |

Run `scripts/check.sh` before committing.

To render an image without opening a window:

```
cargo run --release -- --screenshot out.png --size 1920x1080 --biome zauberwald
```

Created in [T3 Code](https://t3.codes).
