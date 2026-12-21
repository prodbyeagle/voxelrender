// Combining light with surface color, then, after upscaling, mapping the result to the display's
// range.

struct Finish {
    float4 grade;   // x: exposure, y: saturation, z: 1 if the image went through `upscale`.
    float4 tint;    // Multiplies the image. w: how dark the corners are.
    float4 effects; // x: bloom, y: color fringes, z: grain, w: a number that changes every frame.
};

// Fitted ACES curve by Krzysztof Narkowicz.
static float3 tonemap(float3 x) {
    return saturate(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14));
}

static float3 srgb(float3 c) {
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, c * 12.92, c < 0.0031308);
}

// Light is known for some of the pixels. Blends the closest ones that lie on the same surface.
static float3 spread_light(Cache cache, World world, constant Frame &frame,
                           texture2d<float, access::read> light,
                           texture2d<uint, access::read> surfaces, uint2 pixel, Surface surface,
                           float3 position) {
    float3 n = face_normal(surface.face);
    float tolerance = surface_tolerance(surface);
    bool is_plant = surface.face == PLANT_FACE;
    int2 size = int2(light.get_width(), light.get_height());
    int2 corner = int2(pixel / frame.light_step);
    float2 f = float2(pixel % frame.light_step) / float(frame.light_step);
    float3 sum = 0.0;
    float total = 0.0;
    // The four around the pixel usually do. Otherwise look one further.
    for (int ring = 0; ring < 2 && total == 0.0; ring++) {
        for (int y = -ring; y <= 1 + ring; y++) {
            for (int x = -ring; x <= 1 + ring; x++) {
                int2 tap = corner + int2(x, y);
                float2 distance = abs(float2(x, y) - f);
                float weight = ring == 0 ? (1.0 - distance.x) * (1.0 - distance.y)
                                         : 1.0 / (1.0 + dot(distance, distance));
                if (weight <= 0.0 || any(tap < 0) || any(tap >= size)) continue;
                Surface other = unpack_surface(surfaces.read(uint2(tap)).xy);
                // Plants also take the light of the ground around them.
                bool matches = other.face == surface.face || (is_plant && other.face == UP_FACE);
                if (other.material == 0 || !matches) continue;
                float3 place = surface_position(
                    frame.camera, pixel_uv(uint2(tap) * frame.light_step, frame), other.t);
                if (abs(dot(place - position, n)) > tolerance) continue;
                sum += light.read(uint2(tap)).rgb * weight;
                total += weight;
            }
        }
    }
    if (total > 0.0) return sum / total;
    // A detail too small for the half resolution, like the side of a distant step. Use what lies
    // right next to it, whichever way it faces, made darker or brighter like the cache says.
    float4 cached = 0.0;
    float open = 1.0;
    if (frame.mode != MODE_SIMPLE) {
        uint seed = hash(int3(position * 64.0)) + frame.index;
        cached = cached_light(cache, world, surface.level, position, surface.face, open, seed);
    }
    float facing = sunlight_share(n, frame);
    if (any(cached.rgb > 0.0)) {
        return cached.rgb * mix(NEAR_SHADE, 1.0, open) +
               frame.light.sunlight.rgb * facing * (frame.shadows ? cached.w : 1.0);
    }
    for (int i = 0; i < 4; i++) {
        uint2 tap = min(uint2(corner) + uint2(i & 1, i >> 1), uint2(size) - 1);
        float3 place = surface_position(frame.camera, pixel_uv(tap * frame.light_step, frame),
                                        unpack_surface(surfaces.read(tap).xy).t);
        if (distance(place, position) > 4.0 * float(1 << surface.level)) continue;
        sum += light.read(tap).rgb;
        total += 1.0;
    }
    return total > 0.0 ? sum / total * 0.7 : ambient(n, frame.light) * 0.5;
}

// Writes the finished color of every traced pixel, with the depth and motion that the upscaler
// needs to match it with past frames.
// The color of a surface for the views that explain the image.
// `meters` is the distance to the surface.
static float3 view_color(uint view, float3 color, float3 albedo, float3 light, float3 n, int level,
                         float meters) {
    if (view == VIEW_LIGHT) return light * 0.6;
    if (view == VIEW_ALBEDO) return albedo;
    if (view == VIEW_DISTANCE) {
        // From red at a meter through the rainbow to violet at 4 km. Every doubling of the
        // distance is a band of its own.
        float doublings = log2(max(meters, 1.0));
        float far = saturate(doublings / 12.0) * 0.8;
        float3 hue =
            saturate(abs(fract(far + float3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0);
        return hue * (0.7 + 0.3 * step(0.5, fract(doublings)));
    }
    if (view == VIEW_LEVELS) {
        float3 hue = 0.5 + 0.5 * cos(6.2832 * (float(level) * 0.37 + float3(0.0, 0.33, 0.67)));
        return mix(color, hue * 2.0 * (0.3 + luminance(light) * 0.2), 0.75);
    }
    if (view == VIEW_SURFACES) return (n * 0.5 + 0.5) * 1.5;
    return color;
}

kernel void
compose(const device uint *cells [[buffer(0)]], const device Brick *bricks [[buffer(1)]],
        const device Material *materials [[buffer(2)]], device atomic_uint *keys [[buffer(3)]],
        device Patch *patches [[buffer(4)]], const device uchar *cloud_pattern [[buffer(5)]],
        const device packed_uint2 *water_map [[buffer(6)]], constant Frame &frame [[buffer(7)]],
        texture2d<float, access::read> light [[texture(0)]],
        texture2d<uint, access::read> surfaces [[texture(1)]],
        texture2d<uint, access::read> half_surfaces [[texture(2)]],
        texture2d<float, access::read> images [[texture(3)]],
        texture2d<float, access::write> colors [[texture(4)]],
        texture2d<float, access::write> depths [[texture(5)]],
        texture2d<float, access::write> motions [[texture(6)]],
        texture2d<float, access::write> reactive [[texture(7)]],
        texture2d<float, access::sample> wave_picture [[texture(8)]],
        texture2d<float, access::read> water_columns [[texture(9)]],
        texture2d<float, access::read> wave_hits [[texture(10)]],
        uint2 at [[thread_position_in_grid]]) {
    World world = world_of(cells, bricks, nullptr, frame);
    Cache cache = {keys, nullptr, patches};
    constant Light &sky_light = frame.light;
    float3 d = view_ray(frame.camera, pixel_uv(at, frame));
    Surface surface = unpack_surface(surfaces.read(at).xy);
    float3 color;
    float t = 1e7;
    float3 n = face_normal(surface.face);
    if (surface.material == 0) {
        color = visible_sky(d, frame) + sun_disk(d, frame);
        // Looking up, fog ends soon. Towards the horizon, it hides the sky.
        float far = 5e3 / voxel_meters(frame);
        color = mix(air_color(d, sky_light), color,
                    clear_air(frame.camera.position.xyz, d, far, frame, true));
    } else {
        t = surface.t;
        bool is_water = surface.material == WATER && surface.face == UP_FACE;
        if (is_water) {
            t = water_distance(frame, d, t);
        }
        float3 position = frame.camera.position.xyz + d * t;
        color = spread_light(cache, world, frame, light, half_surfaces, at, surface, position);
        float3 arriving = color;
        float3 seen = float3(0.0);
        float mirrors = materials[surface.material].reflectance;
        if (is_water) {
            color = water_surface(world, materials, water_map, frame, images, wave_picture,
                                  water_columns,
                                  frame.water.w > 0.0 ? unpack_hit(wave_hits.read(at).r) : 0.0,
                                  position, d, t, surface.level, pixel_uv(at, frame), arriving);
        } else {
            int3 voxel = int3(floor(voxel_position(world, surface.level, position, n)));
            float3 albedo = voxel_albedo(materials, surface.material, world, surface.level, voxel);
            if (surface.face == PLANT_FACE) {
                albedo =
                    float3(materials[surface.material].albedo) * (float(surface.shade) / 128.0);
            }
            seen = albedo;
            color = albedo * (color + materials[surface.material].emission * sky_light.glow.w);
            if (mirrors > 0.0) {
                // Schlick's approximation: mirrors more the flatter the viewing angle.
                float share = mirrors + (1.0 - mirrors) * pow(saturate(1.0 + dot(d, n)), 5.0);
                float4 image = read_mirror(images, pixel_uv(at, frame), frame);
                if (image.w >= 0.0) color = mix(color, image.rgb, share);
            }
        }
        if (frame.view != 0) {
            if (is_water) seen = float3(materials[surface.material].albedo);
            color = view_color(frame.view, color, seen, arriving, n, surface.level,
                               t * voxel_meters(frame));
        }
        color =
            mix(air_color(d, sky_light), color, clear_air(frame.camera.position.xyz, d, t, frame));
    }
    float4 cloud = clouds(frame.camera.position.xyz, d, t, frame, cloud_pattern);
    color = mix(color, cloud.rgb, cloud.a);
    if (frame.water.x > 0.0)
        color = under_water(water_map, frame, color, wave_picture, d, n, t, at);
    // Tells the upscaler where things move on their own.
    bool moves =
        cloud.a > 0.0 || surface.material == 0 ||
        ((surface.face == PLANT_FACE || surface.material == WATER || frame.water.x > 0.0) &&
         frame.wind.z > 0.0) ||
        light.read(at / frame.light_step).w < 0.0;
    // The same for MetalFX, which trusts the past less there.
    reactive.write(float4(moves && surface.material != 0 ? 0.4 : 0.0), at);
    bool is_guess = surfaces.read(at).y & GUESSED;
    colors.write(float4(min(color, 100.0), (moves ? 0.0 : 1.0) + (is_guess ? 2.0 : 0.0)), at);
    depths.write(float4(1.0 / max(t * dot(d, frame.camera.forward.xyz), 1.0)), at);
    float2 here = float2(at) + 0.5 + frame.jitter.xy;
    float2 before = project(frame.previous, frame.camera.position.xyz + d * t) * float2(frame.size);
    motions.write(float4(before - here, 0.0, 0.0), at);
}

static float3 read_image(texture2d<float, access::sample> image, float2 uv, bool is_toned) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float3 color = max(image.sample(smooth, uv).rgb, 0.0);
    return is_toned ? tone_up(color) : color;
}

kernel void finish(constant Finish &constants [[buffer(0)]],
                   texture2d<float, access::sample> image [[texture(0)]],
                   texture2d<float, access::write> screen [[texture(1)]],
                   texture2d<float, access::sample> bloom [[texture(2)]],
                   uint2 at [[thread_position_in_grid]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 uv = (float2(at) + 0.5) / float2(screen.get_width(), screen.get_height());
    float2 off_center = uv - 0.5;
    bool is_toned = constants.grade.z > 0.0;
    float3 color = read_image(image, uv, is_toned);
    if (constants.effects.y > 0.0) {
        float2 shift = off_center * length(off_center) * constants.effects.y * 0.05;
        color.r = read_image(image, uv + shift, is_toned).r;
        color.b = read_image(image, uv - shift, is_toned).b;
    }
    if (constants.effects.x > 0.0) {
        color = mix(color, bloom.sample(smooth, uv).rgb, constants.effects.x);
    }
    color *= constants.grade.x;
    color = max(mix(float3(luminance(color)), color, constants.grade.y), 0.0);
    color *= constants.tint.rgb;
    color *= 1.0 - constants.tint.w * smoothstep(0.1, 0.55, dot(off_center, off_center) * 1.1);
    color = srgb(tonemap(color));

    // Hide the steps between the 256 shades of the display, which show in smooth skies.
    uint seed = at.x + at.y * 8192u;
    color += (random(seed) - 0.5) / 255.0;
    if (constants.effects.z > 0.0) {
        // Grains are as big on any screen, and at least a pixel.
        uint size = max(screen.get_height() / 900, 1u);
        uint grain = at.x / size + at.y / size * 8192u;
        uint moving = grain ^ as_type<uint>(constants.effects.w) * 0x9E3779B9u;
        pcg(moving);
        color += (random(moving) - 0.5) * constants.effects.z * 0.3;
    }
    screen.write(float4(color, 1.0), at);
}
