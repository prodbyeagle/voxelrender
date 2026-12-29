use crate::menu::PAGES;
use brick_render::Camera;
use std::path::PathBuf;

pub const USAGE: &str = "usage: brickstorm [options]
Without options, the game keeps settings and worlds in ~/Library/Application Support/Brickstorm.
With any option, it starts from the defaults and saves nothing, unless --saves says where.
  --saves FOLDER           keep settings and worlds in this folder, which is made if it is missing
  --frames N               quit after N frames and print timings
  --fullscreen             open in full screen, with --frames count once the world is there
  --soak                   resize the window constantly, to shake out leaks
  --stage                  start on the testing ground for particles
  --effect NAME            the same, with only this one, a file in assets/particles
  --editor                 the same, with the editor for particles open. --effect chooses one
  --film FOLDER            with --screenshot, also save every frame there, as 0000.png and so on
  --screenshot FILE        render --frames frames (default 64) without a window, save a PNG
  --size WxH               with --screenshot, its size (default 1280x720)
  --camera X,Y,Z,YAW,PITCH starting view, in voxels and degrees
  --biome NAME             start in a biome, by the start of its name
  --above N                start this many voxels higher
  --fly SPEED              fly forward at this many meters per second
  --walk SPEED             walk over the ground and look around by itself, in meters per second
  --stop N                 with --holes, stop after N frames, and tell how long the world took to be
                           complete and sharp from there
  --reference              find light by brute force, to compare with
  --set KEY=VALUE          override a setting
  --menu                   with --screenshot, draw the debug menu into it
  --menu-page NAME         the same, open at a page: welt, land, biome, himmel, bild, spieler, ton,
                           info, ablauf
  --screen NAME            with --screenshot, draw a screen into it: title, pause, loading, graphics, image, sound,
                           controls, keys, hearing, components (all parts of the interface), guide
                           (the way to the target of the last world, see --saves), worlds, delete.
                           For the editor, there is --editor
  --map WIDTH              with --screenshot, only draw the map around the camera, with this many
                           meters of land
  --holes                  with --screenshot, count pixels that miss land, with one ray for 4×4
  --profile                with --screenshot, measure each step of a frame
  --gpu-steps              measure each step of a frame on the GPU while playing, as the
                           timeline can, and with --frames print the mean of each";

/// Options that are only about a picture. The game would ignore them in a window.
const FOR_PICTURES: &[&str] = &[
    "--film",
    "--size",
    "--menu",
    "--menu-page",
    "--screen",
    "--map",
    "--holes",
    "--stop",
    "--profile",
];

#[derive(Debug)]
pub struct Args {
    /// Whether there are any. Then the game stays away from what the player keeps.
    pub has_options: bool,
    pub saves: Option<PathBuf>,
    pub frames: Option<u64>,
    pub fullscreen: bool,
    pub soak: bool,
    pub film: Option<PathBuf>,
    /// What the testing ground shows, if not everything.
    pub effect: Option<String>,
    pub editor: bool,
    pub screenshot: Option<PathBuf>,
    pub size: (usize, usize),
    pub camera: Option<Camera>,
    pub biome: Option<String>,
    pub above: f32,
    pub fly: f32,
    pub walk: f32,
    /// The frame in which `fly` and `walk` end.
    pub stop: Option<u64>,
    pub profile: bool,
    pub holes: bool,
    pub gpu_steps: bool,
    pub menu: bool,
    /// Of the debug menu, by its number.
    pub menu_page: usize,
    pub screen: Option<String>,
    /// Meters of land on the map.
    pub map: Option<f64>,
    pub reference: bool,
    pub settings: Vec<String>,
}

impl Args {
    /// Whether the game runs by itself, without a player.
    pub fn is_automatic(&self) -> bool {
        self.frames.is_some() || self.soak
    }

    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut parsed = Self {
            has_options: false,
            saves: None,
            frames: None,
            fullscreen: false,
            soak: false,
            film: None,
            effect: None,
            editor: false,
            screenshot: None,
            size: (1280, 720),
            camera: None,
            biome: None,
            above: 0.0,
            fly: 0.0,
            walk: 0.0,
            stop: None,
            profile: false,
            holes: false,
            gpu_steps: false,
            menu: false,
            menu_page: 0,
            screen: None,
            map: None,
            reference: false,
            settings: Vec::new(),
        };
        let mut for_picture = None;
        while let Some(arg) = args.next() {
            parsed.has_options = true;
            for_picture = for_picture.or(FOR_PICTURES.iter().find(|option| **option == arg));
            let mut value = || args.next().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--fullscreen" => parsed.fullscreen = true,
                "--soak" => parsed.soak = true,
                "--saves" => parsed.saves = Some(value()?.into()),
                "--stage" => parsed.settings.push("stage = 1".into()),
                "--effect" => {
                    parsed.effect = Some(value()?);
                    parsed.settings.push("stage = 1".into());
                }
                "--editor" => {
                    parsed.editor = true;
                    parsed.settings.push("stage = 1".into());
                }
                "--film" => parsed.film = Some(value()?.into()),
                "--set" => parsed.settings.push(value()?),
                "--reference" => parsed.reference = true,
                "--menu" => parsed.menu = true,
                "--menu-page" => {
                    let name = value()?.to_lowercase();
                    let page = PAGES.iter().position(|page| page.to_lowercase() == name);
                    parsed.menu_page = page.ok_or(format!("there is no page `{name}`"))?;
                    parsed.menu = true;
                }
                "--map" => {
                    let width = value()?.parse().map_err(|_| "--map needs a number")?;
                    parsed.map = Some(width);
                }
                "--screen" => parsed.screen = Some(value()?),
                "--profile" => parsed.profile = true,
                "--holes" => parsed.holes = true,
                "--gpu-steps" => parsed.gpu_steps = true,
                "--biome" => parsed.biome = Some(value()?),
                "--above" => {
                    parsed.above = value()?.parse().map_err(|_| "--above needs a number")?
                }
                "--fly" => parsed.fly = value()?.parse().map_err(|_| "--fly needs a number")?,
                "--walk" => {
                    parsed.walk = value()?.parse().map_err(|_| "--walk needs a number")?;
                }
                "--stop" => {
                    let frame = value()?.parse().map_err(|_| "--stop needs a number")?;
                    parsed.stop = Some(frame);
                }
                "--screenshot" => parsed.screenshot = Some(value()?.into()),
                "--frames" => {
                    let frames = value()?.parse().map_err(|_| "--frames needs a number")?;
                    parsed.frames = Some(frames);
                }
                "--size" => {
                    parsed.size = parse_size(&value()?).ok_or("--size needs WxH, up to 8192")?;
                }
                "--camera" => {
                    let camera = parse_camera(&value()?);
                    parsed.camera = Some(camera.ok_or("--camera needs X,Y,Z,YAW,PITCH")?);
                }
                _ => return Err(format!("unknown argument `{arg}`")),
            }
        }
        match for_picture {
            Some(option) if parsed.screenshot.is_none() => {
                Err(format!("{option} needs --screenshot"))
            }
            _ => Ok(parsed),
        }
    }
}

fn parse_size(text: &str) -> Option<(usize, usize)> {
    let (width, height) = text.split_once('x')?;
    let size = (width.parse().ok()?, height.parse().ok()?);
    let valid = 1..=8192;
    (valid.contains(&size.0) && valid.contains(&size.1)).then_some(size)
}

fn parse_camera(text: &str) -> Option<Camera> {
    let numbers: Result<Vec<f64>, _> = text.split(',').map(|n| n.trim().parse()).collect();
    let [x, y, z, yaw, pitch] = numbers.ok()?.try_into().ok()?;
    Some(Camera {
        position: [x, y, z],
        yaw: yaw.to_radians() as f32,
        pitch: pitch.to_radians() as f32,
        fov: 1.2,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Args, String> {
        Args::parse(text.split_whitespace().map(String::from))
    }

    #[test]
    fn parses_options() {
        let args = parse("--screenshot a.png --size 64x32 --camera 1,2,3,90,0").unwrap();
        assert_eq!(args.size, (64, 32));
        assert_eq!(args.camera.unwrap().position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn options_for_pictures_need_one() {
        for option in FOR_PICTURES {
            let value = match *option {
                "--size" => "64x32",
                "--menu-page" => "welt",
                "--map" => "700",
                "--stop" => "5",
                "--film" | "--screen" => "title",
                _ => "",
            };
            let error = parse(&format!("--frames 9 {option} {value}")).unwrap_err();
            assert_eq!(error, format!("{option} needs --screenshot"));
            assert!(parse(&format!("{option} {value} --screenshot a.png")).is_ok());
        }
    }

    #[test]
    fn rejects_bad_options() {
        for text in [
            "--nope",
            "--frames",
            "--frames x",
            "--size 0x5",
            "--camera 1,2,3",
            "--camera 1,2,3,90,0,abc",
            "--camera 1,2,3,90,0,",
            "--camera 1,2,3,90,0,x,7",
            "--menu-page nirgends",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
