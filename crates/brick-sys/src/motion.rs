//! Where the head points, from headphones with motion sensors such as AirPods, through CoreMotion.

use crate::{Id, Obj, class, msg, permission, sel};

#[link(name = "CoreMotion", kind = "framework")]
unsafe extern "C" {}

/// A `CMRotationMatrix`: nine doubles, row by row. Returned in memory, which the ABI handles.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RotationMatrix(pub [f64; 9]);

/// `CMAuthorizationStatus`: the user, or a rule of the system, does not allow it.
const RESTRICTED: isize = 1;
const DENIED: isize = 2;

/// Why there are no readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// macOS would kill the game for asking, see [`permission`].
    NotOwn,
    Denied,
    /// This Mac cannot read headphones.
    Unsupported,
}

/// Motion updates from the headphones that are connected. Stops when dropped.
pub struct Head {
    manager: Obj,
}

impl Head {
    /// Starts reading motion. The first time, macOS asks the user whether that is fine.
    pub fn start() -> Result<Self, Problem> {
        if !permission::is_own() {
            return Err(Problem::NotOwn);
        }
        // SAFETY: Each message matches the declaration in CoreMotion's headers. The manager is
        // owned, so it lives until `Head` is dropped.
        unsafe {
            let kind = class(c"CMHeadphoneMotionManager");
            if let RESTRICTED | DENIED = msg![kind, sel::authorization_status(); isize] {
                return Err(Problem::Denied);
            }
            let raw = msg![kind, sel::alloc(); Id];
            let manager =
                Obj::from_owned(msg![raw, sel::init(); Id]).ok_or(Problem::Unsupported)?;
            if !msg![manager.id(), sel::is_device_motion_available(); bool] {
                return Err(Problem::Unsupported);
            }
            msg![manager.id(), sel::start_device_motion_updates(); ()];
            Ok(Self { manager })
        }
    }

    /// The latest rotation of the head, or `None` until the first reading arrives.
    ///
    /// It turns directions of the room into directions of the head, row by row. In the room, z
    /// points up and x anywhere level. In the head, x points right, y ahead and z up.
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
