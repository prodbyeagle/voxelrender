// Sunlight, for every pixel. Surfaces are divided into small fields that are lit as a whole. The
// world stands still, so what is known about a field stays true: only fields that just came into
// view need rays, and those in soft edges or below plants that the wind moves. Nothing is blurred.

constant float SUN_MOST = 60.0;    // Rays per field that count at most. Must be less than `SWAYS`.
constant float SUN_SAMPLES = 32.0; // After so many, there is no hurry.
constant float SUN_FIRST = 4.0;    // Those that have to agree on full light or shadow.
constant float SUN_SWAYING = 3.0;  // The same where the wind moves the shadow,
constant float SUN_CHANGING = 3.0; // and while the sun itself moves.
constant float SUN_FIELD = 2.0;    // Width of the fields, in tiny voxels of plants.
constant uint SUN_BUSY = 300000;   // Rays that a frame has time for.
constant float SWAYS = 64.0;       // Added to the count where the wind moves the shadow.

struct SunField {
    float3 position; // Where rays start: the middle of the field, on the surface.
    int3 cell;       // Tells fields apart.
    bool is_small;   // Smaller than a pixel. Then every pixel counts for itself.
};

static SunField sun_field(constant Frame &frame, Surface surface, float3 position) {
    float width = SUN_FIELD / float(frame.base.w);
    float pixel = surface.t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
    bool is_plant = surface.face == PLANT_FACE;
    if (is_plant) width *= 2.0;
    SunField field;
    field.is_small = pixel > width * 0.7;
    float3 at = position / width;
    float3 snapped = (floor(at) + 0.5) * width;
    field.cell = int3(floor(at));
    if (is_plant) {
        field.position = field.is_small ? position : snapped;
        return field;
    }
    int axis = surface.face >> 1;
    field.position = field.is_small ? position : snapped;
    field.position[axis] = position[axis];
    field.cell[axis] = int(round(position[axis] * 4.0));
    return field;
}

// What the last frame knew about the same field: the share of sunlight, and how many rays found it.
static float2 known_sun(constant Frame &frame, texture2d<uint, access::read> old_surfaces,
                        texture2d<float, access::read> old_sun, Surface surface, float3 position,
                        SunField field) {
    if (frame.history == 0) return 0.0;
    float2 uv = project(frame.previous, position);
    if (any(uv <= 0.0) || any(uv >= 1.0)) return 0.0;
    // Where a pixel counts for itself, it must keep its place, however images are shifted. What it
    // knows would otherwise wander to its neighbors.
    float2 shift = field.is_small ? frame.jitter.xy : frame.jitter.zw;
    float2 pixel = uv * float2(frame.size) - 0.5 - shift;
    int2 closest = int2(round(pixel));
    int2 aside = select(int2(-1), int2(1), pixel > float2(closest));
    int2 last = int2(frame.size) - 1;
    bool is_plant = surface.face == PLANT_FACE;
    for (int i = 0; i < 4; i++) {
        int2 tap = closest + int2(i & 1, i >> 1) * aside;
        if (any(tap < 0) || any(tap > last)) continue;
        Surface other = unpack_surface(old_surfaces.read(uint2(tap)).xy);
        if (other.material == 0) continue;
        float2 spot = (float2(tap) + 0.5 + frame.jitter.zw) / float2(frame.size);
        float3 place = surface_position(frame.previous, spot, other.t);
        if (field.is_small) {
            // Which side of a voxel it sees changes all the time.
            // Along flat ground, neighbors may be far apart.
            int axis = surface.face >> 1;
            bool same_plane = !is_plant && other.face == surface.face &&
                              abs(place[axis] - position[axis]) < plane_tolerance(surface.t);
            float reach = float(1 << surface.level) + surface.t * 0.003;
            if (!same_plane && distance(place, position) > reach) continue;
        } else if (other.face != surface.face || other.level != surface.level) {
            continue;
        } else if (is_plant) {
            if (distance(place, position) > 0.7) continue;
        } else if (any(sun_field(frame, other, place).cell != field.cell)) {
            continue;
        }
        float2 known = old_sun.read(uint2(tap)).xy;
        if (known.y > 0.0) return known;
    }
    return 0.0;
}

// Aims at one of many spots that are spread evenly over the sun.
static bool field_sees_sun(World world, constant Frame &frame, Surface surface, SunField field,
                           uint2 at, uint index, thread bool &sways) {
    uint seed = field.is_small ? hash(int3(int2(at), 0)) : hash(field.cell);
    float2 start = float2(random(seed), random(seed));
    float2 spot = fract(start + float(index) * float2(0.7548777, 0.5698403));
    float3 sun = frame.light.sun.xyz;
    float angle = spot.x * 2.0 * M_PI_F;
    float radius = sqrt(spot.y) * frame.light.sun.w;
    float3 u = normalize(cross(sun, float3(0, 0, 1)));
    float3 v = cross(sun, u);
    float3 d = normalize(sun + (u * cos(angle) + v * sin(angle)) * radius);
    float3 n = face_normal(surface.face);
    bool is_plant = surface.face == PLANT_FACE;
    if (!is_plant && dot(n, d) <= 0.0) return false;
    float coarsen = COARSEN * (0.6 + 0.8 * random(seed));
    // Plants cast shadows on the ground, but not on each other, which would only look noisy.
    float3 from = is_plant ? field.position : leave(field.position, n, surface.level);
    Hit hit = trace(world, from, d, 0.0, INFINITY, surface.level, coarsen, !is_plant);
    sways = hit.shade != 0;
    return hit.material == 0;
}

// Which pixels need a ray. Starts with how many groups of threads that takes.
struct SunWork {
    uint groups[3];
    atomic_uint count;
    uint load; // How much longer fields wait for their turn than usual.
    uint pixels[1];
};

// Where pixels of the same field meet, so that only one of them needs a ray. Places are found by a
// hash, and whoever comes first in a frame takes one.
struct SunMeeting {
    atomic_uint field; // 8 bits of the frame, and 24 that tell fields apart.
    packed_half2 found;
};

constant uint SUN_MEETINGS = 1 << 18;

struct SunPlace {
    uint at;
    uint field;
};

static SunPlace sun_place(SunField field, uint face, uint frame) {
    uint h = mix_bits(hash(field.cell) + face);
    return {h & (SUN_MEETINGS - 1), (frame & 0xFF) << 24 | (mix_bits(h ^ 0x5bd1e995u) & 0xFFFFFF)};
}

// Looks up what is known about every pixel, and collects those that need a ray.
kernel void recall_sun(device SunWork &work [[buffer(0)]], device SunWork &others [[buffer(1)]],
                       device SunMeeting *meetings [[buffer(2)]],
                       constant Frame &frame [[buffer(3)]],
                       texture2d<uint, access::read> surfaces [[texture(0)]],
                       texture2d<uint, access::read> old_surfaces [[texture(1)]],
                       texture2d<float, access::read> old_sun [[texture(2)]],
                       texture2d<float, access::write> sun [[texture(3)]],
                       uint2 at [[thread_position_in_grid]]) {
    Surface surface = unpack_surface(surfaces.read(at).xy);
    bool is_plant = surface.face == PLANT_FACE;
    float3 n = face_normal(surface.face);
    if (surface.material == 0 || !frame.shadows || !any(frame.light.sunlight.rgb > 0.0) ||
        (!is_plant && dot(n, frame.light.sun.xyz) <= 0.0)) {
        sun.write(float4(frame.shadows ? 0.0 : 1.0, 0.0, 0.0, 0.0), at);
        return;
    }
    float3 position = surface_position(frame.camera, pixel_uv(at, frame), surface.t);
    SunField field = sun_field(frame, surface, position);
    float2 old = known_sun(frame, old_surfaces, old_sun, surface, position, field);
    sun.write(float4(old, 0.0, 0.0), at);
    bool sways = old.y >= SWAYS;
    float count = sways ? old.y - SWAYS : old.y;
    // Pixels that count for themselves see a little of everything around them.
    bool agrees = (old.x == 0.0 || old.x == 1.0) && (!field.is_small || count >= 16.0);
    bool is_changing = frame.sun_moves;
    // Fields take turns where an answer is only getting older, or more exact.
    uint turn = (field.is_small ? at.x * 7u + at.y * 13u : hash(field.cell)) + frame.index;
    uint pause = count == 0.0                  ? 1
                 : is_changing                 ? 8
                 : sways && frame.wind.z > 0.0 ? 5
                 : count < SUN_FIRST           ? 2
                 : agrees                      ? 128
                 : count < SUN_SAMPLES         ? 3
                                               : 128;
    if (count > 0.0) pause *= work.load;
    if (turn % pause != 0) return;
    uint pixel = at.x | at.y << 16;
    if (!field.is_small) {
        SunPlace place = sun_place(field, surface.face, frame.index);
        device atomic_uint &met = meetings[place.at].field;
        uint there = atomic_load_explicit(&met, memory_order_relaxed);
        if (there >> 24 != (frame.index & 0xFF)) {
            // Nobody yet, unless someone is faster.
            if (atomic_compare_exchange_weak_explicit(&met, &there, place.field,
                                                      memory_order_relaxed, memory_order_relaxed)) {
                there = 0;
            }
        }
        if (there == place.field) {
            uint slot = atomic_fetch_add_explicit(&others.count, 1, memory_order_relaxed);
            others.pixels[slot] = pixel;
            return;
        }
    }
    uint slot = atomic_fetch_add_explicit(&work.count, 1, memory_order_relaxed);
    work.pixels[slot] = pixel;
}

// Hands results to all other pixels of the same fields.
kernel void share_sun(device SunWork &others [[buffer(0)]],
                      const device SunMeeting *meetings [[buffer(1)]],
                      constant Frame &frame [[buffer(2)]],
                      texture2d<uint, access::read> surfaces [[texture(0)]],
                      texture2d<float, access::write> sun [[texture(1)]],
                      uint i [[thread_position_in_grid]]) {
    if (i >= atomic_load_explicit(&others.count, memory_order_relaxed)) return;
    uint2 at = uint2(others.pixels[i] & 0xFFFF, others.pixels[i] >> 16);
    Surface surface = unpack_surface(surfaces.read(at).xy);
    float3 position = surface_position(frame.camera, pixel_uv(at, frame), surface.t);
    SunField field = sun_field(frame, surface, position);
    SunPlace place = sun_place(field, surface.face, frame.index);
    sun.write(float4(float2(half2(meetings[place.at].found)), 0.0, 0.0), at);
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
                      device atomic_uint *keys [[buffer(3)]], device Patch *patches [[buffer(4)]],
                      device SunWork &work [[buffer(5)]], device SunMeeting *meetings [[buffer(6)]],
                      constant Frame &frame [[buffer(7)]],
                      texture2d<uint, access::read> surfaces [[texture(0)]],
                      texture2d<float, access::read_write> sun [[texture(1)]],
                      uint i [[thread_position_in_grid]]) {
    if (i >= atomic_load_explicit(&work.count, memory_order_relaxed)) return;
    uint2 at = uint2(work.pixels[i] & 0xFFFF, work.pixels[i] >> 16);
    float2 old = sun.read(at).xy;
    Surface surface = unpack_surface(surfaces.read(at).xy);
    float3 position = surface_position(frame.camera, pixel_uv(at, frame), surface.t);
    SunField field = sun_field(frame, surface, position);
    float count = old.y >= SWAYS ? old.y - SWAYS : old.y;
    World world = world_of(cells, bricks, plants, frame);
    Cache cache = {keys, nullptr, patches};
    bool sways = false;
    bool lit = false;
    bool is_changing = frame.sun_moves;
    bool uses_cache = frame.mode == MODE_PATH || frame.mode == MODE_RAY;
    if (!(uses_cache && always_shaded(cache, world, surface.level, position, surface.face))) {
        // Counts on from where the field is, or over all frames where old rays are forgotten.
        uint index = count < SUN_MOST && !is_changing && old.y < SWAYS ? uint(count) : frame.index;
        lit = field_sees_sun(world, frame, surface, field, at, index, sways);
    }
    float most = is_changing ? SUN_CHANGING : sways && frame.wind.z > 0.0 ? SUN_SWAYING : SUN_MOST;
    count = min(count, most - 1.0) + 1.0;
    float share = mix(old.x, float(lit), 1.0 / count);
    // Nothing between stays there forever by rounding.
    if (share < 0.004) share = 0.0;
    if (share > 0.996) share = 1.0;
    float2 found = float2(share, count + (sways ? SWAYS : 0.0));
    sun.write(float4(found, 0.0, 0.0), at);
    if (field.is_small) return;
    SunPlace place = sun_place(field, surface.face, frame.index);
    if (atomic_load_explicit(&meetings[place.at].field, memory_order_relaxed) == place.field) {
        meetings[place.at].found = packed_half2(half2(found));
    }
}
