# Brickstorm: voxel renderer plan

*Working name. Rust, Apple silicon, Metal, zero crates. Status: P0 to P5 and P7 built, 2026-12-19. See section 11.*

## 1. North star

Fly across a procedurally generated world with a 3 km view radius, with 5 cm voxels up close. Everything is path traced at one sample per pixel and denoised. Pour lava into a cave and the walls light up in real time. Everything from the window to the PNG encoder is ours.

## 2. Constraints

- **Zero dependencies.** No crates in `Cargo.toml` or `Cargo.lock`, dev-dependencies included. Allowed: `std`, system frameworks (Metal, AppKit, QuartzCore, CoreGraphics, Foundation), libobjc, and our own crates. Frameworks are linked with `#[link(name = "Metal", kind = "framework")]` and hand-written `extern "C"` declarations.
  - *Interpretation to confirm:* zero crates. If "zero dependencies" also meant zero system frameworks, the engine would have to be a CPU renderer that writes frames to files. I don't recommend that.
- **Machine (checked 2026-12-19):** Apple M5, 10-core GPU, Metal 4, 24 GB unified memory, macOS 27.3. Homebrew Rust 1.100.1 with no rustup, so pin the toolchain with `rust-version`. `xcrun` resolves the Metal compiler. Xcode-beta is the active developer directory.
- **Platform:** macOS on Apple silicon only for v1. Gate with `cfg(target_arch = "aarch64")`.

## 3. Architecture

Cargo workspace with ten local crates, none from crates.io. Each is created when a phase first needs it; `bs-sim` and `bs-bench` do not exist yet.

| Crate | Responsibility |
|---|---|
| `bs-sys` | Raw FFI: libobjc (`objc_msgSend`, `sel_registerName`, autorelease pools), Metal, AppKit, QuartzCore, CoreGraphics. Typed `msg!` macro and an RAII `Obj` (retain/release). |
| `bs-core` | Math (f32 vectors, matrices, AABB, DDA), work-stealing job system, arenas, logger, `key = value` config, Chrome-trace writer, PNG encoder. |
| `bs-world` | Voxel and material types, paletted chunks, brick format, clipmap rings, edit API, region files with our own LZ77-style compressor. |
| `bs-gen` | Own noise (Perlin or OpenSimplex2-style), terrain, caves, ores, trees. |
| `bs-gpu` | Metal wrapper: device, queues, shared buffers, textures, compute pipelines, acceleration structures, shared events. |
| `bs-render` | Frame graph and passes: G-buffer, DDA reference, RT trace, accumulate, denoise, tonemap, overlay. |
| `bs-ui` | Interface toolkit that knows nothing about the game: text in the system font (CoreText), panels, sliders, switches, drawn in one GPU call. |
| `bs-sim` | GPU cellular automaton: sand, water, lava, temperature. |
| `bs-app` | Binary: window, input, camera, game loop. `build.rs` compiles `.metal` to `.metallib` for release. |
| `bs-bench` | Binaries for benchmarks and golden tests. |

**Frame pipeline (P7 target)**

```
camera (camera-relative f32)
 → primary visibility (RT tiles, or DDA reference)  → G-buffer: depth, normal, material, motion
 → direct light: sun (cone-sampled shadow ray) + emissive light list
 → one-bounce indirect (cosine-weighted, 1 spp)
 → temporal accumulate (reprojection; per-brick version stamps reject stale history)
 → À-trous denoise, 4–5 passes, guided by G-buffer
 → tonemap → interface (`bs-ui`) → present
```

## 4. Decisions (defaults; change any of them)

1. **Metal, not Vulkan.** Unified memory, hardware ray tracing on M3 and later, Metal 4 on this machine. Vulkan would mean hand-writing a loader on top of far more FFI.
2. **Objective-C bridge by hand.**
   - `objc_msgSend` is cast to a typed function pointer per call shape, through one macro. Every selector used is listed in one file.
   - One autorelease pool per frame. Without it, autoreleased objects leak.
   - No Objective-C blocks. If one is unavoidable, hand-build a no-capture global block literal.
   - No subclassing. The AppKit loop polls `nextEventMatchingMask:untilDate:inMode:dequeue:`, forwards events with `sendEvent:`, and treats a hidden window as a quit signal.
3. **Shaders are MSL.** Dev builds compile source at runtime with `newLibraryWithSource:options:error:` and hot-reload on mtime change. Release builds embed the same source, which needs no build script and no Xcode.
4. **Brick = 8³ voxels, 352 bytes.** 64 B occupancy bitmask, 256 B of 4-bit palette indices, 32 B per-brick palette of 16 × u16 material IDs. The CPU uses the same bricks, so there is no separate chunk format and nothing to convert. Empty cells store the distance to the nearest solid cell, which lets rays cross open space in one step.
5. **Clipmap LOD.** Base voxel 5 cm, so a brick is 40 cm. Eight nested rings, each a 128³ brick-index grid (8 × 128³ × 4 B = 64 MB total). Each ring doubles voxel size. Ring k covers ±25.6 m × 2^k, so ring 7 reaches ±3.3 km with 6.4 m voxels at the horizon. Rings shift with toroidal addressing, so a shift only rewrites the index, never moves brick data. Each ring holds about 128² surface cells per layer, so memory follows visible surface, not view distance: a few hundred thousand resident bricks, about 100 MB.
6. **Two tracers, one truth.**
   - **Reference:** compute DDA (Amanatides–Woo) over the clipmap. Slow and simple, and the oracle for every test.
   - **Fast:** hardware RT. One BLAS per 16³-brick tile, with an AABB per non-empty brick, in tile-local space. TLAS instances carry placement, so camera motion never rebuilds a BLAS. An intersection function runs the 8³ in-brick DDA.
   - Rings shift in whole-tile steps (16 bricks), so BLAS rebuilds are amortized.
7. **Path-tracing look.** One sample per pixel, temporal accumulation with reprojection, À-trous denoise guided by normal, depth and material (Dammertz et al. 2010; variance guidance from SVGF, Schied et al. 2017). Sun with a soft-shadow cone, analytic sky (Hošek & Wilkie 2012), emissive voxels in a light list.
8. **Coordinates.** World positions are i64 voxel indices on the CPU. The GPU sees camera-relative f32. f32 is precise enough at 3 km for 5 cm voxels (ULP ≈ 0.25 mm), but shadow-ray epsilons and matrix translation error grow with magnitude, so the GPU stays camera-relative.
9. **Concurrency.** Our own work-stealing deque (Chase–Lev) on `std::thread`. No async runtime. Jobs: terrain generation, brick packing, BLAS builds.
10. **Memory.** `MTLStorageModeShared` buffers on unified memory. Workers write bricks directly, and a triple-buffered shared-event ring guards reuse. No staging copies. Process budget: 8 GB, configurable.
11. **Our own tooling.** PNG writer using stored deflate, CRC-32 and Adler-32 (about 200 lines; files are large but fine). CPU spans go to Chrome trace JSON. GPU time comes from `GPUStartTime` and `GPUEndTime` on command buffers.

**Budget.** The frame budget at 60 fps is 16.6 ms. As a starting split: about 9 ms for tracing, 2 ms for denoise, 2 ms for simulation, and the rest for overhead. These are guesses until P7 measures them.

## 5. Phases

Each phase ends in something you can see or measure.

| Phase | Work | Exit criterion |
|---|---|---|
| **P0 Foundations** | Workspace, logger, timers, config. A check script fails if `Cargo.lock` contains any `source =` line. | Clean `cargo build --release`; `cargo tree` lists only workspace members. |
| **P1 Window and Metal** | ObjC bridge, NSWindow with CAMetalLayer, clear color at vsync, polled event loop, keyboard and mouse, resize, clean quit. | 60 fps clear. `leaks <pid>` clean after a 10-minute resize-and-move soak. |
| **P2 Compute and tooling** | Runtime MSL compile with hot reload, compute gradient, PNG screenshot, GPU timings in overlay. | Shader edit visible in under a second; screenshot opens in Preview. |
| **P3 Voxel data** | Paletted chunks, brick format, deterministic generator using our own noise. | `cargo test` covers round-trips and a fixed-seed world hash that changes only on purpose. |
| **P4 Reference renderer** ★ | Flat-grid DDA compute with normals and sun shadows, plus a CPU twin in `bs-core`. | GPU matches CPU on 10,000 seeded rays within 1/255 per channel. Golden-test shaders compile with fast-math off. |
| **P5 Clipmap and streaming** | Eight toroidal rings, job system, shared brick pool, camera-driven loading. | Fly out to a 3.3 km view radius with no frame over 33 ms caused by streaming. Resident bricks and memory logged per frame. |
| **P6 Hardware RT** | Tile BLAS and TLAS, intersection-function DDA. | Pixel-matches the P5 oracle within tolerance. Perf table in `docs/perf.md`. Faster backend becomes default; the other stays as a test oracle. |
| **P7 Path tracing and denoise** | One sample per pixel, reprojection, À-trous denoise, sun and sky. | 1280×720 at 60 fps (v1 target), or a documented gap with a profile. |
| **P8 Lights** | Emissive light list with uniform sampling first. | 500 emissive voxels in a cave; noise bounded; falloff correct. Stretch: ReSTIR DI (Bitterli et al. 2020). |
| **P9 Simulation** | GPU cellular automaton for sand, water and lava with diffusing temperature. Lava emits light. Brush tool. Dirty-tile mask read back one frame late, then BLAS rebuilds for those tiles. | 720p at 60 fps target while water and lava change every frame in a 128³ region. |
| **P10 Persistence and tools** | Region files with our compressor, undo, trace export. | Save and load round-trips byte-identical. Undo works for 100 edits. |

★ First milestone that is a real voxel renderer.

**P11 Crazy stretch (pick any):**
- **Neural radiance cache** (Müller et al. 2021): a small MLP trained online in MSL with simdgroup-matrix ops, no ML framework. Exit: lower noise than P7 at equal sample count, judged against a long offline render.
- **Radiance cascades** (Sannikov 2023) on the clipmap as a GI alternative for dynamic light.
- **MetalFX temporal upscaling** (system framework, so allowed): render 720p, present 1080p.
- **User-written MSL rules** for the simulation, hot-reloaded.

## 6. Verification

- `cargo test` runs without a GPU: world, generator, formats, math.
- GPU golden tests use a fixed seed and camera. Each pass is compared to its oracle, and the tolerance is written next to each test.
- `bs-bench` prints CPU ms, GPU ms, rays/s, resident bricks and bytes uploaded per frame. Results go into `docs/perf.md` with date and build.
- `leaks` after a scripted run.
- Zero-dependency check from P0 runs on every build.

## 7. Non-goals for v1

Windows, Linux, Intel Macs, Vulkan, audio, networking, scripting languages, and any crate at all, dev-dependencies included.

## 8. Risks

| Risk | Mitigation |
|---|---|
| A wrong `objc_msgSend` signature is undefined behavior | Typed macro per call shape. `respondsToSelector:` assertions in debug. One file lists every selector. |
| Metal RT is verbose (descriptors, instance tables) | Isolated in `bs-gpu::accel`. P6 can slip without blocking anything else. |
| AppKit deprecations between macOS releases | Window code lives in one file. Expect small fixes each release. |
| Scope creep | Every phase ends in a screenshot or number. P4 is the first "done" line. |
| Streaming memory blowup | Hard budget in config, LRU eviction per ring, per-frame metrics. |
| Xcode-beta churn | Record the Xcode build in `docs/perf.md`. Keep shader compilation in one place. |

## 9. Reading list

- Amanatides & Woo, *A Fast Voxel Traversal Algorithm for Ray Tracing* (1987): the DDA.
- Losasso & Hoppe, *Geometry Clipmaps: Terrain Rendering Using Nested Regular Grids* (2004): ring LOD.
- Dammertz et al., *Edge-Avoiding À-Trous Wavelets* (2010); Schied et al., *SVGF* (2017): denoising.
- Hošek & Wilkie, *An Analytic Model for Full Spectral Sky-Dome Radiance* (2012): sky.
- Bitterli et al., *ReSTIR* (2020): many-light sampling.
- Müller et al., *Real-Time Neural Radiance Caching for Path Tracing* (2021).
- Sannikov, *Radiance Cascades* (2023).
- Chase & Lev, *Dynamic Circular Work-Stealing Deque* (2005).

## 10. Open questions

1. Is "zero dependencies" zero crates, with system frameworks through FFI allowed?
2. What comes first: visuals, world scale, or simulation?
3. ~~Is Mac-only right for v1?~~ Yes, decided 2026-12-19.

## 11. Status

| Phase | State |
|---|---|
| P0, P2, P3, P4 | Done. GPU and CPU tracers agree on 20,000 rays, also where rays switch to coarser voxels. |
| P1 | Built. Full screen with F, settings with Tab. |
| P5 | Built. The world is endless, with ten rings of detail reaching 13 km. |
| P7 | Built, and since reworked around a light cache. |
| P6 | Not started. Tracing uses compute shaders only, not the M5's ray tracing units. |

**Where this differs from the plan above**

- **Light cache (new).** Indirect light is stored in the world, in patches of 4³ voxels per face direction, and refined by a fixed 57,600 paths per frame. Caves are therefore smooth in motion, and the cost of bounced light hardly depends on the resolution. See `shaders/cache.metal`.
- **Lighting is traced at half the resolution** of what is visible, and spread to pixels on the same surface.
- **The interface** is its own crate, `bs-ui`, instead of a bitmap font in the renderer. What the menu and the statistics show is decided in `bs-app`.
- **MetalFX** upscales from 60 % by default and smooths edges. Planned for P11.
- **Rings are cubes that get rebuilt, not toroidal.** A ring starts as a small box around the viewer and grows outwards. The most urgent ring is built first, looking ahead in the direction of flight.
- **Levels of detail blend.** Each pixel and frame switches levels at a slightly different distance.

**Frame rates** in a 2560×1300 window, flying, vsync off:

| Lighting | Resolution | Frame time (median) |
|---|---|---|
| Path tracing | 60 % | 8.4 ms |
| Path tracing | 50 % | 6.4 ms |
| Simple | 40 % | 4.2 ms |

Before the rework, path tracing at 2560×1440 took 41 ms outdoors and 92 ms in caves.

**Known limits**

- With vsync on a 240 Hz display, a frame that takes a little over 4.2 ms waits for the next refresh, which halves the frame rate.
- Views from high up over forest are the slowest.
- Blending levels of detail makes distant trees look slightly see-through while they change.
- Simple lighting has no bounced light, so caves are too bright and lava does not light them.
- AppKit blocks our loop while the user drags the window or its edges, so rendering pauses until they let go.
- GPU timings drift by up to 2× with clock speed and other apps. Compare builds by alternating them, never one after the other.

**Next:** P6 (hardware ray tracing) or MetalFX frame interpolation for higher frame rates, then P8 to P10.
