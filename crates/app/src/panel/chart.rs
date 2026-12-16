//! The stats window's marks, and the tooltip that names the one under the pointer.

use super::{draw, Canvas, Visual};
use crate::theme;
use crate::ui::{Font, Shape};
use std::f32::consts::TAU;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

pub(super) fn mark(dc: HDC, r: &RECT, shape: Shape, canvas: &Canvas) {
    let t = &canvas.theme;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    match shape {
        Shape::Rule => draw::fill(dc, &RECT { bottom: r.top + h.max(1), ..*r }, t.line),
        Shape::Cell { level, today } => {
            // Rounding the two edges apart would make neighbors differ by a pixel.
            let side = (11.0 * canvas.scale).round() as i32;
            let cell = RECT { right: r.left + side, bottom: r.top + side, ..*r };
            let (face, edge) = match level {
                None => (t.bg, t.dim),
                Some(0) => (t.empty, t.empty),
                Some(level) => {
                    let color = t.ramp[usize::from(level - 1).min(t.ramp.len() - 1)];
                    (color, color)
                }
            };
            let (edge, width) = if today { (t.text, canvas.px(2.0).max(2)) } else { (edge, 1) };
            canvas.corners.round_box(dc, &cell, canvas.px(5.0), face, edge, width);
        }
        Shape::Meter(share) => {
            canvas.corners.round_box(dc, r, h, t.track, t.track, 1);
            if share > 0.0 {
                let filled = RECT { right: r.left + ((w as f32 * share) as i32).clamp(h.min(w), w), ..*r };
                canvas.corners.round_box(dc, &filled, h, t.accent, t.accent, 1);
            }
        }
        Shape::Bar(share) if share > 0.0 => {
            let top = r.bottom - ((h as f32 * share) as i32).clamp(2, h);
            let radius = canvas.px(8.0);
            canvas.corners.round_box(dc, &RECT { top, ..*r }, radius, t.accent, t.accent, 1);
            // Square where it stands on the baseline.
            let foot = RECT { top: (r.bottom - radius / 2).max(top + radius / 2).min(r.bottom), ..*r };
            draw::fill(dc, &foot, t.accent);
        }
        Shape::Bar(_) => {}
        Shape::Ring(share) => {
            let size = w.min(h).max(1);
            draw::blend_image(dc, r, size, &ring(size, 12.0 * canvas.scale, share, t.accent, t.track));
        }
    }
}

/// Premultiplied BGRA. Drawn by hand because GDI's arcs are jagged.
fn ring(size: i32, thickness: f32, share: f32, arc: u32, track: u32) -> Vec<u8> {
    let (arc, track) = (theme::hex(arc), theme::hex(track));
    let center = size as f32 / 2.0;
    let middle = center - thickness / 2.0 - 1.0;
    let end = share.clamp(0.0, 1.0) * TAU;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = (px as f32 + 0.5 - center, py as f32 + 0.5 - center);
            let distance = x.hypot(y);
            let cover = (thickness / 2.0 - (distance - middle).abs() + 0.5).clamp(0.0, 1.0);
            if cover == 0.0 {
                out.extend_from_slice(&[0; 4]);
                continue;
            }
            // Clockwise from twelve.
            let angle = x.atan2(-y).rem_euclid(TAU);
            let in_arc = if end >= TAU {
                1.0
            } else if end <= 0.0 {
                0.0
            } else {
                (((end - angle) * distance).min(angle * distance) + 0.5).clamp(0.0, 1.0)
            };
            let color = theme::mix(track, arc, in_arc);
            for shift in [0, 8, 16] {
                out.push((((color >> shift) & 0xFF) as f32 * cover).round() as u8);
            }
            out.push((cover * 255.0).round() as u8);
        }
    }
    out
}

/// The visual at a point, if it has a tip.
pub(super) fn under(canvas: &Canvas, x: i32, y: i32) -> Option<usize> {
    // The gaps count too, so there's no flicker between cells.
    let slack = canvas.px(1.0);
    canvas.visuals.iter().position(|visual| match visual {
        Visual::Mark { r, tip, .. } if tip.len() > 1 => {
            (r.left - slack..r.right + slack).contains(&x) && (r.top - slack..r.bottom + slack).contains(&y)
        }
        _ => false,
    })
}

/// Beside its mark, flipping at the window's edge.
pub(super) fn tooltip(dc: HDC, client: &RECT, canvas: &Canvas) {
    let Some(Visual::Mark { r, tip, .. }) = canvas.hover.get().and_then(|i| canvas.visuals.get(i)) else { return };
    let font = canvas.fonts.get(Font::Small);
    let mut size = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: dc and font are valid during painting; the text is NUL-terminated.
    unsafe {
        let old = SelectObject(dc, font);
        DrawTextW(dc, tip.as_ptr(), -1, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
    }
    let (pad, gap) = (canvas.px(8.0), canvas.px(6.0));
    let (w, h) = (size.right + 2 * pad, size.bottom + pad);
    let mut left = if r.right + gap + w < client.right { r.right + gap } else { r.left - gap - w };
    let mut top = (r.top + r.bottom - h) / 2;
    if left < gap {
        // Wider than either side, as for the ring and the meters.
        (left, top) = (((r.left + r.right - w) / 2).max(gap), r.bottom + gap);
    }
    let top = top.min(client.bottom - h - gap).max(gap);
    let tip_box = RECT { left, top, right: left + w, bottom: top + h };
    let t = &canvas.theme;
    canvas.corners.round_box(dc, &tip_box, canvas.px(8.0), t.field, t.line, 1);
    draw::draw_text(dc, tip, tip_box, font, t.text, DT_SINGLELINE | DT_CENTER | DT_VCENTER);
}
