//! Shapes shared by the drawings.
use ueye::{
    core::{
        heading::TextRole,
        theme::{Paint, TintedColor},
        token::FontSize,
    },
    prelude::*,
    primitives::{CanvasPicture, DrawCmd, TextAnchor},
};

use crate::chrome::INK;

pub type Point = [f32; 2];

#[derive(Default)]
pub struct Pen {
    commands: Vec<DrawCmd>,
}

impl Pen {
    pub fn shape(&mut self, points: impl Into<Vec<Point>>, fill: impl Into<Paint>) {
        self.commands.push(DrawCmd::Path {
            points: points.into(),
            closed: true,
            fill: fill.into(),
            stroke: None,
        });
    }

    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], fill: impl Into<Paint>) {
        self.commands.push(DrawCmd::Rect {
            rect: [x, y, w.max(0.), h.max(0.)],
            radius: 0.,
            fill: fill.into(),
            stroke: None,
        });
    }

    pub fn line(
        &mut self,
        points: impl Into<Vec<Point>>,
        closed: bool,
        width: f32,
        color: impl Into<Paint>,
    ) {
        self.commands.push(DrawCmd::Path {
            points: points.into(),
            closed,
            fill: Paint::None,
            stroke: Some((width, color.into())),
        });
    }

    /// A line of light: a bright core in wider, fainter strokes.
    pub fn neon(
        &mut self,
        points: impl Into<Vec<Point>>,
        closed: bool,
        width: f32,
        color: ColorRef,
        power: f32,
    ) {
        let points = points.into();
        for (spread, alpha) in [(14., 0.05), (9., 0.08), (5., 0.14)] {
            self.line(
                points.clone(),
                closed,
                width + spread,
                color.alpha(alpha * power),
            );
        }
        self.line(
            points,
            closed,
            width,
            color.alpha((0.35 + 0.65 * power).min(1.)),
        );
    }

    /// Centered text in the logo typeface.
    pub fn title(&mut self, center: Point, size: f32, text: impl Into<String>, color: ColorRef) {
        self.commands.push(DrawCmd::SizedText {
            position: center,
            text: text.into(),
            role: TextRole::Display,
            size: FontSize::Custom(size),
            color,
            anchor: TextAnchor::CENTER,
        });
    }

    pub fn finish(self) -> CanvasPicture {
        self.commands.into()
    }
}

/// A rectangle with its corners cut off, clockwise from the top left.
pub fn bevel([x, y, w, h]: [f32; 4], cut: f32) -> Vec<Point> {
    let (right, bottom) = (x + w, y + h);
    vec![
        [x + cut, y],
        [right - cut, y],
        [right, y + cut],
        [right, bottom - cut],
        [right - cut, bottom],
        [x + cut, bottom],
        [x, bottom - cut],
        [x, y + cut],
    ]
}

/// `color` over the dark ink of the window.
pub fn shade(color: ColorRef, amount: f32) -> TintedColor {
    INK.mix(color, amount)
}

pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
