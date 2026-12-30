//! exiftool, driven through `-stay_open` so Perl starts once for many files, not per file: that takes as long as thirty
//! files.
//!
//! What a process may read is settled when it starts. So the one that stays gets a room of its own, into which each
//! file is copied and from which it is gone before the next one comes. A link would do for files on the same file
//! system, but would change the original's link count and time of change.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Map, Value};
use tempfile::TempDir;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

use crate::confine::{Reach, Share};
use crate::error::{Error, Tool};
use crate::files::{persist, work_dir_named_after};
use crate::process::{Runner, stderr_tail};

const TIMEOUT: Duration = Duration::from_secs(60);
const OUTPUT_LIMIT: usize = 64 * 1024 * 1024;
/// Beyond this size a process for the file alone costs less than copying it.
const LARGEST_COPY: u64 = 64 * 1024 * 1024;
/// How many files a process gets. One that a file took over sees no more than these.
const FILES_PER_PROCESS: u32 = 100;

/// The options for reading metadata: JSON with family 1 group names, numeric values, duplicates
/// kept, and without the file system's own properties (name, directory, dates, permissions).
const READ_OPTIONS: &[&str] = &["-json", "-n", "-G1", "-a", "--System:all", "-api", "LargeFileSupport=1"];

#[derive(Debug)]
pub(crate) struct ExifTool {
    program: PathBuf,
    runner: Runner,
    rooms: PathBuf,
    /// The one that reads files of anybody, and the one that writes into files Elea made.
    reader: Mutex<Option<Resident>>,
    writer: Mutex<Option<Resident>>,
}

/// The process that stays, with its room.
#[derive(Debug)]
struct Resident {
    process: Process,
    room: TempDir,
    files: u32,
}

impl Resident {
    /// Unless it ended or had its files.
    fn if_fit(mut self) -> Option<Self> {
        (self.files < FILES_PER_PROCESS && self.process.is_running()).then_some(self)
    }
}

pub(crate) struct Response {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ExifTool {
    pub fn new(program: PathBuf, runner: Runner, rooms: PathBuf) -> Self {
        Self { program, runner, rooms, reader: Mutex::new(None), writer: Mutex::new(None) }
    }

    /// Reads the metadata of one file as exiftool's JSON object for it.
    pub async fn read(&self, path: &Path) -> Result<Map<String, Value>, Error> {
        // Files of strangers never share a process.
        let response = if self.runner.strangers || tokio::fs::metadata(path).await?.len() > LARGEST_COPY {
            let mut args = READ_OPTIONS.to_vec();
            args.push(argument(path)?);
            self.start(Reach { read: &[path], work: None })?.command(&args).await?
        } else {
            self.read_in_room(path).await?
        };
        single_object(&response)
    }

    async fn read_in_room(&self, path: &Path) -> Result<Response, Error> {
        argument(path)?;
        let mut place = self.reader.lock().await;
        let mut resident = if let Some(resident) = place.take().and_then(Resident::if_fit) {
            resident
        } else {
            let room = TempDir::new_in(&self.rooms)?;
            let process = self.start(Reach { read: &[room.path()], work: None })?;
            Resident { process, room, files: 0 }
        };
        // exiftool goes by the extension where the content leaves it open.
        let copy = resident.room.path().join(path.file_name().unwrap_or_default());
        tokio::fs::copy(path, &copy).await?;
        let mut args = READ_OPTIONS.to_vec();
        args.push(argument(&copy)?);
        // A process that timed out or failed mid-command is dropped, which kills it.
        let response = resident.process.command(&args).await?;
        tokio::fs::remove_file(&copy).await?;
        resident.files += 1;
        *place = Some(resident);
        Ok(response)
    }

    /// Runs the assignments `tags` on a file Elea made itself, as [`write`](Self::write) does, by a process that stays.
    pub async fn write_in_room(&self, path: &Path, tags: &[String]) -> Result<(), Error> {
        argument(path)?;
        let mut place = self.writer.lock().await;
        let mut resident = if let Some(resident) = place.take().and_then(Resident::if_fit) {
            resident
        } else {
            let room = TempDir::new_in(&self.rooms)?;
            let process = self.start(Reach { read: &[], work: Some(room.path()) })?;
            Resident { process, room, files: 0 }
        };
        let copy = resident.room.path().join(path.file_name().unwrap_or_default());
        tokio::fs::copy(path, &copy).await?;
        assign(&mut resident.process, &copy, tags).await?;
        // The room may lie on another disk than the file.
        let work = work_dir_named_after(path)?;
        let written = work.path().join("written");
        tokio::fs::copy(&copy, &written).await?;
        let permissions = tokio::fs::metadata(path).await?.permissions();
        persist(&written, path, permissions).await?;
        tokio::fs::remove_file(&copy).await?;
        resident.files += 1;
        *place = Some(resident);
        Ok(())
    }

    /// Sets the EXIF orientation of a file Elea wrote itself.
    pub async fn write_orientation(&self, path: &Path, orientation: u8) -> Result<(), Error> {
        self.write(path, &[format!("-IFD0:Orientation={orientation}")]).await
    }

    /// Runs the assignments `tags`, with numeric values and without line breaks, on a file Elea wrote itself. exiftool
    /// works on a copy that then replaces the file, so an error leaves the file as it was. The copy is in a directory
    /// beside the file, whose name goes on after that of the file.
    pub async fn write(&self, path: &Path, tags: &[String]) -> Result<(), Error> {
        let work = work_dir_named_after(path)?;
        let copy = work.path().join(path.file_name().unwrap_or_default());
        tokio::fs::copy(path, &copy).await?;
        assign(&mut self.start(Reach { read: &[], work: Some(work.path()) })?, &copy, tags).await?;
        let permissions = tokio::fs::metadata(path).await?.permissions();
        persist(&copy, path, permissions).await
    }

    fn start(&self, reach: Reach<'_>) -> Result<Process, Error> {
        Process::spawn(self.runner.command(Tool::ExifTool, &self.program, reach, Share::default())?)
    }
}

/// Runs the assignments `tags` on the file itself.
async fn assign(process: &mut Process, file: &Path, tags: &[String]) -> Result<(), Error> {
    let mut args = vec!["-n", "-overwrite_original"];
    args.extend(tags.iter().map(String::as_str));
    args.push(argument(file)?);
    let response = process.command(&args).await?;
    if String::from_utf8_lossy(&response.stdout).contains("1 image files updated") {
        return Ok(());
    }
    Err(Error::Failed { tool: Tool::ExifTool, status: "no file updated".into(), stderr: stderr_tail(&response.stderr) })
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
    commands: u64,
}

impl Process {
    fn spawn(mut command: Command) -> Result<Self, Error> {
        let mut child = command
            .args(["-stay_open", "True", "-@", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|source| Error::Spawn { tool: Tool::ExifTool, source })?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(Error::Output { tool: Tool::ExifTool, message: "pipes are missing".into() });
        };
        Ok(Self { child, stdin, stdout: BufReader::new(stdout), stderr: BufReader::new(stderr), commands: 0 })
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    async fn command(&mut self, args: &[&str]) -> Result<Response, Error> {
        tokio::time::timeout(TIMEOUT, self.exchange(args))
            .await
            .map_err(|_| Error::Timeout { tool: Tool::ExifTool, timeout: TIMEOUT })?
    }

    /// Sends one command and reads both streams up to the marker that ends its output. The
    /// marker carries a sequence number, so output left over from an earlier command cannot end
    /// this one.
    async fn exchange(&mut self, args: &[&str]) -> Result<Response, Error> {
        self.commands += 1;
        let sequence = self.commands;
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
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::confine::tests::confine;
    use crate::files::private;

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

    fn exiftool(strangers: bool) -> ExifTool {
        ExifTool::new("exiftool".into(), Runner { confine: confine(), strangers }, std::env::temp_dir())
    }

    async fn pid(exiftool: &ExifTool) -> Option<u32> {
        exiftool.reader.lock().await.as_ref().and_then(|resident| resident.process.child.id())
    }

    fn picture(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let status = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=64x48", "-frames:v", "1", "-update", "1"])
            .args(["-f", "image2"])
            .arg(&path)
            .status()
            .expect("ffmpeg runs");
        assert!(status.success());
        path
    }

    #[tokio::test]
    async fn a_dead_process_is_restarted() {
        let exiftool = exiftool(false);
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let first = exiftool.read(&file).await.expect("exiftool reads the manifest");
        if let Some(resident) = exiftool.reader.lock().await.as_mut() {
            resident.process.child.kill().await.expect("the process can be killed");
        }
        let second = exiftool.read(&file).await.expect("a new process answers");
        assert_eq!(first, second);
        assert_eq!(second.get("File:MIMEType").and_then(Value::as_str), Some("text/plain"));
    }

    #[tokio::test]
    async fn a_file_reads_the_same_in_the_room_and_in_a_process_of_its_own() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        // Without an extension the content decides, and Elea's originals have none.
        let mut files = vec![picture(dir.path(), "picture.jpg"), picture(dir.path(), "0a1b2c")];
        // Here only the extension tells what it is.
        files.push(dir.path().join("track.gpx.txt"));
        std::fs::write(&files[2], "text\n").expect("written");
        let (resident, alone) = (exiftool(false), exiftool(true));
        for file in files {
            let expected = alone.read(&file).await.expect("readable");
            assert_eq!(resident.read(&file).await.expect("readable"), expected, "{}", file.display());
        }
        assert_eq!(pid(&alone).await, None);
    }

    #[tokio::test]
    async fn a_process_goes_after_so_many_files_and_leaves_none_of_them() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = picture(dir.path(), "picture.jpg");
        let exiftool = exiftool(false);
        exiftool.read(&file).await.expect("readable");
        let first = pid(&exiftool).await;
        let room = exiftool.reader.lock().await.as_ref().map(|one| one.room.path().to_owned()).expect("a room");
        assert_eq!(std::fs::read_dir(&room).expect("a room").count(), 0);
        for _ in 1..FILES_PER_PROCESS {
            exiftool.read(&file).await.expect("readable");
        }
        assert_eq!(pid(&exiftool).await, first);
        exiftool.read(&file).await.expect("readable");
        assert_ne!(pid(&exiftool).await, first);
        assert!(!room.exists());
    }

    #[tokio::test]
    async fn the_orientation_is_written_only_into_images() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let jpeg = picture(dir.path(), "embedded.jpg");
        std::fs::set_permissions(&jpeg, private()).expect("changed");
        let exiftool = exiftool(false);
        exiftool.write_orientation(&jpeg, 6).await.expect("the orientation is written");
        let object = exiftool.read(&jpeg).await.expect("readable");
        assert_eq!(object.get("IFD0:Orientation").and_then(Value::as_u64), Some(6));
        assert_eq!(std::fs::metadata(&jpeg).expect("there").permissions().mode() & 0o777, 0o600);

        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "text\n").expect("writable");
        let result = exiftool.write_orientation(&text, 6).await;
        assert!(matches!(result, Err(Error::Failed { tool: Tool::ExifTool, .. })), "{result:?}");
        assert_eq!(std::fs::read(&text).ok(), Some(b"text\n".to_vec()));
        assert_eq!(std::fs::read_dir(dir.path()).expect("readable").count(), 2, "no work is left");
    }
}
