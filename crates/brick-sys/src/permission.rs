//! Makes the game answer for its own permissions.
//!
//! macOS asks the app that started a program, not the program, whether it may read things such as
//! motion. If that app has no text for the question, as most terminals and editors do not, macOS
//! kills the program instead of asking. A program that was started with its responsibility
//! disclaimed answers for itself, with the text of its own `Info.plist`.

use std::env;
use std::ffi::{CStr, CString, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::process;
use std::ptr::{null, null_mut};

/// Holds the number of the process that answers for itself. It stays the same when a process
/// replaces itself, and no longer fits in programs that inherit the variable.
const MARK: &str = "BRICKSTORM_OWN_PERMISSIONS";
/// Replaces the calling process instead of starting another.
const SPAWN_SETEXEC: i16 = 0x40;
const DEFAULT_LIBRARIES: *mut c_void = -2isize as *mut c_void;

/// `posix_spawnattr_t`.
type Attributes = *mut c_void;
type SetDisclaim = unsafe extern "C" fn(*mut Attributes, c_int) -> c_int;

unsafe extern "C" {
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn posix_spawnattr_init(attributes: *mut Attributes) -> c_int;
    fn posix_spawnattr_setflags(attributes: *mut Attributes, flags: i16) -> c_int;
    fn posix_spawnattr_destroy(attributes: *mut Attributes) -> c_int;
    fn posix_spawn(
        pid: *mut c_int,
        path: *const c_char,
        file_actions: *const c_void,
        attributes: *const Attributes,
        arguments: *const *const c_char,
        environment: *const *const c_char,
    ) -> c_int;
}

/// Whether macOS asks this process itself for permissions.
pub fn is_own() -> bool {
    env::var(MARK).is_ok_and(|mark| mark == process::id().to_string())
}

/// Starts the program again in the same process, so that it answers for its own permissions.
/// Only returns if that is already so, or not possible. Call it first, as all else is lost.
pub fn take_over() {
    if !is_own() {
        // Without it the game runs as well, only without what needs permission.
        let _ = restart();
    }
}

fn text(bytes: &OsStr) -> Option<CString> {
    CString::new(bytes.as_bytes()).ok()
}

/// Pointers to all of the strings, and the null that ends the list.
fn pointers(strings: &[CString]) -> Vec<*const c_char> {
    let all = strings.iter().map(|s| s.as_ptr());
    all.chain([null()]).collect()
}

fn restart() -> Option<()> {
    // Not in any header, so it may be gone in a later macOS. Then nothing happens here.
    const NAME: &CStr = c"responsibility_spawnattrs_setdisclaim";
    let path = text(env::current_exe().ok()?.as_os_str())?;
    let arguments: Vec<CString> = env::args_os().map(|a| text(&a)).collect::<Option<_>>()?;
    let mut environment: Vec<CString> = env::vars_os()
        .filter(|(name, _)| name != MARK)
        .map(|(name, value)| {
            let line = [name.as_bytes(), b"=", value.as_bytes()].concat();
            CString::new(line).ok()
        })
        .collect::<Option<_>>()?;
    environment.push(CString::new(format!("{MARK}={}", process::id())).ok()?);
    let (arguments_list, environment_list) = (pointers(&arguments), pointers(&environment));

    // SAFETY: The function found has had this signature since macOS 10.14. The attributes are
    // initialized before use. All strings and lists end with null and outlive the calls.
    unsafe {
        let found = dlsym(DEFAULT_LIBRARIES, NAME.as_ptr());
        if found.is_null() {
            return None;
        }
        let set_disclaim: SetDisclaim = std::mem::transmute(found);
        let mut attributes: Attributes = null_mut();
        if posix_spawnattr_init(&mut attributes) != 0 {
            return None;
        }
        if posix_spawnattr_setflags(&mut attributes, SPAWN_SETEXEC) == 0
            && set_disclaim(&mut attributes, 1) == 0
        {
            // Does not come back if it works.
            posix_spawn(
                null_mut(),
                path.as_ptr(),
                null(),
                &attributes,
                arguments_list.as_ptr(),
                environment_list.as_ptr(),
            );
        }
        posix_spawnattr_destroy(&mut attributes);
    }
    None
}
