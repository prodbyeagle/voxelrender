// The light that falls on what some of the pixels see.

// The light arriving at a point, found the slow and simple way. The truth to compare with.
static float3 reference_light(World world, const device Material *materials, float3 position,
                              float3 n, int level, constant Light &light, thread uint &seed) {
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
        bool sways = false;
        if (sees_sun(world, position, n, level, light, 0.0, seed, sways)) {
            direct += light.sunlight.rgb * dot(n, light.sun.xyz);
        }
        sum += throughput * direct;
    }
    return sum;
}

// Writes the light arriving at each visible surface, not yet multiplied by its color. The
// denoiser can then smooth lighting without smearing voxel colors. What is mirrored has no noise
// and goes into an image of its own.
kernel void
trace_light(const device uint *cells [[buffer(0)]], const device Brick *bricks [[buffer(1)]],
            const device Material *materials [[buffer(2)]], device atomic_uint *keys [[buffer(3)]],
            device Patch *patches [[buffer(4)]], const device uchar *cloud_pattern [[buffer(5)]],
            const device uint *plants [[buffer(6)]], constant Frame &frame [[buffer(7)]],
            texture2d<uint, access::read> surfaces [[texture(0)]],
            texture2d<float, access::write> light [[texture(1)]],
            texture2d<float, access::write> images [[texture(2)]],
            texture2d<float, access::sample> pictures [[texture(3)]],
            uint2 at [[thread_position_in_grid]]) {
    World world = world_of(cells, bricks, plants, frame);
    Cache cache = {keys, nullptr, patches};
    Surface surface = unpack_surface(surfaces.read(at).xy);
    if (surface.material == 0) {
        light.write(float4(0.0), at);
        images.write(float4(0.0), at);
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
        // Sky light only reaches surfaces with open space in front of them. One short probe
        // along the normal tells a cave ceiling or side pocket from open ground.
        float reach = NEAR_FIELD * float(1 << surface.level);
        Hit hit = trace(world, from, n, 0.0, reach, surface.level, 0.0);
        open = hit.material == 0 ? 1.0 : 0.0;
        sum = ambient(frame.shadows ? n : float3(0.0, 1.0, 0.0), sky_light) *
              mix(NEAR_SHADE, 1.0, open);
    } else {
        sum = cached_light(cache, world, surface.level, position, surface.face, open, seed);
        float pixel_size = pixel_width(frame, surface.t) * float(frame.light_step);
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
                if (cached_radiance(cache, world, materials, hit, sky_light, frame.light_since, 1.0,
                                    nearby)) {
                    sum = nearby;
                } else {
                    // Never seen before. Assume it gets as much light as this surface.
                    sum = nearby +
                          sum * voxel_albedo(materials, hit.material, world, hit.level, hit.voxel);
                }
                sum *= min(1.0, MAX_SAMPLE / max(luminance(sum), 1e-6));
            }
        }
    }

    // Plants cast shadows on the ground, but not on each other, which would only look noisy.
    bool is_plant = surface.face == PLANT_FACE;
    bool sways = false;
    float facing = sun_facing(n, is_plant, frame);
    // All other modes find sunlight for every pixel, see `trace_sun`.
    if (mode == MODE_REFERENCE && facing > 0.0 && any(sky_light.sunlight.rgb > 0.0)) {
        bool lit = !frame.shadows ||
                   sees_sun(world, from, n, surface.level, sky_light, 0.0, seed, sways, !is_plant);
        if (lit) {
            sum += sky_light.sunlight.rgb *
                   (facing * sun_through_clouds(position, frame, cloud_pattern));
        }
    }

    float4 image = 0.0;
    if (mirrors) {
        float3 d = reflect(view_ray(frame.camera, uv), n);
        image = mirrored_image(cache, world, materials, cloud_pattern, frame, from, d,
                               surface.level, pictures);
    }
    images.write(image, at);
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
kernel void probe(const device uint *cells [[buffer(0)]], const device Brick *bricks [[buffer(1)]],
                  const device Ray *rays [[buffer(2)]], device ProbeHit *hits [[buffer(3)]],
                  constant Probe &constants [[buffer(4)]], uint i [[thread_position_in_grid]]) {
    World world = {cells,     bricks, constants.rings, nullptr, float3(0), int3(0),
                   float4(0), 1,      int4(1),         int2(0), 1.0,       0xFFFFFFFFu};
    Hit hit = trace(world, float3(rays[i].origin), float3(rays[i].direction), 0.0, INFINITY, 0,
                    constants.coarsen.x);
    hits[i] = {hit.t, hit.material, hit.face, hit.level, packed_int3(hit.voxel)};
}
