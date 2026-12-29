//! The timeline that the countdown shares with its sound.
//!
//! `xtask` renders the cues on the same grid: a hit with every digit, pulses
//! that double with it, and right behind them a drop of three hits. The first
//! hit starts setup and the last ends the animation.
use std::time::Duration;

pub const COUNTDOWN: Duration = Duration::from_secs(3);
/// From the first hit of the drop to the last.
pub const DROP: Duration = Duration::from_secs(1);
/// Pulses per second under each digit.
const RATES: [f32; 3] = [4., 8., 16.];
/// Every pulse of the countdown.
pub const PULSES: usize = 28;
/// Seconds between the hits of the drop.
const HIT: f32 = 0.5;

/// Pulses heard so far, with the share of the current one.
pub fn pulses(seconds: f32) -> f32 {
    let mut left = seconds.max(0.);
    let mut sum = 0.;
    for rate in RATES {
        sum += left.min(1.) * rate;
        left = (left - 1.).max(0.);
    }
    sum
}

/// How bright the last hit of the drop still is, from 1 to 0.
pub fn hit(seconds: f32) -> f32 {
    let drop = seconds - COUNTDOWN.as_secs_f32();
    if drop < 0. {
        return 0.;
    }
    let age = drop - (drop / HIT).floor().min(2.) * HIT;
    (1. - age / HIT).max(0.).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_double_with_every_digit() {
        let at = [0., 0.5, 1., 1.5, 2., 2.5, 3., 9.];
        assert_eq!(at.map(pulses), [0., 2., 4., 8., 12., 20., 28., 28.]);
        assert_eq!(pulses(3.) as usize, PULSES);
    }

    #[test]
    fn the_drop_hits_three_times() {
        assert_eq!(
            [2.9, 2.99, 3., 3.5, 4., 4.6].map(hit),
            [0., 0., 1., 1., 1., 0.]
        );
        assert!(hit(3.25) < 0.3);
        assert_eq!(DROP.as_secs_f32(), 2. * HIT);
    }
}
