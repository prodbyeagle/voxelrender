# Vegetation: dense, natural forests

*As of 2026-12-24, for [issue #23](https://github.com/prodbyeagle/voxelrender/issues/23). Trees, bushes and where they grow are built (steps 2 to 4 and 6). What is left is in section 7.*

**In short:** trees are models that are grown once, like plants already are, instead of formulas that are worked out for every voxel. They are stamped into the rings, so light, shadows and fallback work as before. Only if wind asks for it are trees nearby drawn as instances.

## 1. How it was, and why it did not look like a forest

- **A tree was a formula:** a cylinder for the trunk, and an ellipsoid or a cone with noise for the crown. No branches, so all trees of a kind looked alike from below, which is where a player of half a meter stands.
- **There was one layer.** Nothing stood between grass of 20 cm and trees of 4 m: no saplings, no bushes.
- **Species were mixed evenly.** Chance picked one for each tree. Real forests have groups of a kind, old and young parts, and an edge with bushes.
- **It was expensive.** Every voxel near a tree asked the formula, with 3D noise.
- **Every ring made up its own tree.** Coarse voxels asked the formula at one point in their middle.
- **They end at 1.5 km,** see `world.md`, section 3. That is still so.

Plants close to the ground are fine: 29 kinds, stored once, placed by a number made from the place, drawn as rectangles. That approach was the model for trees.

## 2. What it should look like

The measure is `ideen.md`: Minecraft with modern light, and **everything lies on the grid of voxels**. No flat pictures of leaves, no billboards, no blurring. A forest is right when:

- one cannot see further than about 30 m between the trees in a dense one, but finds clearings and paths of light;
- there are three to four layers above each other: ground, bushes and saplings, lower trees, crowns;
- two trees next to each other never look the same, and the place explains what grows there;
- its line against the sky stays the same when one walks towards it;
- **the taiga at night stays as spooky as it is,** with fog and glowing dots like eyes. That one is a favorite and must not get lost.

### Scenes to judge by

To be set up before any code, as views in `brick-bench`, each with an image of today:

| Scene | What it shows |
|---|---|
| Inside a dense forest, at the player's height, noon | Layers, branches from below, light on the ground |
| The edge of a forest, from the meadow | Bushes, the way from grass to trees |
| Above the crowns, 30 m up | Variation, repetition, holes |
| A wooded ridge 1 to 3 km away | The line against the sky, colors |
| Sprinting from the meadow into the forest | Changes between levels, streaming (`--flights`) |
| Taiga at night with fog | The mood |

## 3. How trees are made and stored

**A library of models** in a crate of its own, `brick-trees`. It knows nothing about the land. The generator decides which tree stands where, and copies its voxels.

- **Grown, not a formula** (`grow.rs`). Balls of leaves come first, each as far from the others as possible within the outline of the crown. Then every ball gets a branch from wherever it is shortest and still leads upwards. Branches that share a way become thicker. So crowns have gaps, trunks fork, and roots spread. Conifers, palms, mushrooms and cacti have ways of their own to grow.
- **Each kind is a list of numbers** in `assets/trees.cfg`: height, width, how crooked, how ragged, how far leaves hang, and colors. The running game picks changes up. `like` takes over another kind, so an autumn maple is a few lines.
- **8 models for each kind,** from the smallest to the largest, each turned four ways and mirrored: 64 looks. They are made when they are first needed, in 1 to 5 ms each, and 25 to 35 ms for a giant.
- **Leaves have two tones.** The light one lies on top of the balls, where the sun is. The mix of materials costs nothing, as rectangles do not care about them.
- **Bricks of 8³ voxels** with 4 bits each. All 37 kinds with all their levels take 28 MB, if every one of them is needed.
- **Coarser versions are made from the finer ones** (`model.rs`). A coarse voxel is filled when enough of it was, and how much is enough is chosen for each model and level so that it **hides as much sky as the finest one**. A tree is one line of voxels thick at the trunk, however thin it is. Where voxels are wider than 1.25 m, crowns stand on the ground.
- **Bushes and young trees are small trees** and need nothing of their own.
- **Giant trees** are the same, only larger. They still are landmarks.

Pictures without the game: `PREVIEW_OUT=folder cargo test --release -p brick-trees preview -- --ignored`.

## 4. How they get on the screen

| Way | For | Against |
|---|---|---|
| **A. Stamped into the rings** | Rays, shadows, bounced light, collision and fallback work as they do. Nothing new in the renderer | No wind in trees. Bricks cost memory for every tree |
| B. Instances, drawn next to the rings | Wind, no memory for each tree | Rays do not see them. Needs its own culling, streaming, shadows and fallback |
| C. Billboards far away | Cheap | Against the grid of voxels. Change of light and depth is visible |

**Decision: A first, for all distances.** Rings carry trees through the same fallback as everything else.

**B only as a second step, for rings 0 and 1, and only for wind.** The rings then keep a tree for rays, as they do for plants, which also cast the shadow they have without wind. The instances take the same rectangles from the library. To be decided by whether a still forest looks wrong next to moving grass.

### Levels of detail

They follow the rings, so there is nothing new to blend:

| Distance | Voxel | Trees | Bushes, saplings | Plants on the ground |
|---|---|---|---|---|
| to 47 m | 7.5 cm | Branches, single leaves, wind (B) | In full | In full, wind |
| to 95 m | 15 cm | Branches, clumps of leaves | In full | Coarser |
| to 189 m | 30 cm | Trunk and clumps | As clumps | Color of the ground |
| to 756 m | 60 cm, 1.2 m | Outline | Color of the ground | – |
| to 1.5 km | 2.4 m | One to three voxels | – | – |
| to 3 km | 4.8 m | Color of the ground. One voxel each is step 1 of `world.md` | – | – |
| beyond | from 9.6 m | Color of the ground | – | – |

## 5. Where what grows

`assets/biomes.cfg` says which kinds grow in a biome, each with its share: `kinds` for trees, `shrubs` for what stands between them, and `giant` for landmarks. Everything is worked out from the place alone, so any part of the world can be built on its own, in any order.

1. **Openness:** clearings come from one noise, as before.
2. **Groups of a kind:** one noise with waves of 30 m picks the kind, and chance only mixes them at the edges of groups. Shares come out as written.
3. **Age:** another noise, with waves of 40 m, picks the size, so there are young and old parts.
4. **Water:** kinds with `shore` only grow where the ground is low, like palms and some willows. Three times as many stand there.

| Layer | Square | Asks |
|---|---|---|
| Giants | 14 m, with other landmarks | Biome |
| Trees | 4.8 m, trunks at least 0.9 m apart | Openness, kind, age, water, slope |
| Bushes, young trees | 2 m | Most at the edges of forests. None at trunks. Up to 189 m away |
| Plants | 0.4 m | As before. Their own clusters |

Bushes stop the player, as all leaves do. To count what grows around the closest spot of every biome: `cargo test --release -p brick-gen census -- --ignored --nocapture`.

**Not built:** plants that ask for the same light as bushes, dead wood and stumps apart from the landmark, and slope and moisture for each kind.

## 6. What it costs

Measured on 2026-12-24, on an M5 at 2560×1440, against formulas.

| | Before | Now | Limit |
|---|---|---|---|
| Forest, GPU | 5.7 ms | 5.3 ms | 7.2 ms |
| All views of `brick-bench` | | From 6.0 % faster to 0.4 % slower | 3 % slower |
| Rectangles in ring 0, taiga | 4.5 million | 2.8 million | |
| Ring 0 grown by a step, CPU | 450 ms | 390 ms | |
| Very first ring, with models to make | 60 ms | 150 to 190 ms | |
| Loading a world | 5.3 to 5.8 s | 5.5 to 5.7 s, on a busy Mac | |
| `--flights`, dense forest: missing pixels in a million, mean and worst | No holes | 0.3, 30 | 50, 300 |

Crowns are closed inside, which is why they need fewer rectangles than before, even with bushes in between. One view of a river in the jungle takes 6 % longer (5.6 to 6.0 ms), as thick trunks no longer hide the water. Another jungle view takes as long as before.

Before on the left, now on the right:

![Trees before and after](vegetation/before-after.jpg)

## 7. What is left

1. **Ring 6** gets tree tops of one voxel, see `world.md`.
2. **Wind** in trees nearby (B), if still wanted. A budget is set then.
3. **More on the ground:** stumps, dead wood, and plants that prefer shade or light.

## 8. What the owner of the world has to decide

- **How large are trees?** Oaks are now 2.4 to 6.2 m high, spruces up to 8.6 m and jungle trees up to 10.5 m, for a player of 0.5 m. `height` and `width` in `assets/trees.cfg`.
- **Do bushes stop the player?** They do now, like all leaves. They are small, and there is always a way around.
- **How dense may it be?** `trees` and `shrubs` in `assets/biomes.cfg`.

Animals are not part of this. What they will need, places to hide and paths between them, comes out of section 5 by itself.
