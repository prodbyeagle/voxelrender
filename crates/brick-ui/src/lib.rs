//! A small user interface toolkit: text in a pixel font, and panels, sliders and switches
//! that are built from what a world of voxels is made of. See [`theme`].
//!
//! It knows nothing about the game. Interfaces are rebuilt from scratch every frame: call a
//! function per control, and it draws the control and changes the value it was given. The pictures
//! that go next to names are given to [`Ui::new`].
//!
//! ```ignore
//! ui.begin(input, scale, seconds);
//! ui.panel("Settings", "Esc: back", area, |ui| {
//!     let range = (0.0, 1.0);
//!     let slider = Slider { label: "Volume", text: "50 %", range, step: 0.1, default: 0.8, bend: 1.0 };
//!     ui.slider(&slider, &mut volume);
//! });
//! ui.render(&mut commands, &target);
//! ```

mod atlas;
mod painter;
mod picture;
mod text;
pub mod theme;
mod widgets;

pub use painter::{Align, Color, Fill, Painter, Pattern, Rect, Vec2, faded};
pub use picture::{Label, Picture};
pub use text::Style;
pub use theme::Materials;
pub use widgets::{Entry, Feedback, Input, Plant, Slider, Ui};
