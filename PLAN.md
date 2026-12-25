# Brickstorm: plan

*Working name. An endless voxel world for Macs with Apple silicon, in Rust, with zero crates. Plan restructured 2026-12-19.*

## Goal

A world worth exploring on foot: varied landscapes with their own light and mood, detailed up close, visible for kilometers, and always smooth.

## Rules

1. **Performance comes first.** Every change is measured before it is committed. See below.
2. **Zero crates**, dev-dependencies included. Only `std` and the system frameworks of macOS.
3. **Code that is not about the game stays out of the game.** It goes into its own crate, like `brick-ui`.
4. **Every crate has its own version** `YY.M.N`: the year without the century, the month, and a running number, for example `26.12.13`. It only helps with debugging. Raising it is optional, and nothing checks it.
5. Each step ends in something to see or to measure, with `scripts/check.sh` passing.

## Performance

**The goal** is 120 frames per second at 2560×1440 and 100 %, without guessed pixels, which leaves 8.3 ms. `brick-bench` fails above 7.2, because a warm MacBook Air takes about 15 % longer.

**Where we are.** GPU time per frame in ms, 2560×1440, 100 %, path tracing, M5 with 10 GPU cores, best of three rounds. Before, only one pixel in 16 was looked at for certain, and light had 640×360 pixels. Now both are exact for every pixel.

| View | Rays, partly guessed | Rectangles, exact |
|---|---|---|
| Meadow, forest | 7.2, 7.5 | 6.2, 6.7 |
| Sprint: magic forest, forest, meadow | 6.1, 6.8, 6.2 | 5.5, 6.3, 5.6 |
| Lake, sea | 7.3, 4.8 | 6.6, 4.8 |
| Cave, high up | 3.9, 6.0 | 3.5, 5.7 |

**In full screen**, `brickstorm --fullscreen --frames 2500 --biome zauber --walk 10` measures what the player gets. Over five minutes of sprinting, a frame takes 6.8 ms on average and 9.5 for the slowest percent, and none took longer than 16.4. With the frame rate limited to 120, every frame came on time in the magic forest, and 99.3 % did in the forest.

**What costs time** while sprinting through the forest, in ms:

| Part | |
|---|---|
| Finding what each pixel sees, with plants | 2.1 |
| Sunlight | 0.6 |
| Bounced light | 1.0 |
| Putting colors together | 0.8 |
| Smooth edges | 0.8 |
| Bloom and the final image | 0.4 |
| Rectangles of new land, only while it loads | 0.5 |

**Heat matters.** After a few minutes, a MacBook Air takes about 15 % longer for the same frame. A limit of 120 FPS keeps it cooler, and frames come evenly.

**What we know**

- **Rectangles beat rays** for what the camera sees. Exact rays for every pixel took about 7 ms in a forest without plants. Drawing it takes 1.4, once everything hidden is left out. Rays are still right for shadows and bounced light.
- **One ray per thing, not per pixel.** Sunlight belongs to the sides of voxels. Pixels of the same side share one ray, and sides keep their answer between frames. That cut the rays towards the sun to a fifth of their time.
- **What belongs to the world is stored in the world.** Shadows that were carried along from pixel to pixel got dragged over the ground by slow movement.
- **Collect work before doing it.** Rays that only a few pixels of a tile need leave all others waiting. A list of them for the whole image does not.
- What is behind the camera is not drawn. It stays in memory, for turning around and for the shadows it casts into view.
- **The M5's ray tracing units do not help.** A prototype that gave them our bricks as boxes drew the same image ten times slower than our own tracer, and took 4 to 13 ms to prepare each newly loaded ring.
- **MetalFX costs 2.3 ms** in a real frame, twice what it takes on its own, and smears voxels in motion. Our own upscaler takes 0.8 ms and is closer to the truth in motion. MetalFX remains as an option.
- Storing cells in small tiles brought nothing, and neither did smaller pixel formats.

**The rule for every change**

- `cargo run --release -p brick-bench` renders fixed views: several biomes, a cave, high up, and full flight. Commits older than the biomes cannot show these.
- It alternates between the old and the new version, because the GPU's clock drifts by up to 2×. Results of separate runs cannot be compared.
- A change that makes any view more than 3 % slower is not committed, unless it has a budget below or wins the time back elsewhere.
- No view may take longer than 7.2 ms, whatever it took before. Small steps add up.
- A change to rings or their rectangles also has to pass `cargo run --release -p brick-bench -- --flights`, which flies at 30 m/s and counts pixels that miss land.

## Next steps

In this order. Two larger plans have files of their own, both for issue #23:

- [`docs/world.md`](docs/world.md): how the rings work, why there were holes at speed, and how the land far away gets better.
- [`docs/vegetation.md`](docs/vegetation.md): dense, natural forests from tree models. Trees, bushes and where they grow are built. Wind in trees is left.

### 0. Right now

- **Merged `origin/main`** (PR #19, shadows, light cache and the timeline) into the terrain branch. The terrain itself is still uncommitted.
- **Timeline panic fixed:** the step colors overflowed a `usize` in debug builds. Release builds wrap silently, which is why it was not seen there.
- **Sun view** (debug view "Sonne"): faces toward the sun are yellow, faces turned away are blue, and an arrow in the top right corner points to the sun as seen from the camera. A ring means the sun is behind the camera.
- **Water in the world** ("Wasser in der Welt", page "Land"): without it, there are no water voxels, and seas and lakes are bare ground. Water plants are left out. Tested on the lake: the bed is sand. "Wasser aus" only turns off the shading of water and is kept.
- **Zoom:** hold R in the game, the mouse wheel zooms further, in steps of 10 % (`zoom.rs`). The mouse slows down with the zoom.
- **Closed:** at the sea spot of seed 1 (1600, 2240) nothing was drawn, not even the bed. Measured again on 2026-12-23: water and bed are both there, and no land is missing. The cause was never found, as it does not happen any more.
- **Open:** the benchmark numbers from before the merge (lake +63 %, sea +82 %) are not valid any more against `origin/main`. Measure again before any commit.

### 1. Performance: done

The renderer finds what each pixel sees by drawing rectangles instead of tracing rays, and sunlight has the full resolution. `docs/renderer-bericht.md` tells (in German) why.

Ideas that are left, for 240 Hz or when a later step needs time back:

| Idea | Expected gain |
|---|---|
| Coarser plants from 8 m on instead of 11 | 0.2 ms in meadows, but they look coarser |
| Rule out groups of clusters at once | 0.2 ms |
| Generate frames in between with MetalFX | Smoother, but with input delay, and MetalFX is slow and soft here |

### 2. Walking: done

Walk, sprint, jump, sneak and swim, with collision. G switches to flying. The player is 0.5 m tall by default, because most trees are only 3 to 8 m high. Size, speed, jumps and gravity can be changed in the menu. Ledges of up to a quarter of the player's height need no jump, and sneaking does not walk off edges. It costs nothing on the GPU and under 0.1 ms on the CPU.

Plants do not block the way.

### 3. Biomes and terrain: done, land rebuilt 2026-12-22

Maps of temperature, moisture and magic choose one of 14 biomes: meadow, flower field, forest, cherry grove, autumn forest, swamp, jungle, taiga, mountains, snow, savanna, desert, magic forest and mushroom land. Temperature comes first, as in Minecraft: it cuts the land into zones, and moisture only splits each zone. Where two biomes meet, they blend over a stretch of ground rather than a line. The color of the ground goes over from one to the other, as every two materials of the ground also come mixed in seven steps (`mix` in `brick-world/src/material.rs`), while trees and flora of both stand next to each other. Patches of pure ground looked like stains from above. Biomes whose climates lie too close together would only exist as such a mix: with four more biomes, there was no cherry grove left without the flower field in it. So the flower field moved to a warm, dry climate, blends got narrower, and a test looks for every biome in eight worlds. Each has its own sky, light, haze and color grading, which blend over about 60 m. Colors are in `assets/materials.cfg`, biomes in `assets/biomes.cfg`, trees in `assets/trees.cfg`. The running game picks up changes to all of them.

**The player is half a meter tall**, so land in real sizes looks empty and far too large. Mountains are 140 m wide and 45 m high, hills 60 m wide, and biomes are several hundred meters across. The setting `land_size` scales all of it at once, heights included.

**The shape of the land** comes from `brick-gen/src/land.rs`, in meters, and looks like a game rather than a photo, as in Minecraft. The old land had crests 75 m wide and up to 57 m high, and more with the slider, so mountains were patches of crumpled rock on flat plains.

- A map of how far inland a place is makes seas, coasts and plains. Mountain ranges follow the lines of a second map where a third allows them. All maps bend along one warp, so coasts and ranges wind.
- **Mountains** are full and rounded and rise as a whole, with jagged tops. Their finer octaves fade a little where coarser ones are steep, and only the middle octaves have ridges: in the largest, ridges ran in rings around basins, in the smallest they looked like cracks. They are 45 m high by default, and rock shows from 46° on.
- **Each biome has its kind of land:** meadows are plains, forests, taiga, cherry groves and magic forests are hilly, savannas and deserts have mesas in layers of rock, and deserts dunes (`hills`, `cliffs`, `mesas`, `dunes` and `terraces` in `assets/biomes.cfg`). Biomes with magic and those without are blended apart and then over the wide edge of magic lands: blended like biomes, hills changed height within a few meters, which looked like cracks.
- **Cliffs** cross the lowland: steep on one side, with a ledge, and gentle on the other. Hills decide where along the line they are high, so they start and end somewhere.
- **Landmarks** (`brick-gen/src/landmarks.rs`) stand in up to one of two squares of 14 m: boulders, rock spires and arches, stone circles, giant trees, fallen trunks, ice and crystals. Each biome has its own mix in `assets/biomes.cfg`.
- **Rivers** run along the zero lines of a fourth map, which three small warps bend one after the other. One warp of the same strength would fold the land over itself. Its slope turns the noise into a distance in meters, so rivers have the same width everywhere. Banks rise from the water, and then the sides of the valley, which get wider where the land is higher. Where the warp folds the land over itself, rivers fade out, as they would show up there several times. Lakes lie in basins of the lowland.
- **Snow and ice:** snow gets thinner towards where it is warmer, as a mixture, too. Ice is a closed sheet with a slightly wavy edge: the climate changes so slowly that a little noise broke it up into floes over a hundred meters.
- **Shores:** grass reaches down to rivers and lakes, with sand only in places, and beds are sand. Only the sea has wide, flat beaches.
- **Caves** are off by default for now. When on, they reach no deeper than 24 m below the ground. In mountains they would otherwise fill 80 m of rock, and the walls of all of them are drawn: rings ran out of room for rectangles and showed holes. Entrances are rare, or tunnels just under the ground would lie open as trenches.
- **Shares are exact:** when a world is made, thresholds are taken from 3000 places far apart, so 30 % sea means 30 % sea, whatever the other settings.
- **The page "Land" in the debug menu** has 32 sliders: land, mountains, hills and valleys, water, ground and caves. Ten presets of the group "Gelände" set the first four at once. A map of 1 to 20 km sits next to the menu and shows changes at once, also far away. The world is built anew when a slider is let go.
- **Pictures without the game:** `PREVIEW_OUT=folder cargo test --release -p brick-gen preview -- --ignored` draws maps and a view.

**Generating is faster.** The maps use 2D gradient noise, which brings its slope along and needs half the work of the 3D noise before. Mountains, hills and bumps are worked out every third of a meter, once for all bricks around, with smooth curves in between. Straight lines in between showed as a pattern of bare rock along the crests of dunes. Caves look up their two noises at the corners of a brick only and blend those, which also makes tunnels rounder. Trees are copied from models instead of worked out for every voxel.

**Open:** measure generation and rendering of this land with `brick-bench`.

### 3b. Light is the next target

In a forest frame at 6.4 ms on average (1440p, path tracing), light costs about 2.1 ms: shadows 1.2 ms (sun fields 0.5 ms of that), light cache 0.5 ms, indirect light 0.3 ms, smoothing 0.1 ms. Measured with the switches: "Einfach" removes the light cache and indirect light (about 0.5 ms saved at 720p) and keeps shadows. Shadows off removes the sun-field search (about 0.2 ms). Both together save about 0.8 ms at 720p.

- The light cache recomputes 320 × 180 paths every frame, also when nothing moves. Fewer paths per frame, spread over frames, is the first target.
- The sun-field search is the largest single light step. Next: its memory traffic.
- Open idea: rings do not need to be stored in full. Ring k only needs what ring k−1 does not cover (about 7/8 of its cube). The tracer reads outward only, but shadows and the light cache must be checked before this is done.

### 4. A proper game around it: done

- **Main menu,** pause on Escape or when switching to another app, and settings in three pages with four levels of quality. The debug menu with everything else stays on Tab.
- **Loading screen,** until all rings around the player are there and the light has settled. Behind it, rings are built whole instead of growing, on all cores, and the world is there after about 3 seconds. The log says how long it took. None of it depends on the frame rate:
  - Rings are copied to the GPU in one go (`fill_world`). Spread over frames, as in the game, a ring took about 30 of them: 4.7 seconds in all at 60 Hz, 11 at 30, and forever while the window was hidden.
  - Nothing is drawn behind it until all rings are there. The 45 frames in which light settles then follow as fast as the GPU can draw them.
  - Models of trees are grown on all threads before the first ring that shows them. Before, threads waited for each other to grow the same few, which took 0.6 seconds.
- **Anti-aliasing:** off, FXAA, TAA (our own upscaler) or MetalFX. A resolution above 100 % is supersampling.
- **Post-processing:** bloom, sharpening, dark corners, color fringes, film grain. All but bloom are off by default and then cost nothing. Bloom has a budget of 0.3 ms and costs about 0.25.
- **Camera:** film grain can stand still ("Filmkorn-Art"), so the picture is a still that does not crawl. Motion blur ("Bewegungsunschärfe") smears the picture along the camera's movement, with the distance of each pixel from the depth buffer. It costs nothing while the camera rests or when it is off. Moving at 20 m/s it costs about 0.15 ms of overhead plus up to 0.45 ms at 2560×1440, and it shows only camera motion, not moving voxels. The eyes can also lag behind the mouse ("Mausverzögerung", off by default). Movement and sound follow the camera directly.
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

#### Trees

37 kinds of trees, bushes and giants, grown once by `brick-trees` and then placed all over the world. `assets/trees.cfg` describes them, and `kinds`, `shrubs` and `giant` in `assets/biomes.cfg` say what grows where. [`docs/vegetation.md`](docs/vegetation.md) explains how. They have no wind yet.

#### Plants

29 kinds, from grass over poppies and sunflowers to glowing mushrooms, drawn by `brick-plants` with voxels of 2.5 cm. `flora` in `assets/biomes.cfg` says what grows where.

- The world only stores which plant and which slice of it fills a voxel. Everything else is in the models, which are stored once. From those voxels, the GPU makes a map of what grows in each square. Rays towards the sun still look for plants in voxels.
- The land is divided into squares of about 40 cm with room for one plant each. It stands anywhere in its square, so no rows are visible. Roots reach down over a step, and plants that would hang in the air are left out.
- Light treats plants as flat ground. They cast shadows on the ground, but not on each other.

**Cost:** about 0.8 ms in a forest and 1.1 in a meadow, at 2560×1440 and 100 %. With rays it was 2.9 ms in a meadow at 60 %. They are drawn as rectangles now. Close by, they show all of their voxels of 1.25 cm.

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

### 9. Map and waypoints: done

M opens a map: a round piece of the world as a model on a table, made of blocks. `brick-map` draws it, and `brick-app/src/map.rs` handles the mouse and the waypoints.

- **It asks the generator, not the loaded world.** `Terrain::overview` says for every column how high it is, what it is made of and what stands on it. So any place can be shown at once, also 10 km away. Trees and landmarks are the real ones, at their real places, as long as blocks are no wider than 3.2 m. Bushes show up close. Further away, blocks stand in for trees, of the kinds that grow there and in the color of their leaves. A column of the map knows one piece of a tree: where it starts, how far bark reaches and where it ends. Trunks are crooked, so that a column may hold a part of one without its foot.
- **Ten levels of detail**, with blocks from 15 cm to 77 m, so that there are always 130 to 260 of them from one side to the other. Every block also knows what the next coarser level shows in its place. A new level starts in that shape, and then its blocks take their own, from the middle outwards. So nothing jumps while zooming.
- **Heights are raised from far away**, up to 14 times. Mountains 45 m high would be flat on a map of 9 km.
- **Tiles** of 32² blocks are made on up to 5 threads, which only work while the map is open. 1024 of them fit into 22 MB.
- **Mountains duck.** Up close, one between the eye and the middle hid everything, as it is as high as the land is wide. `bend.rs` limits how high land may be there, by how steeply the eye looks down, and lets it spring back when the view turns. Trees move with the ground at their foot, or steep slopes would pull them apart.
- **The edge fades out.** Land comes down to one height towards it, stays green on the way instead of showing rock, and fades block by block into the background. There was a cut with a wall of stone before, which filled the screen in the mountains.
- **Survival and Creative:** the setting `map_mode`, and a switch on the map. In Survival, land that nobody has seen lies under a sea of fog, without its name, height or shape. The player sees 44 m far, and a meter further for each meter above the sea, up to 140 m. `explored.rs` keeps squares of 4 m, coarser ones for looking at more land, and a file `explored-<seed>.map` for each world. What is new clears up when the map is opened. Nobody can travel to where they have never been.
- **Shadows of clouds and waves keep their place** in the world while the view zooms. Patches of the next size take over from those of the last one. They followed the width of the land before, and slid over the ground.
- **Closing** takes 0.4 s. The land sinks over the world, in which the player already moves.
- **Drawing:** every frame, two compute steps find the height of each block and how far up the shadow of others reaches. Vertex shaders then turn blocks into columns with a top and the two sides that face the eye. Four samples per pixel keep edges smooth, and take no memory on Apple GPUs. Light follows the time of day, but never gets too low or too dark to read the land.
- **The world stands still behind it** and is not drawn, so the map has the GPU for itself. H or Tab shows the statistics there, too, with the level of detail and the tiles.
- **Waypoints** have one of 12 pictures and a name, which are guessed from the place. They are kept for each world in `waypoints.cfg`. One can walk there, or travel at once.
- **The way there:** a column of light in the world, `show_beacon` in `shaders/post.metal`. It hides behind what is closer. Without a target, this step and its texture do not exist.
- **Pictures without the game:** `brickstorm --map 700 --screenshot map.png`, and `PREVIEW_OUT=folder cargo test -p brick-map pictures -- --ignored` for many places and times of day.

**Cost,** measured on 2026-12-24 with other work on the Mac, so rather too high: the map takes 2.2 to 5 ms at 2560×1440, most of it from 1 to 5 km of land. The column of light takes about 0.4 ms while there is a target, and nothing otherwise. No view of `brick-bench` got slower than its noise, from −1.5 to +1.0 %.

## Later

- **Several worlds (planets).** Switching to another planet is a new terrain with other settings, which the game can already build. Far planets in space can be plain shaded spheres, so no voxel levels of detail are needed there; only the surface uses the rings. The flat voxel grid is the main design question: planets must be large enough that their edge is never seen, and the horizon curve is only suggested. Positions far from the origin also need more precision. Rough order: (1) switch between worlds with a loading screen, (2) a space view with spheres and flight up to them, (3) the transition from orbit to the surface, with atmosphere. A gas planet needs a particle system and comes last.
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
| `brick-trees` | Grows the models of all trees and bushes, at every level of detail |
| `brick-gen` | Terrain, biomes, which tree stands where, and loading it all around the viewer |
| `brick-render` | Ray tracing, light, sky, final image |
| `brick-map` | The map: land as a model made of blocks, at any scale |
| `brick-ui` | Interface toolkit, independent of the game. Its look is in `theme.rs`, its pixel font in `font.txt`. Everything is built from what the world is made of: panels are pieces of land with turf, soil and rock, buttons are boards. The game says which materials and plants those are, from the biome where the player is (`place.rs`). A pixel of an icon is as large as one of the text next to it. Letters and icons share one texture, so an icon is one rectangle for the GPU. Icons are files in `assets/icons`: put a PNG there and build, and it is `icons::NAME` in the code and `icon = name` in `biomes.cfg` and `presets.cfg` |
| `brick-app` | The game: window, input, camera, menu |
| `brick-bench` | Compares the speed of the working tree with a commit |

- **Voxels** are 7.5 cm wide, or from 5 to 20 cm by a setting. The generator counts in steps of 5 cm, and `Scale` in `brick-world` turns those into voxels. 8³ of them make a brick of 352 bytes. Empty areas store how far rays can go in each of eight directions, so they cross them in a few steps.
- **Up to ten rings of detail** surround the viewer, each twice as wide and half as fine as the last. Nine of them reach 14 km. The finest voxels are shown up to 47 m away. New versions are copied to the GPU over several frames, so that no frame is late. They grow from the inside out, and the most urgent one is built first, looking ahead in the direction of flight. Each is asked for shortly before there is room for it, so that it is made for where the camera is. Where a ring is late, the next coarser one stands in. Pixels switch levels at slightly different distances, which blends them.
- **Rectangles:** when a ring arrives, the GPU covers everything that shows with rectangles, a cluster of them for each cell. It takes over what the last version of the ring had, spread over 16 frames. In every frame it picks the clusters in view, leaves out those that were hidden in the last image, draws the rest, and then looks at the hidden ones again. Each ring shows what lies between two distances. See `shaders/mesh.metal`.
- **Sunlight** is found once for each side of a voxel, see `shaders/sun.metal`, so shadows have the same grid as colors. Each side aims 32 rays at the sun, spread over the side and over the sun, and is as bright as the share that arrives. It remembers them in a table of the world, so shadows only change when the sun or the world does. While the sun moves, only the newest rays count, up to 8. All sides use the same directions: random ones made neighbors differ, which showed as dots when the sun was low. Plants cast the shadow they have without wind. Bounced light has a quarter of the resolution along each axis, and is smoothed.
- **Upscaling:** frames can be traced at less than the full resolution, each shifted by part of a pixel, and collected into a sharp image.
- **Light cache:** bounced light is stored in the world, in patches of 4³ voxels, and refined by a fixed number of paths per frame. Caves are therefore smooth in motion.
- **Tests** compare the GPU tracer and the rectangles with a tracer on the CPU, the fast light with brute force, and upscaling with plain stretching.

## Known problems

What else is not good enough yet, and ideas that are not planned, are in `docs/ideen.md` (in German).

- In fast motion, our own upscaler (TAA) is softer than MetalFX. Less smoothing there would bring back flicker, so this needs a better idea.
- Clouds do not cast shadows yet.
- With vsync at 240 Hz, a frame that takes a little over 4.2 ms waits for the next refresh, which halves the frame rate.
- Simple lighting has no bounced light, so caves are too bright and lava does not light them.
- **Sunlight can stay where it was after the time of day jumps**, as with the buttons in the debug menu. In one of six forests, 12 % of the pixels were still lit by the sun 800 frames after a jump from noon to 17:30, although the same picture without the jump has them in shadow. To see it, use seed 1 in `outdoors` in `crates/brick-render/tests/oracle.rs`.
- **The innermost ring is rebuilt often:** 76 times in a 10-second flight, with a mean of 40 ms and a worst case of 420 ms per ring (CPU, background threads). Rings are stored whole, so that a part they share with the finer ring is built twice.
- **Caves are off by default** (`caves = 0`). The slider stays; the cave view in the benchmark sets `caves=1`.
