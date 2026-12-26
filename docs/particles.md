# Particles: a million small cubes

*As of 2026-12-25. Steps 1 to 3 are built: effects as files, everything in the air, everything that starts at a source, a testing ground, and the editor. So is what belongs to the air of each biome, with the maps of roofs that it needs (step 5 and part of step 4). The rest is a plan. `assets/particles/README.md` explains all keys, in German. Section 3 has numbers of the game and of the prototype before it.*

**In short:** a system for everything that is small and moves, from rain to a burning sword. An effect is a file made of building blocks, not code, and an editor in the game makes such files with a live view in the world. Particles are cubes made of the same materials as the world, on the grid of 1.25 cm that plants have. A crate of its own, `brick-particles`, says what they are and how they move. The GPU does everything else, without triangles: a compute shader writes them straight into an image. What fills the air has no memory at all, as the place of every particle follows from its number and the time. Everything else is stored and collides with the world.

## 1. What it should look like

The measure is `ideen.md`: **does it lie on the grid?**

- **Cubes, never pictures.** They stand straight like voxels and do not turn. Rain is a tall box.
- **Small.** The first snow had flakes of 2.5 cm with a dark side, all equally large, and larger ones far away so that the air was as full everywhere. It looked like sugar cubes in front of noise. Now they are 0.75 to 2 cm, light goes through them (`even`), they get finer with distance (`grow`), and none is right in front of the eye (`nearest`). For the player, who is half a meter tall, 2.5 cm is as large as a fist.
- **They move in steps of 1.25 cm,** as waves move in steps of half a voxel. Every layer can switch that off with `smooth`. What the default is gets decided in the editor, with both side by side.
- **Colors are materials** from `assets/materials.cfg`. Every particle has a slightly different shade, as voxels do. What glows there glows here, and gets bloom.
- **Nothing is see-through.** Particles vanish by getting smaller in steps. That is the style, and also why it is fast: nothing has to be sorted.
- They are lit by sun and sky, and fade into haze and fog like everything else.

## 2. What "a billion particles" means

An image of 2560×1440 has 3.7 million pixels, so nobody ever sees more particles than that. A billion of them with 16 bytes each would take 16 GB, and the M5 would need about 300 ms per frame for them (extrapolated from section 3). Demos with such numbers count what exists, not what is worked out in a frame.

The same works here. Snow with 8 flakes per cubic meter has a billion of them over one square kilometer, up to 125 m high. Every flake has its place, and only those around the camera are looked at.

**What to expect of the frame rate,** by the measurements below:

| | Costs | At 120 FPS, limited | Without a limit, from 150 FPS |
|---|---|---|---|
| No particles | 0 | 120 | 150 |
| Heavy snow, 655 000 | 0.4 ms, measured | 120 | about 141 |
| A million in the air | 0.55 ms, measured | 120 | about 138 |
| Five million in the air | 1.8 ms, measured | 120, if there is room | about 118 |
| A million stored, with collision, most in view | 0.93 ms, measured | 120, if there is room | about 132 |

Two frames per second at 150 FPS are 0.09 ms. Looking once at the number that every pixel has for its particle takes that long. So "a million for two frames" is not possible without a limit, but with the limit of 120 that the game is played at, nothing drops as long as the frame stays below 8.3 ms.

## 3. What was measured

### In the game

`brick-bench -- --against particles=0`, 2560×1440, taiga, best of five rounds:

| | Without | With | Cost |
|---|---|---|---|
| Snow, 655 000 flakes | 4.35 ms | 4.75 ms | 0.40 ms |
| Sprinting through it | 4.55 ms | 4.99 ms | 0.44 ms |
| 983 000 | 4.41 ms | 4.96 ms | 0.55 ms |
| 983 000, sprinting | 4.64 ms | 5.19 ms | 0.55 ms |
| 5.2 million | 4.40 ms | 6.22 ms | 1.82 ms |

This was with the first flakes of 2.5 cm. The smaller ones since then cost less: 0.33 ms for 983 000.

Of the 0.4 ms, working out all flakes takes 0.16, the large ones close to the camera 0.05, and showing them 0.15. Without particles, no view got slower.

Stored particles, on the testing ground: up to a million that rain down, bounce and lie still take 0.93 ms, of which moving them takes 0.75 at most. All seven effects that come with the game take 0.16 ms together, at 1080p.

**The prototype was wrong about one thing.** It put particles over the image for 0.14 ms, but its image had hardly any colors, which the GPU stores in much less memory. A real image takes 0.4 ms to copy, more than all flakes together. Writing only the pixels with particles, and bringing them back afterwards for the upscaler, took even longer. So nothing is copied now: the last step of a frame reads the whole image anyway, and shows the particles, too.

### The prototype

A prototype on the M5 at 2560×1440, on 2026-12-25, with the median of many frames, `brick-gpu`, hills and walls that hide some of the particles, and cubes of 2.5 cm. "Around" is a box of 80 m around the camera, "in view" puts all of them in front of it. In ms:

| Way | 1 M around | 1 M in view | 4 M in view | 16 M in view |
|---|---|---|---|---|
| Rectangles, as plants are drawn: pick, then draw | 0.55 | 2.65 | 11.3 | 45.7 |
| Cubes with three sides, the same way | 0.57 | 2.91 | 13.1 | 49.6 |
| Stored, 32 bytes, moved and written in one step | 1.20 | 1.18 | 4.7 | – |
| **Stored, 16 bytes, the same** | 0.78 | **0.98** | 3.9 | – |
| **Not stored, worked out and written in one step** | 0.08 | **0.32** | 1.3 | 5.0 |

**What follows:**

- **No triangles.** For cubes of one to three pixels, a compute shader is several times faster than the rasterizer. "Rectangles beat rays" holds for the world, but not here. Drawing as in `plant_mesh.metal` would have been the obvious way, and too slow.
- **Memory is what costs.** Not storing particles is 3 to 10 times faster than storing them. So everything that can do without memory does.
- 16 bytes instead of 32 are worth it.

## 4. An effect is data

**The rule for everything below: a new effect needs no new code, and a new building block is one entry in one table.**

An effect has one or more **layers**. A burning sword has flames, sparks and smoke. Each layer is a set of building blocks:

| Block | What there is to choose |
|---|---|
| **Where** | A point, a line, a box, a ball, a ring, all around the camera, or below certain materials, like leaves |
| **When** | So many per second, so many per meter that the source moves, all at once, or always |
| **Start** | Direction, spread, speed, and how much of the source's own speed they take along |
| **On the way** | Gravity, drag, wind and swirls. A speed below 0 leads into the source |
| **On contact** | Fly on, vanish, bounce, or lie |
| **Then** | Turn into a particle of another layer, at the end of its life or on contact: a drop into a splash, a spark into ash |
| **Look** | Width and height, and over its life: size, color and glow, in 8 steps each |
| **Life** | How long |

Numbers can be a range, like `life = 0.3 0.8`, and every particle gets its own. Colors are materials, or colors of the effect's own like `#ff8040`. Or `source`, which is whatever the game passes along: dust takes the color of the ground.

```
# assets/particles/burning_sword.cfg, shortened

[flames]
from = line
reach = 0.25
per_second = 1400
per_meter = 1800
life = 0.12 0.42
gravity = -5
drag = 3
swirl = 5
size = 1 1 0.9 0.75 0.6 0.45 0.3 0.2
fade = #ffe6a0 #ffc448 #ff9620 #ff6a10 #ea400a #a82408 #4a1006
glow = 5
shine = 1 0.95 0.85 0.7 0.55 0.4 0.25

[sparks]
from = line
reach = 0.25
per_meter = 80
speed = 0.3 1.4
take_along = 0.35
gravity = 5
on_contact = bounce
then = ash

[ash]
...
```

### Does it do everything?

| Effect | Made of |
|---|---|
| Rain | Around the camera, tall box, vanish on contact, then splash |
| Leaves from a tree | Below materials that are leaves, in their color, sway, lie |
| Fireflies | Around the camera, swirl, glow that goes up and down over their life |
| **Burning sword** | A line that moves. Flames per second, sparks per meter, so that a fast swing throws more |
| Campfire, torch | A ball, negative gravity, colors from white to dark |
| Sword on stone | All at once, a cone, bounce, glow |
| Something is mined | A box, all at once, color of the source, bounce, lie |
| Magic that is charged | A ring, speed into it, turns into dots that rise |
| Teleport, portal | A ring, always, swirl, turns into dots that rise |
| Explosion | Three layers at once: fire, smoke, pieces |
| Healing | A box around a body, negative gravity, glow |
| Waterfall | A line, per second, gravity, then spray |

**What it cannot do,** and would need work of its own: ribbons and lightning in one piece, light that falls on what is around (the small lights in `PLAN.md`), particles that push each other, and sparks that hurt somebody. The last one belongs into the game, not here.

### How the game uses it

```rust
let fire = particles.find("burning_sword")?;

particles.burst(sparks, &place);          // once

let source = particles.start(fire, &place); // until it is stopped
particles.move_to(source, &place);        // in every frame
particles.stop(source);                   // what flies already finishes its life

particles.set_air(snow, 0.6);             // weather and biomes
```

`place` holds where, which way, how fast, how strong, and a material. That is all the game ever says. Whether a sword, an animal, a torch or the weather asks makes no difference.

**Fast sources leave no gaps.** Particles are spread over the way from the last place to this one, turn included. A swing draws an arc, not a few clumps, and looks the same at 30 and 240 FPS.

### How it stays open

- **One table lists all numbers of a layer:** key, name, range, step, unit and default. Reading and writing files, checking them, the sliders of the editor and the layout for the GPU all come from it. `settings!` in `brick-core` does just that for the settings. Its macro and `Setting` become general, and particles use the same one.
- So a new number, say "stickiness", is one line in the table and one place in the shader that uses it. The editor shows it at once.
- **One shader for all effects,** driven by numbers. No shader for each effect, and no graph of nodes that writes one: that is a language of its own to build and to debug, for a style in which cubes fly around. If a limit really hurts one day, shaders are compiled while the game runs anyway, so a formula in the file would be possible.
- **The author never says how it is worked out.** Around the camera and without bouncing, a layer runs without memory. Everything else is stored. The editor shows which.

## 5. How particles are worked out

| | In the air | Stored |
|---|---|---|
| For | Layers around the camera: rain, snow, leaves, pollen, fireflies, dust | All that has a source: fire, sparks, splashes, dust from steps, magic |
| Where a particle is | A formula of its number and the time | Stored, 16 bytes |
| Hits the world | Looks up a map of what is above | Looks up the voxel it flies into |
| How many | As many as wanted | Up to a million at once |
| Costs without any | 0 | 0 |

### In the air

**Around the camera** lie five boxes inside each other, each twice as wide as the last, as with the rings:

| Box | Reaches | Edges, for snow | Pixels at its far end |
|---|---|---|---|
| 0 | 9.6 m | 2.5 cm | 2.7 |
| 1 | 19 m | 5 cm | 2.7 |
| 2 | 38 m | 10 cm | 2.7 |
| 3 | 77 m | 20 cm | 2.7 |
| 4 | 154 m | 40 cm | 2.7 |

- **All have the same number of particles:** 131 000, or 18 per cubic meter in the closest. That makes 655 000 in all. Twice the distance costs one more box, not eight times as many.
- Each box shows what lies between half its reach and its reach. Between two of them, particles go over one by one, by their number, so there is no line.
- **They belong to the world, not to the camera.** Who walks, walks through them. A particle that leaves the box on one side comes back in on the other, too far away to see.
- **Wind and falling are added up on the CPU,** as `Wind::blown` does for clouds. A formula with the wind times the time would throw all flakes across the sky whenever the wind changes. They sway with the gusts that also bend the grass.

**A roof over one's head** (`find_roofs`). For each box, a map of 256² places says how high the highest thing above is, what it is made of, and how high the ground is, looking through branches and leaves. It comes from rays straight down through the rings, a 32nd of them per frame. Every place keeps its square in the map as the camera moves, and says which part of the world it is about, so that nothing old is taken for something new. With it:

- `within = open`: it does not snow under trees, roofs or arches.
- `within = leaves`: leaves and petals fall where leaves are, in their color. No list of trees is needed.
- `over_ground`: pollen and fireflies stay close to the ground, also on slopes. The air is cut into layers of that height, of which only the lowest one is there, so none are worked out for nothing.
- Still to do: where a drop of rain meets the map, a splash of three or four small cubes shows for a moment. That is a formula, too, so a million drops with their splashes store nothing.

**Day and night:** `by_day` and `by_night` say how many there are, by the height of the sun. **Lives:** with `size` or `fade`, particles in the air live again and again, each at its own time, which is how fireflies blink.

### Stored

- **One buffer of 2²⁰ places, used in a circle.** The CPU knows how many it asks for and how long they live, with what they turn into included, so it knows which part is in use. There is no list of free places, nothing is read back from the GPU, and without particles nothing runs. If it ever fills up, new ones replace the oldest.
- **16 bytes:** the place in steps of 1/256 of a voxel, which repeats every 300 m, the speed, the age, the layer, a number for chance, and the material of the source. Everything else is in the layer, once.
- One step moves a particle, asks `material_at` for the voxel ahead, bounces or not, and writes it into the image.
- **Any number of sources.** All that starts in a frame is one list, up to 1024 entries, and one step fills in all of it. A hundred torches cost as much as one effect with as many particles.
- They collide out to 47 m, where the finest voxels end. Further away nobody sees it.
- **One particle never becomes many,** or the CPU would no longer know how many there are. A splash of four cubes is drawn as four by a formula, but is one.

## 6. How they get on the screen

1. **Write.** Every particle finds its pixel and writes 32 bits with `atomic_max`: 17 for how close it is, 10 for the material, 3 for its shade, 2 for the side. The closest one wins. M1 can do that, too, unlike 64 bits. Every layer brings its colors along, 1024 in all, which is enough for about 120 layers with a gradient of 8. The 66 pure materials will take some of them once sources can pass theirs along. Dust from mixed ground takes the material that there is most of (`main_material`).
2. **Large ones** close to the camera, of more than 48 pixels, go on a list. A second step works on them row by row and finds which of their three sides each pixel sees. With 18 per cubic meter, that is under a thousand.
3. **Show.** `finish`, the last step of a frame, reads those 32 bits, compares them with the depth of the world, and works out light and fog, only for pixels with a particle. It empties them on the way. If something glows, the first step of bloom looks at them, too.

**This comes after the upscaler.** The reasons:

- The upscaler collects 8 to 120 frames. Small things that move would turn into trails or vanish. Behind it they stay sharp, for all four kinds of anti-aliasing.
- Particles never get into `surfaces`. There, each would ask for sunlight for its own piece of air, and the table for that would overflow. They would also leave spots in the smoothed light behind them.
- Without particles, none of this runs, and `finish` is the one from before.

**Smaller than a pixel:** such particles are left out by chance, as many as their size falls short. Otherwise snow would get denser with distance.

**Light:** one ray per thing, not per pixel. At first, the sun arrives everywhere. From step 4 on, the map of roofs decides that. In step 5, a grid of 64×32×64 boxes, each 60 cm wide, takes over: it holds how much sun and sky arrives, and is renewed bit by bit with rays that ask `sees_sun` and the light cache. Then dust glitters where the sun falls through the trees, and stays dark next to it.

## 7. The editor

A screen of its own in the game, `--editor` or the button "Partikel-Editor" in the debug menu. The world goes on behind it, as an effect only looks right in its place, with real light, wind and ground. On the testing ground, the effect is on the stand in the middle, and elsewhere in front of the player.

- **Everything shows at once.** No button to apply.
- **On the left:** all effects and the layers of the chosen one, which can be made, copied, deleted, hidden, and shown alone. Then how it is shown: the source stands still, is swung like a sword, goes in a circle or falls, everything goes on or starts again, in slow motion down to a twentieth, and at any time of day and wind. Only the effect slows down, not the world.
- **On the right:** every number of the layer, by what it is about. What only matters in the air or at a source shows up only there. Size and glow over a life are eight bars that are drawn with the mouse. Colors are up to eight fields, each changed by hue, saturation and brightness, or taken from the materials of the world.
- **The camera** turns around the effect with the mouse next to the panels, and the wheel moves it closer.
- **Undo** goes back up to 100 changes, one for each drag. "Würfeln" changes all numbers of a layer by up to 30 %, for ideas.
- **It says what it costs:** how many particles there are, whether they are stored, and the GPU time for working them out.

It writes `assets/particles/NAME.cfg`, one file for each effect, and picks up changes that are made by hand, unless there are changes in the editor, too. Comments at the top of a file stay, others are lost. Effects are not deleted there, only their files are.

**It is a tool for making the game,** like the debug menu, not a part of it for players.

All of it comes from the table of numbers in `layer.rs`. A new number shows up at the end of the panel by itself, and a test asks for a better place.

`brick-ui` got four things for it that are useful elsewhere, too: bars to draw on, fields of color, sliders with more room for small numbers, and panels that scroll on their own.

## 8. Where the code goes

```
brick-core ── brick-world ── brick-particles ── brick-render ── brick-app
```

| Place | What |
|---|---|
| `brick-particles/src/layer.rs` | The table of all numbers, and what the GPU gets of it |
| `brick-particles/src/effect.rs` | Reads and writes effects |
| `brick-particles/src/air.rs` | The boxes around the camera, how many, and how far wind and falling have come |
| `brick-particles/src/sources.rs` | What is running, where it was, and what starts in this frame |
| `brick-particles/src/pool.rs` | Which part of the circle is in use |
| `brick-particles/shaders/particles.metal` | Moving and writing |
| `brick-render/src/particles.rs` | Buffers and the steps of a frame, as `mesh.rs` does for the world |
| `brick-render/shaders/show_particles.metal` | Their light and fog, for `finish` and bloom |
| `brick-app/src/effects.rs` | The list of effects, and which of them the weather brings |
| `brick-app/src/editor.rs` | The editor |
| `brick-app/build.rs` | Lists the files in `assets/particles`, as it does for icons |

The crate knows neither Metal nor the player, only materials and the size of voxels. Its shader is text that `brick-render` joins with its own, because it needs `Frame`, `trace` and `material_at`. A library of its own would need copies of all three. `Watcher` then has to look at two folders for changes.

### What is already there

| Needed | Exists |
|---|---|
| Camera, projection, pixel size | `Frame`, `project`, `pixel_width` in `common.metal` |
| Chance | `pcg`, `hash`, `mix_bits` |
| Rays, and what a voxel is made of | `trace` in `tracer.metal`, `material_at` in `water.metal` |
| Sun, sky, haze and fog | `sees_sun`, `ambient`, `clear_air`, `air_color` |
| Gusts | `wind_at` in `plants.metal`. The gust becomes a function of its own |
| A map around the camera that moves along | `water_map_origin`, `shore_land` as a pattern |
| A step that reads the whole image anyway | `finish` |
| Colors, glow | `Material`, `find_material`, `parse_color` |
| As many threads as the GPU itself decides | `dispatch_indirect` |
| A table that makes files, checks and sliders | `settings!` and `Setting` in `config.rs` |
| What the GPU takes for a step | `Timer`, and `Commands::step` |
| Steps, jumps, landing, splashes | `Body::follow` in `sound/body.rs` |
| Which biome has what | `sounds = name rate, …` in `biomes.cfg` as a pattern |
| Reading files again while the game runs | `File::poll` in `assets.rs` |

`brick-gpu` and `brick-sys` need nothing new, so there is no new `unsafe` apart from `Pod`.

### What has to be tidied up first, so that nothing exists twice

- **`settings!` and `Setting`** only knew `Config`. Done: they are general.
- **`sound/body.rs` moves to `brick-app/src/body.rs`.** Its events then go to sound and particles alike. `Footing` also has to say which material is underfoot, as it only knows the sound now.
- **Reading `[name]` and `key = value`** is written out in `biome.rs`, `kind.rs`, `presets.rs` and `waypoints.rs`. A fifth copy would have been one too many. Done: `entries` in `brick-core` does it, also for `biome.rs` and `kind.rs`. The other two treat mistakes and comments differently and stay as they are.

## 9. Steps

Each ends in something to see and to measure, and is a pull request of its own. The editor comes before the effects, as they are then made with it.

### Step 1: a million in the game: done

The crate, the table of numbers, effects as files, and layers in the air. Both writing steps, and showing with sun, sky and fog. A slider `particles` from 0 to 800 %, for showing off.

- **Look:** snow, still without shelter: slider "Schnee" on the page "Himmel", and "Partikel" on the page "Bild".
- **The limit was** 0.6 ms for a million in the taiga. It takes 0.55.
- **Left out until step 2 needs it:** what changes over the life of a particle. Those in the air have none.

### Step 2: sources: done

Stored particles with all blocks of section 4, `burst`, `start`, `move_to` and `stop`.

- **To look at:** the testing ground, `--stage` or the switch "Testgelände" in the debug menu. `stage.rs` in `brick-gen` builds it from ordinary voxels, so that light, shadows and collision are the real ones: seven stands in front of a dark wall, a roof, a pool, stairs, a tree, a dark room, lava, and a strip of every ground. `--effect NAME` shows a single one, and `--film FOLDER` saves every frame, to see how something moves without a window.
- **Tests read particles back from the GPU.** They found two ways through walls: places were rounded when stored, which put some that were right in front of a wall into it, and `material_at` took the air in some bricks for something solid.
- **Fire was yellow at night,** as eyes that are used to the dark let in 4.5 times as much light. What glows is now dimmed by that much.

### Step 3: the editor: done

As in section 7. Still to do with it: more of the effects of the table in section 4. Whatever cannot be made that way shows which block is missing, while adding one is still cheap.

### Step 4: snow and rain: snow is done

The maps of roofs and "below certain materials" are done, see step 5. Left are splashes and rain. Rain itself already works as a file, with tall boxes. Those close to the camera take 0.6 ms, as every row of their pixels is as wide as the box is long. It only has to be as wide as the box. A slider "Regen" next to "Schnee". Which one falls where and when, and thunderstorms, are a matter of the weather (`PLAN.md`, Later), which only has to set these two.

- **Look:** nothing falls below trees and arches. The taiga at night stays spooky, now with snow.

### Step 5: the air of each biome: done, but for the light

`particles = name amount, …` in `assets/biomes.cfg`. Where biomes meet, both are there by their share, and the air changes over a few seconds when walking from one to the other.

**Few of them.** The first version had hundreds in every view, which was far too many. They should be there for whoever looks, and not lie over the land like confetti. So every biome has one or two effects, with a tenth of what there was.

| Biome | What |
|---|---|
| Meadow, flower field | Pollen and seeds by day, fireflies at night |
| Forest, jungle | Falling leaves, fireflies |
| Cherry grove, autumn forest | Petals and leaves, some blown away between the trees |
| Taiga | Dust, a few fireflies |
| Swamp | Gnats, fireflies |
| Magic forest | Glowing dots that rise, glowing leaves |
| Mushroom land | Spores |
| Desert, savanna | Sand close to the ground, with the wind |
| Snow, mountains | Single flakes |

**It costs** about 0.14 ms at 2560×1440 and 100 %, and 0.25 where something glows, as in mushroom land and the magic forest, because bloom then looks at particles, too. The maps of roofs take 0.05 of that. High above the ground and in caves there is none of it, and it costs nothing.

**Left:** the grid of light, so that dust glitters where the sun falls through the trees. Powder from ridges.

### Step 6: what the player sets off

`Body` for both sound and particles: dust in the color of the ground with every step and landing, drops when jumping into water, leaves when brushing past plants. Sparks over lava.

### Later, without changes to the system

The sword, once there is a hand (`PLAN.md`, Later). Pieces of what is mined, once there is building ([#11](https://github.com/prodbyeagle/voxelrender/issues/11)). Animals and fights, spray on waves, bubbles, waterfalls, and the gas planet of `PLAN.md`.

## 10. Budget

At 2560×1440 and 100 %, on top of a frame without particles:

| | Limit |
|---|---|
| Nothing to show | 0, and the same image |
| The air of a biome | 0.3 ms, and 0.4 where it glows |
| Heavy snow or rain | 0.6 ms |
| A burning sword, a few hundred particles | 0.25 ms, of which 0.15 for showing, and bloom |
| A million stored at once, which never happens in the game | 1.2 ms |
| CPU | 0.05 ms |
| Memory | 40 MB: 17 for stored particles, 15 for the 32 bits per pixel, and the maps |

**There is room.** On 2026-12-25, frames took 3.8 to 6.7 ms, 4.4 in the taiga and 4.5 in the forest, with a limit of 7.2.

**How it is measured:** `brick-bench` compares two commits with the same settings. With `--against particles=0`, it compares the same version with and without particles, and adds the views "snow" and "sprint in the snow". The rule of 3 % applies to all old views with particles off. What biomes show by default counts towards the budget here.

## 11. Tests

- **Off is off:** with `particles = 0`, the image is the same. No two images ever are to the last pixel, with or without particles, so up to 0.2 % of them may differ.
- Every particle shows at the pixel where it should be, and no pixel shows one that is behind something or not there.
- The closer of two particles wins, in either order.
- Particles in the air never jump: not when the camera moves, not when the wind changes, and also not 100 km from the origin and after hours.
- They leave nothing behind in the images after them.
- No drop below a roof, one next to it.
- The circle: full, empty, more at once than there is room, and kinds with different lives.
- **A source is even:** as many particles, equally spread, at 30 and at 240 FPS, also along an arc.
- Every number of the table survives writing and reading. A new one cannot be forgotten, as the test goes through the table.
- Mistakes in effects are explained with their line, and all that come with the game are valid.

## 12. What could go wrong

| Risk | What then |
|---|---|
| Being open costs time, as one shader asks about every block | Layers in the air run one by one, so all of their threads do the same. For stored ones, step 2 measures it. If needed, those that never touch anything get a step of their own |
| The editor grows without end | What section 7 lists, and no more, until an effect fails for lack of it |
| Steps of 1.25 cm look like stutter for slow things | `smooth` for each layer |
| Edges of trunks flicker by a pixel in front of snow, as depth is shifted a little in every frame and the image is not | The beacon has the same and nobody minds. Otherwise compare with the nearest of four depths |
| The maps of roofs lag behind a fast camera | New places first. Until then, it does not rain there |
| Particles under water look as if they were in air | What is in the air is off in water. Bubbles get the color of the water when they are built |
| Too much of it: the image gets restless | Few by default. The slider goes down to 0 |

## 13. Decided, and why

- **Building blocks, not a graph and not code for each effect.** See section 4.
- **Not in the rings.** Particles as voxels would have shadows and light for free, but every one of them would change bricks, rectangles and light in every frame.
- **No shadows** from particles. At their size nobody would miss them.
- **No sorting, no see-through particles.** Smoke is made of cubes that get smaller.
- **Particles do not push each other.** That is a different and far more expensive thing.
