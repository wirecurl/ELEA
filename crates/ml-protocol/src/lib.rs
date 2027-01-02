//! The messages between the Elea server and `elea-ml`, the process that runs the machine-learning models and reads QR
//! codes.
//!
//! The server writes [`Request`]s to the standard input of `elea-ml`, which answers each with a [`Response`] of the
//! same id on its standard output, in the order they finish. Every message is a frame: its length as a 32-bit
//! big-endian number, then that many bytes of JSON. Another model family adds its own calls and outcomes and leaves
//! those here as they are.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The longest frame either side sends or accepts. A request carries paths and a short text, a response at most the
/// maps of [`MAX_PERSONS`] persons and the one of all.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

/// The most faces one photo answers with, the largest first: what a frame holds, and more than a household names.
pub const MAX_FACES: usize = 80;

/// The most lines and characters of text one photo answers with: a densely printed page, and what a frame holds.
pub const MAX_LINES: usize = 400;
pub const MAX_CHARACTERS: usize = 20_000;

/// The most QR codes one photo answers with, and the most characters one of them holds by its standard.
pub const MAX_CODES: usize = 20;
pub const MAX_CODE_CHARACTERS: usize = 7_089;

/// The longest side of the map of a subject or the sky, in pixels.
pub const MAP_SIDE: u32 = 512;

/// The most persons one photo answers with, the largest first: more than a menu shows at once.
pub const MAX_PERSONS: usize = 10;

/// The length prefix of a frame.
pub const PREFIX: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    /// Chosen by the server, unique among its requests in flight.
    pub id: u64,
    pub call: Call,
}

/// What the server asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Call {
    /// The SigLIP 2 embedding of a photo, a JPEG at `image`, with the image tower in `model`.
    EmbedImage { model: ModelFile, image: PathBuf },
    /// The SigLIP 2 embedding of a search text, with the text tower in `model` and its `tokenizer`.
    EmbedText { model: ModelFile, tokenizer: ModelFile, text: String },
    /// The faces in a photo, an upright JPEG at `image`, found with the SCRFD model in `detector` and embedded with the
    /// `ArcFace` model in `recogniser`.
    FindFaces { detector: ModelFile, recogniser: ModelFile, image: PathBuf },
    /// The lines of text in a photo, an upright JPEG at `image`, found with the PP-OCR model in `detector` and read with
    /// the one in `recogniser`, whose configuration in `characters` lists the characters it knows.
    ReadText { detector: ModelFile, recogniser: ModelFile, characters: ModelFile, image: PathBuf },
    /// The QR codes in a photo, an upright JPEG at `image`. It takes no model.
    ReadCodes { image: PathBuf },
    /// Where the subject of a photo is, an upright JPEG at `image`, found with the `BiRefNet` model in `model`.
    /// Somebody waits for it, so the other calls on photos give way.
    FindSubject { model: ModelFile, image: PathBuf },
    /// Where the sky of a photo is, an upright JPEG at `image`, found with the `EoMT` model in `finder` and drawn to
    /// its edges with the sky segmentation model in `drawer`. Goes first like a subject.
    FindSky { finder: ModelFile, drawer: ModelFile, image: PathBuf },
    /// Where each person in a photo is, an upright JPEG at `image`, found with the `EoMT` model in `finder`. Goes first
    /// like a subject.
    FindPersons { finder: ModelFile, image: PathBuf },
}

/// A file of a model, which `elea-ml` checks against its SHA-256 before it loads it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelFile {
    pub path: PathBuf,
    /// Lowercase hex.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Response {
    /// The id of the request this answers.
    pub id: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Outcome {
    /// An embedding of unit length.
    Embedding {
        values: Vec<f32>,
    },
    /// At most [`MAX_FACES`], the largest first.
    Faces {
        faces: Vec<Face>,
    },
    /// At most [`MAX_LINES`] with [`MAX_CHARACTERS`] in all, as they are read.
    Text {
        lines: Vec<TextLine>,
    },
    /// At most [`MAX_CODES`] of up to [`MAX_CODE_CHARACTERS`] each.
    Codes {
        codes: Vec<Code>,
    },
    /// A PNG in 8-bit grey as base64, of the shape of the photo and at most [`MAP_SIDE`] long: 255 where it is all
    /// subject or sky, 0 where it is none. `None` for a photo without a clear one.
    Subject {
        map: Option<String>,
    },
    /// At most [`MAX_PERSONS`], from left to right. Where two meet, their maps fade into each other.
    Persons {
        persons: Vec<Person>,
        /// As that of [`Outcome::Subject`], of everybody, also those who are not among `persons` as they are too many or too
        /// small. Only with at least two `persons`.
        everyone: Option<String>,
    },
    Failed {
        failure: Failure,
        message: String,
    },
}

/// A face in a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Face {
    /// The box around the face within the photo, as fractions of its width and height.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// The shorter side of the box in pixels of the image.
    pub pixels: f32,
    /// How sure the detector is, from 0 to 1.
    pub score: f32,
    /// The length of the embedding before it was scaled: short for faces that are blurred, turned away or covered.
    pub clarity: f32,
    /// Of unit length; the cosine of two says how alike the faces are.
    pub embedding: Vec<f32>,
}

/// A person in a photo: where somebody is, not who.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Person {
    /// As that of [`Outcome::Subject`].
    pub map: String,
    /// The box around the person within the photo, as fractions of its width and height.
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// A line of text in a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextLine {
    /// Its words with one space between them.
    pub text: String,
    /// How sure the model is of the characters, from 0 to 1.
    pub confidence: f32,
    /// The rectangle around the line, x and y as fractions of the photo's width and height: from where the text begins
    /// along its upper edge and back along its lower one. It may reach beyond the photo.
    pub corners: [[f32; 2]; 4],
    /// Where each word begins and ends, as fractions of the line's length.
    pub words: Vec<[f32; 2]>,
    /// Whether it stands beside the line before, in the same row.
    pub goes_on: bool,
}

/// A QR code in a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Code {
    /// What it says, as it stands there: whoever made the code chose it.
    pub text: String,
    /// The corners of the code, x and y as fractions of the photo's width and height, from its upper left one on
    /// clockwise as the code is meant to be read. They may lie a little beyond the photo.
    pub corners: [[f32; 2]; 4],
}

/// Why a call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    /// A model file is missing, has another SHA-256 or does not load.
    ModelDamaged,
    /// The image cannot be read or decoded.
    ImageUnreadable,
    /// ONNX Runtime cannot be loaded or failed to run the model.
    Runtime,
    /// Too little memory is free for the model. Nothing was tried.
    NotEnoughMemory,
}

/// Why a frame cannot be read.
#[derive(Debug)]
pub enum FrameError {
    /// The length prefix announces more than [`MAX_FRAME`] bytes.
    TooLong(usize),
    /// The bytes are not the JSON of the expected message.
    Json(serde_json::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong(length) => write!(f, "a frame of {length} bytes is longer than {MAX_FRAME}"),
            Self::Json(error) => write!(f, "a frame is not a valid message: {error}"),
        }
    }
}

impl std::error::Error for FrameError {}

/// The frame of `message`: its length prefix and its JSON.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>, FrameError> {
    let json = serde_json::to_vec(message).map_err(FrameError::Json)?;
    let length =
        u32::try_from(json.len()).ok().filter(|_| json.len() <= MAX_FRAME).ok_or(FrameError::TooLong(json.len()))?;
    let mut frame = Vec::with_capacity(PREFIX + json.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&json);
    Ok(frame)
}

/// The length of the JSON that follows a prefix.
pub fn length(prefix: [u8; PREFIX]) -> Result<usize, FrameError> {
    let length = usize::try_from(u32::from_be_bytes(prefix)).unwrap_or(usize::MAX);
    if length > MAX_FRAME { Err(FrameError::TooLong(length)) } else { Ok(length) }
}

/// The message in the JSON of a frame.
pub fn decode<T: DeserializeOwned>(json: &[u8]) -> Result<T, FrameError> {
    serde_json::from_slice(json).map_err(FrameError::Json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<T: Serialize + DeserializeOwned>(message: &T) -> T {
        let frame = encode(message).expect("encoded");
        let prefix: [u8; PREFIX] = frame[..PREFIX].try_into().expect("prefix");
        assert_eq!(length(prefix).expect("length"), frame.len() - PREFIX);
        decode(&frame[PREFIX..]).expect("decoded")
    }

    #[test]
    fn requests_and_responses_survive_a_frame() {
        let model = ModelFile { path: "/derived/models/visual.onnx".into(), sha256: "ab".repeat(32) };
        let request = Request { id: 7, call: Call::EmbedImage { model, image: "/derived/a/preview.jpg".into() } };
        assert_eq!(round_trip(&request), request);
        let response = Response { id: 7, outcome: Outcome::Embedding { values: vec![0.6, -0.8] } };
        assert_eq!(round_trip(&response), response);
        let failed = Response {
            id: 8,
            outcome: Outcome::Failed { failure: Failure::ImageUnreadable, message: "not a JPEG".into() },
        };
        assert_eq!(round_trip(&failed), failed);
    }

    #[test]
    fn a_response_full_of_faces_fits_a_frame() {
        let face = Face {
            left: 0.123_456_78,
            top: 0.123_456_78,
            width: 0.123_456_78,
            height: 0.123_456_78,
            pixels: 123.456_78,
            score: 0.123_456_78,
            clarity: 12.345_678,
            embedding: vec![-0.001_234_567_8; 512],
        };
        let response = Response { id: u64::MAX, outcome: Outcome::Faces { faces: vec![face; MAX_FACES] } };
        assert_eq!(round_trip(&response), response);
    }

    #[test]
    fn a_response_full_of_text_fits_a_frame() {
        let words = MAX_CHARACTERS / MAX_LINES / 2;
        let line = TextLine {
            // A word of one character that takes four bytes, and its space.
            text: vec!["\u{1f6c5}"; words].join(" "),
            confidence: 0.123_456_78,
            corners: [[-0.012_345_678; 2]; 4],
            words: vec![[0.012_345_678; 2]; words],
            goes_on: false,
        };
        let response = Response { id: u64::MAX, outcome: Outcome::Text { lines: vec![line; MAX_LINES] } };
        assert_eq!(round_trip(&response), response);
    }

    #[test]
    fn a_response_full_of_codes_fits_a_frame() {
        // A code of bytes holds up to 2953, and JSON writes a control character with six.
        for text in ["\u{1}".repeat(2_953), "7".repeat(MAX_CODE_CHARACTERS)] {
            let code = Code { text, corners: [[-0.012_345_678; 2]; 4] };
            let response = Response { id: u64::MAX, outcome: Outcome::Codes { codes: vec![code; MAX_CODES] } };
            assert_eq!(round_trip(&response), response);
        }
    }

    #[test]
    fn maps_that_hardly_compress_fit_a_frame() {
        // A pixel takes a byte and base64 four for three; the rest of a PNG is far below a kilobyte.
        let map = "A".repeat((usize::try_from(MAP_SIDE * MAP_SIDE).expect("small") + 1024) * 4 / 3);
        let side = 0.123_456_78;
        let person = Person { map: map.clone(), left: side, top: side, width: side, height: side };
        for outcome in [
            Outcome::Subject { map: Some(map.clone()) },
            Outcome::Persons { persons: vec![person; MAX_PERSONS], everyone: Some(map) },
        ] {
            let response = Response { id: u64::MAX, outcome };
            assert_eq!(round_trip(&response), response);
        }
    }

    #[test]
    fn the_wire_format_is_camel_case_json_with_a_type_tag() {
        let request = Request {
            id: 1,
            call: Call::EmbedText {
                model: ModelFile { path: "/m/t.onnx".into(), sha256: "00".into() },
                tokenizer: ModelFile { path: "/m/t.json".into(), sha256: "11".into() },
                text: "Hund am Strand".into(),
            },
        };
        let frame = encode(&request).expect("encoded");
        assert_eq!(&frame[..PREFIX], &u32::try_from(frame.len() - PREFIX).expect("short").to_be_bytes());
        assert_eq!(
            std::str::from_utf8(&frame[PREFIX..]).expect("UTF-8"),
            r#"{"id":1,"call":{"type":"embedText","model":{"path":"/m/t.onnx","sha256":"00"},"tokenizer":{"path":"/m/t.json","sha256":"11"},"text":"Hund am Strand"}}"#
        );
    }

    #[test]
    fn oversized_and_malformed_frames_are_refused() {
        assert!(matches!(length([0, 0x40, 0, 1]), Err(FrameError::TooLong(4_194_305))));
        assert!(matches!(length([0xff; 4]), Err(FrameError::TooLong(_))));
        assert_eq!(length([0, 0x40, 0, 0]).expect("the longest frame"), MAX_FRAME);
        let long = Response { id: 1, outcome: Outcome::Embedding { values: vec![0.123_456_78; 800_000] } };
        assert!(matches!(encode(&long), Err(FrameError::TooLong(_))));
        for json in [
            &b"{}"[..],
            br#"{"id":1,"call":{"type":"teleport"}}"#,
            br#"{"id":1,"outcome":{"type":"embedding","values":[],"extra":1}}"#,
            b"not json",
        ] {
            assert!(decode::<Request>(json).is_err() && decode::<Response>(json).is_err(), "{json:?}");
        }
    }
}
