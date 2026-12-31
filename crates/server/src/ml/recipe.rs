//! Files made of pieces of another one, as a recipe says: a change of a published model without publishing it again.
//!
//! A recipe is a list of pieces, each beginning with a number: twice the length of the piece, plus one when its bytes
//! follow. Other pieces are of the published file, and a second number says where: how far behind the end of the last
//! such piece, twice that, or before it, twice that less one. Numbers are in LEB128. `scripts/subject-model.py` writes
//! one.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

/// Reads the file that `recipe` makes of `source`, a piece at a time.
pub(super) struct Joined<'a> {
    source: File,
    /// How long `source` is.
    size: u64,
    recipe: &'a [u8],
    /// Where the last piece of `source` ended.
    end: u64,
    /// What is left of the piece being read.
    piece: Piece<'a>,
}

enum Piece<'a> {
    Source(u64),
    Given(&'a [u8]),
}

impl<'a> Joined<'a> {
    pub(super) fn new(source: File, recipe: &'a [u8]) -> io::Result<Self> {
        let size = source.metadata()?.len();
        Ok(Self { source, size, recipe, end: 0, piece: Piece::Given(&[]) })
    }

    /// Goes to the next piece, which is not empty.
    fn advance(&mut self) -> io::Result<()> {
        let head = self.number()?;
        let length = head >> 1;
        if length == 0 {
            return Err(broken("a piece is empty"));
        }
        if head & 1 == 1 {
            let given = usize::try_from(length).ok().and_then(|length| self.recipe.split_at_checked(length));
            let (given, rest) = given.ok_or_else(|| broken("it ends within a piece"))?;
            (self.piece, self.recipe) = (Piece::Given(given), rest);
            return Ok(());
        }
        let step = self.number()?;
        let (far, half) = (step & 1, step >> 1);
        let start = if far == 0 { self.end.checked_add(half) } else { self.end.checked_sub(half + 1) };
        let place = start.and_then(|start| Some((start, start.checked_add(length)?)));
        let (start, end) = place.filter(|(_, end)| *end <= self.size).ok_or_else(|| broken("a piece is not there"))?;
        self.source.seek(SeekFrom::Start(start))?;
        (self.piece, self.end) = (Piece::Source(length), end);
        Ok(())
    }

    fn number(&mut self) -> io::Result<u64> {
        let mut value = 0;
        for shift in (0..63).step_by(7) {
            let (&byte, rest) = self.recipe.split_first().ok_or_else(|| broken("it ends within a number"))?;
            self.recipe = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(broken("a number is too long"))
    }
}

impl Read for Joined<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if matches!(self.piece, Piece::Source(0) | Piece::Given([])) {
            if self.recipe.is_empty() {
                return Ok(0);
            }
            self.advance()?;
        }
        match &mut self.piece {
            Piece::Given(left) => left.read(buffer),
            Piece::Source(left) => {
                let read = (&self.source).take(*left).read(buffer)?;
                if read == 0 && !buffer.is_empty() {
                    return Err(broken("the published file became shorter"));
                }
                *left -= u64::try_from(read).map_err(io::Error::other)?;
                Ok(read)
            }
        }
    }
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the recipe does not fit the published file: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(source: &[u8], recipe: &[u8]) -> Result<Vec<u8>, String> {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("published");
        std::fs::write(&path, source).expect("written");
        let mut made = Vec::new();
        Joined::new(File::open(path).expect("open"), recipe)
            .and_then(|mut joined| joined.read_to_end(&mut made))
            .map_err(|error| error.to_string())?;
        Ok(made)
    }

    #[test]
    fn joins_pieces_of_the_file_and_given_bytes() {
        // Three bytes from 2 on, "xy", two from 7 on, which is 2 behind 5, and all from 0 on, which is 9 before 9.
        let recipe = [&[6, 4, 5][..], b"xy", &[4, 4, 18, 17]].concat();
        assert_eq!(joined(b"012345678", &recipe), Ok(b"234xy78012345678".to_vec()));
        assert_eq!(joined(b"012345678", &[]), Ok(Vec::new()));

        // Numbers of two bytes: 200 bytes from 100 on.
        let long: Vec<u8> = (0..=255).chain(0..=255).collect();
        assert_eq!(joined(&long, &[0x90, 0x03, 0xc8, 0x01]).as_deref(), Ok(&long[100..300]));
    }

    #[test]
    fn a_recipe_that_does_not_fit_is_an_error() {
        let far = [&[2][..], &[0xff; 8], &[0x7f]].concat();
        for (recipe, reason) in [
            (&[8, 14][..], "a piece is not there"),
            (&[2, 1], "a piece is not there"),
            (&[4, 2, 2, 9], "a piece is not there"),
            (&far, "a piece is not there"),
            (&[0], "a piece is empty"),
            (&[1], "a piece is empty"),
            (&[7, b'x'], "it ends within a piece"),
            (&[2], "it ends within a number"),
            (&[0x80], "it ends within a number"),
            (&[0xff; 12], "a number is too long"),
        ] {
            let expected = format!("the recipe does not fit the published file: {reason}");
            assert_eq!(joined(b"0123456789", recipe), Err(expected), "{recipe:?}");
        }
    }

    #[test]
    fn reads_no_more_than_the_buffer_takes() {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("published");
        std::fs::write(&path, b"0123456789").expect("written");
        let mut made = Joined::new(File::open(path).expect("open"), &[20, 0, 5, b'a', b'b']).expect("begun");
        let (mut buffer, mut all) = ([0; 3], Vec::new());
        assert_eq!(made.read(&mut []).expect("nothing"), 0);
        loop {
            let read = made.read(&mut buffer).expect("read");
            if read == 0 {
                break;
            }
            all.extend_from_slice(&buffer[..read]);
        }
        assert_eq!(all, b"0123456789ab");
    }
}
