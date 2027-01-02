use std::sync::Arc;

use elea_editing::Image;
use elea_library::{Darkroom, Development as Developed, GrainPattern, Lut, Projection, Space};
use elea_protocol::{Grain, PhotoEdit, Vignette};
use half::f16;

use super::masks::{Layer, layers};
use crate::Picture;

/// A photo without the light and colour of its edit, and what the graphics chip has to know of it to draw them.
#[derive(Debug, uniffi::Object)]
pub struct Negative {
    pub(super) room: Arc<Darkroom>,
    /// Another number for each other light behind it, which also has the spots of the photo.
    pub(super) sensor: u32,
}

/// A map of a photo in rows, each cell four halves: red, green, blue and alpha of a texture.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Texels {
    pub width: u32,
    pub height: u32,
    pub halves: Vec<u8>,
}

/// What is where in a photo, for its texture, its clarity and its haze.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Detail {
    pub areas: Texels,
    /// Of `fine_width` by `fine_height` cells, each a byte of texture and one of skin.
    pub fine: Vec<u8>,
    pub fine_width: u32,
    pub fine_height: u32,
    /// The light in the haze, red, green and blue, and how many stops the photo gets darker without it.
    pub haze: Vec<f32>,
}

/// What becomes of each colour.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Table {
    /// How many samples it has along each side.
    pub size: u32,
    /// The places along a side for even steps of a channel, as floats.
    pub shaper: Vec<u8>,
    /// Red going fastest, each four floats: in halves, Display P3 comes out steps away from the core.
    pub samples: Vec<u8>,
}

/// Light and colour, ready to be drawn with.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Development {
    pub table: Table,
    /// Whether it starts from the light behind the photo, of which a darker exposure is one then.
    pub is_lit: bool,
    /// What the light of the photo is multiplied with by the [code](Negative::codes) behind it; `None` for nothing.
    pub relight: Option<Table>,
    /// 0 to 1.
    pub even_light: f32,
    /// -1 to 1.
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    /// In stops.
    pub exposure: f32,
    /// Their order does not matter.
    pub masks: Vec<Layer>,
}

/// What an edit shows of a photo.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Framing {
    /// In pixels of the picture of the negative.
    pub width: u32,
    pub height: u32,
    /// From a place in what is shown to the one in the photo, both 0 to 1 across and down: the rows of the matrix.
    pub rows: Vec<f32>,
}

/// The corners of an edit: a pixel that is `x` and `y` from the middle, 1 at the edges, is
/// `(across * |x|^power + down * |y|^power)^(1 / power)` far from it.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Corners {
    pub across: f32,
    pub down: f32,
    pub power: f32,
    /// Where the change starts and where it is whole.
    pub from: f32,
    pub to: f32,
    /// How much of a pixel goes at most, or of what it lacks to white comes to it when that is below 0.
    pub depth: f32,
}

#[uniffi::export]
impl Negative {
    pub fn picture(&self) -> Picture {
        picture(self.room.picture())
    }

    /// The light on the sensor behind all of the photo, if it is here: codes, and no colours.
    pub fn codes(&self) -> Option<Picture> {
        self.room.codes().map(picture)
    }

    /// Tells these codes from those before and after them.
    pub fn sensor(&self) -> u32 {
        self.sensor
    }

    /// Whether its numbers are in Display P3 and not in sRGB.
    pub fn is_wide(&self) -> bool {
        self.room.space() == Space::DisplayP3
    }

    /// What is where in the photo, for evening out its light. The first call takes a while.
    pub fn light(&self) -> Texels {
        let map = self.room.map();
        texels(map.size(), map.cells().iter().map(|[slope, offset, open]| [*slope, *offset, *open, 1.0]))
    }

    /// How bright what is, for the masks that are left in some brightness.
    pub fn brightness(&self) -> Texels {
        let map = self.room.brightness();
        texels(map.size(), map.cells().iter().map(|[slope, offset]| [*slope, *offset, 0.0, 1.0]))
    }

    /// How red what is and how yellow, for those that are left in some colours.
    pub fn tints(&self) -> Vec<Texels> {
        let map = self.room.tints();
        let (width, height) = map.size();
        let texels: Vec<_> = map.texels().collect();
        texels.chunks(width * height).map(|cells| self::texels((width, height), cells.iter().copied())).collect()
    }

    /// The same for its detail.
    pub fn detail(&self) -> Detail {
        let map = self.room.detail();
        let ([red, green, blue], lost) = map.haze();
        let fine = map.fine();
        Detail {
            areas: texels(map.size(), map.cells().iter().copied()),
            fine: fine.cells.as_flattened().to_vec(),
            fine_width: count(fine.size.0),
            fine_height: count(fine.size.1),
            haze: vec![red, green, blue, lost],
        }
    }
}

fn picture(image: &Image) -> Picture {
    Picture { width: image.width, height: image.height, pixels: image.pixels.clone(), version: 0, stands_in: false }
}

pub(super) fn texels((width, height): (usize, usize), cells: impl Iterator<Item = [f32; 4]>) -> Texels {
    Texels { width: count(width), height: count(height), halves: halves(cells) }
}

fn halves(cells: impl Iterator<Item = [f32; 4]>) -> Vec<u8> {
    cells.flatten().flat_map(|value| f16::from_f32(value).to_ne_bytes()).collect()
}

pub(super) fn count(cells: usize) -> u32 {
    u32::try_from(cells).unwrap_or(u32::MAX)
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
impl From<&Lut> for Table {
    fn from(lut: &Lut) -> Self {
        let samples = lut.values().iter().flat_map(|[red, green, blue]| [*red, *green, *blue, 1.0]);
        Self {
            size: count(lut.size()),
            shaper: lut.shaper().iter().flat_map(|place| (*place as f32).to_ne_bytes()).collect(),
            samples: samples.flat_map(f32::to_ne_bytes).collect(),
        }
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
impl From<&Developed> for Development {
    fn from(developed: &Developed) -> Self {
        let [texture, clarity, dehaze] = developed.detail().map(|amount| amount as f32);
        Self {
            table: developed.lut().into(),
            is_lit: developed.is_lit(),
            relight: developed.relight().map(Table::from),
            even_light: developed.even_light() as f32,
            texture,
            clarity,
            dehaze,
            exposure: developed.exposure() as f32,
            masks: layers(developed),
        }
    }
}

impl Framing {
    /// Of a photo whose picture is `size` pixels across and down.
    pub(super) fn of(edit: &PhotoEdit, size: (u32, u32)) -> Self {
        let turned = edit.turned(size.0, size.1);
        let crop = edit.crop_of(turned.0, turned.1);
        let [width, height] = [size.0, size.1].map(f64::from);
        let [across, down, left, top] = [crop.width, crop.height, crop.left, crop.top].map(f64::from);
        let map = Projection::affine([across, 0.0, left], [0.0, down, top])
            .then(&edit.source(width, height))
            .then(&Projection::affine([width.recip(), 0.0, 0.0], [0.0, height.recip(), 0.0]));
        Self { width: crop.width, height: crop.height, rows: rows(&map) }
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
pub(super) fn rows(map: &Projection) -> Vec<f32> {
    map.rows().as_flattened().iter().map(|number| *number as f32).collect()
}

/// The corners of a picture that is `width` to `height`; `None` when nothing changes there.
pub(super) fn corners(vignette: &Vignette, width: u32, height: u32) -> Option<Corners> {
    if vignette.amount == 0.0 {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "only what they are to each other counts")]
    let shape = elea_color::Shape::new(vignette, width as f32, height as f32);
    let elea_color::Shape { across, down, power, from, to, depth } = shape;
    Some(Corners { across, down, power, from, to, depth })
}

/// See [`super::PhotoEditor::grain`].
pub(super) fn grain(grain: &Grain, width: u32, height: u32) -> Option<Vec<u8>> {
    Some(GrainPattern::new(grain, (width, height))?.texels().to_vec())
}

/// For comparing what the app draws with what the core does, which is what the server draws.
#[cfg(any(test, feature = "comparison"))]
mod comparison {
    use elea_color::{Cube, Subject};
    use elea_editing::{Retouching, SensorLight, draw};
    use elea_library::{Editor, Lut, Settings};
    use elea_protocol::Adjustments;

    use super::{Arc, Corners, Darkroom, Developed, Development, Framing, Image, Negative, PhotoEdit, Picture};
    use super::{Grain, Space, corners, grain, picture};
    use crate::{CropState, GrainShape, Retouch};

    /// An edit that is none of a library.
    #[derive(Debug, uniffi::Object)]
    pub struct SampleEdit {
        edit: PhotoEdit,
        settings: Option<Settings>,
        look: Option<Arc<Cube>>,
    }

    #[uniffi::export]
    impl SampleEdit {
        /// `table` is that of an imported look.
        #[uniffi::constructor]
        pub fn new(settings: String, table: Option<String>) -> Arc<Self> {
            let settings = serde_json::from_str(&settings).ok().and_then(Settings::of);
            let edit = Settings::geometry_of(settings.as_ref());
            let adjustments = settings.as_ref().map(Settings::adjustments).unwrap_or_default();
            let look = table.map(|table| Arc::new(Cube::parse(table.as_bytes()).expect("a table").0));
            Arc::new(Self { edit: PhotoEdit { adjustments, ..edit }, settings, look })
        }

        pub fn retouch(&self) -> Arc<Retouch> {
            Arc::new(Retouch(self.retouching()))
        }

        pub fn framing(&self, width: u32, height: u32) -> Framing {
            Framing::of(&self.edit, (width, height))
        }

        pub fn crop(&self, width: u32, height: u32) -> CropState {
            CropState::of(&Editor::new((width, height), self.settings.clone(), false))
        }

        pub fn corners(&self, width: u32, height: u32) -> Option<Corners> {
            corners(&self.edit.adjustments.vignette, width, height)
        }

        pub fn grain(&self, width: u32, height: u32) -> Option<Vec<u8>> {
            grain(&self.edit.adjustments.grain, width, height)
        }

        pub fn grain_shape(&self) -> Option<GrainShape> {
            let Grain { amount, size, roughness } = self.edit.adjustments.grain;
            (amount > 0.0).then_some(GrainShape { size, roughness })
        }

        /// 0 to 1.
        #[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
        pub fn grain_amount(&self) -> f32 {
            (self.edit.adjustments.grain.amount / elea_library::MAX_AMOUNT) as f32
        }
    }

    impl SampleEdit {
        fn retouching(&self) -> Retouching {
            self.settings.as_ref().map(Settings::retouching).unwrap_or_default()
        }

        fn developed(&self, negative: &Negative, size: usize) -> Developed {
            let space = negative.room.space();
            let table = |adjustments: &Adjustments| {
                let look = self.look.clone().filter(|_| adjustments.look.is_some());
                draw::lut(adjustments, look, space, size).map(Arc::new)
            };
            let base = self.settings.as_ref().map(Settings::base).unwrap_or_default();
            let masks = self.settings.as_ref().map(Settings::masks).unwrap_or_default();
            Developed::new(&self.edit.adjustments, negative.room.lighting(base, size), table).masked(
                &masks,
                &negative.room,
                table,
            )
        }
    }

    #[uniffi::export]
    impl Negative {
        #[uniffi::constructor]
        pub fn of(picture: Picture, is_wide: bool) -> Arc<Self> {
            let space = if is_wide { Space::DisplayP3 } else { Space::Srgb };
            Arc::new(Self { room: Arc::new(Darkroom::scaled(image(picture), 1.0, space)), sensor: 0 })
        }

        /// With these codes of light behind it, of which the camera in the cases of the core made the photo.
        ///
        /// # Panics
        /// When the cases are broken.
        pub fn lit(&self, codes: Picture) -> Arc<Self> {
            let cases: serde_json::Value =
                serde_json::from_str(include_str!("../../../color/raw-cases.json")).expect("the cases");
            let light =
                SensorLight::told(image(codes), cases["rendering"].to_string().as_bytes()).expect("a rendering");
            Arc::new(Self { room: Arc::new(self.room.lit(Some(light))), sensor: self.sensor + 1 })
        }

        /// With the spots and eyes of the edit.
        pub fn retouched_as(&self, edit: &SampleEdit) -> Arc<Self> {
            let room = self.room.retouched(&edit.retouching());
            Arc::new(Self { room: Arc::new(room), sensor: self.sensor + 1 })
        }

        /// Lets masks be of a subject that is where the `cells` say, in rows of this width.
        ///
        /// # Panics
        /// When these are no rows.
        pub fn learn(&self, map: &str, width: u32, cells: Vec<u8>) {
            let height = u32::try_from(cells.len()).expect("few cells") / width;
            self.room.learn_subject(map, Subject::new((width, height), cells).expect("whole rows"));
        }

        /// Coarse is how it is drawn while a slider moves.
        pub fn developed_as(&self, edit: &SampleEdit, is_fine: bool) -> Development {
            (&edit.developed(self, if is_fine { Lut::SIZE } else { 33 })).into()
        }

        /// # Panics
        /// When what the edit leaves of the picture is none.
        pub fn drawn_as(&self, edit: &SampleEdit) -> Picture {
            let whole = self.room.drawn_whole(&edit.developed(self, Lut::SIZE));
            let mut shown = draw::cropped(whole, &edit.edit).expect("a whole picture");
            draw::finish(&mut shown, &edit.edit.adjustments);
            picture(&shown)
        }
    }

    fn image(Picture { width, height, pixels, .. }: Picture) -> Image {
        Image { width, height, pixels }
    }
}
