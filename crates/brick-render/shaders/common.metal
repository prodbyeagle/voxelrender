// Shared by every pass: data layouts, random numbers, the sky, and where pixels look.
#include <metal_stdlib>
using namespace metal;

// Layouts mirror `brick-world` and `brick-render`.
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

constant int RING_CELLS = 192;
constant int RING_LEVELS = 10;
constant int LAYERS = 5;      // Of waves, see `brick-render/src/waves.rs`.
constant uint WATER = 25;     // As in `brick-world/src/material.rs`.
constant uint PLANT_FACE = 8; // What plants have instead of one of the six sides of a voxel.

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
    int4 end;    // w: the number of the ring's map of water.
};

// The sun, or the moon at night, and the air.
struct Light {
    float4 sun;      // Direction towards it, and the tangent of its angular radius.
    float4 sunlight; // w: haze per voxel of distance.
    float4 zenith;   // w: brightness of the stars.
    float4 horizon;
    float4 glow; // Around the sun. w: scales everything that emits light.
};

// `Lighting` in `brick-render`. Everything else is for `Lighting::Path`.
constant uint MODE_REFERENCE = 0; // Finds the light the slow way, without cache or blur.
constant uint MODE_RAY = 2;       // No fine shading in corners.
constant uint MODE_SIMPLE = 3;    // No bounced light at all.

// What to show instead of the finished image.
constant uint VIEW_LIGHT = 1;    // Light without the colors of surfaces.
constant uint VIEW_LEVELS = 2;   // A color for each level of detail.
constant uint VIEW_SURFACES = 3; // A color for each direction that surfaces face.
constant uint VIEW_ALBEDO = 4;   // Colors of surfaces without any light.
constant uint VIEW_DISTANCE = 5; // A color for how far away a surface is.
constant uint VIEW_SUN = 6;      // Surfaces facing the sun, and an arrow towards it.
constant uint VIEW_HOLES = 7;    // Levels of detail, and gaps in them. See `coverage.metal`.

// A picture of the sun, the moon or a galaxy in the sky. See `src/heaven.rs`.
struct Orb {
    float4 toward; // w: cosine of the angle to its corners.
    float4 right;  // To its right side. w: tangent of the angle to its edges.
    float4 tile; // Its corner, as a share of all pictures, and its width in pixels. w: how bright,
                 // below 0 if it is as faint as stars.
};

constant int ORBS = 10;

struct Frame {
    Camera camera;
    Camera previous;
    Light light;
    float4 jitter; // Shift of this frame and the last one within a pixel.
    uint2 size;    // Traced pixels.
    uint index;
    uint history; // Longest history to keep. 0 discards it.
    uint mode;
    uint shadows;
    float lod_distance; // How far the finest voxels reach. Each further level reaches twice as far.
    uint view;
    uint is_still;   // 1 if nothing changed for a while: not the camera, the light or the world. 2
                     // if only time passed, while the camera rested.
    uint light_step; // Light is found for every so many pixels along each axis.
    uint sun_rays;   // How many rays towards the sun count while it moves. 0 while it rests.
    uint
        show_all_levels; // 1 to draw every level of detail in full, without distance-based choices.
    uint water_off;      // 1 to shade water like any other voxel, without waves.
    uint sun_since;      // Rays from before this frame went to where the sun no longer is.
    float
        dimmed; // What particles that glow are multiplied by. Eyes that are used to the night would
                // otherwise see nothing but white.
    uint orb_count;
    uint sun_pace;    // Frames between two rays of a field while the sun moves.
    uint light_since; // Cached light from before this frame fell from another sun.
    uint spare[2];
    float4 clouds; // x: share of the sky they cover, yz: how far they moved, w: height of the base.
    float4 wind;   // As in `World`.
    int4 base;     // w: tiny voxels per voxel.
    int4 squares;  // As in `World`, with both rests in z, 16 bits each.
    float4 water;  // x: 1 if the camera is in it, y: where waves are in washing up the shore,
                   // z: how much foam the wind makes.
    float4 wave_places[LAYERS]; // See `Waves` in `brick-render/src/waves.rs`.
    float4 wave_sizes[LAYERS];
    float4 air;  // x: fog per voxel at the height of the sea, y: how clear the sky is, from 0 to 1,
                 // z: 1 if `upscale` follows. w: how long the shutter is open for motion blur, as a
                 // share of a frame. 0 for none.
    float4 turn; // Sine and cosine of how far the sky has turned since the sun rose, and of the
                 // direction in which it does.
    Orb orbs[ORBS];
    Ring rings[RING_LEVELS];
};

struct World {
    const device uint *cells;
    const device Brick *bricks;
    constant Ring *rings;
    // Only needed for rays that see plants.
    const device uint *plants;
    float3 eye;  // Where the camera is.
    int3 base;   // What shader positions are relative to, in the world.
    float4 wind; // xy: direction, z: strength, w: time.
    int parts;   // How many tiny voxels of plants are as wide as a voxel.
    // The land's division into squares for plants, see `brick-plants`. xy: the square that the base is
    // in, w: the width of squares. Then how many voxels of that square lie before the base.
    int4 squares;
    int2 squares_rest;
    float squares_inverse;
    uint passable; // A material that rays go through: water, if they start in it.
};

struct Hit {
    float t;       // In world voxels.
    uint material; // 0 is a miss.
    uint face;     // axis * 2, plus 1 if the surface faces the negative direction.
    int level;
    int3 voxel; // Within the ring, in its voxels.
    // Brightness of the color of plants, where 128 is normal. For rays that see plants but hit
    // something else: whether they came through a voxel with a plant.
    uint shade;
};

// Plants count as facing up. Light on them is then as calm as on the ground they grow on.
static float3 face_normal(uint face) {
    if (face == PLANT_FACE) return float3(0.0, 1.0, 0.0);
    float3 normal = 0.0;
    normal[face >> 1] = face & 1 ? -1.0 : 1.0;
    return normal;
}

static uint pcg(thread uint &state) {
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28) + 4)) ^ state) * 277803737u;
    return word >> 22 ^ word;
}

static float random(thread uint &state) { return float(pcg(state) >> 8) * 0x1p-24; }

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

// The same with what is special about plants: the sides of blades catch light from a low sun, too.
static float sun_facing(float3 n, bool is_plant, constant Frame &frame) {
    float facing = sunlight_share(n, frame);
    return is_plant && frame.shadows ? mix(facing, 1.0, 0.2) : facing;
}

static float3 view_ray(Camera camera, float2 uv) {
    float2 screen = float2(uv.x, 1.0 - uv.y) * 2.0 - 1.0;
    return normalize(camera.forward.xyz + camera.right.xyz * screen.x + camera.up.xyz * screen.y);
}

// What the first hit of a pixel is. Packed into two integers: the distance, then
// face | level << 4 | material << 8 | shade << 24.
struct Surface {
    float t;
    uint face;
    int level;
    uint material;
    uint shade;
};

static Surface unpack_surface(uint2 packed) {
    return {as_type<float>(packed.x), packed.y & 15, int(packed.y >> 4 & 15),
            packed.y >> 8 & 0xFFFF, packed.y >> 24};
}

// Where a point appears on the screen. The inverse of `view_ray`.
static float2 project(Camera camera, float3 position) {
    float3 offset = position - camera.position.xyz;
    float depth = dot(offset, camera.forward.xyz);
    float2 screen = float2(dot(offset, camera.right.xyz) / length_squared(camera.right.xyz),
                           dot(offset, camera.up.xyz) / length_squared(camera.up.xyz)) /
                    depth;
    return depth > 0.0 ? float2(screen.x + 1.0, 1.0 - screen.y) * 0.5 : float2(-1.0);
}

static float3 surface_position(Camera camera, float2 uv, float t) {
    return camera.position.xyz + view_ray(camera, uv) * t;
}

// The voxel behind a point on one of its faces, within the ring. Fractions stay inside the voxel.
static float3 voxel_position(World world, int level, float3 position, float3 normal) {
    return (position - world.rings[level].low.xyz) / float(1 << level) - normal * 0.5;
}

// Lighting is traced at a lower resolution. Its pixel (x, y) belongs to the full one at
// `light_step` times (x, y).
static float2 pixel_uv(uint2 at, constant Frame &frame) {
    return (float2(at) + 0.5 + frame.jitter.xy) / float2(frame.size);
}

// How many voxels a traced pixel is wide at a distance.
static float pixel_width(constant Frame &frame, float t) {
    return t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
}

// How far apart two voxel faces may be and still count as the same surface. Grows with distance,
// where a pixel covers several voxels.
static float plane_tolerance(float t) { return 0.1 + t * 0.002; }

// Voxels that light may be shared across on plants, whose parts are all at different heights.
constant float PLANT_TOLERANCE = 3.0;

static float surface_tolerance(Surface surface) {
    return surface.face == PLANT_FACE ? PLANT_TOLERANCE : plane_tolerance(surface.t);
}

constant float PART_METERS = 0.0125; // As in `brick-world/src/scale.rs`.

static float voxel_meters(constant Frame &frame) { return float(frame.base.w) * PART_METERS; }

static World world_of(const device uint *cells, const device Brick *bricks,
                      const device uint *plants, constant Frame &frame) {
    return {cells,
            bricks,
            frame.rings,
            plants,
            frame.camera.position.xyz,
            frame.base.xyz,
            frame.wind,
            frame.base.w,
            frame.squares,
            int2(frame.squares.z & 0xFFFF, frame.squares.z >> 16),
            1.0 / float(frame.squares.w),
            frame.water.x > 0.0 ? WATER : 0xFFFFFFFFu};
}

static float luminance(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

// Averages are taken with bright colors toned down. A single very bright sample would otherwise
// outweigh all others and make edges flicker.
static float3 tone_down(float3 c) { return c / (1.0 + luminance(c)); }

static float3 tone_up(float3 c) { return c / max(1.0 - luminance(c), 1e-3); }

// Surfaces face along an axis, so whether two lie in the same plane only takes one coordinate. This
// finds it for many pixels of the light close to each other.
struct Planes {
    float3 ray; // Through the first pixel, not normalized.
    float3 right;
    float3 down; // What one pixel of the light further changes.
    int axis;
    float origin;

    // Where the surface lies that is seen `offset` pixels of the light away at a distance.
    float at(float2 offset, float t) const {
        float3 d = ray + right * offset.x + down * offset.y;
        return origin + d[axis] * t * rsqrt(dot(d, d));
    }

    // The same for four of them.
    float4 at(float4 x, float4 y, float4 t) const {
        float4 along = ray[axis] + right[axis] * x + down[axis] * y;
        float4 square = 0.0;
        for (int i = 0; i < 3; i++) {
            float4 d = ray[i] + right[i] * x + down[i] * y;
            square += d * d;
        }
        return origin + along * t * rsqrt(square);
    }
};

static Planes planes_around(constant Frame &frame, int2 pixel, uint face) {
    float2 uv =
        (float2(pixel) * float(frame.light_step) + 0.5 + frame.jitter.xy) / float2(frame.size);
    float2 screen = float2(uv.x, 1.0 - uv.y) * 2.0 - 1.0;
    float2 step = 2.0 * float(frame.light_step) / float2(frame.size);
    constant Camera &camera = frame.camera;
    int axis = face == PLANT_FACE ? 1 : int(face >> 1);
    return {camera.forward.xyz + camera.right.xyz * screen.x + camera.up.xyz * screen.y,
            camera.right.xyz * step.x, camera.up.xyz * -step.y, axis, camera.position[axis]};
}
