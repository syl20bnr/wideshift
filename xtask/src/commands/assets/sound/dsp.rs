//! Signal blocks built from IEEE basic operations only. The platform math
//! library rounds `sin` and `exp` differently on each system.
use super::warp;

/// The sine of `turns` whole turns, to about 1e-7.
pub fn sin_turns(turns: f64) -> f64 {
    // Fold into a quarter turn, where the series converges quickly.
    let t = turns - (turns + 0.5).floor();
    let t = if t > 0.25 {
        0.5 - t
    } else if t < -0.25 {
        -0.5 - t
    } else {
        t
    };
    let x = t * std::f64::consts::TAU;
    let s = x * x;
    x * (1.0 - s / 6.0 * (1.0 - s / 20.0 * (1.0 - s / 42.0 * (1.0 - s / 72.0 * (1.0 - s / 110.0)))))
}

pub fn exp2(x: f64) -> f64 {
    let whole = x.floor();
    let y = (x - whole) * std::f64::consts::LN_2;
    let mut term = 1.0;
    let mut sum = 1.0;
    for i in 1..11 {
        term *= y / f64::from(i);
        sum += term;
    }
    let step = if whole < 0.0 { 0.5 } else { 2.0 };
    for _ in 0..(whole.abs() as u32).min(1_000) {
        sum *= step;
    }
    sum
}

pub fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Tube-like saturation that never exceeds 1.
pub fn drive(x: f64) -> f64 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// White noise in `-1..1`.
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / 2_147_483_648.0 - 1.0
    }
}

/// A saw with its step smoothed by a polynomial against aliasing.
pub struct Saw(f64);

impl Saw {
    pub fn new(phase: f64) -> Self {
        Self(phase)
    }

    pub fn next(&mut self, step: f64) -> f64 {
        self.0 += step;
        self.0 -= self.0.floor();
        let mut value = 2.0 * self.0 - 1.0;
        if self.0 < step {
            let t = self.0 / step;
            value -= t + t - t * t - 1.0;
        } else if self.0 > 1.0 - step {
            let t = (self.0 - 1.0) / step;
            value -= t * t + t + t + 1.0;
        }
        value
    }
}

/// A state variable filter that stays stable while its cutoff sweeps.
#[derive(Default)]
pub struct Filter {
    one: f64,
    two: f64,
}

impl Filter {
    /// `cutoff` is a share of the sample rate, `resonance` goes up to 1.
    pub fn next(&mut self, input: f64, cutoff: f64, resonance: f64) -> f64 {
        let g = warp(cutoff);
        let k = 2.0 - 1.8 * resonance;
        let a = 1.0 / (1.0 + g * (g + k));
        let v3 = input - self.two;
        let band = a * self.one + a * g * v3;
        let low = self.two + g * band;
        self.one = 2.0 * band - self.one;
        self.two = 2.0 * low - self.two;
        low
    }
}

struct Delay {
    line: Vec<f64>,
    at: usize,
}

impl Delay {
    fn new(length: usize) -> Self {
        Self {
            line: vec![0.0; length],
            at: 0,
        }
    }

    fn write(&mut self, value: f64) {
        self.at = (self.at + 1) % self.line.len();
        self.line[self.at] = value;
    }

    /// The value written `delay` samples ago, between samples too.
    fn read(&self, delay: f64) -> f64 {
        let whole = delay.floor();
        let part = delay - whole;
        let length = self.line.len();
        let at = |back: usize| self.line[(self.at + length - back) % length];
        at(whole as usize) * (1.0 - part) + at(whole as usize + 1) * part
    }
}

/// Three slowly moving copies per side, a third of a turn apart.
pub struct Chorus {
    rate: f64,
    lines: [Delay; 2],
    time: f64,
}

impl Chorus {
    pub fn new(rate: f64) -> Self {
        let length = (rate * 0.03) as usize;
        Self {
            rate,
            lines: [Delay::new(length), Delay::new(length)],
            time: 0.0,
        }
    }

    pub fn next(&mut self, input: [f64; 2]) -> [f64; 2] {
        self.time += 1.0 / self.rate;
        let mut out = input;
        for (side, (value, line)) in out.iter_mut().zip(&mut self.lines).enumerate() {
            line.write(*value);
            let mut copies = 0.0;
            for i in 0..3 {
                let turn = f64::from(i) / 3.0 + side as f64 * 0.25;
                let sway = sin_turns(self.time * (0.55 + 0.17 * f64::from(i)) + turn);
                copies += line.read((0.0125 + 0.0042 * sway) * self.rate);
            }
            *value = *value * 0.74 + copies * 0.26;
        }
        out
    }
}

/// Four crossed delay lines: a short, dark room.
pub struct Room {
    lines: [Delay; 4],
    damp: [f64; 4],
}

impl Room {
    const LENGTHS: [usize; 4] = [1_433, 1_867, 2_311, 2_819];

    pub fn new() -> Self {
        Self {
            lines: Self::LENGTHS.map(|length| Delay::new(length + 2)),
            damp: [0.0; 4],
        }
    }

    pub fn next(&mut self, input: [f64; 2]) -> [f64; 2] {
        let mut heard = [0.0; 4];
        for (i, value) in heard.iter_mut().enumerate() {
            let raw = self.lines[i].read(Self::LENGTHS[i] as f64 - 1.0);
            self.damp[i] += (raw - self.damp[i]) * 0.38;
            *value = self.damp[i];
        }
        let half = heard.iter().sum::<f64>() * 0.5;
        for (i, line) in self.lines.iter_mut().enumerate() {
            line.write(input[i % 2] * 0.5 + (heard[i] - half) * 0.72);
        }
        [heard[0] + heard[2], heard[1] + heard[3]]
    }
}

/// Blocks a constant offset, which would click at the edges.
#[derive(Default)]
pub struct Dc {
    input: f64,
    output: f64,
}

impl Dc {
    pub fn next(&mut self, value: f64) -> f64 {
        self.output = value - self.input + 0.9975 * self.output;
        self.input = value;
        self.output
    }
}

/// Halve the sample rate behind a windowed sinc low-pass.
pub fn half_band(frames: &[[f64; 2]]) -> Vec<[f64; 2]> {
    const REACH: isize = 23;
    let taps: Vec<f64> = (-REACH..=REACH)
        .map(|i| {
            let x = i as f64;
            let window = 0.54 + 0.46 * sin_turns(x / (2.0 * (REACH + 1) as f64) + 0.25);
            if i == 0 {
                0.5
            } else {
                sin_turns(x / 4.0) / (std::f64::consts::PI * x) * window
            }
        })
        .collect();
    (0..frames.len() / 2)
        .map(|i| {
            let mut out = [0.0; 2];
            for (tap, offset) in taps.iter().zip(-REACH..) {
                let at = (i * 2).checked_add_signed(offset);
                if let Some(frame) = at.and_then(|at| frames.get(at)) {
                    out[0] += tap * frame[0];
                    out[1] += tap * frame[1];
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approximations_match_the_math_library() {
        for i in -400..400 {
            let x = f64::from(i) / 97.0;
            assert!((sin_turns(x) - (x * std::f64::consts::TAU).sin()).abs() < 1e-6);
            assert!((exp2(x) / x.exp2() - 1.0).abs() < 1e-9);
        }
    }
}
