// Draws plants as rectangles. Every ring with plants has a map that says what grows in each square of
// the land. See `brick-plants`, and `plants.metal`, which does the same for rays.

constant uint PLANT_SIDE = 800;           // Squares along each edge of a map. As in `src/mesh.rs`.
constant uint PLANT_ROOM = 1 << 17;       // Plants that can be seen at once,
constant uint PLANT_QUADS = VISIBLE_ROOM; // and their rectangles.
constant uint PLANT_HEADERS = 8;          // See `mesh_data` in `brick-plants/src/mesh.rs`.
constant uint PLANT_ROUND = 2;            // Where their `DrawArguments` are.
constant float PLANT_FINEST = 320.0; // Up to here, models are shown as fine as they were drawn.

// Entries of the maps: bit 31, the shape, the color of the ground, and the height above the ring's
// lowest corner, in voxels of the world.
static uint plant_entry(uint id, int height) {
    return 1u << 31 | (id >> 10 & 31) << 21 | (id >> 6 & 15) << 17 | uint(height & 0x1FFFF);
}

// The square that the corner of a map lies in.
static int2 first_square(int4 origin, int spacing) {
    return int2(floor_divide(origin.x, spacing), floor_divide(origin.z, spacing)) - 1;
}

// Notes down all plants that reach into a brick.
static void find_plants(const device Brick &brick, int3 cell, constant MeshStep &step,
                        device atomic_uint *plants) {
    uint special = 0;
    for (uint i = 0; i < 16; i++) special |= uint(brick.palette[i] >> 15) << i;
    if (special == 0) return;
    int spacing = step.origin.w;
    int2 first = first_square(step.origin, spacing);
    for (int i = 0; i < 512; i++) {
        if (!(brick.mask[i >> 5] >> (i & 31) & 1)) continue;
        uint slot = brick.indices[i >> 3] >> ((i & 7) * 4) & 15;
        if (!(special >> slot & 1)) continue;
        uint id = brick.palette[slot];
        int3 voxel = (cell * 8 + int3(i & 7, i >> 3 & 7, i >> 6)) << step.level;
        int2 square = int2(floor_divide(step.origin.x + voxel.x, spacing),
                           floor_divide(step.origin.z + voxel.z, spacing)) -
                      int2(id >> 4 & 1, id >> 5 & 1) - first;
        if (any(square < 0) || any(square >= int(PLANT_SIDE))) continue;
        uint at = step.slot * PLANT_SIDE * PLANT_SIDE + square.x + square.y * PLANT_SIDE;
        // All voxels of a plant write the same.
        atomic_store_explicit(&plants[at], plant_entry(id, voxel.y - int(id & 15)),
                              memory_order_relaxed);
    }
}

// Takes over the map of the last version of a ring.
kernel void copy_plants(device uint *maps [[buffer(0)]], constant MeshStep &step [[buffer(1)]],
                        uint2 at [[thread_position_in_grid]]) {
    int spacing = step.origin.w;
    int3 moved = step.moved.xyz * (8 << step.level);
    int4 old_origin = int4(step.origin.xyz + moved, 0);
    int2 old = int2(at) + first_square(step.origin, spacing) - first_square(old_origin, spacing);
    if (any(old < 0) || any(old >= int(PLANT_SIDE))) return;
    uint entry =
        maps[uint(step.old_first.w) * PLANT_SIDE * PLANT_SIDE + old.x + old.y * int(PLANT_SIDE)];
    int height = int(entry & 0x1FFFF) + moved.y;
    if (entry == 0 || height < 0) return;
    maps[step.slot * PLANT_SIDE * PLANT_SIDE + at.x + at.y * PLANT_SIDE] =
        (entry & ~0x1FFFFu) | uint(height);
}

struct PlantInstance {
    packed_float3 middle; // Of its foot, relative to the camera.
    uint model; // Where its header is, then 2 bits for its turn, 2 for its size, 3 for the tint,
                // and the level.
    packed_float2 sway; // How far the wind bends it, for a height of 1.
    float scale;        // Width of its voxels, in those of the world.
    float tiny;         // Width of the voxels of the finest model.
};

static float3 turn_forward(float3 v, uint turn) { return turn_back(v, (4 - turn) & 3); }

kernel void
cull_plants(const device uint *maps [[buffer(0)]], const device uint *models [[buffer(1)]],
            const device uint *plants [[buffer(2)]], const device float *tiles [[buffer(3)]],
            device PlantInstance *instances [[buffer(4)]], device uint2 *visible [[buffer(5)]],
            device DrawArguments *draws [[buffer(6)]], constant CullStep &step [[buffer(7)]],
            uint2 at [[thread_position_in_grid]]) {
    constant Frame &frame = step.frame;
    uint level = step.ring.x;
    constant Ring &ring = frame.rings[level];
    if (ring.low.w == 0.0) return;
    uint entry = maps[uint(ring.end.w) * PLANT_SIDE * PLANT_SIDE + at.x + at.y * PLANT_SIDE];
    if (entry == 0) return;
    int spacing = frame.squares.w;
    int parts = frame.base.w;
    float tiny = 1.0 / float(parts);
    int2 square = int2(at) + first_square(ring.origin, spacing);
    uint look = plant_hash(square);
    int2 offset = plant_offset(look, spacing, parts);
    float2 foot =
        float2(square * spacing - frame.base.xz) + float2(offset + PLANT_WIDTH / 2) * tiny;
    float3 eye = frame.camera.position.xyz;
    float3 middle = float3(foot.x, ring.low.y + float(entry & 0x1FFFF), foot.y) - eye;

    // As for clusters, each ring shows what lies between two distances.
    float away = length(middle);
    float limit = frame.lod_distance * float(1 << level);
    if (away > limit) return;
    float3 cell = (middle + eye - ring.low.xyz) / float(8 << level);
    if (ring.low.w != 2.0 && !shows_cells(ring, cell, 0.0, 0.0)) return;
    if (level > 0 && away < limit * 0.5 && frame.rings[level - 1].low.w != 0.0) {
        constant Ring &finer = frame.rings[level - 1];
        if (shows_cells(finer, (middle + eye - finer.low.xyz) / float(4 << level), 0.0, 0.0))
            return;
    }

    uint model = plant_model(entry >> 21 & 31, look);
    const device uint *header = plant_header(plants, model);
    float height = float(header[2 * PLANT_MIPS]);
    float bend = as_type<float>(header[2 * PLANT_MIPS + 1]);
    float detail = away * float(parts);
    float calm = frame.wind.z * saturate(2.0 - detail / PLANT_CALM);

    float3 lowest = float3(unpack_bytes(header[2 * PLANT_MIPS + 2])) - PLANT_MIDDLE;
    float3 highest = float3(unpack_bytes(header[2 * PLANT_MIPS + 3])) - PLANT_MIDDLE;
    uint turn = look >> 2 & 3;
    float3 a = turn_forward(lowest, turn);
    float3 b = turn_forward(highest, turn);
    float reach = bend * calm;
    float3 room_for_wind = float3(reach, 0.0, reach);
    float3 low = middle + (min(a, b) - room_for_wind) * tiny;
    float3 width = (abs(b - a) + 2.0 * room_for_wind) * tiny;
    constant Camera &camera = frame.camera;
    if (is_out_of_view(camera, low + width * 0.5, length(width) * 0.5)) return;
    if (is_hidden(tiles, camera, frame.size, low, width, level_depth(frame, level))) return;

    uint mip = detail < PLANT_FINEST
                   ? 0
                   : uint(clamp(int(log2(detail / PLANT_DETAIL) + 1.0), 1, int(PLANT_MIPS) - 1));
    uint start = (model * PLANT_MIPS + mip) * PLANT_HEADERS;
    // Sides that face away from the camera.
    float3 from = turn_back(-middle * float(parts), turn);
    uint total = 0;
    bool shows[6];
    for (uint side = 0; side < 6; side++) {
        int axis = side >> 1;
        float play = axis == 1 ? 0.0 : reach;
        shows[side] =
            side & 1 ? from[axis] < highest[axis] + play : from[axis] > lowest[axis] - play;
        if (shows[side]) total += models[start + side + 1] - models[start + side];
    }
    if (total == 0) return;
    uint index = atomic_fetch_add_explicit(&draws[PLANT_ROUND].plants, 1, memory_order_relaxed);
    if (index >= PLANT_ROOM) return;
    uint out = atomic_fetch_add_explicit(&draws[PLANT_ROUND].quads, total, memory_order_relaxed);
    if (out >= PLANT_QUADS) return;
    // As in `cull`.
    uint end = PLANT_ROUND * VISIBLE_ROOM + min(out + total, PLANT_QUADS);
    PlantInstance instance;
    instance.middle = middle;
    instance.model = model | turn << 8 | mip << 10 | (entry >> 17 & 15) << 12 | level << 16;
    float2 sway = reach > 0.0 ? wind_at(square, look, float4(frame.wind.xy, calm, frame.wind.w)) *
                                    bend / (height * height) * tiny
                              : float2(0.0);
    instance.sway = sway;
    instance.scale = float(1 << mip) * tiny;
    instance.tiny = tiny;
    instances[index] = instance;
    out += PLANT_ROUND * VISIBLE_ROOM;
    for (uint side = 0; side < 6; side++) {
        if (!shows[side]) continue;
        uint first = models[start + side];
        uint count = min(models[start + side + 1] - first, end - out);
        for (uint k = 0; k < count; k++) visible[out++] = uint2(index, models[first + k]);
    }
}

struct PlantCorner {
    float4 position [[position]];
    // In the model, along the other two axes of the side. What a corner hands on is stored for every
    // triangle, so less of it draws faster.
    half2 across;
    uint model [[flat]];
    uint quad [[flat]];
};

vertex PlantCorner plant_vertex(uint id [[vertex_id]], uint instance_id [[instance_id]],
                                const device PlantInstance *instances [[buffer(0)]],
                                const device uint2 *visible [[buffer(1)]],
                                constant Frame &frame [[buffer(3)]]) {
    PlantCorner out;
    uint2 entry = visible[instance_id * BATCH + (id >> 2)];
    if (entry.x == 0xFFFFFFFF) {
        out = {};
        out.position = float4(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    const device PlantInstance &instance = instances[entry.x];
    uint quad = entry.y;
    uint side = quad >> 26 & 7;
    int axis = side >> 1;
    int2 others = side_axes(axis);
    float2 corner = float2(id & 1, id >> 1 & 1);
    float3 at;
    at[axis] = float(quad & 63) + (side & 1 ? 0.0 : 1.0);
    at[others.x] = float(quad >> 6 & 63) + (float(quad >> 18 & 15) + 1.0) * corner.x;
    at[others.y] = float(quad >> 12 & 63) + (float(quad >> 22 & 15) + 1.0) * corner.y;
    uint mip = instance.model >> 10 & 3;
    out.across = half2(at[others.x], at[others.y]);
    out.model = instance.model;
    out.quad = quad;
    at.xz -= float(PLANT_WIDTH >> mip) * 0.5;
    float3 place = turn_forward(at, instance.model >> 8 & 3) * instance.scale;
    float up = place.y / instance.tiny;
    place.xz += float2(instance.sway) * up * up;
    place += float3(instance.middle);
    out.position = clip_position(frame, place, instance.model >> 16);
    return out;
}

fragment uint4 plant_fragment(PlantCorner in [[stage_in]], const device uint *plants [[buffer(2)]],
                              constant Frame &frame [[buffer(3)]]) {
    uint quad = in.quad;
    uint side = quad >> 26 & 7;
    int axis = side >> 1;
    int2 others = side_axes(axis);
    int2 from = int2(quad >> 6 & 63, quad >> 12 & 63);
    int2 last = from + int2(quad >> 18 & 15, quad >> 22 & 15);
    int3 voxel;
    voxel[axis] = int(quad & 63);
    voxel[others.x] = clamp(int(floor(float(in.across.x))), from.x, last.x);
    voxel[others.y] = clamp(int(floor(float(in.across.y))), from.y, last.y);
    uint mip = in.model >> 10 & 3;
    const device uint *header = plant_header(plants, in.model & 255);
    uint2 seen = plant_voxel(plants, header, mip, voxel, in.model >> 12 & 15, axis);
    // How far away, from the depth along the view, which the rasterizer has as `1 / position.w`.
    float3 d = view_ray(frame.camera, pixel_uv(uint2(in.position.xy), frame));
    float t = 1.0 / (in.position.w * dot(d, frame.camera.forward.xyz));
    return uint4(as_type<uint>(t), PLANT_FACE | seen.x << 8 | seen.y << 24, 0, 0);
}
