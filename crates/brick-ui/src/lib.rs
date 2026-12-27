//! A small user interface toolkit for games, in pixel art.
//!
//! It knows nothing about the game. Interfaces are rebuilt from scratch every frame. A component is
//! made with `new`, gets its properties one after the other, and is there after `show`. Those that
//! change a value are given it, those that can be pressed return whether they were.
//!
//! ```ignore
//! ui.begin(input, size, scale, seconds);
//! Card::new("Ton").icon(icons::LOUDSPEAKER).width(420.0).anchor(Anchor::Center, 0.0).show(ui, |ui| {
//!     Group::new("Lautstärke").show(ui, |ui| {
//!         Slider::new("Musik", &mut music, (0.0, 1.0)).text("80 %").show(ui);
//!         Toggle::new("Im Hintergrund", &mut in_background).show(ui);
//!     });
//!     is_done = Button::new("Fertig").primary().show(ui);
//! });
//! ui.render(&mut commands, &target);
//! ```
//!
//! | | |
//! |---|---|
//! | Containers | [`View`], [`Card`], [`Group`], [`Scroll`], [`Space`] |
//! | To look at | [`Text`], [`Heading`], [`Icon`], [`Fact`], [`Key`], [`Badge`], [`Progress`], [`Line`], [`Bricks`] |
//! | To press | [`Button`], [`Item`], [`Slot`], [`Swatch`] |
//! | To change | [`Toggle`], [`Slider`], [`Choice`], [`Dropdown`], [`Field`], [`Curve`] |
//!
//! Colors and sizes are in [`theme`]. For drawing something of one's own, there are
//! [`Ui::reserve`] and [`Ui::painter`].

mod atlas;
mod bricks;
mod buttons;
mod card;
mod controls;
mod dropdown;
pub mod gallery;
mod labels;
mod layout;
mod painter;
mod pixels;
mod text;
pub mod theme;
mod ui;

pub use bricks::Bricks;
pub use buttons::{Button, Item, Kind, Slot, Swatch};
pub use card::{Card, Group};
pub use controls::{Choice, Curve, Field, Slider, Toggle};
pub use dropdown::Dropdown;
pub use labels::{Badge, Fact, Heading, Icon, Key, Line, Progress, Text};
pub use layout::{Anchor, Scroll, Space, View};
pub use painter::{Align, Color, Fill, Painter, Pattern, Picture, Rect, Vec2};
pub use text::Size;
pub use theme::{Surface, faded};
pub use ui::{Feedback, Input, Ui};
