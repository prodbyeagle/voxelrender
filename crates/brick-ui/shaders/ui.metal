#include <metal_stdlib>
using namespace metal;

// `Quad` in `src/painter.rs`. Positions are in pixels from the top left.
struct Quad {
    float4 rect;   // x, y, width, height.
    float4 clip;   // Left, top, right, bottom.
    float4 color;  // Not multiplied by alpha.
    float4 border; // Color of the outline.
    float4 glyph;  // Position and size in the atlas. A width of 0 makes a shape instead.
    float radius;
    float border_width;
    float softness; // Blurs the edge, for shadows.
    float padding;
};

struct Corner {
    float4 position [[position]];
    float2 local; // From the middle of the rectangle.
    float2 atlas;
    uint index [[flat]];
    float4 color [[flat]];
    float4 border [[flat]];
    float4 clip [[flat]];
    float2 half_size [[flat]];
    float3 shape [[flat]]; // Radius, border width, softness.
    bool is_glyph [[flat]];
};

vertex Corner quad_vertex(uint corner [[vertex_id]], uint i [[instance_id]],
                          const device Quad *quads [[buffer(0)]],
                          constant float2 &screen [[buffer(1)]]) {
    const device Quad &quad = quads[i];
    bool is_glyph = quad.glyph.z > 0.0;
    float2 share = float2(corner & 1, corner >> 1);
    float2 half_size = quad.rect.zw * 0.5;
    // Room for the smooth edge.
    float margin = is_glyph ? 0.0 : quad.softness + 1.0;
    float2 local = (share * 2.0 - 1.0) * (half_size + margin);
    float2 position = quad.rect.xy + half_size + local;

    Corner out;
    out.position = float4(position / screen * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    out.local = local;
    out.atlas = quad.glyph.xy + share * quad.glyph.zw;
    out.index = i;
    out.color = quad.color;
    out.border = quad.border;
    out.clip = quad.clip;
    out.half_size = half_size;
    out.shape = float3(min(quad.radius, min(half_size.x, half_size.y)), quad.border_width,
                       quad.softness);
    out.is_glyph = is_glyph;
    return out;
}

fragment float4 quad_fragment(Corner in [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    float2 at = in.position.xy;
    if (any(at < in.clip.xy) || any(at > in.clip.zw)) discard_fragment();
    if (in.is_glyph) {
        // Glyphs lie on whole pixels, so each one maps to exactly one in the atlas.
        float coverage = atlas.read(uint2(in.atlas)).r;
        float alpha = in.color.a * coverage;
        return float4(in.color.rgb * alpha, alpha);
    }
    float radius = in.shape.x;
    float2 q = abs(in.local) - in.half_size + radius;
    float distance = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    float softness = in.shape.z;
    float inside = softness > 0.0 ? 1.0 - smoothstep(-softness, softness, distance)
                                  : saturate(0.5 - distance);
    float edge = in.shape.y > 0.0 ? saturate(0.5 + distance + in.shape.y) * in.border.a : 0.0;
    // The outline lies over the filling.
    float alpha = in.color.a * (1.0 - edge) + edge;
    float3 color = in.color.rgb * in.color.a * (1.0 - edge) + in.border.rgb * edge;
    return float4(color, alpha) * inside;
}
