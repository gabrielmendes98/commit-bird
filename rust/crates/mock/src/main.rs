//! `commit-bird-mock`: serves the OpenAI/Groq mock on `$HOST:$PORT` (default `0.0.0.0:8787`).
//!
//! `commit-bird-mock --healthcheck` probes `GET /health` on `127.0.0.1:$PORT` and exits 0 when it
//! answers 200; the Docker image uses it because `debian:bookworm-slim` has no curl.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::ExitCode;
use std::time::Duration;

use commit_bird_mock::{DEFAULT_PORT, MockConfig};

fn port() -> u16 {
    std::env::var("PORT")
        .ok()
        .and_then(|p| p.trim().parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

fn healthcheck() -> ExitCode {
    let address = SocketAddr::from(([127, 0, 0, 1], port()));
    let probe = || -> std::io::Result<String> {
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream
            .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        Ok(response)
    };
    match probe() {
        Ok(response) if response.starts_with("HTTP/1.1 200") => ExitCode::SUCCESS,
        Ok(response) => {
            eprintln!("unhealthy: {}", response.lines().next().unwrap_or_default());
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("unhealthy: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    println!("commit-bird-mock shutting down");
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().skip(1).any(|arg| arg == "--healthcheck") {
        return healthcheck();
    }
    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let address = format!("{}:{}", host.trim(), port());
    let config = MockConfig::from_env();
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("commit-bird-mock: cannot listen on {address}: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "commit-bird-mock listening on http://{} (chunk delay {} ms)",
        listener
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or(address),
        config.delay.as_millis()
    );
    match commit_bird_mock::serve(listener, config, shutdown_signal()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("commit-bird-mock: {error}");
            ExitCode::FAILURE
        }
    }
}
