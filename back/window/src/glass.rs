//! The progress bars' animation clock (ported from Glass.java's shimmerX / sweepX). The window's 40 ms timer turns
//! the clock into two phases (0..1) for the `Anim` global; the bars place their highlight from them
//! (widgets.slint's `ProgressBar`: the shimmer from just left of the fill to its end, the block inside the bar).

/// One shimmer pass across a progress bar.
pub const SHIMMER_MS: i64 = 1800;
/// One back-and-forth of the indeterminate block.
pub const SWEEP_MS: i64 = 2000;
/// How often the bars move while a download shows (never otherwise).
pub const TICK_MS: u64 = 40;

/// 0..1 along one shimmer pass.
pub fn shimmer_phase(t: i64) -> f64 {
    t.rem_euclid(SHIMMER_MS) as f64 / SHIMMER_MS as f64
}

/// 0..1..0: the indeterminate block left to right and back.
pub fn sweep_phase(t: i64) -> f64 {
    let phase = t.rem_euclid(SWEEP_MS) as f64 / SWEEP_MS as f64;
    if phase < 0.5 {
        phase * 2.0
    } else {
        (1.0 - phase) * 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shimmer_sweeps_and_repeats() {
        let mut prev = shimmer_phase(0);
        let (mut inside, mut moves) = (true, false);
        for t in (0..SHIMMER_MS).step_by(40) {
            let p = shimmer_phase(t);
            inside &= (0.0..1.0).contains(&p);
            moves |= p > prev;
            prev = p;
        }
        assert!(inside && moves);
        assert_eq!(shimmer_phase(123), shimmer_phase(123 + SHIMMER_MS));
    }

    #[test]
    fn sweep_goes_and_returns() {
        let (mut min, mut max, mut fits) = (f64::MAX, -1.0f64, true);
        for t in (0..SWEEP_MS).step_by(20) {
            let p = sweep_phase(t);
            fits &= (0.0..=1.0).contains(&p);
            min = min.min(p);
            max = max.max(p);
        }
        assert!(fits);
        assert!(min < 0.02 && max > 0.98, "{min}..{max}");
        assert!((sweep_phase(0) - sweep_phase(SWEEP_MS)).abs() < 1e-9);
    }
}
