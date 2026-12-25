//! A light that runs around the beveled frame of a card or window. Ueye's own animated
//! border follows round corners and would leave the bevel.
use std::{f32::consts::PI, time::Duration};
use ueye::{
    core::theme::{ColorRole, Paint},
    prelude::*,
    primitives::{
        Canvas, CanvasPicture, DrawCmd, DrawingFrame, Length as Extent, SizedDrawing, Stack,
    },
};

/// Matches the corner marks of a surface in theme.json.
const CUT: f32 = 12.;
/// Lines that draw a circle.
const CIRCLE: usize = 48;
/// Seconds that the light takes around a picture.
const TURN: f64 = 4.;
const FRAME: Duration = Duration::from_millis(33);
/// Speed of the light in points per second.
const SPEED: f32 = 150.;
/// Share of the frame that the light covers, with its tail.
const TAIL: f32 = 0.42;
/// Longest stretch of one shade in points.
const STEP: f32 = 7.;
const EDGE: f32 = 1.25;
const GLOW: f32 = 4.;

pub fn shimmer<M: Clone + 'static>(card: Surface<M>) -> Element<M> {
    Stack::z()
        .width(Extent::FILL)
        .child(card)
        .child(light(Light::Shimmer))
        .into()
}

pub(super) fn window<M: Clone + 'static>(shell: impl Into<Element<M>>, gaming: bool) -> Element<M> {
    Stack::z()
        .width(Extent::FILL)
        .height(Extent::FILL)
        .child(shell)
        .child(light(if gaming { Light::Pulse } else { Light::Shimmer }))
        .into()
}

/// The same light around the round picture at `place` in a row of them.
pub fn ring<M: Clone + 'static>(place: usize) -> Element<M> {
    light(Light::Ring(place))
}

// The frame keeps moving even when the Gaming Mode illustration is still.
fn light<M: Clone + 'static>(effect: Light) -> Element<M> {
    let revision = match effect {
        Light::Shimmer => 0,
        Light::Pulse => 1,
        Light::Ring(place) => 2 + place as u64,
    };
    Canvas::sized(effect, revision)
        .animate(FRAME)
        .decorative()
        .width(Extent::FILL)
        .height(Extent::FILL)
        .into()
}

#[derive(Clone, Copy)]
enum Light {
    Shimmer,
    Pulse,
    Ring(usize),
}

fn pulse(time: f64) -> f32 {
    // One smooth breath every three seconds, with a visible edge at the trough.
    0.65 - 0.35 * (std::f64::consts::TAU * (time / 3.).fract()).cos() as f32
}

impl SizedDrawing for Light {
    fn draw(&self, frame: &DrawingFrame) -> CanvasPicture {
        let outline = match self {
            Self::Ring(_) => Outline::circle(frame.size),
            _ => Outline::new(frame.size),
        };
        let border = ColorRef::Role(ColorRole::Border).alpha(0.55);
        let mut commands = vec![DrawCmd::Path {
            points: outline.corners.clone(),
            closed: true,
            fill: Paint::None,
            stroke: Some((1., border.into())),
        }];
        let accent = ColorRef::Intent(Intent::Primary, IntentSlot::Text);
        let mut illuminate = |points: &[[f32; 2]], closed, power: f32| {
            for (width, alpha) in [(GLOW, 0.22), (EDGE, 1.)] {
                commands.push(DrawCmd::Path {
                    points: points.to_vec(),
                    closed,
                    fill: Paint::None,
                    stroke: Some((width, accent.alpha(alpha * power).into())),
                });
            }
        };
        if matches!(self, Self::Pulse) {
            illuminate(&outline.corners, true, pulse(frame.time));
            return commands.into();
        }
        let head = if let Self::Ring(place) = self {
            // The light passes from one picture to the next.
            (frame.time / TURN).fract() as f32 - *place as f32 * 0.13
        } else {
            // Cards further down lag behind, so the light cascades through a page.
            let lag = -frame.window[1] / 700.;
            (frame.time * f64::from(SPEED / outline.length)).fract() as f32 - lag
        };
        let steps = (outline.length * TAIL / STEP).ceil() as usize;
        for i in 0..steps {
            let [from, to] = [i, i + 1].map(|i| head - TAIL * i as f32 / steps as f32);
            // Swell quickly behind the head and die down along the tail.
            let age = (i as f32 + 0.5) / steps as f32;
            let power = (PI * age.powf(0.45)).sin().powi(2);
            illuminate(&outline.between(to, from), false, power);
        }
        commands.into()
    }
}

/// The edge of a card, clockwise from the left end of its top.
struct Outline {
    corners: Vec<[f32; 2]>,
    /// Distance along the edge to each corner.
    reached: Vec<f32>,
    length: f32,
}

impl Outline {
    fn new([width, height]: [f32; 2]) -> Self {
        let inset = EDGE / 2.;
        let (right, bottom) = (width - inset, height - inset);
        let cut = CUT.min(width / 2.).min(height / 2.);
        // Move the slanted edges inward by the same distance as the others.
        let near = cut + inset * (std::f32::consts::SQRT_2 - 1.);
        Self::through(vec![
            [near, inset],
            [width - near, inset],
            [right, near],
            [right, height - near],
            [width - near, bottom],
            [near, bottom],
            [inset, height - near],
            [inset, near],
        ])
    }

    fn circle([width, height]: [f32; 2]) -> Self {
        let radius = (width.min(height) - GLOW) / 2.;
        let points = (0..CIRCLE).map(|i| {
            let (sin, cos) = (i as f32 / CIRCLE as f32 * 2. * PI).sin_cos();
            [width / 2. + radius * sin, height / 2. - radius * cos]
        });
        Self::through(points.collect())
    }

    fn through(corners: Vec<[f32; 2]>) -> Self {
        let mut length = 0.;
        let reached = (0..corners.len())
            .map(|i| {
                let start = length;
                let ([x, y], [next_x, next_y]) = (corners[i], corners[(i + 1) % corners.len()]);
                length += (next_x - x).hypot(next_y - y);
                start
            })
            .collect();
        Self {
            corners,
            reached,
            length: length.max(1.),
        }
    }

    /// The point at a `distance` below the length of the edge.
    fn at(&self, distance: f32) -> [f32; 2] {
        let i = self.reached.partition_point(|d| *d <= distance).max(1) - 1;
        let end = self.reached.get(i + 1).copied().unwrap_or(self.length);
        let share = (distance - self.reached[i]) / (end - self.reached[i]).max(f32::EPSILON);
        let (from, to) = (self.corners[i], self.corners[(i + 1) % self.corners.len()]);
        std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * share)
    }

    /// The edge from one share of its length to a later one, around corners.
    fn between(&self, from: f32, to: f32) -> Vec<[f32; 2]> {
        let start = from.rem_euclid(1.) * self.length;
        let end = start + (to - from) * self.length;
        let mut points = vec![self.at(start)];
        for lap in [0., self.length] {
            for (corner, reached) in self.corners.iter().zip(&self.reached) {
                if (start..end).contains(&(*reached + lap)) {
                    points.push(*corner);
                }
            }
        }
        points.push(self.at(end % self.length));
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaming_frame_pulses_without_going_dark() {
        assert!(pulse(0.) > 0.);
        assert!(pulse(0.) < pulse(0.75) && pulse(0.75) < pulse(1.5));
        assert_eq!(pulse(1.5), 1.);
        assert_eq!(pulse(0.), pulse(3.));
    }

    #[test]
    fn the_light_follows_the_bevel_all_the_way_around() {
        let outline = Outline::new([400., 80.]);
        for i in 0..200 {
            let share = i as f32 / 200. - 0.5;
            for [x, y] in outline.between(share, share + 0.01) {
                assert!((0. ..=400.).contains(&x) && (0. ..=80.).contains(&y));
                // Distance from the nearest corner of the box, along both axes.
                let corner = x.min(400. - x) + y.min(80. - y);
                assert!(corner >= CUT, "{x} {y}");
            }
        }
        let whole = outline.between(0., 0.999);
        assert_eq!(whole.len(), 10);
    }
}
