// Smooths the light: first by averaging over past frames, then by blurring across neighbors that belong to the same surface (after SVGF, Schied et al. 2017).

// Frames to average where the wind moves something.
constant float SWAYING_HISTORY = 12.0;

// Works at the low resolution of the light. See `pixel_uv`.
static float2 light_uv(int2 at, constant Frame &frame) {
    return pixel_uv(uint2(at) * frame.light_step, frame);
}

// The same for the last frame.
static float2 old_light_uv(int2 at, constant Frame &frame) {
    return (float2(at) * float(frame.light_step) + 0.5 + frame.jitter.zw) / float2(frame.size);
}

// Blends this frame's light with the history of the same point on the same surface.
// `history` holds light and sample count. `moments` holds the mean and mean square of luminance.
kernel void accumulate(const device Material *materials [[buffer(0)]],
                       constant Frame &frame [[buffer(1)]],
                       texture2d<float, access::read> light [[texture(0)]],
                       texture2d<uint, access::read> surfaces [[texture(1)]],
                       texture2d<uint, access::read> old_surfaces [[texture(2)]],
                       texture2d<float, access::read> old_history [[texture(3)]],
                       texture2d<float, access::read> old_moments [[texture(4)]],
                       texture2d<float, access::write> history [[texture(5)]],
                       texture2d<float, access::write> moments [[texture(6)]],
                       texture2d<float, access::write> filtered [[texture(7)]],
                       uint2 at [[thread_position_in_grid]]) {
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material == 0) {
        history.write(float4(0.0), at);
        moments.write(float4(0.0), at);
        filtered.write(float4(0.0), at);
        return;
    }
    float3 position = surface_position(frame.camera, light_uv(int2(at), frame), surface.t);
    float3 normal = face_normal(surface.face);
    int2 size = int2(history.get_width(), history.get_height());

    float2 old_uv = project(frame.previous, position);
    float2 pixel = (old_uv * float2(frame.size) - 0.5 - frame.jitter.zw) / float(frame.light_step);

    // Take the closest match among the four nearest pixels. Blending them instead would blur
    // details the size of a voxel a little more every frame the camera moves.
    float4 old = 0.0;
    float2 old_moment = 0.0;
    if (frame.history > 0 && old_uv.x >= 0.0) {
        int2 corner = int2(floor(pixel));
        float closest = INFINITY;
        int2 best = -1;
        // Where voxels are bigger than pixels, history must come from the same voxel, or light
        // would creep into the small shadows that voxels cast on each other.
        float pixel_size =
            surface.t * float(frame.light_step) * length(frame.camera.up.xyz) / float(frame.size.y);
        float voxel_size = float(1 << surface.level);
        bool is_plant = surface.face == PLANT_FACE;
        bool voxels_visible = pixel_size < 0.35 * voxel_size && !is_plant;
        float3 low = frame.rings[surface.level].low.xyz;
        float3 voxel = floor((position - low) / voxel_size - normal * 0.5);
        for (int i = 0; i < 4; i++) {
            int2 tap = corner + int2(i & 1, i >> 1);
            if (any(tap < 0) || any(tap >= size)) continue;
            Surface other = unpack_surface(old_surfaces.read(uint2(tap)).xy);
            if ((other.material != surface.material && !is_plant) || other.face != surface.face ||
                other.level != surface.level)
                continue;
            float3 place = surface_position(frame.previous, old_light_uv(tap, frame), other.t);
            if (voxels_visible && any(floor((place - low) / voxel_size - normal * 0.5) != voxel))
                continue;
            float3 gap = place - position;
            if (abs(dot(gap, normal)) > surface_tolerance(surface)) continue;
            if (length_squared(gap) < closest) {
                closest = length_squared(gap);
                best = tap;
            }
        }
        if (best.x >= 0) {
            old = old_history.read(uint2(best));
            old_moment = old_moments.read(uint2(best)).xy;
        }
    }

    float4 arriving = light.read(at);
    float3 sample = arriving.rgb;
    bool sways = arriving.w > 0.0;
    float l = luminance(sample);
    // Reflections slide across the surface as the camera moves, so old ones are soon wrong.
    bool sliding = materials[surface.material].reflectance > 0.0 && frame.history <= 64;
    float memory = sliding ? 6.0 : float(frame.history);
    // The shadows of plants move. Averaged over a long time, they would smear.
    if (sways) memory = min(memory, SWAYING_HISTORY);
    float count = min(old.w, memory) + 1.0;
    float3 color = mix(old.rgb, sample, 1.0 / count);
    float2 moment = mix(old_moment, float2(l, l * l), 1.0 / count);
    history.write(float4(color, count), at);
    moments.write(float4(moment, 0.0, 0.0), at);

    // Variance of the average. Short histories underestimate it, so assume the worst for them.
    float variance = max(moment.y - moment.x * moment.x, 0.0) / count;
    if (count < 8.0) variance = max(variance, (0.25 + moment.y) / count);
    // The sign tells `compose` about the wind.
    variance += 1e-4;
    filtered.write(float4(color, sways ? -variance : variance), at);
}

struct FilterStep {
    Frame frame;
    uint4 spacing; // Pixels between taps.
};

// One pass of an edge-avoiding à-trous blur (Dammertz et al. 2010). Alpha carries the variance,
// which limits the blur where the image is already clean.
kernel void blur(constant FilterStep &constants [[buffer(0)]],
                 texture2d<float, access::read> input [[texture(0)]],
                 texture2d<uint, access::read> surfaces [[texture(1)]],
                 texture2d<float, access::write> output [[texture(2)]],
                 uint2 at [[thread_position_in_grid]]) {
    constant Frame &frame = constants.frame;
    int spacing = int(constants.spacing.x);
    float4 center = input.read(at);
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material == 0) {
        output.write(center, at);
        return;
    }
    float3 position = surface_position(frame.camera, light_uv(int2(at), frame), surface.t);
    float3 normal = face_normal(surface.face);
    int2 size = int2(output.get_width(), output.get_height());
    float tolerance = surface_tolerance(surface);
    float center_luminance = luminance(center.rgb);
    float side = center.w < 0.0 ? -1.0 : 1.0;
    center.w = abs(center.w);
    float deviation = 2.0 * sqrt(center.w) + 1e-3;

    const float kernel_weights[3] = {0.375, 0.25, 0.0625};
    float4 sum = center * float2(0.140625, 0.019775390625).xxxy;
    float total = 0.140625;
    float total_squared = 0.019775390625;
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) {
            int2 tap = int2(at) + int2(x, y) * spacing;
            if ((x == 0 && y == 0) || any(tap < 0) || any(tap >= size)) continue;
            Surface other = unpack_surface(surfaces.read(uint2(tap)).xy);
            if (other.material == 0 || other.face != surface.face) continue;
            float3 q = surface_position(frame.camera, light_uv(tap, frame), other.t);
            float distance = abs(dot(q - position, normal)) / tolerance;
            float4 value = input.read(uint2(tap));
            value.w = abs(value.w);
            float contrast = abs(luminance(value.rgb) - center_luminance) / deviation;
            float weight =
                kernel_weights[abs(x)] * kernel_weights[abs(y)] * exp(-distance * 0.5 - contrast);
            sum += value * float2(weight, weight * weight).xxxy;
            total += weight;
            total_squared += weight * weight;
        }
    }
    output.write(float4(sum.rgb / total, side * sum.w / (total * total)), at);
}
