//! Anti-aliased rounded boxes and circles. GDI's RoundRect and Ellipse leave stair steps.
//!
//! Straight edges land on whole pixels, so plain fills do for those. Only the corners are
//! computed, and alike corners share one small image however big their boxes are.

use super::draw::{fill, Image};
use crate::theme::hex;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::{COLORREF, RECT};
use windows_sys::Win32::Graphics::Gdi::HDC;

/// Boxes up to this many pixels each way are one image. That's quicker than four corners and the bands.
const WHOLE: i32 = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Outline {
    w: i32,
    h: i32,
    radius: f32,
    border: i32,
}

impl Outline {
    fn new(w: i32, h: i32, diameter: i32, border: i32) -> Self {
        Self { w, h, radius: diameter.min(w).min(h).max(0) as f32 / 2.0, border: border.max(0) }
    }

    /// How much of the pixel is inside the box, and inside its border.
    fn coverage(self, x: i32, y: i32) -> (f32, f32) {
        let (half_w, half_h) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        let (dx, dy) = ((x as f32 + 0.5 - half_w).abs(), (y as f32 + 0.5 - half_h).abs());
        let within = |inset: f32| {
            let (w, h) = (half_w - inset, half_h - inset);
            if w <= 0.0 || h <= 0.0 {
                return 0.0;
            }
            let radius = (self.radius - inset).max(0.0);
            let (qx, qy) = (dx - (w - radius), dy - (h - radius));
            let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            (0.5 - distance).clamp(0.0, 1.0)
        };
        let outer = within(0.0);
        (outer, within(self.border as f32).min(outer))
    }

    /// Pixels taken by the corners: left, right, top, bottom.
    fn corners(self) -> (i32, i32, i32, i32) {
        if self.w <= WHOLE && self.h <= WHOLE {
            return (self.w, 0, self.h, 0);
        }
        let n = (self.radius.ceil() as i32).max(self.border);
        let (left, top) = (n.min(self.w), n.min(self.h));
        (left, n.min(self.w - left), top, n.min(self.h - top))
    }

    /// The smallest box with the same corners, so that boxes of any size can share them.
    fn smallest(self) -> Self {
        let span = (2 * (self.radius.ceil() as i32).max(self.border) + 1).max(WHOLE + 1);
        Self { w: self.w.min(span), h: self.h.min(span), ..self }
    }

    /// The four corners pushed together, in premultiplied BGRA.
    fn corner_pixels(self, face: COLORREF, edge: COLORREF) -> Vec<u8> {
        let (left, right, top, bottom) = self.corners();
        let (face, edge) = (hex(face), hex(edge));
        let mut out = Vec::with_capacity(((left + right) * (top + bottom) * 4) as usize);
        for row in 0..top + bottom {
            let y = if row < top { row } else { self.h - bottom + row - top };
            for column in 0..left + right {
                let x = if column < left { column } else { self.w - right + column - left };
                let (outer, inner) = self.coverage(x, y);
                for shift in [0, 8, 16] {
                    let channel = |color: u32| ((color >> shift) & 0xFF) as f32;
                    out.push((channel(face) * inner + channel(edge) * (outer - inner)).round() as u8);
                }
                out.push((outer * 255.0).round() as u8);
            }
        }
        out
    }
}

/// Enough for the busiest window. It starts over past this, as when the accent is changed repeatedly.
const KEPT: usize = 48;

type Kind = (Outline, COLORREF, COLORREF);

/// A window's corner images. The stats window has hundreds of boxes and only a few kinds of corner.
#[derive(Default)]
pub(super) struct Corners(RefCell<Vec<(Kind, Image)>>);

impl Corners {
    /// A `diameter` of at least the shorter side makes a capsule or a circle.
    pub(super) fn round_box(&self, dc: HDC, r: &RECT, diameter: i32, face: COLORREF, edge: COLORREF, width: i32) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let border = if face == edge { 0 } else { width };
        let shape = Outline::new(w, h, diameter, border);
        let (left, right, top, bottom) = shape.corners();

        let band = |x0: i32, y0: i32, x1: i32, y1: i32, color: COLORREF| {
            if x0 < x1 && y0 < y1 {
                fill(dc, &RECT { left: r.left + x0, top: r.top + y0, right: r.left + x1, bottom: r.top + y1 }, color);
            }
        };
        band(left, 0, w - right, h, edge);
        band(0, top, left, h - bottom, edge);
        band(w - right, top, w, h - bottom, edge);
        if border > 0 {
            band(left, border, w - right, h - border, face);
            band(border, top, left, h - bottom, face);
            band(w - right, top, w - border, h - bottom, face);
        }

        let (image_w, image_h) = (left + right, top + bottom);
        if image_w == 0 || image_h == 0 {
            return;
        }
        let key = (shape.smallest(), face, edge);
        let mut kept = self.0.borrow_mut();
        let found = match kept.iter().position(|(known, _)| *known == key) {
            Some(found) => found,
            None => {
                let pixels = key.0.corner_pixels(face, edge);
                let Some(image) = Image::new(dc, (image_w, image_h), &pixels) else { return };
                if kept.len() >= KEPT {
                    kept.clear();
                }
                kept.push((key, image));
                kept.len() - 1
            }
        };
        let image = &kept[found].1;
        let (far_x, far_y) = (r.left + w - right, r.top + h - bottom);
        image.blend(dc, (r.left, r.top), (0, 0), (left, top));
        image.blend(dc, (far_x, r.top), (left, 0), (right, top));
        image.blend(dc, (r.left, far_y), (0, top), (left, bottom));
        image.blend(dc, (far_x, far_y), (left, top), (right, bottom));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shapes() -> impl Iterator<Item = Outline> {
        (1..40).flat_map(|w| {
            (1..40).flat_map(move |h| {
                [0, 3, 4, 5, 10, 15, 99]
                    .into_iter()
                    .flat_map(move |d| (0..4).map(move |border| Outline::new(w, h, d, border)))
            })
        })
    }

    #[test]
    fn everything_outside_the_corners_is_a_whole_pixel() {
        for shape in shapes() {
            let (left, right, top, bottom) = shape.corners();
            for y in 0..shape.h {
                for x in 0..shape.w {
                    let middle_x = (left..shape.w - right).contains(&x);
                    let middle_y = (top..shape.h - bottom).contains(&y);
                    if middle_x || middle_y {
                        let b = shape.border;
                        let in_face = (b..shape.w - b).contains(&x) && (b..shape.h - b).contains(&y);
                        assert_eq!(shape.coverage(x, y), (1.0, f32::from(u8::from(in_face))), "{shape:?} at {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn boxes_that_share_corners_would_have_drawn_the_same_ones() {
        for shape in shapes() {
            let small = shape.smallest();
            assert_eq!(shape.corners(), small.corners(), "{shape:?}");
            let (face, edge) = (0x00FF_FFFF, 0x0040_80F0);
            assert_eq!(shape.corner_pixels(face, edge), small.corner_pixels(face, edge), "{shape:?}");
        }
    }

    #[test]
    fn shapes_are_symmetrical() {
        for shape in shapes() {
            for y in 0..shape.h {
                for x in 0..shape.w {
                    let here = shape.coverage(x, y);
                    assert_eq!(here, shape.coverage(shape.w - 1 - x, y), "{shape:?} at {x},{y}");
                    assert_eq!(here, shape.coverage(x, shape.h - 1 - y), "{shape:?} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn a_circle_has_soft_edges_and_the_right_area() {
        for size in [11, 16, 17, 26, 33, 64] {
            let circle = Outline::new(size, size, size, 0);
            let cover: Vec<f32> = (0..size * size).map(|i| circle.coverage(i % size, i / size).0).collect();
            assert!(cover.iter().filter(|c| **c > 0.05 && **c < 0.95).count() >= 8, "{size} has hard edges");
            let exact = std::f32::consts::PI * (size as f32 / 2.0).powi(2);
            assert!((cover.iter().sum::<f32>() - exact).abs() < exact * 0.02, "{size} is the wrong area");
        }
    }

    #[test]
    fn premultiplied_colors_never_exceed_their_alpha() {
        for shape in shapes() {
            for pixel in shape.corner_pixels(0x00FF_FFFF, 0x0040_80F0).as_chunks::<4>().0 {
                assert!(pixel[..3].iter().all(|c| *c <= pixel[3]), "{shape:?} {pixel:?}");
            }
        }
    }
}
