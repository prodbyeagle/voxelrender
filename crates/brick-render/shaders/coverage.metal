// Looks for places where the rectangles do not show land that is there. Only runs when asked to, as it
// traces a ray for every pixel it looks at. See `src/coverage.rs`.
//
// The truth is a ray that goes through one ring after the other and changes to the next one exactly
// where the renderer should. What is drawn may be closer, as levels overlap, but never much further
// away.

// `Holes` in `src/coverage.rs`.
struct Holes {
    atomic_uint looked;
    atomic_uint missing; // Land that no level draws.
    atomic_uint cracks;  // Gaps between two levels whose surfaces differ in height.
    atomic_uint coarser; // Not a hole: a coarser level stands in for one that is not there yet.
    atomic_uint levels[RING_LEVELS]; // Where missing land and cracks should have been.
};

struct HolesStep {
    Frame frame;
    uint4 grid; // How many pixels apart rays are, where the first one is, and which `Holes` to use.
};

// What a pixel should show. `enters` tells whether the ray was already within the ground when it
// changed to a coarser level.
static Hit expected_hit(World world, constant Frame &frame, float3 d, thread bool &enters) {
    float t = 0.0;
    enters = false;
    for (int level = 0; level < RING_LEVELS; level++) {
        constant Ring &ring = frame.rings[level];
        if (ring.low.w == 0.0) continue;
        float reach = ring.low.w == 2.0 ? INFINITY : frame.lod_distance * float(1 << level);
        Hit hit = trace(world, frame.camera.position.xyz, d, t, reach, level, 0.0);
        if (hit.material != 0) {
            // The world ends in a circle, not at the corners of the last ring.
            float3 cell = float3(hit.voxel >> 3) + 0.5;
            bool is_last = frame.rings[hit.level].low.w == 2.0;
            if (is_last && distance(cell, float3(RING_CELLS / 2)) > MESH_REACH) break;
            enters = t > 0.0 && hit.t <= t;
            return hit;
        }
        t = reach;
    }
    return {INFINITY, 0, 0, 0, int3(0), 0};
}

// Whether a pixel shows something that is well behind what a ray hits.
static bool is_beyond(Surface shown, Hit hit) {
    // Where a ray only grazes the ground, a small step between levels moves the hit a long way.
    float slack = 0.1 * hit.t + 16.0 * float(1 << hit.level);
    return hit.material != 0 && (shown.material == 0 || shown.t > hit.t + slack);
}

// Whether a coarser level has nothing in front of what is shown either. Leaves and the edges of trunks
// are at other places in every level, so a level that stands in for a finer one lets some rays pass.
static bool has_gap(World world, constant Frame &frame, float3 d, Surface shown, int level) {
    for (int last = min(level + 3, RING_LEVELS); level < last; level++) {
        if (frame.rings[level].low.w == 0.0) return false;
        Hit hit = trace(world, frame.camera.position.xyz, d, 0.0, INFINITY, level, 0.0);
        if (!is_beyond(shown, hit)) return true;
    }
    return false;
}

kernel void find_holes(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]], device Holes *holes [[buffer(2)]],
                       constant HolesStep &step [[buffer(3)]],
                       texture2d<uint, access::read> surfaces [[texture(0)]],
                       texture2d<float, access::write> color [[texture(1)]],
                       uint2 at [[thread_position_in_grid]]) {
    constant Frame &frame = step.frame;
    at = at * step.grid.x + step.grid.yz;
    if (any(at >= frame.size)) return;
    World world = world_of(cells, bricks, nullptr, frame);
    Surface shown = unpack_surface(surfaces.read(at).xy);
    float3 d = view_ray(frame.camera, pixel_uv(at, frame));
    bool enters;
    Hit hit = expected_hit(world, frame, d, enters);

    device Holes &sum = holes[step.grid.w];
    atomic_fetch_add_explicit(&sum.looked, 1, memory_order_relaxed);
    // Things closer than `NEAR` are cut off, which only a camera without a body gets to see.
    bool is_hole = hit.material != 0 && hit.t * dot(d, frame.camera.forward.xyz) > 2.0 * NEAR &&
                   is_beyond(shown, hit) && !has_gap(world, frame, d, shown, hit.level + 1);
    // Levels overlap by up to a cell of the coarser one.
    float nearest = frame.lod_distance * float(1 << shown.level) * 0.5;
    bool is_coarser = shown.material != 0 && shown.level > 0 &&
                      shown.t + 16.0 * float(1 << shown.level) < nearest;
    if (is_hole) {
        atomic_fetch_add_explicit(enters ? &sum.cracks : &sum.missing, 1, memory_order_relaxed);
        atomic_fetch_add_explicit(&sum.levels[hit.level], 1, memory_order_relaxed);
    } else if (is_coarser) {
        atomic_fetch_add_explicit(&sum.coarser, 1, memory_order_relaxed);
    }

    if (frame.view != VIEW_HOLES) return;
    float3 result = 0.0;
    if (is_hole) {
        result = enters ? float3(4.0, 3.2, 0.0) : float3(4.0, 0.0, 3.0);
    } else if (shown.material != 0) {
        // Three calm colors in turn, as only neighbors have to differ. None is close to those of holes.
        const float3 colors[3] = {float3(0.10, 0.17, 0.34), float3(0.07, 0.30, 0.27),
                                  float3(0.28, 0.32, 0.36)};
        float3 n = face_normal(shown.face);
        result = colors[shown.level % 3] * (0.7 + 0.3 * dot(n, float3(0.3, 1.0, 0.6)));
        // White stripes over stand-ins.
        if (is_coarser && (at.x + at.y) / 6 % 2 == 0) result = 1.2;
    }
    // As `compose` does.
    if (frame.air.z == 1.0) result = tone_down(result);
    color.write(float4(result, 1.0), at);
}
