//! Painting for panels and their owner-drawn buttons.

use super::{chart, Canvas, Visual};
use crate::ui::{Flow, Font, Ink, Look};
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

pub(super) fn draw_text(dc: HDC, text: &[u16], mut r: RECT, font: HFONT, color: COLORREF, flags: u32) {
    // SAFETY: dc and font are valid during painting; the text is NUL-terminated.
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(dc, text.as_ptr(), -1, &mut r, flags | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
    }
}

pub(super) fn fill(dc: HDC, r: &RECT, color: COLORREF) {
    // SAFETY: dc is valid during painting. Its stock brush saves creating one for every band.
    unsafe {
        SetDCBrushColor(dc, color);
        FillRect(dc, r, GetStockObject(DC_BRUSH));
    }
}

pub(super) fn paint(hwnd: HWND, canvas: &Canvas) {
    let theme = &canvas.theme;
    // SAFETY: standard buffered paint; everything created here is released here.
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let screen = BeginPaint(hwnd, &mut ps);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        let buffer = Buffer::new(screen, &client);
        let dc = buffer.dc;

        fill(dc, &client, theme.bg);
        let edge = CreateSolidBrush(theme.line);
        FrameRect(dc, &client, edge);
        DeleteObject(edge);

        for visual in &canvas.visuals {
            match visual {
                Visual::Text { r, text, font, ink, flow } => {
                    let color = match ink {
                        Ink::Normal => theme.text,
                        Ink::Dim => theme.dim,
                        Ink::Warn => theme.warn,
                    };
                    let flags = match flow {
                        Flow::Line => DT_SINGLELINE | DT_VCENTER,
                        Flow::Center => DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                        Flow::Wrap => DT_WORDBREAK | DT_EDITCONTROL,
                    };
                    draw_text(dc, text, *r, canvas.fonts.get(*font), color, flags);
                }
                Visual::Deer { r, size, pixels, .. } => blend_image(dc, r, *size, pixels),
                Visual::Mark { r, shape, .. } => chart::mark(dc, r, *shape, canvas),
                Visual::Edit { hwnd, r, .. } => {
                    let border = if GetFocus() == *hwnd { theme.accent } else { theme.line };
                    canvas.corners.round_box(dc, r, canvas.px(10.0), theme.field, border, 1);
                }
                Visual::Button { .. } => {}
            }
        }
        chart::tooltip(dc, &client, canvas);

        buffer.show();
        drop(buffer);
        EndPaint(hwnd, &ps);
    }
}

/// Where a control is put together before it's shown, so nothing half drawn is seen.
struct Buffer {
    target: HDC,
    area: RECT,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl Buffer {
    fn new(target: HDC, area: &RECT) -> Self {
        // SAFETY: target is valid during painting. All of it is released in Drop.
        unsafe {
            let dc = CreateCompatibleDC(target);
            let bitmap = CreateCompatibleBitmap(target, area.right.max(1), area.bottom.max(1));
            Self { target, area: *area, dc, bitmap, old: SelectObject(dc, bitmap) }
        }
    }

    fn show(&self) {
        let r = self.area;
        // SAFETY: both DCs are valid during painting.
        unsafe {
            BitBlt(self.target, r.left, r.top, r.right - r.left, r.bottom - r.top, self.dc, r.left, r.top, SRCCOPY);
            // GDI batches calls per thread. Without this, whoever supplied the DC can read it half drawn.
            GdiFlush();
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: we created both, and the bitmap is deselected first.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Premultiplied BGRA, ready to blend.
pub(super) struct Image {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl Image {
    pub(super) fn new(like: HDC, (w, h): (i32, i32), pixels: &[u8]) -> Option<Self> {
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        // SAFETY: the DIB is w x h at 4 bytes a pixel, which was just checked against `pixels`.
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(like, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
            let dc = CreateCompatibleDC(like);
            Some(Self { dc, bitmap, old: SelectObject(dc, bitmap) })
        }
    }

    pub(super) fn blend(&self, to: HDC, at: (i32, i32), from: (i32, i32), (w, h): (i32, i32)) {
        if w <= 0 || h <= 0 {
            return;
        }
        let how = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: both DCs are valid during painting, and callers stay within the image.
        unsafe { GdiAlphaBlend(to, at.0, at.1, w, h, self.dc, from.0, from.1, w, h, how) };
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: we created both, and the bitmap is deselected first.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

pub(super) fn blend_image(dc: HDC, r: &RECT, size: i32, pixels: &[u8]) {
    if let Some(image) = Image::new(dc, (size, size), pixels) {
        image.blend(dc, (r.left, r.top), (0, 0), (size, size));
    }
}

pub(super) fn button(item: &DRAWITEMSTRUCT, canvas: &Canvas) {
    let found = canvas.visuals.iter().find_map(|visual| match visual {
        Visual::Button { hwnd, text, sub, look, on } if *hwnd == item.hwndItem => Some((text, sub, *look, *on)),
        _ => None,
    });
    let Some((text, sub, look, on)) = found else { return };
    let t = &canvas.theme;
    let r = item.rcItem;
    let buffer = Buffer::new(item.hDC, &r);
    let dc = buffer.dc;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let focused = item.itemState & ODS_FOCUS != 0;

    if let Look::Swatch(rgb) = look {
        swatch(dc, &r, t.swatch(rgb), on, pressed || focused, canvas);
        buffer.show();
        return;
    }
    let (mut face, mut border, ink) = match look {
        Look::Primary => (t.accent, t.accent, t.on_accent),
        Look::Segment if on => (t.accent, t.accent, t.on_accent),
        Look::Row if on => (t.selected, t.accent, t.on_selected),
        Look::Quiet => (t.bg, t.bg, t.dim),
        Look::Plain | Look::Row | Look::Segment | Look::Swatch(_) => (t.field, t.line, t.text),
    };
    if pressed {
        border = t.text;
        if face == t.bg {
            face = t.field;
        }
    }
    let mut width = 1;
    if focused {
        // Must show on accent-filled buttons too.
        border = if face == t.accent { t.text } else { t.accent };
        width = canvas.px(2.0).max(2);
    }

    fill(dc, &r, t.bg);
    canvas.corners.round_box(dc, &r, canvas.px(10.0), face, border, width);

    if look == Look::Row {
        let pad = canvas.px(12.0);
        let middle = (r.top + r.bottom) / 2;
        let first = RECT { left: r.left + pad, top: r.top + canvas.px(3.0), right: r.right - pad, bottom: middle + canvas.px(2.0) };
        let second = RECT { left: r.left + pad, top: middle, right: r.right - pad, bottom: r.bottom - canvas.px(3.0) };
        let flags = DT_SINGLELINE | DT_VCENTER;
        draw_text(dc, text, first, canvas.fonts.get(Font::Bold), ink, flags);
        let dim = if on { ink } else { t.dim };
        draw_text(dc, sub, second, canvas.fonts.get(Font::Small), dim, flags);
    } else {
        let font = match look {
            Look::Primary => Font::Bold,
            Look::Segment | Look::Quiet => Font::Small,
            Look::Plain | Look::Row | Look::Swatch(_) => Font::Body,
        };
        let inner = RECT { left: r.left + canvas.px(4.0), right: r.right - canvas.px(4.0), ..r };
        draw_text(dc, text, inner, canvas.fonts.get(font), ink, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
    }
    buffer.show();
}

fn swatch(dc: HDC, r: &RECT, color: COLORREF, on: bool, highlighted: bool, canvas: &Canvas) {
    let t = &canvas.theme;
    fill(dc, r, t.bg);
    if highlighted {
        canvas.corners.round_box(dc, r, canvas.px(10.0), t.bg, t.accent, canvas.px(2.0).max(2));
    }
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let dot = |radius: i32, face: COLORREF, edge: COLORREF| {
        let circle = RECT { left: x - radius, top: y - radius, right: x + radius, bottom: y + radius };
        canvas.corners.round_box(dc, &circle, 2 * radius, face, edge, canvas.px(2.0).max(1));
    };
    let radius = (r.right - r.left).min(r.bottom - r.top) / 2 - canvas.px(3.0);
    if on {
        dot(radius, t.bg, t.text);
        dot(radius - canvas.px(4.0), color, color);
    } else {
        dot(radius - canvas.px(1.0), color, color);
    }
}
