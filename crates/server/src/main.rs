//! Runs the Elea server, or one of its maintenance commands.

use std::io::IsTerminal;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use elea_media::{Confine, Limits, Media, Share, Tools, Workplaces};
use elea_server::{
    AppState, BUFFALO_L, CodeReader, Config, DISPLAY_NAME, Derived, Faces, Library, PP_OCR, Passwords, Progress,
    PublicUrl, RestoreError, SIGLIP2, Search, Space, Storage, Store, Target, TextReader, Worker, lock_data_dir, router,
    run_alerts, run_jobs, run_nightly,
};
use jiff::tz::TimeZone;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: elea-server [--addr <host:port>]
       elea-server invite-admin
       elea-server restore <snapshot>
       elea-server verify
       elea-server check-storage
       elea-server export --library <personal:username|shared> [--link] <target-dir>
       elea-server import-models <dir>";

/// How long `invite-admin` waits for a server that writes. One that starts makes some 50 commits in a row, each of which
/// a slow disk may take half a second for.
const INVITATION_PATIENCE: Duration = Duration::from_secs(30);

/// How long the directory of the originals may take at the start before the log says what the server waits for.
const LONG: Duration = Duration::from_secs(20);

/// How long the end waits for file operations that still run. One on a network share that is gone never ends.
const LEFT_ALONE: Duration = Duration::from_secs(5);

/// What the binary was asked to do.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Run the server; `addr` overrides `ELEA_ADDR`.
    Serve { addr: Option<SocketAddr> },
    /// Print a link that creates an admin account, then exit.
    InviteAdmin,
    /// Restore a snapshot into an empty data directory, once every original it refers to is there.
    Restore { snapshot: PathBuf },
    /// Check that every original the database refers to is there with the right hash, and that the secret key opens
    /// the stored Immich API keys.
    Verify,
    /// Try out on the directory of the originals what the server does with files.
    CheckStorage,
    /// Write a readable copy of a library, with hard links to the originals when `link` is set.
    Export { library: Library, target: PathBuf, link: bool },
    /// Put the files of the search model, the face models or both in place from a directory, for a server without internet.
    ImportModels { source: PathBuf },
}

fn main() -> ExitCode {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("cannot start: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(run());
    runtime.shutdown_timeout(LEFT_ALONE);
    code
}

async fn run() -> ExitCode {
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let command = match parse_args(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let config = match Config::from_env().and_then(|config| config.prepare().map(|()| config)) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("configuration error: {error}");
            return ExitCode::FAILURE;
        }
    };
    match command {
        Command::Serve { addr } => match serve(Config { addr: addr.unwrap_or(config.addr), ..config }).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!(%error, "server stopped");
                ExitCode::FAILURE
            }
        },
        Command::InviteAdmin => {
            let Some(public_url) = &config.public_url else {
                eprintln!("configuration error: ELEA_PUBLIC_URL must be set to create an invitation link");
                return ExitCode::FAILURE;
            };
            match invite_admin(&config, public_url).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("cannot create the invitation: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Command::Restore { snapshot } => restore(snapshot, config).await,
        Command::Verify => verify(&config).await,
        Command::CheckStorage => check_storage(&config).await,
        Command::Export { library, target, link } => export(&config, library, &target, link).await,
        Command::ImportModels { source } => import_models(&config, source).await,
    }
}

/// Works beside a running server, which finds the files when an admin checks for them again.
async fn import_models(config: &Config, source: PathBuf) -> ExitCode {
    let derived = Derived::at(&config.derived_dir);
    let imported = tokio::task::spawn_blocking(move || elea_server::import_models(&derived, &source)).await;
    match imported {
        Ok(Ok(imported)) => {
            println!("the models are in place for {}; check for them again on the admin page", imported.join(" and "));
            ExitCode::SUCCESS
        }
        Ok(Err(error)) => {
            eprintln!("not imported: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("not imported: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Works beside a running server: it reads the database a page at a time and never changes the library.
async fn export(config: &Config, library: Library, target: &std::path::Path, link: bool) -> ExitCode {
    // The directories of the server are emptied when it starts.
    let workplaces = Workplaces { copies: std::env::temp_dir(), drafts: std::env::temp_dir() };
    let summary = match tokio::try_join!(open_both(config), media(workplaces)) {
        Ok(((storage, store), media)) => {
            let (space, derived) = (Space::of(config, &storage), Derived::at(&config.derived_dir));
            let target = Target { dir: target, link };
            elea_server::export(&store, storage, derived, media, library, target, space).await.map_err(Into::into)
        }
        Err(error) => Err(error),
    };
    let summary = match summary {
        Ok(summary) => summary,
        Err(error) => {
            eprintln!("export failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    if summary.copied_instead_of_linked {
        eprintln!(
            "the target is on another file system than the originals, or that has no links, so files were copied, not \
             linked"
        );
    }
    println!(
        "exported {} assets: {} files copied, {} linked, {} moved, {} unchanged",
        summary.assets, summary.copied, summary.linked, summary.moved, summary.unchanged
    );
    if summary.left > 0 {
        println!(
            "{} assets of earlier exports are no longer in the library or in the trash; their files stay",
            summary.left
        );
    }
    if summary.missing.is_empty() {
        return ExitCode::SUCCESS;
    }
    for (asset, sha256) in &summary.missing {
        eprintln!("asset {asset}: the original {sha256} is missing");
    }
    eprintln!("missing originals: {}; run elea-server verify", summary.missing.len());
    ExitCode::FAILURE
}

async fn restore(snapshot: PathBuf, config: Config) -> ExitCode {
    let data_dir = config.data_dir.clone();
    let mut print = progress_printer();
    let mut progress = move |progress| {
        print(progress);
        ControlFlow::Continue(())
    };
    let own = config.clone();
    let found = patiently(move || own.own_originals().map_err(Box::<dyn std::error::Error + Send + Sync>::from)).await;
    let originals = match found.map_err(Into::into).flatten() {
        Ok(originals) => originals,
        Err(error) => {
            eprintln!("not restored: {error}");
            return ExitCode::FAILURE;
        }
    };
    let restored = tokio::task::spawn_blocking(move || {
        elea_server::restore(&snapshot, &data_dir, originals.as_deref(), &mut progress)
    });
    match restored.await {
        Ok(Ok(restored)) => {
            println!("restored; originals checked and complete: {}, {}", restored.originals, size(restored.bytes));
            match open_store(&config).await {
                Ok(store) => {
                    secret_key_opens_all(&store, &config).await;
                }
                Err(error) => eprintln!("cannot check the stored secrets: {error}"),
            }
            ExitCode::SUCCESS
        }
        Ok(Err(RestoreError::Incomplete(damaged))) => {
            for damaged in &damaged {
                eprintln!("{damaged}");
            }
            eprintln!(
                "not restored: missing or damaged originals: {}; bring them back from the file backup and run the \
                 restore again",
                damaged.len()
            );
            ExitCode::FAILURE
        }
        Ok(Err(error)) => {
            eprintln!("not restored: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("not restored: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Works beside a running server: it only reads the database, the originals and the secret key.
async fn verify(config: &Config) -> ExitCode {
    let (storage, store) = match open_both(config).await {
        Ok(both) => both,
        Err(error) => {
            eprintln!("cannot check the originals: {error}");
            return ExitCode::FAILURE;
        }
    };
    let originals_complete = match elea_server::verify(&store, storage, progress_printer()).await {
        Ok(damaged) if damaged.is_empty() => {
            println!("every original is complete");
            true
        }
        Ok(damaged) => {
            for damaged in &damaged {
                eprintln!("{damaged}");
            }
            eprintln!("missing or damaged originals: {}", damaged.len());
            false
        }
        Err(error) => {
            eprintln!("cannot check the originals: {error}");
            false
        }
    };
    if secret_key_opens_all(&store, config).await && originals_complete { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Works beside a running server, in a directory of its own that is gone afterwards.
async fn check_storage(config: &Config) -> ExitCode {
    let own = config.clone();
    let checked = patiently(move || {
        let dir = own.own_originals()?.unwrap_or(own.data_dir);
        println!("checking {}", dir.display());
        elea_server::check_storage(&dir, &mut |line| println!("{line}"))?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    });
    match checked.await.map_err(Into::into).flatten() {
        Ok(()) => {
            println!("the server can keep originals here");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("the server cannot keep originals here: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Prints the stored secrets the secret key cannot open; true when there are none.
async fn secret_key_opens_all(store: &Store, config: &Config) -> bool {
    match elea_server::check_secret_key(store, config.secret_key_file.clone()).await {
        Ok(sealed) if sealed.is_empty() => true,
        Ok(sealed) => {
            for sealed in &sealed {
                eprintln!("{sealed}");
            }
            eprintln!(
                "the secret key {} does not open these secrets; restore it from the backup or enter them again",
                config.secret_key_file.display()
            );
            false
        }
        Err(error) => {
            eprintln!("cannot check the stored secrets: {error}");
            false
        }
    }
}

/// Prints how far a check has come to standard error, every few seconds and when it is done.
fn progress_printer() -> impl FnMut(Progress) + Send + 'static {
    let mut printed: Option<Instant> = None;
    move |progress| {
        let done = progress.checked == progress.total;
        if done || printed.is_none_or(|at| at.elapsed() >= Duration::from_secs(5)) {
            printed = Some(Instant::now());
            eprintln!(
                "checked {} of {} originals, {} of {}",
                progress.checked,
                progress.total,
                size(progress.checked_bytes),
                size(progress.total_bytes)
            );
        }
    }
}

/// A size in decimal units with one decimal.
fn size(bytes: u64) -> String {
    for (unit, name) in [(1_000_000_000_000, "TB"), (1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "kB")] {
        if bytes >= unit {
            return format!("{}.{} {name}", bytes / unit, bytes % unit * 10 / unit);
        }
    }
    format!("{bytes} bytes")
}

/// The media tools, kept to the files they work on by `elea-confine`, which is installed beside the server.
async fn media(workplaces: Workplaces) -> Result<Media, Box<dyn std::error::Error>> {
    let helper = std::env::current_exe()?.with_file_name("elea-confine");
    let confine = tokio::task::spawn_blocking(move || Confine::new(helper)).await??;
    if let Some(gap) = confine.gap() {
        tracing::warn!(
            gap,
            "the media tools are not confined as they should be, so a flaw in one may reach all the server can read"
        );
    }
    Ok(Media::new(Tools::default(), Limits::detect(), confine, workplaces))
}

async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let _lock = lock_data_dir(&config.data_dir)?;
    elea_server::remove_restore_leftovers(&config.data_dir)?;
    let own = config.clone();
    let storage = patiently(move || elea_server::open_originals(&own))
        .await?
        .map_err(|error| -> Box<dyn std::error::Error> { error })?;
    let store = open_store(&config).await?;
    let derived_dir = config.derived_dir.clone();
    let derived = tokio::task::spawn_blocking(move || Derived::open(&derived_dir)).await??;
    // The tools copy files to work on them, which a network share would only slow down.
    let copies = if config.originals_dir.is_some() { derived.tmp_dir() } else { storage.tmp_dir().to_owned() };
    let media = media(Workplaces { copies, drafts: derived.tmp_dir() }).await?;
    media.check().await?;
    let passwords = tokio::task::spawn_blocking(Passwords::recommended).await??;
    // One photo at a time goes to `elea-ml`, so unlike the media tools it can take half of the processors. More than
    // four threads make it no faster.
    let processors = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let threads = NonZeroUsize::new((processors / 2).min(4)).unwrap_or(NonZeroUsize::MIN);
    // It is installed beside the server.
    let program = std::env::current_exe()?.with_file_name("elea-ml");
    let (confine, reachable) = (media.confine(), &config.derived_dir);
    let codes = CodeReader::new(program.clone(), confine.clone(), reachable.clone());
    let ml = Worker::new(program, threads, confine.clone(), reachable.clone(), Share::default());
    let search = Search::new(&SIGLIP2, config.models_url.clone(), derived.models_dir(), ml.clone());
    // Only their publisher may pass these on, so no mirror serves them.
    let faces = Faces::new(&BUFFALO_L, None, derived.models_dir(), ml.clone());
    let texts = TextReader::new(&PP_OCR, config.models_url.clone(), derived.models_dir(), ml);
    let listener = TcpListener::bind(config.addr).await?;
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!(app = DISPLAY_NAME, addr = %config.addr, version, "listening");
    let time_zone = TimeZone::try_system().unwrap_or_else(|error| {
        tracing::warn!(%error, "the time zone is unknown, so the nightly jobs follow UTC");
        TimeZone::UTC
    });
    let nightly_at = config.nightly_at;
    tracing::info!(at = %nightly_at, time_zone = time_zone.iana_name().unwrap_or("fixed"), "nightly jobs");
    let state = AppState::new(version, config, store, storage, derived, media, passwords, search, faces, texts, codes);

    let stopping = state.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        stopping.stop();
    });
    let (jobs_state, nightly_state, server_state) = (state.clone(), state.clone(), state.clone());
    let alerts_state = state.clone();
    let jobs = tokio::spawn(run_jobs(state.clone(), async move { jobs_state.stopped().await }));
    tokio::spawn(run_nightly(state.clone(), time_zone, nightly_at, async move { nightly_state.stopped().await }));
    tokio::spawn(run_alerts(state.clone(), async move { alerts_state.stopped().await }));
    let served = axum::serve(listener, router(state).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async move { server_state.stopped().await })
        .await;
    jobs.await?;
    Ok(served?)
}

/// Works beside a running server: WAL lets a second process write to the database.
async fn invite_admin(config: &Config, public_url: &PublicUrl) -> Result<(), Box<dyn std::error::Error>> {
    let store = open_store(config).await?;
    println!("{}", elea_server::invite_admin(public_url, &store, INVITATION_PATIENCE).await?);
    Ok(())
}

/// The originals and the database, for a command that works beside a running server.
async fn open_both(config: &Config) -> Result<(Storage, Store), Box<dyn std::error::Error>> {
    let own = config.clone();
    let storage = patiently(move || elea_server::read_originals(&own))
        .await?
        .map_err(|error| -> Box<dyn std::error::Error> { error })?;
    Ok((storage, open_store(config).await?))
}

/// Runs `work` on the directory of the originals, and says so when that takes long: a network share that is gone may not
/// answer at all.
async fn patiently<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, tokio::task::JoinError> {
    let mut work = tokio::task::spawn_blocking(work);
    tokio::select! {
        done = &mut work => return done,
        () = tokio::time::sleep(LONG) => {
            tracing::warn!("still working on the directory of the originals; is its network share there?");
        }
    }
    work.await
}

async fn open_store(config: &Config) -> Result<Store, Box<dyn std::error::Error>> {
    let path = config.database_path();
    Ok(tokio::task::spawn_blocking(move || Store::open(&path)).await??)
}

async fn shutdown_signal() {
    let interrupt = tokio::signal::ctrl_c();
    let mut terminate = match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(signal) => signal,
        Err(error) => {
            tracing::warn!(%error, "SIGTERM is not handled");
            let _ = interrupt.await;
            return;
        }
    };
    tokio::select! {
        _ = interrupt => {}
        _ = terminate.recv() => {}
    }
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut args = args.peekable();
    let command = match args.peek().map(String::as_str) {
        Some("invite-admin") => Some(Command::InviteAdmin),
        Some("verify") => Some(Command::Verify),
        Some("check-storage") => Some(Command::CheckStorage),
        Some("export") => {
            args.next();
            return parse_export(args);
        }
        Some("restore") => {
            args.next();
            let snapshot = args.next().ok_or("restore needs the snapshot file")?;
            Some(Command::Restore { snapshot: snapshot.into() })
        }
        Some("import-models") => {
            args.next();
            let source = args.next().ok_or("import-models needs the directory with the model files")?;
            Some(Command::ImportModels { source: source.into() })
        }
        _ => None,
    };
    if let Some(command) = command {
        if matches!(command, Command::InviteAdmin | Command::Verify | Command::CheckStorage) {
            args.next();
        }
        return match args.next() {
            None => Ok(command),
            Some(arg) => Err(format!("unknown argument: {arg}")),
        };
    }
    let mut addr = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--addr" => {
                let value = args.next().ok_or("--addr needs a value")?;
                addr = Some(value.parse().map_err(|_| format!("not a host:port address: {value}"))?);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Command::Serve { addr })
}

fn parse_export(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
    let (mut library, mut target, mut link) = (None, None, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--library" => {
                let value = args.next().ok_or("--library needs a value")?;
                library = Some(value.parse().map_err(|error: &str| error.to_owned())?);
            }
            "--link" => link = true,
            _ if arg.starts_with("--") || target.is_some() => return Err(format!("unknown argument: {arg}")),
            _ => target = Some(PathBuf::from(arg)),
        }
    }
    Ok(Command::Export {
        library: library.ok_or("export needs --library")?,
        target: target.ok_or("export needs the target directory")?,
        link,
    })
}

#[cfg(test)]
mod tests {
    use elea_server::Library;

    use super::{Command, parse_args, size};

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|&arg| arg.to_owned()))
    }

    #[test]
    fn serves_without_arguments() {
        assert_eq!(parse(&[]), Ok(Command::Serve { addr: None }));
    }

    #[test]
    fn takes_an_address() {
        assert_eq!(
            parse(&["--addr", "0.0.0.0:9000"]),
            Ok(Command::Serve { addr: Some("0.0.0.0:9000".parse().expect("address")) })
        );
        assert_eq!(
            parse(&["--addr", "[::1]:9000"]),
            Ok(Command::Serve { addr: Some("[::1]:9000".parse().expect("address")) })
        );
    }

    #[test]
    fn takes_the_invite_admin_command() {
        assert_eq!(parse(&["invite-admin"]), Ok(Command::InviteAdmin));
        assert_eq!(parse(&["invite-admin", "--addr", "0.0.0.0:9000"]), Err("unknown argument: --addr".to_owned()));
    }

    #[test]
    fn takes_the_restore_and_verify_commands() {
        assert_eq!(
            parse(&["restore", "/data/snapshots/a.sqlite"]),
            Ok(Command::Restore { snapshot: "/data/snapshots/a.sqlite".into() })
        );
        assert_eq!(parse(&["restore"]), Err("restore needs the snapshot file".to_owned()));
        assert_eq!(parse(&["restore", "a", "b"]), Err("unknown argument: b".to_owned()));
        assert_eq!(parse(&["verify"]), Ok(Command::Verify));
        assert_eq!(parse(&["verify", "now"]), Err("unknown argument: now".to_owned()));
        assert_eq!(parse(&["check-storage"]), Ok(Command::CheckStorage));
        assert_eq!(parse(&["check-storage", "/mnt"]), Err("unknown argument: /mnt".to_owned()));
    }

    #[test]
    fn takes_the_import_models_command() {
        assert_eq!(parse(&["import-models", "/media/usb"]), Ok(Command::ImportModels { source: "/media/usb".into() }));
        assert_eq!(parse(&["import-models"]), Err("import-models needs the directory with the model files".to_owned()));
        assert_eq!(parse(&["import-models", "a", "b"]), Err("unknown argument: b".to_owned()));
    }

    #[test]
    fn takes_the_export_command() {
        assert_eq!(
            parse(&["export", "--library", "personal:anna", "/backup/anna"]),
            Ok(Command::Export {
                library: Library::Personal("anna".to_owned()),
                target: "/backup/anna".into(),
                link: false
            })
        );
        assert_eq!(
            parse(&["export", "/backup/shared", "--link", "--library", "shared"]),
            Ok(Command::Export { library: Library::Shared, target: "/backup/shared".into(), link: true })
        );
        for (args, error) in [
            (&["export", "/x"][..], "export needs --library"),
            (&["export", "--library", "shared"], "export needs the target directory"),
            (&["export", "--library"], "--library needs a value"),
            (&["export", "--library", "anna", "/x"], "a library is personal:<username> or shared"),
            (&["export", "--library", "shared", "/x", "/y"], "unknown argument: /y"),
            (&["export", "--library", "shared", "--copy", "/x"], "unknown argument: --copy"),
        ] {
            assert_eq!(parse(args), Err(error.to_owned()), "{args:?}");
        }
    }

    #[test]
    fn sizes_read_in_decimal_units() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1_000), "1.0 kB");
        assert_eq!(size(1_550_000), "1.5 MB");
        assert_eq!(size(98_765_432_100), "98.7 GB");
        assert_eq!(size(u64::MAX), "18446744.0 TB");
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse(&["--addr"]), Err("--addr needs a value".to_owned()));
        assert_eq!(parse(&["--addr", "localhost"]), Err("not a host:port address: localhost".to_owned()));
        assert_eq!(parse(&["--port", "1"]), Err("unknown argument: --port".to_owned()));
    }
}
