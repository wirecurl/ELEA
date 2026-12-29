//! A line of text in the corner of a picture. It comes from a person, so vips sets it in its confined process, as it does
//! with files: only the shapes of the letters come back.

use std::ffi::OsString;
use std::path::Path;

use elea_protocol::COPY_TEXT_LENGTH;

use crate::Media;
use crate::confine::Reach;
use crate::error::{Error, Tool};
use crate::netpbm::{self, Pixels};
use crate::raster::Depth;
use crate::render::{VIPS_TIMEOUT, strings};

const FONT: &[u8] = include_bytes!("../../../apps/linux/fonts/FiraSans-Medium.ttf");
const FONT_NAME: &str = "Fira Sans Medium";
/// The characters the font draws, without those one cannot see. In order, first and last each.
const DRAWN: &[(char, char)] = &[
    (' ', '~'),
    ('\u{a1}', '\u{ac}'),
    ('\u{ae}', '\u{17f}'),
    ('\u{218}', '\u{21b}'),
    ('\u{386}', '\u{38a}'),
    ('\u{38c}', '\u{38c}'),
    ('\u{38e}', '\u{3a1}'),
    ('\u{3a3}', '\u{3ce}'),
    ('\u{400}', '\u{45f}'),
    ('\u{490}', '\u{491}'),
    ('\u{1e80}', '\u{1e85}'),
    ('\u{1e9e}', '\u{1e9e}'),
    ('\u{1ea0}', '\u{1ef9}'),
    ('\u{2012}', '\u{2015}'),
    ('\u{2018}', '\u{201a}'),
    ('\u{201c}', '\u{201e}'),
    ('\u{2020}', '\u{2022}'),
    ('\u{2026}', '\u{2026}'),
    ('\u{2030}', '\u{2030}'),
    ('\u{2039}', '\u{203a}'),
    ('\u{20ac}', '\u{20ac}'),
    ('\u{2116}', '\u{2116}'),
    ('\u{2122}', '\u{2122}'),
    ('\u{2190}', '\u{2193}'),
];

/// The height of the letters as a part of the shorter side of the picture, and the least in pixels.
const SIZE: f64 = 0.025;
const LEAST_SIZE: f64 = 12.0;
/// The most of the width of the picture that the text takes.
const WIDTH: f64 = 0.9;
/// How much of the picture the letters and what is dark behind them cover.
const LETTERS: f64 = 0.9;
const SHADOW: f64 = 0.6;

/// A line that can be drawn as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLine(String);

/// Why a text is no [`TextLine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoTextLine {
    #[error("the text is empty")]
    Empty,
    #[error("the text has more than {COPY_TEXT_LENGTH} characters")]
    TooLong,
    /// Without telling which, since error messages are logged.
    #[error("the text has a character that the font does not draw")]
    NotDrawn,
}

impl TextLine {
    pub fn new(text: &str) -> Result<Self, NoTextLine> {
        let text = text.trim();
        if text.is_empty() {
            return Err(NoTextLine::Empty);
        }
        if text.chars().count() > COPY_TEXT_LENGTH {
            return Err(NoTextLine::TooLong);
        }
        let is_drawn = |c: char| DRAWN.iter().any(|(first, last)| (*first..=*last).contains(&c));
        if text.chars().all(is_drawn) { Ok(Self(text.to_owned())) } else { Err(NoTextLine::NotDrawn) }
    }

    /// As vips takes it, for which some characters are markup.
    fn markup(&self) -> String {
        self.0.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }
}

/// A text as it lies on a picture of a certain size.
#[derive(Debug)]
pub(crate) struct Lettering {
    /// Where its upper left corner lies in the picture, whose rows have `row` pixels.
    left: usize,
    top: usize,
    row: usize,
    width: usize,
    /// How much of a pixel the letters cover and how much what is behind them, from 0 to 1.
    pixels: Vec<(f64, f64)>,
}

impl Media {
    /// Sets `line` for a picture of `width` x `height` pixels, leaving its font in `work`.
    pub(crate) async fn letter(
        &self,
        line: &TextLine,
        (width, height): (u32, u32),
        work: &Path,
    ) -> Result<Lettering, Error> {
        let font = work.join("font.ttf");
        tokio::fs::write(&font, FONT).await?;
        let mut size = (f64::from(width.min(height)) * SIZE).max(LEAST_SIZE);
        let mut letters = self.shapes(line, size, &font).await?;
        let room = f64::from(width) * WIDTH;
        let taken = f64::from(u32::try_from(letters.width).unwrap_or(u32::MAX));
        if taken > room {
            size *= room / taken;
            letters = self.shapes(line, size, &font).await?;
        }
        Ok(Lettering::new(&letters, size, (width, height)))
    }

    /// The letters, bright on dark, `size` pixels high.
    async fn shapes(&self, line: &TextLine, size: f64, font: &Path) -> Result<Pixels, Error> {
        let mut args = strings(&["text", "--dpi=72", &format!("--font={FONT_NAME} {size:.2}")]);
        let mut file = OsString::from("--fontfile=");
        file.push(font);
        args.push(file);
        // After this nothing is an option, whatever it begins with.
        args.extend(strings(&["--", ".pgm", &line.markup()]));
        let output = self.vips(&args, Reach { read: &[font], work: None }, VIPS_TIMEOUT).await?;
        netpbm::parse(&output).ok_or_else(|| Error::Output { tool: Tool::Vips, message: "unreadable PGM".into() })
    }
}

impl Lettering {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few pixels, and never negative")]
    fn new(letters: &Pixels, size: f64, (picture_width, picture_height): (u32, u32)) -> Self {
        let blur = (size / 8.0).round().max(1.0) as usize;
        // Blurred twice, the shadow reaches twice as far.
        let around = 2 * blur;
        let (width, height) = (letters.width + 2 * around, letters.height + 2 * around);
        let mut covered = vec![0.0; width * height];
        for (from, to) in letters.grey().chunks_exact(letters.width).zip(covered.chunks_exact_mut(width).skip(around)) {
            for (from, to) in from.iter().zip(&mut to[around..]) {
                *to = f64::from(*from) / 255.0;
            }
        }
        let mut shadow = covered.clone();
        for _ in 0..2 {
            shadow = blurred(&shadow, width, 1, blur);
            shadow = blurred(&shadow, width, width, blur);
        }
        let margin = size.round() as usize;
        let place = |side: u32, taken: usize| {
            usize::try_from(side).unwrap_or(usize::MAX).saturating_add(around).saturating_sub(taken + margin)
        };
        Self {
            left: place(picture_width, letters.width + 2 * around),
            top: place(picture_height, letters.height + 2 * around),
            row: usize::try_from(picture_width).unwrap_or(usize::MAX),
            width,
            pixels: covered.into_iter().zip(shadow).collect(),
        }
    }

    /// Lays the text on `pixels` of three channels, the first of which is the `first` of the picture.
    pub fn lay_on(&self, depth: Depth, pixels: &mut [u8], first: usize) {
        let size = match depth {
            Depth::Eight => 3,
            Depth::Sixteen => 6,
        };
        let end = first + pixels.len() / size;
        for (index, line) in self.pixels.chunks_exact(self.width).enumerate() {
            let begin = (self.top + index) * self.row + self.left;
            for (at, &(letter, shadow)) in line.iter().enumerate() {
                let at = begin + at;
                // What is wider than the picture must not go on in the next row.
                if at < first || at >= end || at / self.row != self.top + index {
                    continue;
                }
                let pixel = &mut pixels[(at - first) * size..][..size];
                match depth {
                    Depth::Eight => {
                        for channel in pixel {
                            *channel = blend(f64::from(*channel), 255.0, letter, shadow).to_u8();
                        }
                    }
                    Depth::Sixteen => {
                        for channel in pixel.as_chunks_mut::<2>().0 {
                            let value = f64::from(u16::from_ne_bytes(*channel));
                            *channel = blend(value, 65535.0, letter, shadow).to_u16().to_ne_bytes();
                        }
                    }
                }
            }
        }
    }
}

/// A channel of a pixel, which no longer needs to be a whole number.
struct Channel(f64);

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "`as` keeps to the range of the number")]
impl Channel {
    fn to_u8(&self) -> u8 {
        self.0.round() as u8
    }

    fn to_u16(&self) -> u16 {
        self.0.round() as u16
    }
}

fn blend(channel: f64, white: f64, letter: f64, shadow: f64) -> Channel {
    let behind = channel * (1.0 - SHADOW * shadow);
    Channel(behind + (white - behind) * LETTERS * letter)
}

/// The mean of the `reach` pixels before and after each one that lie `step` apart. Beyond the edges there is nothing.
fn blurred(pixels: &[f64], width: usize, step: usize, reach: usize) -> Vec<f64> {
    let count = u32::try_from(2 * reach + 1).map_or(f64::INFINITY, f64::from);
    let (along, lines) = if step == 1 { (width, pixels.len() / width) } else { (pixels.len() / width, width) };
    let mut out = vec![0.0; pixels.len()];
    for line in 0..lines {
        let begin = if step == 1 { line * width } else { line };
        for at in 0..along {
            let near = at.saturating_sub(reach)..(at + reach + 1).min(along);
            out[begin + at * step] = near.map(|at| pixels[begin + at * step]).sum::<f64>() / count;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use elea_protocol::COPY_TEXT_LENGTH;
    use rustybuzz::ttf_parser::Face;

    use super::{DRAWN, Depth, FONT, Lettering, NoTextLine, Pixels, TextLine};

    #[test]
    fn the_font_draws_every_character_a_text_may_have() {
        let font = Face::parse(FONT, 0).expect("a font");
        for &(first, last) in DRAWN {
            for c in first..=last {
                assert!(font.glyph_index(c).is_some() && !c.is_control(), "{c:?}");
            }
        }
    }

    #[test]
    fn a_text_is_one_short_line_of_letters_the_font_has() {
        for text in ["© Anna Müller", "-1 & <b>2</b>", "Фото № 5", "Ελλάδα", &"ä".repeat(COPY_TEXT_LENGTH)]
        {
            assert_eq!(TextLine::new(text).map(|line| line.0), Ok(text.to_owned()));
        }
        assert_eq!(TextLine::new("  \u{a0}Anna \n").map(|line| line.0), Ok("Anna".to_owned()));
        for (text, error) in [
            ("", NoTextLine::Empty),
            (" \n ", NoTextLine::Empty),
            (&"a".repeat(COPY_TEXT_LENGTH + 1), NoTextLine::TooLong),
            ("two\nlines", NoTextLine::NotDrawn),
            ("nothing\0more", NoTextLine::NotDrawn),
            ("🙂", NoTextLine::NotDrawn),
            ("写真", NoTextLine::NotDrawn),
            // They would turn the text around or hide a part of it.
            ("a\u{202e}b", NoTextLine::NotDrawn),
            ("a\u{200b}b", NoTextLine::NotDrawn),
            ("a\u{ad}b", NoTextLine::NotDrawn),
        ] {
            assert_eq!(TextLine::new(text), Err(error), "{text:?}");
        }
    }

    #[test]
    fn what_vips_takes_for_markup_stays_text() {
        let line = TextLine::new("<b>A & B</b>").expect("a line");
        assert_eq!(line.markup(), "&lt;b&gt;A &amp; B&lt;/b&gt;");
    }

    #[test]
    fn letters_lie_in_the_lower_right_corner_whatever_part_of_the_picture_comes() {
        let letters = Pixels { width: 4, height: 3, channels: 1, data: vec![255; 12] };
        let lettering = Lettering::new(&letters, 8.0, (40, 30));
        let mut whole = vec![100; 40 * 30 * 3];
        lettering.lay_on(Depth::Eight, &mut whole, 0);
        let at = |x: usize, y: usize| whole[(y * 40 + x) * 3];
        // The margin is as wide as the letters are high.
        for (x, y) in [(28, 19), (31, 21)] {
            assert!(at(x, y) > 220, "{} at {x}, {y}", at(x, y));
        }
        assert!(at(33, 20) < 100 && at(26, 20) < 100, "dark around the letters");
        assert_eq!((at(0, 0), at(39, 29), at(39, 0)), (100, 100, 100));

        let mut parts = vec![100; 40 * 30 * 3];
        for (index, part) in parts.chunks_mut(7 * 3).enumerate() {
            lettering.lay_on(Depth::Eight, part, index * 7);
        }
        assert_eq!(parts, whole);

        let mut deep: Vec<u8> = [25_700_u16; 40 * 30 * 3].into_iter().flat_map(u16::to_ne_bytes).collect();
        lettering.lay_on(Depth::Sixteen, &mut deep, 0);
        let deep: Vec<u8> =
            deep.as_chunks::<2>().0.iter().map(|&value| (u16::from_ne_bytes(value) >> 8) as u8).collect();
        assert!(deep.iter().zip(&whole).all(|(deep, eight)| deep.abs_diff(*eight) <= 1));
    }

    #[test]
    fn a_picture_smaller_than_the_text_takes_what_fits() {
        let letters = Pixels { width: 20, height: 10, channels: 1, data: vec![255; 200] };
        let mut picture = vec![0; 8 * 6 * 3];
        Lettering::new(&letters, 12.0, (8, 6)).lay_on(Depth::Eight, &mut picture, 0);
        assert!(picture.iter().any(|&channel| channel > 0));
    }
}
