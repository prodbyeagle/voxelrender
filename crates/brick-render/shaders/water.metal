// Water. Its surface is flat for rays, at the height of the sea. Everything that moves is added per
// pixel: waves bend what is mirrored in it and what is seen through it.

constant int WATER_SIDE = 49; // As in `brick-world/src/water.rs`.
constant float REFRACTION = 1.0 / 1.33;
constant float WATER_MIRROR = 0.02; // Share of light it mirrors, seen from straight above.
// Close up, waves move in squares of this many tiny voxels of plants.
constant float WATER_PIXEL = 2.0;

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

// Light that waves gather into bright lines on the bed. About 1 on average.
static float caustics(texture2d<float, access::sample> picture, float2 at, float pixel,
                      constant Frame &frame) {
    float a = wave_layer(picture, 3, at, pixel, frame).z;
    float b = wave_layer(picture, 4, at, pixel, frame).z;
    // Both are 0 along winding lines.
    float bright = saturate(1.0 - 0.9 * abs(a + b * 0.7));
    bright *= bright;
    return mix(1.0, 0.78 + 1.2 * bright * bright, saturate(frame.wave_sizes[4].x * 40.0));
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
    float3 image = visible_sky(d, frame);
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

// The sun as it glitters on waves, whose slopes spread by `rough` around the normal.
static float3 glitter(float3 d, float3 n, float rough, constant Light &light) {
    float3 halfway = normalize(light.sun.xyz - d);
    if (halfway.y <= 0.0) return 0.0;
    float2 off = halfway.xz / halfway.y - n.xz / n.y;
    float spread = rough + 4e-4;
    float share = exp(-dot(off, off) / spread) / (4.0 * spread * pow(halfway.y, 4.0));
    share *= fresnel(dot(halfway, -d)) / max(-d.y, 0.08);
    return light.sunlight.rgb * min(share, 24.0);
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

// Everything about the surface of water at one pixel. `arriving` is the light that falls on it.
static float3 water_surface(World world, const device Material *materials,
                            const device packed_uint2 *map, constant Frame &frame,
                            texture2d<float, access::read> images,
                            texture2d<float, access::sample> picture, float3 position, float3 d,
                            float t, int level, float2 uv, float3 arriving) {
    constant Light &light = frame.light;
    float meters = voxel_meters(frame);
    WaterLook look = water_look(map, frame.rings[level], level, position);
    // A pixel covers this many voxels of the surface, which is much more at flat angles.
    float pixel = t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
    float smeared = pixel / sqrt(max(-d.y, 0.02));

    float3 gust = gust_at(picture, position.xz, smeared, frame);
    gust.x *= mix(0.45, 1.0, saturate(look.depth * 0.9)) * mix(0.75, 1.0, look.open);
    float open = look.open * saturate(look.depth * 0.5);
    float2 at = position.xz;
    float away = t * meters;
    if (away < 25.0) {
        // Waves hide what is behind them. One step towards their real surface is enough.
        float height =
            wave_layer(picture, 1, at + gust.yz, smeared, frame).z * open * frame.wave_sizes[1].y +
            wave_layer(picture, 2, at + gust.yz, smeared, frame).z * gust.x * frame.wave_sizes[2].y;
        at -= d.xz / max(-d.y, 0.12) * height;
        float cell = WATER_PIXEL / float(world.parts);
        float2 snapped = (floor(at / cell) + 0.5) * cell;
        at = mix(snapped, at, saturate(smeared / cell * 1.5 - 0.5));
    }
    Waves waves = waves_at(picture, at + gust.yz, smeared, gust.x, open, frame);
    float3 n = normalize(float3(-waves.slope.x, 1.0, -waves.slope.y));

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
    float facing = max(dot(n, -d), 0.0);
    float mirrored = fresnel(sqrt(facing * facing + waves.rough * 0.4));

    // What is below.
    float3 below = look.color * arriving * 0.75;
    float lit =
        smoothstep(0.35, 0.8,
                   luminance(arriving) /
                       max(luminance(light.sunlight.rgb) * sunlight_share(float3(0, 1, 0), frame) +
                               luminance(light.zenith.rgb) * 0.5,
                           1e-4));
    // Light shines through thin crests that are in front of the sun.
    float through = pow(saturate(dot(d.xz, light.sun.xz) * 0.5 + 0.5), 3.0) * saturate(waves.crest);
    below *= 1.0 + 1.2 * through * lit * saturate(length(waves.slope) * 4.0);
    float gap = INFINITY; // Meters of water before the bed.
    float reach = look.clarity * 2.4;
    // Where the map says that it is deep, nobody can see the bed. Far away, only that of the shore
    // is worth a look.
    float deepest = mix(reach, min(reach, 0.9), saturate(away / 25.0 - 0.6));
    // Where much is mirrored, what is below hardly shows.
    float shown = saturate((0.75 - mirrored) * 6.0) * saturate((1.0 - look.depth / deepest) * 4.0);
    if (shown > 0.0) {
        float3 bent = refract(d, normalize(float3(n.x, n.y * 1.4, n.z)), REFRACTION);
        float sure = max(look.depth * 0.6 / meters - 2.0, 0.0) / -bent.y;
        Hit bed = wade(world, level, leave(position, float3(0, -1, 0), level), bent, sure,
                       reach / meters);
        if (bed.material != 0) {
            gap = bed.t * meters;
            float deep = -bent.y * gap;
            float3 color = voxel_albedo(materials, bed.material, world, bed.level, bed.voxel);
            float3 down = clear_water(look, gap + deep / max(light.sun.y, 0.5));
            float side = bed.face == UP_FACE ? 1.0 : 0.6;
            float lines = 1.0;
            if (lit > 0.0 && away < 40.0 && down.g + down.b > 0.1) {
                float2 spot = position.xz + bent.xz * bed.t;
                float cell = WATER_PIXEL / float(world.parts);
                spot = (floor(spot / cell) + 0.5) * cell;
                lines = caustics(picture, spot, smeared, frame);
                lines = mix(1.0, lines, lit * saturate(deep * 5.0) * saturate(2.0 - away / 20.0));
            }
            below = mix(below, color * arriving * side * lines, down * shown);
        }
    }

    // Foam: where water meets land, washing back and forth, and on crests in strong wind.
    float breeze = saturate(frame.wave_sizes[2].x * 12.0);
    float wash = 0.5 + 0.5 * sin(frame.water.y + position.x * 0.07 + position.z * 0.05);
    float shore = 1.0 - saturate(gap / (0.08 + 0.17 * wash * breeze));
    float breaking = saturate(waves.crest - 0.45) * frame.water.z * open;
    float foam = smoothstep(0.0, 0.2, max(shore * 0.8, breaking * 1.15) - waves.bubbles) * 0.85;

    float3 color = mix(below, image.rgb, mirrored);
    color += glitter(d, n, waves.rough, light) * image.w * lit;
    color = mix(color, arriving * 0.8, foam);
    if (look.glow > 0.0) {
        // Tiny things in it light up where it moves.
        float sparks = foam * 1.2 + pow(saturate(waves.crest), 3.0) * 0.3;
        float3 hue = look.color / max3(look.color.r, look.color.g, look.color.b);
        color += mix(hue, float3(0.25, 0.9, 1.0), 0.5) * sparks * look.glow * light.glow.w;
    }
    return color;
}

// What the water does to everything seen by someone who is in it.
static float3 under_water(const device packed_uint2 *map, constant Frame &frame, float3 color,
                          texture2d<float, access::sample> picture, float3 d, float t, uint2 at) {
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
        pixel /= sqrt(d.y);
        float3 gust = gust_at(picture, spot, pixel, frame);
        Waves waves = waves_at(picture, spot + gust.yz, pixel, gust.x, look.open, frame);
        float3 n = normalize(float3(-waves.slope.x, 1.0, -waves.slope.y));
        float window = smoothstep(0.62, 0.72, dot(d, n));
        color = mix(murk * 1.25, color, window);
        color += light.sunlight.rgb * 0.5 *
                 pow(saturate(dot(refract(d, -n, 1.33), light.sun.xyz)), 40.0);
    } else if (d.y < 0.5 || t * meters < 30.0) {
        float3 spot = eye + d * t;
        float pixel = t * 2.0 * length(frame.camera.up.xyz) / float(frame.size.y);
        color *= mix(0.8, 0.5 + 0.7 * caustics(picture, spot.xz, pixel, frame),
                     saturate(light.sun.y * 2.0));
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
        // Blurred a little, as light spreads in water.
        shafts += max(caustics(picture, spot.xz * 0.6, 1.5, frame) - 0.8, 0.0);
    }
    murk += look.color * light.sunlight.rgb * shafts * 0.12 *
            (0.4 + pow(saturate(dot(d, -toward)), 3.0)) * saturate(light.sun.y * 3.0);
    // Eyes get used to it, so one sees further than from outside.
    return mix(murk, color, clear_water(look, end * meters * 0.35));
}
