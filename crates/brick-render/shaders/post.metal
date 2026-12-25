// Effects on the whole image: bloom, motion blur, beacons, smoothing edges, and sharpening.

// Makes the image smaller for bloom. Each tap averages four pixels of the source.
static float3 smaller(texture2d<float, access::sample> source, float2 uv, float is_toned) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 step = 1.0 / float2(source.get_width(), source.get_height());
    float3 sum = 0.0;
    for (int i = 0; i < 4; i++) {
        float2 offset = float2(i & 1, i >> 1) * 2.0 - 1.0;
        float3 color = max(source.sample(smooth, uv + offset * step).rgb, 0.0);
        sum += is_toned > 0.0 ? tone_up(color) : color;
    }
    return sum / 4.0;
}

// A single extremely bright pixel would make everything around it flicker.
constant float MOST_BLOOM = 30.0;

kernel void bloom_down(constant float &is_toned [[buffer(0)]],
                       texture2d<float, access::sample> source [[texture(0)]],
                       texture2d<float, access::write> output [[texture(1)]],
                       uint2 at [[thread_position_in_grid]]) {
    float2 uv = (float2(at) + 0.5) / float2(output.get_width(), output.get_height());
    output.write(float4(min(smaller(source, uv, is_toned), MOST_BLOOM), 1.0), at);
}

struct ParticleBloom {
    Frame frame;
    uint2 screen;
    float is_toned;
};

// The same for the first time that the image gets smaller, with particles in front of it.
kernel void bloom_particles(const device uint *dots [[buffer(0)]],
                            const device Paint *colors [[buffer(1)]],
                            constant ParticleBloom &step [[buffer(2)]],
                            texture2d<float, access::sample> source [[texture(0)]],
                            texture2d<float, access::write> output [[texture(1)]],
                            texture2d<float, access::read> depths [[texture(2)]],
                            uint2 at [[thread_position_in_grid]]) {
    float2 uv = (float2(at) + 0.5) / float2(output.get_width(), output.get_height());
    float4 sum = 0.0;
    for (uint i = 0; i < 16; i++) {
        uint2 pixel = min(at * 4 + uint2(i & 3, i >> 2), step.screen - 1);
        uint packed = dots[pixel.x + pixel.y * step.screen.x];
        sum += particle_at(step.frame, colors, packed, depths,
                           (float2(pixel) + 0.5) / float2(step.screen));
    }
    float3 color = smaller(source, uv, step.is_toned) * (1.0 - sum.w / 16.0) + sum.rgb / 16.0;
    output.write(float4(min(color, MOST_BLOOM), 1.0), at);
}

// Adds the next smaller level to this one. Light reaches far, but most of it stays close.
kernel void bloom_up(texture2d<float, access::read> level [[texture(0)]],
                     texture2d<float, access::sample> coarser [[texture(1)]],
                     texture2d<float, access::write> output [[texture(2)]],
                     uint2 at [[thread_position_in_grid]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 uv = (float2(at) + 0.5) / float2(output.get_width(), output.get_height());
    float2 step = 1.0 / float2(coarser.get_width(), coarser.get_height());
    float3 sum = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float weight = (2.0 - abs(float(x))) * (2.0 - abs(float(y))) / 16.0;
            sum += coarser.sample(smooth, uv + float2(x, y) * step).rgb * weight;
        }
    }
    output.write(float4(mix(level.read(at).rgb, sum, 0.6), 1.0), at);
}

// Smears the picture along the way that the camera moved since the last frame, as an open shutter
// does. How far each pixel moved comes from its depth, so near things smear more than far ones, and
// the sky smears when the camera turns. Only the camera moves the picture here, not what is in it.
kernel void motion_blur(constant Frame &frame [[buffer(0)]],
                        texture2d<float, access::sample> image [[texture(0)]],
                        texture2d<float, access::read> depths [[texture(1)]],
                        texture2d<float, access::write> output [[texture(2)]],
                        uint2 at [[thread_position_in_grid]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 size = float2(output.get_width(), output.get_height());
    float2 uv = (float2(at) + 0.5) / size;
    // The image is toned only when `upscale` made it, as `read_image` expects.
    bool is_toned = frame.air.z == 1.0;

    uint2 last = uint2(depths.get_width() - 1, depths.get_height() - 1);
    uint2 near = min(uint2(uv * float2(depths.get_width(), depths.get_height())), last);
    // The depth is 1 over the distance along the view, which is never less than a voxel.
    float depth = max(depths.read(near).r, 1e-7);
    float3 direction = view_ray(frame.camera, uv);
    float3 place =
        frame.camera.position.xyz + direction / (depth * dot(direction, frame.camera.forward.xyz));
    // Where the content of this pixel was one frame ago, as a shift in uv.
    float2 trail = (project(frame.previous, place) - uv) * frame.air.w;

    // However fast the camera moves, the smear stays within a sixteenth of the image's height.
    float most = 0.0625 * size.y;
    float reach = length(trail * size);
    if (reach > most) {
        trail *= most / reach;
        reach = most;
    }
    // About one tap for every three pixels of smear, so short smears cost little.
    constexpr int MOST_TAPS = 8;
    int taps = clamp(int(ceil(reach / 3.0)), 1, MOST_TAPS);
    float3 sum = 0.0;
    for (int i = 0; i < taps; i++) {
        // Centered on the pixel: the shutter is open before this frame and after it alike.
        float2 offset = trail * ((float(i) + 0.5) / float(taps) - 0.5);
        sum += read_image(image, uv + offset, is_toned);
    }
    output.write(float4(sum / float(taps), 1.0), at);
}

struct BeaconStep {
    Frame frame;
    float4 at;    // Relative to the base. w: half the width of the light, in voxels.
    float4 color; // w: time in seconds.
};

constant float BEACON_HEIGHT = 55.0; // In meters. What is higher fades.

// A column of light over a place, which the player is on the way to. It lies behind everything that
// is closer, and never gets thinner than a small share of the image, however far away it is.
kernel void show_beacon(constant BeaconStep &step [[buffer(0)]],
                        texture2d<float, access::sample> image [[texture(0)]],
                        texture2d<float, access::read> depths [[texture(1)]],
                        texture2d<float, access::write> output [[texture(2)]],
                        uint2 at [[thread_position_in_grid]]) {
    constant Frame &frame = step.frame;
    float2 size = float2(output.get_width(), output.get_height());
    float2 uv = (float2(at) + 0.5) / size;
    bool is_toned = frame.air.z == 1.0 && frame.air.w == 0.0;
    float3 color = read_image(image, uv, is_toned);

    float3 ray = view_ray(frame.camera, uv);
    float2 offset = step.at.xz - frame.camera.position.xz;
    float level = max(length_squared(ray.xz), 1e-6);
    // Where the ray passes closest to the middle of the column.
    float t = dot(offset, ray.xz) / level;
    float along = dot(ray, frame.camera.forward.xyz);
    uint2 last = uint2(depths.get_width() - 1, depths.get_height() - 1);
    uint2 near = min(uint2(uv * float2(depths.get_width(), depths.get_height())), last);
    float depth = depths.read(near).r;
    if (t > 0.0 && t * along * depth < 1.0) {
        float meters = voxel_meters(frame);
        float aside = abs(offset.x * ray.z - offset.y * ray.x) / sqrt(level);
        float pixel = 2.0 * length(frame.camera.up.xyz) * t * along / size.y;
        float width = max(step.at.w, pixel * size.y * 0.0026);
        float inside = saturate((width - aside) / pixel + 0.5);
        float around = 0.22 * exp(-max(aside - width, 0.0) / (width * 2.2));
        // Blocks of light that rise.
        float height = (frame.camera.position.y + ray.y * t - step.at.y) * meters;
        float block = floor(height / 0.3) * 0.3;
        float pulse = 0.72 + 0.28 * smoothstep(0.55, 1.0, fract(block / 7.0 - step.color.w * 0.35));
        float fade = height < 0.0 ? 0.0 : exp(-height / BEACON_HEIGHT);
        // Whoever stands in it wants to see the world.
        fade *= smoothstep(1.0, 6.0, length(offset) * meters);
        float share = saturate(inside * 0.8 * pulse + around) * fade;
        share *= mix(0.6, 1.0, clear_air(frame.camera.position.xyz, ray, t, frame));
        color = color * (1.0 - 0.6 * share) + step.color.rgb * share;
    }
    output.write(float4(color, 1.0), at);
}

struct Polish {
    float smooths; // 1 to smooth edges.
    float sharpness;
};

static float brightness(texture2d<float, access::sample> image, float2 uv) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    return luminance(image.sample(smooth, uv).rgb);
}

// Fast approximate anti-aliasing, after Timothy Lottes: finds edges by their contrast, follows
// them to where they end, and from that guesses how much of the pixel lies on the other side.
static float2 find_edge_shift(texture2d<float, access::sample> image, float2 uv, float2 step) {
    float m = brightness(image, uv);
    float n = brightness(image, uv + float2(0, -step.y));
    float s = brightness(image, uv + float2(0, step.y));
    float w = brightness(image, uv + float2(-step.x, 0));
    float e = brightness(image, uv + float2(step.x, 0));
    float high = max(m, max(max(n, s), max(w, e)));
    float low = min(m, min(min(n, s), min(w, e)));
    float contrast = high - low;
    if (contrast < max(0.03, high * 0.1)) return 0.0;

    float nw = brightness(image, uv - step);
    float se = brightness(image, uv + step);
    float ne = brightness(image, uv + float2(step.x, -step.y));
    float sw = brightness(image, uv + float2(-step.x, step.y));
    // Single pixels that stand out are blended by how much they do.
    float around = (2.0 * (n + s + w + e) + nw + ne + sw + se) / 12.0;
    float standout = smoothstep(0.0, 1.0, saturate(abs(around - m) / contrast));
    standout *= standout * 0.75;

    float across_rows =
        abs(nw + sw - 2.0 * w) + 2.0 * abs(n + s - 2.0 * m) + abs(ne + se - 2.0 * e);
    float across_columns =
        abs(nw + ne - 2.0 * n) + 2.0 * abs(w + e - 2.0 * m) + abs(sw + se - 2.0 * s);
    bool horizontal = across_rows >= across_columns;
    float before = horizontal ? n : w;
    float after = horizontal ? s : e;
    float side = abs(before - m) >= abs(after - m) ? -1.0 : 1.0;
    float other = side < 0.0 ? before : after;
    float2 toward = horizontal ? float2(0, step.y) * side : float2(step.x, 0) * side;
    float2 along = horizontal ? float2(step.x, 0) : float2(0, step.y);

    float edge = (m + other) * 0.5;
    float limit = abs(other - m) * 0.25;
    float2 start = uv + toward * 0.5;
    float distances[2] = {0.0, 0.0};
    float ends[2] = {0.0, 0.0};
    for (int way = 0; way < 2; way++) {
        float2 direction = way == 0 ? -along : along;
        float walked = 0.0;
        for (int i = 0; i < 9; i++) {
            walked += i < 4 ? 1.0 : i < 7 ? 2.0 : 5.0;
            ends[way] = brightness(image, start + direction * walked) - edge;
            if (abs(ends[way]) >= limit) break;
        }
        distances[way] = walked;
    }
    int closest = distances[0] <= distances[1] ? 0 : 1;
    float shift = 0.0;
    // Only the end where the edge turns away from this pixel counts.
    if ((ends[closest] > 0.0) != (m - edge > 0.0)) {
        shift = 0.5 - distances[closest] / (distances[0] + distances[1]);
    }
    return toward * max(shift, standout);
}

// Works on the finished image, as both effects depend on how bright things look.
kernel void polish(constant Polish &constants [[buffer(0)]],
                   texture2d<float, access::sample> image [[texture(0)]],
                   texture2d<float, access::write> screen [[texture(1)]],
                   uint2 at [[thread_position_in_grid]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 step = 1.0 / float2(screen.get_width(), screen.get_height());
    float2 uv = (float2(at) + 0.5) * step;
    if (constants.smooths > 0.0) uv += find_edge_shift(image, uv, step);
    float3 color = image.sample(smooth, uv).rgb;
    if (constants.sharpness > 0.0) {
        float3 n = image.sample(smooth, uv - float2(0, step.y)).rgb;
        float3 s = image.sample(smooth, uv + float2(0, step.y)).rgb;
        float3 w = image.sample(smooth, uv - float2(step.x, 0)).rgb;
        float3 e = image.sample(smooth, uv + float2(step.x, 0)).rgb;
        // Sharpens less where there is little room up to black or white, like AMD's CAS. That
        // avoids bright and dark seams along edges.
        float3 low = min(color, min(min(n, s), min(w, e)));
        float3 high = max(color, max(max(n, s), max(w, e)));
        float3 room = sqrt(saturate(min(low, 1.0 - high) / max(high, 1e-3)));
        float3 weight = -room * constants.sharpness * 0.2;
        color = saturate((color + (n + s + w + e) * weight) / (1.0 + 4.0 * weight));
    }
    screen.write(float4(color, 1.0), at);
}
