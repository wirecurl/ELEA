//! Runs the Elea server.

use std::net::SocketAddr;
use std::process::ExitCode;

use elea_server::{DISPLAY_NAME, router};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

const DEFAULT_ADDR: &str = "127.0.0.1:8470";
const USAGE: &str = "usage: elea-server [--addr <host:port>]";

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let addr = match parse_args(std::env::args().skip(1)) {
        Ok(addr) => addr,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(addr).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server stopped");
            ExitCode::FAILURE
        }
    }
}

async fn run(addr: SocketAddr) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    let version = env!("CARGO_PKG_VERSION");
    tracing::info!(app = DISPLAY_NAME, %addr, version, "listening");
    axum::serve(listener, router(version)).with_graceful_shutdown(shutdown_signal()).await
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

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<SocketAddr, String> {
    let mut addr = DEFAULT_ADDR.to_owned();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--addr" => addr = args.next().ok_or("--addr needs a value")?,
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    addr.parse().map_err(|_| format!("not a host:port address: {addr}"))
}

#[cfg(test)]
mod tests {
    use super::parse_args;

    fn parse(args: &[&str]) -> Result<String, String> {
        parse_args(args.iter().map(|&arg| arg.to_owned())).map(|addr| addr.to_string())
    }

    #[test]
    fn defaults_to_localhost() {
        assert_eq!(parse(&[]), Ok("127.0.0.1:8470".to_owned()));
    }

    #[test]
    fn takes_an_address() {
        assert_eq!(parse(&["--addr", "0.0.0.0:9000"]), Ok("0.0.0.0:9000".to_owned()));
        assert_eq!(parse(&["--addr", "[::1]:9000"]), Ok("[::1]:9000".to_owned()));
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse(&["--addr"]), Err("--addr needs a value".to_owned()));
        assert_eq!(parse(&["--addr", "localhost"]), Err("not a host:port address: localhost".to_owned()));
        assert_eq!(parse(&["--port", "1"]), Err("unknown argument: --port".to_owned()));
    }
}
