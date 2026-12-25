//! The monitor at the top of the window. It shows the desktop, closes in on
//! the game during the countdown and lights up in Gaming Mode.
use std::time::{Duration, Instant};

use ueye::{
    core::theme::Paint,
    prelude::*,
    primitives::{Canvas, CanvasPicture, DrawingFrame, Length as Extent, SizedDrawing},
};

use super::pen::{Pen, Point, bevel, ease, shade};
use crate::{
    beat,
    chrome::{GREEN, INK, LILAC, ORANGE, PURPLE},
    display::Resolution,
    session::Phase,
};

pub const HEIGHT: f32 = 236.;
/// Fast enough for the countdown.
const FRAME: Duration = Duration::from_millis(16);
/// The slow light of a window that waits.
const IDLE_FRAME: Duration = Duration::from_millis(66);

/// The time between frames, or none while everything stands still.
pub fn pace(phase: Phase) -> Option<Duration> {
    match phase {
        Phase::Desktop => Some(IDLE_FRAME),
        // Leave the processor to the game.
        Phase::Gaming => None,
        _ => Some(FRAME),
    }
}

/// What is drawn now shows about a frame later.
const LEAD: Duration = FRAME;

/// The countdown runs on the clock of the session. Scenes stand still.
#[derive(Clone, Copy, Debug)]
pub enum Clock {
    Since(Instant),
    At(f32),
}

impl Clock {
    pub fn seconds(self) -> f32 {
        match self {
            Self::Since(start) => (start.elapsed() + LEAD).as_secs_f32(),
            Self::At(seconds) => seconds,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hero {
    pub phase: Phase,
    pub countdown: Clock,
    pub native: Resolution,
    /// The resolution of the game, or none if it stays as it is.
    pub game: Option<Resolution>,
}

impl Hero {
    pub fn view<M: Clone + 'static>(self, label: String) -> Element<M> {
        let revision = self.revision();
        let canvas = Canvas::sized(self, revision)
            .width(Extent::FILL)
            .height(Extent::Px(HEIGHT))
            .label(label);
        match pace(self.phase) {
            Some(frame) => canvas.animate(frame).into(),
            None => canvas.into(),
        }
    }

    fn revision(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash as _, Hasher as _};
        let mut hasher = DefaultHasher::new();
        std::mem::discriminant(&self.phase).hash(&mut hasher);
        (self.native, self.game).hash(&mut hasher);
        hasher.finish()
    }

    /// How far the sides have closed in, from 0 to 1.
    fn closed(&self) -> f32 {
        match self.phase {
            Phase::Desktop | Phase::EnterPressed | Phase::Restoring => 0.,
            Phase::Countdown(_) => {
                let progress = self.countdown.seconds() / beat::COUNTDOWN.as_secs_f32();
                ease(progress.clamp(0., 1.))
            }
            Phase::Activating | Phase::Gaming | Phase::RestorePressed => 1.,
        }
    }

    /// Everything that moves during the countdown moves on its pulses.
    fn pulses(&self) -> f32 {
        match self.phase {
            Phase::Countdown(_) => beat::pulses(self.countdown.seconds()),
            Phase::Activating => beat::PULSES as f32,
            _ => 0.,
        }
    }

    /// The light of the last hit of the drop.
    fn hit(&self) -> f32 {
        match self.phase {
            Phase::Activating => beat::hit(self.countdown.seconds()),
            _ => 0.,
        }
    }

    /// The part of the monitor that the game fills.
    fn game_share(&self) -> f32 {
        let aspect = |r: Resolution| r.width as f32 / r.height.max(1) as f32;
        self.game
            .map_or(1., |game| (aspect(game) / aspect(self.native)).min(1.))
    }
}

impl SizedDrawing for Hero {
    fn draw(&self, frame: &DrawingFrame) -> CanvasPicture {
        let mut pen = Pen::default();
        let [width, height] = frame.size;
        let time = (frame.time % 3_600.) as f32;
        let closed = self.closed();
        let color = match self.phase {
            Phase::Activating | Phase::Gaming | Phase::RestorePressed => GREEN,
            Phase::Desktop | Phase::EnterPressed => PURPLE,
            _ => ORANGE,
        };

        // The monitor keeps the proportions of the real one.
        let aspect = self.native.width as f32 / self.native.height.max(1) as f32;
        let w = (width - 24.).min((height - 52.) * aspect);
        let h = w / aspect;
        let screen = [(width - w) / 2., 10. + (height - 52. - h) / 2., w, h];
        floor(
            &mut pen,
            frame.size,
            screen,
            time + self.pulses() / 1.4,
            color,
        );

        pen.shape(bevel(screen, 10.), INK);
        self.picture(&mut pen, screen, closed, time);
        let power = match self.phase {
            Phase::Desktop => 0.75 + 0.15 * (time * 1.6).sin(),
            _ => 1.,
        };
        pen.neon(bevel(screen, 10.), true, 2.5, PURPLE, power);
        pen.finish()
    }
}

impl Hero {
    fn picture(&self, pen: &mut Pen, [x, y, w, h]: [f32; 4], closed: f32, time: f32) {
        let inner = [x + 5., y + 5., w - 10., h - 10.];
        let [ix, iy, iw, ih] = inner;
        let center = [x + w / 2., y + h / 2.];
        let game = (iw * self.game_share()).min(iw);
        let side = (iw - game) / 2.;
        if closed < 1. {
            desktop(pen, inner, 1. - closed);
        }

        // Shutters slide from the edges to the frame of the game.
        let cover = side * closed;
        if cover > 0.5 {
            for left in [ix, ix + iw - cover] {
                pen.rect([left, iy, cover, ih], INK);
            }
        }
        let zone = [ix + cover, iy, iw - 2. * cover, ih];
        if closed > 0. {
            let glow = Paint::linear(
                GREEN.alpha(0.30 * closed + 0.25 * self.hit()),
                GREEN.alpha(0.05 * closed),
                90.,
            );
            pen.rect(zone, shade(GREEN, 0.05).alpha(closed));
            pen.rect(zone, glow);
            pen.neon(bevel(zone, 4.), true, 1.75, GREEN, closed);
        }

        match self.phase {
            Phase::Countdown(_) => {
                let seconds = self.countdown.seconds();
                let (digit, beat) = (3 - seconds.min(2.) as u8, seconds.fract());
                let size = h * (0.62 - 0.14 * ease(beat * 3.));
                pen.title(center, size, digit.to_string(), GREEN);
            }
            Phase::Activating => {
                let size = fit("GAME ON", zone) * (1. + 0.2 * self.hit());
                pen.title(center, size, "GAME ON", GREEN);
            }
            Phase::Gaming | Phase::RestorePressed => {
                pen.title(center, fit("GAME ON", zone), "GAME ON", GREEN);
            }
            Phase::Restoring => pen.title(center, fit("GOING WIDE", zone), "GOING WIDE", LILAC),
            Phase::Desktop | Phase::EnterPressed => {}
        }

        // The chevrons of the logo push towards the game while it waits.
        let room = side * (1. - closed) + side * closed;
        let reach = (room * 0.34).min(h * 0.13);
        if reach > 4. {
            let drift = match self.phase {
                Phase::Activating | Phase::Gaming | Phase::RestorePressed => 0.,
                Phase::Countdown(_) => (self.pulses() / 4.).fract(),
                _ => (time * 1.4).fract(),
            };
            let shift = (drift - 0.5) * room * 0.3;
            let fade = 1. - (2. * drift - 1.).abs().powi(3);
            for (edge, sign) in [(ix + room / 2., 1.), (ix + iw - room / 2., -1.)] {
                let tip = edge + sign * (reach / 2. + shift);
                let points: [Point; 3] = [
                    [tip - sign * reach, center[1] - reach],
                    [tip, center[1]],
                    [tip - sign * reach, center[1] + reach],
                ];
                pen.neon(points, false, reach * 0.24, LILAC, 0.25 + 0.6 * fade);
            }
        }
        if closed == 0. && side > 0. {
            target(pen, [ix + side, iy + 6., game, ih - 12.], time);
        }
    }
}

/// The size at which a title fills most of its frame, but not too tall.
fn fit(title: &str, [_, _, w, h]: [f32; 4]) -> f32 {
    // The logo typeface is about as wide as it is tall.
    (h * 0.2).min(w * 0.8 / title.len() as f32)
}

/// Windows and a taskbar, fading out as the game takes over.
fn desktop(pen: &mut Pen, [x, y, w, h]: [f32; 4], alpha: f32) {
    let wall = Paint::linear(
        shade(PURPLE, 0.26).alpha(alpha),
        shade(PURPLE, 0.08).alpha(alpha),
        90.,
    );
    pen.rect([x, y, w, h], wall);
    for [left, top, width, height] in [
        [0.05, 0.12, 0.20, 0.56],
        [0.28, 0.17, 0.44, 0.58],
        [0.75, 0.12, 0.20, 0.62],
    ] {
        let window = [x + w * left, y + h * top, w * width, h * height];
        pen.rect(window, shade(PURPLE, 0.17).alpha(alpha));
        pen.rect(
            [window[0], window[1], window[2], 5.],
            LILAC.alpha(0.32 * alpha),
        );
        for (row, length) in [0.72, 0.5, 0.62].into_iter().enumerate() {
            let line = [
                window[0] + 8.,
                window[1] + 14. + row as f32 * 9.,
                (window[2] - 16.) * length,
                3.,
            ];
            pen.rect(line, LILAC.alpha(0.13 * alpha));
        }
    }
    pen.rect([x, y + h - 11., w, 11.], INK.alpha(0.75 * alpha));
    for i in 0..5 {
        let left = x + w / 2. - 27. + i as f32 * 12.;
        pen.rect([left, y + h - 8., 6., 5.], LILAC.alpha(0.5 * alpha));
    }
}

/// Corner brackets around the area of the game.
fn target(pen: &mut Pen, [x, y, w, h]: [f32; 4], time: f32) {
    let arm = 14_f32.min(h / 4.);
    let power = 0.6 + 0.3 * (time * 2.4).sin();
    for (cx, sx) in [(x, 1.), (x + w, -1.)] {
        for (cy, sy) in [(y, 1.), (y + h, -1.)] {
            let corner: [Point; 3] = [[cx, cy + sy * arm], [cx, cy], [cx + sx * arm, cy]];
            pen.neon(corner, false, 2., GREEN, power);
        }
    }
}

/// Steps in which the lines of the floor fade towards a side.
const FADE: usize = 8;

/// A grid that runs towards the viewer under the monitor.
fn floor(pen: &mut Pen, [width, height]: [f32; 2], screen: [f32; 4], time: f32, color: ColorRef) {
    let horizon = screen[1] + screen[3] - 6.;
    let depth = height - horizon;
    let middle = width / 2.;
    let clear = color.alpha(0.);
    // Everything fades out before it reaches the edges of the drawing.
    for i in 0..7 {
        let near = (i as f32 + (time * 0.35).fract()) / 7.;
        let y = horizon + depth * near * near;
        let light = 1.7 * near * (1. - near);
        for step in 0..FADE {
            let from = step as f32 / FADE as f32;
            let to = (step + 1) as f32 / FADE as f32;
            let paint = color.alpha(light * (1. - from));
            for side in [-middle, middle] {
                let line = [[middle + side * from, y], [middle + side * to, y]];
                pen.line(line, false, 1., paint);
            }
        }
    }
    for i in -8..=8 {
        let at = i as f32;
        let (top, bottom) = (at * width / 16., at * width / 7.);
        // Stop at the side of the drawing.
        let length = ((middle - top.abs()) / (bottom - top).abs().max(0.01)).min(1.);
        let end = [
            middle + top + (bottom - top) * length,
            horizon + depth * length,
        ];
        let light = color.alpha(0.42 * (1. - at.abs() / 8.5));
        let fade = Paint::linear(light, clear, 90.);
        pen.line([[middle + top, horizon], end], false, 1., fade);
    }
}
