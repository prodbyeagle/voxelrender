use brick_core::png::Image;
use brick_gpu::{Commands, Device};
use brick_sys::AutoreleasePool;
use brick_ui::{
    Align, Entry, Fill, Input, Materials, Picture, Plant, Rect, Slider, Style, Ui, theme,
};

/// A white square, stripes side by side, and a large picture whose left half is see-through red.
const WHITE: Picture = Picture(0);
const STRIPES: Picture = Picture(1);
const LARGE: Picture = Picture(2);

fn pictures() -> [Image; 3] {
    let stripe = |i: usize| {
        if (i % 9).is_multiple_of(2) {
            [250, 250, 250, 255]
        } else {
            [40, 40, 40, 255]
        }
    };
    let half = |i: usize| {
        if i % 32 < 16 {
            [255, 0, 0, 128]
        } else {
            [255; 4]
        }
    };
    [
        Image {
            width: 9,
            pixels: vec![[255; 4]; 81],
        },
        Image {
            width: 9,
            pixels: (0..81).map(stripe).collect(),
        },
        Image {
            width: 32,
            pixels: (0..32 * 32).map(half).collect(),
        },
    ]
}

fn new_ui() -> Ui {
    let device = Device::system_default().expect("no Metal device");
    Ui::new(&device, &pictures()).unwrap()
}

const AREA: Rect = Rect::new(0.0, 0.0, 400.0, 400.0);
/// The first control lies below the title, the second one row further down.
const FIRST_ROW: f32 = 58.0 + 16.0;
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
    let mut ui = new_ui();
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
                bend: 1.0,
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
    // The track starts at 18 + 42 % of the 364 points between the paddings, and is 37 % long.
    let (start, length) = (170.88, 134.68);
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
    assert!(play(&[click[0], click[1], click[1]]).sound);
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
    let mut ui = Ui::new(&device, &pictures()).unwrap();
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
            color: [1.0; 4],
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
    let (start, length) = (170.88, 134.68);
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
    let mut ui = new_ui();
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
    // 30 rows of 32 points, of which 328.5 are visible.
    let last = click(-1e5);
    assert_eq!(last, Some(20));
    assert_eq!(click(-500.0), last, "nothing is below the end");
    assert_eq!(click(ROW), Some(19), "going back works at once");
}

#[test]
fn buttons_report_which_one_was_clicked() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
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
    let mut ui = new_ui();
    let mut chosen = 0;
    let mut show = |input| {
        let mut clicked = None;
        ui.begin(input, 1.0, 0.1);
        ui.panel("", "", AREA, |ui| {
            for i in 0..2 {
                let (picture, is_clicked) = ui.item("Name", "5 m", false);
                assert_eq!((picture.x, picture.width), (18.0, 13.5));
                if is_clicked {
                    clicked = Some(i);
                }
            }
            ui.pictures(&[WHITE; 5], 4, &mut chosen);
        });
        (clicked, chosen)
    };
    let press_at = |x: f32, y: f32| Input {
        cursor: [x, y],
        pressed: true,
        ..Input::default()
    };
    // Two entries of 38 points below the title, and then pictures of about 93 points.
    let start = 58.0;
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
    let mut ui = new_ui();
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

#[test]
fn outlines_follow_the_steps_of_corners() {
    let size = (40, 40);
    let pixels = draw(size, 2.0, |ui| {
        let fill = Fill {
            color: [0.4, 0.0, 0.0, 1.0],
            radius: 6.0,
            border: [1.0; 4],
            border_width: theme::BLOCK,
            ..Fill::default()
        };
        ui.painter.rect(Rect::new(0.0, 0.0, 20.0, 20.0), fill);
    });
    // From every side, the first thing that is there is the outline.
    for line in 0..size.0 {
        let row = (0..size.0).map(|x| pixels[line * size.0 + x]);
        let column = (0..size.1).map(|y| pixels[y * size.0 + line]);
        assert_eq!(row.clone().find(|p| *p > 0), Some(255), "row {line}");
        assert_eq!(row.rev().find(|p| *p > 0), Some(255), "row {line}");
        assert_eq!(column.clone().find(|p| *p > 0), Some(255), "column {line}");
        assert_eq!(column.rev().find(|p| *p > 0), Some(255), "column {line}");
    }
    assert_eq!(pixels[0], 0, "the corner is not cut");
}

#[test]
fn letters_do_not_bleed_into_each_other() {
    // At this scale, pixels of the font end within pixels on screen.
    let size = (60, 40);
    let pixels = draw(size, 2.2, |ui| {
        ui.painter
            .text("l", [5.0, 9.0], Style::Body, Align::Left, [1.0; 4]);
    });
    let right = (0..size.0).rfind(|x| (0..size.1).any(|y| pixels[y * size.0 + x] > 0));
    // It is two pixels of the font wide.
    let end = (5.0 + 2.0 * Style::Body.pixel()) * 2.2;
    assert!(right.is_some_and(|x| x as f32 <= end), "{right:?} {end}");
}

#[test]
fn text_is_shortened_to_the_room_there_is() {
    draw((1, 1), 1.0, |ui| {
        let long = "Bewegungsunschärfe";
        let width = ui.painter.measure(long, Style::Body);
        assert_eq!(ui.painter.shorten(long, Style::Body, width), long);
        let short = ui.painter.shorten(long, Style::Body, width * 0.5);
        assert!(short.ends_with('…') && long.starts_with(short.trim_end_matches('…')));
        assert!(ui.painter.measure(&short, Style::Body) <= width * 0.5);
    });
}

#[test]
fn tabs_with_pictures_are_chosen_with_the_mouse_and_the_keyboard() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut chosen = 0;
    let mut show = |ui: &mut Ui, input: Input| {
        ui.begin(input, 1.0, 0.01);
        ui.panel("Title", "", AREA, |ui| {
            let pages = ["A", "B", "C", "D"].map(|name| (name, WHITE));
            ui.picture_tabs(&pages, &mut chosen);
        });
        chosen
    };
    // Each one takes a quarter of the width between the paddings.
    assert_eq!(show(&mut ui, at(250.0, 0)), 0);
    assert_eq!(show(&mut ui, press(250.0, 0)), 2);
    let key = |move_focus, change| Input {
        move_focus,
        change,
        ..at(-9.0, 0)
    };
    show(&mut ui, key(0, 0));
    show(&mut ui, key(1, 0));
    assert_eq!(show(&mut ui, key(0, 1)), 3);
    assert_eq!(show(&mut ui, key(0, 1)), 3);
    assert_eq!(show(&mut ui, key(0, -1)), 2);
}

#[test]
fn pixels_of_pictures_are_equal_without_gaps_at_any_size_and_place() {
    let size = (160, 160);
    for tenths in 8..=40 {
        let scale = tenths as f32 / 10.0;
        // Starts that are on half a pixel are the hard ones.
        for start in [3.3, 4.5 / scale, 5.0, 7.25, 8.5 / scale] {
            for width in [18.0, 22.5, 27.0] {
                let pixels = draw(size, scale, |ui| {
                    let area = Rect::new(start, start, width, width);
                    ui.painter.picture(STRIPES, area, 1.0);
                });
                let what = format!("scale {scale}, start {start}, width {width}");
                let middle = ((start + width * 0.5) * scale) as usize;
                let row = &pixels[middle * size.0..(middle + 1) * size.0];
                let runs: Vec<&[u8]> = row.chunk_by(|a, b| a == b).collect();
                let runs: Vec<_> = runs.into_iter().filter(|run| run[0] > 0).collect();
                assert_eq!(runs.len(), 9, "{what}");
                assert!(runs.iter().all(|r| r.len() == runs[0].len()), "{what}");
                let column: Vec<u8> = (0..size.1).map(|y| pixels[y * size.0 + middle]).collect();
                let lit = column.iter().filter(|p| **p > 0).count();
                assert_eq!(lit, 9 * runs[0].len(), "{what}");
                let first = column.iter().position(|p| *p > 0).unwrap();
                assert!(column[first..first + lit].iter().all(|p| *p > 0), "{what}");
                // Never much smaller or larger than what was asked for.
                let share = lit as f32 / (width * scale);
                assert!((0.7..1.3).contains(&share), "{what}: {share}");
            }
        }
    }
}

#[test]
fn pictures_can_be_large_and_see_through() {
    // Half as many pixels on screen as in the picture, and as many.
    for side in [16, 32] {
        let size = (48, 48);
        let pixels = draw(size, 1.0, |ui| {
            let area = Rect::new(4.0, 4.0, side as f32, side as f32);
            ui.painter.picture(LARGE, area, 1.0);
        });
        for (i, pixel) in pixels.iter().enumerate() {
            let (x, y) = (i % size.0, i / size.0);
            let is_inside = [x, y].iter().all(|c| (4..4 + side).contains(c));
            let expected = match () {
                () if !is_inside => 0,
                () if x < 4 + side / 2 => 128,
                () => 255,
            };
            assert_eq!(*pixel, expected, "{x}, {y} at {side}");
        }
    }
}

#[test]
fn large_pictures_stay_in_their_place() {
    for width in 12..=64 {
        let size = (80, 80);
        let pixels = draw(size, 1.0, |ui| {
            let area = Rect::new(4.0, 4.0, width as f32, width as f32);
            ui.painter.picture(LARGE, area, 1.0);
        });
        let middle = 4 + width / 2;
        let row = pixels[middle * size.0..(middle + 1) * size.0].to_vec();
        let column: Vec<u8> = (0..size.1).map(|y| pixels[y * size.0 + middle]).collect();
        for (line, what) in [(row, "row"), (column, "column")] {
            let share = line.iter().filter(|p| **p > 0).count() as f32 / width as f32;
            assert!((0.6..1.3).contains(&share), "{width}, {what}: {share}");
            let first = line.iter().position(|p| *p > 0).unwrap();
            let last = line.iter().rposition(|p| *p > 0).unwrap();
            let center = (first + last + 1) as f32 * 0.5;
            let expected = 4.0 + width as f32 * 0.5;
            assert!(
                (center - expected).abs() <= 1.0,
                "{width}, {what}: {center}"
            );
        }
    }
}

#[test]
fn choices_with_pictures_are_changed_by_clicks_on_them_and_reset() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut chosen = 0;
    let mut show = |input: Input| {
        ui.begin(input, 1.0, 0.01);
        ui.panel("Title", "", AREA, |ui| {
            let options = ["A", "B", "C", "D"].map(|name| (name, WHITE));
            ui.picture_choice("View", &options, &mut chosen, 1);
        });
        chosen
    };
    show(at(250.0, 1));
    assert_eq!(show(press(250.0, 1)), 2);
    show(at(250.0, 0));
    // The label is not one of them.
    assert_eq!(show(press(20.0, 0)), 2);
    show(at(250.0, 0));
    let reset = Input {
        reset_pressed: true,
        ..at(250.0, 0)
    };
    assert_eq!(show(reset), 1);
}

#[test]
fn tiny_text_keeps_all_of_its_strokes() {
    // Pixels of the font are smaller than those on screen here. What is drawn has to be as much as
    // the area that the letters cover.
    let covered = |scale: f32| {
        let size = (120, 30);
        let pixels = draw(size, scale, |ui| {
            let at = [4.0, 12.0];
            ui.painter
                .text("Wolkig 100 m", at, Style::Small, Align::Left, [1.0; 4]);
        });
        let sum: f32 = pixels.iter().map(|p| f32::from(*p) / 255.0).sum();
        sum / (scale * scale)
    };
    let whole = covered(1.0);
    for scale in [0.8, 0.9, 1.3] {
        let share = covered(scale) / whole;
        assert!((0.97..1.03).contains(&share), "{scale}: {share}");
    }
}

#[test]
fn boards_of_a_signpost_are_clicked_even_with_little_room() {
    let _pool = AutoreleasePool::new();
    let entry = |label, is_back| Entry {
        label,
        picture: WHITE,
        is_back,
    };
    for height in [400.0, 200.0] {
        let mut ui = new_ui();
        let mut show = |y: f32, pressed| {
            let input = Input {
                cursor: [200.0, y],
                pressed,
                ..Input::default()
            };
            ui.begin(input, 1.0, 0.1);
            let entries = [
                entry("Play", false),
                entry("Map", false),
                entry("Quit", true),
            ];
            ui.signpost(Rect::new(50.0, 0.0, 300.0, height), height, &entries)
        };
        let mut hits: Vec<usize> = Vec::new();
        for y in (0..height as i32).step_by(4) {
            assert_eq!(show(y as f32, false), None);
            hits.extend(show(y as f32, true));
        }
        hits.dedup();
        assert_eq!(hits, [0, 1, 2], "{height}");
    }
}

#[test]
fn the_foot_of_a_panel_stays_in_place_and_can_be_clicked() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut switches = [false; 30];
    let mut show = |y: f32, pressed| {
        let input = Input {
            cursor: [380.0, y],
            pressed,
            ..Input::default()
        };
        ui.begin(input, 1.0, 0.1);
        let mut is_done = false;
        let contents = |ui: &mut Ui| {
            for on in &mut switches {
                ui.switch("", on, false);
            }
        };
        ui.panel_with_foot("", "", AREA, contents, 50.0, |ui| {
            is_done = ui.button("Done");
        });
        (is_done, switches.contains(&true))
    };
    let y = 400.0 - 13.5 - 25.0;
    assert_eq!(show(y, false), (false, false));
    // Switches that are scrolled out of sight lie below, and must not notice.
    assert_eq!(show(y, true), (true, false));
}

#[test]
fn the_look_follows_the_place_slowly() {
    draw((1, 1), 1.0, |ui| {
        let snow = Materials {
            turf: [1.0; 3],
            ..Materials::default()
        };
        let lava = Materials {
            turf: [1.0, 0.0, 0.0],
            ..Materials::default()
        };
        let green = |ui: &Ui| ui.theme.turf.color[1];
        ui.build_from(snow, &[]);
        assert_eq!(green(ui), 1.0, "the first one is there at once");
        ui.build_from(lava, &[]);
        ui.begin(Input::default(), 1.0, 0.1);
        assert!((0.5..0.99).contains(&green(ui)));
        for _ in 0..100 {
            ui.begin(Input::default(), 1.0, 0.1);
        }
        assert!(green(ui) < 0.01);
    });
}

#[test]
fn plants_stand_on_panels() {
    let lit_above = |plants: &[Plant]| {
        let pixels = draw((200, 100), 1.0, |ui| {
            ui.build_from(Materials::default(), plants);
            ui.land(Rect::new(10.0, 50.0, 180.0, 40.0), 1.0);
        });
        // Turf begins a little above the panel.
        pixels[..200 * 46].iter().filter(|p| **p > 0).count()
    };
    assert_eq!(lit_above(&[]), 0);
    let plant = Plant {
        picture: WHITE,
        share: 0.1,
    };
    assert!(lit_above(&[plant]) > 50);
}

#[test]
fn bars_are_drawn_in_one_go() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut values = [1.0; 8];
    // The bars start at 42 % of the 364 points between the paddings, and fill a row of 66 points.
    let bar = |i: f32| 18.0 + 0.42 * 364.0 + 3.0 + (0.58 * 364.0 - 6.0) / 8.0 * (i + 0.5);
    let mut show = |cursor, pressed, reset_pressed| {
        let input = Input {
            cursor,
            pressed,
            reset_pressed,
            ..Input::default()
        };
        ui.begin(input, 1.0, 0.01);
        ui.panel("Title", "", AREA, |ui| {
            ui.bars("Size", &mut values, 2.0, 1.0)
        });
        values
    };
    let (middle, bottom) = (58.0 + 33.0, 58.0 + 64.0);
    show([bar(1.0), middle], false, false);
    assert_eq!(show([bar(1.0), bottom], true, false)[..3], [1.0, 0.0, 1.0]);
    // A quick stroke leaves out none on the way.
    let drawn = show([bar(5.0), middle], true, false);
    assert_eq!(drawn, [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
    assert_eq!(show([bar(7.0), 0.0], true, false)[5..], [2.0, 2.0, 2.0]);
    show([bar(0.0), middle], false, false);
    assert_eq!(show([bar(0.0), middle], false, true), [1.0; 8]);
}

#[test]
fn bent_sliders_reach_small_and_large_numbers() {
    let _pool = AutoreleasePool::new();
    let slide = |share: f32, change: i32, start: f32| {
        let mut ui = new_ui();
        let mut value = start;
        let away = Input::default();
        let cursor = [170.88 + 134.68 * share, FIRST_ROW];
        let inputs = if change == 0 {
            [
                away,
                Input { cursor, ..away },
                Input {
                    cursor,
                    pressed: true,
                    ..away
                },
            ]
        } else {
            [
                away,
                Input {
                    move_focus: 1,
                    ..away
                },
                Input { change, ..away },
            ]
        };
        for input in inputs {
            ui.begin(input, 1.0, 0.01);
            ui.panel("Title", "", AREA, |ui| {
                let slider = Slider {
                    label: "Many",
                    text: "",
                    range: (0.0, 100_000.0),
                    step: 1.0,
                    default: 0.0,
                    bend: 5.0,
                };
                ui.slider(&slider, &mut value);
            });
        }
        value
    };
    assert_eq!(slide(1.0, 0, 0.0), 100_000.0);
    assert_eq!(slide(0.5, 0, 0.0), 3100.0);
    assert_eq!(slide(0.12, 0, 0.0), 2.0);
    assert_eq!((slide(0.0, 1, 3100.0), slide(0.0, -1, 7.0)), (3200.0, 6.0));
}

#[test]
fn panels_scroll_on_their_own() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut tops = [0.0; 2];
    for (x, scroll) in [(100.0, 0.0), (100.0, -80.0), (100.0, 0.0), (500.0, 0.0)] {
        let input = Input {
            cursor: [x, 200.0],
            scroll,
            ..Input::default()
        };
        ui.begin(input, 1.0, 10.0);
        for (i, top) in tops.iter_mut().enumerate() {
            let area = Rect::new(420.0 * i as f32, 0.0, 400.0, 400.0);
            ui.panel("Title", "", area, |ui| {
                *top = ui.reserve(10.0).y;
                ui.space(1000.0);
            });
        }
    }
    assert_eq!(tops, [58.0 - 80.0, 58.0]);
}

#[test]
fn swatches_report_which_one_was_clicked() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let colors = [[1.0, 0.0, 0.0, 1.0]; 10];
    let mut clicked = None;
    for pressed in [false, true] {
        let input = Input {
            // The second one of the second row.
            cursor: [18.0 + 364.0 / 4.0 * 1.5, 58.0 + 3.0 + 45.0],
            pressed,
            ..Input::default()
        };
        ui.begin(input, 1.0, 0.01);
        ui.panel("Title", "", AREA, |ui| {
            clicked = ui.swatches(&colors, 4, None);
        });
    }
    assert_eq!(clicked, Some(5));
}
