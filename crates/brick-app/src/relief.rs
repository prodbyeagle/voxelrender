//! A map of the land around the camera, seen from above with light from the north west. It sits
//! next to the debug menu while the page about the land is open, so that changes to the land show
//! at once, also those far away.

use brick_gen::{Terrain, WaterKind};
use brick_render::Camera;
use brick_ui::theme::PX;
use brick_ui::{Align, Fill, Painter, Rect, Size, Ui, theme};

/// Cells along each side of the map.
const CELLS: i32 = 64;
/// Rows worked out per frame while an older map is shown. Each takes about 0.1 ms.
const ROWS_PER_FRAME: i32 = 6;
/// Names of the sizes of the map, and how many meters it is wide.
pub const ZOOMS: [(&str, f32); 4] = [
    ("1 km", 1000.0),
    ("3 km", 3000.0),
    ("8 km", 8000.0),
    ("20 km", 20_000.0),
];
pub const DEFAULT_ZOOM: usize = 1;
/// Room for the map next to the menu, in points.
const SIDE: f32 = 300.0;
const GAP: f32 = 14.0;

const SEA_SHALLOW: [f32; 3] = [0.24, 0.55, 0.68];
const SEA_DEEP: [f32; 3] = [0.05, 0.14, 0.33];
const FRESH_WATER: [f32; 3] = [0.20, 0.47, 0.72];
/// Colors of the land by height in meters.
const HEIGHTS: [(f32, [f32; 3]); 6] = [
    (0.0, [0.80, 0.76, 0.55]),
    (1.5, [0.40, 0.62, 0.30]),
    (15.0, [0.55, 0.64, 0.34]),
    (35.0, [0.60, 0.52, 0.37]),
    (60.0, [0.58, 0.56, 0.55]),
    (80.0, [0.96, 0.96, 0.98]),
];

pub struct Relief {
    pub zoom: usize,
    shown: Option<Grid>,
    pending: Option<Grid>,
}

impl Default for Relief {
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            shown: None,
            pending: None,
        }
    }
}

/// Heights on a square of cells.
struct Grid {
    /// Cell of the middle, and how many voxels wide each one is.
    middle: [i32; 2],
    cell: i32,
    /// How many rows are done, from north to south.
    rows: i32,
    /// In meters.
    heights: Vec<f32>,
    water: Vec<Option<WaterKind>>,
}

impl Grid {
    fn new(middle: [i32; 2], cell: i32) -> Self {
        let count = (CELLS * CELLS) as usize;
        Self {
            middle,
            cell,
            rows: 0,
            heights: Vec::with_capacity(count),
            water: Vec::with_capacity(count),
        }
    }

    fn is_done(&self) -> bool {
        self.rows == CELLS
    }

    fn add_rows(&mut self, terrain: &Terrain, rows: i32) {
        let meters = terrain.settings().scale.meters();
        let half = CELLS / 2;
        for _ in 0..rows.min(CELLS - self.rows) {
            let z = (self.middle[1] + self.rows - half) * self.cell + self.cell / 2;
            for column in 0..CELLS {
                let x = (self.middle[0] + column - half) * self.cell + self.cell / 2;
                let site = terrain.site(x, z, f64::from(self.cell));
                self.heights.push(site.height as f32 * meters);
                self.water.push(site.water);
            }
            self.rows += 1;
        }
    }

    /// The lowest and the highest ground.
    fn range(&self) -> [f32; 2] {
        let lowest = self.heights.iter().copied().fold(f32::INFINITY, f32::min);
        let highest = self
            .heights
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        [lowest, highest]
    }
}

impl Relief {
    /// For when the world was built anew.
    pub fn forget(&mut self) {
        self.shown = None;
        self.pending = None;
    }

    /// Works on the map around the camera. A new one is shown once it is done.
    fn update(&mut self, terrain: &Terrain, camera: &Camera) {
        let meters = terrain.settings().scale.meters();
        let width = ZOOMS[self.zoom].1;
        let cell = ((width / CELLS as f32 / meters) as i32).max(1);
        // Moves by a few cells at a time, so that a slow walk does not keep it busy.
        let step = 4;
        let [x, _, z] = camera.voxel();
        let middle = [x, z].map(|c| c.div_euclid(cell * step) * step);
        let wanted = |grid: &Grid| grid.middle == middle && grid.cell == cell;
        if self.shown.as_ref().is_some_and(wanted) {
            self.pending = None;
            return;
        }
        if !self.pending.as_ref().is_some_and(wanted) {
            self.pending = Some(Grid::new(middle, cell));
        }
        let pending = self.pending.as_mut().expect("just made");
        // Without anything to show yet, the whole map is made at once.
        let rows = if self.shown.is_some() {
            ROWS_PER_FRAME
        } else {
            CELLS
        };
        pending.add_rows(terrain, rows);
        if pending.is_done() {
            self.shown = self.pending.take();
        }
    }

    /// Draws the map to the left of an area, if there is room.
    pub fn show(&mut self, ui: &mut Ui, terrain: &Terrain, camera: &Camera, next_to: Rect) {
        let left = next_to.x - GAP - SIDE;
        if left < GAP {
            return;
        }
        self.update(terrain, camera);
        let Some(grid) = &self.shown else {
            return;
        };
        let title = 22.0 * PX;
        let legend = 36.0 * PX;
        let inner = SIDE - 2.0 * theme::PADDING;
        // At the bottom, as the statistics are at the top.
        let height = title + inner + legend;
        let area = Rect::new(left, next_to.bottom() - height, SIDE, height);
        ui.painter.rect(area, theme::GLASS.fill);
        let painter = &mut ui.painter;
        let top = area.y + title;
        let x0 = area.x + theme::PADDING;
        let name = format!("Karte, {}", ZOOMS[self.zoom].0);
        let at = [x0, area.y + title * 0.5];
        painter.text(&name, at, Size::Bold, Align::Left, theme::BONE);

        let size = inner / CELLS as f32;
        let meters_per_cell = grid.cell as f32 * terrain.settings().scale.meters();
        let height = |column: i32, row: i32| {
            let [c, r] = [column, row].map(|v| v.clamp(0, CELLS - 1));
            grid.heights[(c + r * CELLS) as usize].max(0.0)
        };
        for row in 0..CELLS {
            for column in 0..CELLS {
                let index = (column + row * CELLS) as usize;
                let ground = grid.heights[index];
                let color = match grid.water[index] {
                    Some(WaterKind::Sea) => {
                        let deep = (-ground / 18.0).clamp(0.0, 1.0);
                        mix(SEA_SHALLOW, SEA_DEEP, deep)
                    }
                    Some(_) => FRESH_WATER,
                    None => {
                        // Slopes are made steeper, so that hills show.
                        let dx = (height(column + 1, row) - height(column - 1, row))
                            / (2.0 * meters_per_cell);
                        let dz = (height(column, row + 1) - height(column, row - 1))
                            / (2.0 * meters_per_cell);
                        let [dx, dz] = [dx, dz].map(|d| d * 4.0);
                        land_color(ground).map(|c| c * (0.35 + 0.65 * shade(dx, dz)))
                    }
                };
                let rect = Rect::new(
                    x0 + column as f32 * size,
                    top + row as f32 * size,
                    size + 0.5,
                    size + 0.5,
                );
                painter.rect(rect, Fill::plain([color[0], color[1], color[2], 1.0]));
            }
        }

        let start = grid.middle.map(|c| (c - CELLS / 2) * grid.cell);
        let points = size / grid.cell as f32;
        mark_camera(painter, camera, ([x0, top], start), points);

        let [lowest, highest] = grid.range();
        let line = top + inner + 11.0 * PX;
        let text = format!("Höchster Punkt {highest:.0} m, tiefster {lowest:.0} m");
        painter.text(&text, [x0, line], Size::Small, Align::Left, theme::BONE);
        // The colors of heights.
        let width = inner / HEIGHTS.len() as f32;
        for (i, (meters, [r, g, b])) in HEIGHTS.iter().enumerate() {
            let (x, y) = (x0 + i as f32 * width, line + 13.0 * PX);
            let swatch = Rect::new(x, y - 3.0 * PX, 6.0 * PX, 6.0 * PX);
            painter.rect(swatch, Fill::plain([*r, *g, *b, 1.0]));
            let at = [x + 8.0 * PX, y];
            let label = format!("{meters:.0}");
            painter.text(&label, at, Size::Small, Align::Left, theme::GLASS.dim);
        }
    }
}

/// How bright a slope is, with light from the north west. `dx` rises to the east, `dz` to the south.
fn shade(dx: f32, dz: f32) -> f32 {
    let light = (dx + dz) * 0.55 + 0.8;
    (light / (dx * dx + dz * dz + 1.0).sqrt()).clamp(0.2, 1.2)
}

fn land_color(height: f32) -> [f32; 3] {
    let after = HEIGHTS.partition_point(|(h, _)| *h <= height);
    if after == 0 {
        return HEIGHTS[0].1;
    }
    let (h0, c0) = HEIGHTS[after - 1];
    let Some((h1, c1)) = HEIGHTS.get(after) else {
        return c0;
    };
    mix(c0, *c1, (height - h0) / (h1 - h0))
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Draws where the camera is on a map, and where it looks. `corner` is the north west corner of the
/// map, on the screen and in voxels, and `points` how wide a voxel is.
pub fn mark_camera(
    painter: &mut Painter,
    camera: &Camera,
    (corner, start): ([f32; 2], [i32; 2]),
    points: f32,
) {
    let [x, _, z] = camera.position;
    let at = [
        corner[0] + (x - f64::from(start[0])) as f32 * points,
        corner[1] + (z - f64::from(start[1])) as f32 * points,
    ];
    let forward = camera.forward();
    let flat = [forward.x, forward.z];
    let length = flat[0].hypot(flat[1]).max(1e-3);
    for step in 1..=4 {
        let reach = step as f32 * 4.0;
        let dot = [
            at[0] + flat[0] / length * reach,
            at[1] + flat[1] / length * reach,
        ];
        painter.rect(Rect::around(dot, [2.0 * PX; 2]), Fill::plain(theme::BONE));
    }
    let mark = Fill {
        border: theme::INK,
        border_width: PX,
        ..Fill::plain(theme::BRASS)
    };
    painter.rect(Rect::around(at, [6.0 * PX; 2]), mark);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_water_the_map_has_none() {
        let (biomes, trees) = brick_gen::included();
        let settings = brick_gen::WorldSettings {
            seed: 1,
            water: false,
            ..Default::default()
        };
        let dry = Terrain::new(settings, biomes, &trees);
        let wet = Terrain::with_seed(1);
        let sea = (0..1000)
            .map(|i| i * 500)
            .find(|&x| wet.site(x, 0, 100.0).water.is_some())
            .expect("water along the way");
        let grid = |terrain: &Terrain| {
            let mut grid = Grid::new([sea.div_euclid(100), 0], 100);
            grid.add_rows(terrain, CELLS);
            grid
        };
        assert!(grid(&wet).water.iter().any(Option::is_some));
        assert!(grid(&dry).water.iter().all(Option::is_none));
    }

    #[test]
    fn light_comes_from_the_north_west() {
        // Rising to the east and south faces north west.
        assert!(shade(0.5, 0.5) > shade(0.0, 0.0));
        assert!(shade(-0.5, -0.5) < shade(0.0, 0.0));
    }
}
