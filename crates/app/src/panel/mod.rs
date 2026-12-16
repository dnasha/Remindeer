//! A borderless window drawn with GDI, with native child controls so Tab, IME and screen readers work.
//!
//! GDI rather than Direct2D, which loads the GPU driver into the process and with it far more memory.

mod chart;
mod cue;
mod draw;
mod place;
mod smooth;

pub use place::Place;

use crate::events::{self, Event};
use crate::theme::Theme;
use crate::ui::{Field, Flow, Font, Ink, Item, Look, Rect, Shape, Spec};
use crate::{deer, win};
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "RemindeerPanel";
const FIRST_ID: u16 = 100;
const EDIT_LIMIT: usize = 300;
/// What appears under a click, or the first half of a double-click, must not take the second.
const ARMING: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manner {
    /// Never takes focus.
    Quiet,
    /// Takes focus and stays on top.
    Focused,
    /// An ordinary window with a taskbar button.
    Window,
}

enum Visual {
    Text { r: RECT, text: Vec<u16>, font: Font, ink: Ink, flow: Flow },
    Deer { r: RECT, mood: deer::Mood, size: i32, pixels: Vec<u8> },
    Mark { r: RECT, shape: Shape, tip: Vec<u16> },
    Button { hwnd: HWND, text: Vec<u16>, sub: Vec<u16>, look: Look, on: bool },
    Edit { hwnd: HWND, r: RECT, cue: Vec<u16> },
}

struct Fonts([HFONT; 6]);

impl Fonts {
    fn new(scale: f32) -> Self {
        let face = win::wide("Segoe UI");
        let make = |size: f32, weight: u32, italic: u32| {
            // SAFETY: the face name is NUL-terminated and GDI copies it.
            unsafe {
                CreateFontW(
                    -(size * scale).round() as i32, 0, 0, 0, weight as i32, italic, 0, 0,
                    DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, face.as_ptr(),
                )
            }
        };
        Self([
            make(18.0, FW_SEMIBOLD, 0),
            make(14.0, FW_SEMIBOLD, 0),
            make(14.0, FW_NORMAL, 0),
            make(12.0, FW_NORMAL, 0),
            make(30.0, FW_SEMIBOLD, 0),
            make(13.0, FW_NORMAL, 1),
        ])
    }

    fn get(&self, font: Font) -> HFONT {
        self.0[font as usize]
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in self.0 {
            // SAFETY: we created these, and no control still uses them.
            unsafe { DeleteObject(font) };
        }
    }
}

/// The part of a panel that its window procedure reads.
struct Canvas {
    visuals: Vec<Visual>,
    theme: Theme,
    fonts: Fonts,
    scale: f32,
    field_brush: HBRUSH,
    corners: smooth::Corners,
    manner: Manner,
    /// The mark under the pointer. A `Cell` because the window procedure sets it.
    hover: Cell<Option<usize>>,
}

impl Canvas {
    fn px(&self, dips: f32) -> i32 {
        (dips * self.scale) as i32
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: we created the brush.
        unsafe { DeleteObject(self.field_brush) };
    }
}

pub struct Panel<A> {
    pub hwnd: HWND,
    canvas: Box<RefCell<Canvas>>,
    buttons: Vec<(u16, HWND, A)>,
    edits: Vec<(Field, HWND)>,
    children: Vec<(Rect, HWND)>,
    /// Where the keyboard goes by default: the spec's field, else the primary button.
    preferred: Option<HWND>,
    shape: Vec<(Rect, Option<Field>)>,
    size: (i32, i32),
    place: Place,
    manner: Manner,
    dpi: u32,
    next_id: u16,
    armed_at: Instant,
}

pub fn register() {
    let class = win::wide(CLASS);
    // SAFETY: the class name outlives the call and the procedure is static.
    unsafe {
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = win::instance();
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        // Resource 1, from build.rs.
        wc.hIcon = LoadIconW(win::instance(), std::ptr::without_provenance(1));
        RegisterClassW(&wc);
    }
}

fn scaled(r: Rect, scale: f32) -> RECT {
    let s = |v: i32| (v as f32 * scale).round() as i32;
    RECT { left: s(r.x), top: s(r.y), right: s(r.x + r.w), bottom: s(r.y + r.h) }
}

impl<A: Clone> Panel<A> {
    pub fn open(spec: &Spec<A>, place: Place, manner: Manner) -> Option<Self> {
        let theme = Theme::current();
        let ex_style = match manner {
            Manner::Quiet => WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            Manner::Focused => WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            Manner::Window => WS_EX_APPWINDOW,
        } | WS_EX_CONTROLPARENT;
        // SAFETY: strings outlive the calls. The canvas is boxed, so its address is stable, and Drop
        // detaches it from the window before freeing it.
        let (hwnd, canvas) = unsafe {
            let hwnd = CreateWindowExW(
                ex_style,
                win::wide(CLASS).as_ptr(),
                win::wide("Remindeer").as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                0, 0, 0, 0,
                null_mut(), null_mut(), win::instance(), null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let canvas = Box::new(RefCell::new(Canvas {
                visuals: Vec::new(),
                theme,
                fonts: Fonts::new(1.0),
                scale: 1.0,
                field_brush: CreateSolidBrush(theme.field),
                corners: smooth::Corners::default(),
                manner,
                hover: Cell::new(None),
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &raw const *canvas as isize);
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, (&raw const round).cast(), 4);
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const theme.line).cast(), 4);
            (hwnd, canvas)
        };
        let mut panel = Self {
            hwnd,
            canvas,
            buttons: Vec::new(),
            edits: Vec::new(),
            children: Vec::new(),
            preferred: None,
            shape: Vec::new(),
            size: (0, 0),
            place,
            manner,
            dpi: 0,
            next_id: FIRST_ID,
            armed_at: Instant::now(),
        };
        panel.position(spec, win::monitor(place.monitor()), None);
        // SAFETY: hwnd is ours.
        unsafe { ShowWindow(hwnd, if manner == Manner::Quiet { SW_SHOWNOACTIVATE } else { SW_SHOW }) };
        if manner != Manner::Quiet {
            panel.activate();
        }
        Some(panel)
    }

    /// Takes the keyboard. For nudges, only after the user clicked or asked.
    pub fn activate(&mut self) {
        if self.manner == Manner::Quiet {
            self.manner = Manner::Focused;
            self.canvas.borrow_mut().manner = Manner::Focused;
            // SAFETY: hwnd is ours.
            unsafe {
                let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE as isize));
            }
        }
        // SAFETY: hwnd is ours.
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
        self.focus_preferred();
    }

    fn focus_preferred(&self) {
        let Some(target) = self.preferred else { return };
        // SAFETY: a child of ours. EM_SETSEL means nothing to a button.
        unsafe {
            SetFocus(target);
            if self.edits.iter().any(|e| e.1 == target) {
                let end = GetWindowTextLengthW(target);
                SendMessageW(target, EM_SETSEL, end as usize, end as isize);
            }
        }
    }

    /// Moves between a strip and a card, keeping the same window.
    pub fn relocate(&mut self, spec: &Spec<A>, place: Place) {
        self.place = place;
        // SAFETY: hwnd is ours.
        let here = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
        self.position(spec, win::monitor(here), None);
        if self.takes_keys() {
            self.focus_preferred();
        }
    }

    /// Goes wholly onto the monitor Windows suggests: straddling two would flip between their scales.
    pub fn dpi_changed(&mut self, spec: &Spec<A>, dpi: u32, [left, top, right, bottom]: [i32; 4]) {
        if dpi == self.dpi {
            return;
        }
        let suggested = RECT { left, top, right, bottom };
        // SAFETY: a valid rectangle.
        let mut monitor = win::monitor(unsafe { MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST) });
        monitor.dpi = dpi;
        self.position(spec, monitor, Some((left, top)));
    }

    /// Only a window the user is already in may move the keyboard around.
    fn takes_keys(&self) -> bool {
        // SAFETY: no preconditions.
        self.manner != Manner::Quiet && unsafe { GetActiveWindow() } == self.hwnd
    }

    pub fn retheme(&mut self) {
        let theme = Theme::current();
        if self.canvas.borrow().theme == theme {
            return;
        }
        // SAFETY: no preconditions.
        let brush = unsafe { CreateSolidBrush(theme.field) };
        let old_brush = {
            let mut canvas = self.canvas.borrow_mut();
            canvas.theme = theme;
            std::mem::replace(&mut canvas.field_brush, brush)
        };
        // SAFETY: hwnd is ours, and the old brush was replaced.
        unsafe {
            DwmSetWindowAttribute(self.hwnd, DWMWA_BORDER_COLOR as u32, (&raw const theme.line).cast(), 4);
            DeleteObject(old_brush);
        }
        self.repaint();
    }

    /// With `keep` set, stays at that point rather than going to its usual place.
    fn position(&mut self, spec: &Spec<A>, monitor: win::Monitor, keep: Option<(i32, i32)>) {
        let work = monitor.work;
        let text_scale = win::reg_dword(r"Software\Microsoft\Accessibility", "TextScaleFactor").unwrap_or(100);
        let scale = (monitor.dpi as f32 / 96.0 * text_scale.clamp(100, 225) as f32 / 100.0)
            .min((work.right - work.left) as f32 * 0.95 / spec.w as f32)
            .min((work.bottom - work.top) as f32 * 0.95 / spec.h as f32)
            .max(0.5);
        self.dpi = monitor.dpi;
        let size = ((spec.w as f32 * scale).round() as i32, (spec.h as f32 * scale).round() as i32);
        let margin = (12.0 * scale) as i32;

        let mut origin = match keep {
            Some(point) => place::clamp(point, size, &work),
            None => self.place.origin(&monitor, size, margin),
        };
        // Not when expanding a strip: the pointer is on it because it was just clicked.
        if self.size == (0, 0) && self.manner == Manner::Quiet {
            origin = place::avoid_pointer(origin, size, &work, margin);
        }
        // SAFETY: hwnd is ours.
        unsafe { SetWindowPos(self.hwnd, null_mut(), origin.0, origin.1, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE) };

        let old_fonts = {
            let mut canvas = self.canvas.borrow_mut();
            canvas.scale = scale;
            std::mem::replace(&mut canvas.fonts, Fonts::new(scale))
        };
        self.size = (spec.w, spec.h);
        self.build(spec);
        drop(old_fonts); // only after the controls that used them are gone
    }

    /// Updates in place when the layout is unchanged, so focus and the caret survive.
    pub fn set(&mut self, spec: &Spec<A>) {
        let shape = shape_of(spec);
        if self.size == (spec.w, spec.h) && self.shape == shape {
            self.update(spec);
            return;
        }
        // SAFETY: no preconditions.
        let focused = unsafe { GetFocus() };
        let focused_at = self.children.iter().find(|c| c.1 == focused).map(|c| c.0);
        if self.size != (spec.w, spec.h) {
            self.resize(spec);
        }
        self.build(spec);
        if self.takes_keys() {
            match focused_at.and_then(|r| self.children.iter().find(|c| c.0 == r)) {
                // SAFETY: a child of ours.
                Some((_, child)) if spec.focus.is_none() => unsafe {
                    SetFocus(*child);
                },
                _ => self.focus_preferred(),
            }
        }
    }

    fn resize(&mut self, spec: &Spec<A>) {
        self.size = (spec.w, spec.h);
        let scale = self.canvas.borrow().scale;
        let size = ((spec.w as f32 * scale).round() as i32, (spec.h as f32 * scale).round() as i32);
        let Some(old) = win::window_rect(self.hwnd) else { return };
        // SAFETY: hwnd is ours.
        unsafe {
            let work = win::monitor(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)).work;
            let (x, y) = self.place.resized(&old, size, &work);
            SetWindowPos(self.hwnd, null_mut(), x, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    fn build(&mut self, spec: &Spec<A>) {
        // Typed text survives a rebuild.
        let typed: Vec<(Field, String)> = self.edits.iter().map(|(f, h)| (*f, window_text(*h))).collect();
        {
            let mut canvas = self.canvas.borrow_mut();
            canvas.visuals.clear();
            canvas.hover.set(None);
        }
        for (_, hwnd) in self.children.drain(..) {
            // SAFETY: our child, with no remaining references in the canvas.
            unsafe { DestroyWindow(hwnd) };
        }
        self.buttons.clear();
        self.edits.clear();

        let scale = self.canvas.borrow().scale;
        let mut visuals = Vec::with_capacity(spec.items.len());
        let mut primary = None;
        for item in &spec.items {
            let visual = match item {
                Item::Text { r, text, font, ink, flow } => Visual::Text {
                    r: scaled(*r, scale),
                    text: win::wide(text),
                    font: *font,
                    ink: *ink,
                    flow: *flow,
                },
                Item::Deer { r, mood } => deer_visual(scaled(*r, scale), *mood),
                Item::Mark { r, shape, tip } => {
                    Visual::Mark { r: scaled(*r, scale), shape: *shape, tip: win::wide(tip) }
                }
                Item::Button { r, text, sub, name, look, on, action } => {
                    let id = self.take_id();
                    let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32;
                    let hwnd = self.child("BUTTON", name, style, scaled(*r, scale), id);
                    if *look == Look::Primary && primary.is_none() {
                        primary = Some(hwnd);
                    }
                    self.buttons.push((id, hwnd, action.clone()));
                    self.children.push((*r, hwnd));
                    Visual::Button { hwnd, text: win::wide(text), sub: win::wide(sub), look: *look, on: *on }
                }
                Item::Edit { r, field, initial, cue } => {
                    let id = self.take_id();
                    let text = typed.iter().find(|(f, _)| f == field).map_or(initial, |(_, t)| t);
                    let (hwnd, outer) = self.edit_control(*r, *field, text, cue, id);
                    self.edits.push((*field, hwnd));
                    self.children.push((*r, hwnd));
                    Visual::Edit { hwnd, r: outer, cue: win::wide(cue) }
                }
            };
            visuals.push(visual);
        }
        self.preferred = spec
            .focus
            .and_then(|field| self.edit(field))
            .or(primary)
            .or_else(|| self.children.first().map(|c| c.1));
        self.canvas.borrow_mut().visuals = visuals;
        self.shape = shape_of(spec);
        // SAFETY: no preconditions.
        let double_click = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
        self.armed_at = Instant::now() + ARMING.max(double_click);
        self.repaint();
    }

    fn edit_control(&self, r: Rect, field: Field, text: &str, cue: &str, id: u16) -> (HWND, RECT) {
        let (scale, font) = {
            let canvas = self.canvas.borrow();
            (canvas.scale, canvas.fonts.get(if field == Field::Title { Font::Title } else { Font::Body }))
        };
        let outer = scaled(r, scale);
        let line = ((if field == Field::Title { 26.0 } else { 20.0 }) * scale) as i32;
        let pad = (10.0 * scale) as i32;
        let top = outer.top + (outer.bottom - outer.top - line) / 2;
        let inner = RECT { left: outer.left + pad, top, right: outer.right - pad, bottom: top + line };
        let hwnd = self.child("EDIT", text, WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32, inner, id);
        // SAFETY: the cue outlives the call, and the font outlives the control.
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
            SendMessageW(hwnd, EM_LIMITTEXT, EDIT_LIMIT, 0);
            SendMessageW(hwnd, EM_SETCUEBANNER, 1, win::wide(cue).as_ptr() as isize);
        }
        cue::attach(hwnd);
        (hwnd, outer)
    }

    fn take_id(&mut self) -> u16 {
        // Not reused soon, so a late click can't land on a different button.
        self.next_id = if self.next_id >= 30_000 { FIRST_ID } else { self.next_id + 1 };
        self.next_id
    }

    fn child(&self, class: &str, text: &str, style: u32, r: RECT, id: u16) -> HWND {
        // SAFETY: strings outlive the call; hwnd is ours.
        unsafe {
            CreateWindowExW(
                0,
                win::wide(class).as_ptr(),
                win::wide(text).as_ptr(),
                style,
                r.left, r.top, r.right - r.left, r.bottom - r.top,
                self.hwnd, usize::from(id) as HMENU, win::instance(), null(),
            )
        }
    }

    fn update(&mut self, spec: &Spec<A>) {
        let mut renamed = Vec::new();
        let mut recued = Vec::new();
        let mut painting_changed = false;
        {
            let mut canvas = self.canvas.borrow_mut();
            let mut button = 0;
            for (visual, item) in canvas.visuals.iter_mut().zip(&spec.items) {
                match (visual, item) {
                    (Visual::Text { text, font, ink, .. }, Item::Text { text: new, font: new_font, ink: new_ink, .. }) => {
                        let new = win::wide(new);
                        painting_changed |= *text != new || *ink != *new_ink;
                        (*text, *font, *ink) = (new, *new_font, *new_ink);
                    }
                    (visual @ Visual::Deer { .. }, Item::Deer { mood: new, .. }) => {
                        if let Visual::Deer { r, mood, .. } = &*visual
                            && mood != new
                        {
                            *visual = deer_visual(*r, *new);
                            painting_changed = true;
                        }
                    }
                    (Visual::Mark { shape, tip, .. }, Item::Mark { shape: new, tip: new_tip, .. }) => {
                        let new_tip = win::wide(new_tip);
                        painting_changed |= *shape != *new || *tip != new_tip;
                        (*shape, *tip) = (*new, new_tip);
                    }
                    (
                        Visual::Button { hwnd, text, sub, look, on },
                        Item::Button { text: new, sub: new_sub, name, look: new_look, on: new_on, action, .. },
                    ) => {
                        self.buttons[button].2 = action.clone();
                        button += 1;
                        let (new, new_sub) = (win::wide(new), win::wide(new_sub));
                        if *text != new || *sub != new_sub || *look != *new_look || *on != *new_on {
                            (*text, *sub, *look, *on) = (new, new_sub, *new_look, *new_on);
                            renamed.push((*hwnd, win::wide(name)));
                        }
                    }
                    (Visual::Edit { hwnd, cue, .. }, Item::Edit { cue: new, .. }) => {
                        let new = win::wide(new);
                        if *cue != new {
                            recued.push((*hwnd, new.clone()));
                            *cue = new;
                        }
                    }
                    _ => {}
                }
            }
        }
        for (hwnd, name) in renamed {
            // SAFETY: our child; the string outlives the call.
            unsafe {
                SetWindowTextW(hwnd, name.as_ptr());
                InvalidateRect(hwnd, null(), 0);
            }
        }
        for (hwnd, cue) in recued {
            // SAFETY: our child; the string outlives the call.
            unsafe { SendMessageW(hwnd, EM_SETCUEBANNER, 1, cue.as_ptr() as isize) };
        }
        if painting_changed {
            // SAFETY: hwnd is ours.
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
    }

    fn repaint(&self) {
        // SAFETY: hwnd is ours.
        unsafe { RedrawWindow(self.hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN) };
    }

    pub fn action(&self, id: u16) -> Option<A> {
        if self.manner != Manner::Window && Instant::now() < self.armed_at {
            return None;
        }
        self.buttons.iter().find(|b| b.0 == id).map(|b| b.2.clone())
    }

    fn edit(&self, field: Field) -> Option<HWND> {
        self.edits.iter().find(|e| e.0 == field).map(|e| e.1)
    }

    pub fn value(&self, field: Field) -> String {
        self.edit(field).map(window_text).unwrap_or_default().trim().to_owned()
    }

    pub fn set_value(&self, field: Field, text: &str) {
        if let Some(hwnd) = self.edit(field) {
            // SAFETY: our child; the string outlives the call.
            unsafe { SetWindowTextW(hwnd, win::wide(text).as_ptr()) };
        }
    }

    pub fn is_foreground(&self) -> bool {
        // SAFETY: no preconditions.
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    pub fn under_cursor(&self) -> bool {
        win::window_rect(self.hwnd).is_some_and(|r| win::contains(&r, win::cursor()))
    }
}

impl<A> Drop for Panel<A> {
    fn drop(&mut self) {
        // SAFETY: the window goes before the canvas it points at and the fonts its children use.
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            DestroyWindow(self.hwnd);
        }
    }
}

fn shape_of<A>(spec: &Spec<A>) -> Vec<(Rect, Option<Field>)> {
    spec.items
        .iter()
        .map(|item| match item {
            Item::Edit { r, field, .. } => (*r, Some(*field)),
            other => (other.rect(), None),
        })
        .collect()
}

fn deer_visual(r: RECT, mood: deer::Mood) -> Visual {
    let size = (r.right - r.left).min(r.bottom - r.top).max(1);
    let mut pixels = deer::render(size as usize, mood, false);
    // GdiAlphaBlend wants premultiplied alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        for channel in 0..3 {
            pixel[channel] = (u16::from(pixel[channel]) * u16::from(pixel[3]) / 255) as u8;
        }
    }
    Visual::Deer { r, mood, size, pixels }
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: the buffer holds the reported length plus the terminator.
    unsafe {
        let mut buffer = vec![0_u16; GetWindowTextLengthW(hwnd) as usize + 1];
        let len = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..len as usize])
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: as a window procedure our arguments are valid for `msg`. The user data is null or the
    // panel's boxed canvas, detached in Drop before it is freed. Borrows here are shared only, and
    // Panel never holds a mutable borrow across a call that can re-enter this procedure.
    unsafe {
        let canvas = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Canvas>)
            .as_ref()
            .and_then(|c| c.try_borrow().ok());
        let quiet = canvas.as_ref().is_some_and(|c| c.manner == Manner::Quiet);
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                if let Some(canvas) = &canvas {
                    draw::paint(hwnd, canvas);
                    return 0;
                }
            }
            WM_DRAWITEM => {
                if let Some(canvas) = &canvas {
                    draw::button(&*(lp as *const DRAWITEMSTRUCT), canvas);
                    return 1;
                }
            }
            WM_CTLCOLOREDIT => {
                if let Some(canvas) = &canvas {
                    SetTextColor(wp as HDC, canvas.theme.text);
                    SetBkColor(wp as HDC, canvas.theme.field);
                    return canvas.field_brush as LRESULT;
                }
            }
            // Windows fills a button with this just before we draw it. Its default is a light gray that flashes.
            WM_CTLCOLORBTN => {
                if let Some(canvas) = &canvas {
                    SetDCBrushColor(wp as HDC, canvas.theme.bg);
                    return GetStockObject(DC_BRUSH) as LRESULT;
                }
            }
            WM_COMMAND if lp != 0 => {
                let (id, code) = ((wp & 0xFFFF) as u16, ((wp >> 16) & 0xFFFF) as u32);
                if win::has_class(lp as HWND, "edit") {
                    match code {
                        EN_CHANGE => {
                            if GetWindowTextLengthW(lp as HWND) == 0 {
                                InvalidateRect(lp as HWND, null(), 1); // the placeholder is back
                            }
                            events::push(hwnd, Event::Changed(hwnd));
                        }
                        EN_SETFOCUS | EN_KILLFOCUS => {
                            InvalidateRect(hwnd, null(), 0);
                        }
                        _ => {}
                    }
                } else if code == BN_CLICKED || code == BN_DOUBLECLICKED {
                    events::push(hwnd, Event::Click(hwnd, id));
                }
                return 0;
            }
            WM_MOUSEACTIVATE if quiet => return MA_NOACTIVATE as LRESULT,
            WM_NCHITTEST if !quiet => {
                let hit = DefWindowProcW(hwnd, msg, wp, lp);
                // Drag by the background.
                return if hit == HTCLIENT as LRESULT { HTCAPTION as LRESULT } else { hit };
            }
            // The background counts as caption, so the mouse is always outside the client area there.
            WM_NCMOUSEMOVE => {
                if let Some(canvas) = &canvas {
                    let mut point = POINT { x: i32::from(lp as u16 as i16), y: i32::from((lp >> 16) as u16 as i16) };
                    ScreenToClient(hwnd, &mut point);
                    let hit = chart::under(canvas, point.x, point.y);
                    if hit.is_some() {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE | TME_NONCLIENT,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                    }
                    if canvas.hover.replace(hit) != hit {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
            WM_NCMOUSELEAVE => {
                if let Some(canvas) = &canvas
                    && canvas.hover.take().is_some()
                {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            WM_SETCURSOR if wp as HWND != hwnd && win::has_class(wp as HWND, "button") => {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                events::push(hwnd, Event::Dpi(hwnd, (wp & 0xFFFF) as u32, [r.left, r.top, r.right, r.bottom]));
                return 0;
            }
            WM_CLOSE => {
                events::push(hwnd, Event::Escape(hwnd));
                return 0;
            }
            _ => {}
        }
        drop(canvas);
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views;

    #[test]
    fn every_quote_fits_where_it_is_shown() {
        // SAFETY: a memory DC of our own, released below; strings outlive each call.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5] {
                let fonts = Fonts::new(scale);
                let old = SelectObject(dc, fonts.get(Font::Quote));
                for width in views::QUOTE_WIDTHS {
                    for quote in remindeer_core::quotes::QUOTES {
                        let text = win::wide(&views::quoted(quote));
                        let mut r = RECT { left: 0, top: 0, right: (width as f32 * scale) as i32, bottom: 0 };
                        DrawTextW(dc, text.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
                        let room = (views::quote_text_height(quote, width) as f32 * scale).round() as i32;
                        assert!(r.bottom <= room, "{} at {width} x{scale}: {} > {room}", quote.text, r.bottom);
                    }
                }
                SelectObject(dc, old);
            }
            DeleteDC(dc);
        }
    }
}
