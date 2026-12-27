use brick_core::png::Image;
use brick_gpu::{Commands, Device};
use brick_sys::AutoreleasePool;
use brick_ui::theme::{self, PX, ROW};
use brick_ui::{
    Align, Anchor, Bricks, Button, Card, Choice, Curve, Dropdown, Feedback, Field, Fill, Group,
    Input, Item, Pattern, Picture, Rect, Scroll, Size, Slider, Slot, Space, Swatch, Text, Toggle,
    Ui, View, gallery,
};

const WINDOW: [f32; 2] = [400.0, 400.0];

fn pictures() -> Vec<Image> {
    let white = Image {
        width: 9,
        pixels: vec![[255; 4]; 81],
    };
    vec![white]
}

fn new_ui() -> Ui {
    let device = Device::system_default().expect("no Metal device");
    Ui::new(&device, &pictures()).unwrap()
}

fn at(x: f32, y: f32) -> Input {
    Input {
        cursor: [x, y],
        ..Input::default()
    }
}

fn press(x: f32, y: f32) -> Input {
    Input {
        pressed: true,
        ..at(x, y)
    }
}

/// The middle of a row, if all of them are controls with a name.
fn row(i: usize) -> f32 {
    ROW * (i as f32 + 0.5)
}

fn key(move_focus: i32, change: i32) -> Input {
    Input {
        move_focus,
        change,
        ..at(-9.0, -9.0)
    }
}

const ACTIVATE: Input = Input {
    activate: true,
    cursor: [-9.0; 2],
    pressed: false,
    reset_pressed: false,
    scroll: 0.0,
    move_focus: 0,
    change: 0,
    reset: false,
};

/// Shows something in the whole window, once for every input.
fn play(inputs: &[Input], mut contents: impl FnMut(&mut Ui)) {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    for input in inputs {
        frame(&mut ui, *input, &mut contents);
    }
}

fn frame(ui: &mut Ui, input: Input, contents: impl FnOnce(&mut Ui)) {
    ui.begin(input, WINDOW, 2.0, 0.01);
    let area = Rect::new(0.0, 0.0, WINDOW[0], WINDOW[1]);
    View::column().gap(0.0).at(area).show(ui, contents);
}

/// Values that the controls below change.
#[derive(Clone, Debug, PartialEq)]
struct Values {
    volume: f32,
    sound: bool,
    quality: usize,
    view: usize,
}

const START: Values = Values {
    volume: 5.0,
    sound: false,
    quality: 0,
    view: 0,
};

fn controls(ui: &mut Ui, values: &mut Values) {
    Slider::new("Volume", &mut values.volume, (0.0, 10.0))
        .step(0.5)
        .usual(2.0)
        .show(ui);
    Toggle::new("Sound", &mut values.sound).usual(true).show(ui);
    Choice::new("Quality", &["Low", "Mid", "High"], &mut values.quality)
        .usual(1)
        .show(ui);
    Dropdown::new("View", &["Normal", "Light", "Depth"], &mut values.view)
        .usual(2)
        .show(ui);
}

fn change(inputs: &[Input]) -> Values {
    let mut values = START;
    play(inputs, |ui| controls(ui, &mut values));
    values
}

/// Where the handle of a slider is for a share of its range, in a window of 400 points.
fn handle(share: f32) -> f32 {
    let (start, end) = (400.0 * 0.44, 400.0 - 46.0 * PX);
    start + 2.5 * PX + (end - start - 5.0 * PX) * share
}

const AWAY: Input = Input {
    cursor: [-9.0; 2],
    pressed: false,
    reset_pressed: false,
    scroll: 0.0,
    move_focus: 0,
    change: 0,
    reset: false,
    activate: false,
};

#[test]
fn sliders_follow_the_mouse() {
    assert_eq!(change(&[at(handle(0.9), row(0))]), START, "only hovering");
    // Once grabbed, the mouse may leave the row and the window.
    let grab = press(handle(0.5), row(0));
    let dragged = change(&[AWAY, grab, press(handle(0.7), row(5))]);
    assert_eq!((dragged.volume, dragged.sound), (7.0, false));
    // Clicking next to the handle moves it there.
    assert_eq!(change(&[AWAY, press(handle(0.8), row(0))]).volume, 8.0);
    // Pressing elsewhere and moving over the slider does not grab it.
    assert_eq!(change(&[AWAY, press(0.0, row(9)), grab]), START);
    // Clicking on the name does not either.
    assert_eq!(change(&[AWAY, press(20.0, row(0))]), START);
}

#[test]
fn handles_stay_put_when_grabbed_and_at_the_ends() {
    // Grab it five points off its middle.
    let grabbed = press(handle(0.5) + 5.0, row(0));
    assert_eq!(change(&[AWAY, grabbed]), START);
    let dragged = press(handle(0.7) + 5.0, row(0));
    assert_eq!(change(&[AWAY, grabbed, dragged]).volume, 7.0);
    for (x, end) in [(9000.0, 10.0), (-9000.0, 0.0)] {
        let (beyond, further) = (press(x, row(0)), press(x * 1.1, row(0)));
        let path = [AWAY, grabbed, beyond, further, beyond, at(x, row(0))];
        assert_eq!(change(&path).volume, end);
    }
}

#[test]
fn a_movement_is_answered_once_and_not_at_every_step() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut values = START;
    let mut answers = |inputs: &[Input]| -> Vec<bool> {
        let mut answer = |input: &Input| {
            frame(&mut ui, *input, |ui| controls(ui, &mut values));
            ui.take_feedback() == Some(Feedback::Moved)
        };
        inputs.iter().map(&mut answer).collect()
    };
    let drag = |share| press(handle(share), row(0));
    let let_go = at(handle(0.9), row(0));
    let dragged = [AWAY, drag(0.5), drag(0.6), drag(0.9), let_go, let_go];
    let expected = [false, false, false, false, true, false];
    assert_eq!(answers(&dragged), expected);
    // Nothing was moved.
    assert_eq!(answers(&[drag(0.9), let_go]), [false; 2]);
    // An arrow key that is held, and then again after a while. A frame takes 0.01 seconds.
    let step = key(0, -1);
    assert_eq!(
        answers(&[key(1, 0), step, step, step]),
        [false, true, false, false]
    );
    assert_eq!(answers(&[AWAY; 50]), [false; 50]);
    assert_eq!(answers(&[step]), [true]);
}

#[test]
fn bent_sliders_reach_small_and_large_numbers() {
    let slide = |inputs: &[Input], start: f32| {
        let mut value = start;
        play(inputs, |ui| {
            Slider::new("Many", &mut value, (0.0, 100_000.0))
                .step(1.0)
                .bend(5.0)
                .show(ui);
        });
        value
    };
    let click = |share: f32| [AWAY, press(handle(share), row(0))];
    assert_eq!(slide(&click(1.0), 0.0), 100_000.0);
    assert_eq!(slide(&click(0.5), 0.0), 3100.0);
    assert_eq!(slide(&click(0.12), 0.0), 2.0);
    let step = |change| [AWAY, key(1, 0), key(0, change)];
    assert_eq!(
        (slide(&step(1), 3100.0), slide(&step(-1), 7.0)),
        (3200.0, 6.0)
    );
}

#[test]
fn clicks_count_once() {
    let click = [at(380.0, row(1)), press(380.0, row(1))];
    assert!(change(&click).sound);
    assert!(change(&[click[0], click[1], click[1]]).sound);
    assert!(!change(&[click[0], click[1], click[0], click[1]]).sound);
    assert_eq!(change(&[AWAY, press(380.0, row(2))]).quality, 2);
    assert_eq!(change(&[AWAY, press(20.0, row(2))]).quality, 0, "its name");
}

#[test]
fn a_right_click_restores_the_usual_value() {
    let reset = |i| {
        let input = Input {
            reset_pressed: true,
            ..at(200.0, row(i))
        };
        change(&[at(200.0, row(i)), input])
    };
    assert_eq!(reset(0).volume, 2.0);
    assert!(reset(1).sound);
    assert_eq!(reset(2).quality, 1);
    assert_eq!(reset(3).view, 2);
}

#[test]
fn the_keyboard_reaches_everything() {
    let (down, right) = (key(1, 0), key(0, 1));
    assert_eq!(
        change(&[AWAY, right]),
        START,
        "nothing is selected at first"
    );
    assert_eq!(change(&[AWAY, down, right, right]).volume, 6.0);
    assert!(change(&[AWAY, down, down, right]).sound);
    assert_eq!(change(&[AWAY, down, down, down, right]).quality, 1);
    assert_eq!(change(&[AWAY, down, down, down, down, right]).view, 1);
    // Past the last control comes the first one.
    assert_eq!(change(&[AWAY, key(-1, 0), right]).view, 1);
    let round = [AWAY, down, down, down, down, down, right];
    assert_eq!(change(&round).volume, 5.5);
}

#[test]
fn lists_of_dropdowns_open_and_close() {
    let button = press(300.0, row(3));
    let up = at(300.0, row(3));
    let entry = |i: f32| row(3) + (9.5 + 1.0 + 3.0 + 19.0 * (i + 0.5)) * PX;
    // One click opens the list, the next one chooses.
    let choose = |i| {
        [
            AWAY,
            button,
            up,
            at(300.0, entry(i)),
            press(300.0, entry(i)),
        ]
    };
    assert_eq!(change(&choose(1.0)).view, 1);
    assert_eq!(change(&choose(2.0)).view, 2);
    assert_eq!(change(&choose(2.0)[..4]).view, 0, "not without a click");
    // What lies around the list does not notice the click that closes it.
    let next_to_it = [AWAY, button, up, press(380.0, row(1)), at(380.0, row(1))];
    assert_eq!(change(&next_to_it), START);
    let mut again = next_to_it.to_vec();
    again.push(press(380.0, row(1)));
    assert!(change(&again).sound, "it is closed");
    // With the keyboard, the arrows move within the list while it is open.
    let down = key(1, 0);
    let keys = [
        AWAY, down, down, down, down, ACTIVATE, down, down, ACTIVATE, AWAY,
    ];
    assert_eq!(change(&keys).view, 2);
}

#[test]
fn an_open_list_can_be_closed_and_never_outlives_its_button() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut view = 0;
    let mut show = |ui: &mut Ui, input, is_there: bool| {
        frame(ui, input, |ui| {
            if is_there {
                Dropdown::new("View", &["A", "B"], &mut view).show(ui);
            }
        });
    };
    show(&mut ui, AWAY, true);
    assert!(!ui.close_popup());
    show(&mut ui, press(300.0, row(0)), true);
    assert!(ui.close_popup() && !ui.close_popup());
    show(&mut ui, AWAY, true);
    show(&mut ui, press(300.0, row(0)), true);
    show(&mut ui, AWAY, false);
    show(&mut ui, AWAY, false);
    assert!(!ui.close_popup());
}

#[test]
fn choices_without_room_become_dropdowns() {
    let options = ["Path tracing", "Ray tracing", "Something simple", "Off"];
    let mut chosen = 0;
    play(&[AWAY, press(390.0, row(0)), AWAY], |ui| {
        Choice::new("Light", &options, &mut chosen).show(ui);
    });
    assert_eq!(chosen, 0, "the click only opened a list");
    play(&[AWAY, press(390.0, row(0))], |ui| {
        Choice::new("Light", &options[2..], &mut chosen).show(ui);
    });
    assert_eq!(chosen, 1);
}

#[test]
fn buttons_are_pressed_when_the_mouse_is_let_go() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut show = |input| {
        let mut pressed = [false; 3];
        frame(&mut ui, input, |ui| {
            View::grid(3).show(ui, |ui| {
                pressed[0] = Button::new("A").show(ui);
                pressed[1] = Button::new("B").primary().show(ui);
                pressed[2] = Button::new("C").disabled(true).show(ui);
            });
        });
        (pressed, ui.take_feedback())
    };
    let nothing = ([false; 3], None);
    assert_eq!(show(at(50.0, 15.0)), nothing);
    assert_eq!(show(press(50.0, 15.0)), nothing);
    let first = ([true, false, false], Some(Feedback::Pressed));
    assert_eq!(show(at(50.0, 15.0)), first);
    assert_eq!(show(at(50.0, 15.0)), nothing, "only once");
    // Whoever changes their mind moves away first.
    show(press(50.0, 15.0));
    assert_eq!(show(at(200.0, 15.0)), nothing);
    show(press(390.0, 15.0));
    assert_eq!(show(at(390.0, 15.0)), nothing, "it is disabled");
    show(key(1, 0));
    show(key(1, 0));
    let second = ([false, true, false], Some(Feedback::Pressed));
    assert_eq!(show(ACTIVATE), second);
}

#[test]
fn lists_slots_and_colors_report_what_was_clicked() {
    let mut clicked = Vec::new();
    let columns = 400.0 / 4.0;
    let first = 2.0 * Item::HEIGHT;
    let second = first + Slot::SIDE;
    let inputs = [
        at(20.0, 5.0),
        press(20.0, Item::HEIGHT + 5.0),
        AWAY,
        press(columns * 2.5, first + 5.0),
        AWAY,
        press(columns * 0.5, second + 5.0),
        AWAY,
        press(columns * 1.5, second + Slot::SIDE + 5.0),
        AWAY,
    ];
    play(&inputs, |ui| {
        for i in 0..2 {
            if Item::new("Name").detail("5 m").show(ui) {
                clicked.push(("item", i));
            }
        }
        View::grid(4).gap(0.0).show(ui, |ui| {
            for i in 0..5 {
                if Slot::new().icon(Picture(0)).count(i).show(ui) {
                    clicked.push(("slot", i));
                }
            }
        });
        View::grid(4).gap(0.0).show(ui, |ui| {
            for i in 0..4 {
                if Swatch::new([1.0; 4]).show(ui) {
                    clicked.push(("color", i));
                }
            }
        });
    });
    let expected = [("item", 1), ("slot", 2), ("slot", 4), ("color", 1)];
    assert_eq!(clicked, expected);
}

#[test]
fn fields_are_clicked_but_keep_their_text() {
    let mut clicks = 0;
    let there = press(50.0, 10.0);
    play(&[AWAY, there, there, AWAY], |ui| {
        clicks += usize::from(Field::new("Text").editing(true).show(ui));
    });
    assert_eq!(clicks, 1);
}

#[test]
fn curves_are_drawn_in_one_go() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut values = [1.0; 8];
    let left = 400.0 * 0.44 + 2.0 * PX;
    let bar = |i: f32| left + (400.0 - 2.0 * PX - left) / 8.0 * (i + 0.5);
    let mut show = |input| {
        frame(&mut ui, input, |ui| {
            Curve::new("Size", &mut values, 2.0).usual(1.0).show(ui);
        });
        values
    };
    let (middle, bottom) = (24.0 * PX, 47.0 * PX);
    show(at(bar(1.0), middle));
    assert_eq!(show(press(bar(1.0), bottom))[..3], [1.0, 0.0, 1.0]);
    // A quick stroke leaves out none on the way.
    assert_eq!(show(press(bar(5.0), middle)), [1.0; 8]);
    assert_eq!(show(press(bar(7.0), 0.0))[5..], [2.0; 3]);
    show(at(bar(0.0), middle));
    let reset = Input {
        reset_pressed: true,
        ..at(bar(0.0), middle)
    };
    assert_eq!(show(reset), [1.0; 8]);
}

#[test]
fn tabs_are_chosen_with_the_mouse_and_the_keyboard() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let pages = ["Eins", "Zwei", "Drei", "Vier"];
    // The first two, and room after each of them.
    let before = pages[..2]
        .iter()
        .map(|name| ui.painter.measure(name, Size::Body) + 16.0 * PX);
    let third = theme::PADDING + before.sum::<f32>() + 5.0;
    let mut page = 0;
    let mut show = |input| {
        frame(&mut ui, input, |ui| {
            Card::new("Title")
                .tabs(&pages, &mut page)
                .show(ui, |ui| Text::new("Page").show(ui));
        });
        page
    };
    let tabs = 42.0 * PX;
    assert_eq!(show(at(third, tabs)), 0);
    assert_eq!(show(press(third, tabs)), 2);
    show(AWAY);
    assert_eq!(show(press(390.0, tabs)), 2, "there is nothing at the end");
    show(AWAY);
    show(key(1, 0));
    assert_eq!(show(key(0, 1)), 3);
    assert_eq!(show(key(0, 1)), 3);
    assert_eq!(show(key(0, -1)), 2);
}

/// Scrolls a part with 30 switches. Which one a click on a fixed point hits shows how far it went.
#[test]
fn scrolling_stops_at_the_ends_without_jumping() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut switches = [false; 30];
    let mut step = |scroll: f32, pressed: bool| {
        let input = Input {
            scroll,
            pressed,
            ..at(200.0, 10.0)
        };
        let before = switches;
        ui.begin(input, WINDOW, 1.0, 0.1);
        let area = Rect::new(0.0, 0.0, 400.0, 400.0);
        View::column().at(area).show(&mut ui, |ui| {
            Scroll::new().gap(0.0).show(ui, |ui| {
                for on in &mut switches {
                    Toggle::new("", on).show(ui);
                }
            });
        });
        (0..30).find(|i| switches[*i] != before[*i])
    };
    let mut click = |scroll| {
        step(scroll, false);
        // Let the movement settle.
        (0..20).for_each(|_| _ = step(0.0, false));
        let hit = step(0.0, true);
        step(0.0, false);
        hit
    };
    assert_eq!(click(0.0), Some(0));
    assert_eq!(click(50.0), Some(0), "nothing is above the start");
    assert_eq!(click(-ROW * 3.0), Some(3));
    // Of 30 rows, 400 points are visible.
    let end = ((30.0 * ROW - 400.0 + 10.0) / ROW) as usize;
    let last = click(-1e5);
    assert_eq!(last, Some(end));
    assert_eq!(click(-500.0), last, "nothing is below the end");
    assert_eq!(click(ROW), Some(end - 1), "going back works at once");
}

#[test]
fn parts_scroll_on_their_own_and_with_their_bar() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut tops = [0.0; 2];
    let mut show = |input| {
        for _ in 0..2 {
            ui.begin(input, [820.0, 400.0], 1.0, 10.0);
            for (i, top) in tops.iter_mut().enumerate() {
                let area = Rect::new(410.0 * i as f32, 0.0, 400.0, 400.0);
                View::column().at(area).show(&mut ui, |ui| {
                    Scroll::new().show(ui, |ui| *top = ui.reserve(1000.0).y);
                });
            }
        }
        tops
    };
    show(at(100.0, 200.0));
    let wheel = Input {
        scroll: -40.0,
        ..at(100.0, 200.0)
    };
    // It is shown twice.
    assert_eq!(show(wheel), [-80.0, 0.0]);
    assert_eq!(show(at(500.0, 200.0)), [-80.0, 0.0]);
    // Pulling the bar of the other one down as far as it goes.
    show(press(808.0, 10.0));
    assert_eq!(show(press(808.0, 9000.0)), [-80.0, -600.0]);
}

#[test]
fn what_follows_a_scrolled_part_stays_in_place() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut switches = [false; 30];
    let mut show = |input| {
        let mut is_done = false;
        ui.begin(input, WINDOW, 1.0, 0.1);
        let area = Rect::new(0.0, 0.0, 400.0, 400.0);
        Card::new("Title").at(area).show(&mut ui, |ui| {
            Scroll::new().show(ui, |ui| {
                for on in &mut switches {
                    Toggle::new("", on).show(ui);
                }
            });
            is_done = Button::new("Done").show(ui);
        });
        (is_done, switches.contains(&true))
    };
    let button = 400.0 - theme::PADDING - 3.0 * PX - 10.0;
    (0..3).for_each(|_| _ = show(at(200.0, button)));
    // Switches that are scrolled out of sight lie below, and must not notice.
    assert_eq!(show(press(200.0, button)), (false, false));
    assert_eq!(show(at(200.0, button)), (true, false));
}

#[test]
fn cards_grow_with_what_is_in_them_up_to_a_limit() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut height = |rows: usize| {
        for _ in 0..3 {
            ui.begin(AWAY, WINDOW, 1.0, 0.1);
            let card = Card::new("Title").width(200.0).at_most(300.0);
            card.anchor(Anchor::Center, 10.0).show(&mut ui, |ui| {
                Scroll::new().gap(0.0).show(ui, |ui| {
                    (0..rows).for_each(|_| _ = Item::new("Name").show(ui));
                });
            });
        }
        let area = ui.last_area();
        assert_eq!(area.middle(), [200.0, 200.0]);
        area.height
    };
    let one = height(1);
    assert_eq!(height(3), one + 2.0 * Item::HEIGHT);
    assert_eq!(height(50), 300.0);
    assert_eq!(height(1), one, "and shrink again");
}

#[test]
fn rows_and_grids_divide_their_room() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    for _ in 0..2 {
        frame(&mut ui, AWAY, |ui| {
            let mut areas = Vec::new();
            View::row().gap(10.0).show(ui, |ui| {
                areas.push(ui.reserve_area([50.0, 20.0]));
                Space::fill(ui);
                areas.push(ui.reserve_area([30.0, 40.0]));
            });
            assert_eq!(areas[0].x, 0.0);
            if areas[1].x != 60.0 {
                // In the first frame, only what is drawn is moved.
                assert_eq!(areas[1].right(), 400.0);
                assert_eq!(areas[0].middle()[1], areas[1].middle()[1]);
            }
            let mut areas = Vec::new();
            View::grid(3).gap(8.0).show(ui, |ui| {
                (0..4).for_each(|_| areas.push(ui.reserve(10.0)));
            });
            let width = (400.0 - 16.0) / 3.0;
            assert_eq!(areas[1], Rect::new(width + 8.0, 40.0, width, 10.0));
            assert_eq!(areas[3], Rect::new(0.0, 58.0, width, 10.0));
        });
    }
}

/// Draws on a black image, and returns the brightness of every pixel in the first and in a later
/// frame.
fn draw_twice(size: (usize, usize), scale: f32, mut paint: impl FnMut(&mut Ui)) -> [Vec<u8>; 2] {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let mut ui = Ui::new(&device, &pictures()).unwrap();
    let mut shown = |frames: usize| {
        let points = [size.0, size.1].map(|side| side as f32 / scale);
        for _ in 0..frames {
            ui.begin(AWAY, points, scale, 0.0);
            paint(&mut ui);
        }
        let image = device.new_readable_texture(size.0, size.1);
        let mut commands: Commands = device.new_queue().new_commands();
        ui.render(&mut commands, &image);
        commands.commit().wait().unwrap();
        image.read().iter().map(|pixel| pixel[0]).collect()
    };
    [shown(1), shown(3)]
}

fn draw(size: (usize, usize), scale: f32, paint: impl FnMut(&mut Ui)) -> Vec<u8> {
    let [_, later] = draw_twice(size, scale, paint);
    later
}

#[test]
fn everything_is_in_its_place_from_the_first_frame_on() {
    let size = (300, 200);
    let [first, later] = draw_twice(size, 1.0, |ui| {
        let view = View::column().align(Align::Center).surface(theme::GLASS);
        view.pad(7.0)
            .anchor(Anchor::BottomRight, 9.0)
            .show(ui, |ui| {
                Text::new("A title").size(Size::Large).show(ui);
                View::row().gap(5.0).fit().show(ui, |ui| {
                    Button::new("Small").small().fit().show(ui);
                    Text::new("next to it").show(ui);
                });
            });
        let row = View::row().at(Rect::new(0.0, 0.0, 300.0, 0.0));
        row.show(ui, |ui| {
            Text::new("Left").show(ui);
            Space::fill(ui);
            Text::new("Right").size(Size::Large).show(ui);
        });
    });
    // Moving what is drawn already may be off by a pixel, but not by more.
    let edges = |pixels: &[u8]| {
        let lit = pixels.iter().enumerate().filter(|(_, p)| **p > 200);
        let lit: Vec<_> = lit.map(|(i, _)| [i % size.0, i / size.0]).collect();
        [0, 1].map(|a| {
            let along = lit.iter().map(|at| at[a]);
            [along.clone().min().unwrap(), along.max().unwrap()]
        })
    };
    let parts = |pixels: &[u8]| {
        let (above, below) = pixels.split_at(size.0 * size.1 / 2);
        [edges(above), edges(below)].concat().concat()
    };
    for (a, b) in parts(&first).into_iter().zip(parts(&later)) {
        assert!(a.abs_diff(b) <= 1, "{a} {b}");
    }
}

#[test]
fn what_depends_on_unknown_sizes_is_hidden_for_one_frame() {
    let [first, later] = draw_twice((300, 200), 1.0, |ui| {
        let card = Card::new("Title").at(Rect::new(0.0, 0.0, 300.0, 200.0));
        card.show(ui, |ui| {
            Scroll::new().show(ui, |ui| Text::new("Text").show(ui));
            Button::new("Below").show(ui);
        });
    });
    assert!(first.iter().all(|p| *p == 0));
    assert!(later.iter().any(|p| *p > 200));
}

#[test]
fn text_is_drawn_where_it_should_be() {
    for scale in [1.0, 2.0] {
        let size = (160 * scale as usize, 40 * scale as usize);
        let pixels = draw(size, scale, |ui| {
            let width = ui.painter.measure("Höhe ß", Size::Large);
            assert!((60.0..120.0).contains(&width), "{width}");
            let white = [1.0; 4];
            ui.painter
                .text("Höhe ß", [80.0, 20.0], Size::Large, Align::Center, white);
        });
        let lit = |x: usize, y: usize| pixels[y * size.0 + x] > 128;
        let columns: Vec<_> = (0..size.0)
            .filter(|x| (0..size.1).any(|y| lit(*x, y)))
            .collect();
        let rows: Vec<_> = (0..size.1)
            .filter(|y| (0..size.0).any(|x| lit(x, *y)))
            .collect();
        let middle = |lit: &[usize]| (lit[0] + lit[lit.len() - 1]) as f32 * 0.5 / scale;
        let (x, y) = (middle(&columns), middle(&rows));
        assert!((x - 80.0).abs() < 2.5, "{x}");
        assert!((y - 20.0).abs() < 3.0, "{y}");
    }
}

#[test]
fn digits_are_equally_wide_and_unknown_characters_visible() {
    draw((1, 1), 1.0, |ui| {
        let width = |text| ui.painter.measure(text, Size::Huge);
        assert_eq!(width("111"), width("888"));
        assert_eq!(width("漢"), width("?"));
        assert!(width(" ") > 0.0);
        // The small font only has capital letters.
        let small = |text| ui.painter.measure(text, Size::Small);
        assert_eq!(small("höhle"), small("HÖHLE"));
        assert_ne!(small("mmm"), small("???"));
    });
}

#[test]
fn text_fits_into_the_room_there_is() {
    draw((1, 1), 1.0, |ui| {
        let long = "Bewegungsunschärfe";
        let width = ui.painter.measure(long, Size::Body);
        assert_eq!(ui.painter.shorten(long, Size::Body, width), long);
        let short = ui.painter.shorten(long, Size::Body, width * 0.5);
        assert!(short.ends_with('…') && long.starts_with(short.trim_end_matches('…')));
        assert!(ui.painter.measure(&short, Size::Body) <= width * 0.5);

        let text = "Ein paar Worte\nund eine neue Zeile";
        let lines = ui.painter.wrap(text, Size::Body, 90.0);
        assert!(lines.len() > 2, "{lines:?}");
        assert!(lines.contains(&"und eine neue".into()), "{lines:?}");
        assert_eq!(lines.join(" "), text.replace('\n', " "));
        for line in &lines {
            assert!(ui.painter.measure(line, Size::Body) <= 90.0, "{line}");
        }
        assert_eq!(ui.painter.wrap(long, Size::Body, 10.0), [long]);
    });
}

#[test]
fn clipping_cuts_shapes_off() {
    let pixels = draw((20, 10), 1.0, |ui| {
        ui.painter.set_clip(Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        let bar = Rect::new(5.0, 0.0, 15.0, 10.0);
        ui.painter.rect(bar, Fill::plain([1.0; 4]));
    });
    let row: Vec<bool> = pixels[..20].iter().map(|p| *p > 0).collect();
    let expected: Vec<bool> = (0..20).map(|x| (5..10).contains(&x)).collect();
    assert_eq!(row, expected);
}

#[test]
fn outlines_follow_the_steps_of_corners() {
    let size = (60, 60);
    let pixels = draw(size, 2.0, |ui| {
        let fill = Fill {
            border: [1.0; 4],
            border_width: PX,
            ..Fill::round([0.4, 0.0, 0.0, 1.0], 4.0 * PX)
        };
        ui.painter.rect(Rect::new(0.0, 0.0, 30.0, 30.0), fill);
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
fn outlines_lie_over_the_filling_and_shades_fade_away() {
    let pixels = draw((60, 60), 2.0, |ui| {
        let fill = Fill {
            border: [1.0, 0.0, 0.0, 0.5],
            border_width: PX,
            ..Fill::plain([0.4, 0.0, 0.0, 1.0])
        };
        ui.painter.rect(Rect::new(0.0, 0.0, 30.0, 15.0), fill);
        let shade = Fill {
            pattern: Pattern::Fading,
            ..Fill::plain([1.0; 4])
        };
        ui.painter.rect(Rect::new(0.0, 15.0, 30.0, 15.0), shade);
    });
    let row = |y: usize| &pixels[y * 60..(y + 1) * 60];
    let runs = row(15).chunk_by(|a, b| a == b);
    let runs: Vec<_> = runs.map(|run| (run[0], run.len())).collect();
    // A pixel of the interface is three on screen.
    assert!(
        matches!(runs[..], [(178..=179, 3), (102, 54), (178..=179, 3)]),
        "{runs:?}"
    );
    assert_eq!(row(45)[0], 255);
    assert!(row(45).is_sorted_by(|a, b| a >= b) && row(45)[59] < 5);
}

/// A scale with which every pixel of the interface covers whole ones on screen.
#[test]
fn sharp_scales_are_close_and_keep_pixels_whole() {
    for tenths in 8..=40 {
        let wanted = tenths as f32 / 10.0;
        let scale = Ui::sharp_scale(wanted);
        let pixel = scale * PX;
        assert_eq!(pixel, pixel.round(), "{wanted}");
        assert!((scale - wanted).abs() <= 0.5 / PX + 1e-3, "{wanted}");
        // Then no pixel of a letter is only half lit.
        let pixels = draw((90, 60), scale, |ui| {
            let at = [4.0, 12.0];
            ui.painter
                .text("lM", at, Size::Body, Align::Left, [1.0, 0.0, 0.0, 1.0]);
        });
        let is_whole = |p: &u8| *p <= 1 || *p >= 254;
        assert!(pixels.iter().all(is_whole), "{wanted}");
    }
}

#[test]
fn letters_do_not_bleed_into_each_other() {
    // At this scale, pixels of the font end within pixels on screen.
    let size = (60, 40);
    let pixels = draw(size, 2.2, |ui| {
        ui.painter
            .text("l", [5.0, 9.0], Size::Body, Align::Left, [1.0; 4]);
    });
    let right = (0..size.0).rfind(|x| (0..size.1).any(|y| pixels[y * size.0 + x] > 0));
    // It is two pixels of the font wide.
    let end = (5.0 + 2.0 * PX) * 2.2;
    assert!(right.is_some_and(|x| x as f32 <= end), "{right:?} {end}");
}

#[test]
fn pictures_have_pixels_as_large_as_those_of_text() {
    for (is_large, count) in [(false, 9), (true, 18)] {
        let pixels = draw((90, 90), 2.0, |ui| {
            ui.painter.picture(Picture(0), [22.5, 22.5], is_large, 1.0);
        });
        let row = &pixels[45 * 90..46 * 90];
        let bright = row.iter().filter(|p| **p == 255).count();
        assert_eq!(bright, count * 3);
        // With an outline that is one of them wide.
        let start = row.iter().position(|p| *p == 255).unwrap();
        let ink = (theme::INK[0] * 255.0) as u8;
        assert_eq!(row[start - 3..start], [ink; 3]);
        assert_eq!(row[start - 4], 0);
    }
}

#[test]
fn words_of_bricks_know_how_large_they_are() {
    let mut area = [0.0; 2];
    let pixels = draw((300, 60), 1.0, |ui| {
        let word = Bricks::new("STORM").color([1.0; 4]).side(4.0 * PX);
        area = word.area(ui);
        word.show(ui);
    });
    let lit = pixels.iter().enumerate().filter(|(_, p)| **p > 0);
    let (columns, rows): (Vec<_>, Vec<_>) = lit.map(|(i, _)| (i % 300, i / 300)).unzip();
    let end = |along: Vec<usize>| (along.into_iter().max().unwrap() + 1) as f32;
    assert_eq!([end(columns), end(rows)], area);
}

#[test]
fn the_gallery_fits_into_every_window() {
    let _pool = AutoreleasePool::new();
    let mut ui = new_ui();
    let mut gallery = gallery::Gallery::default();
    for size in [[1400.0, 900.0], [640.0, 400.0], [200.0, 100.0], [1.0, 1.0]] {
        for input in [AWAY, key(1, 0), key(0, 1), ACTIVATE, press(100.0, 90.0)] {
            ui.begin(input, size, 1.0, 0.1);
            gallery.show(&mut ui);
        }
    }
}

#[test]
fn values_of_groups_with_the_same_names_are_apart() {
    let mut on = [false; 2];
    // The heading of a group has no place of its own here, as it is empty.
    let second = ROW + ROW * 0.5;
    play(&[AWAY, press(380.0, second)], |ui| {
        for on in &mut on {
            Group::new("").show(ui, |ui| Toggle::new("Sound", on).show(ui));
        }
    });
    assert_eq!(on, [false, true]);
}
