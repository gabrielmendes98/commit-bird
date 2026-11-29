//! Tests ported from `tests/*.test.cjs` (each test names its source), plus tests for
//! the audio pipeline that replaced the macOS capture helper. HTTP mocks are in-process
//! `axum` servers on 127.0.0.1.

mod audio;
mod auto_answer;
mod live;
mod notes;
mod openai;
mod prompts;
mod request;
mod service;
mod stt;
mod tickets;

/// Serves `router` on an ephemeral local port and returns its base URL.
pub(crate) async fn serve(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock server");
    let address = listener.local_addr().expect("mock server address");
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("mock server");
    });
    format!("http://{address}")
}
