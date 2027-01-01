//! `EoMT`, which tells what is where in a photo, but roughly: of each thing that it sees what it may be, and where.

use image::RgbImage;
use image::imageops::{FilterType, crop_imm, resize};
use ort::session::Session;
use ort::value::Tensor;

use crate::map::{self, Shares};
use crate::models::{Failed, runtime};

/// It takes a square of this side with the photo in its top left corner, and answers with a quarter of it.
const SIDE: u32 = 640;
const CELLS: u32 = SIDE / 4;
/// How many things something may be to it: the classes of COCO, and none.
pub const CLASSES: usize = 134;

/// What it sees in a photo.
pub struct Seen<'a> {
    /// How sure it is of each class, for each thing.
    pub classes: &'a [[f32; CLASSES]],
    /// Where each thing is, before this is a share.
    places: &'a [f32],
    /// How large the photo is within the square.
    within: (u32, u32),
}

impl Seen<'_> {
    /// How much each place is the thing at `index`.
    pub fn place(&self, index: usize) -> Result<Shares, Failed> {
        let cells = (CELLS * CELLS) as usize;
        self.cut(self.places[index * cells..][..cells].iter().map(|&value| share(value)).collect())
    }

    /// How much each place is of `class`, whatever things are there.
    pub fn whole(&self, class: usize) -> Result<Shares, Failed> {
        let cells = (CELLS * CELLS) as usize;
        let mut sum = vec![0.0; cells];
        for (classes, place) in self.classes.iter().zip(self.places.chunks_exact(cells)) {
            for (sum, &value) in sum.iter_mut().zip(place) {
                *sum += classes[class] * share(value);
            }
        }
        self.cut(sum)
    }

    fn cut(&self, square: Vec<f32>) -> Result<Shares, Failed> {
        let (width, height) = self.within;
        Ok(crop_imm(&map::shares((CELLS, CELLS), square)?, 0, 0, width, height).to_image())
    }
}

fn share(value: f32) -> f32 {
    1.0 / (1.0 + (-value).exp())
}

/// What `read` makes of what the model sees in `photo`.
pub fn look<T>(
    session: &mut Session,
    photo: &RgbImage,
    read: impl FnOnce(&Seen<'_>) -> Result<T, Failed>,
) -> Result<T, Failed> {
    let (width, height) = map::fitted(photo.dimensions(), SIDE);
    let small = resize(photo, width, height, FilterType::Triangle);
    let side = SIDE as usize;
    let mut values = vec![0.0; 3 * side * side];
    for (row, line) in map::planes(small.as_raw()).chunks_exact(width as usize).enumerate() {
        let (channel, row) = (row / height as usize, row % height as usize);
        let start = (channel * side + row) * side;
        values[start..start + line.len()].copy_from_slice(line);
    }
    let input = Tensor::from_array(([1, 3, side, side], values)).map_err(runtime)?;
    let outputs = session.run(ort::inputs!["photo" => input]).map_err(runtime)?;
    let numbers = |name: &str| {
        let output = outputs.get(name).ok_or_else(|| runtime(format!("the model has no {name}")))?;
        output.try_extract_tensor::<f32>().map(|(_, values)| values).map_err(runtime)
    };
    let (classes, places) = (numbers("classes")?.as_chunks::<CLASSES>().0, numbers("masks")?);
    if places.is_empty() || places.len() != classes.len() * (CELLS * CELLS) as usize {
        return Err(runtime("the model answered without a map"));
    }
    read(&Seen { classes, places, within: map::fitted((width, height), CELLS) })
}
