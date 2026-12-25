//! The big button that switches modes, and the tiles of the loadout.

use ueye::{
    core::theme::{ColorRole, Paint},
    prelude::*,
    primitives::{
        Canvas, CanvasPicture, DrawingFrame, Length as Extent, PressRole, Pressable, SizedDrawing,
        Stack,
    },
};

use super::{
    hero::{Clock, pace},
    pen::{Pen, bevel, shade},
};
use crate::{
    beat,
    chrome::{FAINT, GREEN, INK, LILAC, MD, PURPLE, SM, XS},
    session::Phase,
};

#[derive(Clone, Copy, Debug)]
struct Trigger {
    phase: Phase,
    countdown: Clock,
}

pub fn label(phase: Phase) -> &'static str {
    match phase {
        Phase::Desktop | Phase::EnterPressed => "Enter Gaming Mode",
        Phase::Countdown(_) => "Get ready",
        Phase::Activating => "Locking in",
        Phase::Gaming | Phase::RestorePressed => "Return to Desktop",
        Phase::Restoring => "Going wide",
    }
}

pub fn trigger<M: Clone + 'static>(phase: Phase, countdown: Clock, message: M) -> Element<M> {
    let drawing = Trigger { phase, countdown };
    let revision = match phase {
        Phase::Desktop => 0,
        Phase::EnterPressed => 1,
        Phase::Countdown(_) => 2,
        Phase::Activating => 3,
        Phase::Gaming => 4,
        Phase::RestorePressed => 5,
        Phase::Restoring => 6,
    };
    let canvas = Canvas::sized(drawing, revision)
        .decorative()
        .width(Extent::FILL)
        .height(Extent::Px(66.));
    let canvas = match pace(phase) {
        Some(frame) => canvas.animate(frame),
        None => canvas,
    };
    Pressable::new(canvas)
        .key("switch")
        .label(label(phase))
        .disabled(phase.is_busy())
        .on_press(message)
        .into()
}

impl SizedDrawing for Trigger {
    fn draw(&self, frame: &DrawingFrame) -> CanvasPicture {
        let mut pen = Pen::default();
        let [width, height] = frame.size;
        let held = frame.state.pressed
            || matches!(self.phase, Phase::EnterPressed | Phase::RestorePressed);
        let hover = if frame.state.hovered { 1. } else { 0. };
        let inset = if held { 5. } else { 3. };
        let shape = [inset, inset, width - 2. * inset, height - 2. * inset];
        let [x, y, w, h] = shape;
        let outline = bevel(shape, 14.);
        let time = (frame.time % 3_600.) as f32;

        let text = match self.phase {
            Phase::Countdown(_) | Phase::Activating => {
                // Every pulse of the sound lights one segment, on the left
                // and the right in turn, until they meet in the middle.
                let seconds = self.countdown.seconds();
                let pulses = beat::pulses(seconds);
                let hit = beat::hit(seconds);
                let lit = (pulses as usize + 1).min(beat::PULSES);
                let charge = pulses / beat::PULSES as f32;
                pen.shape(outline.clone(), shade(PURPLE, 0.22));
                let step = (w - 28.) / beat::PULSES as f32;
                for i in 0..beat::PULSES {
                    let turn = (2 * i).min(2 * (beat::PULSES - 1 - i) + 1);
                    let (color, alpha) = if turn >= lit {
                        (PURPLE, 0.2)
                    } else if turn + 1 == lit && charge < 1. {
                        // The newest one starts bright and settles.
                        (GREEN, 1. - 0.5 * pulses.fract())
                    } else {
                        (GREEN, 0.35 + 0.3 * charge + 0.35 * hit)
                    };
                    let left = x + 14. + i as f32 * step + 1.5;
                    pen.rect([left, y + 9., step - 3., h - 18.], color.alpha(alpha));
                }
                pen.neon(outline, true, 2., GREEN, 0.5 + 0.3 * charge + 0.2 * hit);
                return pen.finish();
            }
            Phase::Gaming | Phase::RestorePressed => {
                pen.shape(outline.clone(), shade(GREEN, 0.08 + 0.08 * hover));
                pen.neon(outline, true, 2., GREEN, 0.55 + 0.45 * hover);
                GREEN
            }
            Phase::Restoring => {
                pen.shape(outline.clone(), shade(PURPLE, 0.3));
                pen.neon(outline, true, 2., LILAC, 0.6);
                LILAC
            }
            Phase::Desktop | Phase::EnterPressed => {
                let fill = Paint::linear(
                    PURPLE.mix(LILAC, 0.18 + 0.2 * hover),
                    PURPLE.mix(INK, 0.32 - 0.12 * hover),
                    90.,
                );
                pen.shape(outline.clone(), fill);
                // A gleam crosses the button every few seconds.
                let gleam = x - 60. + (time / 3.2).fract() * (w + 260.);
                let slant = h * 0.6;
                let clip = |at: f32| at.clamp(x + 14., x + w - 14.);
                pen.shape(
                    [
                        [clip(gleam + slant), y],
                        [clip(gleam + slant + 34.), y],
                        [clip(gleam + 34.), y + h],
                        [clip(gleam), y + h],
                    ],
                    LILAC.alpha(0.22),
                );
                pen.neon(outline, true, 1.5, LILAC, 0.45 + 0.4 * hover);
                ColorRef::Role(ColorRole::Text)
            }
        };
        let title = label(self.phase).to_uppercase();
        pen.title([width / 2., height / 2.], 17., title, text);
        pen.finish()
    }
}

/// One action of the loadout.
pub struct Tile {
    pub key: &'static str,
    pub icon: Icon,
    pub title: &'static str,
    pub on: bool,
    pub enabled: bool,
}

pub const TILE_HEIGHT: f32 = 50.;

impl Tile {
    pub fn view<M: Clone + 'static>(self, message: M) -> Element<M> {
        let (ink, icon) = match (self.on, self.enabled) {
            (true, _) => (ColorRef::Role(ColorRole::Text), GREEN),
            (false, _) => (FAINT, FAINT),
        };
        let face = Row::new()
            .width(Length::Fill)
            .height(Length::Pixels(TILE_HEIGHT))
            .align(Align::Center)
            .padding_symmetric(MD, XS)
            .gap(SM)
            .child(
                ueye::primitives::Icon::new(self.icon)
                    .size(Size::Md)
                    .color(icon),
            )
            .child(
                Label::new(self.title)
                    .size(Size::Xs)
                    .weight(Weight::Semibold)
                    .color(ink),
            );
        let plate = Canvas::sized(
            Plate {
                on: self.on,
                enabled: self.enabled,
            },
            u64::from(self.on) + 2 * u64::from(self.enabled),
        )
        .decorative()
        .width(Extent::FILL)
        .height(Extent::Px(TILE_HEIGHT));
        Pressable::new(Stack::z().width(Extent::FILL).child(plate).child(face))
            .key(self.key)
            .role(PressRole::Switch { on: self.on })
            .label(self.title)
            .disabled(!self.enabled)
            .on_press(message)
            .into()
    }
}

struct Plate {
    on: bool,
    enabled: bool,
}

impl SizedDrawing for Plate {
    fn draw(&self, frame: &DrawingFrame) -> CanvasPicture {
        let mut pen = Pen::default();
        let [width, height] = frame.size;
        let hover = if frame.state.hovered && self.enabled {
            1.
        } else {
            0.
        };
        let strength = if self.enabled { 1. } else { 0.55 };
        let outline = bevel([1., 1., width - 2., height - 2.], 9.);
        let color = if self.on { GREEN } else { PURPLE };
        let fill = if self.on { 0.10 } else { 0.07 } + 0.06 * hover;
        pen.shape(outline.clone(), shade(color, fill));
        let edge = if self.on { 0.75 } else { 0.38 } + 0.25 * hover;
        pen.line(outline, true, 1.25, color.alpha(edge * strength));
        // The switch: a lit or an empty cell at the end of the tile.
        let cell = [width - 28., height / 2. - 5., 14., 10.];
        if self.on {
            pen.neon(bevel(cell, 3.), true, 1., GREEN, 0.8 * strength);
            pen.shape(bevel(cell, 3.), GREEN.alpha(strength));
        } else {
            pen.line(bevel(cell, 3.), true, 1.25, LILAC.alpha(0.4 * strength));
        }
        pen.finish()
    }
}
