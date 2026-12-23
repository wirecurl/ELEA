//! Imported looks: tables of one or three dimensions over encoded sRGB, read from `.cube` files.

use std::fmt::Write;

use crate::space::Rgb;

/// The most steps per side of a three-dimensional table.
pub const MAX_CUBE_SIZE: usize = 65;
/// The most bytes of a `.cube` file: a table of the largest size with room for long numbers.
pub const MAX_CUBE_TEXT: usize = 16 * 1024 * 1024;
const MAX_LINE_SIZE: usize = 65_536;
/// Tables may reach past black and white, but not without end.
const MAX_VALUE: f32 = 100.0;
const MAGIC: &[u8; 4] = b"ELUT";

/// A table from colours to colours.
#[derive(Debug, Clone, PartialEq)]
pub struct Cube {
    dimensions: Dimensions,
    /// Steps per side.
    size: usize,
    /// The colours of the first and the last step.
    domain: [[f32; 3]; 2],
    /// Red runs fastest, as in the file.
    values: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimensions {
    /// Each channel has its own curve.
    One,
    Three,
}

/// Why a `.cube` file is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CubeError {
    #[error("the file is larger than {MAX_CUBE_TEXT} bytes")]
    TooLarge,
    #[error("the file is not text")]
    NotText,
    #[error("line {0} is not part of a table")]
    Line(usize),
    #[error("line {0} has a number that is missing or out of range")]
    Number(usize),
    #[error("the size of the table is missing, given twice or out of range")]
    Size,
    #[error("the table has {found} of {expected} lines")]
    Length { expected: usize, found: usize },
}

impl Cube {
    /// Reads a `.cube` file and its title.
    pub fn parse(bytes: &[u8]) -> Result<(Self, Option<String>), CubeError> {
        if bytes.len() > MAX_CUBE_TEXT {
            return Err(CubeError::TooLarge);
        }
        if bytes.contains(&0) {
            return Err(CubeError::NotText);
        }
        // Old programs write titles and comments in some other encoding.
        let text = String::from_utf8_lossy(bytes);
        let mut title = None;
        let mut size = None;
        let mut domain = [[0.0; 3], [1.0; 3]];
        let mut values = Vec::new();
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let (number, line) = (index + 1, line.trim());
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            if word.starts_with(|first: char| first.is_ascii_digit() || matches!(first, '-' | '+' | '.')) {
                let expected = size.map(|(dimensions, size)| length(dimensions, size)).ok_or(CubeError::Size)?;
                if values.len() == expected {
                    return Err(CubeError::Length { expected, found: expected + 1 });
                }
                values.push(numbers(line).ok_or(CubeError::Number(number))?);
                continue;
            }
            // The head ends where the table starts.
            if !values.is_empty() {
                return Err(CubeError::Line(number));
            }
            match word {
                "TITLE" => {
                    let name = rest.trim().trim_matches('"').trim();
                    title = (!name.is_empty()).then(|| name.to_owned());
                }
                "LUT_1D_SIZE" | "LUT_3D_SIZE" => {
                    let (dimensions, most) = if word == "LUT_1D_SIZE" {
                        (Dimensions::One, MAX_LINE_SIZE)
                    } else {
                        (Dimensions::Three, MAX_CUBE_SIZE)
                    };
                    let steps = rest.trim().parse().ok().filter(|steps| (2..=most).contains(steps));
                    // Some files hold a curve before the cube, which would be lost.
                    if size.is_some() {
                        return Err(CubeError::Size);
                    }
                    size = Some((dimensions, steps.ok_or(CubeError::Size)?));
                }
                "DOMAIN_MIN" => domain[0] = numbers(rest).ok_or(CubeError::Number(number))?,
                "DOMAIN_MAX" => domain[1] = numbers(rest).ok_or(CubeError::Number(number))?,
                "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                    let [low, high] = numbers(rest).ok_or(CubeError::Number(number))?;
                    domain = [[low; 3], [high; 3]];
                }
                _ => return Err(CubeError::Line(number)),
            }
        }
        let (dimensions, size) = size.ok_or(CubeError::Size)?;
        let expected = length(dimensions, size);
        if values.len() != expected {
            return Err(CubeError::Length { expected, found: values.len() });
        }
        let cube = Self { dimensions, size, domain, values };
        if !cube.has_width() {
            return Err(CubeError::Size);
        }
        Ok((cube, title))
    }

    fn has_width(&self) -> bool {
        self.domain[0].iter().zip(self.domain[1]).all(|(low, high)| high - low >= 1e-3)
    }

    /// The table as it is stored and sent: `ELUT`, the dimensions (1 or 3) and the steps per side as `u32`, the first
    /// and the last colour of its domain and then all colours as `f32`, everything little-endian.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        let dimensions: u32 = if self.dimensions == Dimensions::One { 1 } else { 3 };
        bytes.extend(dimensions.to_le_bytes());
        bytes.extend(u32::try_from(self.size).unwrap_or(u32::MAX).to_le_bytes());
        bytes.extend(self.domain.iter().chain(&self.values).flatten().flat_map(|value| value.to_le_bytes()));
        bytes
    }

    /// `None` when these are not the bytes of a table.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (words, []) = bytes.strip_prefix(MAGIC)?.as_chunks::<4>() else { return None };
        let [dimensions, size, numbers @ ..] = words else { return None };
        let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
        let dimensions = match u32::from_le_bytes(*dimensions) {
            1 if (2..=MAX_LINE_SIZE).contains(&size) => Dimensions::One,
            3 if (2..=MAX_CUBE_SIZE).contains(&size) => Dimensions::Three,
            _ => return None,
        };
        let numbers: Vec<f32> = numbers.iter().map(|word| f32::from_le_bytes(*word)).collect();
        let (colors, []) = numbers.as_chunks::<3>() else { return None };
        let [low, high, values @ ..] = colors else { return None };
        let cube = Self { dimensions, size, domain: [*low, *high], values: values.to_vec() };
        let complete = cube.values.len() == length(dimensions, size) && numbers.iter().all(|value| is_allowed(*value));
        (complete && cube.has_width()).then_some(cube)
    }

    /// The table as a `.cube` file.
    #[must_use]
    pub fn to_text(&self, title: &str) -> String {
        let title: String = title.chars().filter(|char| !char.is_control() && *char != '"').collect();
        let word = if self.dimensions == Dimensions::One { "LUT_1D_SIZE" } else { "LUT_3D_SIZE" };
        let mut text = format!("TITLE \"{title}\"\n{word} {}\n", self.size);
        let line = |text: &mut String, start: &str, [red, green, blue]: [f32; 3]| {
            // Writing to a string cannot fail.
            let _ = writeln!(text, "{start}{red} {green} {blue}");
        };
        line(&mut text, "DOMAIN_MIN ", self.domain[0]);
        line(&mut text, "DOMAIN_MAX ", self.domain[1]);
        for value in &self.values {
            line(&mut text, "", *value);
        }
        text
    }

    /// What an encoded colour becomes. One outside the domain counts as the nearest in it.
    pub(crate) fn at(&self, color: Rgb) -> Rgb {
        let last = to_f64(self.size - 1);
        let place = [0, 1, 2].map(|channel| {
            let (low, high) = (f64::from(self.domain[0][channel]), f64::from(self.domain[1][channel]));
            ((color[channel] - low) / (high - low)).clamp(0.0, 1.0) * last
        });
        match self.dimensions {
            Dimensions::One => [0, 1, 2].map(|channel| {
                let (index, part) = cell(place[channel], self.size);
                let at = |index: usize| f64::from(self.values[index][channel]);
                at(index) + (at(index + 1) - at(index)) * part
            }),
            Dimensions::Three => tetrahedral(place, self.size, |index| self.values[index].map(f64::from)),
        }
    }
}

fn length(dimensions: Dimensions, size: usize) -> usize {
    match dimensions {
        Dimensions::One => size,
        Dimensions::Three => size * size * size,
    }
}

fn is_allowed(value: f32) -> bool {
    (-MAX_VALUE..=MAX_VALUE).contains(&value)
}

/// Exactly `N` numbers.
fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let mut words = text.split_ascii_whitespace();
    let mut numbers = [0.0; N];
    for number in &mut numbers {
        *number = words.next()?.parse().ok().filter(|value| is_allowed(*value))?;
    }
    words.next().is_none().then_some(numbers)
}

#[expect(clippy::cast_precision_loss, reason = "at most 65,536 steps")]
fn to_f64(steps: usize) -> f64 {
    steps as f64
}

/// The step before a place along a side and the part of the way to the next.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place is 0 to the last step")]
pub fn cell(place: f64, size: usize) -> (usize, f64) {
    let index = (place as usize).min(size - 2);
    (index, place - to_f64(index))
}

/// Between the corners of the tetrahedron a place in the cube lies in. Greys lie on an edge that all of them share, so
/// greys never take on the colour of the corners beside them.
pub fn tetrahedral(place: Rgb, size: usize, at: impl Fn(usize) -> Rgb) -> Rgb {
    let cells = place.map(|place| cell(place, size));
    let start = cells[0].0 + size * (cells[1].0 + size * cells[2].0);
    let mut axes = [(cells[0].1, 1), (cells[1].1, size), (cells[2].1, size * size)];
    axes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut corner = start;
    let mut before = at(corner);
    let mut result = before;
    for (part, step) in axes {
        corner += step;
        let next = at(corner);
        for channel in 0..3 {
            result[channel] += part * (next[channel] - before[channel]);
        }
        before = next;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALVES: &str = "\u{feff}# made by hand\r\nTITLE \"Two \"\r\nLUT_3D_SIZE 2\n\n\
        0 0 0\n.5 0 0\n0 .5 0\n.5 .5 0\n0 0 .5\n.5 0 .5\n0 0.5 0.5\n5e-1 0.5 0.5\n";

    #[test]
    fn a_cube_is_read_with_its_title() {
        let (cube, title) = Cube::parse(HALVES.as_bytes()).expect("a cube");
        assert_eq!(title.as_deref(), Some("Two"));
        let halved = cube.at([0.2, 0.9, 1.5]);
        assert!(halved.iter().zip([0.1, 0.45, 0.5]).all(|(a, b)| (a - b).abs() < 1e-9), "{halved:?}");
    }

    #[test]
    fn a_line_has_a_curve_per_channel_and_its_own_domain() {
        let text = "LUT_1D_SIZE 3\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 1 1\n0 1 0\n0.5 0.5 0.2\n1 0 1";
        let (cube, title) = Cube::parse(text.as_bytes()).expect("a line");
        assert_eq!(title, None);
        let color = cube.at([1.0, 0.25, 0.75]);
        assert!(color.iter().zip([0.5, 0.75, 0.6]).all(|(a, b)| (a - b).abs() < 1e-6), "{color:?}");
        let ranged = Cube::parse(b"LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE 0.0 2.0\n0 0 0\n1 1 1").expect("a line").0;
        assert!((ranged.at([1.0; 3])[0] - 0.5).abs() < 1e-9);
    }

    #[test]
    fn bytes_and_text_lead_back_to_the_same_table() {
        let (cube, _) = Cube::parse(HALVES.as_bytes()).expect("a cube");
        assert_eq!(Cube::from_bytes(&cube.to_bytes()), Some(cube.clone()));
        let text = cube.to_text("Say \"two\"\n");
        assert_eq!(Cube::parse(text.as_bytes()), Ok((cube.clone(), Some("Say two".into()))));
        let bytes = cube.to_bytes();
        for bad in [&bytes[..bytes.len() - 4], &bytes[..bytes.len() - 1], &bytes[1..], b"ELUT", b""] {
            assert_eq!(Cube::from_bytes(bad), None);
        }
        let mut not_a_number = bytes.clone();
        not_a_number.splice(bytes.len() - 4.., f32::NAN.to_le_bytes());
        assert_eq!(Cube::from_bytes(&not_a_number), None);
    }

    #[test]
    fn what_is_not_a_table_is_refused() {
        let with = |lines: &str| Cube::parse(lines.as_bytes()).map(|_| ());
        assert_eq!(with(""), Err(CubeError::Size));
        assert_eq!(with("0 0 0\nLUT_3D_SIZE 2"), Err(CubeError::Size));
        assert_eq!(with("LUT_3D_SIZE 66"), Err(CubeError::Size));
        assert_eq!(with("LUT_3D_SIZE 1"), Err(CubeError::Size));
        assert_eq!(with("LUT_3D_SIZE 99999999999999999999"), Err(CubeError::Size));
        assert_eq!(with("LUT_1D_SIZE 2\nLUT_3D_SIZE 2"), Err(CubeError::Size), "a curve and a cube in one file");
        assert_eq!(with("LUT_1D_SIZE 2\nDOMAIN_MAX 0 1 1\n0 0 0\n1 1 1"), Err(CubeError::Size));
        assert_eq!(with("LUT_1D_SIZE 2\n0 0 0"), Err(CubeError::Length { expected: 2, found: 1 }));
        assert_eq!(with("LUT_1D_SIZE 2\n0 0 0\n1 1 1\n1 1 1"), Err(CubeError::Length { expected: 2, found: 3 }));
        for line in ["0 0", "0 0 0 0", "0 0 nan", "0 0 1e9", "0 0 0x1", "-inf 0 0"] {
            assert_eq!(with(&format!("LUT_1D_SIZE 2\n{line}\n1 1 1")), Err(CubeError::Number(2)), "{line}");
        }
        assert_eq!(with("LUT_1D_SIZE 2\nNaN 0 0\n1 1 1"), Err(CubeError::Line(2)));
        assert_eq!(with("LUT_1D_SIZE 2\n0 0 0\nTITLE \"late\"\n1 1 1"), Err(CubeError::Line(3)));
        assert_eq!(with("<html>"), Err(CubeError::Line(1)));
        assert_eq!(Cube::parse(b"ELUT\0").map(|_| ()), Err(CubeError::NotText));
        assert_eq!(Cube::parse(&[0xff, 0xfe]).map(|_| ()), Err(CubeError::Line(1)));
        let latin = Cube::parse(b"TITLE \"\xa9 Me\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1").expect("a table");
        assert_eq!(latin.1.as_deref(), Some("\u{fffd} Me"));
        assert_eq!(Cube::parse(&vec![b'\n'; MAX_CUBE_TEXT + 1]).map(|_| ()), Err(CubeError::TooLarge));
    }
}
