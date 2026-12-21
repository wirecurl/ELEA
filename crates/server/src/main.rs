//! Runs the Elea server, or one of its maintenance commands.

use std::io::IsTerminal;
use std::net::SocketAddr;
use std::process::ExitCode;

use elea_server::{AppState, Config, DISPLAY_NAME, Store, router};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: elea-server [--addr <host:port>]";

/// What the binary was asked to do.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Run the server; `addr` overrides `ELEA_ADDR`.
    Serve { addr: Option<SocketAddr> },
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
    let result = match command {
        Command::Serve { addr } => serve(Config { addr: addr.unwrap_or(config.addr), ..config }).await,
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server stopped");
            ExitCode::FAILURE
        }
    }
}

async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let path = config.database_path();
    let store = tokio::task::spawn_blocking(move || Store::open(&path)).await??;
    let listener = TcpListener::bind(config.addr).await?;
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!(app = DISPLAY_NAME, addr = %config.addr, version, "listening");
    axum::serve(listener, router(AppState::new(version, config, store)))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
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

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Command, String> {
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
    fn rejects_bad_input() {
        assert_eq!(parse(&["--addr"]), Err("--addr needs a value".to_owned()));
        assert_eq!(parse(&["--addr", "localhost"]), Err("not a host:port address: localhost".to_owned()));
        assert_eq!(parse(&["--port", "1"]), Err("unknown argument: --port".to_owned()));
    }
}
