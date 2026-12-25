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
                           texture2d<half, access::read> light,
                           texture2d<uint, access::read> surfaces, uint2 pixel, Surface surface,
                           float3 position) {
    float tolerance = surface_tolerance(surface);
    bool is_plant = surface.face == PLANT_FACE;
    int2 size = int2(light.get_width(), light.get_height());
    int2 corner = int2(pixel / frame.light_step);
    float2 f = float2(pixel % frame.light_step) / float(frame.light_step);
    Planes planes = planes_around(frame, corner, surface.face);
    float own_plane = position[planes.axis];

    // The four around the pixel usually do. All of them are read at once, as waiting for one after
    // the other takes longer.
    int2 far = min(corner + 1, size - 1);
    uint2 others[4] = {surfaces.read(uint2(corner)).xy, surfaces.read(uint2(far.x, corner.y)).xy,
                       surfaces.read(uint2(corner.x, far.y)).xy, surfaces.read(uint2(far)).xy};
    half3 lights[4] = {light.read(uint2(corner)).rgb, light.read(uint2(far.x, corner.y)).rgb,
                       light.read(uint2(corner.x, far.y)).rgb, light.read(uint2(far)).rgb};
    uint4 kinds = uint4(others[0].y, others[1].y, others[2].y, others[3].y);
    float4 distances = as_type<float4>(uint4(others[0].x, others[1].x, others[2].x, others[3].x));
    uint4 faces = kinds & 15;
    // Plants also take the light of the ground around them.
    bool4 fits =
        (faces == surface.face || (is_plant && faces == UP_FACE)) && (kinds >> 8 & 0xFFFF) != 0;
    float4 near = planes.at(float4(0, 1, 0, 1), float4(0, 0, 1, 1), distances);
    fits = fits && abs(near - own_plane) <= tolerance;
    half4 shares =
        half4(half2(1.0 - f.x, f.x) * half(1.0 - f.y), half2(1.0 - f.x, f.x) * half(f.y));
    shares = select(half4(0.0h), shares, fits);
    half whole = shares.x + shares.y + shares.z + shares.w;
    if (whole > 0.0h) {
        return float3((lights[0] * shares.x + lights[1] * shares.y + lights[2] * shares.z +
                       lights[3] * shares.w) /
                      whole);
    }

    float3 sum = 0.0;
    float total = 0.0;
    // A detail too small for the half resolution, like the side of a distant step. Use what lies
    // right next to it, whichever way it faces, made darker or brighter like the cache says.
    float3 cached = 0.0;
    float3 n = face_normal(surface.face);
    float open = 1.0;
    if (frame.mode != MODE_SIMPLE) {
        // The same one in every frame, or the light would flicker.
        uint seed = hash(int3(position * 64.0));
        cached = cached_light(cache, world, surface.level, position, surface.face, open, seed);
    }
    if (any(cached > 0.0)) {
        return cached * mix(NEAR_SHADE, 1.0, open);
    }
    for (int i = 0; i < 4; i++) {
        uint2 tap = min(uint2(corner) + uint2(i & 1, i >> 1), uint2(size) - 1);
        float3 place = surface_position(frame.camera, pixel_uv(tap * frame.light_step, frame),
                                        unpack_surface(surfaces.read(tap).xy).t);
        if (distance(place, position) > 4.0 * float(1 << surface.level)) continue;
        sum += float3(light.read(tap).rgb);
        total += 1.0;
    }
    return total > 0.0 ? sum / total * 0.7 : ambient(n, frame.light) * 0.5;
}

// The color of a surface for the views that explain the image.
// `meters` is the distance to the surface.
static float3 view_color(uint view, float3 color, float3 albedo, float3 light, float3 n, int level,
                         float meters, float3 sun) {
    if (view == VIEW_LIGHT) return light * 0.6;
    if (view == VIEW_SUN) {
        // Yellow where the sun shines on a surface, blue where it is turned away.
        float facing = dot(n, sun);
        return facing > 0.0 ? float3(1.0, 0.82, 0.35) * (0.4 + 0.6 * facing)
                            : float3(0.2, 0.35, 0.8) * (0.5 + 0.5 * facing + 0.5);
    }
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

// An arrow in the top right corner that points where the sun is, as seen from the camera. A ring
// means the sun is behind the camera, and the arrow then points where it would be on screen.
static float3 sun_arrow(float2 uv, constant Frame &frame, float3 color) {
    float3 sun = frame.light.sun.xyz;
    float3 right = normalize(frame.camera.right.xyz);
    float3 up = normalize(frame.camera.up.xyz);
    float2 direction = float2(dot(sun, right), -dot(sun, up));
    float aspect = float(frame.size.x) / float(frame.size.y);
    float2 origin = float2(0.9, 0.12);
    // Distances in units of the screen height, so that the arrow keeps its shape.
    float2 p = (uv - origin) * float2(aspect, 1.0);
    float2 tip = normalize(direction + 1e-6) * 0.07;
    float along = saturate(dot(p, tip) / dot(tip, tip));
    float line = length(p - tip * along) - 0.004;
    float head = length(p - tip) - 0.012;
    float base = length(p) - 0.012;
    float ring = abs(length(p) - 0.075) - 0.003;
    float3 ink = sun.y > 0.0 ? float3(1.0, 0.9, 0.3) : float3(0.4, 0.45, 0.6);
    float3 result = color;
    bool behind = dot(sun, frame.camera.forward.xyz) < 0.0;
    if (behind && ring < 0.0) result = ink;
    if (line < 0.0 || head < 0.0) result = ink;
    if (base < 0.0) result = float3(0.05);
    return result;
}

// Writes the finished color of every traced pixel, with the depth and motion that the upscaler
// needs to match it with past frames.
kernel void
compose(const device uint *cells [[buffer(0)]], const device Brick *bricks [[buffer(1)]],
        const device Material *materials [[buffer(2)]], device atomic_uint *keys [[buffer(3)]],
        device Patch *patches [[buffer(4)]], const device uchar *cloud_pattern [[buffer(5)]],
        const device packed_uint2 *water_map [[buffer(6)]],
        const device SunField *sun_fields [[buffer(7)]], constant Frame &frame [[buffer(8)]],
        texture2d<half, access::read> light [[texture(0)]],
        texture2d<uint, access::read> surfaces [[texture(1)]],
        texture2d<uint, access::read> half_surfaces [[texture(2)]],
        texture2d<float, access::read> images [[texture(3)]],
        texture2d<float, access::write> colors [[texture(4)]],
        texture2d<float, access::write> depths [[texture(5)]],
        texture2d<float, access::write> motions [[texture(6)]],
        texture2d<float, access::write> reactive [[texture(7)]],
        texture2d<float, access::sample> wave_picture [[texture(8)]],
        texture2d<uint, access::read> sun [[texture(9)]],
        texture2d<float, access::read> water_columns [[texture(10)]],
        texture2d<float, access::read> wave_hits [[texture(11)]],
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
        bool is_water = surface.material == WATER && surface.face == UP_FACE && !frame.water_off;
        if (is_water) {
            t = water_distance(frame, d, t);
        }
        float3 position = frame.camera.position.xyz + d * t;
        color = spread_light(cache, world, frame, light, half_surfaces, at, surface, position);
        if (frame.mode != MODE_REFERENCE) {
            float facing = sun_facing(n, surface.face == PLANT_FACE, frame);
            color += sky_light.sunlight.rgb * (facing * sun_share(sun_fields, sun.read(at).x));
        }
        float3 arriving = color;
        float3 seen = float3(0.0);
        float mirrors = materials[surface.material].reflectance;
        if (is_water) {
            color = water_surface(world, materials, water_map, frame, images, wave_picture,
                                  water_columns,
                                  frame.water_off ? 0.0 : unpack_hit(wave_hits.read(at).r),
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
                               t * voxel_meters(frame), frame.light.sun.xyz);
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
         frame.wind.z > 0.0);
    color = min(color, 100.0);
    if (frame.view == VIEW_SUN) color = sun_arrow(pixel_uv(at, frame), frame, color);
    if (frame.air.z == 1.0) color = tone_down(color);
    colors.write(float4(color, moves ? 0.0 : 1.0), at);
    depths.write(float4(1.0 / max(t * dot(d, frame.camera.forward.xyz), 1.0)), at);
    if (frame.air.z != 2.0) return;
    // MetalFX trusts the past less where things move.
    reactive.write(float4(moves && surface.material != 0 ? 0.4 : 0.0), at);
    float2 here = float2(at) + 0.5 + frame.jitter.xy;
    float2 before = project(frame.previous, frame.camera.position.xyz + d * t) * float2(frame.size);
    motions.write(float4(before - here, 0.0, 0.0), at);
}

static float3 read_image(texture2d<float, access::sample> image, float2 uv, bool is_toned) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float3 color = max(image.sample(smooth, uv).rgb, 0.0);
    return is_toned ? tone_up(color) : color;
}

// What the screen shows. `in_front` covers the image where its w is 1.
static float3 finished(constant Finish &constants, texture2d<float, access::sample> image,
                       texture2d<float, access::sample> bloom, uint2 size, uint2 at,
                       float4 in_front) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 uv = (float2(at) + 0.5) / float2(size);
    float2 off_center = uv - 0.5;
    bool is_toned = constants.grade.z > 0.0;
    float3 color = read_image(image, uv, is_toned);
    if (constants.effects.y > 0.0) {
        float2 shift = off_center * length(off_center) * constants.effects.y * 0.05;
        color.r = read_image(image, uv + shift, is_toned).r;
        color.b = read_image(image, uv - shift, is_toned).b;
    }
    if (in_front.w > 0.0) color = in_front.rgb;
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
        uint width = max(size.y / 900, 1u);
        uint grain = at.x / width + at.y / width * 8192u;
        uint moving = grain ^ as_type<uint>(constants.effects.w) * 0x9E3779B9u;
        pcg(moving);
        color += (random(moving) - 0.5) * constants.effects.z * 0.3;
    }
    return color;
}

kernel void finish(constant Finish &constants [[buffer(0)]],
                   texture2d<float, access::sample> image [[texture(0)]],
                   texture2d<float, access::write> screen [[texture(1)]],
                   texture2d<float, access::sample> bloom [[texture(2)]],
                   uint2 at [[thread_position_in_grid]]) {
    uint2 size = uint2(screen.get_width(), screen.get_height());
    screen.write(float4(finished(constants, image, bloom, size, at, 0.0), 1.0), at);
}

struct ParticleFinish {
    Frame frame;
    Finish finish;
};

// The same with particles in front of the image. Empties `dots` for the next frame.
kernel void finish_particles(device uint *dots [[buffer(0)]],
                             const device Paint *colors [[buffer(1)]],
                             constant ParticleFinish &constants [[buffer(2)]],
                             texture2d<float, access::sample> image [[texture(0)]],
                             texture2d<float, access::write> screen [[texture(1)]],
                             texture2d<float, access::sample> bloom [[texture(2)]],
                             texture2d<float, access::read> depths [[texture(3)]],
                             uint2 at [[thread_position_in_grid]]) {
    uint2 size = uint2(screen.get_width(), screen.get_height());
    uint i = at.x + at.y * size.x;
    uint packed = dots[i];
    if (packed != 0) dots[i] = 0;
    float2 uv = (float2(at) + 0.5) / float2(size);
    float4 particle = particle_at(constants.frame, colors, packed, depths, uv);
    screen.write(float4(finished(constants.finish, image, bloom, size, at, particle), 1.0), at);
}
