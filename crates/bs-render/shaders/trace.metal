// What each pixel sees, and the light that falls on it.

// Where a pixel switches to coarser voxels. Neighbors differ, and so do frames, which blends the
// levels into each other over some distance instead of showing a line.
static float lod_distance(uint2 at, constant Frame &frame) {
    float2 p = float2(at) + 5.588238 * float(frame.index % 64);
    float noise = fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715))));
    return frame.lod_distance * (0.6 + 0.4 * noise);
}

// Finds what every other pixel sees, in both directions. Lighting is only traced for these.
kernel void trace_half(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       constant Frame &frame [[buffer(2)]],
                       texture2d<uint, access::write> half_surfaces [[texture(0)]],
                       uint2 at [[thread_position_in_grid]]) {
    World world = {cells, bricks, frame.rings};
    float3 d = view_ray(frame.camera, pixel_uv(at * 2, frame));
    Hit hit = trace(world, frame.camera.position.xyz, d, 0.0, INFINITY, 0, 0.0,
                    lod_distance(at, frame));
    half_surfaces.write(pack_surface(hit), at);
}

// Fills in the pixels between. Their rays can start just in front of what their neighbors hit, so
// they cost little. Only details thinner than two pixels can slip through.
kernel void trace_full(const device uint *cells [[buffer(0)]],
                       const device Brick *bricks [[buffer(1)]],
                       constant Frame &frame [[buffer(2)]],
                       texture2d<uint, access::read> half_surfaces [[texture(0)]],
                       texture2d<uint, access::write> surfaces [[texture(1)]],
                       uint2 at [[thread_position_in_grid]]) {
    uint2 corner = at / 2;
    uint2 odd = at % 2;
    if (all(odd == 0)) {
        surfaces.write(half_surfaces.read(corner), at);
        return;
    }
    uint2 last = uint2(half_surfaces.get_width(), half_surfaces.get_height()) - 1;
    float start = INFINITY;
    for (uint i = 0; i < 4; i++) {
        // Only neighbors that this pixel lies between.
        uint2 tap = min(corner + uint2(i & 1, i >> 1) * odd, last);
        start = min(start, as_type<float>(half_surfaces.read(tap).x));
    }
    Hit hit = {INFINITY, 0, 0, 0, int3(0)};
    if (start < INFINITY) {
        World world = {cells, bricks, frame.rings};
        float3 origin = frame.camera.position.xyz;
        float3 d = view_ray(frame.camera, pixel_uv(at, frame));
        start = max(start * 0.995 - 1.0, 0.0);
        float lod = lod_distance(at, frame);
        hit = trace(world, origin, d, start, INFINITY, 0, 0.0, lod);
        // Started inside of something that sticks out between the neighbors.
        if (hit.t == start) hit = trace(world, origin, d, 0.0, INFINITY, 0, 0.0, lod);
    }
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
        if (sees_sun(world, position, n, level, light, 0.0, seed)) {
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
                        constant Frame &frame [[buffer(6)]],
                        texture2d<uint, access::read> surfaces [[texture(0)]],
                        texture2d<float, access::write> light [[texture(1)]],
                        uint2 at [[thread_position_in_grid]]) {
    World world = {cells, bricks, frame.rings};
    Cache cache = {keys, nullptr, patches};
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material == 0) {
        light.write(float4(0.0), at);
        return;
    }
    uint seed = at.x + at.y * 8192u + frame.index * 0x9E3779B9u;
    pcg(seed);
    float2 uv = pixel_uv(at * 2, frame);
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
        float pixel_size = surface.t * 4.0 * length(frame.camera.up.xyz) / float(frame.size.y);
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

    float facing = sunlight_share(n, frame);
    if (facing > 0.0 && any(sky_light.sunlight.rgb > 0.0)) {
        bool lit = !frame.shadows;
        if (frame.shadows) {
            bool uses_cache = mode == MODE_PATH || mode == MODE_RAY;
            lit = !(uses_cache && always_shaded(cache, world, surface.level, position, surface.face))
                && sees_sun(world, from, n, surface.level, sky_light,
                            mode == MODE_REFERENCE ? 0.0 : COARSEN, seed);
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
    light.write(float4(sum, 0.0), at);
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
    World world = {cells, bricks, constants.rings};
    Hit hit = trace(world, float3(rays[i].origin), float3(rays[i].direction), 0.0, INFINITY, 0,
                    constants.coarsen.x);
    hits[i] = {hit.t, hit.material, hit.face, hit.level, packed_int3(hit.voxel)};
}
