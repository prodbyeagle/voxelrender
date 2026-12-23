//! Calls back while AppKit keeps the run loop to itself, as it does while a window is resized.

use crate::Id;
use crate::ffi::{CFRelease, NSEventTrackingRunLoopMode};
use std::ffi::c_void;
use std::ptr::null;

/// How long after one call the next is due, in seconds. The caller paces itself.
const INTERVAL: f64 = 0.001;

/// `CFRunLoopTimerContext`.
#[repr(C)]
struct Context {
    version: isize,
    info: *const c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopGetCurrent() -> Id;
    fn CFRunLoopAddTimer(run_loop: Id, timer: Id, mode: Id);
    fn CFRunLoopTimerCreate(
        allocator: *const c_void,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callback: unsafe extern "C" fn(Id, *mut c_void),
        context: *const Context,
    ) -> Id;
    fn CFRunLoopTimerInvalidate(timer: Id);
}

/// Takes the timer off the run loop when dropped, also if the body panics.
struct Timer(Id);

impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            CFRunLoopTimerInvalidate(self.0);
            CFRelease(self.0.cast_const());
        }
    }
}

unsafe extern "C" fn call(_timer: Id, info: *mut c_void) {
    // `while_tracking` keeps the closure alive for as long as the timer is valid.
    let tick = unsafe { *info.cast::<&dyn Fn()>() };
    tick();
}

/// Runs `body`. If the run loop of this thread tracks events meanwhile, `tick` is called again and
/// again, in between the events. It is not called from within itself.
pub fn while_tracking<R>(tick: &dyn Fn(), body: impl FnOnce() -> R) -> R {
    let context = Context {
        version: 0,
        info: (&raw const tick).cast(),
        retain: null(),
        release: null(),
        copy_description: null(),
    };
    // The timer is made and removed on this thread, and `tick` outlives it.
    let _timer = unsafe {
        let now = CFAbsoluteTimeGetCurrent();
        let timer = CFRunLoopTimerCreate(null(), now, INTERVAL, 0, 0, call, &context);
        assert!(!timer.is_null(), "CFRunLoopTimer creation failed");
        CFRunLoopAddTimer(CFRunLoopGetCurrent(), timer, NSEventTrackingRunLoopMode);
        Timer(timer)
    };
    body()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::NSDefaultRunLoopMode;
    use std::cell::Cell;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRunLoopRunInMode(mode: Id, seconds: f64, return_after_source: u8) -> i32;
    }

    #[test]
    fn ticks_only_while_tracking() {
        let ticks = Cell::new(0);
        let tick = || ticks.set(ticks.get() + 1);
        let run = |mode| unsafe { CFRunLoopRunInMode(mode, 0.05, 0) };
        while_tracking(&tick, || {
            run(unsafe { NSDefaultRunLoopMode });
            assert_eq!(ticks.get(), 0);
            run(unsafe { NSEventTrackingRunLoopMode });
            assert!(ticks.get() > 1);
        });
        let before = ticks.get();
        run(unsafe { NSEventTrackingRunLoopMode });
        assert_eq!(ticks.get(), before);
    }
}
