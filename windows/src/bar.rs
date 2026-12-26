//! Small icon buttons with explanations: a row at the top of the window, or a
//! column between the panels. A right-click changes which ones are there.

use bifold_core::i18n::tr;
use bifold_core::t;
use crate::addons::{self, Button};
use crate::command::{ALL, CENTRE, Command, TOOLBAR};
use crate::settings;
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::ptr::null_mut;
use std::rc::Rc;

/// 20 points at every scaling step of Windows, so that pictures are rarely resized.
const SIZES: [i32; 10] = [16, 20, 25, 30, 35, 40, 45, 50, 60, 80];
thread_local! { static PICTURES: (Vec<u8>, HashMap<&'static str, usize>) = {
    let mut v = vec![];
    flate2::read::ZlibDecoder::new(&include_bytes!("../assets/icons.bin")[..]).read_to_end(&mut v).expect("the pictures are part of the program");
    (v, include_str!("../assets/icons.txt").lines().enumerate().map(|(i, n)| (n, i)).collect())
}; }
/// Make a picture smaller by averaging. Windows itself only leaves out
/// pixels, which makes edges rough. Colours are premultiplied, so this is exact.
pub fn shrink(from: &[u8], old: (usize, usize), new: (usize, usize)) -> Vec<u8> {
    // Which pixels a new one covers, and how much of each
    let parts = |s: usize, n: usize| -> Vec<Vec<(usize, f32)>> {
        let step = s as f32 / n as f32;
        (0..n).map(|i| {
            let (a, b) = (i as f32 * step, (i + 1) as f32 * step);
            (a as usize..(b.ceil() as usize).min(s)).map(|k| (k, (b.min(k as f32 + 1.0) - a.max(k as f32)) / step)).collect()
        }).collect()
    };
    let (across, down) = (parts(old.0, new.0), parts(old.1, new.1));
    let mut out = Vec::with_capacity(new.0 * new.1 * 4);
    for rows in &down {
        for columns in &across {
            let mut sum = [0f32; 4];
            for (y, v) in rows {
                for (x, u) in columns {
                    let p = &from[(y * old.0 + x) * 4..][..4];
                    (0..4).for_each(|c| sum[c] += p[c] as f32 * u * v);
                }
            }
            out.extend(sum.map(|c| c.round() as u8));
        }
    }
    out
}
/// Draw a command's picture, `size` pixels wide.
fn picture(dc: HDC, name: &str, x: i32, y: i32, size: i32, alpha: u8) {
    PICTURES.with(|(data, names)| {
        let Some(&at) = names.get(name) else { return };
        let k = SIZES.iter().position(|s| *s >= size).unwrap_or(SIZES.len() - 1);
        let skip: usize = SIZES[..k].iter().map(|s| (s * s * 4) as usize * names.len()).sum();
        let s = SIZES[k];
        let one = (s * s * 4) as usize;
        let pixels = &data[skip + at * one..][..one];
        let smaller = (size < s).then(|| shrink(pixels, (s as usize, s as usize), (size as usize, size as usize)));
        let (pixels, s) = smaller.as_ref().map_or((pixels, s), |p| (&p[..], size));
        paint(dc, pixels, (s, s), (x, y, size, size), alpha);
    })
}
/// Draw pixels with their transparency into a place: left, top, width, height.
pub fn paint(dc: HDC, pixels: &[u8], (cx, cy): (i32, i32), to: (i32, i32, i32, i32), alpha: u8) {
    assert!(cx > 0 && cy > 0 && pixels.len() == (cx * cy * 4) as usize);
    unsafe {
        let mut i: BITMAPINFO = std::mem::zeroed();
        i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: cx, biHeight: -cy, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits = null_mut();
        let b = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if b.is_null() {
            return;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
        let m = CreateCompatibleDC(dc);
        let old = SelectObject(m, b as HGDIOBJ);
        AlphaBlend(dc, to.0, to.1, to.2, to.3, m, 0, 0, cx, cy, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 });
        SelectObject(m, old);
        DeleteDC(m);
        DeleteObject(b as HGDIOBJ);
    }
}
/// A picture, and on a tile the first letter of the person's own command.
pub fn draw(dc: HDC, (name, letter): &(String, String), x: i32, y: i32, size: i32, alpha: u8) {
    picture(dc, name, x, y, size, alpha);
    if letter.is_empty() {
        return;
    }
    unsafe {
        let f = CreateFontW(-size * 11 / 18, 0, 0, 0, FW_BOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w("Segoe UI").as_ptr());
        let old = SelectObject(dc, f as HGDIOBJ);
        let colour = SetTextColor(dc, rgb(255, 255, 255));
        let mode = SetBkMode(dc, TRANSPARENT as i32);
        let mut r = RECT { left: x, top: y, right: x + size, bottom: y + size };
        DrawTextW(dc, w(letter).as_ptr(), -1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SetBkMode(dc, mode as i32);
        SetTextColor(dc, colour);
        SelectObject(dc, old);
        DeleteObject(f as HGDIOBJ);
    }
}
/// Buttons that a bar does not have yet.
fn more(now: &[String]) -> Vec<Button> {
    let own = settings::with(|s| s.addons.clone());
    ALL.iter().filter(|c| PICTURES.with(|x| x.1.contains_key(c.name()))).map(|c| Button::Do(*c)).chain(own.into_iter().map(Button::Own)).filter(|b| !now.iter().any(|n| n == b.id())).collect()
}

pub struct Bar {
    pub window: Cell<HWND>,
    upright: bool,
    tips: Cell<HWND>,
    /// Buttons with their places; `None` is a line.
    items: RefCell<Vec<(Option<Button>, RECT)>>,
    hot: Cell<Option<usize>>,
    down: Cell<Option<usize>>,
    /// What the mouse went down on while the buttons are not locked, and where
    held: Cell<Option<(usize, POINT)>>,
    /// What is being moved
    dragged: Cell<Option<usize>>,
    /// Where it would go
    marker: Cell<Option<usize>>,
    run: Box<dyn Fn(Button)>,
    state: Box<dyn Fn(&Button) -> (bool, bool)>,
}
impl Bar {
    /// `state` says whether a command can be used, and whether it is on.
    pub fn new(parent: HWND, upright: bool, run: impl Fn(Button) + 'static, state: impl Fn(&Button) -> (bool, bool) + 'static) -> Rc<Bar> {
        let b = Rc::new(Bar { window: Cell::new(null_mut()), upright, tips: Cell::new(null_mut()), items: RefCell::default(), hot: Cell::new(None), down: Cell::new(None), held: Cell::new(None), dragged: Cell::new(None), marker: Cell::new(None), run: Box::new(run), state: Box::new(state) });
        let h = open(b.clone(), "", WS_CHILD | WS_VISIBLE, 0, parent, (10, 10));
        b.window.set(h);
        unsafe {
            let class = w("tooltips_class32");
            let t = CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), std::ptr::null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, h, null_mut(), instance(), std::ptr::null());
            send(t, TTM_SETMAXTIPWIDTH, 0, px(h, 340) as isize);
            // Soon, and long enough to read
            send(t, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 250);
            send(t, TTM_SETDELAYTIME, TTDT_AUTOPOP as usize, 20_000);
            b.tips.set(t);
        }
        BARS.with_borrow_mut(|x| x.push(b.clone()));
        b
    }
    pub fn thickness(h: HWND) -> i32 {
        px(h, 32)
    }
    pub fn commands(&self) -> Vec<Command> {
        self.buttons().iter().filter_map(|b| if let Button::Do(c) = b { Some(*c) } else { None }).collect()
    }
    pub fn buttons(&self) -> Vec<Button> {
        self.items.borrow().iter().filter_map(|i| i.0.clone()).collect()
    }
    fn saved(&self) -> Vec<String> {
        settings::with(|s| if self.upright { &s.centre } else { &s.toolbar }.iter().filter(|n| *n == "|" || Button::named(n).is_some()).cloned().collect())
    }
    fn save(&self, v: Vec<String>) {
        settings::update(|s| if self.upright { s.centre = v } else { s.toolbar = v });
        self.layout();
    }
    pub fn layout(&self) {
        let h = self.window.get();
        let r = client(h);
        let (size, gap, room) = (px(h, 28), px(h, 9), if self.upright { r.bottom } else { r.right });
        let list: Vec<_> = self.saved().iter().map(|n| Button::named(n)).collect();
        let total: i32 = list.iter().map(|i| if i.is_some() { size } else { gap }).sum();
        let mut at = if self.upright { ((room - total) / 2).max(px(h, 2)) } else { px(h, 6) };
        let side = (if self.upright { r.right } else { r.bottom } - size) / 2;
        let t = self.tips.get();
        // Remove the old explanations, then add one for each place.
        let mut info = TTTOOLINFOW { cbSize: size_of::<TTTOOLINFOW>() as u32, uFlags: TTF_SUBCLASS, hwnd: h, ..Default::default() };
        for i in 0..self.items.borrow().len() {
            info.uId = i;
            send(t, TTM_DELTOOLW, 0, &raw const info as isize);
        }
        let mut items = vec![];
        for (i, c) in list.into_iter().enumerate() {
            let n = if c.is_some() { size } else { gap };
            let q = if self.upright { RECT { left: side, top: at, right: side + size, bottom: at + n } } else { RECT { left: at, top: side, right: at + n, bottom: side + size } };
            at += n;
            if at > room {
                break;
            }
            if let Some(c) = &c {
                let mut text = w(&c.tip());
                (info.uId, info.rect, info.lpszText) = (i, q, text.as_mut_ptr());
                send(t, TTM_ADDTOOLW, 0, &raw const info as isize);
            }
            items.push((c, q));
        }
        self.items.replace(items);
        redraw(h);
    }
    fn hit(&self, p: POINT) -> Option<usize> {
        self.items.borrow().iter().position(|(c, r)| c.is_some() && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
    }
    fn button(&self, i: usize) -> Option<Button> {
        self.items.borrow().get(i).and_then(|x| x.0.clone())
    }
    pub fn click(&self, c: Command) {
        self.push(&Button::Do(c));
    }
    pub fn push(&self, b: &Button) {
        if self.buttons().contains(b) && (self.state)(b).0 {
            (self.run)(b.clone());
        }
    }
    fn paint(&self, h: HWND) {
        unsafe {
            let mut s: PAINTSTRUCT = std::mem::zeroed();
            let screen = BeginPaint(h, &mut s);
            let r = client(h);
            // Drawn aside first, so nothing flickers.
            let dc = CreateCompatibleDC(screen);
            let b = CreateCompatibleBitmap(screen, r.right, r.bottom);
            let old = SelectObject(dc, b as HGDIOBJ);
            FillRect(dc, &r, GetSysColorBrush(COLOR_BTNFACE));
            let line = GetSysColorBrush(COLOR_3DSHADOW);
            for (i, (c, q)) in self.items.borrow().iter().enumerate() {
                let Some(c) = c else {
                    let (x, y, k) = ((q.left + q.right) / 2, (q.top + q.bottom) / 2, px(h, 5));
                    let l = if self.upright { RECT { left: q.left + k, right: q.right - k, top: y, bottom: y + 1 } } else { RECT { left: x, right: x + 1, top: q.top + k, bottom: q.bottom - k } };
                    FillRect(dc, &l, line);
                    continue;
                };
                let (can, on) = (self.state)(c);
                let hot = can && self.hot.get() == Some(i);
                if hot || on {
                    let e = px(h, 1);
                    let q = RECT { left: q.left + e, top: q.top + e, right: q.right - e, bottom: q.bottom - e };
                    let fill = CreateSolidBrush(if hot && self.down.get() == Some(i) { rgb(190, 214, 240) } else { rgb(214, 230, 247) });
                    FillRect(dc, &q, fill);
                    DeleteObject(fill as HGDIOBJ);
                }
                let n = px(h, 20);
                draw(dc, &c.picture(), q.left + (q.right - q.left - n) / 2, q.top + (q.bottom - q.top - n) / 2, n, if can { 255 } else { 80 });
            }
            if let Some(at) = self.marker.get() {
                let items = self.items.borrow();
                let e = px(h, 1);
                let edge = |r: &RECT, end: bool| match (self.upright, end) {
                    (true, false) => r.top,
                    (true, true) => r.bottom,
                    (false, false) => r.left,
                    (false, true) => r.right,
                };
                let x = items.get(at).map(|i| edge(&i.1, false)).or_else(|| items.last().map(|i| edge(&i.1, true))).unwrap_or(if self.upright { r.bottom / 2 } else { px(h, 6) });
                let q = if self.upright { RECT { left: 2 * e, right: r.right - 2 * e, top: x - e, bottom: x + e } } else { RECT { left: x - e, right: x + e, top: 2 * e, bottom: r.bottom - 2 * e } };
                let blue = CreateSolidBrush(rgb(0, 103, 192));
                FillRect(dc, &q, blue);
                DeleteObject(blue as HGDIOBJ);
            }
            BitBlt(screen, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(b as HGDIOBJ);
            DeleteDC(dc);
            EndPaint(h, &s);
        }
    }
    fn menu(&self, h: HWND) {
        let mut p = cursor();
        unsafe { ScreenToClient(h, &mut p) };
        let at = self.place(p);
        let mut now = self.saved();
        let free = !settings::with(|s| s.lock_bars);
        let more = more(&now);
        let what = at.map(|i| Button::named(&now[i]).map_or(t!("Separator"), |b| t!("“{}”", b.title())));
        let own = at.and_then(|i| if let Some(Button::Own(a)) = Button::named(&now[i]) { Some(a) } else { None });
        let mut m = vec![
            (t!("Lock Buttons"), true, !free), (String::new(), true, false),
            (t!("Remove {}", what.as_deref().unwrap_or(tr("Button"))), free && at.is_some(), false), (t!("Add Button…"), free && !more.is_empty(), false), (t!("Add Your Own Command…"), free, false),
            (t!("Insert Separator"), free, false), (t!("Use Standard Buttons"), free, false), (String::new(), true, false),
            (tr(if self.upright { "Hide Centre Buttons" } else { "Hide Toolbar" }).into(), true, false),
        ];
        if let Some(a) = &own {
            m.extend([(String::new(), true, false), (t!("Edit “{}”…", a.name), true, false)]);
        }
        match popup(h, &m, cursor()) {
            Some(0) => settings::update(|s| s.lock_bars = free),
            Some(2) => {
                at.inspect(|i| drop(now.remove(*i)));
                self.save(now);
            }
            Some(3) => {
                let names: Vec<_> = more.iter().map(|b| (b.title().to_string(), true, false)).collect();
                let Some(k) = popup(h, &names, cursor()) else { return };
                now.insert(at.map_or(now.len(), |i| i + 1), more[k].id().into());
                self.save(now);
            }
            Some(4) => addons::edit(crate::app::app().window.get(), None, self.upright),
            Some(5) => {
                now.insert(at.unwrap_or(now.len()), "|".into());
                self.save(now);
            }
            Some(6) => self.save(if self.upright { CENTRE } else { TOOLBAR }.iter().map(|s| s.to_string()).collect()),
            Some(8) => (self.run)(Button::Do(if self.upright { Command::ToggleCentre } else { Command::ToggleToolbar })),
            Some(10) => addons::edit(crate::app::app().window.get(), own, self.upright),
            _ => {}
        }
    }

    // ------------------------------------------------------------ dragging

    /// The middle of an item on the screen.
    pub fn middle(&self, i: usize) -> POINT {
        let r = self.items.borrow()[i].1;
        let mut p = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
        unsafe { ClientToScreen(self.window.get(), &mut p) };
        p
    }
    pub fn marked(&self) -> bool {
        self.marker.get().is_some()
    }
    /// The button or line at a point.
    fn place(&self, p: POINT) -> Option<usize> {
        self.items.borrow().iter().position(|(_, r)| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom)
    }
    /// Where something dropped at a point goes: before the item with this number.
    fn gap(&self, p: POINT) -> usize {
        let items = self.items.borrow();
        items.iter().position(|(_, r)| if self.upright { p.y < (r.top + r.bottom) / 2 } else { p.x < (r.left + r.right) / 2 }).unwrap_or(items.len())
    }
    /// The bar under the pointer.
    fn target() -> Option<Rc<Bar>> {
        let p = cursor();
        BARS.with_borrow(|b| b.iter().find(|b| {
            let r = window_rect(b.window.get());
            unsafe { IsWindowVisible(b.window.get()) != 0 && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }
        }).cloned())
    }
    /// Move an item to a place in this bar or the other one.
    pub fn move_to(&self, from: usize, to: &Bar, at: usize) {
        let mut list = self.saved();
        if from >= list.len() {
            return;
        }
        if self.upright == to.upright {
            let x = list.remove(from);
            list.insert(if at > from { at - 1 } else { at }.min(list.len()), x);
            return self.save(list);
        }
        let x = list.remove(from);
        let mut other = to.saved();
        let mut at = at.min(other.len());
        // Each bar has a button once.
        if let Some(i) = other.iter().position(|n| *n == x && x != "|") {
            other.remove(i);
            at -= (i < at) as usize;
        }
        other.insert(at, x);
        self.save(list);
        to.save(other);
    }
    fn drag(&self, over: Option<&Rc<Bar>>) {
        BARS.with_borrow(|bars| for b in bars {
            let at = over.filter(|o| o.upright == b.upright).map(|o| {
                let mut p = cursor();
                unsafe { ScreenToClient(o.window.get(), &mut p) };
                o.gap(p)
            });
            if b.marker.replace(at) != at {
                redraw(b.window.get());
            }
        });
        unsafe { SetCursor(LoadCursorW(null_mut(), if over.is_some() { IDC_SIZEALL } else { IDC_NO })) };
    }
    fn stop_drag(&self) {
        self.drag(None);
        self.dragged.set(None);
        self.down.set(None);
        unsafe {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            ReleaseCapture();
        }
    }
}
thread_local! { static BARS: RefCell<Vec<Rc<Bar>>> = RefCell::default(); }
impl Handler for Bar {
    fn message(&self, h: HWND, m: u32, _: usize, l: isize) -> Option<isize> {
        match m {
            WM_PAINT => self.paint(h),
            WM_ERASEBKGND => return Some(1),
            WM_SIZE => self.layout(),
            WM_MOUSEMOVE if self.dragged.get().is_some() => self.drag(Bar::target().as_ref()),
            WM_MOUSEMOVE => {
                let p = point(l);
                if let Some((i, _)) = self.held.get().filter(|(_, q)| (p.x - q.x).abs().max((p.y - q.y).abs()) > px(h, 4)) {
                    self.held.set(None);
                    self.down.set(None);
                    self.dragged.set(Some(i));
                    self.drag(Bar::target().as_ref());
                    return Some(0);
                }
                let hot = self.hit(point(l));
                if hot != self.hot.replace(hot) {
                    redraw(h);
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    unsafe { TrackMouseEvent(&mut t) };
                }
            }
            WM_MOUSELEAVE => {
                self.hot.set(None);
                self.down.set(None);
                redraw(h);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let i = self.hit(point(l));
                if let Some(k) = self.place(point(l)).filter(|_| !settings::with(|s| s.lock_bars)) {
                    self.held.set(Some((k, point(l))));
                    self.down.set(i);
                    unsafe { SetCapture(h) };
                    redraw(h);
                    return Some(0);
                }
                // Between the buttons, the column is what people drag.
                if i.is_none() && self.upright {
                    let mut p = point(l);
                    unsafe {
                        ClientToScreen(h, &mut p);
                        send(GetParent(h), DRAG_DIVIDER, 0, 0);
                    }
                    return Some(0);
                }
                self.down.set(i);
                redraw(h);
            }
            WM_LBUTTONUP if self.dragged.get().is_some() => {
                // Dropped anywhere else, it stays where it was.
                let (from, to) = (self.dragged.get(), Bar::target());
                let at = to.as_ref().and_then(|t| t.marker.get());
                self.stop_drag();
                if let (Some(from), Some(to), Some(at)) = (from, to, at) {
                    self.move_to(from, &to, at);
                }
            }
            WM_CAPTURECHANGED if self.dragged.get().is_some() => {
                self.dragged.set(None);
                self.drag(None);
            }
            WM_LBUTTONUP => {
                if self.held.take().is_some() {
                    unsafe { ReleaseCapture() };
                }
                let (d, i) = (self.down.take(), self.hit(point(l)));
                redraw(h);
                if let Some(c) = i.filter(|_| d == i).and_then(|i| self.button(i))
                    && (self.state)(&c).0
                {
                    (self.run)(c);
                }
            }
            WM_RBUTTONUP => self.menu(h),
            _ => return None,
        }
        Some(0)
    }
}
/// Sent to the main window when a drag begins between the buttons.
pub const DRAG_DIVIDER: u32 = WM_APP + 20;
