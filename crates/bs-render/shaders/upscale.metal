// Turns a series of small images, each shifted by a different part of a pixel, into a large one.
// Does the same as MetalFX, in a fraction of the time, and tuned for the hard edges of voxels.

struct Upscale {
    float4 jitter; // Shift of this frame within a traced pixel.
    float2 size;   // Of the traced image.
    uint reset;    // 1 forgets all past frames.
    uint padding;
};

// How many frames' worth of samples a pixel remembers, at rest and in motion.
constant float REST_MEMORY = 24.0;
constant float MOTION_MEMORY = 5.0;

// Averages are taken with bright colors toned down. A single very bright sample would otherwise
// outweigh all others and make edges flicker.
static float3 tone_down(float3 c) {
    return c / (1.0 + luminance(c));
}

static float3 tone_up(float3 c) {
    return c / max(1.0 - luminance(c), 1e-3);
}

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
    float4 sum = history.sample(linear, middle) * (w12.x * w12.y)
        + history.sample(linear, float2(middle.x, before.y)) * (w12.x * w0.y)
        + history.sample(linear, float2(middle.x, after.y)) * (w12.x * w3.y)
        + history.sample(linear, float2(before.x, middle.y)) * (w0.x * w12.y)
        + history.sample(linear, float2(after.x, middle.y)) * (w3.x * w12.y);
    float total = w12.x * w12.y + w12.x * (w0.y + w3.y) + w12.y * (w0.x + w3.x);
    return max(sum / total, 0.0);
}

kernel void upscale(constant Upscale &constants [[buffer(0)]],
                    texture2d<float, access::read> colors [[texture(0)]],
                    texture2d<float, access::read> depths [[texture(1)]],
                    texture2d<float, access::read> motions [[texture(2)]],
                    texture2d<float, access::sample> history [[texture(3)]],
                    texture2d<float, access::write> output [[texture(4)]],
                    uint2 at [[thread_position_in_grid]]) {
    float2 screen = float2(output.get_width(), output.get_height());
    float2 ratio = screen / constants.size;
    // This pixel's middle, in traced pixels.
    float2 here = (float2(at) + 0.5) / ratio;
    int2 nearest = int2(floor(here - constants.jitter.xy));
    int2 last = int2(constants.size) - 1;

    // At rest there is time to collect only samples that fit exactly.
    float2 drift = motions.read(uint2(clamp(nearest, 0, last))).xy * ratio;
    float speed = saturate(length(drift) * 2.0);
    float sharpness = mix(3.0, 2.0, speed);

    float3 sum = 0.0;
    float weights = 0.0;
    float3 mean = 0.0;
    float3 square = 0.0;
    float closest = -1.0;
    int2 front = nearest;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 tap = clamp(nearest + int2(x, y), 0, last);
            float3 color = tone_down(colors.read(uint2(tap)).rgb);
            // Samples count by how close they are to the middle of this pixel.
            float2 gap = (float2(nearest + int2(x, y)) + 0.5 + constants.jitter.xy - here) * ratio;
            float weight = exp(-sharpness * dot(gap, gap)) + 1e-5;
            sum += color * weight;
            weights += weight;
            mean += color;
            square += color * color;
            // Edges move with what is in front.
            float depth = depths.read(uint2(tap)).x;
            if (depth > closest) {
                closest = depth;
                front = tap;
            }
        }
    }
    mean /= 9.0;
    float3 deviation = sqrt(max(square / 9.0 - mean * mean, 0.0));

    float2 motion = motions.read(uint2(front)).xy * ratio;
    float2 before = float2(at) + 0.5 + motion;
    speed = saturate(length(motion) * 2.0);
    float4 old = 0.0;
    if (!constants.reset && all(before > 0.0) && all(before < screen)) {
        old = speed == 0.0 ? history.read(at) : read_history(history, before);
        // Colors that no longer occur around here are out of date: something moved or appeared.
        float reach = mix(2.5, 1.1, speed);
        float3 limited = clamp(old.rgb, mean - deviation * reach, mean + deviation * reach);
        float change = length(limited - old.rgb) / (length(deviation) + 0.02);
        old.rgb = limited;
        old.w = min(old.w, mix(REST_MEMORY, MOTION_MEMORY, speed)) * (1.0 - 0.9 * saturate(change));
    }
    output.write(float4((old.rgb * old.w + sum) / (old.w + weights), old.w + weights), at);
}
