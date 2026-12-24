//! Small pictures made of colored pixels, and labels that have one.

/// One of the images that were given to [`Ui::new`](crate::Ui::new), by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture(pub u16);

/// What a control is called, maybe with a picture next to it.
pub trait Label {
    fn name(&self) -> &str;
    fn picture(&self) -> Option<Picture> {
        None
    }
}

impl Label for &str {
    fn name(&self) -> &str {
        self
    }
}

impl Label for (&str, Picture) {
    fn name(&self) -> &str {
        self.0
    }
    fn picture(&self) -> Option<Picture> {
        Some(self.1)
    }
}

impl Label for (&str, Option<Picture>) {
    fn name(&self) -> &str {
        self.0
    }
    fn picture(&self) -> Option<Picture> {
        self.1
    }
}
