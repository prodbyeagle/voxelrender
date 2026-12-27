use super::*;
use crate::waypoints::Waypoints;

/// A folder of its own for each test, which goes away at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("brick-saves-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn saves(&self) -> Saves {
        Saves::open(self.0.join("Brickstorm")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

/// Every file below a folder, with what is in it.
fn contents(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.append(&mut contents(&path));
        } else {
            found.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    found
}

fn stay(x: f64) -> Stay {
    Stay {
        place: Some(Place {
            at: [x, 12.345_678_9, -7.5],
            yaw: 1.5,
            pitch: -0.25,
        }),
        time: 21.25,
    }
}

#[test]
fn exactly_the_settings_that_make_the_land_belong_to_a_world() {
    let usual = WorldSettings::default();
    for setting in SETTINGS {
        let mut config = Config::default();
        let is_highest = setting.get(&config) == setting.max;
        let other = if is_highest { setting.min } else { setting.max };
        *(setting.get_mut)(&mut config) = other;
        let makes_land = WorldSettings::from(&config) != usual && setting.key != "stage";
        assert_eq!(LAND.contains(&setting.key), makes_land, "{}", setting.key);
    }
}

#[test]
fn a_world_keeps_its_land_and_the_settings_do_not() {
    let scratch = Scratch::new("land");
    let saves = scratch.saves();
    let mut config = Config {
        seed: 7.0,
        ocean: 0.55,
        voxel_size: 12.5,
        fov: 90.0,
        ..Config::default()
    };
    let world = saves.create(&config).unwrap();
    let before = contents(world.folder());
    // A slider is moved, and the menu closes.
    config.ocean = 0.1;
    saves.save_settings(&config).unwrap();
    assert_eq!(contents(world.folder()), before);
    assert!(!world.has_land(&WorldSettings::from(&config)));

    let mut read = saves.settings().unwrap();
    assert_eq!((read.fov, read.ocean), (90.0, Config::default().ocean));
    let world = saves.last_world().unwrap();
    world.apply(&mut read);
    assert_eq!((read.seed, read.ocean, read.voxel_size), (7.0, 0.55, 12.5));
    assert_eq!(read.fov, 90.0);
    assert!(world.has_land(&WorldSettings::from(&read)));
    assert_eq!(world.version, VERSION);
}

#[test]
fn worlds_may_have_the_same_name_and_seed() {
    let scratch = Scratch::new("same");
    let saves = scratch.saves();
    let [mut first, second] = [0, 1].map(|_| saves.create(&Config::default()).unwrap());
    assert_eq!(first.name, second.name);
    assert_ne!(first.folder, second.folder);
    first.save_stay(&stay(1.0));
    let mut points = Waypoints::load(first.folder());
    points.add(waypoints::suggest_unknown([1.0, 2.0], &[]));
    points.save();
    assert!(Waypoints::load(second.folder()).all().is_empty());
    assert_eq!(first.load_stay(), stay(1.0));

    let kept = first.folder.clone();
    second.delete().unwrap();
    let left = saves.worlds().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].folder, kept);
    assert_eq!(Waypoints::load(&kept), points);
}

#[test]
fn the_game_goes_on_in_the_world_that_was_played_last() {
    let scratch = Scratch::new("last");
    let saves = scratch.saves();
    let worlds: Vec<_> = (1..=3)
        .map(|seed| {
            let seed = seed as f32;
            let land = Config {
                seed,
                ..Config::default()
            };
            saves.create(&land).unwrap()
        })
        .collect();
    std::thread::sleep(std::time::Duration::from_millis(5));
    worlds[1].save_stay(&stay(3.0));
    let mut last = saves.last_world().unwrap();
    assert_eq!(last.folder, worlds[1].folder);
    assert_eq!(last.load_stay(), stay(3.0));
}

#[test]
fn what_cannot_be_read_is_left_alone() {
    let scratch = Scratch::new("broken");
    let saves = scratch.saves();
    let mut world = saves.create(&Config::default()).unwrap();
    for broken in [&b"x = 1\ny = 2\n"[..], b"x = f\xFCnf\n", b"time = nan\n"] {
        fs::write(world.player_path(), broken).unwrap();
        assert_eq!(world.load_stay(), Stay::default());
        world.save_stay(&stay(1.0));
        assert_eq!(fs::read(world.player_path()).unwrap(), broken);
    }
    // Without its seed, it would be another world.
    let path = world.folder.join("world.cfg");
    fs::write(&path, "name = A\nversion = 1\nocean = 0.5\n").unwrap();
    let before = contents(&world.folder);
    assert!(saves.worlds().unwrap().is_empty());
    let new = saves.last_world().unwrap();
    assert_ne!(new.folder, world.folder);
    assert_eq!(contents(&world.folder), before);
}

#[test]
fn folders_have_plain_names() {
    assert_eq!(folder_name("Welt 311464"), "welt-311464");
    assert_eq!(folder_name("../Mein: Tal/"), "mein-tal");
    assert_eq!(folder_name("…"), "world");
}

#[test]
fn options_stay_away_from_the_worlds_of_the_player() {
    let parse = |text: &str| Args::parse(text.split_whitespace().map(String::from)).unwrap();
    assert!(!parse("").has_options);
    // The last two are what `brick-bench` starts the game with.
    for text in [
        "--fullscreen",
        "--set ocean=0.5",
        "--stage",
        "--size 2560x1440 --screenshot frame.png --frames 120 --biome wald",
        "--size 2560x1440 --screenshot flight.png --frames 1200 --holes",
    ] {
        assert!(Saves::for_args(&parse(text)).unwrap().is_none(), "{text}");
    }
    let scratch = Scratch::new("args");
    let folder = scratch.0.join("mine");
    let args = parse(&format!("--saves {}", folder.display()));
    let saves = Saves::for_args(&args).unwrap().unwrap();
    assert_eq!(saves.root, folder);
}

#[test]
fn old_files_are_copied_once() {
    let scratch = Scratch::new("import");
    let old = scratch.0.join("old");
    let root = scratch.0.join("Library/Brickstorm");
    fs::create_dir(&old).unwrap();
    for (name, text) in [
        (
            "brickstorm.cfg",
            "seed = 7\nocean = 0.5\ntime = 20\nfov = 90\n",
        ),
        ("presets.cfg", "[Eigene / Meins]\ntime = 3\n"),
        (
            "waypoints.cfg",
            "[Welt 3]\nhaus = 1 2 A\n[Welt 7]\n> wald = 3 4 B\n",
        ),
        ("explored-7.map", "seven"),
        ("explored-9.map", "nine"),
        ("explored-4150869649.map", "too high"),
    ] {
        fs::write(old.join(name), text).unwrap();
    }
    let before = contents(&old);
    import(&old, &root).unwrap();
    assert_eq!(contents(&old), before, "copied, not moved");

    let saves = Saves::open(root.clone()).unwrap();
    assert_eq!(saves.settings().unwrap().fov, 90.0);
    let presets = fs::read_to_string(saves.presets_path()).unwrap();
    assert_eq!(presets, "[Eigene / Meins]\ntime = 3\n");
    let mut worlds = saves.worlds().unwrap();
    assert_eq!(worlds[0].land.seed, 7.0, "it was played last");
    assert_eq!(worlds[0].load_stay().time, 20.0);
    worlds.sort_by_key(|world| world.land.seed as u32);
    let seeds: Vec<_> = worlds.iter().map(|world| world.land.seed).collect();
    assert_eq!(seeds, [3.0, 7.0, 9.0]);
    assert!(worlds.iter().all(|world| world.land.ocean == 0.5));
    let names = worlds.iter().map(|world| {
        let points = Waypoints::load(world.folder());
        points
            .all()
            .iter()
            .map(|p| p.name.clone())
            .collect::<String>()
    });
    assert_eq!(names.collect::<Vec<_>>(), ["A", "B", ""]);
    let explored = |i: usize| fs::read(worlds[i].folder.join("explored.map")).ok();
    assert_eq!(explored(0), None);
    assert_eq!(explored(1).unwrap(), b"seven");
    assert_eq!(explored(2).unwrap(), b"nine");

    // Not again, whatever is there by now.
    let taken = contents(&root);
    fs::write(old.join("presets.cfg"), "").unwrap();
    import(&old, &root).unwrap();
    assert_eq!(contents(&root), taken);
}

#[test]
fn old_files_that_cannot_be_read_stop_the_import() {
    let scratch = Scratch::new("stopped");
    let old = scratch.0.join("old");
    let root = scratch.0.join("Brickstorm");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("brickstorm.cfg"), "seed = 7\n").unwrap();
    fs::write(
        old.join("waypoints.cfg"),
        b"[Welt 7]\nhaus = 1 2 H\xFCtte\n",
    )
    .unwrap();
    let before = contents(&old);
    assert!(import(&old, &root).unwrap_err().contains("waypoints.cfg"));
    assert!(!root.exists(), "half of it would never be completed");
    assert_eq!(contents(&old), before);
    // Once it is repaired, everything arrives.
    fs::write(old.join("waypoints.cfg"), "[Welt 7]\nhaus = 1 2 Hütte\n").unwrap();
    import(&old, &root).unwrap();
    let world = Saves::open(root).unwrap().last_world().unwrap();
    assert_eq!(Waypoints::load(world.folder()).all().len(), 1);
}
