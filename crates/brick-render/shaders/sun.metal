// Sunlight, for every pixel. Each side of a voxel is a field that is lit as a whole, so shadows are
// made of the same squares as everything else. What is known about a field is stored in the world, in
// a hash table, and not on the screen. Shadows therefore stay where they are, however the camera
// moves.
//
// Every field aims the same few rays at the sun, spread evenly over its disk and over the field, and
// remembers for each one whether it got there. The field is as bright as the share of itself that
// the sun reaches. One ray from its middle would make thin shadows, like those of grass, either as
// wide as a voxel or invisible. As long as the sun and the world stand still, looking again gives the
// same answer, so nothing flickers. Nothing is random either, or neighbors would differ, which shows
// as dots in the wide and soft edges of shadows when the sun is low.

constant uint SUN_SLOTS = 1 << 22; // A power of two. Same as in `src/lib.rs`.
constant uint SUN_PROBES = 8;
constant uint SUN_RAYS = 32; // For every field: one bit each.
constant uint SUN_FIRST = 4; // If these agree, the field is probably not at an edge.
constant uint SUN_START = 4; // Rays at once for fields that nothing is known about.
// Frames between two rays of a field while the sun moves. Same as in `src/lib.rs`.
constant uint SUN_PACE = 4;
constant float SUN_COARSEN = 160.0; // See `trace`.
constant uint SUN_BUSY = 300000;    // Rays that a frame has time for.
// Frames between two notes of when a field was seen. A note in every frame costs more than finding
// the fields, as every visible field writes to the table.
constant uint SUN_SEEN_EVERY = 4;
// Fields seen this many frames ago may still be in view, and are not replaced.
constant uint SUN_IN_VIEW = SUN_SEEN_EVERY + 1;
// What pixels have instead of a slot in the table.
constant uint SUN_DARK = 0xFFFFFFFF;
constant uint SUN_LIT = 0xFFFFFFFE;

struct SunField {
    atomic_uint key;
    atomic_uint lit; // A bit for each ray.
    atomic_uint
        known; // How many rays there are in the lowest 6 bits, then the frame of the last one.
    atomic_uint seen; // The last frame that showed it.
};

// Which pixels need a ray. Starts with how many groups of threads that takes.
struct SunWork {
    uint groups[3];
    atomic_uint count;
    uint load; // How much longer fields wait for their turn than usual.
    uint pixels[1];
};

struct SunSpot {
    float3 position; // Where rays start: the middle of the field, on the surface.
    uint place;      // Where in the table to look.
    uint key;
    int level;
};

// The field that a point on a surface lies in. Only depends on the world.
static SunSpot sun_spot(constant Frame &frame, Surface surface, float3 position) {
    bool is_plant = surface.face == PLANT_FACE;
    float3 n = face_normal(surface.face);
    // Plants are lit in blocks as large as voxels, which have about the size of a pixel far away.
    int level = surface.level;
    if (is_plant && surface.t > frame.lod_distance && frame.rings[1].low.w != 0.0) level = 1;
    constant Ring &ring = frame.rings[level];
    float scale = float(1 << level);
    float3 local = (position - ring.low.xyz) / scale - (is_plant ? float3(0.0) : n * 0.5);
    int3 voxel = int3(floor(local));

    // One field for each side of a voxel, so that shadows have the same grid as colors.
    float3 middle = float3(voxel) + 0.5 + (is_plant ? float3(0.0) : n * 0.5);

    SunSpot spot;
    spot.position = ring.low.xyz + middle * scale;
    spot.level = level;
    int3 cell = (ring.origin.xyz >> level) + voxel;
    uint kind = surface.face | uint(level) << 4;
    uint h =
        mix_bits(uint(cell.x) + mix_bits(uint(cell.y) + mix_bits(uint(cell.z) + mix_bits(kind))));
    spot.place = h & (SUN_SLOTS - SUN_PROBES);
    spot.key = max(mix_bits(h ^ uint(cell.x) * 0x9E3779B9u ^ uint(cell.z) * 0x85EBCA6Bu), 1u);
    return spot;
}

// Finds a field in the table, or makes room for it. Returns `SUN_DARK` if there is none.
static uint find_sun_field(device SunField *fields, SunSpot spot, uint now) {
    for (uint i = 0; i < SUN_PROBES; i++) {
        uint slot = spot.place + i;
        if (atomic_load_explicit(&fields[slot].key, memory_order_relaxed) == spot.key) return slot;
    }
    // Several threads may want the same slot. Who comes too late tries again.
    for (uint attempt = 0; attempt < 4; attempt++) {
        uint best = 0;
        uint best_key = 0;
        uint best_age = 0;
        for (uint i = 0; i < SUN_PROBES; i++) {
            device SunField &field = fields[spot.place + i];
            uint key = atomic_load_explicit(&field.key, memory_order_relaxed);
            if (key == spot.key) return spot.place + i;
            uint age = key == 0 ? 0xFFFFFFFF
                                : now - atomic_load_explicit(&field.seen, memory_order_relaxed);
            if (age > best_age) {
                best = spot.place + i;
                best_key = key;
                best_age = age;
            }
        }
        // All of them are in view.
        if (best_age < SUN_IN_VIEW) return SUN_DARK;
        device SunField &field = fields[best];
        if (atomic_compare_exchange_weak_explicit(&field.key, &best_key, spot.key,
                                                  memory_order_relaxed, memory_order_relaxed)) {
            atomic_store_explicit(&field.lit, 0, memory_order_relaxed);
            atomic_store_explicit(&field.known, 0, memory_order_relaxed);
            atomic_store_explicit(&field.seen, now, memory_order_relaxed);
            return best;
        }
    }
    return SUN_DARK;
}

// The share of sunlight that a pixel gets, as found by `trace_sun`.
static float sun_share(const device SunField *fields, uint slot) {
    if (slot >= SUN_LIT) return slot == SUN_LIT ? 1.0 : 0.0;
    uint count =
        min(atomic_load_explicit(&fields[slot].known, memory_order_relaxed) & 63, SUN_RAYS);
    if (count == 0) return 0.0;
    uint lit = atomic_load_explicit(&fields[slot].lit, memory_order_relaxed);
    return float(popcount(lit & (0xFFFFFFFFu >> (32 - count)))) / float(count);
}

// Finds the field of every pixel, and collects those that need a ray.
kernel void find_sun(device SunField *fields [[buffer(0)]], device SunWork &work [[buffer(1)]],
                     constant Frame &frame [[buffer(2)]],
                     texture2d<uint, access::read> surfaces [[texture(0)]],
                     texture2d<uint, access::write> sun [[texture(1)]],
                     uint2 at [[thread_position_in_grid]]) {
    Surface surface = unpack_surface(surfaces.read(at).xy);
    bool is_plant = surface.face == PLANT_FACE;
    float3 n = face_normal(surface.face);
    if (surface.material == 0 || !frame.shadows || !any(frame.light.sunlight.rgb > 0.0) ||
        (!is_plant && dot(n, frame.light.sun.xyz) <= 0.0)) {
        sun.write(uint4(frame.shadows ? SUN_DARK : SUN_LIT), at);
        return;
    }
    float3 d = view_ray(frame.camera, pixel_uv(at, frame));
    SunSpot spot = sun_spot(frame, surface, frame.camera.position.xyz + d * surface.t);
    uint slot = find_sun_field(fields, spot, frame.index);
    sun.write(uint4(slot), at);
    if (slot != SUN_DARK) {
        device SunField &field = fields[slot];
        uint seen = atomic_load_explicit(&field.seen, memory_order_relaxed);
        if (frame.index - seen >= SUN_SEEN_EVERY) {
            atomic_store_explicit(&field.seen, frame.index, memory_order_relaxed);
        }
        uint known = atomic_load_explicit(&field.known, memory_order_relaxed);
        // What was last looked at under another sun is worth nothing.
        uint count = known >> 6 < frame.sun_since ? 0 : known & 63;
        uint lit = atomic_load_explicit(&field.lit, memory_order_relaxed);
        uint all = count == 0 ? 0 : 0xFFFFFFFFu >> (32 - min(count, SUN_RAYS));
        bool agrees = (lit & all) == 0 || (lit & all) == all;
        // Fields take turns. Those that are complete look again now and then, as the world around
        // them may have changed.
        uint pause = count < SUN_FIRST    ? 1
                     : frame.sun_rays > 0 ? SUN_PACE
                     : count >= SUN_RAYS  ? 64
                     : agrees             ? 8
                                          : 2;
        // While the sun moves, all fields must see the same one.
        if (count > 0 && frame.sun_rays == 0) pause *= work.load;
        if ((spot.key + frame.index) % pause != 0) return;
        // Only one of the pixels that see a field does the work.
        uint mark = frame.index << 6;
        do {
            if ((known & ~63u) == mark) return;
        } while (!atomic_compare_exchange_weak_explicit(
            &field.known, &known, mark | count, memory_order_relaxed, memory_order_relaxed));
    }
    uint i = atomic_fetch_add_explicit(&work.count, 1, memory_order_relaxed);
    work.pixels[i] = at.x | at.y << 16;
}

// 0 empties the list, and 1 finishes it.
kernel void prepare_sun(device SunWork &work [[buffer(0)]], constant uint &step [[buffer(1)]],
                        uint i [[thread_position_in_grid]]) {
    if (i != 0) return;
    uint count = atomic_load_explicit(&work.count, memory_order_relaxed);
    if (step == 0) {
        // What just came into view cannot wait, so everything else does after a busy frame.
        work.load = clamp((count + SUN_BUSY / 2) / SUN_BUSY, 1u, 4u);
        atomic_store_explicit(&work.count, 0, memory_order_relaxed);
        return;
    }
    work.groups[0] = (count + 63) / 64;
    work.groups[1] = 1;
    work.groups[2] = 1;
}

kernel void trace_sun(const device uint *cells [[buffer(0)]],
                      const device Brick *bricks [[buffer(1)]],
                      const device uint *plants [[buffer(2)]],
                      device SunField *fields [[buffer(3)]], device SunWork &work [[buffer(4)]],
                      constant Frame &frame [[buffer(5)]],
                      texture2d<uint, access::read> surfaces [[texture(0)]],
                      texture2d<uint, access::read_write> sun [[texture(1)]],
                      uint i [[thread_position_in_grid]]) {
    if (i >= atomic_load_explicit(&work.count, memory_order_relaxed)) return;
    uint2 at = uint2(work.pixels[i] & 0xFFFF, work.pixels[i] >> 16);
    uint slot = sun.read(at).x;
    Surface surface = unpack_surface(surfaces.read(at).xy);
    float3 view = view_ray(frame.camera, pixel_uv(at, frame));
    SunSpot spot = sun_spot(frame, surface, frame.camera.position.xyz + view * surface.t);
    World world = world_of(cells, bricks, plants, frame);
    // Plants sway by about the width of a field. Their shadows stand still, or their edges would
    // never come to rest.
    world.wind.z = 0.0;

    uint count = 0;
    uint lit = 0;
    if (slot != SUN_DARK) {
        count = atomic_load_explicit(&fields[slot].known, memory_order_relaxed) & 63;
        lit = atomic_load_explicit(&fields[slot].lit, memory_order_relaxed);
    }
    // While the sun moves, only the newest rays count, or shadows smear.
    uint most = frame.sun_rays > 0 ? frame.sun_rays : SUN_RAYS;
    count = min(count, most);

    bool is_plant = surface.face == PLANT_FACE;
    float3 n = face_normal(surface.face);
    float3 toward = frame.light.sun.xyz;
    float3 u = normalize(cross(toward, float3(0, 0, 1)));
    float3 v = cross(toward, u);
    // Plants cast shadows on the ground, but not on each other, which would only look noisy.
    float3 from = is_plant ? spot.position : leave(spot.position, n, spot.level);
    // Without a field to remember them, only one ray counts.
    uint rays = count == 0 && slot != SUN_DARK ? min(SUN_START, most) : 1;
    for (uint k = 0; k < rays; k++) {
        // Complete fields check one of their rays again.
        uint turn = frame.sun_rays > 0 ? frame.index / SUN_PACE : (spot.key + frame.index) / 64;
        uint index = count < most ? count : turn % most;
        // Even in all four dimensions: two on the disk of the sun, and two on the field.
        float4 place =
            fract(0.5 + float(index) * float4(0.8566749, 0.7338919, 0.6287067, 0.5385973));
        float angle = place.x * 2.0 * M_PI_F;
        float radius = sqrt(place.y) * frame.light.sun.w;
        float3 d = normalize(toward + (u * cos(angle) + v * sin(angle)) * radius);
        bool arrives = is_plant || dot(n, d) > 0.0;
        if (arrives) {
            float3 start = from;
            if (!is_plant) {
                int axis = surface.face >> 1;
                float2 aside = (place.zw - 0.5) * float(1 << spot.level);
                start[(axis + 1) % 3] += aside.x;
                start[(axis + 2) % 3] += aside.y;
            }
            Hit hit = trace(world, start, d, 0.0, INFINITY, spot.level, SUN_COARSEN, !is_plant);
            arrives = hit.material == 0;
        }
        lit = arrives ? lit | 1u << index : lit & ~(1u << index);
        count = min(count + 1, most);
    }
    if (slot == SUN_DARK) {
        // There was no room for this field. The answer only holds for this pixel and frame.
        sun.write(uint4(lit & 1 ? SUN_LIT : SUN_DARK), at);
        return;
    }
    atomic_store_explicit(&fields[slot].lit, lit, memory_order_relaxed);
    atomic_store_explicit(&fields[slot].known, frame.index << 6 | count, memory_order_relaxed);
}
