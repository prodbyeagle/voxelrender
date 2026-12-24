#include <metal_stdlib>
using namespace metal;

// `Quad` in `src/painter.rs`. Positions are in pixels from the top left.
struct Quad {
    float4 rect;   // x, y, width, height.
    float4 clip;   // Left, top, right, bottom.
    float4 color;  // Not multiplied by alpha.
    float4 border; // Color of the outline.
    float4 atlas;  // Position and size in the atlas. A width of 0 makes a shape instead.
    float radius;
    float border_width;
    float block; // Size of the steps that corners are made of.
    float bevel; // How much light falls on the upper edge, and is missing at the lower one.
};

struct Corner {
    float4 position [[position]];
    float2 local; // From the middle of the rectangle.
    float2 atlas;
    float4 color [[flat]];
    float4 border [[flat]];
    float4 clip [[flat]];
    float2 half_size [[flat]];
    float4 shape [[flat]]; // Radius, border width, block, bevel.
    float2 texel [[flat]]; // Size of a pixel on screen, in the atlas.
    bool is_shape [[flat]];
};

vertex Corner quad_vertex(uint corner [[vertex_id]], uint i [[instance_id]],
                          const device Quad *quads [[buffer(0)]],
                          constant float2 &screen [[buffer(1)]]) {
    const device Quad &quad = quads[i];
    float2 share = float2(corner & 1, corner >> 1);
    float2 half_size = quad.rect.zw * 0.5;
    float2 position = quad.rect.xy + share * quad.rect.zw;

    Corner out;
    out.position = float4(position / screen * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    out.local = (share * 2.0 - 1.0) * half_size;
    out.atlas = quad.atlas.xy + share * quad.atlas.zw;
    out.color = quad.color;
    out.border = quad.border;
    out.clip = quad.clip;
    out.half_size = half_size;
    out.shape = float4(min(quad.radius, min(half_size.x, half_size.y)), quad.border_width,
                       quad.block, quad.bevel);
    out.texel = quad.atlas.zw / quad.rect.zw;
    out.is_shape = quad.atlas.z == 0.0;
    return out;
}

// What a pixel on screen shows of a letter or a picture, multiplied by alpha. Each of their pixels
// stays a sharp square. Where its edge lies within a pixel on screen, that one gets a share of it.
static float4 cut_out(texture2d<float> atlas, float2 at, float2 texel) {
    float2 low = at - texel * 0.5, high = at + texel * 0.5;
    // Several, if those in the atlas are smaller than those on screen.
    int2 first = int2(floor(low)), last = int2(ceil(high)) - 1;
    float4 sum = 0.0;
    for (int y = first.y; y <= last.y; ++y) {
        for (int x = first.x; x <= last.x; ++x) {
            float2 corner = float2(x, y);
            float2 share = saturate((min(high, corner + 1.0) - max(low, corner)) / texel);
            float4 color = atlas.read(uint2(max(int2(x, y), 0)));
            sum += float4(color.rgb * color.a, color.a) * share.x * share.y;
        }
    }
    return saturate(sum);
}

// Whether a point belongs to the shape: a rectangle whose corners are quarter circles of blocks.
static bool covers(float2 at, float2 half_size, float radius, float block) {
    float2 inward = half_size - abs(at);
    if (min(inward.x, inward.y) < 0.0) return false;
    if (max(inward.x, inward.y) >= radius) return true;
    float2 middle = (floor(inward / block) + 0.5) * block;
    return distance(middle, float2(radius)) <= radius;
}

fragment float4 quad_fragment(Corner in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    float2 at = in.position.xy;
    if (any(at < in.clip.xy) || any(at > in.clip.zw)) discard_fragment();
    if (!in.is_shape)
        return cut_out(atlas, in.atlas, in.texel) * float4(in.color.rgb, 1.0) * in.color.a;
    float radius = in.shape.x, outline = in.shape.y, block = in.shape.z, bevel = in.shape.w;
    if (!covers(in.local, in.half_size, radius, block)) discard_fragment();

    // The outline and the lit edges follow the steps of the corners: they are where the shape ends
    // close by.
    float2 out = select(float2(-1.0), float2(1.0), in.local > 0.0);
    auto ends = [&](float2 by) { return !covers(in.local + by, in.half_size, radius, block); };
    if (outline > 0.0 && (ends(float2(out.x * outline, 0.0)) || ends(float2(0.0, out.y * outline))))
        return float4(in.border.rgb * in.border.a, in.border.a);
    float3 color = in.color.rgb;
    if (bevel != 0.0 && ends(float2(0.0, out.y * (outline + block)))) {
        // A negative one is for something sunk in, which is dark at the top.
        float light = -out.y * bevel;
        color = mix(color, float3(light > 0.0), abs(light));
    }
    return float4(color * in.color.a, in.color.a);
}
