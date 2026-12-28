# Brickstorm: plan

*What is still open, what is planned, and what is broken. What was built is in [`docs/history.md`](docs/history.md).*

## Goal

A world worth exploring on foot: varied landscapes with their own light and mood, detailed up close, visible for kilometers, and always smooth.

It becomes a survival game in an open world without an end, decided on 2026-12-27. What that means is in [`docs/ideen.md`](docs/ideen.md). The engine for it is there. The next work is one night that can be played: gather wood, make a fire, carry light, last until morning. Animals, villages, trade and quests come after that is fun.

## Rules

1. **Performance comes first.** Every change is measured before it is committed. See below.
2. **Zero crates**, dev-dependencies included. Only `std` and the system frameworks of macOS.
3. **Code that is not about the game stays out of the game.** It goes into its own crate, like `brick-ui`.
4. **Every crate has its own version** `YY.M.N`: the year without the century, the month, and a running number, for example `26.12.13`. It only helps with debugging. Raising it is optional, and nothing checks it.
5. Each step ends in something to see or to measure, with `scripts/check.sh` passing.
6. **One branch, one thing.** A second feature does not start while the first is unfinished. Ideas that are not this step go into [`docs/ideen.md`](docs/ideen.md).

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
- **MetalFX cost 2.3 ms** in a real frame, twice what it took on its own, and smeared voxels in motion. Our own upscaler takes 0.8 ms, so MetalFX was removed.
- Storing cells in small tiles brought nothing, and neither did smaller pixel formats.
- **What a corner hands on costs.** A field of flowers is about 370,000 small rectangles. With 2 numbers of half size per corner, and not 6 of full size, drawing them took 0.97 ms instead of 1.46.

**The rule for every change**

- `cargo run --release -p brick-bench` renders fixed views: several biomes, a cave, high up, and full flight. Commits older than the biomes cannot show these.
- It alternates between the old and the new version, because the GPU's clock drifts by up to 2×. Results of separate runs cannot be compared.
- A change that makes any view more than 3 % slower is not committed, unless it has a budget below or wins the time back elsewhere.
- No view may take longer than 7.2 ms, whatever it took before. Small steps add up.
- A change to rings or their rectangles also has to pass `cargo run --release -p brick-bench -- --flights`, which flies at 30 m/s and counts pixels that miss land.
- **Budget for the night sky:** 0.6 ms at 2560×1440 when it fills the whole image, for stars, dust, the moon and galaxies. Accepted on 2026-12-27. A night in the forest got 0.2 to 0.3 ms slower with it.

Larger plans keep their own files:

- [`docs/world.md`](docs/world.md): rings, holes at speed, land far away.
- [`docs/vegetation.md`](docs/vegetation.md): trees and bushes.
- [`docs/particles.md`](docs/particles.md): particles. Built, and left as it is until weather or a hand needs more.

## Now

In this order. Each item is one branch. Nothing from **Later** starts while one of these is open.

First, the land that is over the budget of 7.2 ms:

0. **Plants get cheaper where they grow thick.** `brick-bench` has shown it since 2026-12-27, when it got views of the flower field, the savanna and the jungle, and of a day that passes. A sunset in the flower field takes 7.5 ms, after 9.4 before, as shadows are now looked at less often while the sun is slow. Of what is left, drawing plants costs more than anything else that sets this land apart.

These two show in every picture:

1. **Dark corners lie on the grid of voxels.** Today they are soft across voxels. [`docs/ideen.md`](docs/ideen.md)
2. **Distant trees stay solid when the level of detail changes.** [#8](https://github.com/prodbyeagle/voxelrender/issues/8)

Then the far land, which the long view still lacks:

3. **Forests keep their height up to 3 km.** Ring 6 gets tree tops of one voxel. [`docs/world.md`](docs/world.md), section 3.

Then the rest of what already bothers, if it still does after a walk through the world:

4. The picture goes soft in fast motion. [#5](https://github.com/prodbyeagle/voxelrender/issues/5)
5. Sunlight can stay where it was after the time of day jumps. See **Bugs**.
6. Measure generation and rendering of the rebuilt land with `brick-bench`, if that has not been done since 2026-12-22.

## Saving worlds

Built on 2026-12-27, in `crates/brick-app/src/saves.rs`. Every world has a folder of its own:

```text
~/Library/Application Support/Brickstorm/
  settings.cfg          graphics, sound, controls
  presets.cfg           the player's own presets
  worlds/
    my-world/
      world.cfg         name, seed, land settings, version of the game
      player.cfg        position, direction, time of day
      waypoints.cfg
      explored.map
```

- **The land grows from the seed.** Only what the player did or changed is saved.
- **Land settings belong to the world.** `world.cfg` is written once, when the world is made. Moving a slider in the debug menu shows other land to try out: the world, its waypoints and its map stay as they are, and nothing that happens there is saved. **Neue Welt** makes a world from these settings.
- **The folder is not the name.** Two worlds may have the same name or seed. The name can be changed in `world.cfg`. The game goes on in the world that was played last, by the time of its files.
- **Deleting a world is deleting its folder**, in the menu under **Welten** or in the Finder.
- **Another version of the game** may make other land from the same seed. The game says so when it opens such a world, and changes nothing. It compares the version of `brick-app`, so a change to the land should raise that.
- **A file that cannot be read is left alone.** Only a missing file is empty. Every other error is logged, and that file is not written until the game reads it without mistakes.
- **Files are written in two steps:** a new file next to the old one, which then takes its place. This does not wait for the disk, as that would hold up a frame.
- **Options stay away from all this.** With any option, as `brick-bench` uses them, the game starts from the defaults and saves nothing. `--saves FOLDER` keeps everything in another folder, for tests.
- **Files from before** were in the folder that the game was started from. On the first start, when `Brickstorm` does not exist yet, they are copied from there, with one world for each seed. The old ones stay. If one of them cannot be read, the game says which and does not start, so that nothing is left behind.

There is no file for changes to the land and none for an inventory, as building and digging are not decided. [#11](https://github.com/prodbyeagle/voxelrender/issues/11)

## Open decisions

These block later work. No code until each is decided.

1. **How does one build and dig?** The game is a survival game, see **Goal**, and gold comes from mines. A voxel is 7.5 cm, too small to place or break one by one. One idea is bricks of 8³ voxels, 60 cm wide. [#11](https://github.com/prodbyeagle/voxelrender/issues/11)
2. **Do grass and flowers get new models?** Plants work and cost 0.8 to 1.1 ms. A remake needs a budget before it starts, as the first plants cost more than planned.
3. **When does life come in?** Animals, monsters, a visible hand, inventory and fighting need that decision, and a way to draw things that move. They also need frame time that the current views still have to spare.

## Later

Only after **Now** and the decisions above.

- **Grass and flowers**, if the remake is chosen. Same crate as today, `brick-plants`.
- **Weather:** rain, snow, thunderstorms. Rain already exists as a particle file. [`docs/particles.md`](docs/particles.md)
- **Wind** in leaves of trees, and rain that the wind moves.
- **A hand**, and what it holds. The hand is visible and moves. Nine slots at the bottom, inventory on E.
- **Animals** with a simple life of their own, then **monsters** and hitting them. Particles for dust, hits and a held tool come from the system that is already there.
- **Villages, traders on their way, gold and quests.** [`docs/ideen.md`](docs/ideen.md)
- **Heat, cold and breath**, and equipment against them, which opens the weird lands.
- Music, a theme per biome. Rain and thunder, once there is weather.
- Better small lights in caves, so that crystals light their surroundings without spots.
- Flowing water, sand and lava.

**Light, if a later step needs time back:** the sun-field search is the largest single light step. Rings do not need to be stored in full: ring *k* only needs what ring *k−1* does not cover. Shadows and the light cache must be checked before that is done.

Not planned: Windows, Linux, Intel Macs, multiplayer.

## Bugs

What else is not good enough yet, and ideas that are not planned, are in [`docs/ideen.md`](docs/ideen.md) (in German).

- In fast motion, our own upscaler (TAA) is soft. Less smoothing there would bring back flicker, so this needs a better idea. [#5](https://github.com/prodbyeagle/voxelrender/issues/5)
- Distant trees look see-through when the level of detail changes. [#8](https://github.com/prodbyeagle/voxelrender/issues/8)
- With vsync at 240 Hz, a frame that takes a little over 4.2 ms waits for the next refresh, which halves the frame rate. [#7](https://github.com/prodbyeagle/voxelrender/issues/7)
- Simple lighting has no bounced light, so caves are too bright and lava does not light them. [#9](https://github.com/prodbyeagle/voxelrender/issues/9)
- The picture stands still while the window is dragged. [#10](https://github.com/prodbyeagle/voxelrender/issues/10)
- **Sunlight can stay where it was after the time of day jumps**, as with the buttons in the debug menu. In one of six forests, 12 % of the pixels were still lit by the sun 800 frames after a jump from noon to 17:30, although the same picture without the jump has them in shadow. To see it, use seed 1 in `outdoors` in `crates/brick-render/tests/oracle.rs`.
- **The innermost ring is rebuilt often:** 76 times in a 10-second flight, with a mean of 40 ms and a worst case of 420 ms per ring (CPU, background threads). Rings are stored whole, so that a part they share with the finer ring is built twice.
- **Caves are off by default** (`caves = 0`). The slider stays; the cave view in the benchmark sets `caves=1`.
- Forests end at 1.5 km. From 1.5 to 3 km the ground is only speckled. [`docs/world.md`](docs/world.md)
