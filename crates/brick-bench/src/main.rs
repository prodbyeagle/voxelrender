//! Compares the speed of the working tree with a commit.
//!
//! Renders fixed views with both versions, taking turns, because the GPU's clock drifts too much
//! to compare runs from different times. Fails if any view got slower by more than the limit, or
//! takes longer than a frame may, whatever it took before.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "usage: cargo run --release -p brick-bench -- [options] [-- GAME OPTIONS]
  --generation  measure CPU world generation instead of GPU rendering, for the working tree only
  --flights     fly fast in real time and count pixels that miss land, for the working tree only
  --base REF    commit to compare with (default HEAD)
  --against KEY=VALUE  compare the working tree with itself, with this setting changed, to see what
                something costs. Adds views with weather
  --rounds N    how often both versions render each view (default 5)
  --view NAME   measure only this view";

/// Slower than this, in percent, counts as a regression.
const LIMIT: f64 = 3.0;
/// Milliseconds that a frame may take at 2560×1440. The goal is 120 frames per second, which leaves
/// 8.3. The rest is for a warm GPU, which is slower, and for frames that take longer than usual.
const BUDGET: f64 = 7.2;

/// Names of views, and the options that show them.
const VIEWS: &[(&str, &[&str])] = &[
    ("meadow", &[]),
    ("forest", &["--biome", "wald"]),
    ("taiga", &["--biome", "taiga"]),
    ("magic", &["--biome", "zauber"]),
    ("sprint", &["--biome", "zauber", "--walk", "10"]),
    ("sprint in the forest", &["--biome", "wald", "--walk", "10"]),
    (
        "sprint in the meadow",
        &["--biome", "wiese", "--walk", "10"],
    ),
    // Thick with plants, which makes these the most expensive land.
    ("flowers", &["--biome", "blüten", "--walk", "5"]),
    ("savanna", &["--biome", "savanne", "--walk", "5"]),
    ("jungle", &["--biome", "dschungel", "--walk", "5"]),
    // Time passes as fast as the switch in the menu sets it. All shadows move, and rays towards a low
    // sun are the longest.
    (
        "sunset in the flowers",
        &[
            "--biome",
            "blüten",
            "--walk",
            "5",
            "--set",
            "time=17.6",
            "--set",
            "time_speed=0.1",
        ],
    ),
    (
        "sunset in the forest",
        &[
            "--biome",
            "wald",
            "--walk",
            "5",
            "--set",
            "time=17.6",
            "--set",
            "time_speed=0.1",
        ],
    ),
    (
        "passing day",
        &["--biome", "wiese", "--set", "time_speed=0.1"],
    ),
    ("lake", &["--camera", "-5280,15,4160,90,-12"]),
    ("sea", &["--camera", "1600,20,2240,90,-10"]),
    (
        "cave",
        &["--camera", "280,-90,2160,90,-5", "--set", "caves=1"],
    ),
    ("high", &["--biome", "wald", "--above", "900"]),
    ("flight", &["--camera", "136,700,-1478,30,0", "--fly", "40"]),
];

/// Views for settings that the commit to compare with may not know, only for `--against`.
const WEATHER: &[(&str, &[&str])] = &[
    ("snow", &["--biome", "taiga", "--set", "snow=1"]),
    (
        "sprint in the snow",
        &["--biome", "taiga", "--walk", "10", "--set", "snow=1"],
    ),
];

/// Fast ways through the world, to see whether it keeps up: with a long view, in a dense forest, and
/// with both at once. The others are a long view over other land, and one at twice the speed.
const FLIGHTS: &[(&str, &[&str])] = &[
    (
        "long view",
        &["--camera", "136,700,-1478,30,0", "--fly", "30"],
    ),
    (
        "dense forest",
        &[
            "--biome", "wald", "--walk", "30", "--set", "trees=2", "--set", "view=6",
        ],
    ),
    (
        "forest, long view",
        &["--biome", "wald", "--walk", "30", "--set", "trees=2"],
    ),
    ("meadow", &["--biome", "wiese", "--walk", "30"]),
    ("over the forest", &["--biome", "wald", "--fly", "30"]),
    (
        "faster than planned",
        &["--camera", "136,700,-1478,30,0", "--fly", "60"],
    ),
];
/// Ten seconds at the 120 frames per second that these runs keep to.
const FLIGHT_FRAMES: &str = "1200";
/// Pixels in a million that may miss land, on average over a flight and in its worst frame. Single
/// leaves and trunks differ between levels of detail, so it is never exactly none.
const MOST_MISSING: (f64, f64) = (50.0, 300.0);

/// How often both versions render each view, if nothing else is asked for.
const ROUNDS: usize = 5;

struct Args {
    generation: bool,
    flights: bool,
    /// `HEAD` if not given.
    base: Option<String>,
    against: Option<String>,
    /// [`ROUNDS`] if not given.
    rounds: Option<usize>,
    view: Option<String>,
    /// Passed on to both versions of the game.
    game: Vec<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args {
        generation: false,
        flights: false,
        base: None,
        against: None,
        rounds: None,
        view: None,
        game: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--generation" => parsed.generation = true,
            "--flights" => parsed.flights = true,
            "--base" => parsed.base = Some(value()?),
            "--against" => parsed.against = Some(value()?),
            "--rounds" => {
                let rounds = value()?.parse().ok().filter(|n| *n > 0);
                parsed.rounds = Some(rounds.ok_or("--rounds needs a number above 0")?);
            }
            "--view" => parsed.view = Some(value()?),
            "--" => parsed.game.extend(args.by_ref()),
            _ => return Err(format!("unknown argument `{arg}`")),
        }
    }
    check(&parsed)?;
    Ok(parsed)
}

/// Whether this kind of run uses everything that was asked for. Otherwise its numbers would be taken
/// for something else.
fn check(args: &Args) -> Result<(), String> {
    let (kind, unused): (_, &[_]) = match (args.generation, args.flights, &args.against) {
        (true, ..) => (
            "--generation",
            &["--flights", "--base", "--against", "--view", "game options"],
        ),
        (_, true, _) => ("--flights", &["--base", "--against", "--rounds"]),
        (_, _, Some(_)) => ("--against", &["--base"]),
        _ => return check_view(args),
    };
    let given = [
        ("--flights", args.flights),
        ("--base", args.base.is_some()),
        ("--against", args.against.is_some()),
        ("--rounds", args.rounds.is_some()),
        ("--view", args.view.is_some()),
        ("game options", !args.game.is_empty()),
    ];
    let mut given = given.iter().filter(|(_, is_given)| *is_given);
    match given.find(|(option, _)| unused.contains(option)) {
        Some((option, _)) => Err(format!("{kind} does not work with {option}")),
        None => check_view(args),
    }
}

/// Whether `--view` names something that this run measures. Otherwise it would measure nothing.
fn check_view(args: &Args) -> Result<(), String> {
    let Some(view) = &args.view else {
        return Ok(());
    };
    let lists: &[_] = match (args.flights, &args.against) {
        (true, _) => &[FLIGHTS],
        (_, Some(_)) => &[VIEWS, WEATHER],
        _ => &[VIEWS],
    };
    if !lists
        .iter()
        .copied()
        .flatten()
        .any(|(name, _)| name == view)
    {
        return Err(format!("there is no view `{view}` in this kind of run"));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = if args.generation {
        compare_generation(args.rounds.unwrap_or(ROUNDS)).map(|()| true)
    } else if args.flights {
        fly(&args)
    } else {
        compare(&args)
    };
    status("");
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

/// Says what is being done, on stderr so that stdout holds just the results. A terminal gets one
/// line that is replaced, and removed by an empty text. Anything else gets a line for every step, so
/// that a run in the background shows how far it is.
fn status(text: &str) {
    if std::io::stderr().is_terminal() {
        eprint!("\r\x1b[K{text}");
    } else if !text.is_empty() {
        eprintln!("{text}");
    }
}

/// Measures the CPU time to create the near ring and then grow it, with fresh terrain each round.
fn compare_generation(rounds: usize) -> Result<(), String> {
    use brick_gen::{Builder, Focus, Terrain, background_threads};
    use std::sync::Arc;
    use std::time::Instant;

    const STAGES: [&str; 2] = ["first ring", "ring growth"];
    let threads = background_threads();
    let mut totals: [Vec<f64>; 2] = std::array::from_fn(|_| Vec::with_capacity(rounds));
    let mut phases: [[Vec<f64>; 4]; 2] =
        std::array::from_fn(|_| std::array::from_fn(|_| Vec::with_capacity(rounds)));
    for round in 0..rounds {
        status(&format!("round {}/{rounds}", round + 1));
        let terrain = Arc::new(Terrain::with_seed(0xB12C + round as u32));
        let mut builder = Builder::new(terrain, threads);
        let focus = Focus {
            rings: 1,
            ..Focus::default()
        };
        for ((stage, totals), phases) in STAGES.iter().zip(&mut totals).zip(&mut phases) {
            let before = Instant::now();
            let update = builder
                .advance(focus)
                .ok_or_else(|| format!("generator had nothing to do for the {stage}"))?;
            totals.push(before.elapsed().as_secs_f64() * 1000.0);
            let times = builder.last_timings();
            let times = [times.fill, times.slots, times.empty_space, times.reuse];
            for (samples, duration) in phases.iter_mut().zip(times) {
                samples.push(duration.as_secs_f64() * 1000.0);
            }
            drop(update);
        }
    }
    status("");
    println!("CPU world generation, median of {rounds} fresh seeds, {threads} worker threads");
    println!("{:<18} {:>12}", "stage", "median ms");
    for (stage, totals) in STAGES.iter().zip(&mut totals) {
        println!("{stage:<18} {:>12.2}", median(totals));
    }
    for (stage, samples) in STAGES.iter().zip(&mut phases) {
        println!(
            "{stage} phases (median ms): fill {:.2}, slots {:.2}, empty-space {:.2}, reuse {:.2}",
            median(&mut samples[0]),
            median(&mut samples[1]),
            median(&mut samples[2]),
            median(&mut samples[3])
        );
    }
    Ok(())
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// Returns whether the world kept up in every flight.
fn fly(args: &Args) -> Result<bool, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    status("building the working tree");
    let game = build(&root, &root.join("target"))?;
    status("");
    let empty = root.join("target/bench/run");
    std::fs::create_dir_all(&empty).map_err(|e| format!("{}: {e}", empty.display()))?;
    println!("Pixels in a million, mean and worst frame. Milliseconds per frame, with counting");
    println!(
        "{:<22} {:>13} {:>13} {:>15} {:>6} {:>6} {:>6} {:>5}",
        "flight", "missing", "cracks", "coarser", "p50", "p99", "max", "late"
    );
    let mut keeps_up = true;
    let chosen = |name: &str| args.view.as_ref().is_none_or(|view| view == name);
    let flights: Vec<_> = FLIGHTS.iter().filter(|(name, _)| chosen(name)).collect();
    for (number, (name, view)) in flights.iter().enumerate() {
        status(&format!("[{}/{}] {name}", number + 1, flights.len()));
        let options = ["flight.png", "--frames", FLIGHT_FRAMES, "--holes"];
        let log = game_log(&game, &empty, &options, view, &args.game)?;
        // The number after a word, in the line that starts with a name.
        let number = |line: &str, word: &str| -> Result<f64, String> {
            let start = format!("{line}: ");
            log.lines()
                .find_map(|l| l.split_once(&start)?.1.split_once(word))
                .and_then(|(_, rest)| rest.split([' ', ',']).next()?.parse().ok())
                .ok_or_else(|| format!("no `{line}` in the output of the game:\n{log}"))
        };
        let pixels = |line: &str| -> Result<(f64, f64), String> {
            Ok((number(line, "mean ")?, number(line, "worst ")?))
        };
        let (missing, cracks, coarser) =
            (pixels("missing")?, pixels("cracks")?, pixels("coarser")?);
        let is_whole = |(mean, worst)| mean <= MOST_MISSING.0 && worst <= MOST_MISSING.1;
        let fine = is_whole(missing) && is_whole(cracks);
        keeps_up &= fine;
        let show = |(mean, worst): (f64, f64)| format!("{mean:.1} {worst:.0}");
        status("");
        println!(
            "{name:<22} {:>13} {:>13} {:>15} {:>6.1} {:>6.1} {:>6.1} {:>5}{}",
            show(missing),
            show(cracks),
            show(coarser),
            number("frame", "p50 ")?,
            number("frame", "p99 ")?,
            number("frame", "max ")?,
            number("late", "")?,
            if fine { "" } else { "  holes" }
        );
    }
    Ok(keeps_up)
}

/// Returns whether no view got too slow.
fn compare(args: &Args) -> Result<bool, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = root.join("target/bench");
    status("building the working tree");
    let new = build(&root, &root.join("target"))?;
    let (old, weather) = match &args.against {
        Some(_) => (new.clone(), WEATHER),
        None => {
            let base = args.base.as_deref().unwrap_or("HEAD");
            status(&format!("building {base}"));
            (build_commit(&root, &scratch, base)?, &[][..])
        }
    };
    status("");
    // Last, as the game takes the last of several values for a setting.
    let mut changed = args.game.clone();
    if let Some(setting) = &args.against {
        changed.extend(["--set".into(), setting.clone()]);
    }

    // An empty directory, so that nobody's settings apply.
    let empty = scratch.join("run");
    std::fs::create_dir_all(&empty).map_err(|e| format!("{}: {e}", empty.display()))?;
    let rounds = args.rounds.unwrap_or(ROUNDS);
    println!("GPU time per frame in ms, best of {rounds} rounds");
    println!("{:<22} {:>8} {:>8} {:>8}", "view", "old", "new", "change");
    let mut fast_enough = true;
    let chosen = |name: &str| args.view.as_ref().is_none_or(|view| view == name);
    let views = VIEWS.iter().chain(weather);
    let views: Vec<_> = views.filter(|(name, _)| chosen(name)).collect();
    for (number, (name, view)) in views.iter().enumerate() {
        let (mut a, mut b) = (f64::INFINITY, f64::INFINITY);
        for round in 0..rounds {
            status(&format!(
                "[{}/{}] {name}, round {}/{rounds}",
                number + 1,
                views.len(),
                round + 1,
            ));
            // Take turns in going first, too.
            let measure = |game, extra: &[String]| measure(game, &empty, view, extra);
            let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };
            for version in order {
                // The fastest run is the one that other apps disturbed least.
                if version == 0 {
                    a = a.min(measure(&old, &changed)?);
                } else {
                    b = b.min(measure(&new, &args.game)?);
                }
            }
        }
        let change = (b / a - 1.0) * 100.0;
        let note = match () {
            _ if b > BUDGET => "  over budget",
            // What a setting costs is no regression.
            _ if change > LIMIT && args.against.is_none() => "  slower",
            _ => "",
        };
        fast_enough &= note.is_empty();
        status("");
        println!("{name:<22} {a:>8.2} {b:>8.2} {change:>+7.1}%{note}");
    }
    Ok(fast_enough)
}

/// Checks a commit out next to the working tree, builds it, and returns the game's path.
fn build_commit(root: &Path, scratch: &Path, commit: &str) -> Result<PathBuf, String> {
    let tree = scratch.join("tree");
    let git = |directory: &Path, args: &[&str]| {
        let mut command = Command::new("git");
        command.current_dir(directory).args(args);
        run(&mut command)
    };
    let hash = git(
        root,
        &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
    )?;
    if tree.exists() {
        git(&tree, &["checkout", "--quiet", "--detach", hash.trim()])?;
    } else {
        let path = tree.to_str().ok_or("path is not valid UTF-8")?;
        git(root, &["worktree", "prune"])?;
        git(
            root,
            &["worktree", "add", "--quiet", "--detach", path, hash.trim()],
        )?;
    }
    build(&tree, &scratch.join("target"))
}

fn build(tree: &Path, target: &Path) -> Result<PathBuf, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(tree)
        .args(["build", "--release", "--quiet", "--bin", "brickstorm"])
        .env("CARGO_TARGET_DIR", target);
    run(&mut command)?;
    Ok(target.join("release/brickstorm"))
}

/// Renders a view into a picture and returns what the game logs. `options` start with the name of
/// the picture.
fn game_log(
    game: &Path,
    directory: &Path,
    options: &[&str],
    view: &[&str],
    extra: &[String],
) -> Result<String, String> {
    let mut command = Command::new(game);
    command
        .current_dir(directory)
        .args(["--size", "2560x1440", "--screenshot"])
        .args(options)
        .args(view)
        .args(extra)
        .stderr(Stdio::piped());
    let output = command.output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&output.stderr).into_owned())
}

/// Renders a view and returns the median GPU time.
fn measure(game: &Path, directory: &Path, view: &[&str], extra: &[String]) -> Result<f64, String> {
    let options = ["frame.png", "--frames", "120"];
    let log = game_log(game, directory, &options, view, extra)?;
    log.lines()
        .find_map(|line| line.split_once("gpu: ")?.1.split_once("p50 "))
        .and_then(|(_, rest)| rest.split(',').next()?.trim().parse().ok())
        .ok_or_else(|| format!("no GPU time in the output of {}:\n{log}", game.display()))
}

/// Runs a command and returns what it prints.
fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|e| format!("{command:?}: {e}"))?;
    if !output.status.success() {
        let log = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{command:?} failed:\n{log}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_must_be_one_that_is_measured() {
        let check = |view: &str, generation, flights, against: Option<&str>| {
            check(&Args {
                generation,
                flights,
                base: None,
                against: against.map(Into::into),
                rounds: None,
                view: Some(view.into()),
                game: Vec::new(),
            })
            .is_ok()
        };
        assert!(check("meadow", false, false, None) && check("meadow", false, true, None));
        assert!(check("snow", false, false, Some("snow=1")));
        assert!(!check("snow", false, false, None));
        assert!(!check("long view", false, false, None));
        assert!(!check("lake", false, true, None));
        assert!(!check("meadow", true, false, None));
    }

    #[test]
    fn options_that_a_run_would_ignore_are_refused() {
        let parse = |text: &str| parse_args(text.split_whitespace().map(String::from));
        for text in [
            "",
            "--base HEAD~1 --rounds 3 -- --set trees=0",
            "--against particles=0 --view snow",
            "--generation --rounds 15",
            "--flights --view meadow -- --set trees=0",
        ] {
            assert!(parse(text).is_ok(), "{text}");
        }
        for (text, message) in [
            (
                "--generation --base HEAD~1",
                "--generation does not work with --base",
            ),
            (
                "--generation -- --set caves=1",
                "--generation does not work with game options",
            ),
            (
                "--flights --generation",
                "--generation does not work with --flights",
            ),
            (
                "--flights --against trees=0",
                "--flights does not work with --against",
            ),
            (
                "--flights --rounds 2",
                "--flights does not work with --rounds",
            ),
            (
                "--against trees=0 --base HEAD",
                "--against does not work with --base",
            ),
        ] {
            assert_eq!(parse(text).err().as_deref(), Some(message));
        }
    }
}
