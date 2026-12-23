// Water. Its surface is flat for rays, at the height of the sea. Everything that moves is added per
// pixel: waves are columns as wide as voxels, whose tops rise and fall below that surface. Water is
// meant to look built from blocks like everything else, not like a photo.

constant int WATER_SIDE = 49; // As in `brick-world/src/water.rs`.
constant float REFRACTION = 1.0 / 1.33;
constant float WATER_MIRROR = 0.02; // Share of light it mirrors, seen from straight above.
constant float MOST_MIRRORED = 0.5; // The same from the flattest angle. Real water goes up to 1.
// Ripples narrower than about this many voxels are left out, as they would look like noise.
constant float WATER_CALM = 4.0;
// How many times wider than the ripples above them the lines of light on the bed are.
constant float LINES_WIDER = 2.0;

struct WaterLook {
    float3 color;  // Of deep water.
    float clarity; // In meters.
    float depth;   // In meters, smooth but rough.
    float open;    // How much room waves have: 0 in narrow rivers, 1 at sea.
    float glow;
};

// Reads the map of a ring, see `brick-world/src/water.rs`.
static WaterLook water_look(const device packed_uint2 *map, constant Ring &ring, int level,
                            float3 position) {
    float2 at =
        (position.xz - ring.low.xz) * float(WATER_SIDE - 1) / float(RING_CELLS * 8 << level);
    at = clamp(at, 0.0, float(WATER_SIDE - 1) - 1e-3);
    int2 corner = int2(at);
    float2 f = at - float2(corner);
    map += ring.end.w * WATER_SIDE * WATER_SIDE + corner.x + corner.y * WATER_SIDE;
    uint2 a = map[0], b = map[1], c = map[WATER_SIDE], d = map[WATER_SIDE + 1];
    float4 color = mix(mix(unpack_unorm4x8_to_float(a.x), unpack_unorm4x8_to_float(b.x), f.x),
                       mix(unpack_unorm4x8_to_float(c.x), unpack_unorm4x8_to_float(d.x), f.x), f.y);
    float4 rest = mix(mix(unpack_unorm4x8_to_float(a.y), unpack_unorm4x8_to_float(b.y), f.x),
                      mix(unpack_unorm4x8_to_float(c.y), unpack_unorm4x8_to_float(d.y), f.x), f.y);
    return {color.rgb * color.rgb, color.w * color.w * 8.0, rest.x * rest.x * 8.0, rest.y, rest.z};
}

struct Waves {
    float2 slope;
    float height;  // In voxels.
    float rough;   // Mean square slope of what is too small to see.
    float crest;   // About 1 where the tips of waves are.
    float bubbles; // A fine pattern from 0 to 1.
};

// Looks up one layer of waves, at a place in voxels from the base: the slopes, the height and the
// typical slope. All of them are 1 for typical waves. Everything that moves on water comes from
// this one picture, as a look at it costs next to nothing.
static float4 wave_layer(texture2d<float, access::sample> picture, int i, float2 at, float pixel,
                         constant Frame &frame) {
    constexpr sampler tiles(filter::linear, mip_filter::linear, address::repeat);
    float4 place = frame.wave_places[i];
    float2 uv = float2(dot(at, place.xy), dot(at, float2(-place.y, place.x))) + place.zw;
    float detail = log2(pixel + 1e-3) + frame.wave_sizes[i].z;
    float4 wave = picture.sample(tiles, uv, level(detail)) * 4.0;
    // Back from the picture's direction to that of the world.
    float2 along = place.xy * frame.wave_sizes[i].w;
    wave.xy = wave.x * along + wave.y * float2(-along.y, along.x);
    return wave;
}

// Gusts ruffle the water in patches: their strength, and by how much they bend the rows of waves,
// in voxels.
static float3 gust_at(texture2d<float, access::sample> picture, float2 at, float pixel,
                      constant Frame &frame) {
    float4 wide = wave_layer(picture, 0, at, pixel, frame);
    return float3(clamp(1.0 + 0.45 * wide.z, 0.45, 1.8), wide.xy * 0.4 / voxel_meters(frame));
}

// Adds up the layers of waves at a place. What is finer than `pixel` voxels only makes it rougher.
// `open` is for the long waves, and gusts are for the short ones.
static Waves waves_at(texture2d<float, access::sample> picture, float2 at, float pixel, float gust,
                      float open, constant Frame &frame) {
    Waves sum = {float2(0.0), 0.0, 0.0, 0.0, 0.0};
    float typical = 0.0;
    for (int i = 1; i < LAYERS; i++) {
        float4 wave = wave_layer(picture, i, at, pixel, frame);
        float strength = i == 1 ? open : gust;
        float steep = frame.wave_sizes[i].x * strength;
        float tall = frame.wave_sizes[i].y * strength;
        sum.slope += wave.xy * steep;
        sum.height += wave.z * tall;
        sum.rough += max(wave.w * wave.w - dot(wave.xy, wave.xy), 0.0) * steep * steep;
        typical += tall * tall;
        if (i >= LAYERS - 2) sum.bubbles += wave.z;
    }
    sum.rough += dot(sum.slope, sum.slope) * 0.04;
    sum.crest = sum.height / max(sqrt(typical) * 2.0, 1e-4);
    sum.bubbles = saturate(0.5 + 0.34 * sum.bubbles);
    return sum;
}

// Width in voxels of the squares that water is drawn in: one voxel, and more where those would be
// smaller than a pixel. `pixel` is how much of the surface one covers.
static float water_cell(float pixel) {
    return exp2(clamp(ceil(log2(pixel * 2.0 + 1e-3)), 0.0, 6.0));
}

static float2 cell_middle(float2 at, float cell) { return (floor(at / cell) + 0.5) * cell; }

// Light that waves gather into bright lines on the bed, in three shades. About 1 on average. `at` is
// a place on the surface, and `cell` how much of it is to get the same shade.
static float caustics(texture2d<float, access::sample> picture, float2 at, float cell,
                      constant Frame &frame) {
    float a = wave_layer(picture, 3, at / LINES_WIDER, cell / LINES_WIDER, frame).z;
    float b = wave_layer(picture, 4, at / LINES_WIDER, cell / LINES_WIDER, frame).z;
    // Both are 0 along winding lines.
    float off = abs(a + b * 0.7);
    float lines = 0.8 + 0.25 * smoothstep(0.5, 0.45, off) + 0.65 * smoothstep(0.22, 0.17, off);
    return mix(1.0, lines, saturate(frame.wave_sizes[4].x * 40.0));
}

// The same for the voxel of the bed below the surface at `position`, which faces along `n`. All of
// its side gets one shade, and the lines go where the sun's light does.
static float bed_caustics(texture2d<float, access::sample> picture, float3 position, float3 n,
                          float cell, constant Frame &frame) {
    float3 middle = (floor((position - n * 0.5) / cell) + 0.5) * cell;
    float3 toward = refract(-frame.light.sun.xyz, float3(0, 1, 0), REFRACTION);
    float deep = -(middle.y + float(frame.base.y));
    return caustics(picture, middle.xz + toward.xz / min(toward.y, -0.3) * deep, cell, frame);
}

// The sky that is mirrored in water where nothing better is known.
static float3 plain_sky(float3 d, constant Frame &frame) {
    d.y = abs(d.y);
    return air_color(normalize(d), frame.light);
}

// What a surface that mirrors shows, for every pixel of the light. w is 1 where that is the world,
// and 2 where it is the sky.
static float4 mirrored_image(Cache cache, World world, const device Material *materials,
                             const device uchar *cloud_pattern, constant Frame &frame, float3 from,
                             float3 d, int level) {
    constant Light &light = frame.light;
    if (frame.mode != MODE_SIMPLE) {
        Hit hit = trace(world, from, d, 0.0, INFINITY, level, COARSEN * 2.0);
        if (hit.material != 0) {
            float3 image;
            if (!cached_radiance(cache, world, materials, hit, light, 1.0, image)) {
                // Never seen before, as the back of something. Guess what light it gets.
                float3 n = face_normal(hit.face);
                float3 arriving =
                    ambient(n, light) + light.sunlight.rgb * 0.4 * max(dot(n, light.sun.xyz), 0.0);
                image += voxel_albedo(materials, hit.material, world, hit.level, hit.voxel) *
                         arriving * 0.7;
            }
            return float4(mix(air_color(d, light), image, clear_air(from, d, hit.t, frame)), 1.0);
        }
    }
    // The sun is drawn as the same square pixels as in the sky, so that its mirror image looks the
    // same at every height.
    float3 image = visible_sky(d, frame) + sun_disk(d, frame);
    image =
        mix(air_color(d, light), image, clear_air(from, d, 5e3 / voxel_meters(frame), frame, true));
    float far = INFINITY;
    float4 cloud = clouds(from, d, far, frame, cloud_pattern);
    return float4(mix(image, cloud.rgb, cloud.a), 2.0);
}

// Blends the pixels of `mirrored_image` around a spot on the screen, leaving out those that do not
// mirror anything. Returns the share of the sky in w, or -1 if there is nothing.
static float4 read_mirror(texture2d<float, access::read> images, float2 uv, constant Frame &frame) {
    float2 at = (uv * float2(frame.size) - 0.5 - frame.jitter.xy) / float(frame.light_step);
    int2 last = int2(images.get_width(), images.get_height()) - 1;
    at = clamp(at, 0.0, float2(last));
    int2 corner = int2(at);
    float2 f = at - float2(corner);
    float4 sum = 0.0;
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 side = int2(i & 1, i >> 1);
        float4 image = images.read(uint2(min(corner + side, last)));
        float2 near = select(1.0 - f, f, side == 1);
        float weight = image.w > 0.0 ? near.x * near.y + 1e-4 : 0.0;
        sum += float4(image.rgb, image.w - 1.0) * weight;
        total += weight;
    }
    return total > 0.0 ? sum / total : float4(-1.0);
}

static float fresnel(float facing) {
    return WATER_MIRROR + (1.0 - WATER_MIRROR) * pow(1.0 - saturate(facing), 4.2);
}

// How much of each color gets through water over a distance in meters. The colors that make up the
// water's own get further.
static float3 clear_water(WaterLook look, float meters) {
    float3 hue = look.color / max3(look.color.r, look.color.g, look.color.b);
    return exp(-meters / look.clarity * (2.6 - 1.7 * hue));
}

// The sun as it glitters on waves, whose slopes spread by `rough` around the normal. A square either
// lights up or does not. `tilt` is how each leans on its own, so that they twinkle one by one.
static float3 glitter(float3 d, float3 n, float2 tilt, float rough, constant Light &light) {
    float3 halfway = normalize(light.sun.xyz - d);
    if (halfway.y <= 0.0) return 0.0;
    float2 off = halfway.xz / halfway.y - n.xz / n.y + tilt;
    float spread = rough + 4e-4;
    float share = exp(-dot(off, off) / spread) / (4.0 * spread * pow(halfway.y, 4.0));
    share *= fresnel(dot(halfway, -d)) / max(-d.y, 0.08);
    return light.sunlight.rgb *
           (0.25 * smoothstep(0.1, 0.16, share) + 0.9 * smoothstep(0.7, 0.9, share));
}

// Finds the bed below the surface, for rays that go down. Does the same as `trace`, but knows that
// there are no holes in the bed. It then only has to look once per layer of voxels, which takes a
// fraction of the time. `reach` is in world voxels. `t` is how far there surely is water. If that was
// wrong, it starts over.
static Hit wade(World world, int level, float3 from, float3 d, float t, float reach) {
    constant Ring &ring = world.rings[level];
    Hit miss = {INFINITY, 0, 0, 0, int3(0), 0};
    float scale = 1.0 / float(1 << level);
    float3 o = (from - ring.low.xyz) * scale;
    d = select(d, float3(1e-8), abs(d) < 1e-8) * scale;
    float3 inverse = 1.0 / d;
    int3 ahead = int3(d > 0.0);
    int3 first = ring.first.xyz * 8;
    int3 end = ring.end.xyz * 8;
    int3 voxel = int3(floor(o + d * t));
    int3 cell = -1;
    uint contents = 0;
    bool starts = t > 0.0;
    for (int i = 0; i < 64; i++) {
        if (any(voxel >> 3 != cell)) {
            if (any(voxel < first) || any(voxel >= end)) return miss;
            cell = voxel >> 3;
            contents = read_cell(world, level, cell);
        }
        uint material = contents & 0xFFFF;
        uint3 in = uint3(voxel & 7);
        if (!(contents & UNIFORM)) {
            material = brick_material(world.bricks[contents], in.x + 8 * (in.y + 8 * in.z));
        } else if (contents >> 30 == 3) {
            return miss;
        }
        if (material != WATER) {
            if (starts) {
                starts = false;
                t = 0.0;
                voxel = int3(floor(o));
                continue;
            }
            // Came through the side of a step in the bed if there is more of it right above.
            float3 sides = (float3(voxel + 1 - ahead) - o) * inverse;
            float side = max(sides.x, sides.z);
            uint face = UP_FACE;
            if (side > t - abs(inverse.y) && side < t && !(contents & UNIFORM) && in.y < 7) {
                uint above =
                    brick_material(world.bricks[contents], in.x + 8 * (in.y + 1 + 8 * in.z));
                if (above != WATER) {
                    t = side;
                    voxel.y++;
                    material = above;
                    int axis = sides.x > sides.z ? 0 : 2;
                    face = uint(axis * 2 + ahead[axis]);
                }
            }
            return {t, material, face, level, voxel, 0};
        }
        starts = false;
        // On to the next layer, or below all of a cell that is full of water.
        int layer = contents & UNIFORM ? voxel.y & ~7 : voxel.y;
        t = (float(layer) - o.y) * inverse.y;
        if (t > reach) return miss;
        voxel = int3(floor(o + d * t));
        voxel.y = layer - 1;
    }
    return miss;
}

static uint material_at(World world, int level, int3 voxel) {
    constant Ring &ring = world.rings[level];
    if (any(voxel < ring.first.xyz * 8) || any(voxel >= ring.end.xyz * 8)) return WATER;
    uint contents = read_cell(world, level, voxel >> 3);
    if (contents & UNIFORM) return contents >> 30 == 3 ? 0 : contents & 0xFFFF;
    uint3 in = uint3(voxel & 7);
    return brick_material(world.bricks[contents], in.x + 8 * (in.y + 8 * in.z));
}

// Waves are drawn as columns of water, one per voxel, whose tops rise and fall below the still
// surface. Around the camera, a map holds for each: how far its top is below the surface in voxels,
// how near it is to a crest from about -1 to 1, and how far it is from land in voxels. It is made
// once per frame, so that pixels only look it up, and all of them agree on each column.
constant int WATER_MAP_SIDE = 768; // As in `src/lib.rs`.
constant int SHORE_REACH = 5;      // Further from land than this counts as open water.
constant float WAVE_STEP = 0.5;    // Tops rise and fall in steps of this many voxels.
constant int MOST_COLUMNS = 24;    // A ray takes no more steps than this.
constant float MOST_WAVE = 5.0;    // The deepest a top goes, in voxels.

static int2 water_map_origin(constant Frame &frame) {
    return int2(floor(frame.camera.position.xz)) - WATER_MAP_SIDE / 2;
}

// How high waves are drawn, in voxels from crest to trough, wherever there is room for them. Real
// ones in a breeze are lower than a voxel and would not show.
static float wave_columns(constant Frame &frame) {
    float typical = 0.0;
    for (int i = 1; i < LAYERS; i++) typical += frame.wave_sizes[i].y * frame.wave_sizes[i].y;
    return min(8.0 * sqrt(typical), MOST_WAVE);
}

// First, where there is land at the height of the sea.
kernel void shore_land(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       constant Frame &frame [[buffer(2)]],
                       texture2d<float, access::write> land [[texture(0)]],
                       uint2 at [[thread_position_in_grid]]) {
    World world = world_of(cells, bricks, nullptr, frame);
    int2 place = water_map_origin(frame) + int2(at);
    int3 voxel = int3(place.x, -frame.base.y - 1, place.y) - int3(round(world.rings[0].low.xyz));
    land.write(float4(material_at(world, 0, voxel) != WATER ? 1.0 : 0.0), at);
}

// Then, for every place, how far it is along x to land.
kernel void shore_rows(texture2d<float, access::read> land [[texture(0)]],
                       texture2d<float, access::write> rows [[texture(1)]],
                       uint2 at [[thread_position_in_grid]]) {
    float nearest = float(SHORE_REACH + 1);
    for (int x = 0; x <= SHORE_REACH; x++) {
        uint2 left = uint2(max(int(at.x) - x, 0), at.y);
        uint2 right = uint2(min(int(at.x) + x, WATER_MAP_SIDE - 1), at.y);
        if (land.read(left).r > 0.5 || land.read(right).r > 0.5) {
            nearest = float(x);
            break;
        }
    }
    rows.write(float4(nearest / float(SHORE_REACH + 1)), at);
}

// Then the rest of the map.
kernel void water_columns(const device packed_uint2 *map [[buffer(0)]],
                          constant Frame &frame [[buffer(1)]],
                          texture2d<float, access::read> rows [[texture(0)]],
                          texture2d<float, access::sample> picture [[texture(1)]],
                          texture2d<float, access::write> columns [[texture(2)]],
                          uint2 at [[thread_position_in_grid]]) {
    float shore = float(SHORE_REACH + 1);
    for (int z = -SHORE_REACH; z <= SHORE_REACH; z++) {
        int2 tap = int2(at) + int2(0, z);
        if (tap.y < 0 || tap.y >= WATER_MAP_SIDE) continue;
        float x = rows.read(uint2(tap)).r * float(SHORE_REACH + 1);
        if (x <= float(SHORE_REACH)) shore = min(shore, length(float2(x, z)));
    }
    float2 middle = float2(water_map_origin(frame) + int2(at)) + 0.5;
    WaterLook look =
        water_look(map, frame.rings[0], 0, float3(middle.x, -float(frame.base.y), middle.y));
    float open = look.open * saturate(look.depth * 0.5);
    float calmer = mix(0.45, 1.0, saturate(look.depth * 0.9)) * mix(0.75, 1.0, look.open);
    float3 gust = gust_at(picture, middle, 1.0, frame);
    // Waves sink to nothing near land, where water is shallow, and towards the edge of the map.
    float edge = length(middle - frame.camera.position.xz) / float(WATER_MAP_SIDE / 2);
    float amplitude = wave_columns(frame) * mix(0.5, 1.0, look.open) * saturate(look.depth * 1.5) *
                      saturate((shore - 1.0) / 3.0) * saturate((1.0 - edge) * 4.0);
    // The finest layer of waves is left out. It would only make the tops noisy.
    float height = 0.0;
    float typical = 0.0;
    for (int i = 1; i < LAYERS - 1; i++) {
        float tall = frame.wave_sizes[i].y * (i == 1 ? open : gust.x * calmer);
        height += wave_layer(picture, i, middle + gust.yz, WATER_CALM, frame).z * tall;
        typical += tall * tall;
    }
    float crest = height / max(sqrt(typical) * 2.0, 1e-4);
    // In steps, so that waves are terraces and not a grid of columns that all differ a little.
    float depth = amplitude * saturate(0.5 - 0.75 * crest);
    float top = -floor(depth / WAVE_STEP + 0.5) * WAVE_STEP;
    columns.write(float4(top, crest, shore, 0.0), at);
}

// What the map says about the column that `at` is in.
// Without water nearby, there is no map.
static float3 column_at(texture2d<float, access::read> columns, float2 at, constant Frame &frame) {
    int2 texel = int2(floor(at)) - water_map_origin(frame);
    bool outside = any(texel < 0) || any(texel >= WATER_MAP_SIDE) || frame.water.w == 0.0;
    if (outside) return float3(0.0, 0.0, SHORE_REACH + 1);
    return columns.read(uint2(texel)).xyz;
}

// Tops of 4×4 columns are packed into one texel, 4 bits each in steps, which rays read far less
// often than one per column.
constant int TOP_BLOCK = 4; // As in `src/lib.rs`. `top_at` relies on it.

kernel void pack_tops(texture2d<float, access::read> columns [[texture(0)]],
                      texture2d<uint, access::write> tops [[texture(1)]],
                      texture2d<float, access::write> highest [[texture(2)]],
                      uint2 at [[thread_position_in_grid]]) {
    uint2 packed = 0;
    uint least = 15;
    for (int i = 0; i < TOP_BLOCK * TOP_BLOCK; i++) {
        uint2 texel = at * TOP_BLOCK + uint2(i % TOP_BLOCK, i / TOP_BLOCK);
        uint steps = min(uint(round(-columns.read(texel).r / WAVE_STEP)), 15u);
        packed[i / 8] |= steps << (4 * (i % 8));
        least = min(least, steps);
    }
    tops.write(uint4(packed, 0, 0), at);
    highest.write(float4(float(least) / 15.0), at);
}

// Remembers the last block of tops that was read, and the highest of them.
struct TopReader {
    int2 block;
    uint2 packed;
    float highest;
};

// The top of the column at `texel` of the map. 4×4 blocks make the arithmetic shifts and masks.
static float top_at(texture2d<uint, access::read> tops, texture2d<float, access::read> highest,
                    thread TopReader &reader, int2 texel) {
    if (any(uint2(texel) >= uint(WATER_MAP_SIDE))) {
        reader.block = int2(-1);
        reader.highest = 0.0;
        return 0.0;
    }
    int2 block = texel >> 2;
    if (any(block != reader.block)) {
        reader.block = block;
        reader.packed = tops.read(uint2(block)).xy;
        reader.highest = -round(highest.read(uint2(block)).r * 15.0) * WAVE_STEP;
    }
    uint i = uint(texel.x & 3) | uint(texel.y & 3) << 2;
    return -float(reader.packed[i >> 3] >> (4 * (i & 7)) & 15u) * WAVE_STEP;
}

// Follows a ray from the still surface down to the first column of water that it hits. Returns how
// far it goes, and the side it hits: 0 for the top, and 1 to 4 for those facing +x, -x, +z and -z.
// Where the ray stays above all of a block, it skips that at once. Far away, where squares are
// wider than a voxel, the sides of columns would be too small on the screen, and only tops count.
static float2 find_column(texture2d<uint, access::read> tops,
                          texture2d<float, access::read> highest, float3 position, float3 d,
                          float cell, constant Frame &frame) {
    TopReader reader = {int2(-1), uint2(0), 0.0};
    int2 origin = water_map_origin(frame);
    if (cell > 1.0) {
        int2 middle = int2(floor(cell_middle(position.xz, cell))) - origin;
        return float2(top_at(tops, highest, reader, middle) / min(d.y, -1e-3), 0.0);
    }
    // In the map's voxels from here on.
    float2 start = position.xz - float2(origin);
    float2 flat = select(d.xz, float2(1e-6), abs(d.xz) < 1e-6);
    float2 ahead = sign(flat);
    float2 beyond = max(ahead, 0.0);
    float2 across = 1.0 / abs(flat);
    float down = min(d.y, -1e-3);
    int2 square = int2(floor(start));
    float top = top_at(tops, highest, reader, square);
    float2 next = (float2(square) + beyond - start) / flat;
    for (int i = 0; i < MOST_COLUMNS; i++) {
        // Its top is within this column.
        if (down * min(next.x, next.y) <= top) break;
        int2 block = square >> 2;
        float2 block_next = (float2(block * TOP_BLOCK) + beyond * float(TOP_BLOCK) - start) / flat;
        float leaves = min(block_next.x, block_next.y);
        int axis = next.x < next.y ? 0 : 1;
        float s;
        if (down * leaves > reader.highest) {
            // Above all of the block.
            axis = block_next.x < block_next.y ? 0 : 1;
            s = leaves;
            square = int2(floor(start + flat * s));
            square[axis] = block[axis] * TOP_BLOCK + (ahead[axis] > 0.0 ? TOP_BLOCK : -1);
            next = (float2(square) + beyond - start) / flat;
        } else {
            s = min(next.x, next.y);
            square[axis] += int(ahead[axis]);
            next[axis] += across[axis];
        }
        top = top_at(tops, highest, reader, square);
        // Below the top of the next one: the side that faces back is in the way.
        if (down * s <= top) return float2(s, 1.0 + float(axis * 2) + float(ahead[axis] > 0.0));
    }
    return float2(top / down, 0.0);
}

static float3 column_side(float side) {
    float3 n = float3(0, 1, 0);
    if (side > 0.5) {
        int i = int(side + 0.5) - 1;
        n = 0.0;
        n[i < 2 ? 0 : 2] = i % 2 == 0 ? 1.0 : -1.0;
    }
    return n;
}

// How many voxels of the surface a pixel covers along its length, which is much more at flat angles.
static float surface_smear(constant Frame &frame, float3 d, float t) {
    float pixel = t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
    return pixel / sqrt(max(-d.y, 0.02));
}

// The still surface is flat, so even a guess of how far it is can be made exact.
static float water_distance(constant Frame &frame, float3 d, float t) {
    float flat = -(frame.camera.position.y + float(frame.base.y)) / d.y;
    return abs(flat - t) < 0.25 * t ? flat : t;
}

constant float HIT_SIDE = 4096.0;

static float2 unpack_hit(float packed) {
    float side = floor(packed / HIT_SIDE);
    return float2(packed - side * HIT_SIDE, side);
}

// Finds the column that each pixel of water sees, before `compose`, which is large enough as it is.
kernel void find_waves(constant Frame &frame [[buffer(0)]],
                       texture2d<uint, access::read> surfaces [[texture(0)]],
                       texture2d<uint, access::read> tops [[texture(1)]],
                       texture2d<float, access::read> highest [[texture(2)]],
                       texture2d<float, access::write> hits [[texture(3)]],
                       uint2 at [[thread_position_in_grid]]) {
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material != WATER || surface.face != UP_FACE) return;
    float3 d = view_ray(frame.camera, pixel_uv(at, frame));
    float t = water_distance(frame, d, surface.t);
    float3 position = frame.camera.position.xyz + d * t;
    float cell = water_cell(surface_smear(frame, d, t));
    // How far, and which side, in one number, as this is written for many pixels.
    float2 hit = find_column(tops, highest, position, d, cell, frame);
    hits.write(float4(hit.y * HIT_SIDE + min(hit.x, HIT_SIDE - 1.0)), at);
}

// Everything about the surface of water at one pixel. `arriving` is the light that falls on it. `t`
// moves to where the ray meets a wave.
static float3 water_surface(World world, const device Material *materials,
                            const device packed_uint2 *map, constant Frame &frame,
                            texture2d<float, access::read> images,
                            texture2d<float, access::sample> picture,
                            texture2d<float, access::read> columns, float2 hit, float3 position,
                            float3 d, thread float &t, int level, float2 uv, float3 arriving) {
    constant Light &light = frame.light;
    float meters = voxel_meters(frame);
    WaterLook look = water_look(map, frame.rings[level], level, position);
    float smeared = surface_smear(frame, d, t);

    float cell = water_cell(smeared);
    float open = look.open * saturate(look.depth * 0.5);
    float away = t * meters;
    float breeze = saturate(frame.wave_sizes[2].x * 12.0);

    float shore = column_at(columns, position.xz, frame).z;
    // Where the ray meets a column, found by `find_waves`.
    position += d * hit.x;
    t += hit.x;
    bool is_side = hit.y > 0.5;
    float3 side = column_side(hit.y);
    float2 at = cell_middle(position.xz - side.xz * 0.01, cell);
    float crest = column_at(columns, at, frame).y;

    // Tops lean a little with the long waves, which bends what they mirror.
    float2 slope =
        wave_layer(picture, 1, position.xz, smeared, frame).xy * open * frame.wave_sizes[1].x +
        wave_layer(picture, 2, position.xz, smeared, frame).xy * frame.wave_sizes[2].x;
    float3 n = is_side ? side : normalize(float3(-slope.x * 0.6, 1.0, -slope.y * 0.6));
    float rough = 0.002 + dot(slope, slope) * 0.05;

    // What is mirrored. A still surface would show it at this pixel, and one that is tilted shows
    // what is at another one.
    float3 bounced = reflect(d, n);
    bounced.y = max(bounced.y, 0.01);
    float4 image = read_mirror(
        images, project(frame.camera, frame.camera.position.xyz + bounced * float3(1, -1, 1)),
        frame);
    if (image.w < 0.0) image = read_mirror(images, uv, frame);
    if (image.w < 0.0) image = float4(plain_sky(bounced, frame), 1.0);
    // Seen from a flat angle, one only sees the sides of waves that face the viewer.
    // Sides of waves are low and see much the same as the tops, a little less mirrored, so that waves
    // show as steps and not as lines drawn on the water.
    float facing = max(dot(is_side ? float3(0, 1, 0) : n, -d), 0.0);
    float mirrored = fresnel(sqrt(facing * facing + rough * 0.4)) * MOST_MIRRORED;
    if (is_side) mirrored *= 0.6;

    // What is below.
    float3 below = look.color * arriving * 0.85;
    float lit =
        smoothstep(0.35, 0.8,
                   luminance(arriving) /
                       max(luminance(light.sunlight.rgb) * sunlight_share(float3(0, 1, 0), frame) +
                               luminance(light.zenith.rgb) * 0.5,
                           1e-4));
    // Light shines through crests and the sides of waves.
    below *= is_side ? 0.92 : 1.0 + 0.1 * saturate(crest) * breeze;
    float deep = INFINITY; // Meters of water above the bed.
    float reach = look.clarity * 2.4;
    // Where the map says that it is deep, nobody can see the bed. Far away, only that of the shore
    // is worth a look.
    float deepest = mix(reach, min(reach, 0.9), saturate(away / 25.0 - 0.6));
    // Where much is mirrored, what is below hardly shows.
    float shown = saturate((0.75 - mirrored) * 6.0) * saturate((1.0 - look.depth / deepest) * 4.0);
    if (shown > 0.0) {
        // Through the sides of waves, too, as if through a top: they are low.
        float3 bent = refract(d, is_side ? float3(0, 1, 0) : normalize(float3(n.x, n.y * 4.0, n.z)),
                              REFRACTION);
        float sure = max(look.depth * 0.6 / meters - 2.0, 0.0) / -bent.y;
        Hit bed = wade(world, level, leave(position, -n, level), bent, sure, reach / meters);
        if (bed.material != 0) {
            deep = -bent.y * bed.t * meters;
            float3 color = voxel_albedo(materials, bed.material, world, bed.level, bed.voxel);
            // By depth alone, so that every step of the bed has its own shade.
            float3 down = clear_water(look, deep * (1.3 + 1.0 / max(light.sun.y, 0.5)));
            float side = bed.face == UP_FACE ? 1.0 : 0.6;
            float lines = 1.0;
            if (lit > 0.0 && away < 60.0 && down.g + down.b > 0.1) {
                lines = bed_caustics(picture, position + bent * bed.t, face_normal(bed.face), cell,
                                     frame);
                lines = mix(1.0, lines, lit * saturate(deep * 8.0) * saturate(3.0 - away / 20.0));
            }
            below = mix(below, color * arriving * side * lines, down * shown);
        }
    }

    // Foam: a seam along the shore that waves push up and pull back, and on crests in strong wind.
    float wash = 0.5 + 0.5 * sin(frame.water.y + at.x * 0.07 + at.y * 0.05);
    float bubbles = saturate(0.5 + 0.3 * wave_layer(picture, 4, at * 2.0, cell * 2.0, frame).z);
    float pushed = (1.2 + 2.6 * wash) * mix(0.4, 1.0, breeze) * saturate(breeze * 4.0);
    float near = min(shore, deep / meters * 1.5);
    float foam = step(near - 0.5 + 1.5 * bubbles, pushed);
    float breaking = saturate(crest - 0.45) * frame.water.z * open;
    foam = max(foam, step(bubbles, breaking * 2.0) * float(!is_side));

    float3 color = mix(below, image.rgb, mirrored);
    // Which squares glitter changes whenever their column moves a step, so that it travels with waves.
    int2 square = int2(floor(at / cell)) + frame.base.xz / int(cell);
    uint seed = hash(int3(square, int(cell) + int(round(hit.x * d.y / WAVE_STEP)) * 64));
    pcg(seed);
    float2 tilt = float2(random(seed), random(seed)) - 0.5;
    // As seen from the middle of the column, so that it lights up as a whole.
    float3 toward_middle = normalize(float3(at.x, position.y, at.y) - frame.camera.position.xyz);
    color += glitter(toward_middle, float3(0, 1, 0), tilt * 0.4 * breeze, rough * 0.25, light) *
             image.w * lit * float(!is_side);
    color = mix(color, arriving * 0.85, foam * 0.9);
    if (look.glow > 0.0) {
        // Tiny things in it light up where it moves.
        float sparks = foam * 1.2 + pow(saturate(crest), 3.0) * 0.3;
        float3 hue = look.color / max3(look.color.r, look.color.g, look.color.b);
        color += mix(hue, float3(0.25, 0.9, 1.0), 0.5) * sparks * look.glow * light.glow.w;
    }
    return color;
}

// What the water does to everything seen by someone who is in it.
static float3 under_water(const device packed_uint2 *map, constant Frame &frame, float3 color,
                          texture2d<float, access::sample> picture, float3 d, float3 n, float t,
                          uint2 at) {
    constant Light &light = frame.light;
    float3 eye = frame.camera.position.xyz;
    float meters = voxel_meters(frame);
    WaterLook look = water_look(map, frame.rings[0], 0, eye);
    float deep = max(-(eye.y + float(frame.base.y)), 0.0);
    float3 arriving =
        ambient(float3(0, 1, 0), light) + light.sunlight.rgb * max(light.sun.y, 0.0) * 0.6;
    float3 murk =
        look.color * arriving * (0.36 + 0.2 * d.y) * exp(-deep * meters * 0.25 / look.clarity);
    float end = t;
    float out = d.y > 0.0 ? deep / d.y : INFINITY;
    if (out < t) {
        end = out;
        // Only a round window straight above shows the world outside. Around it, the surface mirrors
        // the water.
        float2 spot = eye.xz + d.xz * out;
        float pixel = out * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
        float cell = water_cell(pixel / sqrt(d.y));
        spot = cell_middle(spot, cell);
        d = normalize(float3(spot.x - eye.x, deep, spot.y - eye.z));
        float3 gust = gust_at(picture, spot, cell, frame);
        Waves waves =
            waves_at(picture, spot + gust.yz, max(cell, WATER_CALM), gust.x, look.open, frame);
        n = normalize(float3(-waves.slope.x, 1.0, -waves.slope.y));
        float window = smoothstep(0.65, 0.68, dot(d, n));
        color = mix(murk * (1.35 + 0.3 * saturate(waves.crest)), color, window);
        float sun = saturate(dot(refract(d, -n, 1.33), light.sun.xyz));
        color += light.sunlight.rgb * 0.4 * smoothstep(0.95, 0.96, sun);
    } else if (d.y < 0.5 || t * meters < 30.0) {
        float3 spot = eye + d * t;
        float pixel = t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
        float lines = bed_caustics(picture, spot, n, water_cell(pixel), frame);
        color *= mix(0.8, 0.1 + lines, saturate(light.sun.y * 2.0));
    }
    // Shafts of light, where the waves gather it.
    float3 toward = refract(-light.sun.xyz, float3(0, 1, 0), REFRACTION);
    float shafts = 0.0;
    float step = min(end * meters, 2.5 * look.clarity) / 5.0;
    uint seed = at.x + at.y * 8192u + frame.index * 0x9E3779B9u;
    pcg(seed);
    float start = random(seed);
    for (int i = 0; i < 5; i++) {
        float3 spot = eye + d * ((float(i) + start) * step / meters);
        float height = -(spot.y + float(frame.base.y));
        spot -= toward * (height / min(toward.y, -0.3)) * -1.0;
        // Square like everything else, and wider than the lines on the bed, as light spreads.
        shafts += max(caustics(picture, cell_middle(spot.xz, 2.0), 2.0, frame) - 0.8, 0.0);
    }
    murk += look.color * light.sunlight.rgb * shafts * 0.12 *
            (0.4 + pow(saturate(dot(d, -toward)), 3.0)) * saturate(light.sun.y * 3.0);
    // Eyes get used to it, so one sees further than from outside.
    return mix(murk, color, clear_water(look, end * meters * 0.35));
}
