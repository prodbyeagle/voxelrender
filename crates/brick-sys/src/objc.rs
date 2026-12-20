//! The Objective-C bridge: typed message sends, retain/release, autorelease pools.

use std::ffi::{CStr, CString, c_char, c_void};

pub type Id = *mut c_void;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Sel(pub(crate) *mut c_void);

#[link(name = "objc")]
unsafe extern "C" {
    /// Never call this directly: it must be cast to the method's exact signature. See [`msg!`].
    pub fn objc_msgSend();
    pub(crate) fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn sel_getName(sel: Sel) -> *const c_char;
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_retain(obj: Id) -> Id;
    fn objc_release(obj: Id);
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// Sends an Objective-C message: `msg![receiver, selector(), arg => Type, ... ; ReturnType]`.
///
/// Debug builds check that the receiver is non-nil, responds to the selector, and that the
/// argument count matches it. The argument and return types are not checked.
///
/// # Safety
/// The types must match the method's declaration exactly, and the receiver must be alive.
#[macro_export]
macro_rules! msg {
    ($obj:expr, $sel:expr $(, $arg:expr => $ty:ty)* ; $ret:ty) => {{
        let (obj, sel): ($crate::Id, $crate::Sel) = ($obj, $sel);
        if cfg!(debug_assertions) {
            let args: &[&str] = &[$(stringify!($ty)),*];
            $crate::objc::check_send(obj, sel, args.len());
        }
        let send: unsafe extern "C" fn($crate::Id, $crate::Sel $(, $ty)*) -> $ret =
            ::std::mem::transmute($crate::objc::objc_msgSend as *const ());
        send(obj, sel $(, $arg)*)
    }};
}

#[doc(hidden)]
pub unsafe fn check_send(obj: Id, sel: Sel, args: usize) {
    unsafe {
        let name = CStr::from_ptr(sel_getName(sel)).to_string_lossy();
        assert!(!obj.is_null(), "[nil {name}]");
        let arity = name.bytes().filter(|b| *b == b':').count();
        assert_eq!(arity, args, "wrong argument count for {name}");
        let responds: unsafe extern "C" fn(Id, Sel, Sel) -> bool =
            std::mem::transmute(objc_msgSend as *const ());
        assert!(
            responds(obj, crate::sel::responds_to_selector(), sel),
            "receiver does not respond to {name}"
        );
    }
}

/// An owned (+1) reference to an Objective-C object. Not `Send`: the pointer keeps it on its thread.
#[derive(Debug)]
pub struct Obj(Id);

impl Obj {
    /// Takes ownership of a +1 reference, as returned by `alloc`, `new*`, `copy*` and `Create*`.
    ///
    /// # Safety
    /// `id` must be nil or a live object whose reference the caller gives up.
    pub unsafe fn from_owned(id: Id) -> Option<Self> {
        (!id.is_null()).then_some(Self(id))
    }

    /// Retains an object the caller only borrowed, such as an autoreleased return value.
    ///
    /// # Safety
    /// `id` must be nil or a live object.
    pub unsafe fn retain(id: Id) -> Option<Self> {
        (!id.is_null()).then(|| Self(unsafe { objc_retain(id) }))
    }

    pub fn id(&self) -> Id {
        self.0
    }
}

impl Clone for Obj {
    fn clone(&self) -> Self {
        Self(unsafe { objc_retain(self.0) })
    }
}

impl Drop for Obj {
    fn drop(&mut self) {
        unsafe { objc_release(self.0) }
    }
}

/// Drains everything autoreleased during its lifetime. Pools must be dropped in reverse order,
/// which scoping them to a block guarantees.
pub struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    #[allow(clippy::new_without_default)]
    #[must_use = "the pool drains as soon as it is dropped"]
    pub fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

/// Looks up a class, which can receive messages like any object. Panics if it does not exist.
pub fn class(name: &CStr) -> Id {
    let class = unsafe { objc_getClass(name.as_ptr()) };
    assert!(!class.is_null(), "Objective-C class {name:?} not found");
    class
}

pub fn nsstring(text: &str) -> Obj {
    let text = CString::new(text).expect("string contains a NUL byte");
    unsafe {
        let id = msg![class(c"NSString"), crate::sel::string_with_utf8_string(), text.as_ptr() => *const c_char; Id];
        Obj::retain(id).expect("NSString creation failed")
    }
}

/// Copies an `NSString` into a Rust string. Nil becomes an empty string.
///
/// # Safety
/// `string` must be nil or a live `NSString`.
pub unsafe fn string_from(string: Id) -> String {
    if string.is_null() {
        return String::new();
    }
    unsafe {
        let utf8 = msg![string, crate::sel::utf8_string(); *const c_char];
        CStr::from_ptr(utf8).to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sel;

    #[test]
    fn strings_round_trip() {
        let _pool = AutoreleasePool::new();
        for text in ["", "voxel", "À-trous 🧊"] {
            assert_eq!(unsafe { string_from(nsstring(text).id()) }, text);
        }
    }

    #[test]
    fn clone_and_drop_balance_the_retain_count() {
        let _pool = AutoreleasePool::new();
        unsafe {
            let object = Obj::from_owned(msg![class(c"NSObject"), sel::new(); Id]).unwrap();
            let count = || msg![object.id(), sel::retain_count(); usize];
            assert_eq!(count(), 1);
            let copy = object.clone();
            assert_eq!(count(), 2);
            drop(copy);
            assert_eq!(count(), 1);
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "does not respond to newCommandQueue")]
    fn unknown_selectors_panic_in_debug() {
        let string = nsstring("not a device");
        unsafe { msg![string.id(), sel::new_command_queue(); Id] };
    }
}
