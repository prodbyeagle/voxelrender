// Everything above the ground that is not made of voxels, but should look like it: a square sun and
// moon, stars, blocky clouds, and fog.

constant float CLOUD_BOTTOM = 180.0; // In meters above the sea.
constant float CLOUD_TOP = 185.6;
constant float CLOUD_CELL = 11.2; // Width of one block of a cloud, in meters.
constant float CLOUD_DISTANCE = 4500.0;
constant uint CLOUD_PERIOD = 512; // Blocks after which the pattern repeats.
constant int CLOUD_STEPS = 40;
constant float SUN_SIZE = 0.075; // Tangents of the angles from the middle to the edge.
constant float MOON_SIZE = 0.055;
constant float SKY_CELLS = 48.0; // Squares along the edge of each side of the sky's cube.
constant float STAR_CELLS = 260.0;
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

static float3 stars(float3 d) {
    uint h = hash(sky_cell(d, STAR_CELLS));
    if (h % 420 != 0 || d.y < 0.0) return 0.0;
    float brightness = 0.25 + 1.2 * float(h >> 24) / 255.0;
    float3 color =
        mix(float3(1.0, 0.85, 0.7), float3(0.75, 0.87, 1.0), float(h >> 12 & 255) / 255.0);
    return color * brightness * smoothstep(0.0, 0.15, d.y);
}

// The sun by day and the moon by night, as a square of big pixels. Returns its light.
static float3 sun_disk(float3 d, constant Frame &frame) {
    float3 sun = frame.light.sun.xyz;
    float toward = dot(d, sun);
    if (toward < 0.9) return 0.0;
    bool is_moon = frame.air.y > 0.0;
    float size = is_moon ? MOON_SIZE : SUN_SIZE;
    float3 right = normalize(cross(float3(0, 1, 0), sun));
    float3 up = cross(sun, right);
    float2 at = float2(dot(d, right), dot(d, up)) / (toward * size);
    if (any(abs(at) > 1.0)) return 0.0;
    int2 pixel = int2(floor((at * 0.5 + 0.5) * 8.0));
    int2 from_edge = min(pixel, 7 - pixel);
    if (is_moon) {
        // Craters, always the same ones.
        uint h = hash(int3(pixel, 77));
        float shade = h % 5 == 0 ? 0.55 : h % 3 == 0 ? 0.78 : 1.0;
        return frame.light.sunlight.rgb * 6.0 * shade;
    }
    float shade = min(from_edge.x, from_edge.y) == 0 ? 0.55 : 1.0;
    return frame.light.sunlight.rgb * 7.0 * shade;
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

// The sky as one sees it, in contrast to the smooth one that lights the world.
static float3 visible_sky(float3 d, constant Frame &frame) {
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
    return sky(normalize(blocky), light) * shade + stars(d) * light.zenith.w;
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
