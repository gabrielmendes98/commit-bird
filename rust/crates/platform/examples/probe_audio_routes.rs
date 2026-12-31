//! Windows rehearsal for switching WASAPI loopback between two real outputs.
//! With no arguments, list available outputs without opening them. With
//! --switch FIRST SECOND, read packet counts only. Never open the microphone,
//! write audio to disk, send it to a provider, or change the OS default device.

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_audio_routes: Windows loopback only");
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    use commit_bird_core::{AudioSource::System, CaptureDevice};
    use commit_bird_platform::audio::{self, Endpoint, Selection};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let inventory = audio::inventory()?;
    let endpoints = &inventory.available.system;
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        for (index, endpoint) in endpoints.iter().enumerate() {
            println!("{index}  {}", endpoint.name);
        }
        return Ok(());
    }
    let usage = "Use --switch FIRST SECOND with two distinct output indices";
    let [flag, first, second] = args.as_slice() else {
        return Err(usage.into());
    };
    let endpoint = |index: &str| {
        index
            .parse::<usize>()
            .ok()
            .and_then(|i| endpoints.get(i))
            .ok_or(usage)
    };
    let (first, second) = (endpoint(first)?, endpoint(second)?);
    if flag != "--switch" || first.id == second.id || audio::synthetic_inputs() {
        return Err(usage.into());
    }
    let route = |device: &Endpoint| Selection {
        system: Some(device.clone()),
        microphone: None,
    };
    let (tx, rx) = mpsc::channel();
    let mut capture = audio::start_selected(System, &route(first), tx)?;
    let verify = |session: &audio::CaptureHandle, expected: &Endpoint| -> Result<(), String> {
        let [output] = session.devices() else {
            return Err("Expected one active route".into());
        };
        if output.device != CaptureDevice::System || output.name != expected.name {
            return Err("The active route changed unexpectedly".into());
        }
        // Ignore packets already queued during the switch. A silent output is
        // healthy if fresh packets continue after the three-second stall limit.
        while rx.try_recv().is_ok() {}
        let start = Instant::now();
        let before = session.frames_delivered();
        let mut count = 0;
        let mut last = start;
        while start.elapsed() < Duration::from_millis(3200) {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(frame) if frame.device == CaptureDevice::System => {
                    count += 1;
                    last = Instant::now();
                }
                Ok(_) => return Err("Unexpected microphone input".into()),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("Capture stopped".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        let meter = session
            .input(CaptureDevice::System)
            .ok_or("Missing meter")?
            .read();
        if session.frames_delivered() <= before
            || count < 3
            || last.elapsed() > Duration::from_millis(500)
            || meter.stalled
            || meter.disconnected
            || session.error().is_some()
        {
            return Err("No continuous loopback packets".into());
        }
        println!(
            "PASS {count} fresh packets at {} Hz on {}",
            output.sample_rate, output.name
        );
        Ok(())
    };
    verify(&capture, first)?;
    for output in [second, first] {
        capture.switch(System, &route(output), None)?;
        verify(&capture, output)?;
    }
    let missing = Endpoint {
        id: "missing-output-fixture".into(),
        name: "Missing output".into(),
    };
    if capture.switch(System, &route(&missing), None).is_ok() {
        return Err("Missing output was accepted".into());
    }
    verify(&capture, first)?;
    capture.switch(System, &route(first), Some(CaptureDevice::System))?;
    verify(&capture, first)?;
    capture.stop();
    if capture
        .switch(System, &route(first), Some(CaptureDevice::System))
        .is_ok()
    {
        return Err("Late retry restarted a stopped capture".into());
    }
    while rx.try_recv().is_ok() {}
    if !matches!(
        rx.recv_timeout(Duration::from_millis(500)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ) {
        return Err("Capture channel remained open".into());
    }
    if audio::inventory()?.defaults != inventory.defaults {
        return Err("System defaults changed during test".into());
    }
    println!("PASS failed switch, retry, stop, late retry and unchanged OS defaults");
    Ok(())
}
