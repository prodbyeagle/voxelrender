mod input;
mod window;

use bs_core::{Config, FrameStats, debug, error, info};
use bs_gpu::{ClearColor, Device, Submission, Surface};
use bs_sys::AutoreleasePool;
use input::Input;
use std::collections::VecDeque;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};
use window::Window;

const USAGE: &str = "usage: brickstorm [--frames N] [--soak]
  --frames N  quit after N frames and print timings
  --soak      resize the window constantly, to shake out leaks";

#[derive(Default)]
struct Args {
    frames: Option<u64>,
    soak: bool,
}

impl Args {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut parsed = Self::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--frames" => {
                    let count = args.next().and_then(|n| n.parse().ok());
                    parsed.frames = Some(count.ok_or("--frames needs a number")?);
                }
                "--soak" => parsed.soak = true,
                _ => return Err(format!("unknown argument `{arg}`")),
            }
        }
        Ok(parsed)
    }
}

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), String> {
    let _pool = AutoreleasePool::new();
    let config = Config::load(Path::new("brickstorm.cfg"))?;
    let device = Device::system_default().ok_or("no Metal device")?;
    let raytracing = device.supports_raytracing();
    info!("GPU: {} (ray tracing: {raytracing})", device.name());

    let queue = device.new_queue();
    let mut surface = Surface::new(&device, config.vsync);
    let mut window = Window::open("Brickstorm", config.width, config.height, surface.layer());
    info!("window {} open", window.number());

    let mut input = Input::default();
    let mut in_flight = VecDeque::new();
    // `recent` feeds the title once a second. The other two are kept only for --frames runs.
    let (mut recent, mut frames, mut gpu) = (
        FrameStats::default(),
        FrameStats::default(),
        FrameStats::default(),
    );
    let (mut rendered, mut skipped) = (0u64, 0u64);
    let mut last_gpu_ms = 0.0;
    let mut phase = 0.0;
    let mut last_present: Option<Instant> = None;
    let mut title_due = Instant::now() + Duration::from_secs(1);

    loop {
        let _pool = AutoreleasePool::new();
        if !window.pump(&mut input) || args.frames.is_some_and(|n| rendered + skipped >= n) {
            break;
        }
        while let Some(result) = in_flight.front().and_then(Submission::poll) {
            in_flight.pop_front();
            last_gpu_ms = result?;
            if args.frames.is_some() {
                gpu.push(last_gpu_ms);
            }
        }

        if args.soak {
            let t = (rendered + skipped) as f64 * 0.05;
            window.set_content_size(700.0 + 300.0 * t.sin(), 500.0 + 200.0 * (t * 1.3).cos());
        }
        let (width, height, scale) = window.pixel_size();
        if surface.resize(width, height, scale) {
            debug!("surface {width}x{height} at {scale}x");
        }

        let drawable = window.is_on_screen().then(|| surface.next_drawable());
        let Some(drawable) = drawable.flatten() else {
            skipped += 1;
            last_present = None;
            std::thread::sleep(Duration::from_millis(16));
            continue;
        };

        // Nothing to draw yet, so let the mouse and scroll wheel steer the color.
        phase += 0.01 + input.mouse_delta.0 * 0.01 + input.scroll * 0.05;
        let mut commands = queue.new_commands();
        commands.clear_drawable(&drawable, color_at(phase, input.buttons != 0));
        commands.present(drawable);
        in_flight.push_back(commands.commit());
        rendered += 1;

        let now = Instant::now();
        if let Some(last) = last_present.replace(now) {
            let ms = (now - last).as_secs_f64() * 1000.0;
            recent.push(ms);
            if args.frames.is_some() {
                frames.push(ms);
            }
        }
        if now >= title_due {
            if let Some(s) = recent.summary() {
                let fps = 1000.0 / s.mean;
                window.set_title(&format!(
                    "Brickstorm: {fps:.0} fps, GPU {last_gpu_ms:.2} ms, {width}x{height}"
                ));
            }
            recent.clear();
            title_due = now + Duration::from_secs(1);
        }
    }

    for submission in in_flight {
        submission.wait()?;
    }
    info!("rendered {rendered} frames, skipped {skipped} while off screen");
    if let (Some(frames), Some(gpu)) = (frames.summary(), gpu.summary()) {
        info!("frame: {frames}");
        info!("gpu:   {gpu}");
    }
    Ok(())
}

fn color_at(phase: f64, bright: bool) -> ClearColor {
    let level = if bright { 0.8 } else { 0.3 };
    let wave = |offset: f64| level * (0.5 + 0.5 * (phase + offset).sin());
    ClearColor {
        r: wave(0.0),
        g: wave(2.1),
        b: wave(4.2),
        a: 1.0,
    }
}
