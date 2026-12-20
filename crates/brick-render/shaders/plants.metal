// Plants are models made of tiny voxels, `World::parts` of which are as wide as a voxel of the world.
// See `brick-plants`, which draws them and packs them for the buffer that `World::plants` points to.

constant uint PLANT = 1u << 15; // Set in materials that are plants.
constant uint PLANT_FACE = 8;   // What plants have instead of one of the six sides of a voxel.
constant uint UP_FACE = 2;
constant uint PLANT_TINT = 0xFF; // Stands for the color of the ground.
constant uint PLANT_TINTS = 8;
constant uint PLANT_HEADER = 12;
constant uint PLANT_MIPS = 4;
constant int PLANT_WIDTH = 32;   // Of the models, in tiny voxels.
constant int PLANT_COARSEST = 1; // The finest size of the models that is used.
// Where models get half as fine, in tiny voxels from the eye, and again at each doubling.
constant float PLANT_DETAIL = 900.0;
// Wind fades out from here to twice as far, where nobody can see it.
constant float PLANT_CALM = 1300.0;

// Unpacks a corner of the box around a model.
static int3 unpack_corner(uint corner) {
    return int3(corner & 255, corner >> 8 & 255, corner >> 16);
}

static uint plant_hash(int2 square) {
    uint h = uint(square.x) * 0x9E3779B1u ^ uint(square.y) * 0x85EBCA77u;
    h = (h ^ h >> 15) * 0x2C1B3C6Du;
    h = (h ^ h >> 12) * 0x297A2D39u;
    return h ^ h >> 15;
}

// How the wind bends plants at a place. 1 is as far as they go.
static float2 wind_at(int2 square, uint look, float4 wind) {
    float2 at = float2(square & 4095);
    float time = wind.w;
    // Gusts roll over the land. In between, every plant trembles on its own.
    float gust = 0.5 + 0.5 * sin(time * 1.3 - dot(at, wind.xy) * 0.16 + at.y * 0.03);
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
    uint shape = id >> 9 & 63;
    float section = float(id & 15);
    int parts = world.parts;
    // Integers are slow to divide. Counted from the base, numbers are small enough for floats.
    int spacing = world.squares.w;
    int2 local = corner.xz - world.base.xz;
    int2 steps = int2(floor((float2(local + world.squares_rest) + 0.5) * world.squares_inverse)) -
                 int2(id >> 4 & 1, id >> 5 & 1);
    int2 square = world.squares.xy + steps;
    uint look = plant_hash(square);
    uint variant = (look >> 22) * 3 >> 10;
    const device uint *header = world.plants + PLANT_TINTS + (shape * 3 + variant) * PLANT_HEADER;
    float height = float(header[2 * PLANT_MIPS]);
    float bend = as_type<float>(header[2 * PLANT_MIPS + 1]);

    // Into the model's space, with the origin in the middle of its floor.
    uint room = uint(spacing * parts / 2);
    int2 offset = int2(uint2(look >> 4 & 0xFFF, look >> 16 & 0xFFF) * room >> 12) * 2;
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
    int3 size = int3(32, int(height), 32) >> mip;
    o = (o + float3(16.0, 0.0, 16.0)) * scale;
    ray *= scale;

    // Most rays miss the box around everything solid.
    int3 first = unpack_corner(header[2 * PLANT_MIPS + 2]) >> mip;
    int3 last = (unpack_corner(header[2 * PLANT_MIPS + 3]) - 1) >> mip;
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
    int blocks = size.x >> 2;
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
            int index = cell.x + size.x * (cell.z + size.x * cell.y);
            const device uint *voxels = world.plants + header[PLANT_MIPS + mip];
            uint voxel = voxels[index >> 1] >> ((index & 1) * 16) & 0xFFFF;
            uint material = voxel & 0xFF;
            hit.t = t;
            hit.material = material == PLANT_TINT ? world.plants[id >> 6 & 7] : material;
            hit.face = PLANT_FACE;
            // Sides are darker than tops, or plants would look flat.
            float side = axis == 1 ? 1.1 : axis == 0 ? 0.97 : 0.86;
            hit.shade = uint(min(float(voxel >> 8) * side, 255.0));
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
