//! Messages that show up in Console.app, through the system log that `NSLog` writes to.

use crate::Obj;
use crate::{Id, nsstring};

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    fn NSLog(format: Id, ...);
}

/// Writes a line to the system log, where Console.app shows it. Terminal output alone does not
/// reach it when the game is started from the Dock.
pub fn note(text: &str) {
    let text: Obj = nsstring(text);
    let format: Obj = nsstring("%@");
    // SAFETY: `%@` takes one Objective-C object, which is the string above and alive until the
    // call returns.
    unsafe { NSLog(format.id(), text.id()) }
}
