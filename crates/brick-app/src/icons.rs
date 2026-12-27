//! The icons of the interface. Each one is a file in `assets/icons`, and there is no list to keep:
//! `cactus.png` is [`CACTUS`] in the code, and `icon = cactus` in `biomes.cfg` and `presets.cfg`.
//! They are built into the game, so a new or changed one shows up after the next build.
//!
//! They are 9x9 pixels, so that those of all icons are equally large. Others work, too, as long as
//! they are square.

use brick_core::png::{self, Image};
use brick_ui::Picture;
use std::sync::LazyLock;

/// Written by `build.rs`: a constant for every icon, and `files` with their names and contents.
#[allow(dead_code)]
mod list {
    use super::Picture;
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}
pub use list::*;

/// Some to look at next to the components of the interface.
pub const EXAMPLES: [Picture; brick_ui::gallery::PICTURES] = [
    GEAR,
    CLOUD,
    PALETTE,
    CUBE,
    LOUDSPEAKER,
    PLAY,
    CAMPFIRE,
    GEM,
    HEART,
];

static IMAGES: LazyLock<Vec<Image>> = LazyLock::new(|| {
    let read = |(name, file): &(&str, &[u8])| {
        png::decode(file).unwrap_or_else(|e| panic!("the icon {name} is broken: {e}"))
    };
    files().iter().map(read).collect()
});

/// All of them, for [`brick_ui::Ui::new`].
pub fn images() -> &'static [Image] {
    &IMAGES
}

pub fn image(icon: Picture) -> &'static Image {
    &IMAGES[usize::from(icon.0)]
}

/// The icon that a file with settings asks for.
pub fn by_name(name: &str) -> Option<Picture> {
    let found = files().binary_search_by_key(&name, |(known, _)| known);
    found.ok().map(|number| Picture(number as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_shown() {
        for ((name, _), image) in files().iter().zip(images()) {
            assert_eq!(image.width, image.height(), "{name} is not square");
            assert!(image.width <= 32, "{name} is too large for an icon");
            assert!(image.pixels.iter().any(|p| p[3] > 0), "{name} is empty");
        }
    }

    #[test]
    fn icons_are_found_by_name() {
        assert_eq!(by_name("cactus"), Some(CACTUS));
        for (i, (name, _)) in files().iter().enumerate() {
            assert_eq!(by_name(name), Some(Picture(i as u16)), "{name}");
        }
        assert_eq!(by_name("Cactus"), None);
        assert_eq!(by_name(""), None);
    }
}
