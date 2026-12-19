// Shared by every pass: data layouts, the voxel tracer, random numbers and the sky.
#include <metal_stdlib>
using namespace metal;

// Layouts mirror `bs-world` and `bs-render`.
struct Brick {
    uint mask[16];
    uint indices[64];
    ushort palette[16];
};

struct Material {
    packed_float3 albedo;
    float emission;
    float reflectance; // Share of light mirrored at a right angle. 0 means fully matte.
};

constant int RING_CELLS = 128;
constant int RING_LEVELS = 10;

// Positions are in world voxels, relative to a base near the camera that changes as it moves.
struct Camera {
    float4 position;
    float4 right; // Reaches the right edge of the view at distance 1; `up` likewise.
    float4 up;
    float4 forward;
};

struct Ring {
    int4 origin; // The lowest corner in world voxels, absolute.
    float4 low;  // The same, relative to the base. w is 0 while the ring is not loaded, and 2 for
                 // the last one that is.
    int4 first;  // The box of cells that is filled, and the index of the ring's first cell in w.
    int4 end;
};

// The sun, or the moon at night, and the air.
struct Light {
    float4 sun;      // Direction towards it, and the tangent of its angular radius.
    float4 sunlight; // w: haze per voxel of distance.
    float4 zenith;   // w: brightness of the stars.
    float4 horizon;
    float4 glow;     // Around the sun. w: scales everything that emits light.
};

constant uint MODE_REFERENCE = 0; // Finds the light the slow way, without cache or blur.
constant uint MODE_PATH = 1;
constant uint MODE_RAY = 2;       // No fine shading in corners.
constant uint MODE_SIMPLE = 3;    // No bounced light at all.

// What to show instead of the finished image.
constant uint VIEW_LIGHT = 1;    // Light without the colors of surfaces.
constant uint VIEW_LEVELS = 2;   // A color for each level of detail.
constant uint VIEW_SURFACES = 3; // A color for each direction that surfaces face.

struct Frame {
    Camera camera;
    Camera previous;
    Light light;
    float4 jitter;       // Shift of this frame and the last one within a pixel.
    uint2 size;          // Traced pixels.
    uint index;
    uint history;        // Longest history to keep. 0 discards it.
    uint mode;
    uint shadows;
    float lod_distance;  // How far the finest voxels reach. Each further level reaches twice as far.
    float cache_history; // Samples that patches of the light cache average over.
    uint view;
    uint is_still;       // 1 if nothing changed for a while: not the camera, the light or the world.
    uint padding[2];
    float4 clouds;       // x: share of the sky they cover, yz: how far they moved, w: height of the base.
    float4 air;          // x: fog per voxel at the height of the sea, y: 1 if the sun is the moon.
    Ring rings[RING_LEVELS];
};

struct World {
    const device uint *cells;
    const device Brick *bricks;
    constant Ring *rings;
};

struct Hit {
    float t;       // In world voxels.
    uint material; // 0 is a miss.
    uint face;     // axis * 2, plus 1 if the surface faces the negative direction.
    int level;
    int3 voxel;    // Within the ring, in its voxels.
};

// Cells without a brick have bit 31 set. Solid ones hold their material in the low 16 bits. Empty
// ones have bit 30 set too. For each of the eight diagonal directions, three of their bits choose
// the size of an empty cube of cells that starts there.
constant uint UNIFORM = 1u << 31;
constant int SKIPS[8] = {1, 2, 3, 5, 8, 14, 24, 40};

static int nearest(float3 t) {
    if (t.x <= t.y && t.x <= t.z) return 0;
    return t.y <= t.z ? 1 : 2;
}

static uint brick_material(const device Brick &brick, uint i) {
    return brick.palette[brick.indices[i >> 3] >> ((i & 7) * 4) & 15];
}

static uint read_cell(World world, int level, int3 at) {
    uint i = at.x + RING_CELLS * (at.y + RING_CELLS * at.z);
    return world.cells[uint(world.rings[level].first.w) + i];
}

// Finds the first solid voxel along a ray. `trace` in `bs-world/src/trace.rs` does the same on the
// CPU in a simpler way, and tests compare the two.
//
// Every step leaves a box that is known to be empty: a group of cells, 4³ or 2³ voxels, or one
// voxel. One loop for all of them keeps neighboring rays in step, which GPUs like. The boundaries come from
// integers, so errors do not add up.
//
// Starts at distance `t` in ring `level`, or the first one after it that contains that point.
// Rays move on to the next ring where one ends, or earlier: if `coarsen` is not 0, after that many
// voxels of the ring's size, and if `lod` is not 0, at that distance, doubled for every level. Hits
// beyond `t_max` count as misses.
static Hit trace(World world, float3 origin, float3 direction, float t, float t_max, int level,
                 float coarsen, float lod = 0.0) {
    Hit miss = {INFINITY, 0, 0, 0, int3(0)};
    direction = select(direction, float3(1e-8), abs(direction) < 1e-8);
    int3 ahead = int3(direction > 0.0);
    uint octant = ahead.x + 2 * ahead.y + 4 * ahead.z;
    int axis = 1;

    for (; level < RING_LEVELS; level++) {
        constant Ring &ring = world.rings[level];
        if (ring.low.w == 0.0) continue;
        // The ray in this ring's voxels. `t` keeps counting world voxels.
        float scale = float(1 << level);
        float3 o = (origin - ring.low.xyz) / scale;
        float3 d = direction / scale;
        float3 inverse = 1.0 / d;
        float limit = INFINITY;
        if (ring.low.w != 2.0) {
            if (coarsen > 0.0) limit = t + coarsen * scale;
            if (lod > 0.0) limit = lod * scale;
        }
        if (t > limit) continue;
        int3 first = ring.first.xyz;
        int3 end = ring.end.xyz;

        int3 voxel = int3(floor(o + d * t));
        while (all(voxel >= first * 8) && all(voxel < end * 8)) {
            int3 cell = voxel >> 3;
            uint contents = read_cell(world, level, cell);
            bool empty = contents >> 30 == 3;
            uint material = empty ? 0 : contents & 0xFFFF;
            // The empty box around this voxel that the next step leaves.
            int3 low;
            int3 high;
            if (contents & UNIFORM) {
                int skip = empty ? SKIPS[contents >> (3 * octant) & 7] : 1;
                low = max(select(cell - skip + 1, cell, ahead == 1), first) * 8;
                high = min(select(cell + 1, cell + skip, ahead == 1), end) * 8;
            } else {
                // Each mask word covers a slab of 8×4×1 voxels.
                const device Brick &brick = world.bricks[contents];
                uint3 in = uint3(voxel & 7);
                uint i = in.x + 8 * (in.y + 8 * in.z);
                uint block = (in.y >> 2) + (in.z & 4) * 2;
                uint near_x = 0x0F0F0F0Fu << (in.x & 4);
                uint4 slabs = uint4(brick.mask[block], brick.mask[block + 2],
                                    brick.mask[block + 4], brick.mask[block + 6]);
                uint near = (slabs.x | slabs.y | slabs.z | slabs.w) & near_x;
                bool solid = slabs[in.z & 3] >> (i & 31) & 1;
                material = solid ? brick_material(brick, i) : 0;
                // The same for the 2³ voxels around this one.
                uint2 pair = in.z & 2 ? slabs.zw : slabs.xy;
                uint block_rows = in.y & 2 ? 0xFFFF0000u : 0x0000FFFFu;
                uint closest = (pair.x | pair.y) & (0x03030303u << (in.x & 6)) & block_rows;
                int size = near == 0 ? 4 : closest == 0 ? 2 : 1;
                low = voxel & -size;
                high = low + size;
            }
            if (material != 0) {
                return {t, material, uint(axis * 2 + ahead[axis]), level, voxel};
            }
            float3 exit = (float3(select(low, high, ahead == 1)) - o) * inverse;
            t = min3(exit.x, exit.y, exit.z);
            axis = exit.x == t ? 0 : exit.y == t ? 1 : 2;
            if (t > t_max) return miss;
            if (t > limit && (contents & UNIFORM)) break;
            int3 next = clamp(int3(floor(o + d * t)), low, high - 1);
            int3 beyond = select(low - 1, high, ahead == 1);
            voxel = select(next, beyond, axis == int3(0, 1, 2));
        }
    }
    return miss;
}

static float3 face_normal(uint face) {
    float3 normal = 0.0;
    normal[face >> 1] = face & 1 ? -1.0 : 1.0;
    return normal;
}

static uint pcg(thread uint &state) {
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28) + 4)) ^ state) * 277803737u;
    return word >> 22 ^ word;
}

static float random(thread uint &state) {
    return float(pcg(state) >> 8) * 0x1p-24;
}

static uint hash(int3 at) {
    uint state = uint(at.x) * 73856093u ^ uint(at.y) * 19349663u ^ uint(at.z) * 83492791u;
    return pcg(state);
}

// Gives each voxel its own slight shade, so flat surfaces still read as voxels.
static float3 voxel_albedo(const device Material *materials, uint material, World world, int level,
                           int3 voxel) {
    voxel += world.rings[level].origin.xyz >> level;
    float shade = float(hash(voxel) & 0xFF) / 255.0;
    return float3(materials[material].albedo) * (0.82 + 0.36 * shade);
}

static float3 sky(float3 d, constant Light &light) {
    float height = saturate(d.y);
    float3 color = mix(light.horizon.rgb, light.zenith.rgb, 1.0 - pow(1.0 - height, 3.0));
    float toward = saturate(dot(d, light.sun.xyz));
    return color + light.glow.rgb * (0.35 * pow(toward, 8.0) + 0.5 * pow(toward, 128.0));
}

// Light from the whole sky, for where nothing better is known.
static float3 ambient(float3 n, constant Light &light) {
    return mix(light.horizon.rgb, light.zenith.rgb, 0.5) * (0.65 + 0.35 * n.y);
}

// How much of the sun's light a surface gets that nothing is in front of. Without shadows, every
// side gets the same, or those that face away would still look shaded.
static float sunlight_share(float3 n, constant Frame &frame) {
    return frame.shadows ? max(dot(n, frame.light.sun.xyz), 0.0) : 0.6;
}

static float3 view_ray(Camera camera, float2 uv) {
    float2 screen = float2(uv.x, 1.0 - uv.y) * 2.0 - 1.0;
    return normalize(camera.forward.xyz + camera.right.xyz * screen.x + camera.up.xyz * screen.y);
}

// What the first hit of a pixel is. Packed into two integers: the distance, then
// face | level << 4 | material << 8.
struct Surface {
    float t;
    uint face;
    int level;
    uint material;
};

static uint4 pack_surface(Hit hit) {
    return uint4(as_type<uint>(hit.t), hit.face | uint(hit.level) << 4 | hit.material << 8, 0, 0);
}

static Surface unpack_surface(uint2 packed) {
    return {as_type<float>(packed.x), packed.y & 15, int(packed.y >> 4 & 15), packed.y >> 8};
}

// Where a point appears on the screen. The inverse of `view_ray`.
static float2 project(Camera camera, float3 position) {
    float3 offset = position - camera.position.xyz;
    float depth = dot(offset, camera.forward.xyz);
    float2 screen = float2(dot(offset, camera.right.xyz) / length_squared(camera.right.xyz),
                           dot(offset, camera.up.xyz) / length_squared(camera.up.xyz)) / depth;
    return depth > 0.0 ? float2(screen.x + 1.0, 1.0 - screen.y) * 0.5 : float2(-1.0);
}

static float3 surface_position(Camera camera, float2 uv, float t) {
    return camera.position.xyz + view_ray(camera, uv) * t;
}

// The voxel behind a point on one of its faces, within the ring. Fractions stay inside the voxel.
static float3 voxel_position(World world, int level, float3 position, float3 normal) {
    return (position - world.rings[level].low.xyz) / float(1 << level) - normal * 0.5;
}

// Lighting is traced at half the resolution. Its pixel (x, y) belongs to the full one at 2(x, y).
static float2 pixel_uv(uint2 at, constant Frame &frame) {
    return (float2(at) + 0.5 + frame.jitter.xy) / float2(frame.size);
}

// How far apart two voxel faces may be and still count as the same surface. Grows with distance,
// where a pixel covers several voxels.
static float plane_tolerance(float t) {
    return 0.1 + t * 0.002;
}

static float luminance(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}
