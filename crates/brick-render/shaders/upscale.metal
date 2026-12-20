// Turns a series of small images, each shifted by a different part of a pixel, into a large one.
// Does the same as MetalFX, in a fraction of the time, and tuned for the hard edges of voxels.

// How many frames' worth of samples a pixel remembers, while nothing changes and otherwise.
constant float STILL_MEMORY = 120.0;
// The same where pixels take turns, so that only every fourth frame adds one.
constant float STILL_TURNS = 24.0;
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
// The same while nothing changes. All pixels get their turn soon then, and the image becomes exact.
constant float STILL_GUESS_WEIGHT = 0.002;
// How much further colors may be off where all pixels are guessed.
constant float GUESS_REACH = 3.5;

// Reads between pixels with a Catmull-Rom curve, which stays sharp where plain blending gets
// softer with every frame. The corners weigh so little that they can be left out.
static half4 read_history(texture2d<half, access::sample> history, float2 at) {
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
    half4 sum = history.sample(linear, middle) * half(w12.x * w12.y) +
                history.sample(linear, float2(middle.x, before.y)) * half(w12.x * w0.y) +
                history.sample(linear, float2(middle.x, after.y)) * half(w12.x * w3.y) +
                history.sample(linear, float2(before.x, middle.y)) * half(w0.x * w12.y) +
                history.sample(linear, float2(after.x, middle.y)) * half(w3.x * w12.y);
    half total = half(w12.x * w12.y + w12.x * (w0.y + w3.y) + w12.y * (w0.x + w3.x));
    // Such a curve overshoots at edges. Repeated every frame, that would build up to stripes, so
    // stay between the four pixels around.
    uint2 corner = uint2(clamp(center - 0.5, 0.0, size - 2.0));
    half4 a = history.read(corner);
    half4 b = history.read(corner + uint2(1, 0));
    half4 c = history.read(corner + uint2(0, 1));
    half4 d = history.read(corner + uint2(1, 1));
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
                    texture2d<half, access::read> colors [[texture(0)]],
                    texture2d<float, access::read> depths [[texture(1)]],
                    texture2d<float, access::sample> old_depths [[texture(2)]],
                    texture2d<half, access::sample> history [[texture(3)]],
                    texture2d<half, access::write> output [[texture(4)]],
                    uint2 at [[thread_position_in_grid]]) {
    float2 screen = float2(output.get_width(), output.get_height());
    float2 traced = float2(frame.size);
    float2 ratio = screen / traced;
    float2 jitter = frame.jitter.xy;
    // This pixel's middle, in traced pixels.
    float2 here = (float2(at) + 0.5) / ratio;
    int2 nearest = int2(floor(here - jitter));
    int2 last = int2(frame.size) - 1;

    // Samples count by how close they are to the middle of this pixel. That works out the same for
    // rows and columns, so three weights for each are enough.
    float2 off = (float2(nearest) + 0.5 + jitter - here) * ratio;
    float3 off_x = off.x + float3(-1.0, 0.0, 1.0) * ratio.x;
    float3 off_y = off.y + float3(-1.0, 0.0, 1.0) * ratio.y;
    half3 near_x = half3(exp(-SHARPNESS * off_x * off_x));
    half3 near_y = half3(exp(-SHARPNESS * off_y * off_y));
    half doubt = half(frame.is_still ? STILL_GUESS_WEIGHT : GUESS_WEIGHT);
    half3 sum = 0.0h;
    half weights = 0.0h;
    half3 mean = 0.0h;
    half3 square = 0.0h;
    half trusted = 0.0h;
    half middle = 0.0h;
    for (int y = 0; y < 3; y++) {
        for (int x = 0; x < 3; x++) {
            int2 tap = clamp(nearest + int2(x, y) - 1, 0, last);
            // `compose` has toned these down.
            half4 color = colors.read(uint2(tap));
            half trust = color.a > 1.5h ? doubt : 1.0h;
            half weight = (near_x[x] * near_y[y] + 1e-4h) * trust;
            sum += color.rgb * weight;
            weights += weight;
            half3 part = color.rgb * trust;
            mean += part;
            square += color.rgb * part;
            trusted += trust;
            if (x == 1 && y == 1) middle = color.a;
        }
    }
    mean /= trusted;
    half3 deviation = sqrt(max(square / trusted - mean * mean, 0.0h));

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

    half4 old = 0.0h;
    if (frame.history > 0 && all(uv > 0.0) && all(uv < 1.0)) {
        bool moves = speed > 0.01;
        old = moves ? read_history(history, before) : history.read(at);
        float seen = 1.0;
        if (moves) seen = seen_before(old_depths, uv * traced - frame.jitter.zw, old_depth);
        // What was hidden until now must not keep the color of what hid it. Elsewhere, colors that
        // are far from anything around here are out of date, unless nothing can have changed.
        bool is_still = frame.is_still && fmod(middle, 2.0h) > 0.5h;
        if (is_still && middle > 1.5h && old.w > 1.0h) {
            // Nothing new is known about this pixel, and nothing has changed. Its turn comes soon.
            output.write(old, at);
            return;
        }
        // With few real samples around, their spread is uncertain.
        half unsure = 1.0h + half(GUESS_REACH) * (1.0h - trusted / 9.0h);
        half reach = is_still ? half(STILL_REACH) : half(MOTION_REACH * seen);
        half3 room = deviation * (reach * unsure) + 0.002h;
        // Where pixels take turns at rest, too few around are new to tell.
        bool takes_turns = is_still && frame.guesses;
        if (!takes_turns) old.rgb = clamp(old.rgb, mean - room, mean + room);
        old.w = min(old.w, half(takes_turns ? STILL_TURNS
                                : is_still  ? STILL_MEMORY
                                            : mix(0.3, MOTION_MEMORY, seen)));
    }
    half total = old.w + weights;
    output.write(half4((old.rgb * old.w + sum) / total, total), at);
}
