use brick_gpu::{Device, Math};
use brick_sys::AutoreleasePool;

const SOURCE: &str = "
#include <metal_stdlib>
using namespace metal;
kernel void fill(device uint *out [[buffer(0)]], constant uint &factor [[buffer(1)]],
                 texture2d<float, access::write> image [[texture(0)]],
                 uint2 at [[thread_position_in_grid]]) {
    out[at.x + at.y * 7] = (at.x + at.y * 7) * factor;
    image.write(float4(1.0, 0.4, float(at.x) / 255.0, 0.0), at);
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
