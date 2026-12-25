//! Renders the mode cues: detuned supersaws through overdrive, chorus and a
//! short room.
//!
//! The countdown climbs Eb, F, F over a pulse that doubles every second. The
//! drop lands on G minor, and leaving Gaming Mode winds the same chord down.
//!
//! Every step uses only IEEE basic operations and [`dsp`] approximations, so
//! each platform renders the same bytes.

mod dsp;

use dsp::{Chorus, Dc, Filter, Noise, Room, Saw, drive, exp2, half_band, sin_turns, smooth};

pub const SAMPLE_RATE: u32 = 48_000;
/// Drive creates harmonics, so voices run at four times the output rate.
const RATE: f64 = SAMPLE_RATE as f64 * 4.0;
/// The countdown shows 3, 2 and 1 for a second each. The app draws on the
/// same grid of digits, pulses and hits, which its `beat` module describes.
const COUNTDOWN: f64 = 3.0;
const ENTER: f64 = 2.4;
const LEAVE: f64 = 1.5;
/// Loudest 100 ms of a cue, well below music and game levels.
const TARGET_RMS: f64 = 0.13;

/// Equal temperament, in semitones from A4.
fn note(semitones: f64) -> f64 {
    440.0 * exp2(semitones / 12.0)
}

const G1: f64 = -38.0;
const EB: [f64; 5] = [-30.0, -23.0, -18.0, -14.0, -11.0];
const F: [f64; 5] = [-28.0, -21.0, -16.0, -12.0, -9.0];
const GM: [f64; 6] = [-26.0, -19.0, -14.0, -11.0, -7.0, -2.0];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cue {
    Countdown,
    GamingEnter,
    GamingLeave,
}

impl Cue {
    pub const ALL: [Self; 3] = [Self::Countdown, Self::GamingEnter, Self::GamingLeave];

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Countdown => "countdown.wav",
            Self::GamingEnter => "gaming-enter.wav",
            Self::GamingLeave => "gaming-leave.wav",
        }
    }
}

pub fn wav_bytes(cue: Cue) -> Vec<u8> {
    // Linear trims calibrated on the finished WAVs to -19.5 LUFS integrated
    // (ffmpeg ebur128). The three cues have very different sustain times.
    let (frames, trim) = match cue {
        Cue::Countdown => (countdown(), 1.0),
        Cue::GamingEnter => (enter(), 1.047),
        Cue::GamingLeave => (leave(), 0.881),
    };
    encode(&master(frames, trim))
}

type Frame = [f64; 2];

/// A chord of seven-voice saws spread across the stereo field.
struct Supersaw {
    voices: Vec<Saw>,
    notes: usize,
}

impl Supersaw {
    const DETUNE: [f64; 7] = [-0.22, -0.13, -0.06, 0.0, 0.065, 0.14, 0.23];

    fn new(notes: usize, seed: u32) -> Self {
        let mut phases = Noise::new(seed);
        let voices = (0..notes * 7)
            .map(|_| Saw::new(phases.next() * 0.5 + 0.5))
            .collect();
        Self { voices, notes }
    }

    fn next(&mut self, chord: &[f64], bend: f64) -> Frame {
        let mut out = [0.0; 2];
        for (n, voices) in self.voices.chunks_mut(7).enumerate() {
            let base = note(chord[n] + bend);
            for (i, (saw, detune)) in voices.iter_mut().zip(Self::DETUNE).enumerate() {
                // First-order 2^x is exact enough for a fraction of a semitone.
                let value = saw.next(base * (1.0 + detune * 0.057_762) / RATE);
                let pan = 0.5 + 0.42 * (((i + n) % 7) as f64 / 3.0 - 1.0);
                out[0] += value * (1.0 - pan);
                out[1] += value * pan;
            }
        }
        out.map(|v| v / (self.notes as f64 * 1.6))
    }
}

/// A sine that falls from a click to a deep thump.
struct Kick {
    phase: f64,
}

impl Kick {
    fn next(&mut self, age: f64) -> f64 {
        if !(0.0..0.45).contains(&age) {
            self.phase = 0.0;
            return 0.0;
        }
        self.phase += (46.0 + 190.0 * exp2(-age * 42.0)) / RATE;
        let body = sin_turns(self.phase) * exp2(-age * 11.0) * smooth(age / 0.002);
        body * smooth((0.45 - age) / 0.05)
    }
}

/// Doubles the filter and the drive for both channels.
struct Channel {
    filters: [Filter; 2],
}

impl Channel {
    fn new() -> Self {
        Self {
            filters: [Filter::default(), Filter::default()],
        }
    }

    fn low(&mut self, input: Frame, cutoff: f64, resonance: f64) -> Frame {
        let mut out = input;
        for (value, filter) in out.iter_mut().zip(&mut self.filters) {
            *value = filter.next(*value, cutoff / RATE, resonance);
        }
        out
    }
}

fn add(out: &mut Frame, input: Frame, gain: f64) {
    out[0] += input[0] * gain;
    out[1] += input[1] * gain;
}

/// Render at four times the output rate, then through chorus and room.
fn render(seconds: f64, wet: f64, mut voice: impl FnMut(f64) -> Frame) -> Vec<Frame> {
    let frames = (seconds * RATE) as usize;
    let dry: Vec<Frame> = (0..frames).map(|i| voice(i as f64 / RATE)).collect();
    let mut chorus = Chorus::new(f64::from(SAMPLE_RATE));
    let mut room = Room::new();
    half_band(&half_band(&dry))
        .into_iter()
        .map(|frame| {
            let wide = chorus.next(frame);
            let echo = room.next(wide);
            [0, 1].map(|c| wide[c] + echo[c] * wet)
        })
        .collect()
}

fn countdown() -> Vec<Frame> {
    let mut chord = Supersaw::new(5, 7);
    let mut lead = Supersaw::new(1, 21);
    let mut tone = Channel::new();
    let mut bass = Saw::new(0.0);
    let mut bass_tone = Filter::default();
    let mut kick = Kick { phase: 0.0 };
    render(COUNTDOWN, 0.22, move |time| {
        let rise = (time / COUNTDOWN).min(1.0);
        let second = (time as usize).min(2);
        let beat = time - second as f64;
        // Pulses per second double with every digit: 4, 8, 16.
        let rate = [4.0, 8.0, 16.0][second];
        let pulse = beat * rate - (beat * rate).floor();
        let gate = smooth(pulse / 0.06) * (1.0 - smooth((pulse - 0.35) / 0.6));
        let depth = 1.0 - 0.35 * rise;
        let gate = 1.0 - depth + depth * gate;
        let notes = if second == 0 { EB } else { F };
        // The last second pulls the whole chord up towards the drop.
        let bend = 2.0 * smooth((time - 2.0) / 1.0) * if second == 2 { 1.0 } else { 0.0 };

        let open = exp2(rise * 4.3) * 420.0 * (0.75 + 0.6 * exp2(-pulse * 5.0));
        let saws = tone.low(chord.next(&notes, bend), open, 0.42);
        let push = 1.8 + 3.8 * rise;
        let mut out = saws.map(|v| drive(v * push) * gate * (0.34 + 0.3 * rise));

        let root = note(notes[0] - 12.0 + bend) / RATE;
        let low = bass_tone.next(bass.next(root), (160.0 + 700.0 * rise) / RATE, 0.3);
        let low = drive(low * 3.2) * gate * (0.3 + 0.12 * rise);
        add(&mut out, [low, low], 1.0);

        // A lone saw climbs two octaves over everything.
        let climb = smooth((time - 0.6) / 2.4);
        let siren = lead.next(&[-14.0], 24.0 * climb * climb);
        add(&mut out, siren, 0.3 * climb * (0.7 + 0.3 * gate));

        let hit = kick.next(beat);
        add(&mut out, [hit, hit], 0.75);

        // Full power to the end, because the drop follows right behind.
        out.map(|v| drive(v * 1.15))
    })
}

fn enter() -> Vec<Frame> {
    let mut chord = Supersaw::new(6, 11);
    let mut tone = Channel::new();
    let mut bass = Saw::new(0.0);
    let mut sub = 0.0;
    let mut kick = Kick { phase: 0.0 };
    render(ENTER, 0.3, move |time| {
        // Three hits half a second apart, each opening the chord again.
        let hit = (time * 2.0).floor().min(2.0) * 0.5;
        let age = time - hit;
        let pump = 0.32 + 0.68 * smooth(age / 0.2);
        let decay = exp2(-time * 0.9) * (1.0 - smooth((time - ENTER + 0.8) / 0.65));

        let scoop = -5.0 * exp2(-time * 38.0);
        let open = 900.0 + 9_500.0 * exp2(-time * 1.4) + 2_600.0 * exp2(-age * 7.0);
        let saws = tone.low(chord.next(&GM, scoop), open, 0.35);
        let mut out = saws.map(|v| drive(v * 5.2) * 0.66 * pump);

        let growl = drive(bass.next(note(G1) / RATE) * 1.4) * 0.22;
        sub += note(G1) / RATE;
        let low = (growl + sin_turns(sub) * 0.42) * pump;
        add(&mut out, [low, low], 1.0);
        out = out.map(|v| v * decay);

        let thump = kick.next(age);
        add(&mut out, [thump, thump], 0.95 - 0.2 * hit);

        let start = smooth(time / 0.004);
        let end = 1.0 - smooth((time - ENTER + 0.25) / 0.2);
        out.map(|v| drive(v * 1.1) * start * end)
    })
}

fn leave() -> Vec<Frame> {
    let mut chord = Supersaw::new(6, 19);
    let mut tone = Channel::new();
    let mut kick = Kick { phase: 0.0 };
    render(LEAVE, 0.3, move |time| {
        // Like a turntable losing power: pitch and brightness fall together.
        let fall = (time / 1.05).min(1.0);
        let bend = -19.0 * fall * fall;
        let open = 160.0 + 6_800.0 * exp2(-time * 5.2);
        let saws = tone.low(chord.next(&GM, bend), open, 0.4);
        let rate = 16.0 - 10.0 * fall;
        let wobble = 0.8 + 0.2 * sin_turns(time * rate);
        let level = smooth(time / 0.008) * (1.0 - smooth((time - 0.55) / 0.6));
        let mut out = saws.map(|v| drive(v * 3.6) * 0.6 * wobble * level);
        let thump = kick.next(time - 0.92);
        add(&mut out, [thump, thump], 0.45);
        let end = 1.0 - smooth((time - LEAVE + 0.2) / 0.16);
        out.map(|v| v * end)
    })
}

/// Remove rumble, compress the loudest hits and match perceived levels.
fn master(mut frames: Vec<Frame>, trim: f64) -> Vec<[i16; 2]> {
    let mut dc = [Dc::default(), Dc::default()];
    for frame in &mut frames {
        for (value, dc) in frame.iter_mut().zip(&mut dc) {
            *value = dc.next(*value);
        }
    }
    let gain = TARGET_RMS / loudest(&frames).max(1e-9);
    // Link both channels so the stereo image stays put. Track mean power
    // over 20 ms and halve the dB above the threshold (2:1 compression).
    let mut power = 0.0;
    let threshold = 0.8 * TARGET_RMS;
    for frame in &mut frames {
        let [l, r] = frame.map(|v| v * gain);
        power += ((l * l + r * r) * 0.5 - power) / (0.020 * f64::from(SAMPLE_RATE));
        let reduction = (power / (threshold * threshold)).max(1.0).sqrt().sqrt();
        *frame = [l, r].map(|v| v * trim / reduction);
    }
    let last = frames.len() - 1;
    let fade = f64::from(SAMPLE_RATE) * 0.004;
    frames
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let edge = smooth(i as f64 / fade) * smooth((last - i) as f64 / fade);
            frame.map(|value| (value * edge * 32_767.0).round() as i16)
        })
        .collect()
}

/// The RMS of the loudest 100 ms.
fn loudest(frames: &[Frame]) -> f64 {
    let window = SAMPLE_RATE as usize / 10;
    frames
        .chunks(window)
        .map(|chunk| {
            let power: f64 = chunk.iter().flatten().map(|v| v * v).sum();
            (power / (chunk.len() * 2) as f64).sqrt()
        })
        .fold(0.0, f64::max)
}

fn encode(frames: &[[i16; 2]]) -> Vec<u8> {
    let size = (frames.len() * 4) as u32;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((SAMPLE_RATE * 4).to_le_bytes());
    wav.extend(4_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.extend(frames.iter().flatten().flat_map(|v| v.to_le_bytes()));
    wav
}

/// `tan(pi * x)` for a cutoff `x` below half the sample rate.
fn warp(x: f64) -> f64 {
    let turns = x.clamp(1e-5, 0.45) * 0.5;
    sin_turns(turns) / sin_turns(turns + 0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(cue: Cue) -> Vec<[f64; 2]> {
        wav_bytes(cue)[44..]
            .chunks(4)
            .map(|b| {
                [[b[0], b[1]], [b[2], b[3]]].map(|v| f64::from(i16::from_le_bytes(v)) / 32_768.0)
            })
            .collect()
    }

    #[test]
    fn cues_are_clean_stereo_at_a_moderate_level() {
        for (cue, seconds) in [
            (Cue::Countdown, COUNTDOWN),
            (Cue::GamingEnter, ENTER),
            (Cue::GamingLeave, LEAVE),
        ] {
            let frames = frames(cue);
            assert_eq!(frames.len(), (seconds * f64::from(SAMPLE_RATE)) as usize);
            assert_eq!(frames[0], [0.0; 2]);
            assert_eq!(frames[frames.len() - 1], [0.0; 2]);
            let peak = frames
                .iter()
                .flatten()
                .fold(0.0, |m: f64, v| m.max(v.abs()));
            assert!(peak <= 0.6, "{cue:?} peaks at {peak}");
            let loud = loudest(&frames);
            assert!((0.1..0.14).contains(&loud), "{cue:?} is at {loud}");
            let width: f64 = frames.iter().map(|[l, r]| (l - r).abs()).sum();
            assert!(width > 0.0, "{cue:?} is mono");
        }
    }

    #[test]
    fn the_countdown_builds_up_with_every_digit() {
        let frames = frames(Cue::Countdown);
        let second = SAMPLE_RATE as usize;
        let power = |chunk: &[[f64; 2]]| chunk.iter().flatten().map(|v| v * v).sum::<f64>();
        let [three, two, one] = [0, 1, 2].map(|i| power(&frames[i * second..(i + 1) * second]));
        assert!(three < two && two < one, "{three} {two} {one}");
    }
}
