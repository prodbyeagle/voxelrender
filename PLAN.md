# Brickstorm: plan

*Working name. An endless voxel world for Macs with Apple silicon, in Rust, with zero crates. Plan restructured 2026-12-19.*

## Goal

A world worth exploring on foot: varied landscapes with their own light and mood, detailed up close, visible for kilometers, and always smooth.

## Rules

1. **Performance comes first.** Every change is measured before it is committed. See below.
2. **Zero crates**, dev-dependencies included. Only `std` and the system frameworks of macOS.
3. **Code that is not about the game stays out of the game.** It goes into its own crate, like `brick-ui`.
4. **Every crate has its own version** `YY.M.N`: the year without the century, the month, and the number of that crate in that month. December 2026 is `26.12`, and the thirteenth change that month is `26.12.13`. A commit that changes a crate raises `N` by one, or starts again at `1` in a new month. `scripts/versions.sh` checks that, as part of `scripts/check.sh`.
5. Each step ends in something to see or to measure, with `scripts/check.sh` passing.

## Performance

**Where we are.** GPU time per frame in ms, 2560×1440, path tracing, M5 with 10 GPU cores. The display runs at 240 Hz, which leaves 4.2 ms per frame.

| View | Before step 1, 60 % | Now, 60 % | Now, 50 % | Now, 75 % |
|---|---|---|---|---|
| Cave | 5.8 | 3.8 | 3.1 | 5.0 |
| On the ground | 8.2 | 5.0 | 4.1 | 6.6 |
| High up over forest | 10.5 | 6.9 | 5.6 | 9.6 |
| Full flight | 8.9 | 6.1 | | |

**At the full resolution,** which is the default now, 2560×1311 takes 8.7 ms in a meadow, 9.8 in a forest and 8.0 in the magic forest, all with plants and in motion. Two shortcuts save a third:

- Light, and the first rays of each frame, use every third pixel instead of every second. Pixels between on the same flat surface need no ray at all.
- Of the pixels that do, three out of four are guessed in each frame, and the upscaler hardly counts them. Over four frames, all get their turn. When the camera rests, nothing is guessed.

**What costs time** at 60 %, in ms:

| Part | Ground | High up |
|---|---|---|
| Finding what each pixel sees | 1.2 | 2.8 |
| Light, with smoothing | 2.1 | 2.3 |
| Upscaling | 1.0 | 1.0 |
| Everything else | 0.7 | 0.9 |

**What we know**

- What is behind the camera is not drawn. Rays start only at pixels. It stays in memory, for turning around and for the shadows it casts into view.
- **Less detail in the distance does not help.** Finer detail that reaches 70 % further cost nothing either. Cutting the reach of fine voxels to 30 % made no measurable difference. Cost follows the number of pixels, not the size of the world. Coarser distances are a matter of looks.
- **The M5's ray tracing units do not help.** A prototype that gave them our bricks as boxes drew the same image ten times slower than our own tracer, and took 4 to 13 ms to prepare each newly loaded ring. Triangles were not tried.
- **MetalFX costs 2.3 ms** in a real frame, twice what it takes on its own, and smears voxels in motion. Our own upscaler takes 1 ms and is closer to the truth in motion. MetalFX remains as an option.
- Storing cells in small tiles, and guessing pixels between two on the same surface, brought nothing.

**The rule for every change**

- `cargo run --release -p brick-bench` renders fixed views: several biomes, a cave, high up, and full flight. Commits older than the biomes cannot show these.
- It alternates between the old and the new version, because the GPU's clock drifts by up to 2×. Results of separate runs cannot be compared.
- A change that makes any view more than 3 % slower is not committed, unless it has a budget below or wins the time back elsewhere.

## Next steps

In this order.

### 1. Performance: done

The goal was 6 ms on the ground with path tracing. It is 5.0 ms, a third less in every view. The gains came from our own upscaler, from storing how far rays can go for each direction separately, from skipping small empty blocks inside bricks, and from computing the image in compact tiles.

Ideas that are left, for when a later step needs time back:

| Idea | Expected gain |
|---|---|
| Draw plants as triangles | Up to 2 ms in meadows |
| Start rays near what the last frame saw | Up to 1 ms high up, little elsewhere |
| Trace sun shadows for half the pixels per frame | 0.3 ms |
| Generate frames in between with MetalFX | Smoother, but with input delay, and MetalFX is slow and soft here |

### 2. Walking: done

Walk, sprint, jump, sneak and swim, with collision. G switches to flying. The player is 0.5 m tall by default, because trees are only 4 to 5 m high. Size, speed, jumps and gravity can be changed in the menu. Ledges of up to a quarter of the player's height need no jump, and sneaking does not walk off edges. It costs nothing on the GPU and under 0.1 ms on the CPU.

Plants do not block the way.

### 3. Biomes and terrain: done

Slow maps of how far inland, how eroded and how close to a ridge a place is shape the land, as in Minecraft: plains, rivers, coasts, seas, and mountains up to about 50 m. Maps of temperature, moisture and magic choose one of ten biomes: meadow, forest, cherry grove, autumn forest, taiga, snow, savanna, desert, magic forest and mushroom land. Each has its own sky, light, haze and color grading, which blend over about 60 m.

Colors are in `assets/materials.cfg`, biomes in `assets/biomes.cfg`. The running game picks up changes to both. Sliders in the menu change mountains, hills, caves, trees and the size of biomes. Generating the world takes a quarter less time than before.

### 4. A proper game around it: done

- **Main menu,** pause on Escape or when switching to another app, and settings in three pages with four levels of quality. The debug menu with everything else stays on Tab.
- **Loading screen,** until all rings around the player are there and the light has settled. Behind it, rings are built whole instead of growing, so the world is there after about 3.5 seconds.
- **Anti-aliasing:** off, FXAA, TAA (our own upscaler) or MetalFX. A resolution above 100 % is supersampling.
- **Post-processing:** bloom, sharpening, dark corners, color fringes, film grain. All but bloom are off by default and then cost nothing. Bloom has a budget of 0.3 ms and costs about 0.25.
- With shadows off, sides that face away from the sun are no longer darker.

### 5. Nature

In this order:

1. **Sky in voxel style: done.** Square sun and moon with big pixels, square stars, and blocky clouds that the wind moves and one can fly above. They cost under 0.1 ms, because their pattern is worked out once.
2. **Fog on the ground: done.** Thick at night and in some biomes, almost gone at noon. `fog` in `assets/biomes.cfg`, and a slider.
3. **Plants: done,** but they cost more than planned. See below.
4. **Water: done.** Waves that the wind makes, a color for every biome, and a bed one can see. See below.
5. **Weather:** rain, snow, thunderstorms.
6. **Wind** moves clouds and plants. Leaves of trees and rain are left.

#### Water

- **Waves:** one picture of 256² pixels, made of 220 waves when the game starts. The shader lays it over itself at four sizes, each drifting another way, and once more, much wider, for gusts. Foam and the lines of light on the bed come from the same picture. Twelve waves worked out per pixel looked like rows from above, and cost twice as much.
- **Wind:** makes waves higher, and only a little faster. A breeze is the normal state. Even at 30 m/s in a storm, they roll instead of racing. Without wind, water stands still.
- **Color map:** every ring comes with a map of 49² points that holds color, clarity, depth, room for waves and glow. It takes 2 to 3 ms on a background thread. `water`, `clarity` and `water_glow` in `assets/biomes.cfg` set them, and they blend between biomes. Out at sea, all water turns blue.
- **Surface:** it stays flat for rays of the tracer, so nothing else there had to change. What is mirrored is traced at the resolution of the light, and the long waves bend where a pixel looks it up.
- **Waves as columns:** within 28 m, waves are columns one voxel wide whose tops sink below the still surface in steps of half a voxel, so that they move as terraces. They are higher than real ones: 1.5 voxels in a breeze, up to 5 in a storm. Each frame, a map of 768² voxels around the camera holds every column's top, how near it is to a crest, and how far it is to land. A separate pass then follows each pixel's ray down to the first top or side it hits, skipping 4×4 blocks it stays above. Inside `compose`, the same loop made the whole shader slower. Without water near the camera in the last frames, neither the map nor the pass is made.
- **Style:** blocks, not a photo. Tops are flat and mirror, sides are a little darker, the sun lights up single squares, and water mirrors half of what real water would. Shading comes from the columns, not from patterns on top, so that open water does not show the repeating picture from afar. The lines of light on the bed come in three shades and fill whole sides of voxels, from above and from within the water.
- **Foam:** a seam along the shore that waves push up and pull back every few seconds, broken up at its edge, and caps on crests in strong wind. Waves sink to nothing within 4 voxels of land.
- **Bed:** it is a height field, so a ray needs one look per layer of voxels. Where the map says that it is too deep to see, there is no ray.
- **From below:** a round window to the sky with a blocky rim, and shafts of light. Rays go through water while the camera is in it.

**Cost:** nothing without water in view. Budget: 1.5 ms at 2560×1440 and 100 %. Measured: 1.3 ms at a lake and at sea; before the columns, 1.0 and 0.75. Of that, the map takes 0.2 ms and following rays to columns 0.35 ms at sea, 0.5 ms in strong wind. Measure with nothing else on the GPU: a benchmark running next to it doubles all numbers.

#### Plants

29 kinds, from grass over poppies and sunflowers to glowing mushrooms, drawn by `brick-plants` with voxels of 2.5 cm. `flora` in `assets/biomes.cfg` says what grows where.

- The world only stores which plant and which slice of it fills a voxel. Rays look up the rest in the models, which are stored once. The wind bends rays instead of moving voxels.
- The land is divided into squares of about 40 cm with room for one plant each. It stands anywhere in its square, so no rows are visible. Roots reach down over a step, and plants that would hang in the air are left out.
- Light treats plants as flat ground. They cast shadows on the ground, but not on each other.

**Cost:** 2.9 ms in a meadow, at 2560×1440 and 60 %. The budget was 0.5 ms. Measurements showed what does not help: coarser models, fewer steps, and testing plants outside of the main loop. What is left is the work to set up each voxel with a plant. Drawing plants as triangles is the next thing to try.

### 6. Hand, inventory and building

- A hand, and what it holds.
- Nine slots at the bottom, and the inventory on E.
- **Open question: how to build.** A voxel is 7.5 cm, far too small to place one by one, and a player who is small makes the world huge. One idea is to place and remove blocks of 8³ voxels, 60 cm wide. These are exactly our bricks, so they are cheap to change. To be decided before any work starts.

### 7. Animals, monsters and fighting

Needs the hand first, and a way to draw things that move.

### 8. Sound: done

Things are heard because of where they are, not because of the biome one stands in. The beach behind the forest is there before one sees it: quiet and dull from 40 m on, and louder, brighter and wider on the way.

- **Far away:** a thread asks the generator what there is within 54 m, on a grid of 3 m, whenever the player has moved by 2 m. That takes 3 ms. Water that covers little ground is a pond and only trickles, also near the coast. Waves carry 48 m, streams 18 m and ponds 10 m. Surf, streams, lakes, leaves, needles and sand add up from there, by distance and direction. Each plays as two voices, which move apart when it is all around.
- **Close by:** four rays per frame through the loaded voxels tell how closed a place is, which decides on echo and on how much of the outside is heard, what is behind a wall, and where lava is. Caves have no sound of their own besides echo and drops.
- **Now and then:** animals, creaking wood and waves that break come from a fitting place nearby. `sounds` in `assets/biomes.cfg` says how often.
- **Body:** steps follow the distance walked and the material under the feet. Jumps, landings, wading, strokes and dives are heard, too. Under water, the rest of the world gets dull, more so further down.
- **Sounds** are recordings under CC0 in `assets/sounds`, 7 MB in all. macOS decodes them, on three threads at the start. Sounds made from noise and tones were tried first, and did not sound good enough.
- **The mixer** runs on the thread of the sound device, which neither waits nor allocates. Tests let it play into memory instead.

**Budget:** nothing on the GPU, 0.1 ms per frame on the main thread, 5 % of one core for mixing. Measured: 0.03 ms, and under 1 % for 40 voices. Runs with `--frames`, and images without a window, have no sound.

The debug menu shows everything that can be heard, where it is and how loud, and plays every sound.

## Later

- **Music:** a theme per biome. Rain and thunder, once there is weather.
- **Better small lights** in caves, so that crystals light their surroundings without spots.
- Saving worlds, flowing water, sand and lava.

**Mipmaps** do not apply: surfaces have no textures. The levels of detail do the same job, and their reach is a setting.

Not planned: Windows, Linux, Intel Macs, multiplayer.

## How it works today

| Crate | Responsibility |
|---|---|
| `brick-sys` | Bindings to macOS frameworks, written by hand |
| `brick-audio` | Sound engine: mixer, echo, hearing with two ears. Knows nothing about the game |
| `brick-core` | Math, settings, logging, statistics, PNG |
| `brick-gpu` | Safe wrapper around Metal and MetalFX |
| `brick-world` | Voxels, bricks, rings, CPU ray tracer for tests |
| `brick-plants` | Models of all plants, and how they are placed |
| `brick-gen` | Terrain, biomes, trees, and loading them around the viewer |
| `brick-render` | Ray tracing, light, sky, final image |
| `brick-ui` | Interface toolkit, independent of the game |
| `brick-app` | The game: window, input, camera, menu |
| `brick-bench` | Compares the speed of the working tree with a commit |

- **Voxels** are 7.5 cm wide, or from 5 to 20 cm by a setting. The generator counts in steps of 5 cm, and `Scale` in `brick-world` turns those into voxels. 8³ of them make a brick of 352 bytes. Empty areas store how far rays can go in each of eight directions, so they cross them in a few steps.
- **Up to ten rings of detail** surround the viewer, each twice as wide and half as fine as the last. Nine of them reach 14 km. The finest voxels are shown up to 47 m away. New versions are copied to the GPU over several frames, so that no frame is late. They grow from the inside out, and the most urgent one is built first, looking ahead in the direction of flight. Pixels switch levels at slightly different distances, which blends them.
- **Rays:** one per traced pixel finds what is visible. Every second or third pixel in each direction is traced in full, and those between start just in front of what their neighbors hit. Light is traced at half the resolution. All of this runs in compute shaders.
- **Upscaling:** frames can be traced at less than the full resolution, each shifted by part of a pixel, and collected into a sharp image.
- **Light cache:** bounced light is stored in the world, in patches of 4³ voxels, and refined by a fixed number of paths per frame. Caves are therefore smooth in motion.
- **Tests** compare the GPU tracer with one on the CPU, the fast light with brute force, and upscaling with plain stretching.

## Known problems

- In fast motion, our own upscaler (TAA) is softer than MetalFX. Less smoothing there would bring back flicker, so this needs a better idea.
- Clouds do not cast shadows yet.
- With vsync at 240 Hz, a frame that takes a little over 4.2 ms waits for the next refresh, which halves the frame rate.
- Distant trees look slightly see-through while they change their level of detail.
- Simple lighting has no bounced light, so caves are too bright and lava does not light them.
- Rendering pauses while the window is dragged or resized.
