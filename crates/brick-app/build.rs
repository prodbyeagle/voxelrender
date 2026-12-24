//! Lists all icons in `assets/icons`, so that a new one only has to be put there: `cactus.png`
//! becomes `icons::CACTUS`. See `src/icons.rs`.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// From this crate. Not the full path, or a copy of the repository with the same target directory
/// would go on with the icons of the other one.
const FOLDER: &str = "../../assets/icons";

fn main() {
    let variable = |name| PathBuf::from(env::var_os(name).expect("cargo sets this"));
    let folder = variable("CARGO_MANIFEST_DIR").join(FOLDER);
    println!("cargo:rerun-if-changed={FOLDER}");

    let entries = fs::read_dir(folder).expect("assets/icons can be read");
    let paths = entries.map(|entry| entry.expect("assets/icons can be read").path());
    let mut icons: Vec<String> = paths
        .filter(|path| path.extension().is_some_and(|end| end == "png"))
        .map(|path| name(&path))
        .collect();
    icons.sort();

    let mut code = String::new();
    for (number, name) in icons.iter().enumerate() {
        let constant = name.to_uppercase();
        let _ = writeln!(code, "pub const {constant}: Picture = Picture({number});");
    }
    // In small letters, as constants are named like icons.
    code += "/// The name and the contents of each, in the order of their names.\n";
    code += "pub fn files() -> &'static [(&'static str, &'static [u8])] {\n    &[\n";
    for name in &icons {
        let path = format!(r#"concat!(env!("CARGO_MANIFEST_DIR"), "/{FOLDER}/{name}.png")"#);
        let _ = writeln!(code, "        ({name:?}, include_bytes!({path})),");
    }
    code += "    ]\n}\n";
    fs::write(variable("OUT_DIR").join("icons.rs"), code).expect("the list can be written");
}

/// The name of an icon, which must also do as the name of a constant.
fn name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let is_good = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'));
    assert!(
        is_good,
        "{}: icons are named like `round_tree.png`",
        path.display()
    );
    name.into_owned()
}
