# Vegetation: a plan for dense, natural forests

*As of 2026-12-23, for [issue #23](https://github.com/prodbyeagle/voxelrender/issues/23). A plan: nothing in here is built yet. Numbers marked with ~ are estimates, all others are measured or read from the code.*

**In short:** trees become models that are made once, like plants already are, instead of formulas that are worked out for every voxel. They are first stamped into the rings as they are today, so light, shadows and fallback keep working. Only if wind or density asks for it are trees nearby drawn as instances.

## 1. What there is, and why it does not look like a forest

- **A tree is a formula** (`trees.rs`): a cylinder for the trunk, and an ellipsoid or a cone with noise for the crown. No branches, so all trees of a kind look alike from below, which is where a player of half a meter stands.
- **There is one layer.** One tree at most in each square of 4.8 m, all grown up. Nothing stands between grass of 20 cm and trees of 4 m: no saplings, no bushes.
- **Species are mixed evenly.** Chance picks one for each tree. Real forests have groups of a kind, old and young parts, and an edge with bushes.
- **It is expensive.** Every voxel near a tree asks the formula, with 3D noise. Ring 5, where trees are one to three voxels wide, takes 389 ms to build. Ring 6, without trees, takes 173.
- **Every ring makes up its own tree.** Coarse voxels ask the formula at one point in their middle, and noise and holes are left out from ring 2 on. That is why trees look see-through while they change (#8).
- **They end at 1.5 km,** see `world.md`, section 3.

Plants close to the ground are fine: 29 kinds, stored once, placed by a number made from the place, drawn as rectangles. They cost 0.8 ms in a forest. That approach is the model for trees.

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

## 3. How trees are stored

**A library of models,** made at the start like the one of `brick-plants`, in a crate of its own: `brick-trees`. It knows nothing about the land, and the land only asks it "which tree stands here".

- **Made by growing, not by formula:** a trunk that bends, branches that split and get thinner, clumps of leaves at their ends. Each kind is a short list of numbers, in `assets/trees.cfg`, that the running game picks up like biomes.
- **~8 variants for each kind and size** (sapling, young, old), each turned four ways. With 10 kinds, that is ~240 models that show up in ~960 ways.
- **As bricks of 8³ voxels** in the format the world has. A tree of 4 × 5 × 4 m fills ~150 bricks, 50 KB. All models with their coarser versions: **~15 MB.**
- **Coarser versions are made from the finer ones,** not from a formula. A coarse voxel is filled when enough of its eight are, and that limit is chosen for each model so that it hides **as much sky as the finest one**. This is what keeps outlines the same and should fix #8. The last version is one voxel, for ring 6.
- Bushes and saplings are small trees and need nothing of their own.

## 4. How they get on the screen

| Way | For | Against |
|---|---|---|
| **A. Stamped into the rings** | Rays, shadows, bounced light, collision and fallback work as they do. Nothing new in the renderer | No wind in trees. Bricks cost memory for every tree |
| B. Instances, drawn next to the rings | Wind, no memory for each tree | Rays do not see them. Needs its own culling, streaming, shadows and fallback |
| C. Billboards far away | Cheap | Against the grid of voxels. Change of light and depth is visible |

**Decision: A first, for all distances.** A dense forest already fits: with twice the trees, `--flights` keeps up at 30 m/s. Rings carry trees through the same fallback that was just repaired, and it can be compared picture by picture with today.

**B only as a second step, for rings 0 and 1, and only for wind.** The rings then keep a tree for rays, as they do for plants, which also cast the shadow they have without wind. The instances take the same rectangles from the library. To be decided once A is there, by whether a still forest looks wrong next to moving grass.

### Levels of detail

They follow the rings, so there is nothing new to blend:

| Distance | Voxel | Trees | Bushes, saplings | Plants on the ground |
|---|---|---|---|---|
| to 47 m | 7.5 cm | Branches, single leaves, wind (B) | In full | In full, wind |
| to 95 m | 15 cm | Branches, clumps of leaves | In full | Coarser |
| to 189 m | 30 cm | Trunk and clumps | As clumps | Color of the ground |
| to 756 m | 60 cm, 1.2 m | Outline | Color of the ground | – |
| to 1.5 km | 2.4 m | Two or three voxels | – | – |
| to 3 km | 4.8 m | One voxel on the ground (step 1 of `world.md`) | – | – |
| beyond | from 9.6 m | Color of the ground | – | – |

## 5. Where what grows

Today, a density with clearings comes from one noise. New is a small set of maps, each worked out once per tree and not per voxel:

1. **Age:** patches of ~40 m that are young, mixed or old. Old parts have few, large trees and little below them.
2. **Openness:** from closed to clearing. It is what `tree_density` is now, and the **edge** of the forest follows from its slope: bushes and saplings where it falls off.
3. **Site:** height above water, slope and moisture, which the land knows already. Birches and reeds by the water, pines on rock and high up, none on steep slopes.
4. **Groups of a kind:** each kind has a noise of its own, and the highest wins. This makes groups instead of an even mixture.

**Placing in layers,** from large to small. Each has a grid of its own, with a random place inside of each square, as today:

| Layer | Square | Asks |
|---|---|---|
| Large trees | 6 m | Age, openness, site |
| Trees | 3 m | No large tree within its crown |
| Saplings, bushes | 1.2 m | Light: openness, and how close the trees are |
| Dead wood, stumps | 5 m | Age, near trees |
| Plants | 0.4 m, as today | The same light, so ferns grow in the shade and flowers in clearings |

Everything is worked out from the place alone, by looking at neighboring squares of larger layers. So any part of the world can be built on its own, in any order, as rings need it.

`assets/biomes.cfg` keeps deciding which kinds grow in a biome. `kinds` gets a share for each, like `flora` has.

## 6. Budgets

| | Today | Limit |
|---|---|---|
| Forest, GPU at 2560×1440 | See `PLAN.md` | No more than 7.2 ms, as for every view |
| Trees' share of that | Less than 0.1 ms, standing in a forest (`trees=0` against `trees=1`) | 0.7 ms |
| Ring 0, moved by a step | 50 ms | 50 ms |
| Ring 5, from nothing | 389 ms | 250 ms. Copying models should be cheaper than formulas |
| Bricks of all rings | 240 MB | 400 MB |
| Room for rectangles in a ring | 21 %, and 29 % with twice the trees | 60 % |
| `--flights`, dense forest | No holes | No holes |

## 7. Steps

Each ends with images of the scenes, before and after, and `brick-bench`.

1. **Scenes and numbers.** The views from section 2, images of today, and what trees cost in each.
2. **`brick-trees` with one kind,** the oak of the forest, and its coarser versions. A test compares how much sky each version hides. *Stop here if* the model does not look clearly better than the formula.
3. **Stamping into rings** instead of `Tree::voxel`, for that kind, then for all. Kinds without a model keep the formula, so the world is never half empty. #8 should be gone.
4. **Layers and maps** from section 5, forest and meadow first.
5. **Ring 6** gets tree tops of one voxel.
6. **All biomes.** Cherry trees, autumn, savanna, mushrooms. The taiga last, compared at night with today's.
7. **Wind** in trees nearby (B), if still wanted. A budget is set then.

## 8. What the owner of the world has to decide

None of these block steps 1 and 2:

- **How large are trees?** They are 4 to 5 m high for a player of 0.5 m, which is like 15 m for a person. Denser forests with larger trees feel larger, but hide more of the land.
- **Do bushes stop the player?** Plants do not, trees do. Suggestion: they do not.
- **How dense may it be?** Dense enough to lose one's way, or always with a view through.

Animals are not part of this. What they will need, places to hide and paths between them, comes out of section 5 by itself.
