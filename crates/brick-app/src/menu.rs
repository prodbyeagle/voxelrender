//! The debug menu: every setting, and tools to look into the world, on pages.

use crate::icons;
use crate::presets::{LAND_GROUP, Preset};
use crate::relief::{self, Relief};
use crate::sound;
use crate::timeline;
use brick_core::{Config, config::SETTINGS, config::SWITCH, config::Setting};
use brick_gen::{Biome, Terrain, WaterKind};
use brick_render::{Camera, Holes, RingState};
use brick_ui::{Align, Color, Fill, Picture, Rect, Slider, Style, Ui, theme};
use brick_world::{Voxel, is_plant, main_material, materials};

const WIDTH: f32 = 460.0;
const MARGIN: f32 = 14.0;
/// Above the menu, for what grows on it.
const TURF_ROOM: f32 = 16.0;
const BIOMES_PER_ROW: usize = 4;
const PRESETS_PER_ROW: usize = 4;
/// Cells along each side of the biome map, and how many meters each one is wide.
const MAP_CELLS: i32 = 32;
const MAP_METERS: f32 = 80.0;
const MAP_WATER: Color = [0.10, 0.24, 0.42, 1.0];
/// How far the info page looks for what is in the middle of the screen, in meters.
const LOOK_METERS: f32 = 60.0;
/// How far "higher" lifts the camera, in meters.
const RISE_METERS: f32 = 50.0;

pub const PAGES: [(&str, Picture); 9] = [
    ("Welt", icons::GLOBE),
    ("Land", icons::HILL),
    ("Biome", icons::FIR),
    ("Himmel", icons::SUN_AND_CLOUD),
    ("Bild", icons::CAMERA),
    ("Spieler", icons::PERSON),
    ("Ton", icons::LOUDSPEAKER),
    ("Info", icons::INFORMATION),
    ("Ablauf", icons::SPANS),
];
const WORLD: usize = 0;
const LAND: usize = 1;
const BIOMES: usize = 2;
const SKY: usize = 3;
const IMAGE: usize = 4;
const PLAYER: usize = 5;
const SOUND: usize = 6;
const INFO: usize = 7;
pub const TIMELINE: usize = 8;

/// Settings by key, under their headings, and the page they are on.
pub const SECTIONS: &[(usize, &str, &[&str])] = &[
    (
        WORLD,
        "Welt",
        &["voxel_size", "trees", "landmarks", "plants", "biome_size"],
    ),
    (
        LAND,
        "Land",
        &[
            "land_size",
            "continent_size",
            "ocean",
            "land_height",
            "warp",
        ],
    ),
    (
        LAND,
        "Berge",
        &[
            "mountain_height",
            "mountain_share",
            "mountain_size",
            "ridges",
            "erosion",
            "peaks",
            "terraces",
        ],
    ),
    (
        LAND,
        "Hügel und Täler",
        &[
            "hill_height",
            "hill_size",
            "plains",
            "cliffs",
            "mesas",
            "valleys",
            "bumps",
        ],
    ),
    (
        LAND,
        "Wasser",
        &[
            "rivers",
            "river_width",
            "river_depth",
            "meanders",
            "lakes",
            "beaches",
            "sea_depth",
            "water_world",
        ],
    ),
    (LAND, "Boden", &["rock_slope", "snow_line", "dunes"]),
    (LAND, "Höhlen", &["caves", "cave_size", "crystals"]),
    (
        SKY,
        "Himmel",
        &[
            "time",
            "time_speed",
            "sun_angle",
            "storm",
            "wind",
            "clouds",
            "haze",
            "fog",
        ],
    ),
    (SKY, "Licht", &["sun", "sky", "glow", "sun_size"]),
    (IMAGE, "Debug-Ansicht", &["debug_view"]),
    (
        IMAGE,
        "Bild",
        &[
            "mood",
            "exposure",
            "warmth",
            "saturation",
            "bloom",
            "sharpness",
            "vignette",
            "fringes",
            "grain",
            "grain_still",
            "motion_blur",
        ],
    ),
    (
        IMAGE,
        "Grafik",
        &[
            "lighting",
            "shadows",
            "render_scale",
            "antialiasing",
            "lod",
            "view",
            "lod_off",
            "vsync",
            "max_fps",
        ],
    ),
    (
        PLAYER,
        "Spieler",
        &[
            "player_height",
            "player_pace",
            "player_jump",
            "player_gravity",
            "speed",
            "fov",
            "map_mode",
        ],
    ),
    (
        PLAYER,
        "Steuerung",
        &["mouse_speed", "mouse_inverted", "camera_lag"],
    ),
    (PLAYER, "Anzeige", &["ui_scale"]),
    (
        TIMELINE,
        "Schritte abschalten",
        &["water_off", "denoise_off", "cache_off"],
    ),
    (
        SOUND,
        "Lautstärke",
        &[
            "volume",
            "volume_world",
            "volume_water",
            "volume_body",
            "volume_menu",
            "sound_in_background",
        ],
    ),
];

/// Times of day to jump to: name, picture and hour.
const TIMES: [(&str, Picture, f32); 4] = [
    ("Morgen", icons::SUNRISE, 7.0),
    ("Mittag", icons::SUN, 12.5),
    ("Abend", icons::SUNSET, 19.3),
    ("Nacht", icons::MOON, 0.5),
];
/// Weather to jump to: name, picture, and clouds, storm and wind.
const WEATHER: [(&str, Picture, [f32; 3]); 3] = [
    ("Klar", icons::SUN, [0.1, 0.0, 2.0]),
    ("Wolkig", icons::CLOUD, [0.75, 0.0, 6.0]),
    ("Sturm", icons::THUNDER, [0.9, 1.0, 14.0]),
];
/// For the names of the setting `debug_view`, in the same order.
const VIEWS: [Picture; 8] = [
    icons::EYE,
    icons::BULB,
    icons::RINGS,
    icons::CUBE,
    icons::PALETTE,
    icons::DISTANCE,
    icons::SUN,
    icons::HOLES,
];

/// Something to do that is more than changing a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ResetSettings,
    GoToStart,
    /// By its number in the list of all biomes, also those that are switched off.
    GoToBiome(usize),
    NewWorld,
    /// By its number in the list of presets.
    ApplyPreset(usize),
    SavePreset,
    /// Lifts the camera by this many meters.
    Rise(f32),
    /// Puts the camera down on the ground.
    Land,
}

/// What the menu keeps from frame to frame, and the tools it switches.
#[derive(Default)]
pub struct Menu {
    pub page: usize,
    /// Stops loading the world around the camera, to look at what is loaded from outside.
    pub frozen: bool,
    /// Hides the statistics, the hints and the sound panel.
    pub hide_overlays: bool,
    map: Option<Map>,
    relief: Relief,
}

impl Menu {
    /// For when the world was built anew.
    pub fn forget_map(&mut self) {
        self.map = None;
        self.relief.forget();
    }
}

/// What the menu needs to know about the world.
pub struct World<'a> {
    pub terrain: &'a Terrain,
    pub camera: &'a Camera,
    /// All biomes, also those that are switched off, and which of them are on.
    pub biomes: &'a [Biome],
    pub enabled: &'a mut [bool],
    /// The voxel at a place, if it is loaded at full detail.
    pub voxel: &'a dyn Fn([i32; 3]) -> Option<Voxel>,
    /// How much of the world around the camera is loaded, from 0 to 1.
    pub coverage: f32,
    /// What is loaded of each level of detail.
    pub rings: &'a [RingState],
    /// Only counted in the view that shows holes.
    pub holes: Option<Holes>,
    /// Those that come with the game, and those saved by the player.
    pub presets: [&'a [Preset]; 2],
}

/// Shows the menu at the right edge of a window of the given size.
pub fn show(
    ui: &mut Ui,
    menu: &mut Menu,
    config: &mut Config,
    (flying, sound): (&mut bool, &mut sound::Debug),
    world: &mut World,
    (width, height): (f32, f32),
) -> Option<Action> {
    let panel_width = WIDTH.min(width - 2.0 * MARGIN);
    let area = Rect::new(
        width - panel_width - MARGIN,
        MARGIN + TURF_ROOM,
        panel_width,
        height - 2.0 * MARGIN - TURF_ROOM,
    );
    let mut action = None;
    let title = format!("Debug · {}", PAGES[menu.page].0);
    ui.panel(&title, "Rechtsklick: Standardwert", area, |ui| {
        let page = menu.page;
        ui.picture_tabs(&PAGES, &mut menu.page);
        if menu.page != page {
            ui.forget_focus();
        }
        ui.space(6.0);
        action = match menu.page {
            WORLD => world_page(ui, menu, config, world),
            LAND => land_page(ui, menu, config, world),
            BIOMES => biomes_page(ui, world),
            SKY => {
                sky_tools(ui, config);
                None
            }
            PLAYER => player_tools(ui, menu, flying),
            INFO => {
                info_page(ui, menu, config, world);
                None
            }
            TIMELINE => {
                timeline::show(ui, config);
                None
            }
            _ => None,
        };
        // The timeline puts its own in the middle, next to what they change.
        if menu.page != TIMELINE {
            show_sections(ui, config, menu.page);
        }
        if menu.page == SOUND {
            ui.heading("Ton testen");
            sound::show_controls(ui, sound);
        }
    });
    if menu.page == LAND {
        menu.relief.show(ui, world.terrain, world.camera, area);
    }
    action
}

/// The settings of a page, under their headings.
pub fn show_sections(ui: &mut Ui, config: &mut Config, page: usize) {
    let defaults = Config::default();
    for (_, title, keys) in SECTIONS.iter().filter(|(on, ..)| *on == page) {
        ui.heading(title);
        for setting in keys.iter().filter_map(|key| find(key)) {
            control(ui, setting, config, setting.get(&defaults));
        }
    }
}

fn world_page(ui: &mut Ui, menu: &mut Menu, config: &Config, world: &World) -> Option<Action> {
    let actions = [Action::GoToStart, Action::NewWorld, Action::ResetSettings];
    let clicked = ui.buttons(&[
        ("Zum Start", icons::HOUSE),
        ("Neue Welt", icons::GLOBE),
        ("Alles auf Standard", icons::RESET),
    ]);
    let mut action = clicked.map(|i| actions[i]);
    ui.switch("Welt einfrieren", &mut menu.frozen, false);
    ui.line("Seed", &format!("{:.0}", config.seed));
    if let Some(chosen) = preset_buttons(ui, world, |group| group != LAND_GROUP) {
        action = Some(chosen);
    }
    if ui
        .buttons(&[("Aktuelle Einstellungen als Preset speichern", icons::DISK)])
        .is_some()
    {
        action = Some(Action::SavePreset);
    }
    action
}

/// The shape of the land. A map of it is shown next to the menu.
fn land_page(ui: &mut Ui, menu: &mut Menu, config: &mut Config, world: &World) -> Option<Action> {
    let mut action = None;
    match ui.buttons(&[
        ("Neue Welt", icons::GLOBE),
        ("Land auf Standard", icons::RESET),
    ]) {
        Some(0) => action = Some(Action::NewWorld),
        Some(_) => {
            let defaults = Config::default();
            let land = SECTIONS.iter().filter(|(page, ..)| *page == LAND);
            for key in land.flat_map(|(_, _, keys)| *keys) {
                if let Some(setting) = find(key) {
                    setting.set(config, setting.get(&defaults));
                }
            }
        }
        None => {}
    }
    let zooms = relief::ZOOMS.map(|(name, _)| name);
    ui.choice("Karte", &zooms, &mut menu.relief.zoom, relief::DEFAULT_ZOOM);
    if let Some(chosen) = preset_buttons(ui, world, |group| group == LAND_GROUP) {
        action = Some(chosen);
    }
    action
}

/// Buttons for the presets of the groups that `shown` picks, under a heading per group.
fn preset_buttons(ui: &mut Ui, world: &World, shown: impl Fn(&str) -> bool) -> Option<Action> {
    let mut action = None;
    let mut first = 0;
    let same_group = |a: &Preset, b: &Preset| a.group == b.group;
    for group in world
        .presets
        .iter()
        .flat_map(|list| list.chunk_by(same_group))
    {
        if !shown(&group[0].group) {
            first += group.len();
            continue;
        }
        ui.heading(&format!("Presets: {}", group[0].group));
        for row in group.chunks(PRESETS_PER_ROW) {
            let names: Vec<_> = row.iter().map(|p| (p.name.as_str(), p.icon)).collect();
            if let Some(i) = ui.button_row(&names, PRESETS_PER_ROW) {
                action = Some(Action::ApplyPreset(first + i));
            }
            first += row.len();
        }
    }
    action
}

/// Switches biomes on and off. At least one stays on.
fn biomes_page(ui: &mut Ui, world: &mut World) -> Option<Action> {
    let mut action = None;
    let [x, _, z] = world.camera.voxel();
    let here = &world.terrain.biome_at(x, z).name;
    ui.heading("Biome an und aus");
    let before = world.enabled.to_vec();
    match ui.buttons(&["Alle an", "Nur das hier", "Alle umkehren"]) {
        Some(0) => world.enabled.fill(true),
        Some(1) => {
            for (on, biome) in world.enabled.iter_mut().zip(world.biomes) {
                *on = biome.name == *here;
            }
        }
        Some(_) => world.enabled.iter_mut().for_each(|on| *on = !*on),
        None => {}
    }
    for (on, biome) in world.enabled.iter_mut().zip(world.biomes) {
        ui.switch(biome_label(biome), on, true);
    }
    if !world.enabled.contains(&true) {
        world.enabled.copy_from_slice(&before);
    }
    ui.line(
        "Eingeschaltet",
        &format!(
            "{} von {}",
            world.enabled.iter().filter(|on| **on).count(),
            world.biomes.len()
        ),
    );

    ui.heading("Zum Biom reisen");
    let reachable: Vec<usize> = (0..world.biomes.len())
        .filter(|&i| world.enabled[i])
        .collect();
    for row in reachable.chunks(BIOMES_PER_ROW) {
        let names: Vec<_> = row.iter().map(|&i| biome_label(&world.biomes[i])).collect();
        if let Some(i) = ui.button_row(&names, BIOMES_PER_ROW) {
            action = Some(Action::GoToBiome(row[i]));
        }
    }
    action
}

fn biome_label(biome: &Biome) -> (&str, Option<Picture>) {
    let icon = biome.icon.as_deref().and_then(icons::by_name);
    (&biome.name, icon)
}

fn sky_tools(ui: &mut Ui, config: &mut Config) {
    ui.heading("Schnell");
    if let Some(i) = ui.buttons(&TIMES.map(|(name, picture, _)| (name, picture))) {
        config.time = TIMES[i].2;
    }
    if let Some(i) = ui.button_row(
        &WEATHER.map(|(name, picture, _)| (name, picture)),
        TIMES.len(),
    ) {
        [config.clouds, config.storm, config.wind] = WEATHER[i].2;
    }
    let mut stopped = config.time_speed == 0.0;
    ui.switch("Zeit anhalten", &mut stopped, true);
    if stopped {
        config.time_speed = 0.0;
    } else if config.time_speed == 0.0 {
        config.time_speed = 0.1;
    }
}

fn player_tools(ui: &mut Ui, menu: &mut Menu, flying: &mut bool) -> Option<Action> {
    ui.heading("Bewegen");
    ui.switch("Fliegen (G)", flying, false);
    let rise = format!("{RISE_METERS:.0} m höher");
    let clicked = ui.buttons(&[(rise.as_str(), icons::UP), ("Auf den Boden", icons::DOWN)]);
    ui.switch("Anzeigen ausblenden", &mut menu.hide_overlays, false);
    match clicked {
        Some(0) => Some(Action::Rise(RISE_METERS)),
        Some(_) => Some(Action::Land),
        None => None,
    }
}

/// Facts about the place of the camera, and a map of the biomes around it.
fn info_page(ui: &mut Ui, menu: &mut Menu, config: &Config, world: &World) {
    let terrain = world.terrain;
    let camera = world.camera;
    let meters = terrain.settings().scale.meters();
    let [x, y, z] = camera.voxel();
    let site = terrain.site(x, z, 0.0);
    let climate = terrain.climate_at(x, z);
    let [mx, my, mz] = camera.position.map(|p| p * f64::from(meters));

    ui.heading("Ort");
    ui.line("Position", &format!("x {mx:.0}  y {my:.0}  z {mz:.0} m"));
    ui.line("Blick", &describe_direction(camera));
    ui.line("Biom", &terrain.biome_at(x, z).name);
    ui.line(
        "Klima",
        &format!(
            "Wärme {:+.2}  Nässe {:+.2}  Magie {:.2}",
            climate.temperature, climate.moisture, climate.magic
        ),
    );
    let ground = site.height as f32 * meters;
    let above = (y - site.height) as f32 * meters;
    ui.line(
        "Boden",
        &format!("{ground:.1} m, {above:.1} m darunter").replace('.', ","),
    );
    let water = match site.water {
        Some(WaterKind::Sea) => "Meer",
        Some(WaterKind::River) => "Fluss",
        Some(WaterKind::Lake) => "See",
        None => "keins",
    };
    ui.line("Wasser", water);
    ui.line("Bäume", &format!("{:.0} %", site.trees * 100.0));
    ui.line("Im Blick", &look(world, meters));

    ui.heading("Welt");
    ui.line("Seed", &format!("{:.0}", config.seed));
    ui.line(
        "Voxelgröße",
        &format!("{:.1} cm", meters * 100.0).replace('.', ","),
    );
    ui.line("Geladen", &format!("{:.0} %", world.coverage * 100.0));
    let state = if menu.frozen { "eingefroren" } else { "folgt" };
    ui.line("Laden", state);
    let share = |count: u32, looked: u32| {
        let percent = count as f32 / looked.max(1) as f32 * 100.0;
        format!("{percent:.3} %").replace('.', ",")
    };
    if let Some(holes) = world.holes {
        ui.line("Fehlendes Land", &share(holes.missing, holes.looked));
        ui.line("Risse", &share(holes.cracks, holes.looked));
        ui.line("Gröber als gewollt", &share(holes.coarser, holes.looked));
    }

    ui.heading("Ringe");
    for ring in world.rings {
        let voxel = meters * (1 << ring.level) as f32;
        let name = match voxel {
            ..1.0 => format!("{:.1} cm", voxel * 100.0),
            _ => format!("{voxel:.1} m"),
        };
        let arriving = if ring.is_arriving { ", lädt" } else { "" };
        ui.line(
            &name.replace('.', ","),
            &format!(
                "{:.0} % da, {:.0} Zellen daneben, {:.0} % Platz belegt{arriving}",
                ring.filled * 100.0,
                ring.off_center,
                ring.used_room * 100.0,
            ),
        );
    }

    let across = format!("{:.1} km", MAP_METERS * MAP_CELLS as f32 / 1000.0);
    ui.heading(&format!("Biomkarte, {}", across.replace('.', ",")));
    draw_map(ui, menu, world);
}

/// Names the direction the camera looks in. North is towards -z.
fn describe_direction(camera: &Camera) -> String {
    const NAMES: [&str; 8] = ["N", "NO", "O", "SO", "S", "SW", "W", "NW"];
    let degrees = camera.yaw.to_degrees().rem_euclid(360.0);
    let name = NAMES[((degrees / 45.0).round() as usize) % 8];
    let pitch = camera.pitch.to_degrees();
    format!("{degrees:.0}° {name}, {pitch:+.0}° hoch")
}

/// What is in the middle of the screen, and how far away.
fn look(world: &World, meters: f32) -> String {
    const STEP: f64 = 0.5;
    let forward = world.camera.forward();
    let direction = [forward.x, forward.y, forward.z].map(f64::from);
    let steps = (f64::from(LOOK_METERS / meters) / STEP) as usize;
    for i in 1..=steps {
        let t = i as f64 * STEP;
        let at = [0, 1, 2].map(|k| (world.camera.position[k] + direction[k] * t).floor() as i32);
        match (world.voxel)(at) {
            None | Some(0) => {}
            Some(voxel) => {
                let distance = format!("{:.1} m", t as f32 * meters).replace('.', ",");
                return format!("{}, {distance}", material_name(voxel));
            }
        }
    }
    format!("nichts in {LOOK_METERS:.0} m")
}

fn material_name(voxel: Voxel) -> String {
    if is_plant(voxel) {
        return "Pflanze".into();
    }
    let name = materials::NAMES.get(usize::from(main_material(voxel)));
    name.map_or_else(|| format!("Material {voxel}"), |name| name.to_lowercase())
}

/// The biomes around the camera, seen from above.
struct Map {
    /// Cell of the middle, and how many voxels wide each cell is.
    middle: [i32; 2],
    cell: i32,
    /// Row by row, from north to south. The number of the biome among all, or `None` for water.
    cells: Vec<Option<usize>>,
}

impl Map {
    fn new(world: &World, middle: [i32; 2], cell: i32) -> Self {
        let terrain = world.terrain;
        // The terrain only knows the biomes that are on.
        let among_all: Vec<usize> = terrain
            .biomes()
            .iter()
            .map(|b| world.biomes.iter().position(|all| all.name == b.name))
            .map(|i| i.unwrap_or(0))
            .collect();
        let half = MAP_CELLS / 2;
        let mut cells = Vec::with_capacity((MAP_CELLS * MAP_CELLS) as usize);
        for row in 0..MAP_CELLS {
            for column in 0..MAP_CELLS {
                let x = (middle[0] + column - half) * cell + cell / 2;
                let z = (middle[1] + row - half) * cell + cell / 2;
                let site = terrain.site(x, z, f64::from(cell));
                cells.push(site.water.is_none().then(|| among_all[site.biome]));
            }
        }
        Self {
            middle,
            cell,
            cells,
        }
    }
}

fn draw_map(ui: &mut Ui, menu: &mut Menu, world: &World) {
    let meters = world.terrain.settings().scale.meters();
    let cell = ((MAP_METERS / meters) as i32).max(1);
    let [x, _, z] = world.camera.voxel();
    let middle = [x.div_euclid(cell), z.div_euclid(cell)];
    let map = match &menu.map {
        Some(map) if map.middle == middle && map.cell == cell => map,
        _ => menu.map.insert(Map::new(world, middle, cell)),
    };

    let side = ui.reserve(0.0).width.min(320.0);
    let area = ui.reserve(side + 8.0);
    let left = area.x + (area.width - side) * 0.5;
    let size = side / MAP_CELLS as f32;
    let accent = ui.theme.accent;
    let painter = &mut ui.painter;
    for (i, biome) in map.cells.iter().enumerate() {
        let (row, column) = (i as i32 / MAP_CELLS, i as i32 % MAP_CELLS);
        let rect = Rect::new(
            left + column as f32 * size,
            area.y + row as f32 * size,
            size + 0.5,
            size + 0.5,
        );
        let color = biome.map_or(MAP_WATER, biome_color);
        painter.rect(rect, solid(color, 0.0));
    }
    // The camera, and where it looks.
    let start = (middle[0] - MAP_CELLS / 2) * cell;
    let top = (middle[1] - MAP_CELLS / 2) * cell;
    let at = [
        left + (world.camera.position[0] - f64::from(start)) as f32 / cell as f32 * size,
        area.y + (world.camera.position[2] - f64::from(top)) as f32 / cell as f32 * size,
    ];
    let forward = world.camera.forward();
    let flat = [forward.x, forward.z];
    let length = flat[0].hypot(flat[1]).max(1e-3);
    for step in 1..=4 {
        let reach = step as f32 * 4.0;
        let dot = [
            at[0] + flat[0] / length * reach,
            at[1] + flat[1] / length * reach,
        ];
        painter.rect(
            Rect::new(dot[0] - 1.5, dot[1] - 1.5, 3.0, 3.0),
            solid(theme::TEXT, 1.5),
        );
    }
    painter.rect(
        Rect::new(at[0] - 4.0, at[1] - 4.0, 8.0, 8.0),
        solid(accent, 4.0),
    );

    // Which color is which biome, in two columns.
    let half = (area.width - 8.0) * 0.5;
    for (row, biomes) in world.biomes.chunks(2).enumerate() {
        let line = ui.reserve(22.0);
        for (column, biome) in biomes.iter().enumerate() {
            let index = row * 2 + column;
            let x = line.x + column as f32 * (half + 8.0);
            let middle = line.y + line.height * 0.5;
            let swatch = Rect::new(x, middle - 6.0, 12.0, 12.0);
            ui.painter.rect(swatch, solid(biome_color(index), 3.0));
            let (text, color) = if world.enabled[index] {
                (biome.name.clone(), theme::TEXT)
            } else {
                (format!("{} (aus)", biome.name), theme::TEXT_DIM)
            };
            ui.painter
                .text(&text, [x + 20.0, middle], Style::Small, Align::Left, color);
        }
    }
    let line = ui.reserve(22.0);
    let middle = line.y + line.height * 0.5;
    let swatch = Rect::new(line.x, middle - 6.0, 12.0, 12.0);
    ui.painter.rect(swatch, solid(MAP_WATER, 3.0));
    ui.painter.text(
        "Wasser",
        [line.x + 20.0, middle],
        Style::Small,
        Align::Left,
        theme::TEXT,
    );
}

fn solid(color: Color, radius: f32) -> Fill {
    Fill {
        color,
        radius,
        ..Fill::default()
    }
}

/// A color for each biome that is easy to tell from its neighbors in the list.
fn biome_color(index: usize) -> Color {
    let hue = index as f32 * 0.618_034;
    let channel = |shift: f32| 0.55 + 0.3 * (std::f32::consts::TAU * (hue + shift)).cos();
    [channel(0.0), channel(1.0 / 3.0), channel(2.0 / 3.0), 1.0]
}

pub fn find(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.key == key)
}

/// Picks the kind of control that suits a setting.
pub fn control(ui: &mut Ui, setting: &Setting, config: &mut Config, default: f32) {
    let mut value = setting.get(config);
    if setting.names == SWITCH {
        let mut on = value > 0.0;
        ui.switch(setting.label, &mut on, default > 0.0);
        value = f32::from(on);
    } else if !setting.names.is_empty() && setting.min == 0.0 {
        let mut chosen = value as usize;
        let default = default as usize;
        if setting.key == "debug_view" {
            let views: Vec<_> = setting.names.iter().copied().zip(VIEWS).collect();
            ui.picture_choice(setting.label, &views, &mut chosen, default);
        } else {
            ui.choice(setting.label, setting.names, &mut chosen, default);
        }
        value = chosen as f32;
    } else {
        let slider = Slider {
            label: setting.label,
            text: &setting.display(config),
            range: (setting.min, setting.max),
            step: setting.step,
            default,
        };
        ui.slider(&slider, &mut value);
    }
    // Leave values alone that are between steps, like a running clock.
    if value != setting.get(config) {
        setting.set(config, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets;

    #[test]
    fn every_setting_with_a_label_is_shown_once() {
        let shown: Vec<_> = SECTIONS.iter().flat_map(|(_, _, keys)| *keys).collect();
        assert!(shown.iter().all(|key| find(key).is_some()), "unknown key");
        for setting in SETTINGS {
            let count = shown.iter().filter(|key| **key == &setting.key).count();
            let expected = usize::from(!setting.label.is_empty());
            assert_eq!(count, expected, "{}", setting.key);
        }
    }

    #[test]
    fn sections_are_on_pages_that_exist() {
        assert!(SECTIONS.iter().all(|(page, ..)| *page < PAGES.len()));
    }

    #[test]
    fn everything_that_should_have_an_icon_has_one() {
        assert_eq!(find("debug_view").unwrap().names.len(), VIEWS.len());
        for biome in &brick_gen::included().0 {
            assert!(biome_label(biome).1.is_some(), "{}", biome.name);
        }
        let presets = presets::parse(presets::INCLUDED).unwrap();
        for preset in presets.iter().filter(|preset| preset.group == "Wetter") {
            assert!(preset.icon.is_some(), "{}", preset.name);
        }
    }

    #[test]
    fn directions_are_named() {
        let mut camera = Camera {
            position: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            fov: 1.0,
        };
        assert!(describe_direction(&camera).contains(" N,"));
        camera.yaw = std::f32::consts::FRAC_PI_2;
        assert!(describe_direction(&camera).contains(" O,"));
    }
}
