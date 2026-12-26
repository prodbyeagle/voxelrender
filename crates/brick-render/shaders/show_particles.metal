// Gives the pixels that particles cover their light. See `particles.metal` in `brick-particles`.
//
// This happens inside of the steps that read the image anyway, for bloom and in the end. Reading and
// writing it once more for particles would take longer than working all of them out.

struct Paint {
    packed_float3 albedo;
    float emission;
    float even;
};

// What a pixel shows of a particle.
static float3 particle_color(constant Frame &frame, const device Paint *colors, uint packed,
                             float distance, float3 d) {
    constant Light &light = frame.light;
    // The three sides that face the camera, each by how much of it one sees.
    float3 seen = abs(d);
    uint side = packed & 3;
    if (side != DOT_MIXED) seen = float3(side == uint3(0, 1, 2));
    seen /= seen.x + seen.y + seen.z;
    float3 n = -sign(d);
    // The same as `ambient` and `sunlight_share` for all three at once.
    float3 facing = frame.shadows ? max(n * light.sun.xyz, 0.0) : 0.6;
    float3 arriving =
        ambient(float3(0.0, seen.y * n.y, 0.0), light) + light.sunlight.rgb * dot(seen, facing);
    Paint paint = colors[packed >> 5 & 1023];
    // As bright as level ground, or a little less.
    float3 above = ambient(float3(0.0, 1.0, 0.0), light) +
                   light.sunlight.rgb * (0.8 * sunlight_share(float3(0.0, 1.0, 0.0), frame));
    arriving = mix(arriving, above, paint.even);
    float shade = 0.82 + 0.36 * float(packed >> 2 & 7) / 7.0;
    float3 color =
        float3(paint.albedo) * shade * (arriving + paint.emission * light.glow.w * frame.dimmed);
    float t = distance / dot(d, frame.camera.forward.xyz);
    return mix(air_color(d, light), color, clear_air(frame.camera.position.xyz, d, t, frame));
}

// The color of the particle that covers a pixel of the screen, and whether there is one in w.
static float4 particle_at(constant Frame &frame, const device Paint *colors, uint packed,
                          texture2d<float, access::read> depths, float2 uv) {
    if (packed == 0) return 0.0;
    float distance = dot_distance(packed) / voxel_meters(frame);
    uint2 traced = min(uint2(uv * float2(frame.size)), frame.size - 1);
    if (depths.read(traced).r * distance >= 1.0) return 0.0;
    return float4(particle_color(frame, colors, packed, distance, view_ray(frame.camera, uv)), 1.0);
}
