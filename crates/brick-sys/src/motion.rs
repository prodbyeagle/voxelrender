//! Where the head points, from headphones with motion sensors such as AirPods, through CoreMotion.

use crate::{Id, Obj, class, msg, sel};

#[link(name = "CoreMotion", kind = "framework")]
unsafe extern "C" {}

/// A `CMRotationMatrix`: nine doubles, row by row. Returned in memory, which the ABI handles.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RotationMatrix(pub [f64; 9]);

/// Motion updates from the headphones that are connected. Stops when dropped.
pub struct Head {
    manager: Obj,
}

impl Head {
    /// Starts reading motion. `None` if no connected headphones can report it.
    pub fn start() -> Option<Self> {
        // SAFETY: Each message matches the declaration in CoreMotion's headers. The manager is
        // owned, so it lives until `Head` is dropped.
        unsafe {
            let raw = msg![class(c"CMHeadphoneMotionManager"), sel::alloc(); Id];
            let manager = Obj::from_owned(msg![raw, sel::init(); Id])?;
            if !msg![manager.id(), sel::is_device_motion_available(); bool] {
                return None;
            }
            msg![manager.id(), sel::start_device_motion_updates(); ()];
            Some(Self { manager })
        }
    }

    /// The latest rotation of the head, or `None` until the first reading arrives.
    pub fn rotation(&self) -> Option<[f64; 9]> {
        // SAFETY: The manager is alive. The motion and attitude are owned by the system and
        // autoreleased, so they are only read here, on the thread that calls this.
        unsafe {
            let motion = msg![self.manager.id(), sel::device_motion(); Id];
            if motion.is_null() {
                return None;
            }
            let attitude: Id = msg![motion, sel::attitude(); Id];
            if attitude.is_null() {
                return None;
            }
            Some(msg![attitude, sel::rotation_matrix(); RotationMatrix].0)
        }
    }
}

impl Drop for Head {
    fn drop(&mut self) {
        // SAFETY: The manager is still alive here, and stopping it takes no arguments.
        unsafe { msg![self.manager.id(), sel::stop_device_motion_updates(); ()] }
    }
}
