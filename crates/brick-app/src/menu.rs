//! The debug menu: every setting, and tools to look into the world, on pages.

use crate::look::COMPASS;
use crate::presets::{LAND_GROUP, Preset};
use crate::relief::{self, Relief};
use crate::sound;
use crate::timeline;
use brick_core::{Config, config::SETTINGS, config::SWITCH, config::Setting};
use brick_gen::{Biome, Terrain, WaterKind};
use brick_render::{Camera, Holes, RingState};
use brick_ui::theme::PX;
use brick_ui::{
    Align, Button, Card, Choice, Color, Dropdown, Fact, Fill, Group, Heading, Rect, Scroll, Size,
    Slider, Text, Toggle, Ui, View, theme,
};
use brick_world::{Voxel, is_plant, main_material, materials};

const WIDTH: f32 = 316.0 * PX;
const BIOMES_PER_ROW: usize = 3;
const PRESETS_PER_ROW: usize = 3;
/// Cells along each side of the biome map, and how many meters each one is wide.
const MAP_CELLS: i32 = 32;
const MAP_METERS: f32 = 80.0;
const MAP_WATER: Color = [0.10, 0.24, 0.42, 1.0];
/// How far the info page looks for what is in the middle of the screen, in meters.
const LOOK_METERS: f32 = 60.0;
/// How far "higher" lifts the camera, in meters.
const RISE_METERS: f32 = 50.0;

pub const PAGES: [&str; 9] = [
    "Welt", "Land", "Biome", "Himmel", "Bild", "Spieler", "Ton", "Info", "Ablauf",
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
        &[
            "voxel_size",
            "trees",
            "landmarks",
            "plants",
            "biome_size",
            "stage",
        ],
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
            "steepness",
            "peaks",
            "rock_slope",
            "snow_line",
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
            "dunes",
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
    (
        LAND,
        "Seltsames Land",
        &[
            "weirdness",
            "rock_towers",
            "gorges",
            "round_hills",
            "rock_columns",
        ],
    ),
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
            "snow",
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
            "particles",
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
    (PLAYER, "Anzeige", &["ui_scale", "ui_dark"]),
    (
        TIMELINE,
        "Schritte abschalten",
        &["water_off", "denoise_off", "cache_off"],
    ),
    (SOUND, "Lautstärke", VOLUMES),
];

/// What the page about the land shows at first. The others are for those who want to know.
const MAIN_LAND: &[&str] = &[
    "land_size",
    "ocean",
    "mountain_height",
    "mountain_share",
    "steepness",
    "snow_line",
    "hill_height",
    "plains",
    "cliffs",
    "rivers",
    "lakes",
    "water_world",
    "weirdness",
    "caves",
];

/// The settings about sound, also for the player's own settings.
pub const VOLUMES: &[&str] = &[
    "volume",
    "volume_world",
    "volume_water",
    "volume_body",
    "volume_menu",
    "sound_in_background",
];

/// Times of day to jump to, in hours.
const TIMES: [(&str, f32); 4] = [
    ("Morgen", 7.0),
    ("Mittag", 12.5),
    ("Abend", 19.3),
    ("Nacht", 0.5),
];
/// Weather to jump to: clouds, storm and wind.
const WEATHER: [(&str, [f32; 3]); 3] = [
    ("Klar", [0.1, 0.0, 2.0]),
    ("Wolkig", [0.75, 0.0, 6.0]),
    ("Sturm", [0.9, 1.0, 14.0]),
];

/// Something to do that is more than changing a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ResetSettings,
    /// Back to the land that belongs to the world.
    RestoreLand,
    GoToStart,
    /// By its number in the list of all biomes, also those that are switched off.
    GoToBiome(usize),
    NewWorld,
    OpenEditor,
    ShowComponents,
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
    /// Shows every setting of the land, and not only the main ones.
    all_land: bool,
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
    /// Whether this is not the land that belongs to the world, but one to try out.
    pub is_draft: bool,
    /// Those that come with the game, and those saved by the player.
    pub presets: [&'a [Preset]; 2],
}

/// Shows the menu at the right edge of the window.
pub fn show(
    ui: &mut Ui,
    menu: &mut Menu,
    config: &mut Config,
    (flying, sound): (&mut bool, &mut sound::Debug),
    world: &mut World,
) -> Option<Action> {
    let [width, height] = ui.size();
    let panel_width = WIDTH.min(width - 2.0 * theme::MARGIN);
    let area = Rect::new(
        width - panel_width - theme::MARGIN,
        theme::MARGIN,
        panel_width,
        height - 2.0 * theme::MARGIN,
    );
    let page = menu.page;
    let name = PAGES[page];
    let card = Card::new(name).hint("Rechtsklick: Standardwert");
    let mut chosen = page;
    let action = card.tabs(&PAGES, &mut chosen).at(area).show(ui, |ui| {
        Scroll::new().name(name).show(ui, |ui| {
            let restore = world.is_draft && page <= BIOMES && show_draft(ui);
            let action = match page {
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
            if page != TIMELINE {
                let is_shown =
                    |key: &str| page != LAND || menu.all_land || MAIN_LAND.contains(&key);
                show_sections(ui, config, page, is_shown);
            }
            if page == SOUND {
                sound::show_controls(ui, sound);
            }
            restore.then_some(Action::RestoreLand).or(action)
        })
    });
    if page == LAND {
        menu.relief.show(ui, world.terrain, world.camera, area);
    }
    menu.page = chosen;
    action
}

/// Says that land from other settings is only to look at. Returns whether to go back.
fn show_draft(ui: &mut Ui) -> bool {
    Text::new("Anderes Land, nur zum Ansehen. Deine Welt bleibt, wie sie ist.")
        .wrap()
        .show(ui);
    Text::new("Neue Welt übernimmt diese Regler.")
        .dim()
        .wrap()
        .show(ui);
    Button::new("Zurück zu meiner Welt").show(ui)
}

/// Those settings of a page that `is_shown` picks, under their headings.
pub fn show_sections(
    ui: &mut Ui,
    config: &mut Config,
    page: usize,
    is_shown: impl Fn(&str) -> bool,
) {
    let defaults = Config::default();
    for (_, title, keys) in SECTIONS.iter().filter(|(on, ..)| *on == page) {
        let keys: Vec<_> = keys.iter().filter(|key| is_shown(key)).collect();
        if keys.is_empty() {
            continue;
        }
        Group::new(title).show(ui, |ui| {
            for setting in keys.into_iter().filter_map(|key| find(key)) {
                control(ui, setting, config, setting.get(&defaults));
            }
        });
    }
}

/// Small buttons, so many of them next to each other. Returns the number of the one that was
/// pressed.
pub fn small_buttons<'a>(
    ui: &mut Ui,
    across: usize,
    labels: impl IntoIterator<Item = &'a str>,
) -> Option<usize> {
    let mut pressed = None;
    View::grid(across).gap(3.0 * PX).show(ui, |ui| {
        for (i, label) in labels.into_iter().enumerate() {
            if Button::new(label).small().show(ui) {
                pressed = Some(i);
            }
        }
    });
    pressed
}

fn world_page(ui: &mut Ui, menu: &mut Menu, config: &Config, world: &World) -> Option<Action> {
    let mut action = None;
    View::grid(2).show(ui, |ui| {
        for (label, wanted) in [
            ("Zum Start", Action::GoToStart),
            ("Neue Welt", Action::NewWorld),
            ("Partikel-Editor", Action::OpenEditor),
            ("UI-Bausteine", Action::ShowComponents),
            ("Als Preset sichern", Action::SavePreset),
            ("Alles auf Standard", Action::ResetSettings),
        ] {
            if Button::new(label).show(ui) {
                action = Some(wanted);
            }
        }
    });
    if let Some(chosen) = preset_buttons(ui, world, |group| group != LAND_GROUP) {
        action = Some(chosen);
    }
    Group::new("Laden").show(ui, |ui| {
        Toggle::new("Welt einfrieren", &mut menu.frozen).show(ui);
        Fact::new("Seed", format!("{:.0}", config.seed)).show(ui);
    });
    action
}

/// The shape of the land. A map of it is shown next to the menu.
fn land_page(ui: &mut Ui, menu: &mut Menu, config: &mut Config, world: &World) -> Option<Action> {
    let mut action = None;
    View::grid(2).show(ui, |ui| {
        if Button::new("Neue Welt").show(ui) {
            action = Some(Action::NewWorld);
        }
        if Button::new("Land auf Standard").show(ui) {
            let defaults = Config::default();
            let land = SECTIONS.iter().filter(|(page, ..)| *page == LAND);
            for key in land.flat_map(|(_, _, keys)| *keys) {
                if let Some(setting) = find(key) {
                    setting.set(config, setting.get(&defaults));
                }
            }
        }
    });
    if let Some(chosen) = preset_buttons(ui, world, |group| group == LAND_GROUP) {
        action = Some(chosen);
    }
    Group::new("Karte").show(ui, |ui| {
        let zooms = relief::ZOOMS.map(|(name, _)| name);
        Choice::new("Ausschnitt", &zooms, &mut menu.relief.zoom)
            .usual(relief::DEFAULT_ZOOM)
            .show(ui);
    });
    Group::new("Regler").show(ui, |ui| {
        Toggle::new("Alle zeigen", &mut menu.all_land)
            .usual(false)
            .show(ui);
    });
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
        if shown(&group[0].group) {
            Heading::new(&group[0].group).show(ui);
            let names = group.iter().map(|preset| preset.name.as_str());
            if let Some(i) = small_buttons(ui, PRESETS_PER_ROW, names) {
                action = Some(Action::ApplyPreset(first + i));
            }
        }
        first += group.len();
    }
    action
}

/// Switches biomes on and off. At least one stays on.
fn biomes_page(ui: &mut Ui, world: &mut World) -> Option<Action> {
    let mut action = None;
    let [x, _, z] = world.camera.voxel();
    let here = &world.terrain.biome_at(x, z).name;
    Heading::new("Zum Biom reisen").show(ui);
    let reachable: Vec<usize> = (0..world.biomes.len())
        .filter(|&i| world.enabled[i])
        .collect();
    let names = reachable.iter().map(|&i| world.biomes[i].name.as_str());
    if let Some(i) = small_buttons(ui, BIOMES_PER_ROW, names) {
        action = Some(Action::GoToBiome(reachable[i]));
    }

    Heading::new("An und aus").show(ui);
    let before = world.enabled.to_vec();
    let all = ["Alle an", "Nur das hier", "Alle umkehren"];
    match small_buttons(ui, all.len(), all) {
        Some(0) => world.enabled.fill(true),
        Some(1) => {
            for (on, biome) in world.enabled.iter_mut().zip(world.biomes) {
                *on = biome.name == *here;
            }
        }
        Some(_) => world.enabled.iter_mut().for_each(|on| *on = !*on),
        None => {}
    }
    Group::new("").show(ui, |ui| {
        for (on, biome) in world.enabled.iter_mut().zip(world.biomes) {
            Toggle::new(&biome.name, on).usual(true).show(ui);
        }
    });
    if !world.enabled.contains(&true) {
        world.enabled.copy_from_slice(&before);
    }
    let on = world.enabled.iter().filter(|on| **on).count();
    Fact::new("Eingeschaltet", format!("{on} von {}", world.biomes.len())).show(ui);
    action
}

fn sky_tools(ui: &mut Ui, config: &mut Config) {
    Heading::new("Tageszeit").show(ui);
    let times = TIMES.map(|(name, _)| name);
    if let Some(i) = small_buttons(ui, times.len(), times) {
        config.time = TIMES[i].1;
    }
    Heading::new("Wetter").show(ui);
    let weather = WEATHER.map(|(name, _)| name);
    if let Some(i) = small_buttons(ui, weather.len(), weather) {
        [config.clouds, config.storm, config.wind] = WEATHER[i].1;
    }
    let mut stopped = config.time_speed == 0.0;
    Group::new("").show(ui, |ui| {
        Toggle::new("Zeit anhalten", &mut stopped)
            .usual(true)
            .show(ui);
    });
    if stopped {
        config.time_speed = 0.0;
    } else if config.time_speed == 0.0 {
        config.time_speed = 0.1;
    }
}

fn player_tools(ui: &mut Ui, menu: &mut Menu, flying: &mut bool) -> Option<Action> {
    let mut action = None;
    View::grid(2).show(ui, |ui| {
        let rise = format!("{RISE_METERS:.0} m höher");
        if Button::new(rise).show(ui) {
            action = Some(Action::Rise(RISE_METERS));
        }
        if Button::new("Auf den Boden").show(ui) {
            action = Some(Action::Land);
        }
    });
    Group::new("Bewegen").show(ui, |ui| {
        Toggle::new("Fliegen (G)", flying).show(ui);
        Toggle::new("Anzeigen ausblenden", &mut menu.hide_overlays).show(ui);
    });
    action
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

    let ground = site.height as f32 * meters;
    let above = (y - site.height) as f32 * meters;
    let water = match site.water {
        Some(WaterKind::Sea) => "Meer",
        Some(WaterKind::River) => "Fluss",
        Some(WaterKind::Lake) => "See",
        None => "keins",
    };
    let signed = |value: f32| format!("{value:+.2}").replace('.', ",");
    show_facts(
        ui,
        "Ort",
        [
            ("Biom", terrain.biomes()[site.biome].name.clone()),
            ("Position", format!("x {mx:.0}  y {my:.0}  z {mz:.0} m")),
            ("Blick", describe_direction(camera)),
            ("Im Blick", look(world, meters)),
            (
                "Boden",
                format!("{ground:.1} m, {above:.1} m darunter").replace('.', ","),
            ),
            ("Wasser", water.into()),
            ("Bäume", format!("{:.0} %", site.trees * 100.0)),
        ],
    );
    show_facts(
        ui,
        "Klima",
        [
            ("Wärme", signed(climate.temperature)),
            ("Nässe", signed(climate.moisture)),
            ("Magie", signed(climate.magic)),
            ("Weirdness", signed(climate.weirdness)),
        ],
    );

    let state = if menu.frozen { "eingefroren" } else { "folgt" };
    let share = |count: u32, looked: u32| {
        let percent = count as f32 / looked.max(1) as f32 * 100.0;
        format!("{percent:.3} %").replace('.', ",")
    };
    let mut facts = vec![
        ("Seed", format!("{:.0}", config.seed)),
        (
            "Voxelgröße",
            format!("{:.1} cm", meters * 100.0).replace('.', ","),
        ),
        ("Geladen", format!("{:.0} %", world.coverage * 100.0)),
        ("Laden", state.into()),
    ];
    if let Some(holes) = world.holes {
        facts.push(("Fehlendes Land", share(holes.missing, holes.looked)));
        facts.push(("Risse", share(holes.cracks, holes.looked)));
        facts.push(("Gröber als gewollt", share(holes.coarser, holes.looked)));
    }
    show_facts(ui, "Welt", facts);

    Group::new("Ringe").show(ui, |ui| {
        for ring in world.rings {
            let voxel = meters * (1 << ring.level) as f32;
            let name = match voxel {
                ..1.0 => format!("{:.1} cm", voxel * 100.0),
                _ => format!("{voxel:.1} m"),
            };
            let arriving = if ring.is_arriving { ", lädt" } else { "" };
            let state = format!(
                "{:.0} % da, {:.0} daneben, {:.0} % belegt{arriving}",
                ring.filled * 100.0,
                ring.off_center,
                ring.used_room * 100.0,
            );
            Fact::new(&name.replace('.', ","), state).show(ui);
        }
    });

    let across = format!("{:.1} km", MAP_METERS * MAP_CELLS as f32 / 1000.0);
    Heading::new(&format!("Biomkarte, {}", across.replace('.', ","))).show(ui);
    draw_map(ui, menu, world);
}

fn show_facts(ui: &mut Ui, title: &str, facts: impl IntoIterator<Item = (&'static str, String)>) {
    Group::new(title).show(ui, |ui| {
        for (name, value) in facts {
            Fact::new(name, value).show(ui);
        }
    });
}

/// Names the direction the camera looks in. North is towards -z.
fn describe_direction(camera: &Camera) -> String {
    let degrees = camera.yaw.to_degrees().rem_euclid(360.0);
    let name = COMPASS[((degrees / 45.0).round() as usize) % 8];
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
            .map(|i| i.expect("the terrain has no other biomes"))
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

    let side = ui.width().min(320.0);
    let line = ui.reserve(side + 2.0 * PX);
    let area = Rect::around(line.middle(), [side + 2.0 * PX; 2]);
    ui.painter.rect(area, Fill::plain(theme::INK));
    let area = area.inset(PX);
    let size = side / MAP_CELLS as f32;
    let painter = &mut ui.painter;
    for (i, biome) in map.cells.iter().enumerate() {
        let (row, column) = (i as i32 / MAP_CELLS, i as i32 % MAP_CELLS);
        let rect = Rect::new(
            area.x + column as f32 * size,
            area.y + row as f32 * size,
            size,
            size,
        );
        let color = biome.map_or(MAP_WATER, biome_color);
        painter.rect(rect, Fill::plain(color));
    }
    let start = middle.map(|c| (c - MAP_CELLS / 2) * cell);
    let points = size / cell as f32;
    relief::mark_camera(painter, world.camera, ([area.x, area.y], start), points);

    // Which color is which biome.
    let biomes = world.biomes.iter().enumerate().map(|(i, biome)| {
        let is_on = world.enabled[i];
        let name = if is_on {
            biome.name.clone()
        } else {
            format!("{} (aus)", biome.name)
        };
        (biome_color(i), name, is_on)
    });
    let water = [(MAP_WATER, "Wasser".to_string(), true)];
    View::grid(3).gap(2.0 * PX).show(ui, |ui| {
        for (color, name, is_on) in water.into_iter().chain(biomes) {
            let line = ui.reserve(11.0 * PX);
            let y = line.middle()[1];
            let dot = Rect::around([line.x + 3.0 * PX, y], [6.0 * PX; 2]);
            ui.painter.rect(dot, Fill::plain(color));
            let surface = ui.surface();
            let shade = if is_on { surface.text } else { surface.dim };
            let at = [line.x + 12.0 * PX, y];
            let room = line.width - 12.0 * PX;
            let name = ui.painter.shorten(&name, Size::Small, room);
            ui.painter.text(&name, at, Size::Small, Align::Left, shade);
        }
    });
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
pub fn control<T>(ui: &mut Ui, setting: &Setting<T>, all: &mut T, default: f32) {
    bent_control(ui, setting, all, default, 1.0);
}

/// The same, with more room for small numbers. See [`Slider::bend`].
pub fn bent_control<T>(ui: &mut Ui, setting: &Setting<T>, all: &mut T, default: f32, bend: f32) {
    if setting.key == "ui_scale" {
        return size_control(ui, setting, all, default);
    }
    let mut value = setting.get(all);
    if setting.names == SWITCH {
        let mut on = value > 0.0;
        Toggle::new(setting.label, &mut on)
            .usual(default > 0.0)
            .show(ui);
        value = f32::from(on);
    } else if !setting.names.is_empty() && setting.min == 0.0 {
        let mut chosen = value as usize;
        let default = default as usize;
        if setting.key == "debug_view" {
            Dropdown::new(setting.label, setting.names, &mut chosen)
                .usual(default)
                .show(ui);
        } else {
            Choice::new(setting.label, setting.names, &mut chosen)
                .usual(default)
                .show(ui);
        }
        value = chosen as f32;
    } else {
        let text = setting.display(all);
        Slider::new(setting.label, &mut value, (setting.min, setting.max))
            .text(&text)
            .step(setting.step)
            .usual(default)
            .bend(bend)
            .show(ui);
    }
    // Leave values alone that are between steps, like a running clock.
    if value != setting.get(all) {
        setting.set(all, value);
    }
}

/// Screen pixels that a pixel of the interface covers with this size of the menu.
fn size_pixels(density: f32, size: f32) -> f32 {
    (Ui::sharp_scale(density * size) * PX).round()
}

/// The size of the menu. Only whole pixels are sharp, so a screen with few of them has fewer sizes
/// than the setting. The slider has one step for each that looks different.
fn size_control<T>(ui: &mut Ui, setting: &Setting<T>, all: &mut T, default: f32) {
    let density = ui.density;
    let pixels = |size| size_pixels(density, size);
    let usual = pixels(default);
    let before = pixels(setting.get(all));
    let mut chosen = before;
    Slider::new(
        setting.label,
        &mut chosen,
        (pixels(setting.min), pixels(setting.max)),
    )
    .text(&format!("{:.0} %", before / usual * 100.0))
    .step(1.0)
    .usual(usual)
    .show(ui);
    if chosen != before {
        setting.set(all, chosen / (density * PX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_main_settings_of_the_land_are_on_its_page() {
        let land = SECTIONS.iter().filter(|(page, ..)| *page == LAND);
        let all: Vec<_> = land.flat_map(|(_, _, keys)| *keys).collect();
        for key in MAIN_LAND {
            assert!(all.contains(&key), "{key}");
        }
    }

    #[test]
    fn sections_are_on_pages_that_exist() {
        assert!(SECTIONS.iter().all(|(page, ..)| *page < PAGES.len()));
    }

    #[test]
    fn every_menu_size_on_the_slider_looks_different() {
        let setting = find("ui_scale").unwrap();
        for density in [1.0, 2.0] {
            let low = size_pixels(density, setting.min) as u32;
            let high = size_pixels(density, setting.max) as u32;
            for pixels in low..=high {
                let mut config = Config::default();
                setting.set(&mut config, pixels as f32 / (density * PX));
                assert_eq!(size_pixels(density, config.ui_scale), pixels as f32);
            }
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
