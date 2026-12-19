use bs_gpu::{ClearColor, Device};
use bs_sys::AutoreleasePool;

/// Drives the whole bridge: object creation, structs by value and by reference, and readback.
#[test]
fn clear_writes_the_exact_color() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    assert!(!device.name().is_empty());

    let target = device.new_readable_target(7, 5);
    let mut commands = device.new_queue().new_commands();
    let color = ClearColor {
        r: 1.0,
        g: 0.4,
        b: 0.2,
        a: 0.0,
    };
    commands.clear(&target, color);
    let gpu_ms = commands.commit().wait().expect("GPU error");

    assert!(gpu_ms >= 0.0);
    assert_eq!(target.read(), vec![[255, 102, 51, 0]; 35]);
}
