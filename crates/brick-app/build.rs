//! Embeds `Info.plist` into the game binary. macOS asks for permissions, such as motion from
//! AirPods, from the usage texts in that file, and a plain binary has no other place for them.

use std::env;

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let plist = format!("{manifest}/Info.plist");
    println!("cargo:rerun-if-changed=Info.plist");
    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{plist}");
}
