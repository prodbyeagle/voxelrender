// Pictures of what stands in the sky: the sun, the moon and other galaxies, all made of voxels. The sky
// only looks them up, see `orbs` in `sky.metal`. See `src/heaven.rs`.

constant uint ORB_SUN = 0; // As in `src/heaven.rs`.
constant uint ORB_MOON = 1;
constant float SUN_VOXELS = 15.0; // From the middle to the edge.
constant float MOON_VOXELS = 21.0;
constant float GALAXY_VOXELS = 34.0;
constant int MOON_CRATERS = 26;

struct HeavenStep {
    float4 right; // The axes of the picture in the voxels of what it shows.
    float4 up;
    float4 forward;
    float4 color; // w: how far the picture reaches, by the radius of what it shows.
    float4 light; // Where the light comes from. w: time in seconds.
    uint4 place;  // Of the picture: its corner and its width. w: which one it is.
};

// The color of a voxel of the sun, whose surface moves.
static float3 sun_voxel(float3 c, float3 own, float seconds) {
    float spots = dust_at(c * 0.22 + float3(40.0, 40.0 + seconds * 0.25, 40.0));
    float grain = star_random(int3(floor(c)) + 60, 11 + int(seconds * 2.0) % 64);
    float bright = smoothstep(0.25, 0.75, spots) * 0.8 + grain * 0.2;
    return mix(own * own, mix(own, float3(1.0), 0.12), bright) * 1.7;
}

// How high the moon is in a direction, from 0 in craters to 1, and its color.
static float4 moon_land(float3 up) {
    float land = dust_at(up * 2.4 + 30.0);
    float3 color =
        mix(float3(0.24, 0.25, 0.28), float3(0.62, 0.61, 0.58), smoothstep(0.36, 0.60, land));
    float high = 1.0;
    for (int i = 0; i < MOON_CRATERS; i++) {
        float3 lot = float3(star_random(int3(i, 1, 1), 7), star_random(int3(i, 2, 1), 7),
                            star_random(int3(i, 3, 1), 7));
        float y = lot.x * 2.0 - 1.0;
        float level = sqrt(max(1.0 - y * y, 0.0));
        float3 middle = float3(cos(lot.y * 6.283) * level, y, sin(lot.y * 6.283) * level);
        float wide = 0.07 + 0.26 * lot.z * lot.z;
        float away = length(up - middle) / wide;
        if (away < 0.85) {
            high = 0.0;
            color *= 0.74;
        } else if (away < 1.15) {
            color *= 1.22;
        }
    }
    return float4(color, high);
}

// The stars in a voxel of a galaxy that lies flat. w is below 0 for none.
static float4 galaxy_voxel(float3 c, float3 own, int seed) {
    float away = length(c.xz) / GALAXY_VOXELS;
    float high = abs(c.y) / GALAXY_VOXELS;
    float thick = 0.022 + 0.15 * exp(-away * away * 34.0);
    if (away > 1.0 || high > thick + 0.5 / GALAXY_VOXELS) return float4(0.0, 0.0, 0.0, -1.0);
    // Arms are where the angle fits, which turns further and further outwards.
    float turn = atan2(c.z, c.x) + 4.6 * log(away + 0.12);
    float wave = 0.5 + 0.5 * cos(turn * float(2 + seed % 3));
    float arm = wave * wave * wave;
    float core = exp(-away * away * 26.0);
    float edge = smoothstep(1.0, 0.55, away);
    float dense = saturate(core * 1.3 + edge * (0.03 + 0.85 * arm));
    int3 cell = int3(floor(c)) + 80;
    if (star_random(cell, 70 + seed) >= dense) return float4(0.0, 0.0, 0.0, -1.0);
    float other = star_random(cell, 71 + seed);
    float3 color = mix(own * own, own, 0.35 + 0.65 * arm);
    if (other > 0.93) color = float3(1.0, 0.35, 0.55);
    if (other < 0.12) color = float3(0.45, 0.65, 1.0);
    color = mix(color, mix(own, float3(1.0, 0.86, 0.62), 0.6), saturate(core * 1.4));
    return float4(color * (0.20 + 0.60 * arm * edge + 0.9 * core), 1.0);
}

// What a ray sees: light, and whether it hits anything. `from` is far outside, in voxels.
static float4 look_at_orb(float3 from, float3 way, float voxels, constant HeavenStep &step) {
    uint kind = step.place.w;
    float reach = voxels + 1.0;
    float along = dot(from, way);
    float inside = along * along - dot(from, from) + reach * reach;
    if (inside <= 0.0) return 0.0;
    way = select(way, float3(1e-6), abs(way) < 1e-6);
    float3 at = from + way * (-along - sqrt(inside));
    float3 ahead = sign(way);
    float3 cell = floor(at + way * 1e-3);
    float3 next = (cell + max(ahead, 0.0) - at) / way;
    float3 per = abs(1.0 / way);
    int axis = 0;
    for (int i = 0; i < 160; i++) {
        float3 c = cell + 0.5;
        float away = length(c);
        if (away > reach + 1.0 && dot(c, way) > 0.0) return 0.0;
        float3 n = 0.0;
        n[axis] = -ahead[axis];
        if (kind == ORB_SUN) {
            if (away < voxels) {
                float3 light = sun_voxel(c, step.color.rgb, step.light.w);
                return float4(light * (0.72 + 0.28 * saturate(-dot(n, way))), 1.0);
            }
        } else if (kind == ORB_MOON) {
            if (away < voxels + 0.5) {
                float4 land = moon_land(c / away);
                if (away < voxels - 0.6 + land.w) {
                    float day = saturate(dot(c / away, step.light.xyz) * 1.5 + 0.1);
                    float side = 0.5 + 0.7 * saturate(dot(n, step.light.xyz));
                    return float4(land.rgb * day * side * 1.15, 1.0);
                }
            }
        } else {
            float4 stars = galaxy_voxel(c, step.color.rgb, int(kind));
            if (stars.w > 0.0) return stars;
        }
        axis = next.x < next.y ? (next.x < next.z ? 0 : 2) : (next.y < next.z ? 1 : 2);
        next[axis] += per[axis];
        cell[axis] += ahead[axis];
    }
    return 0.0;
}

// Writes linear light: a quarter of it, as its root, and in w how much of the pixel is covered.
kernel void draw_heaven(constant HeavenStep &step [[buffer(0)]],
                        texture2d<float, access::write> image [[texture(0)]],
                        uint2 pixel [[thread_position_in_grid]]) {
    const float2 places[4] = {float2(0.125, 0.375), float2(0.625, 0.125), float2(0.375, 0.875),
                              float2(0.875, 0.625)};
    uint kind = step.place.w;
    float voxels = kind == ORB_SUN ? SUN_VOXELS : kind == ORB_MOON ? MOON_VOXELS : GALAXY_VOXELS;
    float side = float(step.place.z);
    float4 sum = 0.0;
    for (int i = 0; i < 4; i++) {
        float2 at = (float2(pixel) + places[i]) / side * 2.0 - 1.0;
        at *= step.color.w * voxels;
        float3 from = step.right.xyz * at.x - step.up.xyz * at.y - step.forward.xyz * voxels * 3.0;
        sum += look_at_orb(from, step.forward.xyz, voxels, step);
    }
    sum *= 0.25;
    float2 off = (float2(pixel) + 0.5) / side * 2.0 - 1.0;
    float away = length(off) * step.color.w;
    if (kind == ORB_SUN) {
        float above = max(away - 1.0, 0.0);
        sum.rgb += step.color.rgb * (0.55 * exp(-above * 3.2) + 0.07 * exp(-above * 0.7));
    } else if (kind != ORB_MOON) {
        sum.rgb += step.color.rgb * (0.16 * exp(-away * 6.0));
    }
    // It must not end at a line.
    sum.rgb *= mix(smoothstep(1.0, 0.75, length(off)), 1.0, sum.w);
    image.write(float4(sqrt(min(sum.rgb, 4.0) * 0.25), sum.w), pixel + step.place.xy);
}

// The band of dust all around the sky, in blocks. See `stars` in `sky.metal`.
kernel void draw_band(texture2d<float, access::write> image [[texture(0)]],
                      uint2 pixel [[thread_position_in_grid]]) {
    // Blocks of several pixels, so that they are about as large as those of the sky.
    float2 place = (floor(float2(pixel) / 2.0) + 0.5) * 2.0 / float2(BAND_SIZE);
    float off = (place.y * 2.0 - 1.0) * BAND_WIDE;
    float around = (place.x - 0.5) * 2.0 * M_PI_F;
    float3 at =
        (BAND_FIRST * cos(around) + BAND_SECOND * sin(around)) * sqrt(1.0 - off * off) + BAND * off;
    float cloud = dust_at(at * 4.0 + 20.0) * 0.65 + dust_at(at * 11.0 + 50.0) * 0.35;
    float dark = smoothstep(0.62, 0.42, dust_at(at * 6.0 + 90.0) + abs(off) * 0.6);
    float3 hue = mix(float3(0.30, 0.42, 0.95), float3(0.95, 0.45, 0.62),
                     smoothstep(0.35, 0.65, dust_at(at * 2.2 + 140.0)));
    float band = exp(-off * off * 14.0) * smoothstep(BAND_WIDE, BAND_WIDE * 0.7, abs(off));
    float3 color =
        hue * (band * smoothstep(0.32, 0.75, cloud) * (1.0 - 0.75 * dark * band) * 0.075);
    image.write(float4(sqrt(color / 0.1), 1.0), pixel + uint2(0, uint(BAND_TOP)));
}
