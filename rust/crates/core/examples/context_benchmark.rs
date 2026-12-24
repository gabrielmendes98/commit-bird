//! Compare the Rust and Electron document extraction on the same input.
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("document path");
    let runs: usize = args.next().expect("number of runs").parse().unwrap();
    assert!(runs > 0);
    let expected = commit_bird_core::context::extract_text(&path).unwrap();
    for _ in 0..5 {
        black_box(commit_bird_core::context::extract_text(&path).unwrap());
    }
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let start = Instant::now();
        let text = black_box(commit_bird_core::context::extract_text(&path).unwrap());
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(text, expected);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::json!({
            "bytes": expected.len(),
            "median_ms": samples[runs / 2],
            "p95_ms": samples[(runs * 95 / 100).min(runs - 1)]
        })
    );
}
