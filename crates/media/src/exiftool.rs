//! A long-lived exiftool process, driven through `-stay_open` so Perl starts once, not per file.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout};
use tokio::sync::Mutex;

use crate::error::{Error, Tool};
use crate::process::{command, spawn_error, stderr_tail};

const TIMEOUT: Duration = Duration::from_secs(60);
const OUTPUT_LIMIT: usize = 64 * 1024 * 1024;

/// The options for reading metadata: JSON with family 1 group names, numeric values, duplicates
/// kept, and without the file system's own properties (name, directory, dates, permissions).
const READ_OPTIONS: &[&str] = &["-json", "-n", "-G1", "-a", "--System:all", "-api", "LargeFileSupport=1"];

#[derive(Debug)]
pub(crate) struct ExifTool {
    program: PathBuf,
    /// Whether it reads files of strangers. Then each file gets a process of its own.
    confined: bool,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    process: Option<Process>,
    sequence: u64,
}

pub(crate) struct Response {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ExifTool {
    pub fn new(program: PathBuf, confined: bool) -> Self {
        Self { program, confined, state: Mutex::new(State::default()) }
    }

    /// Reads the metadata of one file as exiftool's JSON object for it.
    pub async fn read(&self, path: &Path) -> Result<Map<String, Value>, Error> {
        let path = argument(path)?;
        let mut args = READ_OPTIONS.to_vec();
        args.push(path);
        let response = self.execute(&args).await?;
        single_object(&response)
    }

    /// Sets the EXIF orientation of a file Elea wrote itself.
    pub async fn write_orientation(&self, path: &Path, orientation: u8) -> Result<(), Error> {
        self.write(path, &[format!("-IFD0:Orientation={orientation}")]).await
    }

    /// Runs the assignments `tags`, with numeric values and without line breaks, on a file Elea wrote itself. exiftool
    /// writes another file and puts it in place, so an error leaves the file as it was.
    pub async fn write(&self, path: &Path, tags: &[String]) -> Result<(), Error> {
        let path = argument(path)?;
        let mut args = vec!["-n", "-overwrite_original"];
        args.extend(tags.iter().map(String::as_str));
        args.push(path);
        let response = self.execute(&args).await?;
        if String::from_utf8_lossy(&response.stdout).contains("1 image files updated") {
            Ok(())
        } else {
            Err(Error::Failed {
                tool: Tool::ExifTool,
                status: "no file updated".into(),
                stderr: stderr_tail(&response.stderr),
            })
        }
    }

    /// Runs one command in the long-lived process, starting it first if it is not running.
    async fn execute(&self, args: &[&str]) -> Result<Response, Error> {
        let mut state = self.state.lock().await;
        state.sequence += 1;
        let sequence = state.sequence;
        let running = state.process.take().and_then(|mut process| process.is_running().then_some(process));
        let mut process = match running {
            Some(process) => process,
            None => Process::spawn(&self.program, self.confined)?,
        };
        // A process that timed out or failed mid-command is dropped, which kills it.
        let response = tokio::time::timeout(TIMEOUT, process.command(sequence, args))
            .await
            .map_err(|_| Error::Timeout { tool: Tool::ExifTool, timeout: TIMEOUT })??;
        state.process = (!self.confined).then_some(process);
        Ok(response)
    }
}

/// A path as one line of exiftool's argument file: absolute, so it cannot be read as an option,
/// and without line breaks, which would end the argument.
fn argument(path: &Path) -> Result<&str, Error> {
    match path.to_str() {
        Some(text) if path.is_absolute() && !text.contains(['\n', '\r']) && text.trim_end() == text => Ok(text),
        _ => Err(Error::UnsafePath { path: path.to_path_buf() }),
    }
}

fn single_object(response: &Response) -> Result<Map<String, Value>, Error> {
    if response.stdout.iter().all(u8::is_ascii_whitespace) {
        return Err(Error::Unreadable { message: stderr_tail(&response.stderr) });
    }
    let value: Value = serde_json::from_slice(&response.stdout)
        .map_err(|error| Error::Output { tool: Tool::ExifTool, message: error.to_string() })?;
    let Value::Array(items) = value else {
        return Err(Error::Output { tool: Tool::ExifTool, message: "expected a JSON array".into() });
    };
    let mut items = items.into_iter();
    let (Some(Value::Object(mut object)), None) = (items.next(), items.next()) else {
        return Err(Error::Output { tool: Tool::ExifTool, message: "expected exactly one object".into() });
    };
    if let Some(message) = object.get("ExifTool:Error").and_then(Value::as_str) {
        return Err(Error::Unreadable { message: message.to_owned() });
    }
    object.remove("SourceFile");
    Ok(object)
}

#[derive(Debug)]
struct Process {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    stderr: BufReader<ChildStderr>,
}

impl Process {
    fn spawn(program: &Path, confined: bool) -> Result<Self, Error> {
        let mut child = command(program, confined)
            .args(["-stay_open", "True", "-@", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| spawn_error(Tool::ExifTool, program, source))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::Output { tool: Tool::ExifTool, message: "pipes are missing".into() });
        };
        Ok(Self { child, stdin, stdout: BufReader::new(stdout), stderr: BufReader::new(stderr) })
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Sends one command and reads both streams up to the marker that ends its output. The
    /// marker carries a sequence number, so output left over from an earlier command cannot end
    /// this one.
    async fn command(&mut self, sequence: u64, args: &[&str]) -> Result<Response, Error> {
        let marker = format!("{{ready{sequence}}}");
        let execute = format!("-execute{sequence}");
        let mut input = String::new();
        for line in args.iter().copied().chain(["-echo4", &marker, &execute]) {
            input.push_str(line);
            input.push('\n');
        }
        let lost = |error: std::io::Error| Error::Failed {
            tool: Tool::ExifTool,
            status: "exited unexpectedly".into(),
            stderr: error.to_string(),
        };
        self.stdin.write_all(input.as_bytes()).await.map_err(lost)?;
        self.stdin.flush().await.map_err(lost)?;
        let (stdout, stderr) = tokio::try_join!(
            read_until_marker(&mut self.stdout, &marker),
            read_until_marker(&mut self.stderr, &marker)
        )
        .map_err(lost)?;
        Ok(Response { stdout, stderr })
    }
}

async fn read_until_marker(reader: &mut (impl AsyncBufRead + Unpin), marker: &str) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        if line.trim_ascii_end() == marker.as_bytes() {
            return Ok(output);
        }
        if output.len() + line.len() > OUTPUT_LIMIT {
            return Err(std::io::Error::other("output exceeds the limit"));
        }
        output.extend_from_slice(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(stdout: &str) -> Response {
        Response { stdout: stdout.as_bytes().to_vec(), stderr: b"Error: File not found".to_vec() }
    }

    #[test]
    fn arguments_must_be_absolute_single_lines() {
        assert_eq!(argument(Path::new("/data/a b.jpg")).ok(), Some("/data/a b.jpg"));
        assert_eq!(argument(Path::new("/data/-x.jpg")).ok(), Some("/data/-x.jpg"));
        for unsafe_path in ["-x.jpg", "relative.jpg", "/data/a\n-b", "/data/a\r", "/data/trailing "] {
            assert!(matches!(argument(Path::new(unsafe_path)), Err(Error::UnsafePath { .. })), "{unsafe_path:?}");
        }
    }

    #[test]
    fn a_single_object_is_returned_without_its_source_file() {
        let object = single_object(&response(r#"[{"SourceFile":"/x.jpg","File:MIMEType":"image/jpeg"}]"#))
            .expect("the response holds one object");
        assert_eq!(object.get("File:MIMEType").and_then(Value::as_str), Some("image/jpeg"));
        assert!(!object.contains_key("SourceFile"));
    }

    #[test]
    fn errors_and_odd_output_are_typed() {
        assert!(
            matches!(single_object(&response("")), Err(Error::Unreadable { message }) if message.contains("not found"))
        );
        assert!(matches!(
            single_object(&response(r#"[{"ExifTool:Error":"Unknown file type"}]"#)),
            Err(Error::Unreadable { message }) if message == "Unknown file type"
        ));
        for odd in ["{}", "[]", "[1]", "[{},{}]", "not json"] {
            assert!(matches!(single_object(&response(odd)), Err(Error::Output { .. })), "{odd}");
        }
    }

    #[tokio::test]
    async fn a_dead_process_is_restarted() {
        let exiftool = ExifTool::new("exiftool".into(), false);
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let first = exiftool.read(&file).await.expect("exiftool reads the manifest");
        if let Some(process) = exiftool.state.lock().await.process.as_mut() {
            process.child.kill().await.expect("the process can be killed");
        }
        let second = exiftool.read(&file).await.expect("a new process answers");
        assert_eq!(first, second);
        assert_eq!(second.get("File:MIMEType").and_then(Value::as_str), Some("text/plain"));
    }

    #[tokio::test]
    async fn the_orientation_is_written_only_into_images() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let jpeg = dir.path().join("embedded.jpg");
        let status = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=64x48", "-frames:v", "1", "-update", "1"])
            .arg(&jpeg)
            .status()
            .expect("ffmpeg runs");
        assert!(status.success());
        let exiftool = ExifTool::new("exiftool".into(), false);
        exiftool.write_orientation(&jpeg, 6).await.expect("the orientation is written");
        let object = exiftool.read(&jpeg).await.expect("readable");
        assert_eq!(object.get("IFD0:Orientation").and_then(Value::as_u64), Some(6));

        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "text\n").expect("writable");
        let result = exiftool.write_orientation(&text, 6).await;
        assert!(matches!(result, Err(Error::Failed { tool: Tool::ExifTool, .. })), "{result:?}");
    }
}
