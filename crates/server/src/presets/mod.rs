//! Presets from files: what a file holds and why it may hold nothing. Everything in one is untrusted: it is read within
//! limits, and names in it are only ever shown.

use elea_color::{Cube, CubeError, MAX_CUBE_TEXT};
use elea_protocol::{Adjustments, Look, PresetFailure, PresetFailureReason, PresetNote};

mod archive;
mod camera_raw;
mod dng;
mod template;
mod xmp;

use camera_raw::Settings;

/// The most bytes of a preset as text; one with a table of its own takes a few megabytes.
const MAX_TEXT: usize = 8 * 1024 * 1024;
const MAX_DNG: usize = 64 * 1024 * 1024;
/// The longest name of a preset or a group, in characters.
const MAX_NAME: usize = 100;

/// A preset as a file describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    pub group: Option<String>,
    /// A look in them has no table yet when there is a `cube`: the store names it.
    pub adjustments: Adjustments,
    pub notes: Vec<PresetNote>,
    pub cube: Option<Cube>,
}

/// Why a file gives no preset.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Refusal {
    reason: PresetFailureReason,
    notes: Vec<PresetNote>,
}

impl From<PresetFailureReason> for Refusal {
    fn from(reason: PresetFailureReason) -> Self {
        Self { reason, notes: Vec::new() }
    }
}

/// What a file holds.
#[derive(Debug, Default)]
pub struct Contents {
    pub found: Vec<(String, Found)>,
    pub failed: Vec<PresetFailure>,
    /// Files in an archive that are something else.
    pub ignored: u32,
}

impl Contents {
    fn add(&mut self, file: &str, read: Result<Found, Refusal>) {
        let file = title(base(file)).unwrap_or_else(|| "?".to_owned());
        match read {
            Ok(found) => self.found.push((file, found)),
            Err(Refusal { reason, notes }) => self.failed.push(PresetFailure { file, reason, notes }),
        }
    }
}

/// What a file says of itself.
#[derive(Debug, Default)]
struct Origin {
    name: Option<String>,
    group: Option<String>,
}

/// Reads the presets in a file, with their names in `language` where they have several.
pub fn read(file: &str, bytes: &[u8], language: Option<&str>) -> Contents {
    if extension(file) == "zip" {
        return archive::read(file, bytes, language);
    }
    let mut contents = Contents::default();
    let refusal = if is_archive(file) { PresetFailureReason::Archive } else { PresetFailureReason::NotAPreset };
    contents.add(
        file,
        match limit(&extension(file)) {
            Some(limit) if bytes.len() > limit => Err(PresetFailureReason::TooLarge.into()),
            Some(_) => read_one(file, bytes, language),
            None => Err(refusal.into()),
        },
    );
    contents
}

/// The most bytes of a file by its ending; `None` when it is nothing that is read.
fn limit(extension: &str) -> Option<usize> {
    match extension {
        "xmp" | "lrtemplate" => Some(MAX_TEXT),
        "cube" => Some(MAX_CUBE_TEXT),
        "dng" => Some(MAX_DNG),
        // Only refused with a better reason.
        "dcp" => Some(usize::MAX),
        _ => None,
    }
}

fn is_archive(file: &str) -> bool {
    matches!(extension(file).as_str(), "zip" | "rar" | "7z" | "tar" | "gz" | "tgz")
}

fn read_one(file: &str, bytes: &[u8], language: Option<&str>) -> Result<Found, Refusal> {
    let text = |bytes| std::str::from_utf8(bytes).map_err(|_| Refusal::from(PresetFailureReason::Damaged));
    let settings = match extension(file).as_str() {
        "cube" => return look(file, bytes),
        "dcp" => return Err(PresetFailureReason::Profile.into()),
        "xmp" => xmp::read(text(bytes)?.trim_start_matches('\u{feff}'), language),
        "dng" => {
            let packet = dng::xmp(bytes).ok_or(PresetFailureReason::NotAPreset)?;
            // Programs leave room behind it.
            xmp::read(text(packet)?.trim_end_matches('\0'), language)
        }
        _ => template::read(&String::from_utf8_lossy(bytes)),
    };
    let (settings, origin): (Settings, Origin) = settings?;
    let (adjustments, notes) = settings.mapped()?;
    let name = origin.name.or_else(|| title(stem(file))).unwrap_or_else(|| "Preset".to_owned());
    Ok(Found { name, group: origin.group, adjustments, notes, cube: None })
}

/// A preset that is nothing but the look of a `.cube` file.
fn look(file: &str, bytes: &[u8]) -> Result<Found, Refusal> {
    let (cube, own) = Cube::parse(bytes).map_err(|error| match error {
        CubeError::TooLarge => PresetFailureReason::TooLarge,
        CubeError::NotText => PresetFailureReason::NotAPreset,
        CubeError::Line(_) | CubeError::Number(_) | CubeError::Size | CubeError::Length { .. } => {
            PresetFailureReason::Damaged
        }
    })?;
    // Many programs leave a title of their own, all the same; the file is what somebody named.
    let name = title(stem(file)).or_else(|| title(&own?)).unwrap_or_else(|| "LUT".to_owned());
    let look = Look { name: name.clone(), lut: None, strength: 100.0 };
    Ok(Found {
        name,
        group: None,
        adjustments: Adjustments { look: Some(look), ..Adjustments::default() },
        notes: Vec::new(),
        cube: Some(cube),
    })
}

/// A name as it may be stored: on one line and not too long. `None` when nothing is left.
fn title(text: &str) -> Option<String> {
    // Names Adobe translates are a key and a text: `$$$/Preset/Warm=Warm`.
    let text = text.strip_prefix("$$$/").and_then(|key| key.split_once('=')).map_or(text, |(_, text)| text);
    let line: String = text.chars().map(|char| if char.is_control() { ' ' } else { char }).collect();
    let name: String = line.trim().chars().take(MAX_NAME).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The part of a path that names the file.
fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The name of the innermost folder.
fn folder(path: &str) -> Option<&str> {
    let (folders, _) = path.rsplit_once(['/', '\\'])?;
    Some(base(folders))
}

fn stem(path: &str) -> &str {
    let base = base(path);
    base.rsplit_once('.').map_or(base, |(stem, _)| stem)
}

fn extension(path: &str) -> String {
    base(path).rsplit_once('.').map_or_else(String::new, |(_, extension)| extension.to_ascii_lowercase())
}

#[cfg(test)]
mod pairs;
#[cfg(test)]
mod sheets;
#[cfg(test)]
mod tests;
