//! Draws every component into a PNG, without the game:
//! `cargo run -p brick-ui --example gallery -- gallery.png [page] [x] [y]`, and `LOOK=day` for the light
//! one
//!
//! With a place, in points, the mouse clicks there first and stays, to see a list that is open or
//! what is lit up.

use brick_core::png;
use brick_gpu::Device;
use brick_sys::AutoreleasePool;
use brick_ui::{Input, Picture, Rect, Ui, gallery, theme};
use std::path::Path;

const SIZE: [f32; 2] = [1000.0, 700.0];
const SCALE: f32 = 2.0;
/// Files in `assets/icons`.
const ICONS: [&str; gallery::PICTURES] = [
    "gear",
    "cloud",
    "palette",
    "cube",
    "loudspeaker",
    "play",
    "campfire",
    "gem",
    "heart",
];

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args.next().unwrap_or("gallery.png".into());
    let mut number = || args.next().map(|text| text.parse::<f32>()).transpose();
    let mut number = || number().map_err(|e| e.to_string());
    let page = number()?.unwrap_or(0.0) as usize;
    let cursor = number()?.zip(number()?).map(|(x, y)| [x, y]);
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().ok_or("no Metal device")?;
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/icons");
    let mut images = Vec::new();
    for name in ICONS {
        let bytes = std::fs::read(folder.join(name).with_extension("png"));
        images.push(png::decode(&bytes.map_err(|e| format!("{name}: {e}"))?)?);
    }
    let pictures: Vec<_> = (0..images.len() as u16).map(Picture).collect();
    let mut ui = Ui::new(&device, &images)?;
    if std::env::var("LOOK").is_ok_and(|look| look == "day") {
        ui.look = theme::DAY;
    }
    let mut gallery = gallery::Gallery::default();
    let [width, height] = SIZE.map(|side| (side * SCALE) as usize);
    let image = device.new_readable_texture(width, height);
    // Sizes are known after the first frame, pages are chosen in the second, and then comes the click.
    for frame in 0..10 {
        let input = Input {
            cursor: cursor.unwrap_or([-1.0; 2]),
            pressed: cursor.is_some() && frame == 5,
            move_focus: i32::from(frame == 1 && page > 0),
            change: i32::from(frame > 1 && frame < 2 + page),
            ..Input::default()
        };
        ui.begin(input, SIZE, SCALE, 0.4);
        // Grass, sky and stone, to see what the interface looks like over the world.
        let sky = Rect::new(0.0, 0.0, SIZE[0], SIZE[1]);
        ui.painter
            .rect(sky, brick_ui::Fill::plain(theme::rgb(0x7FA9D6)));
        let grass = Rect::new(0.0, 420.0, SIZE[0], SIZE[1]);
        ui.painter
            .rect(grass, brick_ui::Fill::plain(theme::rgb(0x6F9E2E)));
        gallery.show(&mut ui, &pictures);
    }
    let mut commands = device.new_queue().new_commands();
    ui.render(&mut commands, &image);
    commands.commit().wait()?;
    png::write(Path::new(&path), width, &image.read()).map_err(|e| format!("{path}: {e}"))
}
