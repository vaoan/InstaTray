//! The progress bars' animation math (port of Glass.java's shimmerX / sweepX). The window's 40 ms timer turns the
//! clock into two phases (0..1) for the `Anim` global; the bars place their highlight from them.

/// One shimmer pass across a progress bar, and the width of its highlight (Anim.shimmer-band).
pub const SHIMMER_MS: i64 = 1800;
pub const SHIMMER_BAND: f64 = 80.0;
/// One back-and-forth of the indeterminate block.
pub const SWEEP_MS: i64 = 2000;
/// How often the bars move while a download shows (never otherwise).
pub const TICK_MS: u64 = 40;

/// 0..1 along one shimmer pass.
pub fn shimmer_phase(t: i64) -> f64 {
    t.rem_euclid(SHIMMER_MS) as f64 / SHIMMER_MS as f64
}

/// Left edge of the shimmer highlight at time t: from -band (hidden left) towards the right end, then again.
pub fn shimmer_x(t: i64, width: f64) -> f64 {
    -SHIMMER_BAND + (width + SHIMMER_BAND) * shimmer_phase(t)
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

/// Left edge of the indeterminate block at time t, always inside the bar.
pub fn sweep_x(t: i64, width: f64, block: f64) -> f64 {
    sweep_phase(t) * (width - block).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shimmer_sweeps_and_repeats() {
        let w = 300.0;
        let mut prev = shimmer_x(0, w);
        let (mut inside, mut moves) = (true, false);
        for t in (0..SHIMMER_MS).step_by(40) {
            let x = shimmer_x(t, w);
            inside &= x >= -SHIMMER_BAND && x <= w;
            moves |= x > prev;
            prev = x;
        }
        assert!(inside && moves);
        assert_eq!(shimmer_x(123, w), shimmer_x(123 + SHIMMER_MS, w));
    }

    #[test]
    fn sweep_stays_in_the_bar_and_returns() {
        let (w, block) = (300.0, 60.0);
        let (mut min, mut max, mut fits) = (f64::MAX, -1.0f64, true);
        for t in (0..SWEEP_MS).step_by(20) {
            let x = sweep_x(t, w, block);
            fits &= x >= 0.0 && x + block <= w;
            min = min.min(x);
            max = max.max(x);
        }
        assert!(fits);
        assert!(min < 5.0 && max > w - block - 5.0, "{min}..{max}");
        assert!((sweep_x(0, w, block) - sweep_x(SWEEP_MS, w, block)).abs() < 1e-9);
    }
}
