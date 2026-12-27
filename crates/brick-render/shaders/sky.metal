// Everything above the ground: the sun and the moon, stars, blocky clouds, and fog.

constant float CLOUD_BOTTOM = 180.0; // In meters above the sea.
constant float CLOUD_TOP = 185.6;
constant float CLOUD_CELL = 11.2; // Width of one block of a cloud, in meters.
constant float CLOUD_DISTANCE = 4500.0;
constant uint CLOUD_PERIOD = 512; // Blocks after which the pattern repeats.
constant int CLOUD_STEPS = 40;
constant float CLOUD_SHADE = 0.35; // Share of sunlight that gets through a cloud.
constant float SKY_CELLS = 48.0;   // Squares along the edge of each side of the sky's cube.
// Fog gets thinner by a factor of e over this many meters of height.
constant float FOG_HEIGHT = 8.5;

// Divides all directions into squares, as if the sky was the inside of a cube. Returns the square,
// with the number of the cube's side in z.
static int3 sky_cell(float3 d, float cells) {
    float3 size = abs(d);
    float largest = max3(size.x, size.y, size.z);
    int axis = size.x == largest ? 0 : size.y == largest ? 1 : 2;
    float2 at = axis == 0 ? d.yz : axis == 1 ? d.xz : d.xy;
    return int3(int2(floor(at / largest * cells)), axis * 2 + int(d[axis] < 0.0));
}

static float star_random(int3 at, int salt) {
    return float(hash(at + int3(0, 0, salt * 8)) >> 8) * 0x1p-24;
}

// Dust between the stars, in blocks.
static float dust_at(float3 at) {
    int3 cell = int3(floor(at));
    float3 t = at - float3(cell);
    t = t * t * (3.0 - 2.0 * t);
    float sum = 0.0;
    for (int i = 0; i < 8; i++) {
        int3 corner = int3(i & 1, i >> 1 & 1, i >> 2);
        float3 share = mix(1.0 - t, t, float3(corner));
        sum += star_random(cell + corner, 91) * share.x * share.y * share.z;
    }
    return sum;
}

// Now and then, something falls through the sky. `d` does not turn with the stars.
static float3 falling_star(float3 d, float time) {
    float slot = floor(time / 6.0);
    uint h = hash(int3(int(slot), 5, 17));
    float at = (time - slot * 6.0 - float(h & 255) / 90.0) / 0.9;
    if (at < 0.0 || at > 1.0 || (h >> 8) % 3 == 0) return 0.0;
    float yaw = float(h >> 12 & 1023) / 1023.0 * 6.283;
    float high = 0.45 + 0.4 * float(h >> 22 & 63) / 63.0;
    float3 from = normalize(float3(cos(yaw), high * 1.3, sin(yaw)));
    float3 way = normalize(cross(from, normalize(float3(sin(yaw * 3.0), 0.6, cos(yaw * 5.0)))));
    way.y = -abs(way.y);
    float3 aside = normalize(cross(from, way));
    float depth = dot(d, from);
    if (depth < 0.5 || abs(dot(d, aside)) > 0.0016 * depth) return 0.0;
    // In blocks, brighter towards its head.
    float along = floor(dot(d, way) / depth / 0.005) * 0.005;
    float head = at * 0.55;
    float tail = (along - head + 0.16) / 0.16;
    if (tail < 0.0 || tail > 1.0) return 0.0;
    return float3(0.85, 0.93, 1.0) * (tail * tail * 2.2 * sin(at * 3.14159));
}

// Across the band of the galaxy that one is in. Other galaxies lie along it, see `src/heaven.rs`.
constant float3 BAND = float3(0.2416, -0.8415, -0.4833);
// Along it, from where the sun rises.
constant float3 BAND_FIRST = float3(0.3763, 0.5403, -0.7526);
constant float3 BAND_SECOND = float3(0.8944, 0.0, 0.4472);
// Its picture lies below all others and shows this much to both sides.
constant int2 BAND_SIZE = int2(1024, 192);
constant float BAND_TOP = 512.0;
constant float BAND_WIDE = 0.55;

// Square stars of all sizes that twinkle, and the band with its dust.
static float3 stars(float3 d, constant Frame &frame, texture2d<float, access::sample> pictures) {
    if (d.y < 0.0) return 0.0;
    float time = frame.wind.w;
    // Back to where they were when the sun rose.
    float4 turn = frame.turn;
    float3 c = float3(d.x * turn.w + d.z * turn.z, d.y, d.z * turn.w - d.x * turn.z);
    c = float3(c.x * turn.y + c.y * turn.x, c.y * turn.y - c.x * turn.x, c.z);
    float off = dot(c, BAND);
    float band = exp(-off * off * 14.0);
    float3 color = 0.0;
    if (abs(off) < BAND_WIDE) {
        // As `draw_band` writes it.
        constexpr sampler blocks(filter::nearest, address::clamp_to_edge);
        float around = atan2(dot(c, BAND_SECOND), dot(c, BAND_FIRST)) / (2.0 * M_PI_F) + 0.5;
        float2 place = float2(around, off / BAND_WIDE * 0.5 + 0.5) * float2(BAND_SIZE);
        place =
            (place + float2(0.0, BAND_TOP)) / float2(pictures.get_width(), pictures.get_height());
        float3 seen = pictures.sample(blocks, place, level(0.0)).rgb;
        color = seen * seen * 0.1;
    }
    float3 size = abs(c);
    float largest = max3(size.x, size.y, size.z);
    int axis = size.x == largest ? 0 : size.y == largest ? 1 : 2;
    float2 on_side = (axis == 0 ? c.yz : axis == 1 ? c.xz : c.xy) / largest;
    float pixel = 0.75 * pixel_width(frame, 1.0);
    for (int layer = 0; layer < 3; layer++) {
        float cells = layer == 0 ? 34.0 : layer == 1 ? 110.0 : 230.0;
        float2 at = on_side * cells;
        int3 square = int3(int2(floor(at)), axis * 2 + int(c[axis] < 0.0) + layer * 6);
        float star = star_random(square, 30);
        if (star < 0.965 - 0.05 * band) continue;
        float wide = star_random(square, 40);
        float2 beside = abs(at - float2(square.xy) - 0.5);
        // Those that are smaller than a pixel would come and go. They are as wide as one, and fainter.
        float own = (layer == 0 ? 0.045 : 0.10) + 0.10 * wide * wide;
        float shown = max(own, cells * pixel);
        if (max(beside.x, beside.y) > shown) continue;
        float warm = star_random(square, 50);
        float twinkle = 0.7 + 0.3 * sin(time * (0.8 + 2.2 * warm) + star * 9000.0);
        float3 tint = warm > 0.82   ? float3(1.0, 0.62, 0.42)
                      : warm > 0.55 ? float3(1.0, 0.90, 0.72)
                                    : float3(0.66, 0.80, 1.0);
        float bright = (layer == 0 ? 1.5 : layer == 1 ? 0.75 : 0.3) * (0.4 + wide);
        color += tint * (twinkle * bright * own * own / (shown * shown));
    }
    return (color + falling_star(d, time)) * smoothstep(0.0, 0.15, d.y);
}

// The sun, the moon and other galaxies. Their light, and in w how much they hide of the stars. `starry`
// is how well stars are seen.
static float4 orbs(float3 d, float starry, constant Frame &frame,
                   texture2d<float, access::sample> pictures) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 size = float2(pictures.get_width(), pictures.get_height());
    float4 sum = 0.0;
    for (uint i = 0; i < frame.orb_count; i++) {
        constant Orb &orb = frame.orbs[i];
        float light = orb.tile.w;
        // The faint ones come last.
        if (light < 0.0 && starry <= 0.0) break;
        float toward = dot(d, orb.toward.xyz);
        if (toward < orb.toward.w) continue;
        if (light < 0.0) light *= -starry;
        float3 up = cross(orb.right.xyz, orb.toward.xyz);
        float2 at = float2(dot(d, orb.right.xyz), -dot(d, up)) / (toward * orb.right.w);
        if (any(abs(at) >= 0.995)) continue;
        float2 place = orb.tile.xy + (at * 0.5 + 0.5) * orb.tile.z / size;
        float4 seen = pictures.sample(smooth, place, level(0.0));
        // As `draw_heaven` writes them.
        sum.rgb += seen.rgb * seen.rgb * (4.0 * light * (1.0 - sum.w));
        sum.w += seen.w * (1.0 - sum.w);
    }
    return sum;
}

// Walks through a flat layer of blocks. Returns the light of the cloud, and how much it hides.
// `t` is where the ray ends, and becomes where the cloud starts.
static float4 clouds(float3 from, float3 d, thread float &t, constant Frame &frame,
                     const device uchar *pattern) {
    float cover = frame.clouds.x;
    if (cover <= 0.0) return 0.0;
    uint limit = uint((1.0 - cover) * 255.0);
    float meters = voxel_meters(frame);
    float height = (from.y + frame.clouds.w) * meters;
    float to_bottom = (CLOUD_BOTTOM - height) / d.y;
    float to_top = (CLOUD_TOP - height) / d.y;
    float enter = max(min(to_bottom, to_top), 0.0);
    float exit = min3(max(to_bottom, to_top), t * meters, CLOUD_DISTANCE);
    if (!(enter < exit)) return 0.0;

    float2 direction = select(d.xz, float2(1e-6), abs(d.xz) < 1e-6);
    float2 o = (from.xz + frame.clouds.yz) * meters / CLOUD_CELL;
    float2 slope = direction / CLOUD_CELL;
    int2 cell = int2(floor(o + slope * enter));
    int2 step = int2(sign(direction));
    float2 next = (float2(cell + max(step, 0)) - o) / slope;
    float2 across = abs(1.0 / slope);
    float at = enter;
    int side = enter > 0.0 ? 1 : 3; // 0 and 2: x and z sides, 1: top or bottom.
    for (int i = 0; i < CLOUD_STEPS && at < exit; i++) {
        uint2 place = uint2(cell) % CLOUD_PERIOD;
        if (pattern[place.x + place.y * CLOUD_PERIOD] > limit) {
            constant Light &light = frame.light;
            float3 n = side == 1   ? float3(0, -sign(d.y), 0)
                       : side == 0 ? float3(-step.x, 0, 0)
                       : side == 2 ? float3(0, 0, -step.y)
                                   : -d;
            // Light gets into clouds, so that no side is ever dark.
            float lit = 0.55 + 0.45 * dot(n, light.sun.xyz);
            float3 color = mix(light.horizon.rgb, light.zenith.rgb, 0.35) * (0.8 + 0.2 * n.y) +
                           light.sunlight.rgb * 0.2 * lit;
            t = at / meters;
            return float4(color, 0.88 * (1.0 - smoothstep(0.45, 1.0, at / CLOUD_DISTANCE)));
        }
        int axis = next.x < next.y ? 0 : 1;
        at = next[axis];
        next[axis] += across[axis];
        cell[axis] += step[axis];
        side = axis * 2;
    }
    return 0.0;
}

// The share of sunlight that gets past the clouds around a place in their layer, in blocks. Blends
// the four closest blocks, so that shadows have soft edges.
static float cloud_shade(float2 at, uint limit, const device uchar *pattern) {
    at -= 0.5;
    float2 f = fract(at);
    uint2 first = uint2(int2(floor(at)));
    float covered = 0.0;
    for (uint i = 0; i < 4; i++) {
        uint2 side = uint2(i & 1, i >> 1);
        uint2 place = (first + side) % CLOUD_PERIOD;
        float2 share = select(1.0 - f, f, side == 1);
        covered += pattern[place.x + place.y * CLOUD_PERIOD] > limit ? share.x * share.y : 0.0;
    }
    return mix(1.0, CLOUD_SHADE, covered);
}

// The share of sunlight that reaches a point under the clouds. Their layer is flat and thin compared
// to the way there, so one plane in its middle stands for it. Clouds move, so this is never stored.
static float sun_through_clouds(float3 position, constant Frame &frame,
                                const device uchar *pattern) {
    float cover = frame.clouds.x;
    float meters = voxel_meters(frame);
    float rise = 0.5 * (CLOUD_BOTTOM + CLOUD_TOP) - (position.y + frame.clouds.w) * meters;
    if (cover <= 0.0 || rise <= 0.0) return 1.0;
    float3 sun = frame.light.sun.xyz;
    float2 hit = (position.xz + frame.clouds.yz) * meters + sun.xz * (rise / max(sun.y, 0.05));
    return cloud_shade(hit / CLOUD_CELL, uint((1.0 - cover) * 255.0), pattern);
}

// The sky as one sees it, in contrast to the smooth one that lights the world.
static float3 visible_sky(float3 d, constant Frame &frame,
                          texture2d<float, access::sample> pictures) {
    constant Light &light = frame.light;
    // The middle of the square around this direction.
    int3 cell = sky_cell(d, SKY_CELLS);
    float2 middle = (float2(cell.xy) + 0.5) / SKY_CELLS;
    float side = cell.z & 1 ? -1.0 : 1.0;
    int axis = cell.z >> 1;
    float3 blocky = axis == 0   ? float3(side, middle)
                    : axis == 1 ? float3(middle.x, side, middle.y)
                                : float3(middle, side);
    float shade = 0.985 + 0.03 * float(hash(cell) & 255) / 255.0;
    float3 color = sky(normalize(blocky), light) * shade;
    float starry = light.zenith.w;
    float4 orb = orbs(d, starry, frame, pictures);
    // Storms hide it, and it sets behind the edge of the world.
    color += orb.rgb * (smoothstep(-0.03, 0.03, d.y) * frame.air.y);
    if (starry > 0.0 && orb.w < 1.0) color += stars(d, frame, pictures) * (starry * (1.0 - orb.w));
    return color;
}

// How much light gets through the air over a distance: thin haze everywhere, and fog that lies on
// the ground.
static float clear_air(float3 from, float3 d, float t, constant Frame &frame,
                       bool only_fog = false) {
    t *= voxel_meters(frame);
    float thickness = only_fog ? 0.0 : t * frame.light.sunlight.w;
    if (frame.air.x > 0.0) {
        float height = (from.y + frame.clouds.w) * voxel_meters(frame) / FOG_HEIGHT;
        height = max(height, -0.12);
        float rise = d.y * t / FOG_HEIGHT;
        // The average of exp(-height) along the way.
        float average = abs(rise) < 1e-3 ? 1.0 : (1.0 - exp(-max(rise, -60.0))) / rise;
        thickness += frame.air.x * t * exp(-height) * average;
    }
    return exp(-min(thickness, 80.0));
}

// The color that distant things fade to.
static float3 air_color(float3 d, constant Light &light) {
    // The glow around the sun is mostly behind everything, not in front of it.
    float near_horizon = 1.0 - pow(1.0 - saturate(d.y + 0.02), 3.0);
    return mix(light.horizon.rgb, light.zenith.rgb, near_horizon) +
           light.glow.rgb * (0.12 * pow(saturate(dot(d, light.sun.xyz)), 4.0));
}
