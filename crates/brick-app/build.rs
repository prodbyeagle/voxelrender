//! Lists all icons in `assets/icons`, so that a new one only has to be put there: `cactus.png`
//! becomes `icons::CACTUS`. See `src/icons.rs`. The same for effects in `assets/particles`.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

/// From this crate. Not the full path, or a copy of the repository with the same target directory
/// would go on with the icons of the other one.
const ICONS: &str = "../../assets/icons";
const EFFECTS: &str = "../../assets/particles";

fn main() {
    let icons = names(ICONS, "png");
    let mut code = String::new();
    for (number, name) in icons.iter().enumerate() {
        let constant = name.to_uppercase();
        let _ = writeln!(code, "pub const {constant}: Picture = Picture({number});");
    }
    // In small letters, as constants are named like icons.
    code += "/// The name and the contents of each, in the order of their names.\n";
    code += "pub fn files() -> &'static [(&'static str, &'static [u8])] {\n    &[\n";
    for name in &icons {
        let path = path_to(ICONS, name, "png");
        let _ = writeln!(code, "        ({name:?}, include_bytes!({path})),");
    }
    code += "    ]\n}\n";
    write("icons.rs", &code);

    let mut code = String::from("&[\n");
    for name in names(EFFECTS, "cfg") {
        let path = path_to(EFFECTS, &name, "cfg");
        let _ = writeln!(code, "    ({name:?}, include_str!({path})),");
    }
    write("effects.rs", &(code + "]\n"));
}

fn variable(name: &str) -> PathBuf {
    PathBuf::from(env::var_os(name).expect("cargo sets this"))
}

/// The names of all files in a folder that end in `end`, in their order.
fn names(folder: &str, end: &str) -> Vec<String> {
    println!("cargo:rerun-if-changed={folder}");
    let entries = fs::read_dir(variable("CARGO_MANIFEST_DIR").join(folder));
    let entries = entries.unwrap_or_else(|e| panic!("{folder}: {e}"));
    let paths = entries.map(|entry| entry.unwrap_or_else(|e| panic!("{folder}: {e}")).path());
    let mut names: Vec<String> = paths
        .filter(|path| path.extension().is_some_and(|found| found == end))
        .map(|path| name(&path))
        .collect();
    names.sort();
    names
}

/// The path to a file, as code.
fn path_to(folder: &str, name: &str, end: &str) -> String {
    format!(r#"concat!(env!("CARGO_MANIFEST_DIR"), "/{folder}/{name}.{end}")"#)
}

fn write(file: &str, code: &str) {
    fs::write(variable("OUT_DIR").join(file), code).expect("the list can be written");
}

/// The name of a file, which must also do as the name of a constant.
fn name(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let is_good = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_'));
    assert!(
        is_good,
        "{}: files are named like `round_tree`",
        path.display()
    );
    name.into_owned()
}
