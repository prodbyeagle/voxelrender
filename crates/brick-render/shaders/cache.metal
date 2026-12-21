// The light cache: indirect light stored in the world instead of on the screen.
//
// Space is divided into patches of 4³ voxels, one for each of the six directions a surface can
// face, and each keeps a running average of the light that arrives there. Patches live in a hash
// table. Every frame, a small and fixed number of paths refines the patches that are in view. Light
// is therefore still there when the camera turns back to it, and its cost does not depend on the
// resolution. Two more sets of patches, each four times as wide as the last, gather samples much
// faster and fill in while the small ones are new.

constant uint CACHE_SLOTS = 1 << 20; // A power of two.
constant uint CACHE_PROBES = 4;
constant int CACHE_TIERS = 3;
constant float CACHE_HISTORY = 160.0; // Samples to average over while the light does not change.
constant float CACHE_TRUSTED = 24.0;  // Samples after which a patch stands on its own.
constant uint CACHE_LIFETIME = 900;   // Frames an unused patch is kept.
constant float FIXED_POINT = 1024.0;

// Surfaces closer than this, in voxels, are left out of the stored light. Pixels trace them, which
// gives corners their fine shading.
constant float NEAR_FIELD = 5.0;

// Where that fine shading is not traced: how bright close surfaces are compared to open space.
constant float NEAR_SHADE = 0.35;

constant int BOUNCES = 3;
constant float MAX_SAMPLE = 16.0; // Caps rare, very bright samples that would show as spots.
constant float COARSEN = 96.0;    // See `trace`.

struct Patch {
    float4 light; // From beyond the near field. w counts samples.
    float4 extra; // x: share of directions open past the near field, y: share of sun that arrives,
                  // z: frame of the last sample.
};

// What this frame adds to a patch. Sums are in fixed point.
struct PatchSum {
    atomic_uint red, green, blue, open, sun, count;
};

struct Cache {
    device atomic_uint *keys;
    device PatchSum *sums;
    device Patch *patches;
};

static uint mix_bits(uint h) {
    h = (h ^ h >> 16) * 0x7FEB352Du;
    h = (h ^ h >> 15) * 0x846CA68Bu;
    return h ^ h >> 16;
}

// Returns the slot, or -1. Slots come in groups, and a patch may use any slot of its group.
static int find_patch(Cache cache, int3 cell, uint kind, bool insert) {
    uint h = mix_bits(uint(cell.x) + mix_bits(uint(cell.y) + mix_bits(uint(cell.z) + kind)));
    uint key = max(mix_bits(h ^ uint(cell.x) * 0x9E3779B9u ^ uint(cell.z) * 0x85EBCA6Bu), 1u);
    uint group = h & (CACHE_SLOTS - CACHE_PROBES);
    for (uint i = 0; i < CACHE_PROBES; i++) {
        if (atomic_load_explicit(&cache.keys[group + i], memory_order_relaxed) == key) {
            return int(group + i);
        }
    }
    for (uint i = 0; insert && i < CACHE_PROBES; i++) {
        uint expected = 0;
        while (expected == 0) {
            if (atomic_compare_exchange_weak_explicit(&cache.keys[group + i], &expected, key,
                                                      memory_order_relaxed, memory_order_relaxed)) {
                return int(group + i);
            }
        }
        if (expected == key) return int(group + i);
    }
    return -1;
}

static uint patch_kind(uint face, int level, int tier) {
    return (face == PLANT_FACE ? UP_FACE : face) | uint(level) << 3 | uint(tier) << 7;
}

static int find_patch(Cache cache, World world, int level, int3 voxel, uint face, int tier,
                      bool insert) {
    int3 cell = ((world.rings[level].origin.xyz >> level) + voxel) >> (2 + 2 * tier);
    return find_patch(cache, cell, patch_kind(face, level, tier), insert);
}

static float3 outgoing(Material material, float3 albedo, float3 normal, constant Light &light,
                       float sunlit, float3 arriving) {
    float3 direct = light.sunlight.rgb * (max(dot(normal, light.sun.xyz), 0.0) * sunlit);
    return albedo * (material.emission * light.glow.w + direct + arriving);
}

// The light a surface sends out according to the cache. False if the cache knows too little.
static bool cached_radiance(Cache cache, World world, const device Material *materials, Hit hit,
                            constant Light &light, float needed, thread float3 &radiance) {
    float3 albedo = voxel_albedo(materials, hit.material, world, hit.level, hit.voxel);
    for (int tier = 0; tier < CACHE_TIERS; tier++) {
        int slot = find_patch(cache, world, hit.level, hit.voxel, hit.face, tier, false);
        if (slot < 0) continue;
        Patch patch = cache.patches[slot];
        if (patch.light.w < needed) continue;
        radiance = outgoing(materials[hit.material], albedo, face_normal(hit.face), light,
                            patch.extra.y, patch.light.rgb * mix(NEAR_SHADE, 1.0, patch.extra.x));
        return true;
    }
    radiance = albedo * materials[hit.material].emission * light.glow.w;
    return false;
}

// Picks one of the patches around a point at random, closer ones more often. On average that
// blends them, so that their edges do not show, at the cost of reading one. The result's w is the
// share of sunlight, for surfaces that get no shadow ray of their own. `open` is the share of
// directions with nothing in the near field.
static float4 cached_light(Cache cache, World world, int level, float3 position, uint face,
                           thread float &open, thread uint &seed) {
    float3 local = voxel_position(world, level, position, face_normal(face));
    int axis = face == PLANT_FACE ? 1 : face >> 1;
    float2 offset = float2(random(seed), random(seed)) - 0.5;
    float3 along = axis == 0 ? float3(0.0, offset) : float3(offset.x, 0.0, offset.y);
    if (axis == 2) along = float3(offset, 0.0);
    float4 best = 0.0;
    open = 1.0;
    float known = 0.0;
    float chance = random(seed);
    for (int tier = 0; tier < CACHE_TIERS; tier++) {
        int3 voxel = int3(floor(local + along * float(4 << (2 * tier))));
        int slot = find_patch(cache, world, level, voxel, face, tier, false);
        // Nothing there, as past the edge of a ledge. The patch of the point itself must do.
        if (slot < 0) slot = find_patch(cache, world, level, int3(floor(local)), face, tier, false);
        if (slot < 0) continue;
        Patch patch = cache.patches[slot];
        // The wide patches fill in until the small one has enough samples.
        if (tier > 0 && patch.light.w <= known) continue;
        best = float4(patch.light.rgb, patch.extra.y);
        known = patch.light.w;
        open = patch.extra.x;
        if (chance * CACHE_TRUSTED < known) break;
    }
    return best;
}

// Whether a place is known to never see the sun. Saves the shadow ray, above all in caves.
static bool always_shaded(Cache cache, World world, int level, float3 position, uint face) {
    int3 voxel = int3(floor(voxel_position(world, level, position, face_normal(face))));
    int slot = find_patch(cache, world, level, voxel, face, 1, false);
    if (slot < 0) return false;
    Patch patch = cache.patches[slot];
    return patch.light.w >= CACHE_HISTORY && patch.extra.y < 1e-4;
}

static float3 perpendicular(float3 n) { return abs(n.y) > 0.5 ? float3(1, 0, 0) : float3(0, 1, 0); }

static float3 cosine_direction(float3 n, thread uint &seed) {
    float angle = random(seed) * 2.0 * M_PI_F;
    float r2 = random(seed);
    float3 u = perpendicular(n);
    float3 v = cross(n, u);
    float r = sqrt(r2);
    return u * (cos(angle) * r) + v * (sin(angle) * r) + n * sqrt(1.0 - r2);
}

// Whether the sun reaches a point, with the ray aimed at a random spot on the sun's disk. `sways` is
// set if a plant is close to the ray, so that the wind may change the answer.
static bool sees_sun(World world, float3 from, float3 n, int level, constant Light &light,
                     float coarsen, thread uint &seed, thread bool &sways,
                     bool sees_plants = false) {
    float3 sun = light.sun.xyz;
    float angle = random(seed) * 2.0 * M_PI_F;
    float radius = sqrt(random(seed)) * light.sun.w;
    float3 u = normalize(cross(sun, float3(0, 0, 1)));
    float3 v = cross(sun, u);
    float3 d = normalize(sun + (u * cos(angle) + v * sin(angle)) * radius);
    // Rays switch to coarser voxels at random points, or there would be a line where they do.
    coarsen *= 0.6 + 0.8 * random(seed);
    if (dot(n, d) <= 0.0) return false;
    Hit hit = trace(world, from, d, 0.0, INFINITY, level, coarsen, sees_plants);
    sways = sways || hit.shade != 0;
    return hit.material == 0;
}

// Leaving the surface by a hair keeps a ray from hitting the voxel it starts on.
static float3 leave(float3 position, float3 n, int level) {
    return position + n * (2e-3 * float(1 << level));
}

static void add_sample(Cache cache, int slot, float3 light, bool open, bool sunlit) {
    if (slot < 0) return;
    device PatchSum &sum = cache.sums[slot];
    uint3 fixed_light = uint3(light * FIXED_POINT);
    atomic_fetch_add_explicit(&sum.red, fixed_light.r, memory_order_relaxed);
    atomic_fetch_add_explicit(&sum.green, fixed_light.g, memory_order_relaxed);
    atomic_fetch_add_explicit(&sum.blue, fixed_light.b, memory_order_relaxed);
    atomic_fetch_add_explicit(&sum.open, uint(open), memory_order_relaxed);
    atomic_fetch_add_explicit(&sum.sun, uint(sunlit), memory_order_relaxed);
    atomic_fetch_add_explicit(&sum.count, 1, memory_order_relaxed);
}

// Follows one path from a random pixel of each screen tile, and adds what it finds to the patches
// along the way. Paths end early where they meet a patch that is already well known.
kernel void update_cache(const device uint *cells [[buffer(0)]],
                         const device Brick *bricks [[buffer(1)]],
                         const device Material *materials [[buffer(2)]],
                         device atomic_uint *keys [[buffer(3)]],
                         device PatchSum *sums [[buffer(4)]], device Patch *patches [[buffer(5)]],
                         constant Frame &frame [[buffer(6)]],
                         texture2d<uint, access::read> surfaces [[texture(0)]],
                         uint2 at [[thread_position_in_grid]], uint2 grid [[threads_per_grid]]) {
    World world = world_of(cells, bricks, nullptr, frame);
    Cache cache = {keys, sums, patches};
    uint seed = at.x + at.y * 8192u + frame.index * 0x9E3779B9u;
    pcg(seed);
    float2 spot = (float2(at) + float2(random(seed), random(seed))) / float2(grid);
    uint2 pixel = min(uint2(spot * float2(frame.size)), frame.size - 1);
    Surface surface = unpack_surface(surfaces.read(pixel).xy);
    if (surface.material == 0) return;

    float3 n = face_normal(surface.face);
    int level = surface.level;
    uint face = surface.face;
    float3 position = surface_position(frame.camera, pixel_uv(pixel, frame), surface.t);
    int3 voxel = int3(floor(voxel_position(world, level, position, n)));
    position = leave(position, n, level);

    int slots[BOUNCES][CACHE_TIERS];
    bool open[BOUNCES];
    bool sunlit[BOUNCES];
    float3 reflected[BOUNCES]; // Color of the surface at the end of each step of the path.
    float3 emitted[BOUNCES];
    float3 incoming = 0.0;
    int count = 0;
    while (count < BOUNCES) {
        int i = count++;
        for (int tier = 0; tier < CACHE_TIERS; tier++) {
            slots[i][tier] = find_patch(cache, world, level, voxel, face, tier, true);
        }
        bool sways;
        sunlit[i] = sees_sun(world, position, n, level, frame.light, COARSEN, seed, sways);
        if (i > 0 && sunlit[i]) {
            emitted[i - 1] +=
                reflected[i - 1] * frame.light.sunlight.rgb * max(dot(n, frame.light.sun.xyz), 0.0);
        }

        float3 d = cosine_direction(n, seed);
        Hit hit = trace(world, position, d, 0.0, INFINITY, level, COARSEN);
        open[i] = hit.t > NEAR_FIELD * float(1 << level);
        reflected[i] = 0.0;
        emitted[i] = 0.0;
        if (hit.material == 0) {
            incoming = sky(d, frame.light);
            break;
        }
        if (cached_radiance(cache, world, materials, hit, frame.light, CACHE_TRUSTED, incoming)) {
            break;
        }
        reflected[i] = voxel_albedo(materials, hit.material, world, hit.level, hit.voxel);
        emitted[i] = incoming;
        incoming = 0.0;
        n = face_normal(hit.face);
        level = hit.level;
        face = hit.face;
        voxel = hit.voxel;
        position = leave(position + d * hit.t, n, level);
    }
    // Walk the path backwards, adding up the light that reaches each stop.
    for (int i = count - 1; i >= 0; i--) {
        float3 light = emitted[i] + incoming * (i == count - 1 ? float3(1.0) : reflected[i]);
        light *= min(1.0, MAX_SAMPLE / max(luminance(light), 1e-6));
        for (int tier = 0; tier < CACHE_TIERS; tier++) {
            add_sample(cache, slots[i][tier], open[i] ? light : float3(0.0), open[i], sunlit[i]);
        }
        incoming = light;
    }
}

// Folds new samples into the averages, for every other patch, and drops patches nobody needed for a while.
kernel void resolve_cache(device atomic_uint *keys [[buffer(0)]],
                          device PatchSum *sums [[buffer(1)]], device Patch *patches [[buffer(2)]],
                          constant float2 &constants [[buffer(3)]], // Frame and history.
                          uint i [[thread_position_in_grid]]) {
    i = i * 2 + (as_type<uint>(constants.x) & 1);
    if (atomic_load_explicit(&keys[i], memory_order_relaxed) == 0) return;
    uint frame = as_type<uint>(constants.x);
    device PatchSum &sum = sums[i];
    float count = float(atomic_load_explicit(&sum.count, memory_order_relaxed));
    Patch patch = patches[i];
    if (count == 0.0) {
        if (frame - as_type<uint>(patch.extra.z) > CACHE_LIFETIME) {
            patches[i] = {float4(0.0), float4(0.0)};
            atomic_store_explicit(&keys[i], 0, memory_order_relaxed);
        }
        return;
    }
    float3 light = float3(atomic_load_explicit(&sum.red, memory_order_relaxed),
                          atomic_load_explicit(&sum.green, memory_order_relaxed),
                          atomic_load_explicit(&sum.blue, memory_order_relaxed)) /
                   FIXED_POINT;
    float open = float(atomic_load_explicit(&sum.open, memory_order_relaxed));
    float sun = float(atomic_load_explicit(&sum.sun, memory_order_relaxed));

    float old = min(patch.light.w, constants.y);
    float total = old + count;
    float old_open = patch.extra.x * old;
    // Light is averaged over open directions only.
    patch.light.rgb = (patch.light.rgb * old_open + light) / max(old_open + open, 1e-3);
    patch.light.w = total;
    patch.extra.x = (old_open + open) / total;
    patch.extra.y = (patch.extra.y * old + sun) / total;
    patch.extra.z = as_type<float>(frame);
    patches[i] = patch;

    atomic_store_explicit(&sum.red, 0, memory_order_relaxed);
    atomic_store_explicit(&sum.green, 0, memory_order_relaxed);
    atomic_store_explicit(&sum.blue, 0, memory_order_relaxed);
    atomic_store_explicit(&sum.open, 0, memory_order_relaxed);
    atomic_store_explicit(&sum.sun, 0, memory_order_relaxed);
    atomic_store_explicit(&sum.count, 0, memory_order_relaxed);
}
