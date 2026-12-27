# The interface

`crates/brick-ui` draws everything that lies over the world: menus, the HUD, the map's signs. It is a
small library of components and knows nothing about the game. This page is for building screens with
it.

![All components](ui.jpg)

To see and try all of them: debug menu (Tab) → Welt → **UI-Bausteine**. Without the game:
`cargo run -p brick-ui --example gallery -- gallery.png`, with `LOOK=day` in front for the light
colors. The code of that screen is `crates/brick-ui/src/gallery.rs`, and good to copy from.

## How it works

The interface is built anew in every frame. A component is made with `new`, gets its properties one
after the other, and is there after `show`:

```rust
Text::new("Angekommen").size(Size::Large).color(theme::BRASS).show(ui);

if Button::new("Speichern").primary().show(ui) {
    save();
}

Slider::new("Lautstärke", &mut volume, (0.0, 1.0)).step(0.05).usual(0.8).text("80 %").show(ui);
```

- What can be pressed returns whether it was. What changes a value is given `&mut` to it.
- Containers take what is in them as a function: `Card::new("Ton").show(ui, |ui| { ... })`.
- Nothing has to be registered, named or cleaned up.

## Components

| Containers | Properties | |
|---|---|---|
| `View::column()`, `View::row()`, `View::grid(n)` | `gap`, `pad`, `pads`, `width`, `height`, `fit`, `align`, `surface`, `anchor`, `at` | Puts things below or next to each other. A grid begins a new row after `n` of them |
| `Card::new(title)` | `icon`, `hint`, `tabs`, `width`, `height`, `at_most`, `anchor`, `at` | A window with a title, and maybe pages |
| `Group::new(title)` | | Rows that belong together, on a card |
| `Scroll::new()` | `gap`, `name` | Takes the height that is left, and scrolls. What comes after it stays in place |
| `Space::show(points, ui)`, `Space::fill(ui)` | | Room between two things, or all that is left |

| To look at | Properties | |
|---|---|---|
| `Text::new(text)` | `size`, `bold`, `color`, `dim`, `align`, `wrap` | Sizes: `Small` (capitals), `Body`, `Bold`, `Large`, `Huge` |
| `Heading::new(text)` | | A title for what comes below |
| `Icon::new(picture)` | `large`, `opacity` | |
| `Fact::new(name, value)` | `size` | Two texts at the ends of a line |
| `Key::new(name)` | `action` | A key, and what it does |
| `Badge::new(text)` | `icon`, `size`, `at` | A short note over the world |
| `Progress::new(share)` | `color`, `width`, `height`, `steps` | Health, or how far something is |
| `Line::show(ui)` | | |
| `Bricks::new(word)` | `color`, `side` | A word with a brick for each pixel, for the name of the game |

| To press | Properties | |
|---|---|---|
| `Button::new(label)` | `icon`, `primary`, `danger`, `quiet`, `large`, `small`, `align`, `width`, `fit`, `disabled` | `quiet` is only text, for menus over the world |
| `Item::new(label)` | `detail`, `icon`, `color`, `chosen` | An entry of a list |
| `Slot::new()` | `icon`, `count`, `key`, `chosen` | A square of an inventory |
| `Swatch::new(color)` | `chosen` | A color |

| To change | Properties | |
|---|---|---|
| `Toggle::new(name, &mut bool)` | `usual`, `icon` | On or off |
| `Slider::new(name, &mut f32, range)` | `text`, `step`, `usual`, `bend` | |
| `Choice::new(name, options, &mut usize)` | `usual` | All options in sight. Becomes a dropdown without room for that |
| `Dropdown::new(name, options, &mut usize)` | `icons`, `usual` | |
| `Field::new(text)` | `editing`, `hint` | Text that can be changed |
| `Curve::new(name, &mut [f32], most)` | `usual` | Bars to draw with the mouse |

`usual` is what a right click brings back. Without a name (`""`), `Choice` and `Dropdown` take up the
whole width.

The mouse, the keyboard (arrows, Return, R for the usual value) and sounds work by themselves.

## Where things go

A `View` or `Card` goes to where it is written, or to a place in the window:

```rust
// In the middle at the bottom, 18 points from the edge.
View::row().gap(theme::GAP).anchor(Anchor::Bottom, theme::MARGIN).show(ui, |ui| {
    for i in 0..9 {
        if Slot::new().icon(hand[i].icon).count(hand[i].count).chosen(i == held).show(ui) {
            held = i;
        }
    }
});
```

`at(Rect)` takes an exact area. `ui.last_area()` tells where the last container ended up, for putting
something next to it.

In a row, things are as wide as they need to be. In a column, controls and buttons fill the width.

## The look

The world is colorful, so the interface is not: coal, stone and bone, flat, with thin lines in
between. Everything is in `theme.rs`: colors, sizes, and the surfaces that things lie on.

- **One accent.** `BRASS` marks what is chosen: a line below a tab or an option, or next to an entry.
  Nothing is filled with it. `RUST`, `MOSS` and `SLATE` are for things with a meaning, such as health.
  A `danger` button takes something away for good.
- **One light button.** `primary` is what most people want to do next. At most one is in sight.
- **Text before boxes.** The main menu and the pause menu are only text over the darkened world.
  Cards are for what needs room, such as settings. Titles are large, and headings small and dim.
- **No icons.** Names say what things are. Many components can show a picture with `icon`, and `Slot`
  is made for things that one carries, but no screen uses that at the moment.
- **One grid.** A pixel of a letter and of an outline are both `theme::PX` points wide. Sizes are
  multiples of it, as in `4.0 * PX`. Nothing is scaled: larger letters have more pixels, not larger
  ones. `Ui::sharp_scale` picks a scale at which these cover whole pixels of the screen.
- **Dark and light.** `ui.look` is `theme::NIGHT` or `theme::DAY`, and holds the colors of cards,
  buttons and so on. The player chooses with **Dunkle Menüs** in the settings, and dark is the
  default. Whatever is over the world while playing is the same in both.
- **Surfaces.** `ui.look.card` in menus, `GLASS` over the world. A surface knows which colors can be
  read on it, and components take them from there. So the same `Text` works on both.

## A component of one's own

`ui.reserve(height)` takes a line of the current container and returns where it is. `ui.painter` draws
there, and `ui.surface()` has the colors:

```rust
let area = ui.reserve(20.0 * PX);
ui.painter.rect(area, Fill::plain(theme::SLATE));
ui.painter.text("Hallo", area.middle(), Size::Body, Align::Center, theme::INK);
```

For one that is used more than once, add it to `brick-ui` next to the others, and show it in the
gallery.
