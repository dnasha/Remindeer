//! The mascot: a few vector shapes, rasterized on demand so there are no image assets to keep in memory.
//! Pure, because build.rs also uses it to make the exe icon.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Calm,
    Happy,
    Curious,
    /// Calm, with antlers grown to a rank, 0..=6.
    Grown(u8),
    /// The plain mark used when the mascot is turned off.
    Plain,
}

type Rgb = [u8; 3];

const FUR: Rgb = [181, 119, 68];
const FUR_DARK: Rgb = [146, 91, 50];
const CREAM: Rgb = [242, 218, 187];
const ANTLER: Rgb = [205, 163, 115];
const INK: Rgb = [45, 30, 24];
const DOT: Rgb = [235, 72, 62];
const MARK: Rgb = [196, 124, 64];
const WHITE: Rgb = [255, 255, 255];

const SAMPLES: usize = 4;

enum Shape {
    Ellipse(f32, f32, f32, f32, Rgb),
    Line(f32, f32, f32, f32, f32, Rgb),
}
use Shape::{Ellipse, Line};

impl Shape {
    fn color_at(&self, x: f32, y: f32) -> Option<Rgb> {
        match *self {
            Ellipse(cx, cy, rx, ry, color) => {
                (((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0).then_some(color)
            }
            Line(ax, ay, bx, by, width, color) => {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                let (ex, ey) = (x - ax - t * dx, y - ay - t * dy);
                (ex * ex + ey * ey <= width * width / 4.0).then_some(color)
            }
        }
    }
}

/// On a 64 x 64 canvas, back to front.
fn shapes(mood: Mood, attention: bool) -> Vec<Shape> {
    let mut s = if mood == Mood::Plain {
        vec![
            Ellipse(32.0, 32.0, 26.0, 26.0, MARK),
            Line(20.0, 33.0, 29.0, 42.0, 7.0, WHITE),
            Line(29.0, 42.0, 45.0, 23.0, 7.0, WHITE),
        ]
    } else {
        face(mood)
    };
    if attention {
        s.push(Ellipse(51.0, 13.0, 12.5, 12.5, DOT));
    }
    s
}

fn face(mood: Mood) -> Vec<Shape> {
    let mut s = Vec::with_capacity(28);
    for side in [-1.0_f32, 1.0] {
        let x = |offset: f32| 32.0 + side * offset;
        let grown = if let Mood::Grown(level) = mood { level } else { 4 };
        match grown {
            0 => {}
            1 => s.push(Line(x(7.0), 22.0, x(9.5), 16.5, 5.0, ANTLER)),
            2 => s.push(Line(x(7.0), 24.0, x(12.5), 8.5, 4.5, ANTLER)),
            _ => {
                s.extend([
                    Line(x(7.0), 24.0, x(14.0), 13.0, 4.5, ANTLER),
                    Line(x(14.0), 13.0, x(13.0), 3.5, 4.0, ANTLER),
                    Line(x(13.0), 14.0, x(23.5), 6.0, 4.0, ANTLER),
                ]);
                if grown >= 4 {
                    s.push(Line(x(18.0), 10.5, x(25.0), 14.0, 3.5, ANTLER));
                }
                if grown >= 5 {
                    s.push(Line(x(19.0), 9.0, x(18.5), 1.8, 3.2, ANTLER));
                }
                if grown >= 6 {
                    s.push(Line(x(23.5), 6.0, x(29.5), 2.5, 3.2, ANTLER));
                    s.push(Line(x(9.5), 20.0, x(5.0), 10.0, 3.2, ANTLER));
                }
            }
        }
        let droop = if mood == Mood::Curious && side < 0.0 { 5.0 } else { 0.0 };
        s.push(Ellipse(x(19.0), 27.0 + droop, 10.0, 5.5, FUR_DARK));
        s.push(Ellipse(x(19.5), 27.0 + droop, 6.0, 2.6, CREAM));
    }
    s.push(Ellipse(32.0, 36.0, 15.0, 19.0, FUR));
    s.push(Ellipse(32.0, 50.0, 11.5, 10.0, CREAM));
    for side in [-1.0_f32, 1.0] {
        let x = 32.0 + side * 7.5;
        if mood == Mood::Happy {
            s.push(Line(x - 3.0, 35.5, x, 32.5, 2.4, INK));
            s.push(Line(x, 32.5, x + 3.0, 35.5, 2.4, INK));
        } else {
            let size = if mood == Mood::Curious && side > 0.0 { 1.3 } else { 1.0 };
            s.push(Ellipse(x, 34.5, 3.0 * size, 3.7 * size, INK));
            s.push(Ellipse(x + 0.9, 33.2, 1.1, 1.2, WHITE));
        }
    }
    s.push(Ellipse(32.0, 47.0, 5.2, 3.8, INK));
    if mood == Mood::Happy {
        s.push(Line(27.5, 53.0, 32.0, 56.0, 1.8, INK));
        s.push(Line(32.0, 56.0, 36.5, 53.0, 1.8, INK));
    }
    s
}

/// Top-down BGRA with straight alpha.
pub fn render(size: usize, mood: Mood, attention: bool) -> Vec<u8> {
    let shapes = shapes(mood, attention);
    let step = 64.0 / (size * SAMPLES) as f32;
    let mut out = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let (mut sum, mut hits) = ([0_u32; 3], 0_u32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = ((px * SAMPLES + sx) as f32 + 0.5) * step;
                    let y = ((py * SAMPLES + sy) as f32 + 0.5) * step;
                    if let Some(color) = shapes.iter().rev().find_map(|shape| shape.color_at(x, y)) {
                        hits += 1;
                        for (total, channel) in sum.iter_mut().zip(color) {
                            *total += u32::from(channel);
                        }
                    }
                }
            }
            let alpha = (hits * 255 / (SAMPLES * SAMPLES) as u32) as u8;
            let channel = |i: usize| sum[i].checked_div(hits).unwrap_or(0) as u8;
            out.extend_from_slice(&[channel(2), channel(1), channel(0), alpha]);
        }
    }
    out
}
