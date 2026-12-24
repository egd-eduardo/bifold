//! Small icon buttons with explanations: a row at the top of the window, or a
//! column between the panels. A right-click changes which ones are there.

use crate::command::{ALL, CENTRE, Command, TOOLBAR};
use crate::settings;
use crate::win::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Read;
use std::ptr::null_mut;
use std::rc::Rc;

const SIZES: [i32; 6] = [16, 20, 24, 32, 40, 48];
thread_local! { static PICTURES: (Vec<u8>, HashMap<&'static str, usize>) = {
    let mut v = vec![];
    flate2::read::ZlibDecoder::new(&include_bytes!("../assets/icons.bin")[..]).read_to_end(&mut v).expect("the pictures are part of the program");
    (v, include_str!("../assets/icons.txt").lines().enumerate().map(|(i, n)| (n, i)).collect())
}; }
/// Draw a command's picture, `size` pixels wide.
fn picture(dc: HDC, name: &str, x: i32, y: i32, size: i32, alpha: u8) {
    PICTURES.with(|(data, names)| {
        let Some(&at) = names.get(name) else { return };
        let k = SIZES.iter().position(|s| *s >= size).unwrap_or(SIZES.len() - 1);
        let skip: usize = SIZES[..k].iter().map(|s| (s * s * 4) as usize * names.len()).sum();
        let s = SIZES[k];
        let one = (s * s * 4) as usize;
        let pixels = &data[skip + at * one..][..one];
        unsafe {
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: s, biHeight: -s, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let b = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if b.is_null() {
                return;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), one);
            let m = CreateCompatibleDC(dc);
            let old = SelectObject(m, b as HGDIOBJ);
            AlphaBlend(dc, x, y, size, size, m, 0, 0, s, s, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 });
            SelectObject(m, old);
            DeleteDC(m);
            DeleteObject(b as HGDIOBJ);
        }
    })
}

pub struct Bar {
    pub window: Cell<HWND>,
    upright: bool,
    tips: Cell<HWND>,
    /// Buttons with their places; `None` is a line.
    items: RefCell<Vec<(Option<Command>, RECT)>>,
    hot: Cell<Option<usize>>,
    down: Cell<Option<usize>>,
    run: Box<dyn Fn(Command)>,
    state: Box<dyn Fn(Command) -> (bool, bool)>,
}
impl Bar {
    /// `state` says whether a command can be used, and whether it is on.
    pub fn new(parent: HWND, upright: bool, run: impl Fn(Command) + 'static, state: impl Fn(Command) -> (bool, bool) + 'static) -> Rc<Bar> {
        let b = Rc::new(Bar { window: Cell::new(null_mut()), upright, tips: Cell::new(null_mut()), items: RefCell::default(), hot: Cell::new(None), down: Cell::new(None), run: Box::new(run), state: Box::new(state) });
        let h = open(b.clone(), "", WS_CHILD | WS_VISIBLE, 0, parent, (10, 10));
        b.window.set(h);
        unsafe {
            let class = w("tooltips_class32");
            let t = CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), std::ptr::null(), WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, 0, 0, 0, 0, h, null_mut(), instance(), std::ptr::null());
            send(t, TTM_SETMAXTIPWIDTH, 0, px(h, 340) as isize);
            b.tips.set(t);
        }
        b
    }
    pub fn thickness(h: HWND) -> i32 {
        px(h, 32)
    }
    pub fn commands(&self) -> Vec<Command> {
        self.items.borrow().iter().filter_map(|i| i.0).collect()
    }
    pub fn tip(&self, c: Command) -> String {
        settings::with(|s| c.tip(&s.shortcuts))
    }
    fn saved(&self) -> Vec<String> {
        settings::with(|s| if self.upright { s.centre.clone() } else { s.toolbar.clone() })
    }
    fn save(&self, v: Vec<String>) {
        settings::update(|s| if self.upright { s.centre = v } else { s.toolbar = v });
        self.layout();
    }
    pub fn layout(&self) {
        let h = self.window.get();
        let r = client(h);
        let (size, gap, room) = (px(h, 28), px(h, 9), if self.upright { r.bottom } else { r.right });
        let list: Vec<_> = self.saved().iter().filter_map(|n| if n == "|" { Some(None) } else { Command::named(n).map(Some) }).collect();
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
            if let Some(c) = c {
                let mut text = w(&self.tip(c));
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
    fn command(&self, i: usize) -> Option<Command> {
        self.items.borrow().get(i).and_then(|x| x.0)
    }
    pub fn click(&self, c: Command) {
        if self.commands().contains(&c) && (self.state)(c).0 {
            (self.run)(c);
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
                let (can, on) = (self.state)(*c);
                let hot = can && self.hot.get() == Some(i);
                if hot || on {
                    let e = px(h, 1);
                    let q = RECT { left: q.left + e, top: q.top + e, right: q.right - e, bottom: q.bottom - e };
                    let fill = CreateSolidBrush(if hot && self.down.get() == Some(i) { rgb(190, 214, 240) } else { rgb(214, 230, 247) });
                    FillRect(dc, &q, fill);
                    DeleteObject(fill as HGDIOBJ);
                }
                let n = px(h, 20);
                picture(dc, c.name(), q.left + (q.right - q.left - n) / 2, q.top + (q.bottom - q.top - n) / 2, n, if can { 255 } else { 80 });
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
        let at = self.hit(p).and_then(|i| self.command(i));
        let now = self.saved();
        let more: Vec<_> = ALL.iter().filter(|c| PICTURES.with(|x| x.1.contains_key(c.name())) && !now.iter().any(|n| n == c.name())).collect();
        let mut m = vec![];
        if let Some(c) = at {
            m.push((format!("Remove “{}”", c.title().trim_end_matches('…')), true, false));
        }
        m.push(("Add Button…".into(), !more.is_empty(), false));
        m.push(("Use Standard Buttons".into(), true, false));
        m.push((if self.upright { "Hide Centre Buttons" } else { "Hide Toolbar" }.into(), true, false));
        let Some(i) = popup(h, &m, cursor()) else { return };
        match (i + at.is_none() as usize, at) {
            (0, Some(c)) => self.save(now.into_iter().filter(|n| n != c.name()).collect()),
            (1, _) => {
                let names: Vec<_> = more.iter().map(|c| (c.title().trim_end_matches('…').to_string(), true, false)).collect();
                let Some(k) = popup(h, &names, cursor()) else { return };
                let mut v = now;
                let place = at.and_then(|c| v.iter().position(|n| n == c.name())).map_or(v.len(), |i| i + 1);
                v.insert(place, more[k].name().into());
                self.save(v);
            }
            (2, _) => self.save(if self.upright { CENTRE } else { TOOLBAR }.iter().map(|s| s.to_string()).collect()),
            _ => (self.run)(if self.upright { Command::ToggleCentre } else { Command::ToggleToolbar }),
        }
    }
}
impl Handler for Bar {
    fn message(&self, h: HWND, m: u32, _: usize, l: isize) -> Option<isize> {
        match m {
            WM_PAINT => self.paint(h),
            WM_ERASEBKGND => return Some(1),
            WM_SIZE => self.layout(),
            WM_MOUSEMOVE => {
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
            WM_LBUTTONUP => {
                let (d, i) = (self.down.take(), self.hit(point(l)));
                redraw(h);
                if let Some(c) = i.filter(|_| d == i).and_then(|i| self.command(i))
                    && (self.state)(c).0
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
