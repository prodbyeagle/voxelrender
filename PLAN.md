# Brickstorm: plan

*Working name. An endless voxel world for Macs with Apple silicon, in Rust, with zero crates. Plan restructured 2026-12-19.*

## Goal

A world worth exploring on foot: varied landscapes with their own light and mood, detailed up close, visible for kilometers, and always smooth.

## Rules

1. **Performance comes first.** Every change is measured before it is committed. See below.
2. **Zero crates**, dev-dependencies included. Only `std` and the system frameworks of macOS.
3. **Code that is not about the game stays out of the game.** It goes into its own crate, like `bs-ui`.
4. Each step ends in something to see or to measure, with `scripts/check.sh` passing.

## Performance

**Where we are.** GPU time per frame in ms, 2560×1440, path tracing, M5 with 10 GPU cores. The display runs at 240 Hz, which leaves 4.2 ms per frame.

| View | Before step 1, 60 % | Now, 60 % | Now, 50 % | Now, 75 % |
|---|---|---|---|---|
| Cave | 5.8 | 3.8 | 3.1 | 5.0 |
| On the ground | 8.2 | 5.0 | 4.1 | 6.6 |
| High up over forest | 10.5 | 6.9 | 5.6 | 9.6 |
| Full flight | 8.9 | 6.1 | | |

**What costs time** at 60 %, in ms:

| Part | Ground | High up |
|---|---|---|
| Finding what each pixel sees | 1.2 | 2.8 |
| Light, with smoothing | 2.1 | 2.3 |
| Upscaling | 1.0 | 1.0 |
| Everything else | 0.7 | 0.9 |

**What we know**

- What is behind the camera is not drawn. Rays start only at pixels. It stays in memory, for turning around and for the shadows it casts into view.
- **Less detail in the distance does not help.** Cutting the reach of fine voxels to 30 % made no measurable difference. Cost follows the number of pixels, not the size of the world. Coarser distances are a matter of looks.
- **The M5's ray tracing units do not help.** A prototype that gave them our bricks as boxes drew the same image ten times slower than our own tracer, and took 4 to 13 ms to prepare each newly loaded ring. Triangles were not tried.
- **MetalFX costs 2.3 ms** in a real frame, twice what it takes on its own, and smears voxels in motion. Our own upscaler takes 1 ms and is closer to the truth in motion. MetalFX remains as an option.
- Storing cells in small tiles, and guessing pixels between two on the same surface, brought nothing.

**The rule for every change**

- `cargo run --release -p bs-bench` renders fixed views: cave, ground, high up, full flight, and later one per biome.
- It alternates between the old and the new version, because the GPU's clock drifts by up to 2×. Results of separate runs cannot be compared.
- A change that makes any view more than 3 % slower is not committed, unless it has a budget below or wins the time back elsewhere.

## Next steps

In this order. Walking and plants come before biomes, because biomes are built from plants and judged on foot.

### 1. Performance: done

The goal was 6 ms on the ground with path tracing. It is 5.0 ms, a third less in every view. The gains came from our own upscaler, from storing how far rays can go for each direction separately, from skipping small empty blocks inside bricks, and from computing the image in compact tiles.

Ideas that are left, for when a later step needs time back:

| Idea | Expected gain |
|---|---|
| Start rays near what the last frame saw | Up to 1 ms high up, little elsewhere |
| Trace sun shadows for half the pixels per frame | 0.3 ms |
| Generate frames in between with MetalFX | Smoother, but with input delay, and MetalFX is slow and soft here |

### 2. Walking: done

Walk, sprint, jump, sneak and swim, with collision. G switches to flying. The player is 0.5 m tall by default, because trees are only 4 to 5 m high. Size, speed, jumps and gravity can be changed in the menu. Ledges of up to a quarter of the player's height need no jump, and sneaking does not walk off edges. It costs nothing on the GPU and under 0.1 ms on the CPU.

Single blades of grass and flowers do not block the way. Step 3 should replace this rule with plants that know they are plants.

### 3. Plants you can recognize

Roses, sunflowers, tulips, grasses, ferns, mushrooms.

**The idea:** a 5 cm voxel is too coarse for a petal, and making the whole world finer would cost eight times the memory per halving. Instead, a voxel can hold a small model of 8³ voxels of 6 mm each. Each kind of plant is stored once and used everywhere, so a meadow costs hardly more memory than one flower. From about 20 m away, plants turn into plain voxels of the right color.

**To find out first:** a brick holds at most 16 different materials, and a tall plant needs many different parts. A small prototype has to settle how bricks refer to them.

**Budget:** 0.5 ms on the ground, nothing elsewhere.
**Done when** you can name five flowers by looking at them, and the change to plain voxels does not catch the eye.

### 4. Biomes and terrain

Slow maps of temperature, moisture and magic decide what grows where. A biome defines ground, plants, trees and the shape of the land, and also its **mood**: sky, light, haze and how the camera sees.

| Biome | Character |
|---|---|
| Meadow, forest | What exists today, with more variety |
| Desert | Dunes, rock arches, hard light |
| Snow | Pale sky, frozen lakes |
| Mushroom land | Giant glowing mushrooms, pink haze |
| Magic forest | Purple sky, glowing plants, soft shimmer at the edges of the view |

- The mood changes gradually over about 100 m, so that walking into a magic forest feels like arriving.
- Camera effects per biome: color, vignette, glow around bright things.
- Rivers, real lakes and oceans, and cliffs that are not all alike.

**Budget:** 0.3 ms for camera effects. World generation must still keep up with 40 m/s.
**Done when** each biome is recognizable from a single screenshot, and no border between two is a visible line.

## Later

- **Sound:** steps by material, wind, caves, a theme per biome.
- **Weather:** rain, snow, clouds. The storm setting only changes light so far.
- **Better small lights** in caves, so that crystals light their surroundings without spots.
- **Building and digging,** saving, flowing water, sand and lava. Not important for now.

Not planned: Windows, Linux, Intel Macs, multiplayer.

## How it works today

| Crate | Responsibility |
|---|---|
| `bs-sys` | Bindings to macOS frameworks, written by hand |
| `bs-core` | Math, settings, logging, statistics, PNG |
| `bs-gpu` | Safe wrapper around Metal and MetalFX |
| `bs-world` | Voxels, bricks, rings, CPU ray tracer for tests |
| `bs-gen` | Terrain, and loading it around the viewer |
| `bs-render` | Ray tracing, light, sky, final image |
| `bs-ui` | Interface toolkit, independent of the game |
| `bs-app` | The game: window, input, camera, menu |
| `bs-bench` | Compares the speed of the working tree with a commit |

- **Voxels** are 5 cm wide. 8³ of them make a brick of 352 bytes. Empty areas store how far rays can go in each of eight directions, so they cross them in a few steps.
- **Ten rings of detail** surround the viewer, each twice as wide and half as fine as the last, reaching 13 km. They grow from the inside out, and the most urgent one is built first, looking ahead in the direction of flight. Pixels switch levels at slightly different distances, which blends them.
- **Rays:** one per traced pixel finds what is visible. Every other pixel in each direction is traced in full, and those between start just in front of what their neighbors hit. Light is traced at half the resolution. All of this runs in compute shaders.
- **Upscaling:** frames are traced at 60 % of the resolution, each shifted by part of a pixel, and collected into a sharp full image.
- **Light cache:** bounced light is stored in the world, in patches of 4³ voxels, and refined by a fixed number of paths per frame. Caves are therefore smooth in motion.
- **Tests** compare the GPU tracer with one on the CPU, the fast light with brute force, and upscaling with plain stretching.

## Known problems

- With vsync at 240 Hz, a frame that takes a little over 4.2 ms waits for the next refresh, which halves the frame rate.
- Distant trees look slightly see-through while they change their level of detail.
- Simple lighting has no bounced light, so caves are too bright and lava does not light them.
- Rendering pauses while the window is dragged or resized.
