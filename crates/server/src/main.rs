//! Runs the Elea server, or one of its maintenance commands.

use std::io::IsTerminal;
use std::net::SocketAddr;
use std::process::ExitCode;

use elea_media::{Limits, Media, Tools};
use elea_server::{AppState, Config, DISPLAY_NAME, Derived, Passwords, PublicUrl, Storage, Store, router, run_jobs};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: elea-server [--addr <host:port>]\n       elea-server invite-admin";

/// What the binary was asked to do.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Run the server; `addr` overrides `ELEA_ADDR`.
    Serve { addr: Option<SocketAddr> },
    /// Print a link that creates an admin account, then exit.
    InviteAdmin,
}

#[tokio::main]
async fn main() -> ExitCode {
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
    }
}

async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let store = open_store(&config).await?;
    let (data_dir, derived_dir) = (config.data_dir.clone(), config.derived_dir.clone());
    let storage = tokio::task::spawn_blocking(move || Storage::open(&data_dir)).await??;
    let derived = tokio::task::spawn_blocking(move || Derived::open(&derived_dir)).await??;
    let media = Media::new(Tools::default(), Limits::detect());
    let passwords = tokio::task::spawn_blocking(Passwords::recommended).await??;
    let listener = TcpListener::bind(config.addr).await?;
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!(app = DISPLAY_NAME, addr = %config.addr, version, "listening");
    let state = AppState::new(version, config, store, storage, derived, media, passwords);

    let (stop, stopped) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    });
    let jobs = tokio::spawn(run_jobs(state.clone(), wait_for(stopped.clone())));
    let served = axum::serve(listener, router(state).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(wait_for(stopped))
        .await;
    jobs.await?;
    Ok(served?)
}

/// Completes once `stop` turns true, or when its sender is gone.
async fn wait_for(mut stop: watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}

/// Works beside a running server: WAL lets a second process write to the database.
async fn invite_admin(config: &Config, public_url: &PublicUrl) -> Result<(), Box<dyn std::error::Error>> {
    let store = open_store(config).await?;
    println!("{}", elea_server::invite_admin(public_url, &store).await?);
    Ok(())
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
    if args.peek().is_some_and(|arg| arg == "invite-admin") {
        args.next();
        return match args.next() {
            None => Ok(Command::InviteAdmin),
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

#[cfg(test)]
mod tests {
    use super::{Command, parse_args};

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
    fn rejects_bad_input() {
        assert_eq!(parse(&["--addr"]), Err("--addr needs a value".to_owned()));
        assert_eq!(parse(&["--addr", "localhost"]), Err("not a host:port address: localhost".to_owned()));
        assert_eq!(parse(&["--port", "1"]), Err("unknown argument: --port".to_owned()));
    }
}
