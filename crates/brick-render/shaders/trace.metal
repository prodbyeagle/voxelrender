// What each pixel sees, and the light that falls on it.

// Where a pixel switches to coarser voxels. Neighbors differ, and so do frames, which blends the
// levels into each other over some distance instead of showing a line.
static float lod_distance(uint2 at, constant Frame &frame) {
    float2 p = float2(at) + 5.588238 * float(frame.index % 64);
    float noise = fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715))));
    return frame.lod_distance * (0.75 + 0.25 * noise);
}

// Finds what some of the pixels see, on a grid. Lighting is only traced for these.
kernel void trace_half(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       const device uint *plants [[buffer(2)]],
                       constant Frame &frame [[buffer(3)]],
                       texture2d<uint, access::write> half_surfaces [[texture(0)]],
                       uint2 at [[thread_position_in_grid]]) {
    World world = world_of(cells, bricks, plants, frame);
    float3 d = view_ray(frame.camera, pixel_uv(at * frame.light_step, frame));
    Hit hit = trace(world, frame.camera.position.xyz, d, 0.0, INFINITY, 0, 0.0,
                    lod_distance(at, frame), true);
    half_surfaces.write(pack_surface(hit), at);
}

// Pixels in a group that share their work, as in `trace_full`. Must fit what `Pipelines` asks for.
constant uint GROUP_PIXELS = 256;

// Whether a pixel between `count` neighbors sees the same as they do. Then `t` becomes its distance.
static bool lies_between(constant Frame &frame, uint2 at, thread const uint2 *pixels,
                         thread const uint2 *packed, thread const float *shares, int count,
                         thread float &t) {
    Surface first = unpack_surface(packed[0]);
    if (first.material == 0) return false;
    float nearest = first.t;
    float furthest = first.t;
    float inverse = shares[0] / first.t;
    for (int i = 1; i < count; i++) {
        // Face, level, material and shade.
        if (packed[i].y != packed[0].y) return false;
        float other = as_type<float>(packed[i].x);
        nearest = min(nearest, other);
        furthest = max(furthest, other);
        inverse += shares[i] / other;
    }
    if (first.face == PLANT_FACE) {
        t = 1.0 / inverse;
        return furthest < nearest * 1.03;
    }
    if (furthest > nearest * 1.1) return false;
    int axis = int(first.face >> 1);
    float plane = view_ray(frame.camera, pixel_uv(pixels[0], frame))[axis] * first.t;
    for (int i = 1; i < count; i++) {
        float other = view_ray(frame.camera, pixel_uv(pixels[i], frame))[axis]
            * as_type<float>(packed[i].x);
        if (abs(other - plane) > 0.05) return false;
    }
    t = plane / view_ray(frame.camera, pixel_uv(at, frame))[axis];
    return true;
}

// Fills in the pixels between. Where their neighbors lie on the same flat surface, so do they. For
// the rest, rays can start just in front of what the neighbors hit. Only details thinner than two
// grid steps can slip through.
//
// Threads of a group run in step, so one that has nothing to do would wait for the others. The
// group collects the pixels that need a ray first, and then shares them out.
kernel void trace_full(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       const device uint *plants [[buffer(2)]],
                       constant Frame &frame [[buffer(3)]],
                       texture2d<uint, access::read> half_surfaces [[texture(0)]],
                       texture2d<uint, access::write> surfaces [[texture(1)]],
                       uint thread_index [[thread_index_in_threadgroup]],
                       uint2 at [[thread_position_in_grid]]) {
    threadgroup uint2 work[GROUP_PIXELS];
    threadgroup atomic_uint work_count;
    if (thread_index == 0) atomic_store_explicit(&work_count, 0, memory_order_relaxed);
    threadgroup_barrier(mem_flags::mem_threadgroup);

    uint2 corner = at / frame.light_step;
    uint2 odd = at % frame.light_step;
    if (all(odd == 0)) {
        surfaces.write(half_surfaces.read(corner), at);
    } else {
        uint2 last = uint2(half_surfaces.get_width(), half_surfaces.get_height()) - 1;
        uint2 pixels[4];
        uint2 packed[4];
        float shares[4];
        float2 along = float2(odd) / float(frame.light_step);
        int count = 0;
        float start = INFINITY;
        for (uint i = 0; i < 4; i++) {
            // Only neighbors that this pixel lies between.
            uint2 side = uint2(i & 1, i >> 1);
            if (any(side > odd)) continue;
            uint2 tap = min(corner + side, last);
            pixels[count] = tap * frame.light_step;
            shares[count] = (side.x ? along.x : 1.0 - along.x) * (side.y ? along.y : 1.0 - along.y);
            packed[count] = half_surfaces.read(tap).xy;
            start = min(start, as_type<float>(packed[count].x));
            count++;
        }
        float t;
        if (start == INFINITY) {
            surfaces.write(uint4(as_type<uint>(INFINITY), 0, 0, 0), at);
        } else if (lies_between(frame, at, pixels, packed, shares, count, t)) {
            surfaces.write(uint4(as_type<uint>(t), packed[0].y, 0, 0), at);
        } else if (frame.guesses && (at.x & 1) + 2 * (at.y & 1) != (frame.index + (frame.index >> 2)) % 4) {
            // Only look at a quarter of them per frame. The upscaler remembers the rest, and hardly
            // counts these.
            int closest = 0;
            for (int i = 1; i < count; i++) closest = shares[i] > shares[closest] ? i : closest;
            surfaces.write(uint4(packed[closest].x, packed[closest].y | GUESSED, 0, 0), at);
        } else {
            uint slot = atomic_fetch_add_explicit(&work_count, 1, memory_order_relaxed);
            work[slot] = uint2(at.x | at.y << 16, as_type<uint>(start));
        }
    }

    threadgroup_barrier(mem_flags::mem_threadgroup);
    if (thread_index >= atomic_load_explicit(&work_count, memory_order_relaxed)) return;
    at = uint2(work[thread_index].x & 0xFFFF, work[thread_index].x >> 16);
    float start = as_type<float>(work[thread_index].y);

    World world = world_of(cells, bricks, plants, frame);
    float3 origin = frame.camera.position.xyz;
    float3 d = view_ray(frame.camera, pixel_uv(at, frame));
    start = max(start * 0.995 - 1.0, 0.0);
    float lod = lod_distance(at, frame);
    Hit hit = trace(world, origin, d, start, INFINITY, 0, 0.0, lod, true);
    // Started inside of something that sticks out between the neighbors.
    if (hit.t == start) hit = trace(world, origin, d, 0.0, INFINITY, 0, 0.0, lod, true);
    surfaces.write(pack_surface(hit), at);
}

// The light arriving at a point, found the slow and simple way. The truth to compare with.
static float3 reference_light(World world, const device Material *materials, float3 position,
                              float3 n, int level, constant Light &light,
                              thread uint &seed) {
    float3 sum = 0.0;
    float3 throughput = 1.0;
    for (int bounce = 0; bounce < 12; bounce++) {
        float3 d = cosine_direction(n, seed);
        Hit hit = trace(world, position, d, 0.0, INFINITY, level, 0.0);
        if (hit.material == 0) return sum + throughput * sky(d, light);
        level = hit.level;
        n = face_normal(hit.face);
        position = leave(position + d * hit.t, n, level);
        throughput *= voxel_albedo(materials, hit.material, world, level, hit.voxel);
        float3 direct = materials[hit.material].emission * light.glow.w;
        bool sways;
        if (sees_sun(world, position, n, level, light, 0.0, seed, sways)) {
            direct += light.sunlight.rgb * dot(n, light.sun.xyz);
        }
        sum += throughput * direct;
    }
    return sum;
}

// Writes the light arriving at each visible surface, not yet multiplied by its color. The
// denoiser can then smooth lighting without smearing voxel colors. Reflective surfaces have no
// single color to factor out, so for them this is the final radiance.
kernel void trace_light(const device uint *cells [[buffer(0)]],
                        const device Brick *bricks [[buffer(1)]],
                        const device Material *materials [[buffer(2)]],
                        device atomic_uint *keys [[buffer(3)]],
                        device Patch *patches [[buffer(4)]],
                        const device uchar *cloud_pattern [[buffer(5)]],
                        const device uint *plants [[buffer(6)]],
                        constant Frame &frame [[buffer(7)]],
                        texture2d<uint, access::read> surfaces [[texture(0)]],
                        texture2d<float, access::write> light [[texture(1)]],
                        uint2 at [[thread_position_in_grid]]) {
    World world = world_of(cells, bricks, plants, frame);
    Cache cache = {keys, nullptr, patches};
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material == 0) {
        light.write(float4(0.0), at);
        return;
    }
    uint seed = at.x + at.y * 8192u + frame.index * 0x9E3779B9u;
    pcg(seed);
    float2 uv = pixel_uv(at * frame.light_step, frame);
    float3 n = face_normal(surface.face);
    float3 position = surface_position(frame.camera, uv, surface.t);
    float3 from = leave(position, n, surface.level);

    Material material = materials[surface.material];
    bool mirrors = material.reflectance > 0.0;
    constant Light &sky_light = frame.light;
    uint mode = frame.mode;

    // Light from the sky and from other surfaces.
    float3 sum;
    float open = 1.0;
    if (mode == MODE_REFERENCE) {
        sum = reference_light(world, materials, from, n, surface.level, sky_light, seed);
    } else if (mode == MODE_SIMPLE) {
        sum = ambient(frame.shadows ? n : float3(0.0, 1.0, 0.0), sky_light);
    } else {
        sum = cached_light(cache, world, surface.level, position, surface.face, open, seed).rgb;
        float pixel_size = surface.t * 2.0 * float(frame.light_step) * length(frame.camera.up.xyz) / float(frame.size.y);
        bool too_small = pixel_size > float(1 << surface.level);
        if (mode == MODE_RAY || too_small || mirrors) {
            sum *= mix(NEAR_SHADE, 1.0, open);
        } else {
            // Trace what is close by, for the fine shading in corners.
            float3 d = cosine_direction(n, seed);
            float reach = NEAR_FIELD * float(1 << surface.level);
            Hit hit = trace(world, from, d, 0.0, reach, surface.level, 0.0);
            if (hit.material != 0) {
                float3 nearby;
                if (cached_radiance(cache, world, materials, hit, sky_light, 1.0, nearby)) {
                    sum = nearby;
                } else {
                    // Never seen before. Assume it gets as much light as this surface.
                    sum = nearby + sum
                        * voxel_albedo(materials, hit.material, world, hit.level, hit.voxel);
                }
                sum *= min(1.0, MAX_SAMPLE / max(luminance(sum), 1e-6));
            }
        }
    }

    // Plants cast shadows on the ground, but not on each other, which would only look noisy.
    bool is_plant = surface.face == PLANT_FACE;
    bool sways = is_plant;
    float facing = sunlight_share(n, frame);
    // The sides of blades catch light from a low sun, too.
    if (is_plant && frame.shadows) facing = mix(facing, 1.0, 0.2);
    if (facing > 0.0 && any(sky_light.sunlight.rgb > 0.0)) {
        bool lit = !frame.shadows;
        if (frame.shadows) {
            bool uses_cache = mode == MODE_PATH || mode == MODE_RAY;
            lit = !(uses_cache && always_shaded(cache, world, surface.level, position, surface.face))
                && sees_sun(world, from, n, surface.level, sky_light,
                            mode == MODE_REFERENCE ? 0.0 : COARSEN, seed, sways, !is_plant);
        }
        if (lit) sum += sky_light.sunlight.rgb * facing;
    }

    if (mirrors) {
        float3 d = view_ray(frame.camera, uv);
        // Schlick's approximation: mirrors more the flatter the viewing angle.
        float mirrored = material.reflectance
            + (1.0 - material.reflectance) * pow(saturate(1.0 + dot(d, n)), 5.0);
        d = reflect(d, n);
        float3 image = visible_sky(d, frame);
        float far = INFINITY;
        float4 cloud = clouds(from, d, far, frame, cloud_pattern);
        image = mix(image, cloud.rgb, cloud.a);
        if (mode != MODE_SIMPLE) {
            Hit hit = trace(world, from, d, 0.0, INFINITY, surface.level, COARSEN * 2.0);
            if (hit.material != 0) {
                cached_radiance(cache, world, materials, hit, sky_light, 1.0, image);
            }
        }
        sum = mix(sum * float3(material.albedo), image, mirrored);
    }
    // Tells the next steps where the wind changes the light.
    light.write(float4(sum, sways && frame.wind.z > 0.0 ? 1.0 : 0.0), at);
}

struct Ray {
    packed_float3 origin;
    packed_float3 direction;
};

struct ProbeHit {
    float t;
    uint material;
    uint face;
    int level;
    packed_int3 voxel;
};

struct Probe {
    Ring rings[RING_LEVELS];
    float4 coarsen;
};

// Traces a list of rays, for comparing the tracer with its CPU twin.
kernel void probe(const device uint *cells [[buffer(0)]],
                  const device Brick *bricks [[buffer(1)]],
                  const device Ray *rays [[buffer(2)]],
                  device ProbeHit *hits [[buffer(3)]],
                  constant Probe &constants [[buffer(4)]],
                  uint i [[thread_position_in_grid]]) {
    World world = {cells, bricks, constants.rings, nullptr, float3(0), int3(0), float4(0), 1, int4(1), int2(0), 1.0};
    Hit hit = trace(world, float3(rays[i].origin), float3(rays[i].direction), 0.0, INFINITY, 0,
                    constants.coarsen.x);
    hits[i] = {hit.t, hit.material, hit.face, hit.level, packed_int3(hit.voxel)};
}
