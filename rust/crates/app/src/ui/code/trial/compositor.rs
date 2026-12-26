//! Correlate the Windows desktop clock with an automated stage sample.
//! Never collect display IDs, window titles or per-window statistics.

#[derive(Clone, Copy)]
pub(crate) struct Snapshot {
    refreshes: u64,
    frames: u64,
    rate: (u32, u32),
}

#[cfg(target_os = "windows")]
pub(crate) fn snapshot() -> Option<Snapshot> {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo},
    };

    let mut info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // DWM reports desktop counters with a null handle. No wait for a
    // refresh here. The caller reads this only outside the timed interval.
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.ok()?;
    let rate = info.rateRefresh;
    Some(Snapshot {
        refreshes: info.cRefresh,
        frames: info.cFrame,
        rate: (rate.uiNumerator, rate.uiDenominator),
    })
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn snapshot() -> Option<Snapshot> {
    None
}

pub(crate) fn delta(before: Option<Snapshot>, after: Option<Snapshot>) -> Option<serde_json::Value> {
    let (before, after) = (before?, after?);
    let (num, den) = before.rate;
    if after.rate != before.rate || num == 0 || den == 0 {
        return None;
    }
    let refreshes = after.refreshes.checked_sub(before.refreshes)?;
    let frames = after.frames.checked_sub(before.frames)?;
    Some(serde_json::json!({
        "nominalHz": f64::from(num) / f64::from(den),
        "refreshes": refreshes,
        "frames": frames,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: Snapshot = Snapshot { refreshes: 100, frames: 70, rate: (60_000, 1001) };

    #[test]
    fn reports_only_deltas_at_the_same_refresh_rate() {
        let end = Snapshot { refreshes: 700, frames: 510, ..SAMPLE };
        let report = delta(Some(SAMPLE), Some(end)).unwrap();
        assert_eq!(report.as_object().unwrap().len(), 3);
        assert_eq!(report["refreshes"], 600);
        assert_eq!(report["frames"], 440);
        assert!((report["nominalHz"].as_f64().unwrap() - 59.94).abs() < 0.001);
        let paused = delta(Some(SAMPLE), Some(SAMPLE)).unwrap();
        assert_eq!(paused["frames"], 0);
    }

    #[test]
    fn discards_unavailable_reset_and_mixed_clock_samples() {
        assert!(delta(None, Some(SAMPLE)).is_none());
        assert!(delta(Some(SAMPLE), None).is_none());
        for end in [
            Snapshot { refreshes: 99, ..SAMPLE },
            Snapshot { frames: 69, ..SAMPLE },
            Snapshot { rate: (120, 1), ..SAMPLE },
        ] {
            assert!(delta(Some(SAMPLE), Some(end)).is_none());
        }
        for rate in [(0, 1), (60, 0)] {
            let sample = Some(Snapshot { rate, ..SAMPLE });
            assert!(delta(sample, sample).is_none());
        }
    }
}
