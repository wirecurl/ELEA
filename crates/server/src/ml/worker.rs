//! The `elea-ml` process, started on first use and kept running while it is used.
//!
//! Requests carry an id and may be answered in any order. A process that stops, fails to answer in time or writes
//! something unreadable is killed; every request it had open fails, and the next one starts a new process, after a
//! pause that grows with each crash in a row. A process left idle is stopped, which gives its memory back.
//!
//! Finding a subject, the sky or persons takes far more memory than the rest. When the process ends over one, the other
//! requests it had open are not to blame: they are told so, and there is no pause.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::num::NonZeroUsize;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use elea_media::{Confine, Reach, Share, memory_cgroup};
use elea_ml_protocol::{Call, Code, Face, Outcome, PREFIX, Person, Request, Response, TextLine};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;

/// How long `elea-ml` may sit without a request before it is stopped.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// The pause after the first crash; it doubles with each further crash in a row.
const FIRST_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(5 * 60);
/// How long a process that closed its output may take to end on its own, which tells why it did.
const LAST_WORDS: Duration = Duration::from_secs(1);
const SIGKILL: i32 = 9;
/// Has glibc give blocks from 2 MiB on back to the system when they are free, and keep what it needs again and again.
/// Left alone it learns from the large blocks to keep them all: finding a subject then takes 2.0 GB instead of 1.4.
const ALLOCATOR: [(&str, &str); 3] =
    [("MALLOC_MMAP_THRESHOLD_", "2097152"), ("MALLOC_TRIM_THRESHOLD_", "67108864"), ("MALLOC_TOP_PAD_", "16777216")];
/// How many lines of its standard error a crash report quotes.
const STDERR_LINES: usize = 5;

/// Runs calls in `elea-ml`.
#[derive(Debug, Clone)]
pub struct Worker {
    shared: Arc<Shared>,
}

#[derive(Debug)]
struct Shared {
    program: PathBuf,
    threads: NonZeroUsize,
    confine: Confine,
    derived_dir: PathBuf,
    cgroup: Option<PathBuf>,
    share: Share,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    process: Option<Arc<Process>>,
    next_id: u64,
    /// Crashes since the last answer.
    crashes: u32,
    /// After a crash, no process is started before this.
    not_before: Option<Instant>,
    /// Why the last process stopped or the last call failed, until a call succeeds.
    last_error: Option<String>,
}

#[derive(Debug)]
struct Process {
    stdin: tokio::sync::Mutex<ChildStdin>,
    /// The callers waiting for an answer; `None` once the process stopped.
    pending: Mutex<Option<HashMap<u64, Waiting>>>,
    last_used: Mutex<Instant>,
    kill: Notify,
    #[cfg(test)]
    pid: Option<u32>,
}

type Answer = Result<Outcome, Failure>;

/// A caller waiting for an answer.
#[derive(Debug)]
struct Waiting {
    /// Whether it asked for a subject, the sky or persons.
    subject: bool,
    answer: oneshot::Sender<Answer>,
}

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// `elea-ml` ended over another call. This one can be made again at once.
    Interrupted(String),
    /// Too little memory is free for the model.
    NotEnoughMemory(String),
    /// `elea-ml` cannot be started now, stopped, or did not answer in time.
    Unavailable(String),
    ModelDamaged(String),
    ImageUnreadable(String),
    Runtime(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(message) => write!(f, "elea-ml ended over something else: {message}"),
            Self::NotEnoughMemory(message) => write!(f, "too little memory is free: {message}"),
            Self::Unavailable(message) => write!(f, "elea-ml is not available: {message}"),
            Self::ModelDamaged(message) => write!(f, "a model file is damaged: {message}"),
            Self::ImageUnreadable(message) => write!(f, "the image cannot be read: {message}"),
            Self::Runtime(message) => write!(f, "elea-ml failed: {message}"),
        }
    }
}

impl std::error::Error for Failure {}

impl Worker {
    /// `program` is the `elea-ml` binary; each model it runs uses up to `threads` threads. The models and the photos
    /// it opens are in `derived_dir`, and it reads nothing else. It takes no more of the machine than `share`.
    #[must_use]
    pub fn new(program: PathBuf, threads: NonZeroUsize, confine: Confine, derived_dir: PathBuf, share: Share) -> Self {
        let (cgroup, state) = (memory_cgroup(), Mutex::new(State::default()));
        Self { shared: Arc::new(Shared { program, threads, confine, derived_dir, cgroup, share, state }) }
    }

    /// Why the last process stopped or the last call failed, until a call succeeds.
    pub(crate) fn last_error(&self) -> Option<String> {
        self.shared.lock().last_error.clone()
    }

    /// Runs `call` and returns the embedding, failing after `timeout`.
    pub(crate) async fn embed(&self, call: Call, timeout: Duration) -> Result<Vec<f32>, Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Embedding { values } => Some(values),
            _ => None,
        })
        .await
    }

    /// Runs `call` and returns the faces, failing after `timeout`.
    pub(crate) async fn find_faces(&self, call: Call, timeout: Duration) -> Result<Vec<Face>, Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Faces { faces } => Some(faces),
            _ => None,
        })
        .await
    }

    /// Runs `call` and returns the lines of text, failing after `timeout`.
    pub(crate) async fn read_text(&self, call: Call, timeout: Duration) -> Result<Vec<TextLine>, Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Text { lines } => Some(lines),
            _ => None,
        })
        .await
    }

    /// Runs `call` and returns the QR codes, failing after `timeout`.
    pub(crate) async fn read_codes(&self, call: Call, timeout: Duration) -> Result<Vec<Code>, Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Codes { codes } => Some(codes),
            _ => None,
        })
        .await
    }

    /// Runs `call` and returns the map of the subject or the sky, a PNG as base64, or `None` when there is no clear
    /// one, failing after `timeout`.
    pub(crate) async fn find_subject(&self, call: Call, timeout: Duration) -> Result<Option<String>, Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Subject { map } => Some(map),
            _ => None,
        })
        .await
    }

    /// Runs `call` and returns the persons of a photo and the map of all of them, where there are several, failing after
    /// `timeout`.
    pub(crate) async fn find_persons(
        &self,
        call: Call,
        timeout: Duration,
    ) -> Result<(Vec<Person>, Option<String>), Failure> {
        self.answer(call, timeout, |outcome| match outcome {
            Outcome::Persons { persons, everyone } => Some((persons, everyone)),
            _ => None,
        })
        .await
    }

    /// Runs `call`, takes from its outcome what `expected` finds there, and remembers a failure.
    async fn answer<T>(
        &self,
        call: Call,
        timeout: Duration,
        expected: impl FnOnce(Outcome) -> Option<T>,
    ) -> Result<T, Failure> {
        let result = self.run(call, timeout).await.and_then(|outcome| {
            expected(outcome).ok_or_else(|| Failure::Runtime("it answered another question".to_owned()))
        });
        let mut state = self.shared.lock();
        match &result {
            Ok(_) => {
                state.crashes = 0;
                state.last_error = None;
            }
            Err(Failure::ImageUnreadable(_) | Failure::NotEnoughMemory(_) | Failure::Interrupted(_)) => {}
            Err(failure) => state.last_error = Some(failure.to_string()),
        }
        result
    }

    async fn run(&self, call: Call, timeout: Duration) -> Result<Outcome, Failure> {
        let subject = matches!(call, Call::FindSubject { .. } | Call::FindSky { .. } | Call::FindPersons { .. });
        let (process, id, answer) = self.register(subject)?;
        let frame = elea_ml_protocol::encode(&Request { id, call })
            .map_err(|error| Failure::Runtime(format!("cannot encode the request: {error}")))?;
        let written = async {
            let mut stdin = process.stdin.lock().await;
            stdin.write_all(&frame).await?;
            stdin.flush().await
        };
        let outcome = tokio::time::timeout(timeout, async {
            // A process that stopped closes its pipe; its supervisor then fails every open request.
            let _ = written.await;
            answer.await
        })
        .await;
        match outcome {
            Ok(Ok(Ok(Outcome::Failed { failure, message }))) => Err(match failure {
                elea_ml_protocol::Failure::ModelDamaged => Failure::ModelDamaged(message),
                elea_ml_protocol::Failure::ImageUnreadable => Failure::ImageUnreadable(message),
                elea_ml_protocol::Failure::Runtime => Failure::Runtime(message),
                elea_ml_protocol::Failure::NotEnoughMemory => Failure::NotEnoughMemory(message),
            }),
            Ok(Ok(answer)) => answer,
            // Only when the server stops.
            Ok(Err(_)) => Err(Failure::Unavailable("elea-ml stopped".to_owned())),
            Err(_) => {
                process.kill.notify_one();
                Err(Failure::Unavailable(format!("no answer within {} s", timeout.as_secs())))
            }
        }
    }

    /// Takes an id for a request in the running process, starting one when none runs.
    fn register(&self, subject: bool) -> Result<(Arc<Process>, u64, oneshot::Receiver<Answer>), Failure> {
        let mut state = self.shared.lock();
        state.next_id += 1;
        let id = state.next_id;
        let (answer, receiver) = oneshot::channel();
        let waiting = Waiting { subject, answer };
        if let Some(process) = &state.process
            && let Some(pending) = process.pending().as_mut()
        {
            pending.insert(id, waiting);
            *process.used() = Instant::now();
            return Ok((Arc::clone(process), id, receiver));
        }
        if let Some(not_before) = state.not_before
            && Instant::now() < not_before
        {
            let reason = state.last_error.clone().unwrap_or_else(|| "it stopped".to_owned());
            return Err(Failure::Unavailable(format!(
                "{reason}; it is started again in {} s",
                (not_before - Instant::now()).as_secs() + 1
            )));
        }
        let process = match self.spawn() {
            Ok(process) => process,
            Err(error) => {
                let message = format!("cannot start {}: {error}", self.shared.program.display());
                tracing::error!(error = message, "elea-ml");
                state.crash(message.clone());
                return Err(Failure::Unavailable(message));
            }
        };
        process.pending().get_or_insert_default().insert(id, waiting);
        state.process = Some(Arc::clone(&process));
        Ok((process, id, receiver))
    }

    fn spawn(&self) -> std::io::Result<Arc<Process>> {
        // Where ONNX Runtime is, unless the system has it.
        let runtime = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from).filter(|path| path.is_file());
        let cgroup = self.shared.cgroup.as_deref();
        let read: Vec<&Path> =
            std::iter::once(&*self.shared.derived_dir).chain(runtime.as_deref()).chain(cgroup).collect();
        let reach = Reach { read: &read, work: None };
        let mut command = self.shared.confine.command(&self.shared.program, reach, self.shared.share)?;
        command.arg("--threads").arg(self.shared.threads.to_string());
        if let Some(cgroup) = cgroup {
            command.arg("--cgroup").arg(cgroup);
        }
        let mut child = command
            .env("ORT_DISABLE_TELEMETRY", "1")
            .envs(ALLOCATOR)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("the pipes of elea-ml are missing"));
        };
        let process = Arc::new(Process {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(Some(HashMap::new())),
            last_used: Mutex::new(Instant::now()),
            kill: Notify::new(),
            #[cfg(test)]
            pid: child.id(),
        });
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let logged = tokio::spawn(log_stderr(stderr, Arc::clone(&tail)));
        let (shared, supervised) = (Arc::clone(&self.shared), Arc::clone(&process));
        tokio::spawn(async move {
            let ending = supervise(&supervised, stdout).await;
            let ended = if matches!(ending, Ending::Closed) {
                tokio::time::timeout(LAST_WORDS, child.wait()).await.ok().and_then(Result::ok)
            } else {
                None
            };
            // Nobody else kills it but the kernel, when memory runs out.
            let out_of_memory = ended.is_some_and(|status| status.signal() == Some(SIGKILL));
            // Even one that ended is killed, so `wait` cannot hang on it.
            let _ = child.start_kill();
            let status = child.wait().await.map_or_else(|error| error.to_string(), |status| status.to_string());
            // Standard error ends with the process; its last lines explain a crash.
            let _ = logged.await;
            let open = supervised.pending().take().unwrap_or_default();
            let over_subject = open.values().any(|waiting| waiting.subject);
            let mut state = shared.lock();
            if state.process.as_ref().is_some_and(|current| Arc::ptr_eq(current, &supervised)) {
                state.process = None;
            }
            let reason = match ending {
                Ending::Idle => {
                    tracing::debug!("elea-ml stopped after it was idle");
                    return;
                }
                Ending::Late => "it did not answer in time".to_owned(),
                Ending::Closed => "it closed its output".to_owned(),
                Ending::Garbled(error) => error,
            };
            let stderr = lock(&tail).iter().cloned().collect::<Vec<_>>().join(" | ");
            let message = format!("elea-ml stopped ({status}): {reason}; {stderr}");
            tracing::error!(error = message, open = open.len(), over_subject, "elea-ml crashed");
            if over_subject {
                state.last_error = Some(message.clone());
            } else {
                state.crash(message.clone());
            }
            drop(state);
            for waiting in open.into_values() {
                let message = message.clone();
                let _ = waiting.answer.send(Err(match (waiting.subject, over_subject) {
                    (true, _) if out_of_memory => Failure::NotEnoughMemory(message),
                    (false, true) => Failure::Interrupted(message),
                    _ => Failure::Unavailable(message),
                }));
            }
        });
        Ok(process)
    }

    /// The id of the running process.
    #[cfg(test)]
    pub(crate) fn pid(&self) -> Option<u32> {
        self.shared.lock().process.as_ref().and_then(|process| process.pid)
    }

    /// Kills the running process as a crash would.
    #[cfg(test)]
    pub(crate) fn crash_for_test(&self) {
        let pid = self.pid().expect("a running process");
        let killed = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status().expect("kill");
        assert!(killed.success());
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

impl State {
    fn crash(&mut self, message: String) {
        self.crashes = self.crashes.saturating_add(1);
        let backoff = FIRST_BACKOFF.saturating_mul(2_u32.saturating_pow(self.crashes - 1)).min(MAX_BACKOFF);
        self.not_before = Some(Instant::now() + backoff);
        self.last_error = Some(message);
    }
}

impl Process {
    fn pending(&self) -> MutexGuard<'_, Option<HashMap<u64, Waiting>>> {
        lock(&self.pending)
    }

    fn used(&self) -> MutexGuard<'_, Instant> {
        lock(&self.last_used)
    }
}

/// Every lock here guards plain values that are replaced whole, so one left by a panicking thread is consistent.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a process is over.
enum Ending {
    Idle,
    /// It did not answer in time.
    Late,
    /// It ended, or closed its output and is about to.
    Closed,
    /// It wrote something unreadable.
    Garbled(String),
}

/// Hands each response to its caller until the process ends, is to be killed, or was idle long enough.
async fn supervise(process: &Process, stdout: impl AsyncRead + Unpin) -> Ending {
    let mut stdout = BufReader::new(stdout);
    loop {
        let idle_at = *process.used() + IDLE;
        let response = tokio::select! {
            response = read_response(&mut stdout) => response,
            () = process.kill.notified() => return Ending::Late,
            () = tokio::time::sleep_until(idle_at) => {
                let mut pending = process.pending();
                if pending.as_ref().is_some_and(HashMap::is_empty) && process.used().elapsed() >= IDLE {
                    *pending = None;
                    return Ending::Idle;
                }
                continue;
            }
        };
        match response {
            Ok(Some(response)) => {
                let waiting = process.pending().as_mut().and_then(|pending| pending.remove(&response.id));
                *process.used() = Instant::now();
                // The caller may have given up after its timeout.
                if let Some(waiting) = waiting {
                    let _ = waiting.answer.send(Ok(response.outcome));
                }
            }
            Ok(None) => return Ending::Closed,
            Err(error) => return Ending::Garbled(error),
        }
    }
}

async fn read_response(stdout: &mut (impl AsyncRead + Unpin)) -> Result<Option<Response>, String> {
    let mut prefix = [0; PREFIX];
    match stdout.read_exact(&mut prefix).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(format!("cannot read its output: {error}")),
    }
    let length = elea_ml_protocol::length(prefix).map_err(|error| error.to_string())?;
    let mut json = vec![0; length];
    stdout.read_exact(&mut json).await.map_err(|error| format!("cannot read its output: {error}"))?;
    elea_ml_protocol::decode(&json).map(Some).map_err(|error| error.to_string())
}

async fn log_stderr(stderr: impl AsyncRead + Unpin, tail: Arc<Mutex<VecDeque<String>>>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tracing::warn!(line, "elea-ml");
        let mut tail = lock(&tail);
        if tail.len() == STDERR_LINES {
            tail.pop_front();
        }
        tail.push_back(line);
    }
}
