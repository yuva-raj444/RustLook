//! One geometry function feeds both paint and pointer hit testing.
use super::*;
use windows::Win32::{Foundation::COLORREF, Graphics::Dwm::*};
pub const BASE: u32 = 0x17191f;
pub const INK: u32 = 0xe8ecf2;
pub const CODE: u32 = 0x111419;
const ACCENT: u32 = 0x88e6c6;
const MUTED: u32 = 0x9ca6b7;
pub fn rgb(v: u32) -> COLORREF {
    let v = if light() {
        match v {
            BASE => 0xf3f5f8,
            INK => 0x18202c,
            CODE => 0xffffff,
            ACCENT => 0x026855,
            MUTED => 0x526073,
            0x243e39 => 0xd5efe7,
            0x404853 => 0xd6dce6,
            0x262a32 => 0xe4e9ef,
            0x3c424e => 0xc2c8d2,
            _ => v,
        }
    } else {
        v
    };
    COLORREF(v.swap_bytes() >> 8)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Read,
    Code,
    Split,
    Pin,
    Less,
    Fit,
    More,
    Back,
    Next,
    Play,
    Help,
    Close,
    Percent,
}
pub fn px(dpi: i32, n: i32) -> i32 {
    (dpi * n + 48) / 96
}
pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub fn inside(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
pub unsafe fn theme(window: HWND) {
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, (!light()) as u32),
        (DWMWA_CAPTION_COLOR, rgb(BASE).0),
        (DWMWA_TEXT_COLOR, rgb(INK).0),
        (DWMWA_BORDER_COLOR, rgb(0x3c424e).0),
        (DWMWA_WINDOW_CORNER_PREFERENCE, 2),
    ] {
        let _ = DwmSetWindowAttribute(window, attr, (&value as *const u32).cast(), 4);
    }
}
pub unsafe fn fill(dc: HDC, r: RECT, color: u32, radius: i32) {
    let b = HBRUSH(GetStockObject(DC_BRUSH).0);
    SetDCBrushColor(dc, rgb(color));
    if radius == 0 {
        FillRect(dc, &r, b);
    } else {
        let region = CreateRoundRectRgn(
            r.left,
            r.top,
            r.right + 1,
            r.bottom + 1,
            radius * 2,
            radius * 2,
        );
        let _ = FillRgn(dc, region, b);
        let _ = DeleteObject(region.into());
    }
}
pub unsafe fn label(dc: HDC, r: RECT, s: &str, color: u32, height: i32, center: bool) {
    draw(dc, r, s, color, height, center, 400);
}
unsafe fn title(dc: HDC, r: RECT, s: &str, color: u32, height: i32, center: bool) -> i32 {
    draw(dc, r, s, color, height, center, 600)
}
unsafe fn draw(
    dc: HDC,
    mut r: RECT,
    s: &str,
    color: u32,
    height: i32,
    center: bool,
    weight: i32,
) -> i32 {
    let font = CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        0,
        w!("Segoe UI"),
    );
    let old = SelectObject(dc, font.into());
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, rgb(color));
    let mut t: Vec<u16> = s.encode_utf16().collect();
    let flags = DT_SINGLELINE
        | DT_VCENTER
        | DT_NOPREFIX
        | DT_END_ELLIPSIS
        | if center { DT_CENTER } else { DT_LEFT };
    let mut size = windows::Win32::Foundation::SIZE::default();
    if weight == 600 {
        let _ = GetTextExtentPoint32W(dc, &t, &mut size);
    }
    DrawTextW(dc, &mut t, &mut r, flags);
    SelectObject(dc, old);
    let _ = DeleteObject(font.into());
    size.cx.min(r.right - r.left)
}
impl Preview {
    pub(super) fn dpi(&self) -> i32 {
        unsafe { GetDpiForWindow(self.window).max(96) as i32 }
    }
    pub(super) fn body(&self) -> RECT {
        let mut r = self.client();
        r.top = px(self.dpi(), 40);
        r.bottom = r.bottom.max(r.top + 1);
        r.right = r.right.max(1);
        r
    }
    pub fn toolbar_height(&self) -> i32 {
        self.body().top
    }
    pub(super) fn pill(&self) -> RECT {
        let r = self.client();
        let (x, y, w, h) =
            crate::geometry::pill(r.right, r.bottom, self.dpi(), self.pages().is_some());
        rect(x, y, w, h)
    }
    fn buttons(&self) -> Vec<(Action, RECT, &'static str, bool)> {
        use Action::*;
        let d = self.dpi();
        let p = |n| px(d, n);
        let width = self.client().right;
        let mut right = width;
        let mut buttons = Vec::with_capacity(9);
        let mut push = |act, w, name, active| {
            right -= p(w);
            buttons.push((act, rect(right, 0, p(w), p(40)), name, active));
        };
        let icon = if width < p(500) { 34 } else { 48 };
        push(Close, icon, "×", false);
        push(Help, icon, "?", false);
        push(Pin, icon, "", self.pinned);
        match &self.content {
            Content::Reader(_) => {
                let w = if width < p(500) { 48 } else { 62 };
                push(Split, w, "Split", self.mode == Split);
                push(Code, w, "Code", self.mode == Code);
                push(Read, w, "Reader", self.mode == Read);
            }
            Content::Media(m) => push(Play, 60, if m.paused() { "Play" } else { "Pause" }, false),
            _ => {}
        }
        if self.graphic() {
            let r = self.pill();
            let mut left = r.left;
            let mut add = |act, w, s| {
                buttons.push((act, rect(left, r.top, p(w), r.bottom - r.top), s, false));
                left += p(w);
            };
            if self.pages().is_some() {
                add(Back, 42, "‹");
                add(Next, 42, "›");
            }
            add(Less, 52, "−");
            add(Percent, 64, "");
            add(More, 52, "+");
            add(Fit, 52, "Fit");
        }
        buttons
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Action> {
        if y >= self.toolbar_height() && !(self.graphic() && inside(self.pill(), x, y)) {
            return None;
        }
        self.buttons()
            .into_iter()
            .find(|b| inside(b.1, x, y))
            .map(|b| b.0)
    }
    pub unsafe fn chrome(&self, dc: HDC) {
        use Action::*;
        let d = self.dpi();
        let p = |n| px(d, n);
        let h = p(40);
        let buttons = self.buttons();
        let end = buttons
            .iter()
            .filter(|b| b.1.top == 0)
            .map(|b| b.1.left)
            .min()
            .unwrap_or(self.client().right);
        let space = (end - p(22)).max(1);
        let mut detail = match &self.content {
            Content::Picture(pic) => format!("{} · {} × {}", self.kind, pic.width, pic.height),
            Content::Pdf { pages, .. } => format!("PDF · {} / {}", self.page + 1, pages),
            Content::Text => format!("{} · {} lines", self.kind, self.lines),
            _ => self.kind.clone(),
        };
        if self.loading {
            detail = "Rendering…".into();
        }
        let title_width = if space < p(200) { space } else { space - p(96) };
        let used = title(
            dc,
            rect(p(12), 0, title_width, h),
            &self.filename,
            INK,
            p(14),
            false,
        );
        let x = used + p(22);
        if end - x > p(38) {
            label(
                dc,
                rect(x, 0, end - x - p(4), h),
                &detail,
                MUTED,
                p(12),
                false,
            );
        }
        if self.loading {
            let w = self.client().right;
            let len = (w / 5).max(1);
            let x = ((self.phase as i32) * (w + len) / 30) - len;
            fill(dc, rect(x, h - p(2), len, p(2)), ACCENT, 0);
            if matches!(self.content, Content::Empty) {
                label(
                    dc,
                    rect(0, self.client().bottom / 2, w, p(32)),
                    "Rendering preview…",
                    MUTED,
                    p(14),
                    true,
                );
            }
        }
        if self.graphic() && RectVisible(dc, &self.pill()).as_bool() {
            glass(dc, self.pill(), d);
        }
        for (a, r, name, active) in buttons {
            let hovered = self.hover == Some(a);
            let mid = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            if active || hovered {
                let bg = if a == Close {
                    0xc9434a
                } else if active {
                    0x243e39
                } else {
                    0x404853
                };
                let pad = p(4);
                fill(
                    dc,
                    rect(
                        r.left + pad,
                        r.top + pad,
                        r.right - r.left - 2 * pad,
                        r.bottom - r.top - 2 * pad,
                    ),
                    bg,
                    if r.top == 0 { p(7) } else { p(16) },
                );
            }
            let color = if active {
                ACCENT
            } else if hovered && a == Close {
                0xffffff
            } else {
                INK
            };
            match a {
                Pin | Close | More | Less => {
                    let pen = CreatePen(PS_SOLID, p(1).max(1), rgb(color));
                    let old = SelectObject(dc, pen.into());
                    let line = |points: &[(i32, i32)]| {
                        let mut iter = points.iter();
                        if let Some(&(x, y)) = iter.next() {
                            let _ =
                                MoveToEx(dc, mid + p(x + 10) - p(10), cy + p(y + 10) - p(10), None);
                        }
                        for &(x, y) in iter {
                            let _ = LineTo(dc, mid + p(x + 10) - p(10), cy + p(y + 10) - p(10));
                        }
                    };
                    match a {
                        Pin => {
                            line(&[
                                (-3, -6),
                                (3, -6),
                                (2, -1),
                                (5, 2),
                                (-5, 2),
                                (-2, -1),
                                (-3, -6),
                            ]);
                            line(&[(0, 2), (0, 7)]);
                        }
                        Close => {
                            line(&[(-5, -5), (5, 5)]);
                            line(&[(-5, 5), (5, -5)]);
                        }
                        _ => {
                            line(&[(-5, 0), (5, 0)]);
                            if a == More {
                                line(&[(0, -5), (0, 5)]);
                            }
                        }
                    }
                    SelectObject(dc, old);
                    let _ = DeleteObject(pen.into());
                }
                Percent => label(
                    dc,
                    r,
                    &format!("{:.0}%", self.zoom * 100.),
                    color,
                    p(14),
                    true,
                ),
                _ => label(
                    dc,
                    r,
                    name,
                    color,
                    p(match a {
                        Help => 16,
                        Back | Next => 22,
                        Read | Code | Split if r.right - r.left < p(50) => 11,
                        _ => 13,
                    }),
                    true,
                ),
            }
        }
    }
}
// Blend one solid pixel through a rounded clip so the original image shows
// through. No full-window layered surface or desktop capture is involved.
unsafe fn glass(dc: HDC, r: RECT, d: i32) {
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    let shape = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, h, h);
    let state = SaveDC(dc);
    ExtSelectClipRgn(dc, Some(shape), RGN_AND);
    let mem = CreateCompatibleDC(Some(dc));
    let bitmap = CreateCompatibleBitmap(dc, 1, 1);
    let old = SelectObject(mem, bitmap.into());
    fill(mem, rect(0, 0, 1, 1), BASE, 0);
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 214,
        AlphaFormat: 0,
    };
    if !AlphaBlend(dc, r.left, r.top, w, h, mem, 0, 0, 1, 1, blend).as_bool() {
        fill(dc, r, BASE, 0);
    }
    SelectObject(mem, old);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(mem);
    let _ = RestoreDC(dc, state);
    SetDCBrushColor(dc, rgb(0x3c424e));
    let edge = px(d, 1).max(1);
    let _ = FrameRgn(dc, shape, HBRUSH(GetStockObject(DC_BRUSH).0), edge, edge);
    let _ = DeleteObject(shape.into());
}
use std::cell::Cell;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::*;
thread_local! {
 static LIGHT:Cell<bool>=const{Cell::new(false)};
 static MODE:Cell<u32>=const{Cell::new(2)};
}
pub const SYSTEM: u32 = 0x1a00;
pub const DARK: u32 = SYSTEM + 32;
const KEY: PCWSTR = w!(r"Software\RustLook");
unsafe fn read(key: PCWSTR, name: PCWSTR, default: u32) -> u32 {
    let mut v = 0u32;
    if RegGetValueW(
        HKEY_CURRENT_USER,
        key,
        name,
        RRF_RT_REG_DWORD,
        None,
        Some((&mut v as *mut u32).cast()),
        Some(&mut 4u32),
    )
    .is_ok()
    {
        v
    } else {
        default
    }
}
pub fn light() -> bool {
    LIGHT.get()
}
pub unsafe fn install(window: HWND) {
    let mode = read(KEY, w!("Theme"), 2).min(2);
    MODE.set(mode);
    let menu = GetSystemMenu(window, false);
    if let Ok(sub) = CreatePopupMenu() {
        for (i, name) in [w!("System default"), w!("Light"), w!("Dark")]
            .into_iter()
            .enumerate()
        {
            let _ = AppendMenuW(sub, MF_STRING, SYSTEM as usize + i * 16, name);
        }
        let _ = InsertMenuW(
            menu,
            0,
            MF_BYPOSITION | MF_POPUP,
            sub.0 as usize,
            w!("Theme"),
        );
        let _ = InsertMenuW(menu, 1, MF_BYPOSITION | MF_SEPARATOR, 0, PCWSTR::null());
    }
    apply(window, None);
}
pub unsafe fn apply(window: HWND, id: Option<u32>) {
    if let Some(cmd) = id {
        let mode = (cmd - SYSTEM) / 16;
        MODE.set(mode);
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            w!("Theme"),
            REG_DWORD.0,
            Some((&mode as *const u32).cast()),
            4,
        );
    }
    let mode = MODE.get();
    LIGHT.set(
        mode == 1
            || (mode == 0
                && read(
                    w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
                    w!("AppsUseLightTheme"),
                    1,
                ) != 0),
    );
    let sub = GetSubMenu(GetSystemMenu(window, false), 0);
    let _ = CheckMenuRadioItem(sub, SYSTEM, DARK, SYSTEM + mode * 16, MF_BYCOMMAND.0);
    theme(window);
}

#[test]
fn translucent_surface_keeps_image_and_round_corners() {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, 300, 90);
        let old = SelectObject(dc, bmp.into());
        let r = rect(40, 20, 220, 44);
        let sample = |c| {
            fill(dc, rect(0, 0, 300, 90), c, 0);
            glass(dc, r, 96);
            assert_eq!(GetPixel(dc, 40, 20), rgb(c));
            GetPixel(dc, 150, 42).0 & 255
        };
        let black = sample(0);
        let white = sample(0xffffff);
        assert!(white > black + 30 && white < black + 55);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
}
