#include <metal_stdlib>
using namespace metal;

// `Quad` in `src/painter.rs`. Positions are in pixels from the top left.
struct Quad {
    float4 rect;   // x, y, width, height.
    float4 clip;   // Left, top, right, bottom.
    float4 color;  // Not multiplied by alpha.
    float4 border; // Color of the outline.
    float4 under;  // Color of the layer at the bottom. An alpha of 0 means that there is none.
    float4 atlas;  // Position and size in the atlas. A width of 0 makes a shape instead.
    float radius;
    float border_width;
    float block;  // Size of the steps that corners are made of.
    float bevel;  // How much light falls on the upper edge, and is missing at the lower one.
    float tip;    // How far it ends in a point, to the right, or to the left if negative.
    float ragged; // How far voxels are missing at the lower edge.
    float voxel;  // Size of the voxels it is made of.
    float grain;  // How much those differ.
    uint pattern;
    uint seed;
    uint2 unused;
};

// `Pattern` in `src/painter.rs`.
constant uint PLAIN = 0;
constant uint VOXELS = 1;
constant uint WOOD = 2;
constant uint UPRIGHT_WOOD = 3;
constant uint TURF = 4;
constant uint GLOW = 5;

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
static float random(int2 at, uint seed) {
    uint state = uint(at.x) * 73856093u ^ uint(at.y) * 19349663u ^ seed * 83492791u;
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28) + 4)) ^ state) * 277803737u;
    return float((word >> 22 ^ word) & 0xFFFF) / 65535.0;
}

// Whether a point belongs to the shape: a rectangle whose corners are quarter circles of blocks.
// It may end in a point at one side, and may miss voxels at the bottom.
static bool covers(float2 at, const device Quad &quad) {
    float2 size = quad.rect.zw, half_size = size * 0.5;
    float2 inward = half_size - abs(at - half_size);
    if (quad.tip != 0.0 && (at.x > half_size.x) == (quad.tip > 0.0)) {
        float off = floor((half_size.y - max(inward.y, 0.0)) / quad.block) * quad.block;
        inward.x -= floor(abs(quad.tip) * off / half_size.y / quad.block) * quad.block;
    }
    if (quad.ragged > 0.0 && at.y > half_size.y) {
        int column = int(floor(at.x / quad.voxel));
        // More is missing at the sides, so that it looks broken off.
        float aside = saturate(1.0 - inward.x / (quad.voxel * 7.0));
        float missing = random(int2(column, 91), quad.seed) * 0.55 + aside * 0.6;
        inward.y -= floor(min(missing, 1.0) * quad.ragged / quad.voxel) * quad.voxel;
    }
    if (min(inward.x, inward.y) < 0.0) return false;
    float radius = min(quad.radius, min(half_size.x, half_size.y));
    if (max(inward.x, inward.y) >= radius) return true;
    float2 middle = (floor(inward / quad.block) + 0.5) * quad.block;
    return distance(middle, float2(radius)) <= radius;
}

// How bright a place is compared to the rest, so that one can see what it is made of.
static float shade(float2 at, const device Quad &quad) {
    if (quad.pattern == WOOD || quad.pattern == UPRIGHT_WOOD) {
        // Fibers of different lengths, side by side.
        float2 along = quad.pattern == WOOD ? at : at.yx;
        int fiber = int(floor(along.y / (quad.block * 2.0)));
        float start = random(int2(fiber, 5), quad.seed) * 60.0;
        float length = 9.0 + 16.0 * random(int2(fiber, 6), quad.seed);
        int piece = int(floor((floor(along.x / quad.block) + start) / length));
        float each = random(int2(fiber, piece + 20), quad.seed);
        float all = random(int2(fiber, 7), quad.seed);
        return 1.0 + quad.grain * (each * 0.6 + all * 0.4 - 0.5);
    }
    // Every voxel has a slightly different shade, as in the world.
    int2 voxel = int2(floor(at / quad.voxel));
    return 1.0 + quad.grain * (random(voxel, quad.seed) - 0.5);
}

// Turf at the upper edge of something: a layer of voxels, and more of them that hang down.
static float4 turf(float2 at, const device Quad &quad) {
    int2 voxel = int2(floor(at / quad.voxel));
    float hangs = random(int2(voxel.x, 33), quad.seed);
    float deep = max(quad.rect.w / quad.voxel - 1.0, 0.0);
    if (float(voxel.y) > 1.0 + floor(hangs * hangs * deep)) return 0.0;
    float3 color = quad.color.rgb * shade(at, quad);
    if (at.y < quad.block) color = mix(color, float3(1.0), quad.bevel);
    // Less light arrives below.
    color *= 1.0 - 0.13 * float(voxel.y);
    return float4(saturate(color) * quad.color.a, quad.color.a);
}

// Light around something, in steps. It reaches as far as the shape is larger than that: `radius`.
static float4 glow(float2 at, const device Quad &quad) {
    float2 middle = (floor(at / quad.block) + 0.5) * quad.block;
    float2 half_size = quad.rect.zw * 0.5;
    float2 out = max(abs(middle - half_size) - (half_size - quad.radius), 0.0);
    float share = saturate(1.0 - length(out) / quad.radius);
    float alpha = quad.color.a * share * share;
    return float4(quad.color.rgb * alpha, alpha);
}

fragment float4 quad_fragment(Corner in [[stage_in]], const device Quad *quads [[buffer(0)]],
                              texture2d<float> atlas [[texture(0)]]) {
    if (any(in.position.xy < in.clip.xy) || any(in.position.xy > in.clip.zw)) discard_fragment();
    const device Quad &quad = quads[in.quad];
    if (quad.atlas.z != 0.0)
        return cut_out(atlas, in.atlas, in.texel) * float4(quad.color.rgb, 1.0) * quad.color.a;
    if (quad.pattern == TURF) return turf(in.local, quad);
    if (quad.pattern == GLOW) return glow(in.local, quad);
    float outline = quad.border_width;
    // Most of it is far from every edge.
    float2 inward = min(in.local, quad.rect.zw - in.local);
    float edge = max(quad.radius, outline + quad.block) + quad.block;
    bool is_inside = all(inward > edge + float2(abs(quad.tip), 0.0)) &&
                     in.local.y < quad.rect.w - quad.ragged - edge;
    if (!is_inside && !covers(in.local, quad)) discard_fragment();

    // The outline and the lit edges follow the steps of the corners: they are where the shape ends
    // close by.
    float2 out = select(float2(-1.0), float2(1.0), in.local > quad.rect.zw * 0.5);
    auto ends = [&](float2 by) { return !covers(in.local + by, quad); };
    if (!is_inside && outline > 0.0 &&
        (ends(float2(out.x * outline, 0.0)) || ends(float2(0.0, out.y * outline))))
        return float4(quad.border.rgb * quad.border.a, quad.border.a);
    float3 color = quad.color.rgb;
    if (quad.under.a > 0.0) {
        // Soil turns into rock, with some of each in between.
        float2 voxel = floor(in.local / quad.voxel);
        float down = (voxel.y + 0.5) * quad.voxel / quad.rect.w;
        float wave = 0.025 * sin(voxel.x * 0.11 + float(quad.seed & 63));
        float is_rock = step(0.64 + wave + 0.05 * (random(int2(voxel), quad.seed + 1) - 0.5), down);
        color = mix(color, quad.under.rgb, is_rock);
    }
    if (quad.pattern != PLAIN) color *= shade(in.local, quad);
    if (!is_inside && quad.bevel != 0.0 && ends(float2(0.0, out.y * (outline + quad.block)))) {
        // A negative one is for something sunk in, which is dark at the top.
        float light = -out.y * quad.bevel;
        color = mix(color, float3(light > 0.0), abs(light));
    }
    return float4(saturate(color) * quad.color.a, quad.color.a);
}
