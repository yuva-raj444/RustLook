// Keep native scrolling and selection. Clip the system tracks out of the
// window region and draw slim, draggable thumbs in the parent instead.
use super::*;
use windows::Win32::{
    Foundation::{LRESULT, POINT},
    UI::{
        Controls::{RichEdit::EM_SETSCROLLPOS, EM_LINESCROLL},
        HiDpi::GetSystemMetricsForDpi,
        Input::KeyboardAndMouse::SetCapture,
        Shell::{DefSubclassProc, SetWindowSubclass},
    },
};
pub const UPDATE: u32 = WM_APP + 67;
unsafe extern "system" fn child(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    parent: usize,
) -> LRESULT {
    let ret = DefSubclassProc(h, m, w, l);
    if matches!(
        m,
        WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL
            | WM_VSCROLL
            | WM_HSCROLL
            | WM_KEYDOWN
            | EM_LINESCROLL
            | WM_LBUTTONUP
            | EM_SETSCROLLPOS
    ) || (m == WM_MOUSEMOVE && w.0 & 1 != 0)
    {
        let _ = PostMessageW(Some(HWND(parent as *mut _)), UPDATE, WPARAM(0), LPARAM(0));
    }
    ret
}
pub unsafe fn place(h: HWND, parent: HWND, r: RECT, code: bool) {
    let d = GetDpiForWindow(parent).max(96);
    let side = bar::px(d as i32, 10);
    let w = (r.right - r.left - side).max(1);
    let b = (r.bottom - r.top - if code { side } else { 0 }).max(1);
    let width = w + GetSystemMetricsForDpi(SM_CXVSCROLL, d);
    let height = b + if code {
        GetSystemMetricsForDpi(SM_CYHSCROLL, d)
    } else {
        0
    };
    let _ = SetWindowSubclass(h, Some(child), 1, parent.0 as usize);
    let region = CreateRectRgn(0, 0, w, b);
    if SetWindowRgn(h, Some(region), false) == 0 {
        let _ = DeleteObject(region.into());
    }
    let _ = MoveWindow(h, r.left, r.top, width, height, true);
}
#[derive(Clone, Copy)]
pub struct Scroll {
    h: HWND,
    vertical: bool,
    track: RECT,
    start: i32,
    len: i32,
    travel: i32,
    limit: i64,
    base: i32,
    grab: i32,
}
impl Scroll {
    fn axis(self, x: i32, y: i32) -> i32 {
        if self.vertical {
            y - self.track.top
        } else {
            x - self.track.left
        }
    }
    unsafe fn update(self, x: i32, y: i32, code: bool) {
        let offset = (self.axis(x, y) - self.grab).clamp(0, self.travel) as i64;
        let to = (self.base as i64
            + (offset * self.limit + self.travel as i64 / 2) / self.travel as i64)
            as i32;
        if !code {
            let point = POINT { x: 0, y: to };
            SendMessageW(
                self.h,
                EM_SETSCROLLPOS,
                None,
                Some(LPARAM((&point as *const POINT) as isize)),
            );
        } else if self.vertical {
            let now = SendMessageW(
                self.h,
                windows::Win32::UI::Controls::EM_GETFIRSTVISIBLELINE,
                None,
                None,
            )
            .0;
            SendMessageW(self.h, EM_LINESCROLL, None, Some(LPARAM(to as isize - now)));
        } else {
            SendMessageW(
                self.h,
                WM_HSCROLL,
                Some(WPARAM(
                    ((to.min(65535) as usize) << 16) | SB_THUMBPOSITION.0 as usize,
                )),
                None,
            );
        }
    }
}
impl Preview {
    pub(super) fn panes(&self) -> (RECT, RECT) {
        let r = self.body();
        let mut a = r;
        let mut b = r;
        if self.mode == Action::Split && matches!(self.content, Content::Reader(_)) {
            let gap = bar::px(self.dpi(), 12);
            a.right = r.left + (r.right - r.left - gap).max(2) / 2;
            b.left = a.right + gap;
        }
        (a, b)
    }
    unsafe fn bars(&self, mut emit: impl FnMut(Scroll)) {
        let (a, b) = self.panes();
        let d = self.dpi();
        let side = bar::px(d, 10);
        let mut add = |h: HWND, r: RECT, vertical: bool| {
            let mut s = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                ..Default::default()
            };
            if GetScrollInfo(h, if vertical { SB_VERT } else { SB_HORZ }, &mut s).is_err() {
                return;
            }
            let span = if vertical {
                r.bottom - r.top - side
            } else {
                r.right - r.left - side
            };
            let range = s.nMax as i64 - s.nMin as i64 + 1;
            let page = i64::from(s.nPage.max(1));
            if let Some((start, len)) = crate::geometry::thumb(
                span,
                bar::px(d, 22),
                range,
                page,
                s.nPos as i64 - s.nMin as i64,
            ) {
                let track = if vertical {
                    bar::rect(r.right - side, r.top, side, span)
                } else {
                    bar::rect(r.left, r.bottom - side, span, side)
                };
                emit(Scroll {
                    h,
                    vertical,
                    track,
                    start,
                    len,
                    travel: span - len,
                    limit: range - page,
                    base: s.nMin,
                    grab: 0,
                });
            }
        };
        if matches!(self.content, Content::Text)
            || matches!(self.content, Content::Reader(_)) && self.mode != Action::Read
        {
            add(self.edit, a, true);
            add(self.edit, a, false);
        }
        if let Content::Reader(r) = &self.content {
            if self.mode != Action::Code {
                add(r.0, b, true)
            }
        }
    }
    pub unsafe fn refresh_bars(&self) {
        self.bars(|s| {
            let _ = InvalidateRect(Some(self.window), Some(&s.track), false);
        });
    }
    pub(super) unsafe fn paint_bars(&self, dc: HDC) {
        let pad = bar::px(self.dpi(), 3);
        self.bars(|s| {
            let mut r = s.track;
            if s.vertical {
                r.top += s.start;
                r.bottom = r.top + s.len;
                r.left += pad;
                r.right -= pad
            } else {
                r.left += s.start;
                r.right = r.left + s.len;
                r.top += pad;
                r.bottom -= pad
            }
            bar::fill(dc, r, if bar::light() { 0x8c96a4 } else { 0x737e8c }, pad);
        })
    }
    pub unsafe fn begin_scroll(&mut self, x: i32, y: i32) -> bool {
        let mut hit = None;
        self.bars(|mut s| {
            if bar::inside(s.track, x, y) {
                let at = s.axis(x, y) - s.start;
                s.grab = if (0..s.len).contains(&at) {
                    at
                } else {
                    s.len / 2
                };
                hit = Some(s);
            }
        });
        if let Some(s) = hit {
            self.scrolling = hit;
            SetCapture(self.window);
            if s.axis(x, y) - s.start != s.grab {
                self.drag_scroll(x, y);
            }
            return true;
        }
        false
    }
    pub unsafe fn drag_scroll(&self, x: i32, y: i32) -> bool {
        if let Some(s) = self.scrolling {
            s.update(x, y, s.h == self.edit);
            self.refresh_bars();
            true
        } else {
            false
        }
    }
}
