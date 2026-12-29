# Brickstorm: history

*What was built, and how it works today. What is still open is in [`PLAN.md`](../PLAN.md).*

Working name. An endless voxel world for Macs with Apple silicon, in Rust, with zero crates.

## Goal that this work served

A world worth exploring on foot: varied landscapes with their own light and mood, detailed up close, visible for kilometers, and always smooth.

The original aim was a voxel engine with an endless world and a very long view, without the frame rate falling apart. That is in place. Later steps added a game around it.

## 0. Small tools: done

- **Sun view** (debug view "Sonne"): faces toward the sun are yellow, faces turned away are blue, and an arrow in the top right corner points to the sun as seen from the camera. A ring means the sun is behind the camera.
- **Water in the world** ("Wasser in der Welt", page "Land"): without it, there are no water voxels, and seas and lakes are bare ground. Water plants are left out. Tested on the lake: the bed is sand. "Wasser aus" only turns off the shading of water and is kept.
- **Zoom:** hold R in the game, the mouse wheel zooms further, in steps of 10 % (`zoom.rs`). The mouse slows down with the zoom.

## 1. Performance: done

The renderer finds what each pixel sees by drawing rectangles instead of tracing rays, and sunlight has the full resolution. [`renderer-bericht.md`](renderer-bericht.md) tells (in German) why.

Ideas that are left, for 240 Hz or when a later step needs time back:

| Idea | Expected gain |
|---|---|
| Coarser plants from 8 m on instead of 11 | 0.2 ms in meadows, but they look coarser |
| Rule out groups of clusters at once | 0.2 ms |

## 2. Walking: done

Walk, sprint, jump, sneak and swim, with collision. G switches to flying. The player is 0.65 m tall by default, because most trees are only 3 to 8 m high. It was 0.5 m until 2026-12-27, with the eyes at 46 cm, right among the ears of tall grass. Now they are at 60 cm. Size, speed, jumps and gravity can be changed in the menu. Ledges of up to a quarter of the player's height need no jump, and sneaking does not walk off edges. It costs nothing on the GPU and under 0.1 ms on the CPU.

Plants do not block the way.

## 3. Biomes and terrain: done, land rebuilt 2026-12-22, mountains 2026-12-28

Maps of temperature, moisture and magic choose one of 14 biomes: meadow, flower field, forest, cherry grove, autumn forest, swamp, jungle, taiga, mountains, snow, savanna, desert, magic forest and mushroom land. Temperature comes first, as in Minecraft: it cuts the land into zones, and moisture only splits each zone. Where two biomes meet, they blend over a stretch of ground rather than a line. The color of the ground goes over from one to the other, as every two materials of the ground also come mixed in seven steps (`mix` in `brick-world/src/material.rs`), while trees and flora of both stand next to each other. Patches of pure ground looked like stains from above. Biomes whose climates lie too close together would only exist as such a mix: with four more biomes, there was no cherry grove left without the flower field in it. So the flower field moved to a warm, dry climate, blends got narrower, and a test looks for every biome in eight worlds. Each has its own sky, light, haze and color grading, which blend over about 60 m. Colors are in `assets/materials.cfg`, biomes in `assets/biomes.cfg`, trees in `assets/trees.cfg`. The running game picks up changes to all of them.

**The player is little more than half a meter tall**, so land in real sizes looks empty and far too large. Mountains are 150 m wide and 80 m high, hills 60 m wide, and biomes are several hundred meters across. The setting `land_size` scales all of it at once, heights included.

**The shape of the land** comes from `brick-gen/src/land.rs`, in meters, and looks like a game rather than a photo, as in Minecraft. The old land had crests 75 m wide and up to 57 m high, and more with the slider, so mountains were patches of crumpled rock on flat plains.

- A map of how far inland a place is makes seas, coasts and plains. Mountain ranges follow the lines of a second map where a third allows them. All maps bend along one warp, so coasts and ranges wind.
- **Far from the sea, land rises** by up to 12 m more, so that the lowland is not all at one height. It sinks again towards lakes, whose banks would be walls otherwise.
- **Mountains** cannot be walked up just anywhere. The player climbs slopes of up to 63° without a jump, and 20 % of all straight ways to a summit were open to them, 78 % with jumps, while mountains were round. Now it is none, but nearly every summit has some way up with jumps for those who look for it. `mountains_cannot_be_walked_straight_up` guards that, and `cargo test --release -p brick-gen climbs -- --ignored --nocapture` counts the ways.
  - **Ridges** are octaves of noise with a crest where each is 0. Finer ones only show near the crests of coarser ones, so ridges are rough and valleys smooth. The largest octave has peaks instead, as its crests would run in rings.
  - **Ridges reach out into the plain** further than the valleys between them, as the height of the range is added to the ridges and not multiplied with them.
  - **Walls** of about a quarter of the height stand one above the other, with room for snow, grass and trees between them. They are not everywhere, and start at other heights elsewhere.
  - **Ledges and blocks** break up the walls. Both need to know how steep the ground is, also where only the slow maps rise. So those carry their slope along (`Slow::tilt`), which also keeps trees off the walls.
  - **Mountains stay away from rivers,** which run in valleys between them. They cut through the middle of mountains before.
  - **Far away,** octaves that are too fine to show count as their mean. Mountains would be lower there otherwise, and grow as one comes closer.
- **Each biome has its kind of land:** meadows are plains, forests, taiga, cherry groves and magic forests are hilly, savannas and deserts have mesas in layers of rock, and deserts dunes (`hills`, `cliffs`, `mesas`, `dunes` and `terraces` in `assets/biomes.cfg`, where `terraces` is how many ledges walls have). Biomes with magic and those without are blended apart and then over the wide edge of magic lands: blended like biomes, hills changed height within a few meters, which looked like cracks.
- **Cliffs** cross the lowland: steep on one side, with a ledge, and gentle on the other. Hills decide where along the line they are high, so they start and end somewhere.
- **Landmarks** (`brick-gen/src/landmarks.rs`) stand in up to one of two squares of 14 m: boulders, rock spires and arches, stone circles, giant trees, fallen trunks, ice and crystals. Each biome has its own mix in `assets/biomes.cfg`.
- **Rivers** run along the zero lines of a fourth map, which three small warps bend one after the other. One warp of the same strength would fold the land over itself. Its slope turns the noise into a distance in meters, so rivers have the same width everywhere. Banks rise from the water, and then the sides of the valley, which get wider where the land is higher. Where the warp folds the land over itself, rivers fade out, as they would show up there several times. Lakes lie in basins of the lowland.
- **Snow and ice:** snow gets thinner towards where it is warmer, as a mixture, too. Ice is a closed sheet with a slightly wavy edge: the climate changes so slowly that a little noise broke it up into floes over a hundred meters.
- **Shores:** grass reaches down to rivers and lakes, with sand only in places, and beds are sand. Only the sea has wide, flat beaches.
- **Caves** are off by default for now. When on, they reach no deeper than 24 m below the ground. In mountains they would otherwise fill 80 m of rock, and the walls of all of them are drawn: rings ran out of room for rectangles and showed holes. Entrances are rare, or tunnels just under the ground would lie open as trenches.
- **Shares are exact:** when a world is made, thresholds are taken from 3000 places far apart, so 30 % sea means 30 % sea, whatever the other settings.
- **The page "Land" in the debug menu** shows 14 settings, and all 36 with the switch "Alle zeigen": land, mountains, hills and valleys, water, strange land and caves. One slider, "Steilheit", goes from round mountains to walls of rock. It took the place of four that only made sense together. Seventeen presets of the group "Gelände" each set all of the first four groups, so that nothing is left of the one before. A map of 1 to 20 km sits next to the menu and shows changes at once, also far away. The world is built anew when a slider is let go.
- **Pictures without the game:** `PREVIEW_OUT=folder cargo test --release -p brick-gen preview -- --ignored` draws maps and a view.

**Generating is faster.** The maps use 2D gradient noise, which brings its slope along and needs half the work of the 3D noise before. Mountains, hills and bumps are worked out every third of a meter, once for all bricks around, with smooth curves in between. Straight lines in between showed as a pattern of bare rock along the crests of dunes. Caves look up their two noises at the corners of a brick only and blend those, which also makes tunnels rounder. Trees are copied from models instead of worked out for every voxel.

## 3a. Weird lands: done 2026-12-27

For two days the world was a hundred planets instead of one without an end. That was given up, see [`ideen.md`](ideen.md), but its biomes stayed. There are 13 more, which only exist far from the start.

- **Everyone starts in the usual world, and has to search for the weird one** (`Land::weirdness_at`). Every place has a weirdness from -1 to 1, and so has every biome (`weirdness` in `assets/biomes.cfg`). Up to 0.25 the land is usual. The weird biomes are at 0.5, 0.75 and 1. There is none within 3 km of the start. Magic forests and mushroom land begin at about 1.5 km, too. Up to 6 km it is 6 % of the land, up to 12 km 13 %, and further out 17 %. It comes as islands with the weirdest land in their middle, so one sees it coming. A test holds these shares.
- **Biomes of different steps are chosen apart**, like those with magic. All 27 in one climate would have been one mix, as more than about 14 do not fit between hot and cold. The kind of land blends over a much wider band than the ground, or there would be walls.
- **Forms of land that nothing else has:** towers of rock, gorges, round hills, and ground made of columns (`towers`, `canyons`, `domes`, `columns`). The first ones were pure formulas: smooth walls, and rivers that cut through them like a knife. Now outlines have clefts, sides have ledges, rubble lies at the foot, and all of it keeps away from rivers. A test counts how much of the land is steep.
- **Only trees that are around get models** (`Terrain::grow_trees`). With all of them grown at the start, the world took 9 % longer to load. Now it is about 4 %.
- **Landmarks** of their own: ribs of something huge, chimneys of lava, monoliths, claws and plates of rock.
- **Lava is water** with a `water_glow` of 2.
- **Dark lands glow.** `dark` takes away light of the sky, and `glow` makes crystals and plants brighter there, so that they light up the ground around them.
- **Grass has 16 colors** instead of 8. For that, the voxel of a plant has one bit less for its shape. With 29 of 32 shapes, there is little room left.

**Forests keep their height up to 3 km (2026-12-28).** In the first ring without trees, voxels are about as high as a tree, and one on top of the ground stands for a tree top, with the clearings and edges of the forests closer by. See [`world.md`](world.md), section 3.

## 3b. Light

In a forest frame at 6.4 ms on average (1440p, path tracing), light costs about 2.1 ms: shadows 1.2 ms (sun fields 0.5 ms of that), light cache 0.5 ms, indirect light 0.3 ms, smoothing 0.1 ms. Measured with the switches: "Einfach" removes the light cache and indirect light (about 0.5 ms saved at 720p) and keeps shadows. Shadows off removes the sun-field search (about 0.2 ms). Both together save about 0.8 ms at 720p.

- The light cache traces 320 × 180 paths per frame at up to 60 FPS, fewer at higher frame rates, and a quarter of them once the view has rested.
- The sun-field search is the largest single light step.

**The sky** (`brick-render/src/heaven.rs`, `heaven.metal`): the sun and the moon are balls of voxels, and other galaxies are discs of them. They are drawn once into small pictures, and the sun eight times a second, as its surface moves. Stars of three sizes twinkle and turn with the sky, a band of dust lies across it, and now and then a star falls. Compared with the square sun and plain stars before, it costs 1 to 2 % by day and 4 to 5 % at night, and 0.6 ms if the night sky fills the whole image.

## 4. A proper game around it: done

- **Main menu,** pause on Escape or when switching to another app, and settings in four pages with four levels of quality. The debug menu with everything else stays on Tab.
- **Loading screen,** until all rings around the player are there and the light has settled. Behind it, rings are built whole instead of growing, on all cores, and the world is there after about 3 seconds. The log says how long it took. None of it depends on the frame rate:
  - Rings are copied to the GPU in one go (`fill_world`). Spread over frames, as in the game, a ring took about 30 of them: 4.7 seconds in all at 60 Hz, 11 at 30, and forever while the window was hidden.
  - Nothing is drawn behind it until all rings are there. The 45 frames in which light settles then follow as fast as the GPU can draw them.
  - Models of trees are grown on all threads before the first ring that shows them. Before, threads waited for each other to grow the same few, which took 0.6 seconds.
- **Anti-aliasing:** off, FXAA or TAA (our own upscaler).
- **Post-processing:** bloom, sharpening, dark corners, color fringes, film grain. All but bloom are off by default and then cost nothing. Bloom has a budget of 0.3 ms and costs about 0.25.
- **Camera:** film grain can stand still ("Filmkorn-Art"), so the picture is a still that does not crawl. Motion blur ("Bewegungsunschärfe") smears the picture along the camera's movement, with the distance of each pixel from the depth buffer. It costs nothing while the camera rests or when it is off. Moving at 20 m/s it costs about 0.15 ms of overhead plus up to 0.45 ms at 2560×1440, and it shows only camera motion, not moving voxels. The eyes can also lag behind the mouse ("Mausverzögerung", off by default). Movement and sound follow the camera directly.
- With shadows off, sides that face away from the sun are no longer darker.

## 5. Nature

1. **Sky in voxel style: done.** The sun, the moon and the stars are in section 3b. Blocky clouds that the wind moves and one can fly above cost under 0.1 ms, because their pattern is worked out once.
   - **Cloud shadows:** the way from a surface to the sun meets the flat layer of clouds at one point, and the four blocks around it dim the direct sun, down to 35 % under a full cloud. `compose` does this in every frame and nothing stores it, so shadows move with the clouds. Light bounced off other surfaces ignores clouds.
2. **Fog on the ground: done.** Thick at night and in some biomes, almost gone at noon. `fog` in `assets/biomes.cfg`, and a slider.
3. **Plants: done,** but they cost more than planned. See below.
4. **Water: done.** Waves that the wind makes, a color for every biome, and a bed one can see. See below.
5. **Particles: built, not weather.** Snow, sources such as fire, a testing ground, an editor, and the air of each biome. [`particles.md`](particles.md).
6. **Wind** moves clouds and plants. Leaves of trees and rain are left.

### Water

- **Waves:** one picture of 256² pixels, made of 220 waves when the game starts. The shader lays it over itself at four sizes, each drifting another way, and once more, much wider, for gusts. Foam and the lines of light on the bed come from the same picture. Twelve waves worked out per pixel looked like rows from above, and cost twice as much.
- **Wind:** makes waves higher, and only a little faster. A breeze is the normal state. Even at 30 m/s in a storm, they roll instead of racing. Without wind, water stands still.
- **Color map:** every ring comes with a map of 49² points that holds color, clarity, depth, room for waves and glow. It takes 2 to 3 ms on a background thread. `water`, `clarity` and `water_glow` in `assets/biomes.cfg` set them, and they blend between biomes. Out at sea, all water turns blue.
- **Surface:** it stays flat for rays of the tracer, so nothing else there had to change. What is mirrored is traced at the resolution of the light, and the long waves bend where a pixel looks it up.
- **Waves as columns:** within 28 m, waves are columns one voxel wide whose tops sink below the still surface in steps of half a voxel, so that they move as terraces. They are higher than real ones: 1.5 voxels in a breeze, up to 5 in a storm. Each frame, a map of 768² voxels around the camera holds every column's top, how near it is to a crest, and how far it is to land. A separate pass then follows each pixel's ray down to the first top or side it hits, skipping 4×4 blocks it stays above. Inside `compose`, the same loop made the whole shader slower. The map is made in every frame, also without water: when the CPU asked first whether there was any, waves came a frame late.
- **Style:** blocks, not a photo. Tops are flat and mirror, sides are a little darker, the sun lights up single squares, and water mirrors half of what real water would. Shading comes from the columns, not from patterns on top, so that open water does not show the repeating picture from afar. The lines of light on the bed come in three shades and fill whole sides of voxels, from above and from within the water.
- **Foam:** a seam along the shore that waves push up and pull back every few seconds, broken up at its edge, and caps on crests in strong wind. Waves sink to nothing within 4 voxels of land.
- **Bed:** it is a height field, so a ray needs one look per layer of voxels. Where the map says that it is too deep to see, there is no ray.
- **From below:** a round window to the sky with a blocky rim, and shafts of light. Rays go through water while the camera is in it.

**Cost:** without water in view, only the map. Budget: 1.5 ms at 2560×1440 and 100 %. Measured: 1.3 ms at a lake and at sea; before the columns, 1.0 and 0.75. Of that, the map takes 0.2 ms and following rays to columns 0.35 ms at sea, 0.5 ms in strong wind. Measure with nothing else on the GPU: a benchmark running next to it doubles all numbers.

### Trees

54 kinds of trees, bushes and giants, grown once by `brick-trees` and then placed all over the world. `assets/trees.cfg` describes them, and `kinds`, `shrubs` and `giant` in `assets/biomes.cfg` say what grows where. [`vegetation.md`](vegetation.md) explains how. They have no wind yet.

The map was built while the trees were still formulas. After the new models landed, the map had to be brought up to date.

### Plants

29 kinds, from grass over poppies and sunflowers to glowing mushrooms, drawn by `brick-plants` with voxels of 1.25 cm. `flora` in `assets/biomes.cfg` says what grows where.

- The world only stores which plant and which slice of it fills a voxel. Everything else is in the models, which are stored once. From those voxels, the GPU makes a map of what grows in each square. Rays towards the sun still look for plants in voxels.
- The land is divided into squares of about 40 cm with room for one plant each. It stands anywhere in its square, so no rows are visible. Roots reach down over a step, and plants that would hang in the air are left out.
- Light treats plants as flat ground. They cast shadows on the ground, but not on each other.

**Cost:** about 0.8 ms in a forest and 1.1 in a meadow, at 2560×1440 and 100 %. With rays it was 2.9 ms in a meadow at 60 %. They are drawn as rectangles now. Close by, they show all of their voxels of 1.25 cm.

## 8. Sound: done

Things are heard because of where they are, not because of the biome one stands in. The beach behind the forest is there before one sees it: quiet and dull from 40 m on, and louder, brighter and wider on the way.

- **Far away:** a thread asks the generator what there is within 54 m, on a grid of 3 m, whenever the player has moved by 2 m. That takes 3 ms. Water that covers little ground is a pond and only trickles, also near the coast. Waves carry 48 m, streams 18 m and ponds 10 m. Surf, streams, lakes, leaves, needles and sand add up from there, by distance and direction. Each plays as two voices, which move apart when it is all around.
- **Close by:** four rays per frame through the loaded voxels tell how closed a place is, which decides on echo and on how much of the outside is heard, what is behind a wall, and where lava is. Caves have no sound of their own besides echo and drops.
- **Now and then:** animals, creaking wood and waves that break come from a fitting place nearby. `sounds` in `assets/biomes.cfg` says how often.
- **Body:** steps follow the distance walked and the material under the feet. Jumps, landings, wading, strokes and dives are heard, too. Under water, the rest of the world gets dull, more so further down.
- **Sounds** are recordings under CC0 in `assets/sounds`, 7 MB in all. macOS decodes them, on three threads at the start. Sounds made from noise and tones were tried first, and did not sound good enough.
- **The mixer** runs on the thread of the sound device, which neither waits nor allocates. Tests let it play into memory instead.

**Budget:** nothing on the GPU, 0.1 ms per frame on the main thread, 5 % of one core for mixing. Measured: 0.03 ms, and under 1 % for 40 voices. Runs with `--frames`, and images without a window, have no sound.

The debug menu shows everything that can be heard, where it is and how loud, and plays every sound.

## 9. Map and waypoints: done

M opens a map: a round piece of the world as a model on a table, made of blocks. `brick-map` draws it, and `brick-app/src/map.rs` handles the mouse and the waypoints.

- **It asks the generator, not the loaded world.** `Terrain::overview` says for every column how high it is, what it is made of and what stands on it. So any place can be shown at once, also 10 km away. Trees and landmarks are the real ones, at their real places, as long as blocks are no wider than 3.2 m. Bushes show up close. Further away, blocks stand in for trees, of the kinds that grow there and in the color of their leaves. A column of the map knows one piece of a tree: where it starts, how far bark reaches and where it ends. Trunks are crooked, so that a column may hold a part of one without its foot.
- **Ten levels of detail**, with blocks from 15 cm to 77 m, so that there are always 130 to 260 of them from one side to the other. Every block also knows what the next coarser level shows in its place. A new level starts in that shape, and then its blocks take their own, from the middle outwards. So nothing jumps while zooming.
- **Heights are raised from far away**, up to 8 times. Mountains 80 m high would be flat on a map of 9 km.
- **Tiles** of 32² blocks are made on up to 5 threads, which only work while the map is open. 1024 of them fit into 22 MB.
- **Land keeps its shape.** A mountain between the eye and the middle hides it, and one turns or tilts the view. What marks a place, such as the player and waypoints, is drawn in front of all land. Mountains ducked before, and land came down to one height towards the edge, which wobbled while the view moved.
- **The land is cut off at the edge,** with a wall of its rock down to a little below the height that the eye looks at, which fades at its foot. Without it, one looks into a mountain at the edge from below.
- **Survival and Creative:** the setting `map_mode`, and a switch on the map. In Survival, land that nobody has seen lies under a sea of fog, without its name, height or shape. The player sees 44 m far, and a meter further for each meter above the sea, up to 140 m. `explored.rs` keeps squares of 4 m, coarser ones for looking at more land, and a file `explored.map` for each world. What is new clears up when the map is opened. Nobody can travel to where they have never been.
- **Shadows of clouds and waves keep their place** in the world while the view zooms. Patches of the next size take over from those of the last one. They followed the width of the land before, and slid over the ground.
- **Closing** takes 0.4 s. The land sinks over the world, in which the player already moves.
- **Drawing:** every frame, two compute steps find the height of each block and how far up the shadow of others reaches. Vertex shaders then turn blocks into columns with a top and the two sides that face the eye. Four samples per pixel keep edges smooth, and take no memory on Apple GPUs. Light follows the time of day, but never gets too low or too dark to read the land.
- **The world stands still behind it** and is not drawn, so the map has the GPU for itself. H or Tab shows the statistics there, too, with the level of detail and the tiles.
- **Waypoints** have one of 12 colors and a name, which are guessed from the place. On the map and in the world, each is a square on its corner in its color. They are kept for each world in `waypoints.cfg`. One can walk there, or travel at once.
- **The way there:** a column of light in the world, `show_beacon` in `shaders/post.metal`. It hides behind what is closer. Without a target, this step and its texture do not exist.
- **Pictures without the game:** `brickstorm --map 700 --screenshot map.png`, and `PREVIEW_OUT=folder cargo test -p brick-map pictures -- --ignored` for many places and times of day.

**Cost,** measured on 2026-12-24 with other work on the Mac, so rather too high: the map takes 2.2 to 5 ms at 2560×1440, most of it from 1 to 5 km of land. The column of light takes about 0.4 ms while there is a target, and nothing otherwise. No view of `brick-bench` got slower than its noise, from −1.5 to +1.0 %.

## How it works today

| Crate | Responsibility |
|---|---|
| `brick-sys` | Bindings to macOS frameworks, written by hand |
| `brick-audio` | Sound engine: mixer, echo, hearing with two ears. Knows nothing about the game |
| `brick-core` | Math, settings, logging, statistics, PNG |
| `brick-gpu` | Safe wrapper around Metal |
| `brick-world` | Voxels, bricks, rings, CPU ray tracer for tests |
| `brick-plants` | Models of all plants, and how they are placed |
| `brick-particles` | Effects made of small cubes, and how they move |
| `brick-trees` | Grows the models of all trees and bushes, at every level of detail |
| `brick-gen` | Terrain, biomes, which tree stands where, and loading it all around the viewer |
| `brick-render` | The image: rectangles, ray tracing, light, water, sky, particles, anti-aliasing |
| `brick-map` | The map: land as a model made of blocks, at any scale |
| `brick-ui` | Components for menus and the HUD, independent of the game: cards, buttons, sliders, dropdowns and so on, each with its properties. [`ui.md`](ui.md) lists them. The look is in `theme.rs` and is the same everywhere: coal, stone and bone, with a little brass for what is chosen. Menus are dark, or light with a setting. Two looks before it were dropped: one that followed the biome was restless, and one with walls of bricks, gold buttons and icons was too playful. Everything is drawn on one grid of pixels. Fonts are drawn in `font.txt` and `small.txt`, and larger sizes are made from them with Scale2x. Letters and pictures share one texture, so a picture is one rectangle for the GPU. No screen shows icons at the moment. Those in `assets/icons` are still built in: `cactus.png` is `icons::CACTUS` in the code |
| `brick-app` | The game: window, input, camera, menu |
| `brick-bench` | Compares the speed of the working tree with a commit |

- **Voxels** are 7.5 cm wide, or from 1.25 to 20 cm by a setting. Plants need at least 5. The generator counts in steps of 5 cm, and `Scale` in `brick-world` turns those into voxels. 8³ of them make a brick of 352 bytes. Empty areas store how far rays can go in each of eight directions, so they cross them in a few steps.
- **Up to ten rings of detail** surround the viewer, each twice as wide and half as fine as the last. Nine of them reach 14 km. The finest voxels are shown up to 47 m away. New versions are copied to the GPU over several frames, so that no frame is late. They grow from the inside out, and the most urgent one is built first, looking ahead in the direction of flight. Each is asked for shortly before there is room for it, so that it is made for where the camera is. Where a ring is late, the next coarser one stands in.
- **Rectangles:** when a ring arrives, the GPU covers everything that shows with rectangles, a cluster of them for each cell. It takes over what the last version of the ring had, and spreads new bricks over frames, 5000 in each. In every frame it picks the clusters in view, leaves out those that were hidden in the last image, draws the rest, and then looks at the hidden ones again. Each ring shows what lies between two distances. See `shaders/mesh.metal`.
- **Sunlight** is found once for each side of a voxel, see `shaders/sun.metal`, so shadows have the same grid as colors. Each side aims 32 rays at the sun, spread over the side and over the sun, and is as bright as the share that arrives. It remembers them in a table of the world, so shadows only change when the sun or the world does. While the sun moves, only the newest rays count, up to 8, and a side sends a new one every 4 to 16 frames: the slower the sun, the longer it waits (`sun_pace`). All sides use the same directions: random ones made neighbors differ, which showed as dots when the sun was low. Plants cast the shadow they have without wind. Bounced light has a quarter of the resolution along each axis, and is smoothed. All pixels of a side of a voxel read it at the middle of that side, so dark corners and light from other surfaces have the same grid as colors. Where the middle is hidden or out of view, each pixel blends the light around itself, as plants and water do.
- **Upscaling:** frames can be traced at less than the full resolution, each shifted by part of a pixel, and collected into a sharp image.
- **Light cache:** bounced light is stored in the world, in patches of 4³ voxels, and refined by a fixed number of paths per frame. Caves are therefore smooth in motion.
- **Tests** compare the GPU tracer and the rectangles with a tracer on the CPU, the fast light with brute force, and upscaling with plain stretching.

**Mipmaps** do not apply: surfaces have no textures. The levels of detail do the same job, and their reach is a setting.
