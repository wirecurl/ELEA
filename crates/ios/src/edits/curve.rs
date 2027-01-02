use elea_library::{Channel as Bent, Editor, Section as Part};
use elea_protocol::CurvePoint as Place;

use super::editor::{PhotoEditor, lock};

/// Which channels a tone curve bends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Channel {
    All,
    Red,
    Green,
    Blue,
}

impl From<Channel> for Bent {
    fn from(channel: Channel) -> Self {
        match channel {
            Channel::All => Self::All,
            Channel::Red => Self::Red,
            Channel::Green => Self::Green,
            Channel::Blue => Self::Blue,
        }
    }
}

/// A brightness, 0 to 255, and what a tone curve makes of it.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CurvePoint {
    pub from: f64,
    pub to: f64,
}

impl From<Place> for CurvePoint {
    fn from(Place { x, y }: Place) -> Self {
        Self { from: x, to: y }
    }
}

/// A tone curve.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Curve {
    /// What it goes through, at least its two ends.
    pub points: Vec<CurvePoint>,
    /// So many of its places that straight lines between them look like it.
    pub line: Vec<CurvePoint>,
}

/// Settings of light and colour that are set back together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EditSection {
    Curves,
    Ranges,
    Grading,
}

impl From<EditSection> for Part {
    fn from(section: EditSection) -> Self {
        match section {
            EditSection::Curves => Self::Curves,
            EditSection::Ranges => Self::Ranges,
            EditSection::Grading => Self::Grading,
        }
    }
}

#[uniffi::export]
impl PhotoEditor {
    /// Whether there is anything to set back in a section.
    pub fn has_section(&self, section: EditSection) -> bool {
        lock(&self.editor).has_section(section.into())
    }

    pub fn reset_section(&self, section: EditSection) {
        lock(&self.editor).reset_section(section.into());
    }

    pub fn curve(&self, channel: Channel) -> Curve {
        let editor = lock(&self.editor);
        let told = |places: Vec<Place>| places.into_iter().map(CurvePoint::from).collect();
        Curve { points: told(editor.curve(channel.into())), line: told(editor.curve_line(channel.into())) }
    }

    /// Moves a point of a curve, as far as its neighbours leave room. Until [`Self::let_go`] all of it is one step.
    pub fn move_curve_point(&self, channel: Channel, index: u32, to: CurvePoint) {
        lock(&self.editor).move_point(channel.into(), place(index), to.from, to.to);
    }

    /// Puts a point on a curve, in one step with what [`Self::move_curve_point`] makes of it; its index, or `None` when
    /// there is no room for it.
    pub fn add_curve_point(&self, channel: Channel, at: CurvePoint) -> Option<u32> {
        self.added(|editor| editor.add_point(channel.into(), at.from, at.to))
    }

    /// Whether there is room for a point more.
    pub fn can_split_curve(&self, channel: Channel) -> bool {
        let mut trial = lock(&self.editor).clone();
        trial.split_curve(channel.into()).is_some()
    }

    /// Puts a point in the middle of the widest gap, where the curve is.
    pub fn split_curve(&self, channel: Channel) -> Option<u32> {
        self.added(|editor| editor.split_curve(channel.into()))
    }

    /// Takes a point off a curve, unless it is one of its ends.
    pub fn remove_curve_point(&self, channel: Channel, index: u32) {
        lock(&self.editor).remove_point(channel.into(), place(index));
    }
}

impl PhotoEditor {
    fn added(&self, add: impl FnOnce(&mut Editor) -> Option<usize>) -> Option<u32> {
        add(&mut lock(&self.editor)).and_then(|index| u32::try_from(index).ok())
    }
}

/// An index that no curve has is left alone by the editor.
fn place(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}
