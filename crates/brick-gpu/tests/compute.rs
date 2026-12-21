use brick_gpu::{Device, Math, Timer};
use brick_sys::AutoreleasePool;

const SOURCE: &str = "
#include <metal_stdlib>
using namespace metal;
kernel void fill(device uint *out [[buffer(0)]], constant uint &factor [[buffer(1)]],
                 texture2d<float, access::write> image [[texture(0)]],
                 uint2 at [[thread_position_in_grid]]) {
    out[at.x + at.y * 7] = (at.x + at.y * 7) * factor;
    image.write(float4(1.0, 0.4, float(at.x) / 255.0, 0.0), at);
}
kernel void spin(device uint *out [[buffer(0)]], constant uint &rounds [[buffer(1)]],
                 uint at [[thread_position_in_grid]]) {
    uint x = at;
    for (uint i = 0; i < rounds; i++) {
        x = x * 1664525u + 1013904223u;
    }
    out[at] = x;
}";

/// Drives the whole bridge: compiling, structs by value and by reference, and readback.
#[test]
fn compute_writes_buffers_and_textures() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let pipeline = device
        .compile(SOURCE, Math::Safe)
        .and_then(|library| library.pipeline("fill"))
        .unwrap();
    let buffer = device.new_zeroed_buffer(35 * 4);
    let image = device.new_readable_texture(7, 5);

    let mut commands = device.new_queue().new_commands();
    commands.dispatch(&pipeline, (7, 5), &[&buffer], &[&image], &3u32);
    commands.commit().wait().expect("GPU error");

    assert_eq!(buffer.read::<u32>(), Vec::from_iter((0..35).map(|i| i * 3)));
    let expected = Vec::from_iter((0..35).map(|i| [255, 102, (i % 7) as u8, 0]));
    assert_eq!(image.read(), expected);
}

#[test]
fn compile_errors_are_reported() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let error = device.compile("kernel void broken( {", Math::Fast).err();
    assert!(error.unwrap().contains("error:"));
    let library = device.compile(SOURCE, Math::Fast).unwrap();
    let error = library.pipeline("missing").err();
    assert_eq!(error.unwrap(), "no shader function `missing`");
}

/// Timed commands say how long each step took, in the order the steps ran, and in milliseconds
/// that agree with the time of the whole command buffer.
#[test]
fn timed_commands_measure_each_step() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    // Some GPUs, such as the virtual ones of CI runners, take no timestamps between encoders.
    let Some(mut timer) = Timer::new(&device) else {
        eprintln!("skipped: this GPU takes no timestamps between encoders");
        return;
    };
    let library = device.compile(SOURCE, Math::Safe).unwrap();
    let spin = library.pipeline("spin").unwrap();
    let threads = 1 << 16;
    let out = device.new_zeroed_buffer(threads * 4);
    let queue = device.new_queue();

    // The first frames also warm up the GPU.
    for _ in 0..3 {
        let mut commands = queue.new_timed_commands(&mut timer);
        commands.step("short");
        commands.dispatch(&spin, (threads, 1), &[&out], &[], &2_000u32);
        commands.step("long");
        commands.dispatch(&spin, (threads, 1), &[&out], &[], &10_000u32);
        commands.dispatch(&spin, (threads, 1), &[&out], &[], &10_000u32);
        let submission = commands.commit();
        let total = submission.wait().expect("GPU error");
        let steps = submission.steps();

        let names: Vec<_> = steps.iter().map(|s| s.name).collect();
        assert_eq!(names, ["short", "long"]);
        let (short, long) = (steps[0], steps[1]);
        assert_eq!(short.start_ms, 0.0);
        assert!(long.start_ms >= short.ms * 0.9, "{steps:?}");
        assert!(long.ms > short.ms * 3.0, "{steps:?}");
        let sum = short.ms + long.ms;
        assert!(
            sum <= total * 1.05 + 0.05,
            "steps {sum} ms, buffer {total} ms"
        );
        assert!(sum >= total * 0.5, "steps {sum} ms, buffer {total} ms");
    }

    // Untimed commands ignore steps.
    let mut commands = queue.new_commands();
    commands.step("ignored");
    commands.dispatch(&spin, (threads, 1), &[&out], &[], &10u32);
    let submission = commands.commit();
    submission.wait().expect("GPU error");
    assert!(submission.steps().is_empty());
}
