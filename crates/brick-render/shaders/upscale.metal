// Turns a series of small images, each shifted by a different part of a pixel, into a large one.
// Does the same as MetalFX, in a fraction of the time, and tuned for the hard edges of voxels.

// How many frames' worth of samples a pixel remembers, while nothing changes and otherwise.
constant float STILL_MEMORY = 120.0;
constant float MOTION_MEMORY = 16.0;
// How far old colors may be from those around a pixel now, in standard deviations.
constant float STILL_REACH = 8.0;
constant float MOTION_REACH = 1.4;
// How quickly samples lose weight with their distance from a pixel's middle.
constant float SHARPNESS = 2.5;
// Distances that differ by less than this share may belong to the same surface.
constant float DEPTH_TOLERANCE = 0.05;
// How far to trust the past where only the neighbors of a pixel saw a surface.
constant float SEEN_NEARBY = 0.7;
// How much pixels count that `trace_full` only guessed.
constant float GUESS_WEIGHT = 0.06;
// How much further colors may be off where all pixels are guessed.
constant float GUESS_REACH = 3.5;

// Averages are taken with bright colors toned down. A single very bright sample would otherwise
// outweigh all others and make edges flicker.
static float3 tone_down(float3 c) { return c / (1.0 + luminance(c)); }

static float3 tone_up(float3 c) { return c / max(1.0 - luminance(c), 1e-3); }

// Reads between pixels with a Catmull-Rom curve, which stays sharp where plain blending gets
// softer with every frame. The corners weigh so little that they can be left out.
static float4 read_history(texture2d<float, access::sample> history, float2 at) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float2 size = float2(history.get_width(), history.get_height());
    float2 center = floor(at - 0.5) + 0.5;
    float2 f = at - center;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 before = (center - 1.0) / size;
    float2 middle = (center + w2 / w12) / size;
    float2 after = (center + 2.0) / size;
    float4 sum = history.sample(linear, middle) * (w12.x * w12.y) +
                 history.sample(linear, float2(middle.x, before.y)) * (w12.x * w0.y) +
                 history.sample(linear, float2(middle.x, after.y)) * (w12.x * w3.y) +
                 history.sample(linear, float2(before.x, middle.y)) * (w0.x * w12.y) +
                 history.sample(linear, float2(after.x, middle.y)) * (w3.x * w12.y);
    float total = w12.x * w12.y + w12.x * (w0.y + w3.y) + w12.y * (w0.x + w3.x);
    // Such a curve overshoots at edges. Repeated every frame, that would build up to stripes, so
    // stay between the four pixels around.
    uint2 corner = uint2(clamp(center - 0.5, 0.0, size - 2.0));
    float4 a = history.read(corner);
    float4 b = history.read(corner + uint2(1, 0));
    float4 c = history.read(corner + uint2(0, 1));
    float4 d = history.read(corner + uint2(1, 1));
    return clamp(sum / total, min(min(a, b), min(c, d)), max(max(a, b), max(c, d)));
}

// Whether the last frame saw a surface at a spot, rather than something in front of it or behind
// it: 1 if so, less if only its neighbors did, and 0 if it was hidden. `depth` is how far away the
// surface was. The world stands still, so this can be checked instead of guessed.
static float seen_before(texture2d<float, access::sample> old_depths, float2 at, float depth) {
    constexpr sampler closest(filter::nearest, address::clamp_to_edge);
    float2 size = float2(old_depths.get_width(), old_depths.get_height());
    // Stored as 1 / distance. Among leaves, every pixel has another depth, so lying between the
    // neighbors is enough. The sky only matches the sky, as nothing is further away.
    float inverse = 1.0 / max(depth, 1.0);
    float tolerance = inverse * DEPTH_TOLERANCE + 1e-6;
    float nearest = 0.0;
    float furthest = INFINITY;
    for (int reach = 0; reach < 2; reach++) {
        for (int i = 0; i < (reach == 0 ? 1 : 4); i++) {
            float2 offset = reach == 0 ? 0.0 : float2(i & 1, i >> 1) * 2.0 - 1.0;
            float4 around = old_depths.gather(closest, (at + offset) / size);
            nearest = max(nearest, max(max(around.x, around.y), max(around.z, around.w)));
            furthest = min(furthest, min(min(around.x, around.y), min(around.z, around.w)));
        }
        if (inverse < nearest + tolerance && inverse > furthest - tolerance) {
            return reach == 0 ? 1.0 : SEEN_NEARBY;
        }
    }
    return 0.0;
}

kernel void upscale(constant Frame &frame [[buffer(0)]],
                    texture2d<float, access::read> colors [[texture(0)]],
                    texture2d<float, access::read> depths [[texture(1)]],
                    texture2d<float, access::sample> old_depths [[texture(2)]],
                    texture2d<float, access::sample> history [[texture(3)]],
                    texture2d<float, access::write> output [[texture(4)]],
                    uint2 at [[thread_position_in_grid]]) {
    float2 screen = float2(output.get_width(), output.get_height());
    float2 traced = float2(frame.size);
    float2 ratio = screen / traced;
    float2 jitter = frame.jitter.xy;
    // This pixel's middle, in traced pixels.
    float2 here = (float2(at) + 0.5) / ratio;
    int2 nearest = int2(floor(here - jitter));
    int2 last = int2(frame.size) - 1;

    float3 sum = 0.0;
    float weights = 0.0;
    float3 mean = 0.0;
    float3 square = 0.0;
    float trusted = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 tap = clamp(nearest + int2(x, y), 0, last);
            float4 traced_color = colors.read(uint2(tap));
            float3 color = tone_down(traced_color.rgb);
            float trust = traced_color.a > 1.5 ? GUESS_WEIGHT : 1.0;
            // Samples count by how close they are to the middle of this pixel.
            float2 gap = (float2(nearest + int2(x, y)) + 0.5 + jitter - here) * ratio;
            float weight = (exp(-SHARPNESS * dot(gap, gap)) + 1e-5) * trust;
            sum += color * weight;
            weights += weight;
            mean += color * trust;
            square += color * color * trust;
            trusted += trust;
        }
    }
    mean /= trusted;
    float3 deviation = sqrt(max(square / trusted - mean * mean, 0.0));

    // Where this pixel was in the last frame.
    float depth = 1.0 / max(depths.read(uint2(clamp(nearest, 0, last))).x, 1e-7);
    float2 spot = float2(here.x / traced.x, 1.0 - here.y / traced.y) * 2.0 - 1.0;
    Camera camera = frame.camera;
    float3 position =
        camera.position.xyz +
        depth * (camera.forward.xyz + camera.right.xyz * spot.x + camera.up.xyz * spot.y);
    float2 uv = project(frame.previous, position);
    float old_depth = dot(position - frame.previous.position.xyz, frame.previous.forward.xyz);
    float2 before = uv * screen;
    float speed = length(before - float2(at) - 0.5);

    float4 old = 0.0;
    if (frame.history > 0 && all(uv > 0.0) && all(uv < 1.0)) {
        bool moves = speed > 0.01;
        old = moves ? read_history(history, before) : history.read(at);
        float seen = 1.0;
        if (moves) seen = seen_before(old_depths, uv * traced - frame.jitter.zw, old_depth);
        // What was hidden until now must not keep the color of what hid it. Elsewhere, colors that
        // are far from anything around here are out of date, unless nothing can have changed.
        bool is_still =
            frame.is_still && fmod(colors.read(uint2(clamp(nearest, 0, last))).a, 2.0) > 0.5;
        // With few real samples around, their spread is uncertain.
        float unsure = 1.0 + GUESS_REACH * (1.0 - trusted / 9.0);
        float reach = is_still ? STILL_REACH * unsure : MOTION_REACH * unsure * seen;
        old.rgb =
            clamp(old.rgb, mean - deviation * reach - 0.002, mean + deviation * reach + 0.002);
        old.w = min(old.w, is_still ? STILL_MEMORY : mix(0.3, MOTION_MEMORY, seen));
    }
    output.write(float4((old.rgb * old.w + sum) / (old.w + weights), old.w + weights), at);
}
