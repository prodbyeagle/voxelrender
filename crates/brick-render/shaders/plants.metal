// Plants are models made of tiny voxels, `World::parts` of which are as wide as a voxel of the world.
// See `brick-plants`, which draws them and packs them for the buffer that `World::plants` points to.

constant uint PLANT = 1u << 15; // Set in materials that are plants.
constant uint UP_FACE = 2;
constant uint PLANT_TINT = 0xFF; // Stands for the color of the ground.
constant uint PLANT_TINTS = 16;
constant uint PLANT_HEADER = 12;
constant uint PLANT_MIPS = 4;
constant int PLANT_WIDTH = 32; // Of the models, in tiny voxels.
constant float3 PLANT_MIDDLE = float3(float(PLANT_WIDTH / 2), 0.0, float(PLANT_WIDTH / 2));
constant int PLANT_COARSEST = 1; // The finest size of the models that is used.
// Where models get half as fine, in tiny voxels from the eye, and again at each doubling.
constant float PLANT_DETAIL = 900.0;
// Wind fades out from here to twice as far, where nobody can see it.
constant float PLANT_CALM = 1300.0;

// Unpacks three numbers of 8 bits: a corner of the box around a model, or a cell of a ring.
static int3 unpack_bytes(uint packed) {
    return int3(packed & 255, packed >> 8 & 255, packed >> 16);
}

static uint plant_hash(int2 square) {
    uint h = uint(square.x) * 0x9E3779B1u ^ uint(square.y) * 0x85EBCA77u;
    h = (h ^ h >> 15) * 0x2C1B3C6Du;
    h = (h ^ h >> 12) * 0x297A2D39u;
    return h ^ h >> 15;
}

// Which model the plant of a square is. `look` is the square's `plant_hash`.
static uint plant_model(uint shape, uint look) { return shape * 3 + ((look >> 22) * 3 >> 10); }

static const device uint *plant_header(const device uint *plants, uint model) {
    return plants + PLANT_TINTS + model * PLANT_HEADER;
}

// From the corner of a square to that of its plant's model, in tiny voxels.
static int2 plant_offset(uint look, int spacing, int parts) {
    uint room = uint(spacing * parts / 2);
    return int2(uint2(look >> 4 & 0xFFF, look >> 16 & 0xFFF) * room >> 12) * 2;
}

// The material of a tiny voxel of a model, and the brightness of its color, where 128 is normal.
// `tint` is the number of the ground's color, and `axis` that of the side one sees.
static uint2 plant_voxel(const device uint *plants, const device uint *header, uint mip, int3 cell,
                         uint tint, int axis) {
    int width = PLANT_WIDTH >> mip;
    int index = cell.x + width * (cell.z + width * cell.y);
    uint voxel = plants[header[PLANT_MIPS + mip] + uint(index >> 1)] >> ((index & 1) * 16) & 0xFFFF;
    uint material = voxel & 0xFF;
    // Sides are darker than tops, or plants would look flat.
    float side = axis == 1 ? 1.1 : axis == 0 ? 0.97 : 0.86;
    return uint2(material == PLANT_TINT ? plants[tint] : material,
                 uint(min(float(voxel >> 8) * side, 255.0)));
}

// Gusts roll over the land. `at` is a place in squares of it, and `wind` that of `World`.
static float gust_at(float2 at, float4 wind) {
    return 0.5 + 0.5 * sin(wind.w * 1.3 - dot(at, wind.xy) * 0.16 + at.y * 0.03);
}

// How the wind bends plants at a place. 1 is as far as they go.
static float2 wind_at(int2 square, uint look, float4 wind) {
    float time = wind.w;
    float gust = gust_at(float2(square & 4095), wind);
    // In between, every plant trembles on its own.
    float own = float(look >> 24) * 0.0245;
    float tremble = sin(time * (2.6 + own * 0.1) + own) * 0.22;
    float2 aside = look & 4 ? float2(1.0, 0.6) : float2(0.6, -1.0);
    return wind.z * (wind.xy * (0.15 + 0.6 * gust * gust) + aside * tremble);
}

static float3 turn_back(float3 v, uint turn) {
    switch (turn) {
    case 0:
        return v;
    case 1:
        return float3(v.z, v.y, -v.x);
    case 2:
        return float3(-v.x, v.y, -v.z);
    default:
        return float3(-v.z, v.y, v.x);
    }
}

// Looks for the part of a plant that a ray hits inside of one voxel. `from` is relative to the
// voxel's lowest corner, which is `corner` in the world. The ray is in this voxel between `t` and
// `end`.
static bool hit_plant(World world, uint id, int level, int3 corner, float3 from, float3 d, float t,
                      float end, thread Hit &hit) {
    uint shape = id >> 10 & 31;
    float section = float(id & 15);
    int parts = world.parts;
    // Integers are slow to divide. Counted from the base, numbers are small enough for floats.
    int spacing = world.squares.w;
    int2 local = corner.xz - world.base.xz;
    int2 steps = int2(floor((float2(local + world.squares_rest) + 0.5) * world.squares_inverse)) -
                 int2(id >> 4 & 1, id >> 5 & 1);
    int2 square = world.squares.xy + steps;
    uint look = plant_hash(square);
    const device uint *header = plant_header(world.plants, plant_model(shape, look));
    float height = float(header[2 * PLANT_MIPS]);
    float bend = as_type<float>(header[2 * PLANT_MIPS + 1]);

    // Into the model's space, with the origin in the middle of its floor.
    int2 offset = plant_offset(look, spacing, parts);
    int2 middle = (local + world.squares_rest - steps * spacing) * parts - offset - PLANT_WIDTH / 2;
    float3 o =
        float3(from.x, from.y + section, from.z) * float(parts) + float3(middle.x, 0.0, middle.y);
    float3 ray = d * float(parts);
    float away = distance(from, world.eye - float3(corner - world.base)) * float(parts);
    world.wind.z *= saturate(2.0 - away / PLANT_CALM);
    // Wind shears the plant. Within one voxel that is a straight line, so the ray stays one too.
    if (bend * world.wind.z > 0.0) {
        float low = section * float(parts);
        float high = low + float(parts << level);
        float2 sway = wind_at(square, look, world.wind) * bend / (height * height);
        float2 slope = sway * (high + low);
        o.xz -= sway * low * low + slope * (o.y - low);
        ray.xz -= slope * ray.y;
    }
    uint turn = look >> 2 & 3;
    o = turn_back(o, turn);
    ray = turn_back(ray, turn);
    ray = select(ray, float3(1e-7), abs(ray) < 1e-7);

    uint mip = clamp(int(log2(away / PLANT_DETAIL) + 1.0), PLANT_COARSEST, int(PLANT_MIPS) - 1);
    float scale = 1.0 / float(1 << mip);
    o = (o + PLANT_MIDDLE) * scale;
    ray *= scale;

    // Most rays miss the box around everything solid.
    int3 first = unpack_bytes(header[2 * PLANT_MIPS + 2]) >> mip;
    int3 last = (unpack_bytes(header[2 * PLANT_MIPS + 3]) - 1) >> mip;
    float3 inverse = 1.0 / ray;
    float3 a = (float3(first) - o) * inverse;
    float3 b = (float3(last + 1) - o) * inverse;
    float3 nearer = min(a, b);
    float3 farther = max(a, b);
    float enter = max3(nearer.x, nearer.y, nearer.z);
    int axis = enter == nearer.x ? 0 : enter == nearer.y ? 1 : 2;
    end = min(end, min3(farther.x, farther.y, farther.z));
    t = max(t, enter);
    if (t >= end) return false;

    const device uint *masks = world.plants + header[mip];
    int3 ahead = int3(ray > 0.0);
    int3 step = ahead * 2 - 1;
    int3 cell = clamp(int3(floor(o + ray * t)), first, last);
    float3 next = (float3(cell + ahead) - o) * inverse;
    float3 across = abs(inverse);
    int blocks = PLANT_WIDTH >> mip >> 2;
    int3 block = -1;
    uint2 mask = 0;
    for (int i = 0; i < 40; i++) {
        if (any(cell >> 2 != block)) {
            block = cell >> 2;
            mask =
                *(const device packed_uint2 *)(masks + 2 * (block.x +
                                                            blocks * (block.z + blocks * block.y)));
        }
        int3 in = cell & 3;
        uint bit = in.x + 4 * in.z + 16 * in.y;
        if (mask[bit >> 5] >> (bit & 31) & 1) {
            uint2 voxel = plant_voxel(world.plants, header, mip, cell, id >> 6 & 15, axis);
            hit.t = t;
            hit.material = voxel.x;
            hit.face = PLANT_FACE;
            hit.shade = voxel.y;
            return true;
        }
        t = min3(next.x, next.y, next.z);
        if (t >= end) return false;
        axis = next.x == t ? 0 : next.y == t ? 1 : 2;
        next[axis] += across[axis];
        cell[axis] += step[axis];
        if (cell[axis] < first[axis] || cell[axis] > last[axis]) return false;
    }
    return false;
}
