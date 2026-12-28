//! A thin layer over the parts of Win32 that the app uses.
//!
//! Safety: every window belongs to the one interface thread. Handles passed to
//! these functions come from `create` or `open`, and buffers outlive the calls.

pub use windows_sys::Win32::Foundation::*;
pub use windows_sys::Win32::Graphics::Gdi::*;
pub use windows_sys::Win32::UI::Controls::*;
pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
pub use windows_sys::Win32::UI::WindowsAndMessaging::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, SystemParametersInfoForDpi};

pub const SS_NOPREFIX: u32 = 0x80;
pub const SS_EDITCONTROL: u32 = 0x2000;
pub const SS_ENDELLIPSIS: u32 = 0x4000;
pub const SS_PATHELLIPSIS: u32 = 0x8000;

pub fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn from_w(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}
pub fn send(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, m, w, l) }
}
pub fn post(h: HWND, m: u32, w: usize, l: isize) {
    unsafe { PostMessageW(h, m, w, l) };
}

/// Whatever answers the messages of a window.
pub trait Handler {
    /// `None` leaves the message to Windows.
    fn message(&self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize>;
    /// Keys, before the focused control gets them. True when used up.
    fn key(&self, _h: HWND, _m: &MSG) -> bool {
        false
    }
    /// Tab, Return and Escape work as in dialogs.
    fn is_dialog(&self) -> bool {
        true
    }
}
const CLASS: &str = "BifoldWindow";
fn handler(h: HWND) -> Option<Rc<dyn Handler>> {
    let mut name = [0u16; 32];
    unsafe {
        let n = GetClassNameW(h, name.as_mut_ptr(), 32);
        if from_w(&name[..n.max(0) as usize]) != CLASS {
            return None;
        }
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Rc<dyn Handler>;
        p.as_ref().cloned()
    }
}
unsafe extern "system" fn procedure(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        if m == WM_NCCREATE {
            let c = &*(l as *const CREATESTRUCTW);
            SetWindowLongPtrW(h, GWLP_USERDATA, c.lpCreateParams as isize);
        }
        if m == WM_NCDESTROY {
            let p = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *mut Rc<dyn Handler>;
            if !p.is_null() {
                drop(Box::from_raw(p));
            }
            return DefWindowProcW(h, m, w, l);
        }
        // The clone keeps the handler alive should the window close meanwhile.
        match handler(h).and_then(|x| x.message(h, m, w, l)) {
            Some(r) => r,
            None => DefWindowProcW(h, m, w, l),
        }
    }
}
pub fn start() {
    unsafe {
        let c = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES | ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES | ICC_BAR_CLASSES };
        InitCommonControlsEx(&c);
        let name = w(CLASS);
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(procedure);
        wc.hInstance = instance();
        // Each in the size that Windows will show, so that nothing is resized.
        let icon = |x, y| LoadImageW(instance(), std::ptr::without_provenance(1), IMAGE_ICON, GetSystemMetrics(x), GetSystemMetrics(y), LR_SHARED) as HICON;
        wc.hIcon = icon(SM_CXICON, SM_CYICON);
        wc.hIconSm = icon(SM_CXSMICON, SM_CYSMICON);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hbrBackground = (COLOR_BTNFACE + 1) as isize as HBRUSH;
        wc.lpszClassName = name.as_ptr();
        RegisterClassExW(&wc);
    }
}
/// A window of our own. `size` is in points of 1/96 inch.
pub fn open(x: Rc<dyn Handler>, title: &str, style: u32, ex: u32, owner: HWND, size: (i32, i32)) -> HWND {
    let p = Box::into_raw(Box::new(x));
    let (c, t) = (w(CLASS), w(title));
    unsafe {
        let dpi = if owner.is_null() { GetDpiForSystem() } else { GetDpiForWindow(owner) } as i32;
        let (cx, cy) = (size.0 * dpi / 96, size.1 * dpi / 96);
        let (mut x, mut y) = (CW_USEDEFAULT, CW_USEDEFAULT);
        if style & WS_CHILD != 0 {
            (x, y) = (0, 0);
        } else if !owner.is_null() {
            // In the middle of the owner, but on the screen
            let o = window_rect(owner);
            let area = work_area(owner);
            x = ((o.left + o.right - cx) / 2).clamp(area.left, (area.right - cx).max(area.left));
            y = ((o.top + o.bottom - cy) / 2).clamp(area.top, (area.bottom - cy).max(area.top));
        }
        CreateWindowExW(ex, c.as_ptr(), t.as_ptr(), style | WS_CLIPCHILDREN, x, y, cx, cy, owner, null_mut(), instance(), p.cast())
    }
}
/// A control inside a window.
pub fn create(class: &str, text: &str, style: u32, ex: u32, parent: HWND, id: usize) -> HWND {
    let (c, t) = (w(class), w(text));
    let h = unsafe { CreateWindowExW(ex, c.as_ptr(), t.as_ptr(), style | WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, parent, id as HMENU, instance(), null()) };
    send(h, WM_SETFONT, font(h, false) as usize, 1);
    h
}

pub fn text(h: HWND) -> String {
    unsafe {
        let mut b = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
        String::from_utf16_lossy(&b[..n as usize])
    }
}
pub fn set_text(h: HWND, s: &str) {
    if text(h) != s {
        unsafe { SetWindowTextW(h, w(s).as_ptr()) };
    }
}
pub fn place(h: HWND, x: i32, y: i32, cx: i32, cy: i32) {
    unsafe { SetWindowPos(h, null_mut(), x, y, cx.max(0), cy.max(0), SWP_NOZORDER | SWP_NOACTIVATE) };
}
pub fn show(h: HWND, on: bool) {
    unsafe { ShowWindow(h, if on { SW_SHOW } else { SW_HIDE }) };
}
pub fn enable(h: HWND, on: bool) {
    unsafe { EnableWindow(h, on as i32) };
}
pub fn focus(h: HWND) {
    unsafe { SetFocus(h) };
}
pub fn redraw(h: HWND) {
    unsafe { InvalidateRect(h, null(), 1) };
}
pub fn client(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetClientRect(h, &mut r) };
    r
}
pub fn window_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) };
    r
}
pub fn work_area(h: HWND) -> RECT {
    unsafe {
        let mut m: MONITORINFO = std::mem::zeroed();
        m.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m);
        m.rcWork
    }
}
/// Points of 1/96 inch in pixels of the window's screen.
pub fn px(h: HWND, v: i32) -> i32 {
    v * unsafe { GetDpiForWindow(h) }.max(96) as i32 / 96
}
pub fn point(l: isize) -> POINT {
    POINT { x: (l & 0xffff) as i16 as i32, y: (l >> 16 & 0xffff) as i16 as i32 }
}
pub fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) };
    p
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k as i32) < 0 }
}
pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

thread_local! { static FONTS: RefCell<HashMap<(u32, u8), isize>> = RefCell::default(); }
thread_local! { static OWN: RefCell<(String, Option<u32>)> = const { RefCell::new((String::new(), None)) }; }
/// The person's choice for lists and for text: a family and points.
pub fn choose_font(family: &str, points: Option<u32>) {
    OWN.set((family.into(), points));
    // Windows that are still open may use the old ones, so those stay.
    FONTS.with_borrow_mut(|f| f.retain(|k, _| k.1 == 0 || k.1 == 2));
}
pub fn list_font(h: HWND) -> HFONT {
    a_font(h, 3)
}
/// Names of all fonts that can write, without the ones turned for vertical text
pub fn families(h: HWND) -> Vec<String> {
    unsafe extern "system" fn each(f: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, to: LPARAM) -> i32 {
        // SAFETY: Windows gives a font, and `to` is the list below.
        unsafe { (*(to as *mut Vec<String>)).push(from_w(&(*f).lfFaceName)) };
        1
    }
    let mut v: Vec<String> = vec![];
    unsafe {
        let dc = GetDC(h);
        let mut l: LOGFONTW = std::mem::zeroed();
        l.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &l, Some(each), &raw mut v as isize, 0);
        ReleaseDC(h, dc);
    }
    v.retain(|n| !n.starts_with('@'));
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    v
}
/// Text and background for a control that asks for them
pub fn paper(dc: HDC, ink: [u8; 3], back: [u8; 3]) -> isize {
    let back = rgb(back[0], back[1], back[2]);
    unsafe {
        SetTextColor(dc, rgb(ink[0], ink[1], ink[2]));
        SetBkColor(dc, back);
        SetDCBrushColor(dc, back);
        GetStockObject(DC_BRUSH) as isize
    }
}
/// The system's own text font, or one with letters of equal width.
pub fn font(h: HWND, fixed: bool) -> HFONT {
    a_font(h, fixed as u8)
}
/// The same with heavier letters
pub fn heavy(h: HWND) -> HFONT {
    a_font(h, 2)
}
fn a_font(h: HWND, kind: u8) -> HFONT {
    let dpi = unsafe { GetDpiForWindow(h) }.max(96);
    FONTS.with_borrow_mut(|f| {
        *f.entry((dpi, kind)).or_insert_with(|| unsafe {
            let mut m: NONCLIENTMETRICSW = std::mem::zeroed();
            m.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
            SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, m.cbSize, (&raw mut m).cast(), 0, dpi);
            let mut l = m.lfMessageFont;
            if kind == 2 {
                l.lfWeight = FW_SEMIBOLD as i32;
            }
            let (family, points) = OWN.with_borrow(Clone::clone);
            let family = match kind { 1 => "Consolas", 3 => &family, _ => "" };
            if !family.is_empty() {
                l.lfFaceName = [0; 32];
                for (a, b) in l.lfFaceName.iter_mut().take(31).zip(family.encode_utf16()) {
                    *a = b;
                }
            }
            if kind == 1 {
                l.lfHeight = -(13 * dpi as i32 / 96);
            }
            if let Some(n) = points.filter(|_| kind == 1 || kind == 3) {
                l.lfHeight = -((n * dpi + 36) as i32 / 72);
            }
            CreateFontIndirectW(&l) as isize
        }) as HFONT
    })
}
pub fn refont(h: HWND) {
    unsafe extern "system" fn each(c: HWND, _: LPARAM) -> i32 {
        send(c, WM_SETFONT, font(c, false) as usize, 1);
        1
    }
    unsafe { EnumChildWindows(h, Some(each), 0) };
}
/// Height that a text needs at a width.
pub fn text_height(h: HWND, s: &str, width: i32) -> i32 {
    if s.is_empty() {
        return 0;
    }
    unsafe {
        let dc = GetDC(h);
        let old = SelectObject(dc, font(h, false) as HGDIOBJ);
        let mut r = RECT { left: 0, top: 0, right: width, bottom: 0 };
        DrawTextW(dc, w(s).as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        r.bottom
    }
}
pub fn text_width(h: HWND, s: &str) -> i32 {
    unsafe {
        let dc = GetDC(h);
        let old = SelectObject(dc, font(h, false) as HGDIOBJ);
        let (t, mut z) = (w(s), SIZE::default());
        GetTextExtentPoint32W(dc, t.as_ptr(), t.len() as i32 - 1, &mut z);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        z.cx
    }
}

/// Handle one message. False when the program should end.
pub fn step() -> bool {
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        if GetMessageW(&mut m, null_mut(), 0, 0) <= 0 {
            PostQuitMessage(m.wParam as i32);
            return false;
        }
        dispatch(&m);
        true
    }
}
/// Handle what is waiting, without waiting for more.
pub fn pump() {
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
            dispatch(&m);
        }
    }
}
fn dispatch(m: &MSG) {
    unsafe {
        let root = GetAncestor(m.hwnd, GA_ROOT);
        if let Some(x) = handler(root)
            && ((WM_KEYFIRST..=WM_KEYLAST).contains(&m.message) && x.key(root, m) || x.is_dialog() && IsDialogMessageW(root, m) != 0)
        {
            return;
        }
        TranslateMessage(m);
        DispatchMessageW(m);
    }
}

/// A menu that appears at a point on the screen. Gives the chosen position.
/// Entries: text, enabled, ticked; an empty text is a line.
pub fn popup(h: HWND, items: &[(String, bool, bool)], at: POINT) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, (t, on, tick)) in items.iter().enumerate() {
            let flags = if t.is_empty() { MF_SEPARATOR } else { MF_STRING | if *on { 0 } else { MF_GRAYED } | if *tick { MF_CHECKED } else { 0 } };
            AppendMenuW(m, flags, i + 1, w(&t.replace('&', "&&")).as_ptr());
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, 0, h, null());
        DestroyMenu(m);
        (r as usize).checked_sub(1)
    }
}
pub fn style(h: HWND, theme: &str) {
    unsafe { SetWindowTheme(h, w(theme).as_ptr(), null()) };
}

// ---------------------------------------------------------------- lists

pub fn add_column(list: HWND, at: usize, title: &str, width: i32, right: bool) {
    let mut t = w(title);
    let mut c: LVCOLUMNW = unsafe { std::mem::zeroed() };
    c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT;
    c.fmt = if right { LVCFMT_RIGHT } else { LVCFMT_LEFT };
    c.cx = px(list, width);
    c.pszText = t.as_mut_ptr();
    send(list, LVM_INSERTCOLUMNW, at, &raw const c as isize);
}
/// Give a list the text it asks for.
pub fn fill(item: &mut LVITEMW, s: &str) {
    if item.cchTextMax > 0 && !item.pszText.is_null() {
        let n = item.cchTextMax as usize - 1;
        let t: Vec<u16> = s.encode_utf16().take(n).chain([0]).collect();
        unsafe { std::ptr::copy_nonoverlapping(t.as_ptr(), item.pszText, t.len()) };
    }
}
pub fn set_state(list: HWND, row: isize, state: u32, mask: u32) {
    let mut i: LVITEMW = unsafe { std::mem::zeroed() };
    (i.state, i.stateMask) = (state, mask);
    send(list, LVM_SETITEMSTATE, row as usize, &raw const i as isize);
}
pub fn next_item(list: HWND, after: isize, flags: u32) -> Option<usize> {
    usize::try_from(send(list, LVM_GETNEXTITEM, after as usize, flags as isize)).ok()
}
