//! `elea-ml` runs the machine-learning models of the Elea server, in a process of its own: a crash or the memory of
//! a model never reaches the server, and the server links no C library for them. It reads QR codes for the same reason,
//! as that takes much code that works on what strangers made.
//!
//! It reads requests from standard input and writes each response to standard output when it is ready, framed as
//! `elea_ml_protocol` describes. Every request runs on a thread of its own, so a search does not wait for a photo
//! being indexed; calls to the same model take turns. Standard input closing ends the process.

mod clip;
mod codes;
mod eomt;
mod faces;
mod map;
mod memory;
mod models;
mod persons;
mod photo;
mod sky;
mod subject;
mod text;

use std::io::{self, BufWriter, Read, Write};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread;

use elea_ml_protocol::{FrameError, PREFIX, Request, Response};

use crate::memory::Memory;
use crate::models::Models;

const USAGE: &str = "usage: elea-ml --threads <count> [--cgroup <directory of the cgroup that limits the memory>]";

fn main() -> ExitCode {
    let (threads, cgroup) = match parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let models = Arc::new(Models::new(threads, Memory::new(cgroup)));
    thread::spawn({
        let models = Arc::clone(&models);
        move || models.unload_idle()
    });
    let (sender, responses) = mpsc::channel::<Response>();
    let writer = thread::spawn(move || write_responses(&responses));

    let mut input = io::stdin().lock();
    loop {
        match read_request(&mut input) {
            Ok(Some(request)) => {
                let (models, sender) = (Arc::clone(&models), sender.clone());
                thread::spawn(move || {
                    let outcome = models.answer(request.call);
                    // The writer only stops when standard output is gone, and then nobody waits for the answer.
                    let _ = sender.send(Response { id: request.id, outcome });
                });
            }
            Ok(None) => break,
            Err(error) => {
                eprintln!("elea-ml: {error}");
                return ExitCode::from(2);
            }
        }
    }
    drop(sender);
    match writer.join() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            eprintln!("elea-ml: cannot write a response: {error}");
            ExitCode::FAILURE
        }
        Err(_) => ExitCode::FAILURE,
    }
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<(NonZeroUsize, Option<PathBuf>), String> {
    let args: Vec<String> = args.collect();
    let (count, cgroup) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--threads", count] => (count, None),
        ["--threads", count, "--cgroup", dir] => (count, Some(dir.into())),
        _ => return Err("expected --threads and a count".to_owned()),
    };
    let threads = count.parse().map_err(|_| format!("--threads takes a count from 1, not {count}"))?;
    Ok((threads, cgroup))
}

/// The next request, or `None` when standard input ended between two frames.
fn read_request(input: &mut impl Read) -> Result<Option<Request>, ReadError> {
    let mut prefix = [0; PREFIX];
    match input.read_exact(&mut prefix) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(ReadError::Io(error)),
    }
    let mut json = vec![0; elea_ml_protocol::length(prefix).map_err(ReadError::Frame)?];
    input.read_exact(&mut json).map_err(ReadError::Io)?;
    elea_ml_protocol::decode(&json).map(Some).map_err(ReadError::Frame)
}

#[derive(Debug)]
enum ReadError {
    Io(io::Error),
    Frame(FrameError),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cannot read a request: {error}"),
            Self::Frame(error) => write!(f, "cannot read a request: {error}"),
        }
    }
}

fn write_responses(responses: &mpsc::Receiver<Response>) -> io::Result<()> {
    let mut output = BufWriter::new(io::stdout().lock());
    for response in responses {
        let frame = elea_ml_protocol::encode(&response).map_err(io::Error::other)?;
        output.write_all(&frame)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use elea_ml_protocol::{Call, ModelFile};

    use super::*;

    fn args(args: &[&str]) -> Result<(NonZeroUsize, Option<PathBuf>), String> {
        parse_args(args.iter().map(|&arg| arg.to_owned()))
    }

    #[test]
    fn takes_a_thread_count_and_the_cgroup() {
        let four = NonZeroUsize::new(4).expect("non-zero");
        assert_eq!(args(&["--threads", "4"]), Ok((four, None)));
        assert_eq!(args(&["--threads", "4", "--cgroup", "/sys/fs/cgroup"]), Ok((four, Some("/sys/fs/cgroup".into()))));
        for wrong in [
            &[][..],
            &["--threads"],
            &["--threads", "0"],
            &["--threads", "x"],
            &["--threads", "2", "3"],
            &["--threads", "2", "--cgroup"],
        ] {
            assert!(args(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn reads_frames_until_the_input_ends() {
        let request = Request {
            id: 3,
            call: Call::EmbedImage {
                model: ModelFile { path: "/m.onnx".into(), sha256: "00".into() },
                image: "/a.jpg".into(),
            },
        };
        let mut input = elea_ml_protocol::encode(&request).expect("encoded");
        let mut reader = input.as_slice();
        assert_eq!(read_request(&mut reader).expect("read"), Some(request));
        assert_eq!(read_request(&mut reader).expect("the end"), None);

        input.truncate(input.len() - 1);
        assert!(matches!(read_request(&mut input.as_slice()), Err(ReadError::Io(_))), "a frame cut short");
        assert!(matches!(read_request(&mut &[0xff_u8; 8][..]), Err(ReadError::Frame(FrameError::TooLong(_)))));
        let garbage = [&2_u32.to_be_bytes()[..], b"{}"].concat();
        assert!(matches!(read_request(&mut garbage.as_slice()), Err(ReadError::Frame(FrameError::Json(_)))));
    }
}
