use brick_gpu::{Commands, Device};
use brick_sys::AutoreleasePool;
use brick_ui::{Align, Fill, Input, Rect, Slider, Style, Ui, theme};

const AREA: Rect = Rect::new(0.0, 0.0, 400.0, 400.0);
/// The first control lies below the title, the second one row further down.
const FIRST_ROW: f32 = 48.0 + 16.0;
const ROW: f32 = 32.0;

/// Values that the controls of the test panel change.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    volume: f32,
    sound: bool,
    quality: usize,
}

const START: Values = Values {
    volume: 5.0,
    sound: false,
    quality: 0,
};

fn at(x: f32, row: usize) -> Input {
    Input {
        cursor: [x, FIRST_ROW + ROW * row as f32],
        ..Input::default()
    }
}

fn press(x: f32, row: usize) -> Input {
    Input {
        pressed: true,
        ..at(x, row)
    }
}

/// Shows the test panel once for every input.
fn play(inputs: &[Input]) -> Values {
    let _pool = AutoreleasePool::new();
    let mut ui = Ui::new(&Device::system_default().expect("no Metal device")).unwrap();
    let mut values = START;
    for input in inputs {
        ui.begin(*input, 1.0, 0.01);
        ui.panel("Title", "", AREA, |ui| {
            let slider = Slider {
                label: "Volume",
                text: "",
                range: (0.0, 10.0),
                step: 0.5,
                default: 2.0,
            };
            ui.slider(&slider, &mut values.volume);
            ui.switch("Sound", &mut values.sound, true);
            let options = ["Low", "Medium", "High"];
            ui.choice("Quality", &options, &mut values.quality, 1);
        });
    }
    values
}

#[test]
fn sliders_follow_the_mouse() {
    // The track starts at 16 + 42 % of the 368 points between the paddings, and is 37 % long.
    let (start, length) = (170.56, 136.16);
    assert_eq!(play(&[at(start, 0)]), START, "hovering changes nothing");
    let middle = press(start + length * 0.5, 0);
    assert_eq!(play(&[at(0.0, 0), middle]).volume, 5.0);
    // Once grabbed, the mouse may leave the row and the window.
    let dragged = play(&[at(0.0, 0), middle, press(start + length * 0.72, 5)]);
    assert_eq!((dragged.volume, dragged.sound), (7.0, false));
    assert_eq!(play(&[at(0.0, 0), middle, press(9000.0, 0)]).volume, 10.0);
    // Pressing elsewhere and moving over the slider does not grab it.
    assert_eq!(play(&[at(0.0, 9), press(0.0, 9), middle]), START);
}

#[test]
fn clicks_count_once() {
    let click = [at(380.0, 1), press(380.0, 1)];
    assert!(play(&click).sound);
    assert!(play(&[click[0], click[1], click[1], click[1]]).sound);
    assert!(!play(&[click[0], click[1], click[0], click[1]]).sound);
    assert_eq!(play(&[at(370.0, 2), press(370.0, 2)]).quality, 2);
}

#[test]
fn right_click_restores_the_default() {
    let reset = |row| {
        let input = Input {
            reset_pressed: true,
            ..at(200.0, row)
        };
        play(&[at(200.0, row), input])
    };
    assert_eq!(reset(0).volume, 2.0);
    assert!(reset(1).sound);
    assert_eq!(reset(2).quality, 1);
}

#[test]
fn the_keyboard_reaches_everything() {
    let away = at(-100.0, 0);
    let down = Input {
        move_focus: 1,
        ..away
    };
    let right = Input { change: 1, ..away };
    assert_eq!(play(&[away, right]), START, "nothing is selected at first");
    assert_eq!(play(&[away, down, right, right]).volume, 6.0);
    assert!(play(&[away, down, down, right]).sound);
    assert_eq!(play(&[away, down, down, down, right]).quality, 1);
    // Past the last control comes the first one.
    assert_eq!(play(&[away, down, down, down, down, right]).volume, 5.5);
}

/// Draws on a black image and returns the brightness of every pixel.
fn draw(size: (usize, usize), scale: f32, paint: impl FnOnce(&mut Ui)) -> Vec<u8> {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let mut ui = Ui::new(&device).unwrap();
    ui.begin(Input::default(), scale, 0.0);
    paint(&mut ui);
    let image = device.new_readable_texture(size.0, size.1);
    let mut commands: Commands = device.new_queue().new_commands();
    ui.render(&mut commands, &image);
    commands.commit().wait().unwrap();
    image.read().iter().map(|pixel| pixel[0]).collect()
}

#[test]
fn text_is_drawn_where_it_should_be() {
    for scale in [1.0, 2.0] {
        let size = (120 * scale as usize, 40 * scale as usize);
        let pixels = draw(size, scale, |ui| {
            let width = ui.painter.measure("Höhe ß", Style::Title);
            assert!((40.0..80.0).contains(&width), "{width}");
            let white = [1.0; 4];
            ui.painter
                .text("Höhe ß", [60.0, 20.0], Style::Title, Align::Center, white);
        });
        let lit = |x: usize, y: usize| pixels[y * size.0 + x] > 128;
        let columns: Vec<_> = (0..size.0)
            .filter(|x| (0..size.1).any(|y| lit(*x, y)))
            .collect();
        let rows: Vec<_> = (0..size.1)
            .filter(|y| (0..size.0).any(|x| lit(x, *y)))
            .collect();
        let middle = |lit: &[usize]| (lit[0] + lit[lit.len() - 1]) as f32 * 0.5 / scale;
        assert!(
            (middle(&columns) - 60.0).abs() < 2.5,
            "{}",
            middle(&columns)
        );
        assert!((middle(&rows) - 20.0).abs() < 3.0, "{}", middle(&rows));
    }
}

#[test]
fn digits_are_equally_wide_and_unknown_characters_visible() {
    draw((1, 1), 1.0, |ui| {
        let width = |text| ui.painter.measure(text, Style::Huge);
        assert_eq!(width("111"), width("888"));
        assert_eq!(width("漢"), width("?"));
        assert!(width(" ") > 0.0);
    });
}

#[test]
fn clipping_cuts_shapes_off() {
    let pixels = draw((20, 10), 1.0, |ui| {
        let fill = Fill {
            color: theme::ACCENT,
            ..Fill::default()
        };
        ui.painter.set_clip(Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        ui.painter.rect(Rect::new(5.0, 0.0, 15.0, 10.0), fill);
    });
    let row: Vec<bool> = pixels[..20].iter().map(|p| *p > 0).collect();
    let expected: Vec<bool> = (0..20).map(|x| (5..10).contains(&x)).collect();
    assert_eq!(row, expected);
}

#[test]
fn knobs_stay_put_when_grabbed_and_at_the_ends() {
    let (start, length) = (170.56, 136.16);
    // The knob sits in the middle. Grab it five points off.
    let grabbed = press(start + length * 0.5 + 5.0, 0);
    assert_eq!(play(&[at(0.0, 0), grabbed]), START);
    // Its distance to the mouse stays the same while dragging.
    let dragged = press(start + length * 0.7 + 5.0, 0);
    assert_eq!(play(&[at(0.0, 0), grabbed, dragged]).volume, 7.0);
    for (x, end) in [(9000.0, 10.0), (-9000.0, 0.0)] {
        let beyond = press(x, 0);
        let further = press(x * 1.1, 0);
        let path = [at(0.0, 0), grabbed, beyond, further, beyond, at(x, 0)];
        assert_eq!(play(&path).volume, end);
    }
}

/// Scrolls a panel of 30 switches. Which one a click on a fixed point hits shows how far it went.
#[test]
fn scrolling_stops_at_the_ends_without_jumping() {
    let _pool = AutoreleasePool::new();
    let mut ui = Ui::new(&Device::system_default().expect("no Metal device")).unwrap();
    let mut switches = [false; 30];
    let mut frame = |scroll: f32, pressed: bool| {
        let input = Input {
            scroll,
            pressed,
            ..at(380.0, 0)
        };
        ui.begin(input, 1.0, 0.1);
        let before = switches;
        ui.panel("Title", "", AREA, |ui| {
            for on in &mut switches {
                ui.switch("", on, false);
            }
        });
        (0..30).find(|i| switches[*i] != before[*i])
    };
    let mut click = |scroll| {
        frame(scroll, false);
        // Let the movement settle.
        (0..20).for_each(|_| _ = frame(0.0, false));
        let hit = frame(0.0, true);
        frame(0.0, false);
        hit
    };
    assert_eq!(click(0.0), Some(0));
    assert_eq!(click(50.0), Some(0), "nothing is above the start");
    assert_eq!(click(-ROW * 3.0), Some(3));
    // 30 rows of 32 points, of which 344 are visible.
    let last = click(-1e5);
    assert_eq!(last, Some(19));
    assert_eq!(click(-500.0), last, "nothing is below the end");
    assert_eq!(click(ROW), Some(18), "going back works at once");
}

#[test]
fn buttons_report_which_one_was_clicked() {
    let _pool = AutoreleasePool::new();
    let mut ui = Ui::new(&Device::system_default().expect("no Metal device")).unwrap();
    let mut show = |input| {
        let mut clicked = None;
        ui.begin(input, 1.0, 0.1);
        ui.panel("", "", AREA, |ui| clicked = ui.buttons(&["A", "B"]));
        clicked
    };
    for (x, expected) in [(50.0, 0), (300.0, 1)] {
        assert_eq!(show(at(x, 0)), None);
        assert_eq!(show(press(x, 0)), Some(expected));
        assert_eq!(show(press(x, 0)), None, "holding is not clicking again");
    }
}

#[test]
fn lists_and_pictures_report_what_was_clicked() {
    let _pool = AutoreleasePool::new();
    let mut ui = Ui::new(&Device::system_default().expect("no Metal device")).unwrap();
    let mut chosen = 0;
    let mut show = |input| {
        let mut clicked = None;
        ui.begin(input, 1.0, 0.1);
        ui.panel("", "", AREA, |ui| {
            for i in 0..2 {
                let (picture, is_clicked) = ui.item("Name", "5 m", false);
                assert_eq!((picture.x, picture.width), (16.0, 22.0));
                if is_clicked {
                    clicked = Some(i);
                }
            }
            ui.pictures((5, 4), &mut chosen, |_, _, place| {
                assert!(place.width > 10.0);
            });
        });
        (clicked, chosen)
    };
    let press_at = |x: f32, y: f32| Input {
        cursor: [x, y],
        pressed: true,
        ..Input::default()
    };
    // Two entries of 38 points below the title, and then pictures of about 93 points.
    let start = 48.0;
    for (y, expected) in [(20.0, 0), (57.0, 1)] {
        show(at(0.0, 0));
        assert_eq!(show(press_at(100.0, start + y)).0, Some(expected));
    }
    let pictures = start + 76.0;
    for (x, y, expected) in [(250.0, 40.0, 2), (60.0, 130.0, 4), (250.0, 130.0, 4)] {
        show(at(0.0, 0));
        assert_eq!(show(press_at(x, pictures + y)), (None, expected));
    }
}

#[test]
fn fields_are_clicked_but_keep_their_text() {
    let _pool = AutoreleasePool::new();
    let mut ui = Ui::new(&Device::system_default().expect("no Metal device")).unwrap();
    let mut show = |input| {
        let mut clicked = false;
        ui.begin(input, 1.0, 0.1);
        ui.panel("", "", AREA, |ui| clicked = ui.field("Text", true));
        clicked
    };
    assert!(!show(at(50.0, 0)));
    assert!(show(press(50.0, 0)));
    assert!(!show(press(50.0, 0)));
}
