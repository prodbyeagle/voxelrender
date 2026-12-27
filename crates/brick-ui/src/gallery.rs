//! Every component with its properties, to look at and to try out.

use crate::layout::{Anchor, Scroll, Space, View};
use crate::painter::{Align, Picture};
use crate::text::Size;
use crate::theme;
use crate::{
    Badge, Bricks, Button, Card, Choice, Curve, Dropdown, Fact, Field, Group, Heading, Icon, Item,
    Key, Line, Progress, Slider, Slot, Swatch, Text, Toggle, Ui,
};

/// What the components of the gallery change.
pub struct Gallery {
    page: usize,
    is_on: bool,
    is_loud: bool,
    volume: f32,
    count: f32,
    quality: usize,
    view: usize,
    curve: [f32; 12],
    slot: usize,
    color: usize,
    item: usize,
    pressed: u32,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            page: 0,
            is_on: true,
            is_loud: false,
            volume: 0.6,
            count: 300.0,
            quality: 1,
            view: 0,
            curve: std::array::from_fn(|i| (i as f32 * 0.5).sin().abs()),
            slot: 2,
            color: 1,
            item: 0,
            pressed: 0,
        }
    }
}

/// Needs at least this many pictures.
pub const PICTURES: usize = 9;

impl Gallery {
    /// Fills the window. `pictures` are any that go next to names.
    pub fn show(&mut self, ui: &mut Ui, pictures: &[Picture]) {
        let [width, height] = ui.size();
        let half = ((width - 3.0 * theme::MARGIN) * 0.5).min(480.0);
        let high = height - 2.0 * theme::MARGIN - 78.0;
        let area = |i: f32| {
            let x = theme::MARGIN + i * (half + theme::MARGIN);
            crate::Rect::new(x, theme::MARGIN, half, high)
        };
        let pages = [
            ("Zum Ändern", pictures[0]),
            ("Text", pictures[1]),
            ("Farben", pictures[2]),
        ];
        let mut page = self.page;
        Card::new("Bausteine")
            .icon(pictures[3])
            .hint("Rechtsklick: Standardwert")
            .tabs(&pages, &mut page)
            .at(area(0.0))
            .show(ui, |ui| match self.page {
                0 => Scroll::new().show(ui, |ui| self.values(ui, pictures)),
                1 => Scroll::new()
                    .name("text")
                    .show(ui, |ui| texts(ui, pictures)),
                _ => Scroll::new().name("colors").show(ui, |ui| self.colors(ui)),
            });
        self.page = page;
        let card = Card::new("Knöpfe").hint("Esc: zurück");
        card.at(area(1.0)).show(ui, |ui| {
            Scroll::new().show(ui, |ui| self.buttons(ui, pictures));
            Line::show(ui);
            let text = format!("{} Mal gedrückt", self.pressed);
            Fact::new("Bleibt unten stehen", text).show(ui);
        });
        self.playing(ui, pictures);
    }

    fn values(&mut self, ui: &mut Ui, pictures: &[Picture]) {
        Group::new("Regler").show(ui, |ui| {
            let text = format!("{:.0} %", self.volume * 100.0);
            Slider::new("Lautstärke", &mut self.volume, (0.0, 1.0))
                .step(0.05)
                .usual(0.8)
                .text(&text)
                .show(ui);
            let text = format!("{:.0}", self.count);
            Slider::new("Partikel", &mut self.count, (0.0, 100_000.0))
                .step(1.0)
                .bend(5.0)
                .text(&text)
                .show(ui);
        });
        Group::new("Auswahl").show(ui, |ui| {
            Toggle::new("Schatten", &mut self.is_on)
                .usual(true)
                .show(ui);
            Toggle::new("Ton", &mut self.is_loud)
                .icon(pictures[4])
                .show(ui);
            let levels = ["Aus", "Wenig", "Viel"];
            Choice::new("Bewegung", &levels, &mut self.quality).show(ui);
            let views = ["Normal", "Licht", "Tiefe", "Kanten"];
            Dropdown::new("Ansicht", &views, &mut self.view)
                .icons(&pictures[..4])
                .show(ui);
            Curve::new("Größe", &mut self.curve, 1.0).show(ui);
        });
        Heading::new("Feld").show(ui);
        Field::new("Birkenwald").editing(true).show(ui);
        Field::new("").hint("Noch kein Name").show(ui);
    }

    fn colors(&mut self, ui: &mut Ui) {
        let colors = [
            theme::BRICK,
            theme::GOLD,
            theme::LEAF,
            theme::SKY,
            theme::STORM,
            theme::DEEP_STORM,
            theme::MIST,
            theme::WHITE,
        ];
        View::grid(8).gap(theme::GAP).show(ui, |ui| {
            for (i, color) in colors.into_iter().enumerate() {
                if Swatch::new(color).chosen(self.color == i).show(ui) {
                    self.color = i;
                }
            }
        });
        for share in [0.25, 0.6, 1.0] {
            Progress::new(share).color(colors[self.color]).show(ui);
        }
        Progress::new(self.volume).steps(10).height(18.0).show(ui);
    }

    fn buttons(&mut self, ui: &mut Ui, pictures: &[Picture]) {
        let mut is_pressed = Button::new("Spielen")
            .icon(pictures[5])
            .primary()
            .large()
            .show(ui);
        View::grid(3).show(ui, |ui| {
            is_pressed |= Button::new("Normal").show(ui);
            is_pressed |= Button::new("Löschen").danger().show(ui);
            is_pressed |= Button::new("Gesperrt").disabled(true).show(ui);
        });
        View::row().show(ui, |ui| {
            is_pressed |= Button::new("So breit wie nötig").icon(pictures[6]).show(ui);
            Space::fill(ui);
            is_pressed |= Button::new("Klein").small().show(ui);
        });
        self.pressed += u32::from(is_pressed);
        Group::new("Liste").show(ui, |ui| {
            for (i, name) in ["Startpunkt", "Birkenwald", "Höhle"]
                .into_iter()
                .enumerate()
            {
                let item = Item::new(name).icon(pictures[i]).detail("120 m");
                if item.chosen(self.item == i).show(ui) {
                    self.item = i;
                }
            }
        });
        Heading::new("Fächer").show(ui);
        View::row().gap(3.0 * theme::PX).show(ui, |ui| {
            for (i, picture) in pictures[..5].iter().enumerate() {
                let slot = Slot::new().icon(*picture).count(i * 3);
                if slot.chosen(self.slot == i).show(ui) {
                    self.slot = i;
                }
            }
            Slot::new().show(ui);
        });
    }

    /// How components could be used while playing: health, gold and what one carries.
    fn playing(&mut self, ui: &mut Ui, pictures: &[Picture]) {
        View::column()
            .gap(theme::GAP)
            .align(Align::Center)
            .anchor(Anchor::Bottom, theme::MARGIN)
            .show(ui, |ui| {
                View::row().gap(theme::WIDE_GAP).fit().show(ui, |ui| {
                    Progress::new(self.volume)
                        .color(theme::BRICK)
                        .steps(10)
                        .width(200.0)
                        .show(ui);
                    Badge::new("250")
                        .icon(pictures[7])
                        .size(Size::Bold)
                        .show(ui);
                });
                View::row().gap(3.0 * theme::PX).fit().show(ui, |ui| {
                    let keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
                    for (i, key) in keys.into_iter().enumerate() {
                        let picture = pictures.get(i).copied().filter(|_| i < 6);
                        let slot = Slot::new().key(key).icon(picture).count(i);
                        if slot.chosen(self.slot == i).show(ui) {
                            self.slot = i;
                        }
                    }
                });
            });
    }
}

fn texts(ui: &mut Ui, pictures: &[Picture]) {
    Text::new("Riesig").size(Size::Huge).show(ui);
    Text::new("Groß: Übung macht Bäume")
        .size(Size::Large)
        .show(ui);
    Text::new("Fett: Vier Wölfe im Mondwald, 1234567890")
        .bold()
        .show(ui);
    Text::new("Normal: Vier Wölfe im Mondwald, 1234567890").show(ui);
    Text::new("Klein: Vier Wölfe im Mondwald, 1234567890")
        .size(Size::Small)
        .show(ui);
    Text::new("Gedämpft").dim().show(ui);
    Text::new("Mit Farbe und rechts")
        .color(theme::BRICK)
        .align(Align::Right)
        .show(ui);
    Text::new(
        "Text bricht um, wenn er nicht in eine Zeile passt. So lassen sich auch längere \
         Beschreibungen zeigen, zum Beispiel für eine Aufgabe.",
    )
    .dim()
    .wrap()
    .show(ui);
    View::row().show(ui, |ui| {
        pictures[..4]
            .iter()
            .for_each(|picture| Icon::new(*picture).show(ui));
        pictures[4..7]
            .iter()
            .for_each(|picture| Icon::new(*picture).large().show(ui));
    });
    View::row()
        .surface(theme::GLASS)
        .pad(theme::GAP)
        .gap(theme::WIDE_GAP)
        .fit()
        .show(ui, |ui| {
            Key::new("Esc").action("Zurück").show(ui);
            Key::new("M").action("Karte").show(ui);
        });
    Bricks::new("STORM").color(theme::GOLD).storm(1.0).show(ui);
}
