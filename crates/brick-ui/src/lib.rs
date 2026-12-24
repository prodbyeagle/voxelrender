//! A small user interface toolkit: text in a pixel font, and panels, sliders and switches
//! that are built from what a world of voxels is made of. See [`theme`].
//!
//! It knows nothing about the game. Interfaces are rebuilt from scratch every frame: call a
//! function per control, and it draws the control and changes the value it was given. The pictures
//! that go next to names are given to [`Ui::new`].
//!
//! ```ignore
//! ui.begin(input, scale, seconds);
//! ui.panel("Settings", area, |ui| {
//!     ui.slider(&Slider { label: "Volume", text: "50 %", range: (0.0, 1.0), step: 0.1 }, &mut volume);
//! });
//! ui.render(&mut commands, &target);
//! ```

mod atlas;
mod painter;
mod picture;
mod text;
pub mod theme;
mod widgets;

pub use painter::{Align, Color, Fill, Painter, Pattern, Rect, Vec2};
pub use picture::{Label, Picture};
pub use text::Style;
pub use theme::{Materials, Theme};
pub use widgets::{Entry, Feedback, Input, Plant, Slider, Ui};
