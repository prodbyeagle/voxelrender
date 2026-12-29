// Turns the world into rectangles, which the GPU's rasterizer draws much faster than rays could find
// them. See `src/mesh.rs`.
//
// Every cell with something to see gets a cluster: its rectangles, sorted by the side they face.
// They only follow the shape of the world. What it is made of is looked up for the pixels that are
// seen in the end, so that a rectangle may cover any mix of materials.

constant uint CLUSTER_ROOM = 1 << 18; // Clusters and rectangles of one ring. As in `src/mesh.rs`.
constant uint QUAD_ROOM = 1 << 23;
constant uint VISIBLE_ROOM = 1 << 21; // For each round.
constant uint BATCH = 1024;           // Rectangles that are drawn as one instance.
constant uint SIDES = 7; // One for each side of voxels, and one for the surface of water.
constant uint WATER_SIDE_INDEX = 6;
// Cells further than this from the middle of a ring get no rectangles. While the camera is close to the
// middle, they are never shown at this level of detail. `cull` shows the next one there otherwise.
constant float MESH_REACH = 96.0;

// Their cells are in a buffer of their own, with 8 bits for each axis, as most clusters are ruled out
// by where they are.
struct Cluster {
    uint first[SIDES];
    ushort count[SIDES];
    ushort padding[3];
};

struct MeshCounts {
    atomic_uint clusters;
    atomic_uint quads;
};

struct MeshStep {
    uint slot;  // Where the ring is stored.
    uint start; // The first layer of cells.
    uint layers;
    uint level;
    int4 origin; // Of the ring. w: the width of the squares of land that have room for one plant.
    int4 first;  // The box of cells that is filled.
    int4 end;
    // The last version of the ring, which has most of the clusters already. w of the first one is its
    // slot, or -1 if there is none. In cells of the new one.
    int4 old_first;
    int4 old_end;
    int4 moved; // Where the old ring starts. w: the cluster to start copying at.
};

// Whether the last version of the ring has everything there is to know about a cell.
static bool is_known(constant MeshStep &step, int3 cell) {
    if (step.old_first.w < 0) return false;
    if (any(cell <= step.old_first.xyz) || any(cell >= step.old_end.xyz - 1)) return false;
    float3 middle = float3(step.moved.xyz + RING_CELLS / 2);
    return distance(float3(cell) + 0.5, middle) <= MESH_REACH;
}

static int floor_divide(int a, int b) { return (a >= 0 ? a : a - b + 1) / b; }

static void find_plants(const device Brick &brick, int3 cell, constant MeshStep &step,
                        device atomic_uint *plants);

// The voxels of a cell that cannot be seen through, as eight layers along z. x takes the lowest three
// bits, then y.
struct Solids {
    ulong opaque[8];
    ulong water[8];
};

static Solids solids_of(const device uint *cells, const device Brick *bricks, uint at) {
    Solids result;
    uint contents = cells[at];
    if (contents & UNIFORM) {
        uint material = contents >> 30 == 3 ? 0 : contents & 0xFFFF;
        ulong all = ~0ul;
        for (int z = 0; z < 8; z++) {
            result.opaque[z] = material != 0 && material != WATER ? all : 0;
            result.water[z] = material == WATER ? all : 0;
        }
        return result;
    }
    const device Brick &brick = bricks[contents];
    uint special = 0;
    uint wet = 0;
    for (uint i = 0; i < 16; i++) {
        uint material = brick.palette[i];
        special |= uint(material == WATER || (material & PLANT)) << i;
        wet |= uint(material == WATER) << i;
    }
    for (uint z = 0; z < 8; z++) {
        ulong mask = ulong(brick.mask[2 * z]) | ulong(brick.mask[2 * z + 1]) << 32;
        ulong water = 0;
        if (special != 0) {
            ulong left = mask;
            for (uint y = 0; y < 8; y++) {
                uint row = uint(left >> (8 * y)) & 0xFF;
                if (row == 0) continue;
                uint indices = brick.indices[y + 8 * z];
                for (uint x = 0; x < 8; x++) {
                    uint slot = indices >> (4 * x) & 15;
                    if (!(row >> x & 1) || !(special >> slot & 1)) continue;
                    ulong bit = 1ul << (x + 8 * y);
                    mask &= ~bit;
                    if (wet >> slot & 1) water |= bit;
                }
            }
        }
        result.opaque[z] = mask;
        result.water[z] = water;
    }
    return result;
}

// Cuts layers the other way: `axis` is the one that layers are stacked along. Along x, y takes the
// lowest bits and z the next ones. Along y, it is x and then z.
static ulong layer(thread const ulong *layers, int axis, int i) {
    if (axis == 2) return layers[i];
    ulong result = 0;
    for (int z = 0; z < 8; z++) {
        uint row;
        if (axis == 1) {
            row = uint(layers[z] >> (8 * i)) & 0xFF;
        } else {
            // Gathers one bit of every byte.
            uint2 bits = uint2(uint(layers[z] >> i), uint(layers[z] >> (32 + i))) & 0x01010101u;
            bits = (bits * 0x01020408u) >> 24 & 15;
            row = bits.x | bits.y << 4;
        }
        result |= ulong(row) << (8 * z);
    }
    return result;
}

// What a cell shows to its neighbor: one of its layers, ordered as `layer` has them. x is what cannot
// be seen through, and y is water. Much less work than all of its `Solids`.
static ulong2 face_of(const device uint *cells, const device Brick *bricks, uint at, int axis,
                      int i) {
    uint contents = cells[at];
    if (contents & UNIFORM) {
        uint material = contents >> 30 == 3 ? 0 : contents & 0xFFFF;
        return ulong2(material != 0 && material != WATER ? ~0ul : 0, material == WATER ? ~0ul : 0);
    }
    const device Brick &brick = bricks[contents];
    ulong mask = 0;
    if (axis == 2) {
        mask = ulong(brick.mask[2 * i]) | ulong(brick.mask[2 * i + 1]) << 32;
    } else {
        for (int z = 0; z < 8; z++) {
            uint2 half_layers = uint2(brick.mask[2 * z], brick.mask[2 * z + 1]);
            uint row;
            if (axis == 1) {
                row = half_layers[i >> 2] >> (8 * (i & 3)) & 0xFF;
            } else {
                // Gathers one bit of every byte.
                uint2 bits = ((half_layers >> i & 0x01010101u) * 0x01020408u) >> 24 & 15;
                row = bits.x | bits.y << 4;
            }
            mask |= ulong(row) << (8 * z);
        }
    }
    uint special = 0;
    uint wet = 0;
    for (uint k = 0; k < 16; k++) {
        uint material = brick.palette[k];
        special |= uint(material == WATER || (material & PLANT)) << k;
        wet |= uint(material == WATER) << k;
    }
    if (special == 0) return ulong2(mask, 0);
    ulong2 result = ulong2(mask, 0);
    for (ulong left = mask; left != 0; left &= left - 1) {
        int bit = int(ctz(left));
        int3 voxel = axis == 0   ? int3(i, bit & 7, bit >> 3)
                     : axis == 1 ? int3(bit & 7, i, bit >> 3)
                                 : int3(bit & 7, bit >> 3, i);
        uint slot = brick.indices[voxel.y + 8 * voxel.z] >> (4 * voxel.x) & 15;
        if (!(special >> slot & 1)) continue;
        result.x &= ~(1ul << bit);
        if (wet >> slot & 1) result.y |= 1ul << bit;
    }
    return result;
}

// One bit for each layer along an axis that may show something in a direction, going by the voxels in
// front of it in the same brick. Most layers of most bricks show nothing.
static uint shown_layers(thread const Solids &solids, bool is_water, int axis, bool negative) {
    ulong all = 0;
    uint result = 0;
    for (int z = 0; z < 8; z++) {
        ulong own = is_water ? solids.water[z] : solids.opaque[z];
        if (own == 0) continue;
        int from = axis == 2 ? (negative ? z - 1 : z + 1) : z;
        ulong front = 0;
        if (from >= 0 && from < 8) {
            front = solids.opaque[from];
            if (is_water) front |= solids.water[from];
        }
        if (axis == 0) {
            front =
                negative ? front << 1 & 0xFEFEFEFEFEFEFEFEul : front >> 1 & 0x7F7F7F7F7F7F7F7Ful;
        } else if (axis == 1) {
            front = negative ? front << 8 : front >> 8;
        }
        ulong shown = own & ~front;
        all |= shown;
        result |= uint(shown != 0) << z;
    }
    if (axis == 2) return result;
    uint half_bits = uint(all) | uint(all >> 32);
    if (axis == 0) return (half_bits | half_bits >> 8 | half_bits >> 16 | half_bits >> 24) & 0xFF;
    result = 0;
    for (int y = 0; y < 8; y++) result |= uint((all >> (8 * y) & 0xFF) != 0) << y;
    return result;
}

// Covers everything in `must` with rectangles, which may also cover what is in `may`. Each takes 15
// bits: the layer, the first corner along both axes, and the sizes minus one.
static uint cover(ulong must, ulong may, uint slice, thread ushort *quads, uint count) {
    uchar need[8];
    uchar room[8];
    for (int j = 0; j < 8; j++) {
        need[j] = uchar(must >> (8 * j));
        room[j] = uchar((must | may) >> (8 * j));
    }
    for (uint j = 0; j < 8; j++) {
        while (need[j] != 0) {
            uint i = ctz(uint(need[j]));
            // As wide as there is room, but no wider than what is needed.
            uint run = ctz(~(uint(room[j]) >> i));
            uint wanted = uint(need[j]) >> i & ((1u << run) - 1);
            uint width = 32 - clz(wanted);
            uint mask = ((1u << width) - 1) << i;
            uint end = j + 1;
            for (uint k = j + 1; k < 8 && (room[k] & mask) == mask; k++) {
                if (need[k] & mask) end = k + 1;
            }
            for (uint k = j; k < end; k++) need[k] &= ~mask;
            if (count < 256) {
                quads[count++] =
                    ushort(slice | i << 3 | j << 6 | (width - 1) << 9 | (end - j - 1) << 12);
            }
        }
    }
    return count;
}

// Makes the clusters of some layers of a ring.
kernel void build_mesh(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       device Cluster *clusters [[buffer(2)]], device ushort *quads [[buffer(3)]],
                       device MeshCounts *counts [[buffer(4)]],
                       device atomic_uint *plants [[buffer(5)]], device uint *places [[buffer(6)]],
                       constant MeshStep &step [[buffer(7)]],
                       uint2 at [[thread_position_in_grid]]) {
    int3 cell = int3(at.x, at.y % RING_CELLS, at.y / RING_CELLS + step.start);
    uint base = step.slot * uint(RING_CELLS * RING_CELLS * RING_CELLS);
    uint index = base + cell.x + RING_CELLS * (cell.y + RING_CELLS * cell.z);
    if (any(cell < step.first.xyz) || any(cell >= step.end.xyz)) return;
    if (distance(float3(cell) + 0.5, float3(RING_CELLS / 2)) > MESH_REACH) return;
    if (is_known(step, cell)) return;
    uint contents = cells[index];
    if (contents >> 30 == 3) return;

    const int strides[3] = {1, RING_CELLS, RING_CELLS * RING_CELLS};
    bool is_uniform = contents & UNIFORM;
    if (is_uniform) {
        // Most of these lie deep in the ground.
        bool hidden = true;
        for (int side = 0; side < 6 && hidden; side++) {
            int axis = side >> 1;
            int next = cell[axis] + (side & 1 ? -1 : 1);
            if (next < step.first[axis] || next >= step.end[axis]) continue;
            uint other = cells[index + (side & 1 ? -strides[axis] : strides[axis])];
            hidden = other == contents;
        }
        if (hidden) return;
    }

    if (!is_uniform) find_plants(bricks[contents], cell, step, plants);
    Solids solids = solids_of(cells, bricks, index);
    Cluster cluster;
    bool any_quads = false;
    for (uint side = 0; side < SIDES; side++) {
        bool is_water = side == WATER_SIDE_INDEX;
        int axis = is_water ? 1 : int(side >> 1);
        bool negative = !is_water && side & 1;
        uint shown = shown_layers(solids, is_water, axis, negative);
        int next = cell[axis] + (negative ? -1 : 1);
        // What lies beyond the ring is unknown. There is nothing to see there.
        ulong beyond = ~0ul;
        bool asks_neighbor = shown >> (negative ? 0 : 7) & 1;
        if (asks_neighbor && next >= step.first[axis] && next < step.end[axis]) {
            uint other = index + (negative ? -strides[axis] : strides[axis]);
            ulong2 face = face_of(cells, bricks, other, axis, negative ? 7 : 0);
            beyond = is_water ? face.x | face.y : face.x;
        }
        thread ushort found[256];
        uint count = 0;
        for (; shown != 0; shown &= shown - 1) {
            int i = int(ctz(shown));
            ulong own = layer(is_water ? solids.water : solids.opaque, axis, i);
            int j = negative ? i - 1 : i + 1;
            ulong front = beyond;
            if (j >= 0 && j < 8) {
                front = layer(solids.opaque, axis, j);
                if (is_water) front |= layer(solids.water, axis, j);
            }
            count = cover(own & ~front, own & front, uint(i), found, count);
        }
        uint first = 0;
        if (count > 0) {
            first =
                atomic_fetch_add_explicit(&counts[step.slot].quads, count, memory_order_relaxed);
            if (first + count > QUAD_ROOM) count = 0;
            for (uint i = 0; i < count; i++) {
                quads[step.slot * QUAD_ROOM + first + i] = found[i];
            }
        }
        any_quads = any_quads || count > 0;
        cluster.first[side] = first;
        cluster.count[side] = ushort(count);
    }
    if (!any_quads) return;
    uint slot = atomic_fetch_add_explicit(&counts[step.slot].clusters, 1, memory_order_relaxed);
    if (slot >= CLUSTER_ROOM) return;
    clusters[step.slot * CLUSTER_ROOM + slot] = cluster;
    places[step.slot * CLUSTER_ROOM + slot] = uint(cell.x) | uint(cell.y) << 8 | uint(cell.z) << 16;
}

// Takes over what the last version of a ring has.
kernel void copy_mesh(device Cluster *clusters [[buffer(0)]], device ushort *quads [[buffer(1)]],
                      device MeshCounts *counts [[buffer(2)]], device uint *places [[buffer(3)]],
                      constant MeshStep &step [[buffer(4)]], uint i [[thread_position_in_grid]]) {
    uint old_slot = uint(step.old_first.w);
    uint old = old_slot * CLUSTER_ROOM + uint(step.moved.w) + i;
    uint place = places[old];
    int3 cell = unpack_bytes(place) + step.moved.xyz;
    if (any(cell < step.first.xyz) || any(cell >= step.end.xyz) || !is_known(step, cell)) return;
    if (distance(float3(cell) + 0.5, float3(RING_CELLS / 2)) > MESH_REACH) return;
    Cluster cluster = clusters[old];
    uint total = 0;
    for (uint side = 0; side < SIDES; side++) total += cluster.count[side];
    uint first = atomic_fetch_add_explicit(&counts[step.slot].quads, total, memory_order_relaxed);
    if (first + total > QUAD_ROOM) return;
    uint slot = atomic_fetch_add_explicit(&counts[step.slot].clusters, 1, memory_order_relaxed);
    if (slot >= CLUSTER_ROOM) return;
    for (uint side = 0; side < SIDES; side++) {
        const device ushort *from = quads + old_slot * QUAD_ROOM + cluster.first[side];
        device ushort *to = quads + step.slot * QUAD_ROOM + first;
        for (uint k = 0; k < cluster.count[side]; k++) to[k] = from[k];
        cluster.first[side] = first;
        first += cluster.count[side];
    }
    clusters[step.slot * CLUSTER_ROOM + slot] = cluster;
    places[step.slot * CLUSTER_ROOM + slot] = uint(cell.x) | uint(cell.y) << 8 | uint(cell.z) << 16;
}

// `MTLDrawIndexedPrimitivesIndirectArguments`, and then how many rectangles there are.
struct DrawArguments {
    uint index_count;
    uint instance_count;
    uint first_index;
    int first_vertex;
    uint first_instance;
    atomic_uint quads;
    atomic_uint plants;
    uint padding;
};

// For every ring, and then for the second round: how many groups of threads look at clusters, and
// how many clusters there are.
struct CullGroups {
    uint groups[3];
    atomic_uint count;
};

struct CullStep {
    Frame frame;
    uint4 ring; // The level, and the round.
};

// The furthest distances in squares of the last image and of this one, as pyramids. Every level halves
// the one before. Depths are larger for what is closer.
constant uint TILE_SHIFT = 2; // The squares of the finest level are 4 pixels wide.
constant uint TILE_LEVELS = 7;

static uint2 tiles_of(uint2 size, uint level) {
    uint shift = TILE_SHIFT + level;
    return (size + (1u << shift) - 1) >> shift;
}

static uint tiles_before(uint2 size, uint level) {
    uint sum = 0;
    for (uint i = 0; i < level; i++) {
        uint2 tiles = tiles_of(size, i);
        sum += tiles.x * tiles.y;
    }
    return sum;
}

kernel void find_furthest(device float *tiles [[buffer(0)]], constant uint &level [[buffer(1)]],
                          texture2d<float, access::sample> depth [[texture(0)]],
                          uint2 at [[thread_position_in_grid]]) {
    constexpr sampler closest(coord::pixel, filter::nearest, address::clamp_to_edge);
    uint2 size = uint2(depth.get_width(), depth.get_height());
    float furthest = 1.0;
    if (level == 0) {
        for (uint i = 0; i < 4; i++) {
            float4 four = depth.gather(closest, float2(at * 4 + uint2(i & 1, i >> 1) * 2 + 1));
            furthest = min(furthest, min(min(four.x, four.y), min(four.z, four.w)));
        }
    } else {
        uint2 finer = tiles_of(size, level - 1);
        uint from = tiles_before(size, level - 1);
        for (uint i = 0; i < 4; i++) {
            uint2 tap = min(at * 2 + uint2(i & 1, i >> 1), finer - 1);
            furthest = min(furthest, tiles[from + tap.x + tap.y * finer.x]);
        }
    }
    tiles[tiles_before(size, level) + at.x + at.y * tiles_of(size, level).x] = furthest;
}

constant float NEAR = 0.05; // Closer things are not drawn, in voxels.

// How near something counts that is not further than `NEAR`, in the buffer of depths. Where one level
// takes over from the next, both draw the same cells, and much of what they draw lies in the same
// plane, like water. So each level counts as a little further away than the finer one: by about a
// voxel where they meet. The finer one is then in front, instead of now one and now the other. 630 is
// `LOD_DISTANCE` in `src/lib.rs`.
static float level_depth(constant Frame &frame, uint level) {
    return NEAR * (1.0 - float(level) * 2.0 / min(frame.lod_distance, 630.0));
}

// Whether nothing of a ball can be seen, whatever lies in front of it. `middle` is relative to the
// camera.
static bool is_out_of_view(constant Camera &camera, float3 middle, float radius) {
    float depth = dot(middle, camera.forward.xyz);
    if (depth < -radius) return true;
    float2 wide = float2(length(camera.right.xyz), length(camera.up.xyz));
    float2 aside = abs(float2(dot(middle, camera.right.xyz), dot(middle, camera.up.xyz))) / wide;
    return any(aside - wide * depth > radius * sqrt(1.0 + wide * wide));
}

// Whether a box was certainly behind something else in an image. `low` is relative to the camera,
// and `closest` comes from `level_depth`.
static bool is_hidden(const device float *tiles, constant Camera &camera, uint2 size, float3 low,
                      float3 width, float closest) {
    float2 least = INFINITY;
    float2 most = -INFINITY;
    float3 right = camera.right.xyz / length_squared(camera.right.xyz);
    float3 up = camera.up.xyz / length_squared(camera.up.xyz);
    float nearest = INFINITY;
    for (uint i = 0; i < 8; i++) {
        float3 corner = low + float3(i & 1, i >> 1 & 1, i >> 2) * width;
        float w = dot(corner, camera.forward.xyz);
        nearest = min(nearest, w);
        float2 spot = float2(dot(corner, right), -dot(corner, up)) / w;
        least = min(least, spot);
        most = max(most, spot);
    }
    if (nearest < 1.0) return false;
    // With room for how far images are shifted.
    float2 from = (least * 0.5 + 0.5) * float2(size) - 1.0;
    float2 to = (most * 0.5 + 0.5) * float2(size) + 1.0;
    // Nothing is known about what was outside of the view.
    if (any(from < 0.0) || any(to >= float2(size))) return false;
    float2 extent = to - from;
    float wide = max(extent.x, extent.y) / float(1 << TILE_SHIFT);
    uint level = uint(clamp(ceil(log2(wide / 3.0)), 0.0, float(TILE_LEVELS - 1)));
    uint2 first = uint2(from) >> (TILE_SHIFT + level);
    uint2 last = uint2(to) >> (TILE_SHIFT + level);
    uint start = tiles_before(size, level);
    uint row = tiles_of(size, level).x;
    float depth = closest / nearest;
    for (uint y = first.y; y <= last.y; y++) {
        for (uint x = first.x; x <= last.x; x++) {
            if (tiles[start + x + y * row] <= depth) return false;
        }
    }
    return true;
}

kernel void prepare_cull(const device uint2 *counts [[buffer(0)]],
                         device CullGroups *groups [[buffer(1)]],
                         device DrawArguments *draws [[buffer(2)]],
                         constant Frame &frame [[buffer(3)]], uint i [[thread_position_in_grid]]) {
    if (i > uint(RING_LEVELS)) return;
    uint count = 0;
    if (i < uint(RING_LEVELS)) {
        constant Ring &ring = frame.rings[i];
        count = ring.low.w == 0.0 ? 0 : min(counts[ring.end.w].x, CLUSTER_ROOM);
    } else {
        atomic_store_explicit(&draws[0].quads, 0, memory_order_relaxed);
        atomic_store_explicit(&draws[1].quads, 0, memory_order_relaxed);
        atomic_store_explicit(&draws[2].quads, 0, memory_order_relaxed);
        atomic_store_explicit(&draws[2].plants, 0, memory_order_relaxed);
    }
    groups[i].groups[0] = (count + 63) / 64;
    groups[i].groups[1] = 1;
    groups[i].groups[2] = 1;
    atomic_store_explicit(&groups[i].count, count, memory_order_relaxed);
}

// Collects the rectangles that may be seen. The first round leaves out clusters that were hidden in
// the last image. The second one looks at those again, now that most of this image is known.
// Whether a ring shows all cells of a cube, given by its middle and half its width in cells of the ring.
// Rings are filled as boxes, but one that is not complete yet only shows the ellipse that fits in seen
// from above: straight edges would catch the eye. `more` makes it that many cells wider.
static bool shows_cells(constant Ring &ring, float3 middle, float half_width, float more) {
    float3 first = float3(ring.first.xyz);
    float3 end = float3(ring.end.xyz);
    if (any(middle - half_width < first) || any(middle + half_width > end)) return false;
    // To the middle of the outermost cells.
    float beyond = half_width - 0.5;
    if (length(abs(middle - float(RING_CELLS / 2)) + beyond) > MESH_REACH) return false;
    float2 away = abs(middle.xz - (first.xz + end.xz) * 0.5) + beyond;
    return length(away / ((end.xz - first.xz) * 0.5 + more)) <= 1.0;
}

kernel void cull(const device Cluster *clusters [[buffer(0)]],
                 const device ushort *quads [[buffer(1)]], device CullGroups *groups [[buffer(2)]],
                 device uint2 *visible [[buffer(3)]], device DrawArguments *draws [[buffer(4)]],
                 const device float *tiles [[buffer(5)]], device uint *doubtful [[buffer(6)]],
                 const device uint *places [[buffer(7)]], constant CullStep &step [[buffer(8)]],
                 uint i [[thread_position_in_grid]]) {
    constant Frame &frame = step.frame;
    uint round = step.ring.y;
    uint level = step.ring.x;
    if (i >= atomic_load_explicit(&groups[level].count, memory_order_relaxed)) return;
    if (round == 1) {
        level = doubtful[i] >> 24;
        i = doubtful[i] & 0xFFFFFF;
    }
    constant Ring &ring = frame.rings[level];
    uint slot = uint(ring.end.w);
    uint place = places[slot * CLUSTER_ROOM + i];
    int3 cell = unpack_bytes(place);
    float scale = float(1 << level);
    float closest = level_depth(frame, level);
    float3 low = ring.low.xyz + float3(cell * 8) * scale;
    float3 eye = frame.camera.position.xyz;
    if (round == 0) {
        float3 middle = low + 4.0 * scale - eye;
        // Each ring shows what lies between two distances.
        float3 nearest = max(abs(middle) - 4.0 * scale, 0.0);
        float3 furthest = abs(middle) + 4.0 * scale;
        // With every level drawn in full, nothing is left out by distance.
        bool all_levels = frame.show_all_levels != 0;
        if (!all_levels && ring.low.w != 2.0 && length(nearest) > frame.lod_distance * scale)
            return;
        if (!all_levels && level > 0 && frame.rings[level - 1].low.w != 0.0 &&
            length(furthest) < frame.lod_distance * scale * 0.5) {
            // Unless the finer ring is not filled up to here, or has no rectangles here because it
            // lags behind a fast camera, and this is too far from its middle.
            constant Ring &finer = frame.rings[level - 1];
            float3 corner = (low - finer.low.xyz) / (4.0 * scale);
            if (shows_cells(finer, corner + 1.0, 1.0, 0.0)) return;
        }
        // Reaches a little under the coarser ring, which stands in for the rest.
        if (!all_levels && ring.low.w != 2.0 && !shows_cells(ring, float3(cell) + 0.5, 0.5, 1.0))
            return;
        if (is_out_of_view(frame.camera, middle, 6.93 * scale)) return;
        if (frame.history > 0 &&
            is_hidden(tiles, frame.previous, frame.size, low - frame.previous.position.xyz,
                      float3(8.0 * scale), closest)) {
            device atomic_uint &count = groups[RING_LEVELS].count;
            uint place = atomic_fetch_add_explicit(&count, 1, memory_order_relaxed);
            doubtful[place] = i | level << 24;
            return;
        }
    } else if (is_hidden(tiles, frame.camera, frame.size, low - eye, float3(8.0 * scale),
                         closest)) {
        return;
    }

    const device Cluster &cluster = clusters[slot * CLUSTER_ROOM + i];
    bool shows[SIDES];
    uint total = 0;
    for (uint side = 0; side < SIDES; side++) {
        int axis = side == WATER_SIDE_INDEX ? 1 : int(side >> 1);
        bool negative = side != WATER_SIDE_INDEX && side & 1;
        shows[side] = negative ? eye[axis] < low[axis] + 8.0 * scale : eye[axis] > low[axis];
        if (side == WATER_SIDE_INDEX && frame.water.x > 0.0) shows[side] = false;
        if (shows[side]) total += cluster.count[side];
    }
    if (total == 0) return;
    uint out = atomic_fetch_add_explicit(&draws[round].quads, total, memory_order_relaxed);
    if (out >= VISIBLE_ROOM) return;
    // Whatever is reserved also gets drawn, so the last cluster fills the room with what fits.
    uint end = round * VISIBLE_ROOM + min(out + total, VISIBLE_ROOM);
    out += round * VISIBLE_ROOM;
    for (uint side = 0; side < SIDES; side++) {
        if (!shows[side]) continue;
        uint count = min(uint(cluster.count[side]), end - out);
        const device ushort *from = quads + slot * QUAD_ROOM + cluster.first[side];
        uint where = place | level << 24 | side << 28;
        for (uint k = 0; k < count; k++) visible[out++] = uint2(where, from[k]);
    }
}

// Writes down what to draw after a round.
kernel void finish_cull(device DrawArguments *draws [[buffer(0)]],
                        device uint2 *visible [[buffer(1)]],
                        device CullGroups *groups [[buffer(2)]], constant uint &round [[buffer(3)]],
                        uint i [[thread_position_in_grid]]) {
    device DrawArguments &draw = draws[round];
    uint count = min(atomic_load_explicit(&draw.quads, memory_order_relaxed), VISIBLE_ROOM);
    uint instances = (count + BATCH - 1) / BATCH;
    // Empties the rest of the last instance.
    uint rest = count + i;
    if (rest < instances * BATCH) visible[round * VISIBLE_ROOM + rest] = uint2(0xFFFFFFFF);
    if (i != 0) return;
    draw.index_count = BATCH * 6;
    draw.instance_count = instances;
    draw.first_index = 0;
    draw.first_vertex = 0;
    draw.first_instance = round * VISIBLE_ROOM / BATCH;
    device CullGroups &next = groups[RING_LEVELS];
    next.groups[0] = (atomic_load_explicit(&next.count, memory_order_relaxed) + 63) / 64;
}

struct QuadCorner {
    float4 position [[position]];
    uint where [[flat]];
    uint quad [[flat]];
};

// The other two axes of a side.
static int2 side_axes(int axis) { return int2(axis == 0 ? 1 : 0, axis == 2 ? 1 : 2); }

// Where a corner of a rectangle is on the screen. `position` is relative to the camera.
static float4 clip_position(constant Frame &frame, float3 position, uint level) {
    constant Camera &camera = frame.camera;
    float w = dot(position, camera.forward.xyz);
    float2 on_screen = float2(dot(position, camera.right.xyz) / length_squared(camera.right.xyz),
                              dot(position, camera.up.xyz) / length_squared(camera.up.xyz));
    // The opposite of `pixel_uv`.
    on_screen += float2(-2.0, 2.0) * frame.jitter.xy / float2(frame.size) * w;
    return float4(on_screen, level_depth(frame, level), w);
}

vertex QuadCorner mesh_vertex(uint id [[vertex_id]], uint instance [[instance_id]],
                              const device uint2 *visible [[buffer(2)]],
                              constant Frame &frame [[buffer(3)]]) {
    QuadCorner out;
    uint2 entry = visible[instance * BATCH + (id >> 2)];
    out.where = entry.x;
    out.quad = entry.y;
    if (entry.x == 0xFFFFFFFF) {
        out.position = float4(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    uint level = entry.x >> 24 & 15;
    uint side = entry.x >> 28;
    bool is_water = side == WATER_SIDE_INDEX;
    int axis = is_water ? 1 : int(side >> 1);
    bool negative = !is_water && side & 1;
    int2 others = side_axes(axis);
    uint quad = entry.y;
    float2 corner = float2(id & 1, id >> 1 & 1);
    float2 from = float2(quad >> 3 & 7, quad >> 6 & 7);
    float2 size = float2(quad >> 9 & 7, quad >> 12 & 7) + 1.0;
    float3 at = float3(entry.x & 255, entry.x >> 8 & 255, entry.x >> 16 & 255) * 8.0;
    at[axis] += float(quad & 7) + (negative ? 0.0 : 1.0);
    at[others.x] += from.x + size.x * corner.x;
    at[others.y] += from.y + size.y * corner.y;

    constant Camera &camera = frame.camera;
    constant Ring &ring = frame.rings[level];
    float3 position = ring.low.xyz + at * float(1 << level) - camera.position.xyz;
    float depth = dot(position, camera.forward.xyz);
    // Rounding would leave gaps of single pixels where a corner touches an edge of its neighbor.
    float overlap = 0.04 * pixel_width(frame, max(depth, 0.0));
    position[others.x] += (corner.x * 2.0 - 1.0) * overlap;
    position[others.y] += (corner.y * 2.0 - 1.0) * overlap;
    out.position = clip_position(frame, position, level);
    return out;
}

// Finds out exactly what the pixel sees, packed as `Surface` describes.
fragment uint4 mesh_fragment(QuadCorner in [[stage_in]], const device uint *cells [[buffer(0)]],
                             const device Brick *bricks [[buffer(1)]],
                             constant Frame &frame [[buffer(3)]]) {
    int level = in.where >> 24 & 15;
    uint side = in.where >> 28;
    bool is_water = side == WATER_SIDE_INDEX;
    int axis = is_water ? 1 : int(side >> 1);
    bool negative = !is_water && side & 1;
    uint quad = in.quad;
    int3 cell = int3(in.where & 255, in.where >> 8 & 255, in.where >> 16 & 255);
    constant Ring &ring = frame.rings[level];
    float scale = float(1 << level);
    float3 eye = frame.camera.position.xyz;
    float3 d = view_ray(frame.camera, pixel_uv(uint2(in.position.xy), frame));
    float plane = ring.low[axis] +
                  float(cell[axis] * 8 + int(quad & 7) + (negative ? 0 : 1)) * scale - eye[axis];
    float t = plane / d[axis];
    int2 others = side_axes(axis);
    float3 at = (eye + d * t - ring.low.xyz) / scale - float3(cell * 8);
    int2 from = int2(quad >> 3 & 7, quad >> 6 & 7);
    int2 last = from + int2(quad >> 9 & 7, quad >> 12 & 7);
    int3 voxel;
    voxel[axis] = int(quad & 7);
    voxel[others.x] = clamp(int(floor(at[others.x])), from.x, last.x);
    voxel[others.y] = clamp(int(floor(at[others.y])), from.y, last.y);
    uint contents =
        cells[uint(ring.first.w) + cell.x + RING_CELLS * (cell.y + RING_CELLS * cell.z)];
    uint material = contents & 0xFFFF;
    if (!(contents & UNIFORM)) {
        material = brick_material(bricks[contents], voxel.x + 8 * (voxel.y + 8 * voxel.z));
    }
    uint face = is_water ? UP_FACE : side;
    return uint4(as_type<uint>(t), face | uint(level) << 4 | material << 8, 0, 0);
}

// Light is only found for some pixels. Copies what those see.
kernel void pick(constant uint &light_step [[buffer(0)]],
                 texture2d<uint, access::read> surfaces [[texture(0)]],
                 texture2d<uint, access::write> half_surfaces [[texture(1)]],
                 uint2 at [[thread_position_in_grid]]) {
    half_surfaces.write(surfaces.read(at * light_step), at);
}
