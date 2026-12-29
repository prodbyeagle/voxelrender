# How the world reaches the screen, and how far

*As of 2026-12-23, for [issue #23](https://github.com/prodbyeagle/voxelrender/issues/23). Vegetation has [a plan of its own](vegetation.md).*

**In short:** the rings stay. Holes at speed came from one wrong condition and from rings that arrived too late, both fixed here. The world already reaches 14.7 km. What it lacks at that distance is not reach but forests with height, and transitions one does not see.

## 1. What there is

Nine nested cubes, the rings, surround the camera. All have 192³ cells of 8³ voxels, and every ring has voxels twice as wide as the last one. Nothing is a chunk: a ring moves in steps of 8 cells and keeps what it already had.

Default settings, 7.5 cm voxels, 1440 rows of pixels:

| Ring | Voxel | Shown up to | What it is for | Bricks, forest | Built from nothing | Moved by a step |
|---|---|---|---|---|---|---|
| 0 | 7.5 cm | 47 m | Everything one can touch, plants | 147 000 | 451 ms | 50 ms |
| 1 | 15 cm | 95 m | The same, with coarser plants | 113 000 | 323 ms | 34 ms |
| 2 | 30 cm | 189 m | Trees with trunks and clumps of leaves | 91 000 | 251 ms | 33 ms |
| 3 | 60 cm | 378 m | Trees as shapes | 72 000 | 223 ms | 29 ms |
| 4 | 1.2 m | 756 m | Trees as a few voxels | 57 000 | 242 ms | 32 ms |
| 5 | 2.4 m | 1.5 km | The last trees, one to three voxels each | 47 000 | 389 ms | 40 ms |
| 6 | 4.8 m | 3 km | Ground, with tree tops of one voxel | 47 000 | 173 ms | 29 ms |
| 7 | 9.6 m | 6 km | Ground, speckled in the color of leaves | 50 000 | 166 ms | 30 ms |
| 8 | 19.2 m | 14.7 km | Shapes of land and coasts | 50 000 | 159 ms | 30 ms |

Together, that is about 240 MB of bricks and 255 MB of cells. From ring 1 on, a voxel covers 1.7 to 3.3 pixels wherever it is shown, so no ring looks finer or coarser than the others.

**The way of a ring:**

1. The renderer asks for one (`Streamer::request`) with the camera's place and speed.
2. `Builder::advance` picks the most urgent: first rings the camera has left, from coarse to fine, then the one that lacks the most cells on any side, whether it is off center or not full. It aims 0.35 s ahead, by at most 8 cells. A new ring starts as a tower of full height around the camera and grows sideways, so that no column of land is worked out twice.
3. Eight threads build what is new. The rest is taken from the last version.
4. The main thread copies 20 MB per frame to the GPU (`Rings::copy`), which takes it about 1 ms.
5. The GPU makes rectangles for up to 5000 new bricks per frame (`build_mesh`) and takes over those that are known (`copy_mesh`). Layers of cells without new bricks cost next to nothing, so most rings are done in 1 to 4 frames.
6. Once all layers are done, the new version replaces the old one between two frames. Until then, the old one is shown, so a ring never flickers.

**Which ring shows what** is decided for each cell in `cull`: ring *k* shows cells between half its reach and its reach. Cells on the line are drawn by both rings. The finer one is in front there, as every ring counts as about a voxel further away than the finer one before it (`level_depth`). Water and level ground lie in the same plane in both, and flickered between them before. Where the finer ring has nothing, the coarser one is not left out. That is the fallback the whole design rests on. A ring that is not complete yet is filled as a box, but only shows the ellipse that fits in (`shows_cells`), so that no straight edge catches the eye.

### Keep, improve, reconsider

- **Keep:** rings instead of chunks. Memory is the same everywhere, the coarse rings are always there as a fallback, and moving a ring costs 30 to 50 ms. No measurement here speaks for chunks.
- **Keep:** swapping whole versions of a ring, and handing work to the GPU in equal parts per frame.
- **Improved here:** the condition for the fallback, and when rings are asked for. See below.
- **Reconsider later:** every ring is stored in full, although the finer one covers an eighth of it. `PLAN.md` has that idea under Later. It saves memory and building, not holes.

## 2. Holes and cracks are two problems

`find_holes` in `shaders/coverage.metal` tells them apart. For each pixel it follows a ray through the rings, with the change between them where it should be, and compares that with what was drawn:

- **Missing:** the ray hits land, and what is drawn is far behind it or sky.
- **Crack:** the same, but the ray was already inside the ground when it changed to the coarser ring. The surfaces of two rings differ in height there.
- **Coarser:** not a hole. A coarser ring stands in for one that is not there yet.

Differences that are normal between levels do not count: single leaves, the edges of trunks, and the edge of the world.

**Cracks hardly exist.** At most 17 pixels in a million, in the worst frame of all flights below. Both rings draw the cells on the line between them, and that overlap closes the gap. Skirts or stitching would cost time and solve nothing.

**Missing land was the problem,** for two reasons that made each other worse.

**The wrong condition.** Rectangles are only made up to 96 cells from the middle of a ring: a ball. The fallback asked whether a cell lies in the filled *box*. With the camera more than about 16 cells off center, there were places in view inside the box but outside the ball, which neither ring drew. `cull` now asks for both.

**Rings came too late.** At 30 m/s, ring 0 has to move every 160 ms. A ring needed at least 22 frames, 180 ms, from the generator to the screen. On top of that, up to two finished rings were waiting in line, built for where the camera had been before. Now:

- A ring is asked for 8 frames before there is room for it, and only one at a time.
- Rectangles are made for the layers that are already copied, while the rest is on its way.

The work per frame stays the same, but more frames have some. In long flights at 30 m/s, a frame takes 0.4 to 0.7 % longer on the GPU, and the slowest percent is unchanged. The views of `brick-bench` are within 0.6 %.

The same moment of a flight at 40 m/s, before on the left and now on the right. Below, the view "Löcher", with missing land in magenta:

![Holes before and after](world/holes.jpg)

**Before and after,** 10 s at 2560×1440 and 120 frames per second, pixels in a million, mean and worst frame:

| Flight | Missing before | Missing now | Coarser with the new condition only | Coarser now |
|---|---|---|---|---|
| 30 m/s over a meadow's ground | 1147, 15 286 | 1.1, 87 | 2710, 23 750 | 295, 12 795 |
| 30 m/s through a forest | 1029, 23 559 | 0.4, 22 | 3787, 51 094 | 922, 41 957 |
| 30 m/s above a forest | 5426, 41 141 | 0.4, 22 | 5525, 42 956 | 184, 14 714 |
| 40 m/s, high up | 4577, 25 286 | 1.5, 30 | 3424, 25 334 | 171, 8251 |

*Coarser* varies a lot between runs, from almost nothing to the numbers above, as it depends on how warm and busy the Mac is. In single frames, up to 4 % of the image can still be coarser than it should be. At 60 m/s, twice the planned speed, that is 1 to 2 % on average, and 10 to 19 pixels in a million are missing.

Limits that would leave holes again, and are watched in the debug menu: the room for clusters and rectangles in each ring. The fullest is at 29 %, in a forest with twice the trees.

**Arriving after a fast flight (2026-12-29).** Every new version of a ring took 16 to 20 frames to get into view, however little was new in it, as the GPU got 12 layers of cells per frame. After a flight with shift, about 20 versions are needed, one after the other. Now the work per frame is counted in new bricks, and the ring that lacks the most comes first. 5 s at 480 m/s above a forest, then a stop, until less than 0.1 % of the image is too coarse:

| | Before | Now |
|---|---|---|
| At 120 frames per second | 3.1 s | 1.1 to 1.3 s |
| Pixels that are too coarse in a flight at 60 m/s, worst frame | 2.9 % | below 0.2 % |

What is left is the time to generate the land, on eight threads.

## 3. How far, and with what

The reach is there: ring 8 ends at 14.7 km. These are the gaps, in the order in which they should be closed.

**What can be seen at that distance at all.** One pixel at 13 km is 12 m of land. Mountains are 45 m high by default, which is 4 pixels at 13 km, 9 at 5 km and 24 at 2 km. So more detail beyond 6 km would show nothing. What the far land needs are large, calm shapes and colors, and rings 7 and 8 have those. If the horizon should impress, it needs higher ranges far away, which is a question of the land (`land.rs`) and not of the rings.

| Distance | What it needs | Has it? |
|---|---|---|
| 0 to 95 m | Voxels, plants, single leaves | Yes |
| 95 to 400 m | The outline of every tree, trunks | Yes, but trees look see-through when they change (#8) |
| 400 m to 1.5 km | Tree tops as an uneven surface with height | Yes, from the same formulas as nearby, the most costly part of ring 5 |
| 1.5 to 3 km | The height of forests, their edges, clearings | Yes, one voxel for each tree top, since 2026-12-28 |
| 3 to 6 km | The color of forests, coasts, mountains | Yes |
| 6 to 14.7 km | Shapes of land against the sky, haze | Yes |

### Steps

Each is a branch of its own, small enough to throw away.

1. **Forests keep their height up to 3 km: done 2026-12-28.** Voxels of ring 6 are 4.8 m wide, about as high as a tree. Where the first ring without trees has a forest, one more voxel on top of the ground is a tree top (`Terrain::crown`). The ground under it shows the color of its leaves, except snow, which stays plain: there the tops stand out on white ground. This holds for every voxel size, as it is always the ring after the last one with trees. In ring 7, a voxel would be twice as high as a tree, so speckles stay right there.
   - Clearings and edges come from the same map as where trees stand (`tree_density`). Before, the speckles had none. Rings 7 and 8 have them now, too.
   - No tree tops stand on rock, on beaches or right above the water, and none of kinds without leaves, like cacti and dead wood. Low kinds like corals and cherries get one too, so where voxels are 6.4 m high their forests are too high rather than gone.
   - They cover less of the ground than the speckles further out, 42 % at most instead of 60 %: their sides and shadows cover ground, too. With 60 %, forests got darker and denser at 1.5 km, seen from above.
   - Cost: no view of `brick-bench` more than 3 % slower, the six flights pass, and ring 6 uses 16 % of its room instead of 15 % at a forest.
2. **Transitions one does not see.** Mixing two rings pixel by pixel was tried for #18 and cost 6 to 21 %, as the GPU can no longer rule out hidden pixels early. The next try decides for whole cells in `cull`: within a band of an eighth of the reach, a number made from the cell's place decides whether the finer or the coarser ring shows it. *Risk:* the finer cell and its coarser neighbor no longer overlap, which can open cracks. `find_holes` will tell. *Done when* cracks stay below 20 in a million and no view gets more than 3 % slower.
3. **Shares instead of single points.** A coarse voxel looks at one point in its middle. For ground that is fine, for sparse things it makes them flicker in and out from ring to ring. Tree models that are made smaller step by step solve this for vegetation, see its plan. For cliffs and landmarks, wait until it is seen to be a problem.
4. **Higher land far away,** only if wanted after steps 1 and 2.

**Budgets:** nothing here may cost GPU time in the views of `brick-bench` beyond its 3 %. Streaming keeps to one ring at a time, 20 MB and 5000 new bricks per frame. Memory may grow by 100 MB for all steps together.

**Large distances from the origin** work: places are whole numbers, and shaders count from a base near the camera. The limit is 32 bits, 160 000 km in voxels.

## 4. Measuring it again

| What | How |
|---|---|
| Six fast flights, long view and dense forest apart and together | `cargo run --release -p brick-bench -- --flights`. Fails above 50 pixels in a million on average or 300 in one frame |
| One flight of your own | `brickstorm --screenshot out.png --size 2560x1440 --frames 1200 --holes --walk 30 --biome wald` |
| How long the world takes after a fast flight | The same with `--fly 480 --above 200 --stop 600`: it stops after 600 frames, and the line `arrival` says when everything was sharp |
| Seeing it | Debug menu, page "Bild", view "Löcher": a calm color for each ring, white stripes where a coarser one stands in, **magenta** for missing land, **yellow** for cracks |
| The state of each ring | Debug menu, page "Info": filled, cells off center, room used, whether a new version is on its way |
| What takes how long | Debug menu, page "Ablauf": the timeline of generation, copying and GPU |
| In every `scripts/check.sh` | `a_ring_left_behind_leaves_no_hole` and `flying_fast_shows_no_holes`. The second counts frames instead of time, so that every run is the same |

`--flights` runs in real time at 120 frames per second, because rings arrive over a number of frames. If many frames are late, the Mac is warm or busy, and *coarser* gets worse than it is in the game. Do not run it next to the game.
