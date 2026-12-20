// Finding what a ray hits in the world.

// Cells without a brick have bit 31 set. Solid ones hold their material in the low 16 bits. Empty
// ones have bit 30 set too. For each of the eight diagonal directions, three of their bits choose
// the size of an empty cube of cells that starts there.
constant uint UNIFORM = 1u << 31;
constant int SKIPS[8] = {1, 2, 3, 5, 8, 14, 24, 40};

static uint brick_material(const device Brick &brick, uint i) {
    return brick.palette[brick.indices[i >> 3] >> ((i & 7) * 4) & 15];
}

static uint read_cell(World world, int level, int3 at) {
    uint i = at.x + RING_CELLS * (at.y + RING_CELLS * at.z);
    return world.cells[uint(world.rings[level].first.w) + i];
}

// Finds the first solid voxel along a ray. `trace` in `brick-world/src/trace.rs` does the same on the
// CPU in a simpler way, and tests compare the two.
//
// Every step leaves a box that is known to be empty: a group of cells, 4³ or 2³ voxels, or one
// voxel. One loop for all of them keeps neighboring rays in step, which GPUs like. The boundaries come from
// integers, so errors do not add up.
//
// Starts at distance `t` in ring `level`, or the first one after it that contains that point.
// Rays move on to the next ring where one ends, or earlier: if `coarsen` is not 0, after that many
// voxels of the ring's size, and if `lod` is not 0, at that distance, doubled for every level. Hits
// beyond `t_max` count as misses. Most rays pass through plants as if they were air.
static Hit trace(World world, float3 origin, float3 direction, float t, float t_max, int level,
                 float coarsen, float lod = 0.0, bool sees_plants = false) {
    Hit miss = {INFINITY, 0, 0, 0, int3(0), 0};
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
                uint4 slabs = uint4(brick.mask[block], brick.mask[block + 2], brick.mask[block + 4],
                                    brick.mask[block + 6]);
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
                if (material & PLANT) {
                    if (sees_plants) {
                        float3 exit = (float3(select(low, high, ahead == 1)) - o) * inverse;
                        float3 corner = ring.low.xyz + float3(low << level);
                        miss.shade = 1;
                        Hit hit = {t, 0, 0, level, voxel, 0};
                        if (hit_plant(world, material, level, ring.origin.xyz + (low << level),
                                      origin - corner, direction, t, min3(exit.x, exit.y, exit.z),
                                      hit)) {
                            return hit;
                        }
                    }
                    material = 0;
                }
            }
            if (material != 0 && material != world.passable) {
                return {t, material, uint(axis * 2 + ahead[axis]), level, voxel, miss.shade};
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
