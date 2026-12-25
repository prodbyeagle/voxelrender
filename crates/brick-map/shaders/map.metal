// Draws the map. See `src/lib.rs`.
//
// First, `prepare_field` works out how high every cell of the window is in this very frame, while
// cells rise or change their shape, and where fog hides them. Then `cast_shadows` finds how far up the shadow of others
// reaches in each. From both, vertex shaders make columns, without any list of shapes.
#include <metal_stdlib>
using namespace metal;

constant int TILE = 32; // As in `src/tiles.rs`.
constant int TILE_CELLS = TILE * TILE;
constant int WATER_STEP = 4;
constant int WATER_SIDE = TILE / WATER_STEP + 1;
constant uint NO_TILE = 0xFFFFFFFF;
constant float NOWHERE = -1e9; // Height of cells that are not there.

constant uint AIR = 0; // As in `brick-world/src/material.rs`.
constant uint ICE = 12;

// The surface of water lies this share of a step below the lowest land.
constant float WATER_LOW = 0.35;
// How far shadows reach, in cells.
constant int SHADOW_CELLS = 44;

struct Scene {
    float4 eye;   // Relative to the corner of the window, in meters. w: the closest distance seen.
    float4 right; // Reaches the right edge of the image at distance 1; `up` likewise.
    float4 up;
    float4 forward;
    float4 focus; // The middle of the land, at the height that land comes down to. w: its radius.
    float4 cell;  // Width of a cell, height of a step, how far cells have their own shape, and how
                  // far the land has risen.
    int4 window;  // How many tiles there are along x and z, and how many cells.
    int4 origin;  // The first cell of the window in the world.
    float4 sun;
    float4 sunlight;
    float4 sky; // w: how much higher everything is than in the world.
    float4 bounce;
    float4 near;   // w: brightness of the stars.
    float4 far;    // w: time in seconds.
    float4 size;   // Of the image, in pixels. z: how much the background covers what is behind.
    float4 toward; // xy: level direction from the middle to the eye, z: how steeply it looks down.
    float4 fog;    // Turns places into squares of what is known: xy is added, and z multiplied
                   // before. w: how far what is new has cleared up.
    int4 fog_size; // Of the window of those squares. z: 1 if there is fog at all.
};

// One square of land, as in `src/tiles.rs`. What starts with `coarse` is what the next coarser level
// shows there. Heights are in steps.
struct Cell {
    short ground;
    short coarse_ground;
    ushort top;
    ushort coarse_top;
    uchar soil;
    uchar rock;
    uchar low;
    uchar high;
    uchar coarse_low;
    uchar coarse_high;
    uchar crown;
    uchar coarse_crown;
    uchar bark;
    uchar flags; // 1: water, 2: water in the coarser level.
    short foot; // Where the crown stands, seen from here: how much higher, and how many cells away.
    char foot_x;
    char foot_z;
    uchar stem; // How far bark reaches up in it. Leaves start there.
    uchar spare;
};

struct TilePlace {
    uint slot;
    float risen;
};

// A cell as it is in this frame, in meters.
struct Field {
    float top; // Of the ground or the water. `NOWHERE` if there is nothing.
    float low; // Of what stands on it. Both the same if nothing does.
    float high;
    float shade; // Everything below this is in the shadow of other cells.
    float known; // How well the land is, from 0 to 1. See `clear_of`.
    float there; // From 0 at the edge, where the land fades into the background, to 1.
};

constant Field NOTHING = {NOWHERE, NOWHERE, NOWHERE, NOWHERE, 0.0, 0.0};

struct Material {
    packed_float3 albedo;
    float emission;
    float reflectance;
};

static uint hash(int2 at, int salt = 0) {
    uint state = uint(at.x) * 73856093u ^ uint(at.y) * 19349663u ^ uint(salt) * 83492791u;
    state = state * 747796405u + 2891336453u;
    uint word = ((state >> ((state >> 28) + 4)) ^ state) * 277803737u;
    return word >> 22 ^ word;
}

static float random(int2 at, int salt = 0) { return float(hash(at, salt) & 0xFFFF) / 65535.0; }

static float noise(float2 at, int salt) {
    float2 low = floor(at);
    float2 t = at - low;
    t = t * t * (3.0 - 2.0 * t);
    int2 corner = int2(low);
    float4 values = float4(random(corner, salt), random(corner + int2(1, 0), salt),
                           random(corner + int2(0, 1), salt), random(corner + 1, salt));
    return mix(mix(values.x, values.y, t.x), mix(values.z, values.w, t.x), t.y);
}

// Noise that stays where it is in the world, however far the view zooms, with patches of about
// `size` meters. As that changes, patches of the next size take over from those of the last one.
static float patches(float2 meters, float size, float2 stretch, float2 drift, int salt) {
    float doublings = log2(size);
    float level = floor(doublings);
    float share = smoothstep(0.2, 0.8, doublings - level);
    float2 at = meters * stretch * exp2(-level);
    float result = 0.0;
    if (share < 1.0) result += (noise(at + drift, salt + int(level) * 17) - 0.5) * (1.0 - share);
    if (share > 0.0) {
        result += (noise(at * 0.5 + drift, salt + int(level) * 17 + 17) - 0.5) * share;
    }
    // Averages are flatter than what they are made of.
    return saturate(0.5 + result / sqrt(share * share + (1.0 - share) * (1.0 - share)));
}

// Lets something that goes from 0 to 1 start in the middle of the land and arrive at its edge last.
static float wave(float t, float away, float spread) {
    return saturate(t * (1.0 + spread) - spread * away);
}

// How far a place is from the middle of the land. 1 is the edge.
static float distance_from_middle(float2 at, constant Scene &scene) {
    return distance(at, scene.focus.xz) / scene.focus.w;
}

static float own_shape(float away, constant Scene &scene) {
    return smoothstep(0.0, 1.0, wave(scene.cell.z, min(away, 1.0), 0.8));
}

static const device Cell &cell_at(const device Cell *cells, const device TilePlace *places, int2 at,
                                  constant Scene &scene) {
    int2 tile = at / TILE;
    int2 local = at % TILE;
    uint slot = places[tile.x + tile.y * scene.window.x].slot;
    return cells[slot * TILE_CELLS + local.x + local.y * TILE];
}

// A little further than it should, and then back.
static float settle(float t) {
    float u = t - 1.0;
    return 1.0 + 2.2 * u * u * u + 1.2 * u * u;
}

// Bends the land for the view. The same as `Bend::apply` in `src/bend.rs`.
static float bent(float2 place, float top, constant Scene &scene) {
    float over = top - scene.focus.y;
    if (over <= 0.0) return top;
    float2 at = (place - scene.focus.xz) / scene.focus.w;
    over *= 1.0 - smoothstep(0.58, 0.94, length(at));
    float near = dot(at, scene.toward.xy);
    float limit =
        scene.focus.w * (0.15 + (near > 0.0 ? 0.16 : -1.1) * near) * scene.toward.z / 0.71;
    float excess = over - limit;
    if (excess <= 0.0) return scene.focus.y + over;
    float spring = limit * 0.3;
    return scene.focus.y + limit + spring * (1.0 - exp(-excess / spring));
}

// How well a place is known, between the squares that say so.
static float known_at(const device uchar2 *known, float2 place, constant Scene &scene) {
    float2 at = place * scene.fog.z + scene.fog.xy - 0.5;
    int2 corner = int2(floor(at));
    float2 t = at - float2(corner);
    float2 values[4];
    for (int i = 0; i < 4; i++) {
        int2 square = clamp(corner + int2(i & 1, i >> 1), 0, scene.fog_size.xy - 1);
        values[i] = float2(known[square.x + square.y * scene.fog_size.x]) / 255.0;
    }
    float2 value = mix(mix(values[0], values[1], t.x), mix(values[2], values[3], t.x), t.y);
    return mix(value.x, value.y, scene.fog.w);
}

// How much of the land one sees through the fog. Some blocks clear up sooner than others.
static float clear_of(float known, int2 world) {
    return smoothstep(0.32, 0.72, known + (random(world) - 0.5) * 0.22);
}

// The top of the fog, a sea of blocks that slowly rolls.
static float fog_top(float2 place, constant Scene &scene) {
    float2 meters = place + float2(scene.origin.xy) * scene.cell.x;
    float time = scene.far.w;
    float size = scene.focus.w * 0.30;
    float waves = patches(meters, size, 1.0, float2(0.05, 0.02) * time, 21) * 0.65 +
                  patches(meters, size * 0.3, 1.0, float2(-0.06, 0.07) * time, 22) * 0.35;
    return scene.focus.y + scene.focus.w * (0.075 * waves - 0.012);
}

kernel void
prepare_field(const device Cell *cells [[buffer(0)]], const device TilePlace *places [[buffer(1)]],
              device Field *field [[buffer(2)]], const device uchar2 *known [[buffer(3)]],
              constant Scene &scene [[buffer(4)]], uint2 position [[thread_position_in_grid]]) {
    int2 at = int2(position);
    device Field &result = field[at.x + at.y * scene.window.z];
    result = NOTHING;
    TilePlace place = places[at.x / TILE + at.y / TILE * scene.window.x];
    if (place.slot == NO_TILE) return;
    float2 middle = (float2(at) + 0.5) * scene.cell.x;
    float away = distance_from_middle(middle, scene);
    int2 world = at + scene.origin.xy;
    float ragged = random(world);
    // The land fades into the background, block by block.
    float there =
        1.0 - smoothstep(0.76, 0.985,
                         away + (random(world >> 1, 3) - 0.5) * 0.05 + (ragged - 0.5) * 0.03);
    if (there <= 0.0) return;
    float risen = min(wave(scene.cell.w, away * 0.9 + ragged * 0.1, 1.4), place.risen);
    if (risen <= 0.0) return;

    const device Cell &cell = cell_at(cells, places, at, scene);
    float step = scene.cell.y;
    float shape = own_shape(away, scene);
    float2 grounds = float2(cell.ground, cell.coarse_ground);
    float2 tops = select(grounds, float2(-WATER_LOW), bool2(cell.flags & 1, cell.flags & 2));
    float ground = mix(tops.y, tops.x, shape) * step;
    float top = bent(middle, ground, scene);
    // Trees stay upright where the ground bends: all of a crown moves with the ground at its foot.
    float foot = float(cell.foot) * step;
    float2 foot_place = middle + float2(cell.foot_x, cell.foot_z) * scene.cell.x;
    float moved = bent(foot_place, ground + foot, scene) - foot - top;
    float low = mix(float(cell.coarse_low), float(cell.low), shape) * step;
    float high = mix(float(cell.coarse_high), float(cell.high), shape) * step;
    // Things pop out of the ground once it is there.
    float grown = settle(saturate(risen * 2.5 - 1.5));
    float clear = 1.0;
    if (scene.fog_size.z != 0) {
        clear = known_at(known, middle, scene);
        // The land comes up out of the fog as a slope, and not as a cliff.
        top = mix(fog_top(middle, scene), top, smoothstep(0.12, 0.96, clear));
        grown *= smoothstep(0.5, 1.0, clear_of(clear, world));
    }
    top -= (1.0 - settle(risen)) * scene.focus.w * 0.45;
    // Nothing of it is below the ground.
    if (high > 0.0) high = max(high + moved, 0.0);
    if (low > 0.0) low = clamp(low + moved, 0.0, high);
    result = {top, top + low * grown, top + high * grown, NOWHERE, clear, there};
}

// Looks towards the sun. Whatever stands on the ground counts as if it reached down to it.
kernel void cast_shadows(device Field *field [[buffer(0)]], constant Scene &scene [[buffer(1)]],
                         uint2 position [[thread_position_in_grid]]) {
    int2 at = int2(position);
    device Field &own = field[at.x + at.y * scene.window.z];
    if (own.top == NOWHERE) return;
    float2 level = scene.sun.xz;
    float widest = max(abs(level.x), abs(level.y));
    float2 direction = level / widest;
    float rise = scene.sun.y / widest * scene.cell.x;
    float shade = NOWHERE;
    for (int i = 1; i <= SHADOW_CELLS; i++) {
        int2 next = int2(floor(float2(at) + 0.5 + direction * float(i)));
        if (any(next < 0) || any(next >= scene.window.zw)) break;
        const device Field &other = field[next.x + next.y * scene.window.z];
        shade = max(shade, max(other.top, other.high) - rise * float(i));
    }
    own.shade = shade;
}

struct Corner {
    float4 position [[position]];
    float3 place;
    float open;          // How much light from the sky gets there.
    uint cell [[flat]];  // By its place in the window.
    uint face [[flat]];  // 0 is the top, 1 faces along x, and 2 along z.
    float base [[flat]]; // Where a side starts.
    uint edges [[flat]]; // Of a top: one bit for each neighbor that is lower.
};

static float4 on_screen(float3 place, constant Scene &scene) {
    float3 offset = place - scene.eye.xyz;
    float depth = dot(offset, scene.forward.xyz);
    return float4(dot(offset, scene.right.xyz) / length_squared(scene.right.xyz),
                  dot(offset, scene.up.xyz) / length_squared(scene.up.xyz), scene.eye.w, depth);
}

static Field field_at(const device Field *field, int2 at, constant Scene &scene) {
    if (any(at < 0) || any(at >= scene.window.zw)) return NOTHING;
    return field[at.x + at.y * scene.window.z];
}

// How much a corner is shut in by the three cells around it that are higher.
static float corner_openness(float3 heights, float own, float step) {
    float3 above = saturate((heights - own) / (step * 3.0));
    return 1.0 - 0.6 * min(above.x + above.y + above.z * 0.7, 1.6) / 1.6;
}

static Corner nothing() {
    Corner out = {};
    return out;
}

struct Place {
    int2 at;
    uint quad;
    uint2 corner;
};

// Which cell, which of its rectangles, and which corner of that a vertex is.
static Place place_of(uint vertex_id, uint tile, constant Scene &scene) {
    uint cell = vertex_id / 12;
    uint rest = vertex_id % 12;
    int2 corner = int2(tile % uint(scene.window.x), tile / uint(scene.window.x)) * TILE;
    return {corner + int2(cell % TILE, cell / TILE), rest / 4, uint2(rest & 1, rest >> 1 & 1)};
}

// The neighbor on the side that faces the eye.
static int2 toward_eye(Place place, constant Scene &scene) {
    int axis = place.quad == 1 ? 0 : 1;
    float middle = (float(place.at[axis]) + 0.5) * scene.cell.x;
    int2 side = 0;
    side[axis] = (axis == 0 ? scene.eye.x : scene.eye.z) > middle ? 1 : -1;
    return side;
}

static float3 side_corner(Place place, int2 side, float bottom, float top, constant Scene &scene) {
    float2 at = float2(place.at);
    if (place.quad == 1) {
        at += float2(side.x > 0 ? 1.0 : 0.0, float(place.corner.x));
    } else {
        at += float2(float(place.corner.x), side.y > 0 ? 1.0 : 0.0);
    }
    return float3(at.x * scene.cell.x, place.corner.y ? top : bottom, at.y * scene.cell.x);
}

vertex Corner ground_vertex(uint vertex_id [[vertex_id]], uint instance [[instance_id]],
                            const device Field *field [[buffer(2)]],
                            const device uint *shown [[buffer(5)]],
                            constant Scene &scene [[buffer(6)]]) {
    Place place = place_of(vertex_id, shown[instance], scene);
    uint index = place.at.x + place.at.y * scene.window.z;
    Field own = field[index];
    if (own.top == NOWHERE) return nothing();
    Corner out;
    out.cell = index;
    out.face = place.quad;
    out.base = 0.0;
    out.edges = 0;
    float step = scene.cell.y;
    if (place.quad == 0) {
        float2 at = (float2(place.at) + float2(place.corner)) * scene.cell.x;
        out.place = float3(at.x, own.top, at.y);
        int2 side = int2(place.corner) * 2 - 1;
        float3 heights = {field_at(field, place.at + int2(side.x, 0), scene).top,
                          field_at(field, place.at + int2(0, side.y), scene).top,
                          field_at(field, place.at + side, scene).top};
        out.open = corner_openness(heights, own.top, step);
        const int2 sides[4] = {int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1)};
        for (uint i = 0; i < 4; i++) {
            float other = field_at(field, place.at + sides[i], scene).top;
            out.edges |= uint(other < own.top - step * 0.4) << i;
        }
    } else {
        int2 side = toward_eye(place, scene);
        float next = field_at(field, place.at + side, scene).top;
        // Beyond the edge. Nobody sees much of that, as the land has faded there.
        if (next == NOWHERE) next = own.top - step * 2.0;
        if (next >= own.top) return nothing();
        out.place = side_corner(place, side, next, own.top, scene);
        out.base = next;
        out.open = 1.0;
    }
    out.position = on_screen(out.place, scene);
    return out;
}

vertex Corner crown_vertex(uint vertex_id [[vertex_id]], uint instance [[instance_id]],
                           const device Field *field [[buffer(2)]],
                           const device uint *shown [[buffer(5)]],
                           constant Scene &scene [[buffer(6)]]) {
    Place place = place_of(vertex_id, shown[instance], scene);
    uint index = place.at.x + place.at.y * scene.window.z;
    Field own = field[index];
    if (own.top == NOWHERE || own.high <= own.low + scene.cell.y * 0.05) return nothing();
    Corner out;
    out.cell = index;
    out.face = place.quad;
    out.base = own.low;
    out.edges = 0;
    if (place.quad == 0) {
        float2 at = (float2(place.at) + float2(place.corner)) * scene.cell.x;
        out.place = float3(at.x, own.high, at.y);
        int2 side = int2(place.corner) * 2 - 1;
        float3 heights = {field_at(field, place.at + int2(side.x, 0), scene).high,
                          field_at(field, place.at + int2(0, side.y), scene).high,
                          field_at(field, place.at + side, scene).high};
        out.open = corner_openness(heights, own.high, scene.cell.y);
    } else {
        int2 side = toward_eye(place, scene);
        Field next = field_at(field, place.at + side, scene);
        float bottom = max(own.low, next.top);
        if (next.high > next.low && next.low <= bottom) bottom = max(bottom, next.high);
        if (bottom >= own.high) return nothing();
        out.place = side_corner(place, side, bottom, own.high, scene);
        out.open = 1.0;
    }
    out.position = on_screen(out.place, scene);
    return out;
}

// Fitted ACES curve by Krzysztof Narkowicz, as in the game.
static float3 tonemap(float3 x) {
    return saturate(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14));
}

static float3 srgb(float3 c) {
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, c * 12.92, c < 0.0031308);
}

static float4 finish(float3 color, float2 pixel) {
    // Hides the steps between the 256 shades of the display.
    int2 at = int2(pixel);
    float3 grain = float3(random(at, 1), random(at, 2), random(at, 3)) - 0.5;
    // Calmer than the game, or a whole forest of red mushrooms would be too much.
    float gray = dot(color, float3(0.2126, 0.7152, 0.0722));
    color = mix(float3(gray), color, 0.86) * 0.50;
    return float4(srgb(tonemap(color)) + grain / 255.0, 1.0);
}

// What is behind the land: a glow around it, and square stars that turn with the view.
static float3 backdrop(float2 pixel, constant Scene &scene) {
    float2 at = (pixel / scene.size.xy * 2.0 - 1.0) * float2(1.0, -1.0);
    float aspect = scene.size.x / scene.size.y;
    float2 from_middle = float2(at.x * min(aspect, 1.6), at.y + 0.12);
    float glow = exp(-dot(from_middle, from_middle) * 0.9);
    float3 color = mix(scene.far.rgb, scene.near.rgb, glow);

    float3 ray = normalize(scene.forward.xyz + scene.right.xyz * at.x + scene.up.xyz * at.y);
    // Stars on the sides of a cube, whose squares stay squares.
    float3 size = abs(ray);
    int axis = size.x > size.y ? (size.x > size.z ? 0 : 2) : (size.y > size.z ? 1 : 2);
    float2 on_side = float2(ray[(axis + 1) % 3], ray[(axis + 2) % 3]) / size[axis] * 90.0;
    int2 square = int2(floor(on_side));
    int side = axis * 2 + int(ray[axis] > 0.0);
    float star = random(square, side + 30);
    if (star > 0.985) {
        float width = 0.05 + 0.10 * random(square, side + 40);
        float2 off = abs(on_side - float2(square) - 0.5);
        float twinkle = 0.7 + 0.3 * sin(scene.far.w * (0.5 + star) + star * 9000.0);
        if (max(off.x, off.y) < width) {
            color += float3(0.75, 0.85, 1.0) * (scene.near.w * twinkle * 0.55 * (1.1 - glow));
        }
    }
    return color;
}

// Land that fades into the background towards its edge, over whatever is behind that.
static float4 finish_land(float3 color, float there, float2 pixel, constant Scene &scene) {
    float4 land = finish(color, pixel);
    if (there >= 1.0) return land;
    return land * there + finish(backdrop(pixel, scene), pixel) * (scene.size.z * (1.0 - there));
}

static float3 normal_of(uint face, float3 place, constant Scene &scene) {
    if (face == 0) return float3(0.0, 1.0, 0.0);
    float3 normal = 0.0;
    int axis = face == 1 ? 0 : 2;
    normal[axis] = scene.eye[axis] > place[axis] ? 1.0 : -1.0;
    return normal;
}

// Clouds that nobody sees, but whose shadows drift over the land.
static float cloud_shadow(float3 place, constant Scene &scene) {
    float2 meters = place.xz + float2(scene.origin.xy) * scene.cell.x;
    float2 drift = float2(-0.035, -0.012) * scene.far.w;
    float size = scene.focus.w * 0.45;
    float clouds = patches(meters, size, 1.0, drift, 1) * 0.65 +
                   patches(meters, size * 0.37, 1.0, drift * 2.7, 2) * 0.35;
    return 1.0 - 0.38 * smoothstep(0.56, 0.68, clouds);
}

static float3 light_on(float3 normal, float lit, float open, float3 place, constant Scene &scene) {
    float facing = max(dot(normal, scene.sun.xyz), 0.0);
    float3 around = mix(scene.bounce.rgb, scene.sky.rgb, normal.y * 0.5 + 0.5);
    return scene.sunlight.rgb * (facing * lit * cloud_shadow(place, scene)) + around * open;
}

static float3 albedo_of(const device Material *materials, uint material) {
    return float3(materials[material].albedo);
}

// The color of deep water, between the places of a tile where it is known.
static float3 deep_water(const device uint *waters, uint slot, int2 local) {
    int2 corner = local / WATER_STEP;
    float2 t = (float2(local % WATER_STEP) + 0.5) / float(WATER_STEP);
    const device uint *first =
        waters + slot * WATER_SIDE * WATER_SIDE + corner.x + corner.y * WATER_SIDE;
    float3 upper =
        mix(unpack_unorm4x8_to_float(first[0]).rgb, unpack_unorm4x8_to_float(first[1]).rgb, t.x);
    float3 lower = mix(unpack_unorm4x8_to_float(first[WATER_SIDE]).rgb,
                       unpack_unorm4x8_to_float(first[WATER_SIDE + 1]).rgb, t.x);
    float3 root = mix(upper, lower, t.y);
    return root * root;
}

// Water: its own color where it is deep, a light green blue at the shore, and a glitter.
static float3 water_color(float3 deep, const device Cell &cell, const device Field *field, int2 at,
                          float3 place, constant Scene &scene) {
    float3 shallow = deep * 1.3 + float3(0.015, 0.085, 0.095);
    float depth = -float(cell.ground) * scene.cell.y / scene.sky.w;
    float3 color = mix(shallow, deep, 1.0 - exp(-depth * 0.32));
    float time = scene.far.w;
    float2 world = float2(at + scene.origin.xy);
    // From -1 to 1, in long patches that drift.
    float2 meters = (world + 0.5) * scene.cell.x;
    float size = scene.focus.w * 0.10;
    float swell = patches(meters, size, float2(0.62, 1.55), float2(0.16, 0.10) * time, 11) +
                  patches(meters, size, float2(1.40, 0.72), float2(-0.07, -0.13) * time, 12) - 1.0;
    color *= 1.0 + 0.22 * swell;
    float sparkle = random(int2(world), int(time * 1.5 + random(int2(world), 9) * 4.0));
    if (swell > 0.30 && sparkle > 0.94) color += 0.12;
    // Foam where it meets the land.
    const int2 sides[4] = {int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1)};
    float shore = 0.0;
    for (int i = 0; i < 4; i++) {
        shore = max(shore, field_at(field, at + sides[i], scene).top - place.y);
    }
    if (shore > scene.cell.y * 0.6) {
        color += 0.13 * (0.75 + 0.25 * sin(time * 1.6 + random(int2(world), 4) * 6.0));
    }
    return color;
}

fragment float4 ground_fragment(Corner in [[stage_in]], const device Cell *cells [[buffer(0)]],
                                const device TilePlace *places [[buffer(1)]],
                                const device Field *field [[buffer(2)]],
                                const device Material *materials [[buffer(3)]],
                                const device uint *waters [[buffer(4)]],
                                constant Scene &scene [[buffer(6)]]) {
    int2 at = int2(in.cell % uint(scene.window.z), in.cell / uint(scene.window.z));
    Field own = field[in.cell];
    const device Cell &cell = cell_at(cells, places, at, scene);
    int2 world = at + scene.origin.xy;
    float step = scene.cell.y;
    float away = distance_from_middle((float2(at) + 0.5) * scene.cell.x, scene);
    float shape = own_shape(away, scene);
    bool is_wet = cell.flags & (shape > 0.5 ? 1 : 2);
    uint surface = shape > 0.5 ? cell.top : cell.coarse_top;
    is_wet = is_wet && surface != ICE;

    float3 normal = normal_of(in.face, in.place, scene);
    float below = own.top - in.place.y;
    int layer = in.face == 0 ? 0 : int(floor(below / step + 1e-3));
    float middle = in.face == 0 ? own.top : own.top - (float(layer) + 0.5) * step;
    float3 albedo;
    float open = in.open;
    if (is_wet && (in.face == 0 || middle > float(cell.ground) * step)) {
        uint slot = places[at.x / TILE + at.y / TILE * scene.window.x].slot;
        float3 deep = deep_water(waters, slot, at % TILE);
        albedo = water_color(deep, cell, field, at, float3(0.0, own.top, 0.0), scene);
        if (in.face != 0) albedo *= 0.8;
    } else {
        float3 top =
            mix(albedo_of(materials, cell.coarse_top), albedo_of(materials, cell.top), shape);
        float3 deep = albedo_of(materials, layer < 5 ? cell.soil : cell.rock);
        // Where land comes down towards the edge or into the fog, it is not a cliff, and stays as
        // green as above.
        float slopes = max(smoothstep(0.50, 0.72, away), smoothstep(1.0, 0.9, own.known));
        deep = mix(deep, top * 0.85, slopes);
        albedo = layer == 0 ? top : deep;
        // Every block has its own shade, and rock lies in layers.
        albedo *= 0.88 + 0.24 * random(world, layer);
        if (layer > 0) {
            int band = int(floor(middle / (step * 3.0)));
            albedo *= 0.86 + 0.22 * random(int2(band, band >> 1), 8);
        }
    }
    if (in.face != 0) {
        // Darker where a side meets the ground.
        open *= mix(0.62, 1.0, saturate((in.place.y - in.base) / (step * 3.0)));
    } else if (own.high > own.low) {
        open *= 0.5;
    }
    float lit = smoothstep(-0.55, 0.55, (middle - own.shade) / step);
    if (in.face == 0 && own.high > own.low) lit = 0.0;
    if (own.known < 1.0) {
        // Brighter on the crests, and the same for all blocks, as there is nothing to see.
        float crest = saturate((own.top - scene.focus.y) / (scene.focus.w * 0.06));
        float3 fog = mix(float3(0.040, 0.050, 0.075), float3(0.105, 0.125, 0.170), crest);
        fog *= 0.95 + 0.10 * random(world, 50);
        albedo = mix(fog, albedo, clear_of(own.known, world));
    }
    float3 color = albedo * light_on(normal, lit, open, in.place, scene);
    if (in.face == 0 && !is_wet) {
        // A bright line along edges, as long as blocks are large enough for one.
        float2 share = in.place.xz / scene.cell.x - float2(at);
        float pixel = fwidth(in.place.x) + fwidth(in.place.z);
        float line = pixel * 0.9 / scene.cell.x;
        bool4 at_edge =
            bool4(share.x < line, share.x > 1.0 - line, share.y < line, share.y > 1.0 - line) &&
            (uint4(in.edges) >> uint4(0, 1, 2, 3) & 1) != 0;
        if (any(at_edge)) color *= 1.0 + 0.45 * smoothstep(0.35, 0.12, line);
    }
    return finish_land(color, own.there, in.position.xy, scene);
}

fragment float4 crown_fragment(Corner in [[stage_in]], const device Cell *cells [[buffer(0)]],
                               const device TilePlace *places [[buffer(1)]],
                               const device Field *field [[buffer(2)]],
                               const device Material *materials [[buffer(3)]],
                               constant Scene &scene [[buffer(6)]]) {
    int2 at = int2(in.cell % uint(scene.window.z), in.cell / uint(scene.window.z));
    Field own = field[in.cell];
    const device Cell &cell = cell_at(cells, places, at, scene);
    float step = scene.cell.y;
    float away = distance_from_middle((float2(at) + 0.5) * scene.cell.x, scene);
    float shape = own_shape(away, scene);
    int layer = in.face == 0 ? 0 : int(floor((own.high - in.place.y) / step + 1e-3));
    float middle = in.face == 0 ? own.high : own.high - (float(layer) + 0.5) * step;
    uint material = shape > 0.5 ? cell.crown : cell.coarse_crown;
    // Counted from the top, as all of a crown may have moved with the ground at its foot.
    float leaves = own.high - float(cell.high - cell.stem) * step;
    if (cell.bark != AIR && in.face != 0 && middle < leaves) material = cell.bark;
    float3 albedo = albedo_of(materials, material);
    float emission = materials[material].emission;
    albedo *= 0.84 + 0.32 * random(at + scene.origin.xy, layer + 20);
    float open = in.open;
    if (in.face != 0) {
        open *= mix(0.55, 1.0, saturate((in.place.y - own.low) / max(own.high - own.low, step)));
    }
    float lit = smoothstep(-0.55, 0.55, (middle - own.shade) / step);
    float3 normal = normal_of(in.face, in.place, scene);
    float3 color = albedo * (light_on(normal, lit, open, in.place, scene) + emission * 0.6);
    return finish_land(color, own.there, in.position.xy, scene);
}

struct Block {
    float4 at;   // w: how far it is turned.
    float4 size; // Half of it. w: how much it shines by itself.
    float4 color;
};

struct BlockCorner {
    float4 position [[position]];
    float3 normal [[flat]];
    float4 color [[flat]];
    float glow [[flat]];
    float height; // From 0 at the bottom to 1 at the top.
};

vertex BlockCorner block_vertex(uint vertex_id [[vertex_id]], uint instance [[instance_id]],
                                const device Block *blocks [[buffer(0)]],
                                constant Scene &scene [[buffer(1)]]) {
    Block block = blocks[instance];
    uint face = vertex_id / 4;
    int axis = face >> 1;
    float side = face & 1 ? -1.0 : 1.0;
    float3 corner;
    corner[axis] = side;
    corner[(axis + 1) % 3] = vertex_id & 1 ? 1.0 : -1.0;
    corner[(axis + 2) % 3] = vertex_id & 2 ? 1.0 : -1.0;
    float3 normal = 0.0;
    normal[axis] = side;
    float cosine;
    float sine = sincos(block.at.w, cosine);
    float3 local = corner * block.size.xyz;
    auto turn = [&](float3 v) {
        return float3(v.x * cosine - v.z * sine, v.y, v.x * sine + v.z * cosine);
    };
    BlockCorner out;
    out.position = on_screen(block.at.xyz + turn(local), scene);
    // In front of all land, or trees and mountains would hide what marks a place. Nothing on the
    // land is twice as far away as anything else.
    out.position.z *= 2.0;
    out.normal = turn(normal);
    out.color = block.color;
    out.glow = block.size.w;
    out.height = corner.y * 0.5 + 0.5;
    return out;
}

fragment float4 block_fragment(BlockCorner in [[stage_in]], constant Scene &scene [[buffer(1)]]) {
    float facing = max(dot(in.normal, scene.sun.xyz), 0.0);
    float3 light =
        scene.sunlight.rgb * facing + mix(scene.bounce.rgb, scene.sky.rgb, in.normal.y * 0.5 + 0.5);
    // What shines by itself still has sides that one can tell apart.
    float sides = 0.80 + 0.20 * abs(in.normal.y) - 0.18 * abs(in.normal.x);
    light = mix(light, float3(2.3 * sides), in.glow);
    return finish(in.color.rgb * light, in.position.xy);
}

fragment float4 beam_fragment(BlockCorner in [[stage_in]]) {
    if (abs(in.normal.y) > 0.5) discard_fragment();
    float fade = 1.0 - in.height;
    float alpha = in.color.a * fade * fade;
    return float4(srgb(saturate(in.color.rgb)) * alpha, alpha * 0.55);
}

vertex float4 backdrop_vertex(uint vertex_id [[vertex_id]]) {
    float2 at = float2(vertex_id & 1, vertex_id >> 1 & 1) * 2.0 - 1.0;
    // Just in front of the furthest distance there is.
    return float4(at, 1e-9, 1.0);
}

fragment float4 backdrop_fragment(float4 position [[position]],
                                  constant Scene &scene [[buffer(0)]]) {
    return finish(backdrop(position.xy, scene), position.xy) * scene.size.z;
}

// Lays the finished picture over the world.
vertex float4 cover_vertex(uint vertex_id [[vertex_id]]) {
    return float4(float2(vertex_id & 1, vertex_id >> 1 & 1) * 2.0 - 1.0, 0.0, 1.0);
}

fragment float4 cover_fragment(float4 position [[position]],
                               texture2d<float> picture [[texture(0)]]) {
    return picture.read(uint2(position.xy));
}
