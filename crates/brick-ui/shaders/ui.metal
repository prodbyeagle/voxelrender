#include <metal_stdlib>
using namespace metal;

// `Quad` in `src/painter.rs`. Positions are in pixels from the top left.
struct Quad {
    float4 rect;   // x, y, width, height.
    float4 clip;   // Left, top, right, bottom.
    float4 color;  // Not multiplied by alpha, like all others.
    float4 border; // The outline.
    float4 light;  // A line along the upper edge.
    float4 shade;  // A line along the lower edge.
    float4 side;   // What one sees of its lower side.
    float4 atlas;  // Position and size in the atlas. A width of 0 makes a shape instead.
    float radius;
    float border_width;
    float depth; // How high the lower side is.
    float pixel; // Size of the steps that everything is made of.
    uint pattern;
    uint unused[3];
};

// `Pattern` in `src/painter.rs`.
constant uint BRICKS = 1;

struct Corner {
    float4 position [[position]];
    float2 local; // From the upper left corner of the rectangle.
    float2 atlas;
    float4 clip [[flat]];
    float2 texel [[flat]]; // Size of a pixel on screen, in the atlas.
    uint quad [[flat]];
};

vertex Corner quad_vertex(uint corner [[vertex_id]], uint i [[instance_id]],
                          const device Quad *quads [[buffer(0)]],
                          constant float2 &screen [[buffer(1)]]) {
    const device Quad &quad = quads[i];
    float2 share = float2(corner & 1, corner >> 1);
    float2 position = quad.rect.xy + share * quad.rect.zw;

    Corner out;
    out.position = float4(position / screen * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    out.local = share * quad.rect.zw;
    out.atlas = quad.atlas.xy + share * quad.atlas.zw;
    out.clip = quad.clip;
    out.texel = quad.atlas.zw / quad.rect.zw;
    out.quad = i;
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

// A random number from 0 to 1 for a place.
static float random(int2 at) {
    uint state = uint(at.x) * 73856093u ^ uint(at.y) * 19349663u;
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28) + 4)) ^ state) * 277803737u;
    return float((word >> 22 ^ word) & 0xFFFF) / 65535.0;
}

// Whether a point belongs to a rectangle whose corners are quarter circles of square steps.
static bool covers(float2 at, float2 size, float radius, float pixel) {
    float2 half_size = size * 0.5;
    float2 inward = half_size - abs(at - half_size);
    if (min(inward.x, inward.y) < 0.0) return false;
    radius = min(radius, min(half_size.x, half_size.y));
    if (max(inward.x, inward.y) >= radius) return true;
    float2 middle = (floor(inward / pixel) + 0.5) * pixel;
    return distance(middle, float2(radius)) <= radius;
}

static float3 blend(float3 below, float4 above) { return mix(below, above.rgb, above.a); }

// Rows of bricks, each moved by half of one against the last.
static float3 bricks(float2 at, const device Quad &quad) {
    const float2 brick = float2(18.0, 8.0);
    float2 place = floor(at / quad.pixel);
    int row = int(floor(place.y / brick.y));
    place.x += (row & 1) != 0 ? brick.x * 0.5 : 0.0;
    int2 number = int2(int(floor(place.x / brick.x)), row);
    float2 inside = place - float2(number) * brick;
    float3 color = quad.color.rgb * (0.94 + 0.12 * random(number));
    if (inside.x == brick.x - 1.0 || inside.y == brick.y - 1.0) return blend(color, quad.shade);
    return inside.y == 0.0 ? blend(color, quad.light) : color;
}

fragment float4 quad_fragment(Corner in [[stage_in]], const device Quad *quads [[buffer(0)]],
                              texture2d<float> atlas [[texture(0)]]) {
    if (any(in.position.xy < in.clip.xy) || any(in.position.xy > in.clip.zw)) discard_fragment();
    const device Quad &quad = quads[in.quad];
    if (quad.atlas.z != 0.0)
        return cut_out(atlas, in.atlas, in.texel) * float4(quad.color.rgb, 1.0) * quad.color.a;

    float2 at = in.local, size = quad.rect.zw;
    float outline = quad.border_width, pixel = quad.pixel, radius = quad.radius;
    if (!covers(at, size, radius, pixel)) discard_fragment();
    // The outline and the lines follow the steps of the corners: they are where the shape ends
    // close by.
    float2 out = select(float2(-1.0), float2(1.0), at > size * 0.5);
    if (outline > 0.0 && (!covers(at + float2(out.x * outline, 0.0), size, radius, pixel) ||
                          !covers(at + float2(0.0, out.y * outline), size, radius, pixel)))
        return float4(quad.border.rgb * quad.border.a, quad.border.a);

    float2 face = size - float2(0.0, quad.depth);
    if (quad.depth > 0.0 && !covers(at + float2(0.0, outline), face, radius, pixel) &&
        at.y > face.y * 0.5)
        return float4(quad.side.rgb * quad.side.a, quad.side.a);
    float3 color;
    if (quad.pattern == BRICKS) {
        color = bricks(at, quad);
    } else {
        color = quad.color.rgb;
        float reach = outline + pixel;
        if (quad.light.a > 0.0 && at.y < size.y * 0.5 &&
            !covers(at - float2(0.0, reach), size, radius, pixel))
            color = blend(color, quad.light);
        if (quad.shade.a > 0.0 && at.y > face.y * 0.5 &&
            !covers(at + float2(0.0, reach), face, radius, pixel))
            color = blend(color, quad.shade);
    }
    return float4(color * quad.color.a, quad.color.a);
}
