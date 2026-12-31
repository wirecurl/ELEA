//! Developing the sensor data of camera files with `elea-raw`, a program of its own around `LibRaw`.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::Media;
use crate::confine::{Reach, Share};
use crate::error::{Error, Tool};
use crate::files::{persist, private, regular_file};
use crate::metadata::Orientation;
use crate::process::Run;
use crate::raster::{Depth, Kind, Raster};

/// `elea-raw` keeps every photo of up to 100 megapixels below it and refuses what needs more.
const MEMORY: u64 = 768 * 1024 * 1024;
/// Those of Fujifilm take a minute where the processor is slow.
const TIMEOUT: Duration = Duration::from_secs(600);

/// How large a photo is developed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    Full,
    /// Half as wide and high, in a fraction of the time.
    Half,
}

/// What it takes to read a developed picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Developed {
    /// As the sensor lies, before the picture is turned by `orientation`.
    pub width: u32,
    pub height: u32,
    pub orientation: Orientation,
    /// Where each channel is full, of 1. Light beyond the least of them has lost its colour.
    pub full: [f32; 3],
    /// Takes a colour of the camera to linear sRGB.
    pub matrix: [[f32; 3]; 3],
}

/// Why the sensor data of a file is of no use. The photo keeps the picture it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
pub enum Refusal {
    #[error("the camera or its format is not known")]
    Unsupported,
    #[error("the file is damaged")]
    Damaged,
    #[error("the photo is too large")]
    TooLarge,
    /// The camera changed parts of it each in its own way, for example, or the picture is not of this data.
    #[error("the picture does not follow from the sensor data")]
    #[serde(skip)]
    Unlike,
}

/// What `elea-raw` prints.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Answer {
    Refused { refused: Refusal },
    Developed { width: u32, height: u32, orientation: u64, full: [f32; 3], matrix: [[f32; 3]; 3] },
}

impl Media {
    /// Develops the sensor data of a camera file into `picture`, in vips' own format: three channels of 16 bits with
    /// linear light in the colours of the camera, balanced for the white of the shot. A file that cannot be developed
    /// fails with [`Error::Undeveloped`].
    pub async fn develop(&self, raw: &Path, scale: Scale, picture: &Path) -> Result<Developed, Error> {
        if self.runner.strangers {
            return Err(Refusal::Unsupported.into());
        }
        let raw = regular_file(raw).await?;
        let work = self.work_dir()?;
        let output = work.path().join("developed.v");
        let scale = match scale {
            Scale::Full => "full",
            Scale::Half => "half",
        };
        let run = Run {
            tool: Tool::Raw,
            program: &self.tools.raw,
            reach: Reach { read: &[&raw], work: Some(work.path()) },
            args: &[OsString::from(scale), raw.clone().into(), output.clone().into()],
            // Each thread's own arena takes 64 MiB of the address space.
            envs: &[("OMP_NUM_THREADS", self.limits.threads_per_job.to_string()), ("MALLOC_ARENA_MAX", "1".to_owned())],
            share: Share { memory: Some(MEMORY), ..Share::default() },
            timeout: TIMEOUT,
        };
        let developed = parse(&self.runner.run(run).await?)?;
        let raster = Raster::read(&output)?;
        let expected = Raster {
            width: developed.width,
            height: developed.height,
            channels: 3,
            depth: Some(Depth::Sixteen),
            kind: Kind::Rgb,
        };
        if raster != expected {
            return Err(unexpected("a picture unlike what it says of it"));
        }
        persist(&output, picture, private()).await?;
        Ok(developed)
    }
}

fn parse(answer: &[u8]) -> Result<Developed, Error> {
    let answer = serde_json::from_slice(answer).map_err(|error| unexpected(&error.to_string()))?;
    let (width, height, orientation, full, matrix) = match answer {
        Answer::Refused { refused } => return Err(refused.into()),
        Answer::Developed { width, height, orientation, full, matrix } => (width, height, orientation, full, matrix),
    };
    let orientation = Orientation::from_exif(orientation).ok_or_else(|| unexpected("no such orientation"))?;
    if !full.iter().all(|&full| full > 0.0 && full <= 1.0) || !matrix.as_flattened().iter().all(|part| part.is_finite())
    {
        return Err(unexpected("colours beyond all bounds"));
    }
    Ok(Developed { width, height, orientation, full, matrix })
}

fn unexpected(message: &str) -> Error {
    Error::Output { tool: Tool::Raw, message: message.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(orientation: u32, full: &str, part: &str) -> String {
        format!(
            r#"{{"width":3,"height":2,"orientation":{orientation},"full":[1,{full},0.75],"matrix":[[1,0,0],[0,1,0],[0,{part},1]]}}"#
        )
    }

    #[test]
    fn an_answer_is_read_or_refused() {
        let developed = parse(answer(6, "0.5", "-0.25").as_bytes()).expect("an answer");
        assert_eq!((developed.width, developed.height, developed.orientation), (3, 2, Orientation::Rotate90));
        assert_eq!((developed.full, developed.matrix[2]), ([1.0, 0.5, 0.75], [0.0, -0.25, 1.0]));
        for (word, refusal) in
            [("unsupported", Refusal::Unsupported), ("damaged", Refusal::Damaged), ("tooLarge", Refusal::TooLarge)]
        {
            let refused = parse(format!(r#"{{"refused":"{word}"}}"#).as_bytes());
            assert!(matches!(refused, Err(Error::Undeveloped(is)) if is == refusal), "{refused:?}");
        }
    }

    #[test]
    fn an_answer_that_makes_no_sense_is_an_error() {
        let wrong = [
            String::new(),
            "{}".into(),
            r#"{"refused":"tired"}"#.into(),
            answer(0, "0.5", "0"),
            answer(9, "0.5", "0"),
            answer(1, "0", "0"),
            answer(1, "1.5", "0"),
            // Beyond what the numbers can hold, it becomes infinite.
            answer(1, "0.5", "1e300"),
        ];
        for text in wrong {
            let result = parse(text.as_bytes());
            assert!(matches!(result, Err(Error::Output { tool: Tool::Raw, .. })), "{text}: {result:?}");
        }
    }
}
