// Particles: where they are, and which pixels they cover. See `docs/particles.md`.
//
// There are no triangles. Every particle writes a number into each of its pixels, and the largest one
// wins, which is the closest. For cubes of a few pixels that is several times faster than drawing.
// `show_particles` then gives them their light.
//
// `Numbers` is made from the table in `src/layer.rs`.

constant uint AIR_BOXES = 5; // As in `src/air.rs`, like all that starts with AIR.
constant float AIR_SIDE = 19.2;
constant float AIR_SPEEDS = 16.0;
constant float AIR_GUST = 0.5;  // How far gusts push, in meters.
constant float SWAY_PACE = 1.6; // The fastest, in radians per second.

constant float DOT_DOUBLINGS = 10.0; // From a quarter of a meter to 256.
constant float DOT_DEPTHS = 131070.0;
constant uint DOT_MIXED = 3; // Too small to tell sides apart.
constant float LARGE_DOT =
    48.0; // From so many pixels on, every pixel finds out which side it sees.
constant uint LARGE_ROOM = 1 << 14; // As in `brick-render/src/particles.rs`.
constant uint ROW_ROOM = 1 << 18;

struct Layer {
    Numbers numbers;
    float size[8]; // Over the life.
    uint first_color;
    uint colors;  // 0 if the source decides.
    uint fades;   // Whether colors come one after the other.
    uint changes; // Whether those in the air live again and again.
    uint spare[3];
    uint then;
};

struct Air {
    float4 eye; // w: the time.
    float4 moved;
    float4 spread;
    Numbers numbers;
};

// What every step that finds pixels needs.
struct DotStep {
    Frame frame;
    uint2 screen;  // The size of the image that particles go into.
    float seconds; // Since the last frame.
    uint spare;
};

struct AirStep {
    DotStep view;
    uint count; // Particles in each box.
    uint layer;
    uint2 spare;
    Air air;
};

// A particle that covers many pixels.
struct LargeDot {
    packed_float3 middle; // Relative to the camera, in voxels.
    float wide;           // Half of its size.
    float tall;
    uint look;  // Its color and shade, where they are in the pixels.
    uint first; // The first pixel, 16 bits for each axis.
    uint across;
};

struct LargeDots {
    uint groups[3];
    atomic_uint rows;
    atomic_uint count;
    uint spare[3];
    LargeDot dots[1];
};

// What a pixel holds: 17 bits for how close the particle is, 10 for its color, 3 for its shade, and 2
// for its side. 0 is none.
static uint pack_dot(float meters, uint look, uint side) {
    float near = (DOT_DOUBLINGS - 2.0 - log2(meters)) / DOT_DOUBLINGS;
    return (uint(saturate(near) * DOT_DEPTHS) + 1) << 15 | look | side;
}

// How far away a particle is along the view, in meters.
static float dot_distance(uint packed) {
    float near = float((packed >> 15) - 1) / DOT_DEPTHS;
    return exp2(DOT_DOUBLINGS - 2.0 - near * DOT_DOUBLINGS);
}

static uint dot_look(uint color, uint shade) { return color << 5 | shade << 2; }

// Where a particle of the air is, relative to the camera, in meters. Only depends on the world and the
// time: who walks, walks through them.
static float3 air_place(constant Air &air, uint i, uint box, thread uint &seed) {
    seed = mix_bits(i * AIR_BOXES + box + 1);
    float side = AIR_SIDE * float(1u << box);
    float3 start = float3(random(seed), random(seed), random(seed));
    float speed = floor(random(seed) * AIR_SPEEDS) / AIR_SPEEDS;
    float3 place = air.moved.xyz + air.spread.xyz * speed - air.eye.xyz;
    return (fract(start + place / side + 0.5) - 0.5) * side;
}

// How many pixels to cover where a size falls between two whole numbers. Small particles are left out
// as often as they fall short of a pixel, or far away the air would get denser.
static int whole_pixels(float size, float chance) { return int(size + chance); }

static void add_large(device LargeDots &large, device uint *rows, constant DotStep &step,
                      float3 middle, float2 half_size, float2 spot, float2 reach, uint look) {
    float2 last = float2(step.screen) - 1.0;
    uint2 from = uint2(clamp(floor(spot - reach), 0.0, last));
    uint2 to = uint2(clamp(ceil(spot + reach), 0.0, last));
    uint slot = atomic_fetch_add_explicit(&large.count, 1, memory_order_relaxed);
    if (slot >= LARGE_ROOM) return;
    large.dots[slot] = {packed_float3(middle), half_size.x,      half_size.y, look,
                        from.x | from.y << 16, to.x - from.x + 1};
    uint count = to.y - from.y + 1;
    uint start = atomic_fetch_add_explicit(&large.rows, count, memory_order_relaxed);
    for (uint y = 0; y < count && start + y < ROW_ROOM; y++) rows[start + y] = slot << 16 | y;
}

// Finds the pixels of a particle, and writes it into them. `at` is relative to the camera, in meters.
static void cover(device atomic_uint *dots, device LargeDots &large, device uint *rows,
                  constant DotStep &step, texture2d<float, access::read> depths, float3 at,
                  float2 size, float nearest, uint look, thread uint &seed) {
    constant Frame &frame = step.frame;
    constant Camera &camera = frame.camera;
    float distance = dot(at, camera.forward.xyz);
    if (distance < nearest) return;
    float meters = voxel_meters(frame);
    float up = length(camera.up.xyz);
    float3 middle = at / meters;
    float2 screen = float2(step.screen);
    float2 spot = project(camera, camera.position.xyz + middle) * screen;
    float pixels = 0.5 * screen.y / (up * distance); // For every meter.
    // From above, a tall box is as short as it is wide.
    float height = mix(size.x, size.y, abs(camera.up.y) / up);
    float2 extent = float2(size.x, height) * pixels;
    if (extent.x * extent.y > LARGE_DOT) {
        // A ball around the box, which looks a little wider close to the camera.
        float radius = 0.5 * length(size.xyx);
        if (distance <= 1.1 * radius) return;
        float2 around = radius * 0.5 * screen.y / (up * (distance - radius));
        if (any(spot + around < 0.0) || any(spot - around >= screen)) return;
        add_large(large, rows, step, middle, 0.5 * size / meters, spot, around, look);
        return;
    }

    int2 count = int2(whole_pixels(extent.x, random(seed)), whole_pixels(extent.y, random(seed)));
    if (any(count == 0)) return;
    int2 from = int2(floor(spot - 0.5 * float2(count) + 0.5));
    int2 to = min(from + count, int2(step.screen));
    from = max(from, 0);
    if (any(from >= to)) return;
    if (all(count <= 2)) {
        // Hidden ones do not have to be written. Larger ones may be hidden in part.
        float2 traced = clamp(spot / screen * float2(frame.size), 0.0, float2(frame.size) - 1.0);
        if (depths.read(uint2(traced)).r * distance > meters) return;
    }
    uint packed = pack_dot(distance, look, DOT_MIXED);
    for (int y = from.y; y < to.y; y++) {
        for (int x = from.x; x < to.x; x++) {
            atomic_fetch_max_explicit(&dots[x + y * int(step.screen.x)], packed,
                                      memory_order_relaxed);
        }
    }
}

// A map of what is above and below the air, for each of the boxes: how high the highest thing is at a
// place, what it is made of, and how high the ground is if that was a tree. Every square of it keeps its
// place in the world, and says which part of the world it is about.
constant int ROOF_SIDE = 256;     // As in `brick-render/src/particles.rs`.
constant int ROOF_REPEAT = 4096;  // Squares of the finest map, after which places repeat.
constant float ROOF_ABOVE = 45.0; // Where rays start above the camera, in meters.
constant int ROOF_DEPTH = 170;    // The highest trees, in voxels.
constant uint WITHIN_OPEN = 1;    // As in `WORDS` in `src/layer.rs`.
constant uint WITHIN_LEAVES = 2;

struct RoofStep {
    Frame frame;
    float4 eye;   // As in `Air`.
    uint4 turn;   // x: only every so many rows, y: and which ones.
    uint4 trees;  // A bit for each material that is not ground.
    uint4 leaves; // And for each that leaves fall from.
};

struct Roof {
    float top; // Relative to the camera, in meters.
    float ground;
    uint material; // Of what is on top, or 0 if nothing is known.
};

static bool has_bit(uint4 bits, uint i) { return i < 128 && bits[i >> 5] >> (i & 31) & 1; }

// Which part of the world a square of the map is about.
static uint roof_tag(int2 square, uint box) {
    uint2 part = uint2(square & ((ROOF_REPEAT >> box) - 1)) >> 8;
    return 1u << 15 | part.x << 4 | part.y;
}

kernel void find_roofs(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       constant RoofStep &step [[buffer(2)]],
                       texture2d<uint, access::write> roofs [[texture(0)]],
                       uint2 at [[thread_position_in_grid]]) {
    constant Frame &frame = step.frame;
    uint rows = uint(ROOF_SIDE) / step.turn.x;
    uint box = at.y / rows;
    int2 slot = int2(at.x, at.y % rows * step.turn.x + step.turn.y);
    // The place closest to the camera that has this square.
    float wide = AIR_SIDE * float(1u << box) / float(ROOF_SIDE);
    int2 middle = int2(floor(step.eye.xz / wide));
    int half_side = ROOF_SIDE / 2;
    int2 square = middle + ((slot - middle + half_side) & (ROOF_SIDE - 1)) - half_side;
    float meters = voxel_meters(frame);
    float2 away = (float2(square) + 0.5) * wide - step.eye.xz;
    float3 from = frame.camera.position.xyz + float3(away.x, ROOF_ABOVE, away.y) / meters;
    World world = world_of(cells, bricks, nullptr, frame);
    world.passable = 0xFFFFFFFF;
    Hit hit = trace(world, from, float3(0.0, -1.0, 0.0), 0.0, INFINITY, int(box), 0.0);
    uint2 result = 0;
    if (hit.material != 0) {
        int top = int(round(from.y - hit.t)) + frame.base.y;
        int ground = top;
        if (has_bit(step.trees, hit.material)) {
            // Down through branches, up to something that is not one.
            constant Ring &ring = world.rings[hit.level];
            int3 voxel = hit.voxel;
            int most = max(ROOF_DEPTH >> hit.level, 8);
            for (int i = 0; i < most; i++) {
                voxel.y--;
                if (voxel.y < ring.first.y * 8) break;
                uint material = material_at(world, hit.level, voxel);
                if (material == 0 || material & PLANT || has_bit(step.trees, material)) continue;
                break;
            }
            ground = ring.origin.y + ((voxel.y + 1) << hit.level);
        }
        uint material = min(hit.material, 0x7FFFu);
        // Leaves are told apart here, so that whoever looks something up does not need the list.
        if (has_bit(step.leaves, hit.material)) material |= 1u << 15;
        result = uint2(uint(top & 0xFFFF) | uint(ground & 0xFFFF) << 16,
                       roof_tag(square, box) << 16 | material);
    }
    roofs.write(uint4(result, 0, 0), uint2(slot.x, slot.y + int(box) * ROOF_SIDE));
}

static Roof roof_of(texture2d<uint, access::read> roofs, constant Frame &frame, int2 square,
                    uint box) {
    int2 slot = square & (ROOF_SIDE - 1);
    uint2 found = roofs.read(uint2(slot.x, slot.y + int(box) * ROOF_SIDE)).xy;
    if (found.y >> 16 != roof_tag(square, box)) return {0.0, 0.0, 0};
    float eye = frame.camera.position.y + float(frame.base.y);
    float meters = voxel_meters(frame);
    float2 heights = float2(int2(int(found.x << 16), int(found.x)) >> 16);
    return {(heights.x - eye) * meters, (heights.y - eye) * meters, found.y & 0xFFFF};
}

// `at` is relative to the camera, in meters.
static Roof roof_at(texture2d<uint, access::read> roofs, constant Air &air, constant Frame &frame,
                    float2 at, uint box) {
    float wide = AIR_SIDE * float(1u << box) / float(ROOF_SIDE);
    return roof_of(roofs, frame, int2(floor((air.eye.xz + at) / wide)), box);
}

// How high the ground is, without its steps. Large if that is not known.
static float ground_at(texture2d<uint, access::read> roofs, constant Air &air,
                       constant Frame &frame, float2 at, uint box) {
    box = min(box + 1, AIR_BOXES - 1);
    float wide = AIR_SIDE * float(1u << box) / float(ROOF_SIDE);
    float2 place = (air.eye.xz + at) / wide - 0.5;
    int2 corner = int2(floor(place));
    float2 f = place - float2(corner);
    float sum = 0.0;
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 beside = int2(i & 1, i >> 1);
        Roof roof = roof_of(roofs, frame, corner + beside, box);
        if (roof.material == 0) continue;
        float2 near = mix(1.0 - f, f, float2(beside));
        float share = near.x * near.y + 1e-4;
        sum += roof.ground * share;
        total += share;
    }
    return total > 0.0 ? sum / total : INFINITY;
}

// Works out one particle of a layer in the air, and writes it into the image. Runs for all boxes.
kernel void fly_air(device atomic_uint *dots [[buffer(0)]], device LargeDots &large [[buffer(1)]],
                    device uint *rows [[buffer(2)]], const device Layer *layers [[buffer(3)]],
                    constant AirStep &step [[buffer(4)]],
                    texture2d<float, access::read> depths [[texture(0)]],
                    texture2d<uint, access::read> roofs [[texture(1)]],
                    uint i [[thread_position_in_grid]]) {
    constant Frame &frame = step.view.frame;
    constant Air &air = step.air;
    constant Numbers &numbers = air.numbers;
    constant Camera &camera = frame.camera;
    const device Layer &layer = layers[step.layer];
    uint box = i / step.count;
    uint seed;
    float3 at = air_place(air, i % step.count, box, seed);
    float larger = float(1u << box);
    float fading = 1.0;
    if (numbers.over_ground > 0.0) {
        // The air over the ground is cut into layers that all look the same, and only the lowest one is
        // there. A whole number of them fits into a box, or particles would jump at its edge.
        float ground = ground_at(roofs, air, frame, at.xz, box);
        if (ground == INFINITY) return;
        float high = AIR_SIDE / max(round(AIR_SIDE / numbers.over_ground), 1.0);
        float part = fract((at.y + air.eye.y) / high);
        at.y = ground + part * high;
        // They come and go at both ends.
        fading = saturate(min(part, 1.0 - part) * 8.0);
    }

    // Each box shows what lies between half its reach and its reach. Around the line between two of
    // them, one particle after the other goes over.
    float reach = 0.5 * AIR_SIDE * larger;
    float away = length(at);
    if (away > reach * (0.75 + 0.25 * random(seed))) return;
    if (box > 0 && away < 0.5 * reach * (0.75 + 0.25 * random(seed))) return;

    float meters = voxel_meters(frame);
    // Small ones are more common.
    float chance = random(seed);
    float width = mix(numbers.width, numbers.width_to, chance * chance) * 0.01;
    width *= mix(1.0, larger, numbers.grow) * fading;
    float forward = dot(at, camera.forward.xyz);
    float up = length(camera.up.xyz);
    float aspect = length(camera.right.xyz) / up;
    // Most are out of view, so this comes before anything else. With room for what moves them below.
    float room = numbers.sway + AIR_GUST * numbers.wind + width * (1.0 + numbers.height);
    float2 aside =
        abs(float2(dot(at, camera.right.xyz) / (up * aspect), dot(at, camera.up.xyz) / up));
    if (any(aside > (forward + room) * up * float2(aspect, 1.0) + room)) return;

    // The same gusts that bend the grass.
    float2 square = float2(frame.squares.xy & 4095) +
                    (camera.position.xz + at.xz / meters) / float(frame.squares.w);
    float2 pushed = frame.wind.xy * (gust_at(square, frame.wind) * AIR_GUST * frame.wind.z);
    float3 turn = float3(random(seed), random(seed), random(seed));
    float3 pace = SWAY_PACE * (0.5 + 0.5 * turn.yzx);
    float3 sway = sin(air.eye.w * pace + turn * 2.0 * M_PI_F) * float3(1.0, 0.4, 1.0);
    at += numbers.sway * sway;
    at.xz += pushed * numbers.wind;
    if (numbers.smooth == 0.0)
        at = round((at + air.eye.xyz) / PART_METERS) * PART_METERS - air.eye.xyz;
    // Rain and snow come out of the clouds.
    if (at.y + (camera.position.y + frame.clouds.w) * meters > CLOUD_BOTTOM) return;

    uint material = 0;
    uint within = uint(numbers.within);
    if (within > 0) {
        Roof roof = roof_at(roofs, air, frame, at.xz, box);
        if (roof.material == 0) return;
        bool is_below = at.y < roof.top;
        if (within == WITHIN_OPEN && is_below) return;
        if (within == WITHIN_LEAVES &&
            (!is_below || at.y < roof.ground || !(roof.material >> 15))) {
            return;
        }
        material = roof.material & 0x7FFF;
    }

    float share = random(seed);
    if (layer.changes) {
        float life = mix(numbers.life, numbers.life_to, random(seed));
        share = fract(air.eye.w / life + share);
        width *= layer.size[uint(share * 8.0)];
        if (width <= 0.0) return;
    }
    uint color = material;
    if (layer.colors > 0) {
        float pick = layer.fades ? share : random(seed);
        color = layer.first_color + uint(pick * float(layer.colors));
    }
    cover(dots, large, rows, step.view, depths, at, float2(width, width * numbers.height),
          numbers.nearest, dot_look(color, pcg(seed) >> 29), seed);
}

// From here on: particles that start at a source. They are stored.

constant uint POOL_ROOM = 1 << 20; // As in `src/pool.rs`.
constant uint NO_LAYER = 255;      // As in `src/effect.rs`.
constant float OLD = 1023.0;       // The age of a particle whose life is over.
constant float PLACES = 256.0;     // For each voxel. Stored places repeat after 2¹² voxels.
constant float SPEEDS = 4.0;       // For each voxel per second.
constant uint FROM_BALL = 1;       // As in `WORDS` in `src/layer.rs`.
constant uint FROM_LINE = 2;
constant uint FROM_BOX = 3;
constant uint FROM_RING = 4;
constant uint CONTACT_PASS = 0;
constant uint CONTACT_VANISH = 1;
constant uint CONTACT_BOUNCE = 2;
constant int MOST_STEPS = 6;      // For a particle in one frame.
constant float RESTS = 5.0;       // What bounces slower than this lies still, in voxels per second.
constant float FRICTION = 0.7;    // The share of its speed along a surface that is left.
constant float SWIRL_SIZE = 0.45; // In meters.

// Particles of one layer that start in this frame, along the way of their source. Places are relative
// to the camera, in voxels.
struct Order {
    packed_float3 from;
    uint first;
    packed_float3 to;
    uint slot;
    packed_float3 from_axis;
    uint layer;
    packed_float3 to_axis;
    uint material;
    packed_float3 speed;
    uint seed;
};

struct StoredStep {
    DotStep view;
    int4 eye;    // Where the camera is, in stored places.
    float4 rest; // And what that leaves out, in voxels. w: the wind in m/s.
    uint orders;
    uint first_order; // This frame's are not the first in the buffer.
    uint first;       // Of the particles that are in use, which are stored in a circle.
    uint count;
};

// A particle takes 16 bytes. From the lowest bit: 20 for each axis of its place, 4 of the material,
// 11 for each axis of its speed with 10 for its age after the first two, then 8 for the layer, 8 by
// chance, 3 more of the material, and whether it lies still.
struct Mote {
    int3 at; // In stored places.
    float3 speed;
    float age; // Up to `OLD`.
    uint layer;
    uint chance;
    uint material;
    bool lies;
};

static uint3 signed_bits(float3 v) { return uint3(int3(clamp(v, -1024.0, 1023.0))) & 0x7FF; }

static uint4 pack_mote(Mote mote, thread uint &seed) {
    uint3 at = uint3(mote.at) & 0xFFFFF;
    // Rounded up or down by chance, or slow changes would never add up to one.
    float3 noise = float3(random(seed), random(seed), random(seed));
    uint3 speed = signed_bits(floor(mote.speed * SPEEDS + noise));
    uint age = uint(clamp(mote.age, 0.0, OLD));
    return uint4(at.x | at.y << 20, at.y >> 12 | at.z << 8 | mote.material << 28,
                 speed.x | speed.y << 11 | age << 22,
                 speed.z | mote.layer << 11 | mote.chance << 19 | (mote.material >> 4 & 7) << 27 |
                     uint(mote.lies) << 30);
}

static Mote unpack_mote(uint4 bits) {
    int3 speed = int3(int(bits.z << 21), int(bits.z << 10), int(bits.w << 21)) >> 21;
    return {int3(uint3(bits.x, bits.x >> 20 | bits.y << 12, bits.y >> 8) & 0xFFFFF),
            float3(speed) / SPEEDS,
            float(bits.z >> 22),
            bits.w >> 11 & 255,
            bits.w >> 19 & 255,
            bits.y >> 28 | (bits.w >> 27 & 7) << 4,
            bool(bits.w >> 30 & 1)};
}

// Relative to the camera, in voxels. Places are cut off when they are stored and mean the middle when
// they are read. If they were rounded, what is right in front of a wall could end up in it.
static float3 stored_place(constant StoredStep &step, int3 at) {
    return (float3((at - step.eye.xyz) << 12 >> 12) + 0.5) / PLACES - step.rest.xyz;
}

static int3 place_to_store(constant StoredStep &step, float3 at) {
    return step.eye.xyz + int3(floor((at + step.rest.xyz) * PLACES));
}

static float3 any_direction(thread uint &seed) {
    float y = random(seed) * 2.0 - 1.0;
    float angle = random(seed) * 2.0 * M_PI_F;
    float around = sqrt(1.0 - y * y);
    return float3(cos(angle) * around, y, sin(angle) * around);
}

// Makes everything that starts in this frame. Orders say how many of what, and where.
kernel void start_particles(device uint4 *pool [[buffer(0)]],
                            const device Layer *layers [[buffer(1)]],
                            const device Order *all_orders [[buffer(2)]],
                            constant StoredStep &step [[buffer(3)]],
                            uint i [[thread_position_in_grid]], uint total [[threads_per_grid]]) {
    const device Order *orders = all_orders + step.first_order;
    // The last order that does not start after this one.
    uint low = 0;
    uint high = step.orders;
    while (high - low > 1) {
        uint middle = (low + high) / 2;
        if (orders[middle].first <= i) {
            low = middle;
        } else {
            high = middle;
        }
    }
    Order order = orders[low];
    uint next = low + 1 < step.orders ? orders[low + 1].first : total;
    const device Layer &layer = layers[order.layer];
    constant Frame &frame = step.view.frame;
    float meters = voxel_meters(frame);
    uint own = i - order.first;
    uint seed = mix_bits(order.seed + own);

    // Spread evenly over the way of the source, and with it over the time since the last frame.
    float when = (float(own) + random(seed)) / float(next - order.first);
    float3 middle = mix(float3(order.from), float3(order.to), when);
    float3 axis = normalize(mix(float3(order.from_axis), float3(order.to_axis), when) + 1e-5);
    float3 side = normalize(cross(axis, abs(axis.y) < 0.9 ? float3(0, 1, 0) : float3(1, 0, 0)));
    float3 other = cross(axis, side);
    float angle = random(seed) * 2.0 * M_PI_F;
    float3 around = side * cos(angle) + other * sin(angle);
    float3 away = any_direction(seed);
    float3 offset = 0.0;
    switch (uint(layer.numbers.from)) {
    case FROM_BALL:
        offset = away * pow(random(seed), 1.0 / 3.0);
        break;
    case FROM_LINE:
        offset = axis * (random(seed) * 2.0 - 1.0);
        away = around;
        break;
    case FROM_BOX:
        offset = float3(random(seed), random(seed), random(seed)) * 2.0 - 1.0;
        break;
    case FROM_RING:
        offset = around;
        away = around;
        break;
    }
    float3 direction = normalize(mix(axis, away, layer.numbers.spread) + 1e-5);
    float speed = mix(layer.numbers.speed, layer.numbers.speed_to, random(seed)) / meters;

    Mote mote;
    mote.speed = direction * speed + float3(order.speed) * layer.numbers.take_along;
    float3 at = middle + offset * (layer.numbers.reach / meters);
    at += mote.speed * ((1.0 - when) * step.view.seconds);
    mote.at = place_to_store(step, at);
    mote.age = 0.0;
    mote.layer = order.layer;
    mote.chance = pcg(seed) & 255;
    mote.material = order.material;
    mote.lies = false;
    pool[(order.slot + own) & (POOL_ROOM - 1)] = pack_mote(mote, seed);
}

// What is in the way at a voxel of the finest ring, or 0. Particles fly through plants.
static uint blocking(World world, int3 voxel) {
    constant Ring &ring = world.rings[0];
    if (ring.low.w == 0.0) return 0;
    if (any(voxel < ring.first.xyz * 8) || any(voxel >= ring.end.xyz * 8)) return 0;
    uint material = material_at(world, 0, voxel);
    return material & PLANT || material == world.passable ? 0 : material;
}

// Turns that change slowly from place to place. Nothing gathers anywhere, as air does not either.
static float3 swirl_at(float3 at, float time) {
    float3 slow = at.yzx * (6.28 / SWIRL_SIZE) + float3(0.0, 2.1, 4.2);
    return sin(slow * 0.31 + time * 1.3) + 0.6 * sin(slow.yzx * 0.83 - time * 2.1);
}

// Moves a particle for one frame. Returns whether it hit something that ends it.
static bool fly(thread Mote &mote, thread float3 &at, const device Numbers &numbers, float width,
                World world, constant StoredStep &step) {
    constant Frame &frame = step.view.frame;
    float seconds = step.view.seconds;
    float meters = voxel_meters(frame);
    float3 speed = mote.speed;
    speed.y -= numbers.gravity / meters * seconds;
    if (numbers.swirl > 0.0) {
        float3 place = (at + frame.camera.position.xyz + float3(frame.base.xyz & 4095)) * meters;
        speed += swirl_at(place, frame.wind.w) * (numbers.swirl / meters * seconds);
    }
    float3 wind = float3(frame.wind.x, 0.0, frame.wind.y) * (step.rest.w * numbers.wind / meters);
    speed += (wind - speed) * (1.0 - exp(-numbers.drag * seconds));

    uint contact = uint(numbers.on_contact);
    int steps =
        contact == CONTACT_PASS ? 1 : clamp(int(ceil(length(speed) * seconds)), 1, MOST_STEPS);
    float part = seconds / float(steps);
    float3 to_ring = frame.camera.position.xyz - world.rings[0].low.xyz;
    for (int i = 0; i < steps; i++) {
        float3 next = at + speed * part;
        int3 here = int3(floor(at + to_ring));
        int3 there = int3(floor(next + to_ring));
        uint hit = contact == CONTACT_PASS || all(here == there) ? 0 : blocking(world, there);
        // What started inside of something may leave it.
        if (hit == 0 || blocking(world, here) != 0) {
            at = next;
            continue;
        }
        if (contact == CONTACT_VANISH || hit == WATER) {
            mote.speed = 0.0;
            return true;
        }
        bool3 blocked = false;
        for (int axis = 0; axis < 3; axis++) {
            int3 beside = here;
            beside[axis] = there[axis];
            blocked[axis] = here[axis] != there[axis] && blocking(world, beside) != 0;
        }
        if (!any(blocked)) blocked = here != there;
        // Rests against the surface, with all of its size in front of it.
        float3 surface = float3(max(here, there)) - to_ring;
        float3 touching = surface + select(float3(-0.5), float3(0.5), speed < 0.0) * width / meters;
        at = select(at, touching, blocked);
        if (contact == CONTACT_BOUNCE) {
            speed *= select(float3(FRICTION), float3(-numbers.bounce), blocked);
            if (!(blocked.y && length(speed) < RESTS)) continue;
        }
        mote.lies = true;
        mote.speed = 0.0;
        return false;
    }
    mote.speed = speed;
    return false;
}

// Lets every stored particle fly on, and writes it into the image.
kernel void fly_stored(device uint4 *pool [[buffer(0)]], const device Layer *layers [[buffer(1)]],
                       device atomic_uint *dots [[buffer(2)]],
                       device LargeDots &large [[buffer(3)]], device uint *rows [[buffer(4)]],
                       const device uint *cells [[buffer(5)]],
                       const device Brick *bricks [[buffer(6)]],
                       constant StoredStep &step [[buffer(7)]],
                       texture2d<float, access::read> depths [[texture(0)]],
                       uint i [[thread_position_in_grid]]) {
    uint slot = (step.first + i) & (POOL_ROOM - 1);
    Mote mote = unpack_mote(pool[slot]);
    if (mote.layer == NO_LAYER) return;
    constant Frame &frame = step.view.frame;
    const device Layer *layer = &layers[mote.layer];
    // The same numbers in every frame of its life.
    uint seed = mix_bits(slot * 256 + mote.chance);
    float life = mix(layer->numbers.life, layer->numbers.life_to, random(seed));
    float chance = random(seed);
    float width = mix(layer->numbers.width, layer->numbers.width_to, chance * chance) * 0.01;
    uint noise = mix_bits(slot ^ frame.index * 0x9E3779B9u);
    float3 at = stored_place(step, mote.at);
    float seconds = step.view.seconds;
    if (seconds > 0.0) {
        bool ends = false;
        if (!mote.lies) {
            ends =
                fly(mote, at, layer->numbers, width, world_of(cells, bricks, nullptr, frame), step);
            mote.at = place_to_store(step, at);
        }
        mote.age = floor(mote.age + seconds / life * OLD + random(noise));
        if (ends || mote.age >= OLD) {
            mote.layer = layer->then;
            mote.age = 0.0;
            mote.lies = false;
        }
        pool[slot] = pack_mote(mote, noise);
        if (mote.layer == NO_LAYER) return;
        layer = &layers[mote.layer];
    }

    float share = mote.age / (OLD + 1.0);
    width *= layer->size[uint(share * 8.0)];
    if (width <= 0.0) return;
    uint color = mote.material;
    if (layer->colors > 0) {
        float pick = layer->fades ? share : random(seed);
        color = layer->first_color + uint(pick * float(layer->colors));
    }
    float meters = voxel_meters(frame);
    at *= meters;
    if (layer->numbers.smooth == 0.0) {
        float3 eye = (float3(step.eye.xyz) / PLACES + step.rest.xyz) * meters;
        at = round((at + eye) / PART_METERS) * PART_METERS - eye;
    }
    cover(dots, large, rows, step.view, depths, at, float2(width, width * layer->numbers.height),
          layer->numbers.nearest, dot_look(color, pcg(seed) >> 29), seed);
}

// 0 empties the list of large ones, and 1 finishes it.
kernel void prepare_large(device LargeDots &large [[buffer(0)]], constant uint &step [[buffer(1)]],
                          uint i [[thread_position_in_grid]]) {
    if (i != 0) return;
    if (step == 0) {
        atomic_store_explicit(&large.rows, 0, memory_order_relaxed);
        atomic_store_explicit(&large.count, 0, memory_order_relaxed);
        return;
    }
    uint count = min(atomic_load_explicit(&large.rows, memory_order_relaxed), ROW_ROOM);
    large.groups[0] = (count + 63) / 64;
    large.groups[1] = 1;
    large.groups[2] = 1;
}

// Finds what the pixels of one row see of a large one.
kernel void draw_large(device atomic_uint *dots [[buffer(0)]],
                       const device LargeDots &large [[buffer(1)]],
                       const device uint *rows [[buffer(2)]], constant DotStep &step [[buffer(3)]],
                       uint i [[thread_position_in_grid]]) {
    if (i >= min(atomic_load_explicit(&large.rows, memory_order_relaxed), ROW_ROOM)) return;
    const device LargeDot &box = large.dots[rows[i] >> 16];
    constant Camera &camera = step.frame.camera;
    float meters = voxel_meters(step.frame);
    float3 half_size = float3(box.wide, box.tall, box.wide);
    uint y = (box.first >> 16) + (rows[i] & 0xFFFF);
    for (uint k = 0; k < box.across; k++) {
        uint x = (box.first & 0xFFFF) + k;
        float3 d = view_ray(camera, (float2(x, y) + 0.5) / float2(step.screen));
        d = select(d, float3(1e-6), abs(d) < 1e-6);
        float3 enter = (float3(box.middle) - sign(d) * half_size) / d;
        float3 leave = (float3(box.middle) + sign(d) * half_size) / d;
        float t = max3(enter.x, enter.y, enter.z);
        if (t > min3(leave.x, leave.y, leave.z)) continue;
        uint side = t == enter.x ? 0 : t == enter.y ? 1 : 2;
        float distance = t * dot(d, camera.forward.xyz) * meters;
        atomic_fetch_max_explicit(&dots[x + y * step.screen.x], pack_dot(distance, box.look, side),
                                  memory_order_relaxed);
    }
}

// Where the particles of the air are, for tests. One row for each box.
kernel void probe_air(device float4 *places [[buffer(0)]], constant Air &air [[buffer(1)]],
                      uint2 at [[thread_position_in_grid]], uint2 size [[threads_per_grid]]) {
    uint seed;
    places[at.x + at.y * size.x] = float4(air_place(air, at.x, at.y, seed), 0.0);
}
