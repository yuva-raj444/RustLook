//! The hidden-until-needed preview window and the message loop.
use crate::{
    hook::{self, MAIN_WINDOW, SOURCE_WINDOW, VISIBLE, WM_CLOSE_PREVIEW, WM_TOGGLE},
    lookup::Lookup,
    preview::{Action, Loader, Preview, Ready},
    tray::{self, WM_TRAY},
    util::wide,
};
use std::{cell::RefCell, path::PathBuf, sync::atomic::Ordering::Relaxed};
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::*,
        System::{
            Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
            Threading::CreateMutexW,
        },
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::{
                GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
                TRACKMOUSEEVENT, VK_CONTROL,
            },
            WindowsAndMessaging::*,
        },
    },
};

const FOLLOW_TIMER: usize = 1;
const ANIMATION_TIMER: usize = 2;
const RETRY_TIMER: usize = 3;
const FOLLOW_MS: u32 = 900;
const CHANGE_TIMER: usize = 4;
const RESULT_TIMER: usize = 5;
const FEEDBACK: usize = 6;
const SHORTCUTS: u32 = WM_APP + 79;
const WAKE: u32 = WM_APP + 45;
pub(crate) const CHANGED: u32 = WM_APP + 46;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

fn post(id: u32) {
    unsafe {
        let hwnd = HWND(MAIN_WINDOW.load(Relaxed) as *mut _);
        if !hwnd.0.is_null() {
            let _ = PostMessageW(Some(hwnd), id, WPARAM(0), LPARAM(0));
        }
    }
}
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if VISIBLE.load(Relaxed) {
        post(CHANGED)
    }
}
struct Workers {
    lookup: Lookup,
    loader: Loader,
}
impl Workers {
    fn new() -> Self {
        let lookup = Lookup::new(|| post(WAKE));
        Self {
            lookup,
            loader: Loader::new(|| post(WAKE)),
        }
    }
}

struct App {
    window: HWND,
    preview: Preview,
    path: Option<PathBuf>,
    workers: Option<Workers>,
    watchers: Vec<HWINEVENTHOOK>,
    max: (i32, i32),
    page: u32,
    pages: u32,
    shown: bool,
    retried: bool,
    delay: crate::geometry::Delay,
    interim: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static PENDING: std::cell::Cell<Option<(u32, usize)>> = const { std::cell::Cell::new(None) };
}

/// Shell and COM calls can re-enter the window procedure; skip if the app is already busy.
fn with_app(f: impl FnOnce(&mut App)) -> bool {
    APP.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            if let Some(app) = slot.as_mut() {
                f(app);
                return true;
            }
        }
        false
    })
}

/// Runs a key command now, or shortly after if the app is busy, so no key press is lost.
unsafe fn command(window: HWND, message: u32, source: usize) {
    let done = with_app(|app| match message {
        WM_TOGGLE => app.toggle(HWND(source as *mut _)),
        _ => app.hide(),
    });
    if !done {
        PENDING.set(Some((message, source)));
        SetTimer(Some(window), RETRY_TIMER, 30, None);
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("RustLook.SingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;

        let _ = windows::Win32::UI::Controls::BufferedPaintInit();
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hIcon: tray::app_icon(false),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: w!("RustLookPreview"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("RustLook"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            0,
            0,
            800,
            600,
            None,
            None,
            Some(instance.into()),
            None,
        )?;

        let app = App {
            window,
            preview: Preview::new(window)?,
            path: None,
            workers: None,
            watchers: Vec::new(),
            max: (0, 0),
            page: 0,
            pages: 0,
            shown: false,
            retried: false,
            delay: Default::default(),
            interim: false,
        };
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        MAIN_WINDOW.store(window.0 as isize, Relaxed);
        tray::add(window);
        hook::start();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_KEYDOWN
                && GetForegroundWindow() == window
                && GetKeyState(VK_CONTROL.0 as i32) < 0
            {
                let a = match msg.wParam.0 {
                    49 => Some(Action::Read),
                    50 => Some(Action::Code),
                    51 => Some(Action::Split),
                    48 => Some(Action::Fit),
                    187 | 107 => Some(Action::More),
                    189 | 109 => Some(Action::Less),
                    _ => None,
                };
                if let Some(a) = a {
                    with_app(|app| app.preview.action(a));
                    continue;
                }
            }
            // Once a preview is clicked, return navigation to the original
            // file list. Only forward an unmodified user keystroke.
            if msg.message == WM_KEYDOWN && hook::resume_navigation(&msg, window) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Release COM objects before the process ends.
        APP.with(|cell| cell.borrow_mut().take());
        let _ = windows::Win32::UI::Controls::BufferedPaintUnInit();
        Ok(())
    }
}

impl App {
    unsafe fn feedback(&mut self) {
        if !VISIBLE.load(Relaxed) || !self.delay.due(std::time::Instant::now()) {
            return;
        }
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if !self.preview.loading {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if !self.interim {
                self.preview.placeholder(name.clone());
                let title = wide(&name);
                let _ = SetWindowTextW(self.window, PCWSTR(title.as_ptr()));
            }
            self.preview.loading = true;
            self.preview.phase = 0;
            if !self.shown {
                self.shown = true;
                let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            }
            let _ = InvalidateRect(Some(self.window), None, false);
            SetTimer(Some(self.window), FEEDBACK, 48, None);
        } else {
            self.preview.phase = (self.preview.phase + 1) % 31;
            let mut r = windows::Win32::Foundation::RECT::default();
            let _ = GetClientRect(self.window, &mut r);
            r.bottom = self.preview.toolbar_height();
            let _ = InvalidateRect(Some(self.window), Some(&r), false);
        }
    }

    unsafe fn toggle(&mut self, source: HWND) {
        if VISIBLE.load(Relaxed) {
            self.hide();
            return;
        }
        if source != GetForegroundWindow() {
            return;
        }
        SOURCE_WINDOW.store(source.0 as isize, Relaxed);
        VISIBLE.store(true, Relaxed);
        let thread = GetWindowThreadProcessId(source, None);
        for (lo, hi, tid) in [
            (EVENT_OBJECT_FOCUS, EVENT_OBJECT_SELECTIONWITHIN, thread),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0),
        ] {
            let h = SetWinEventHook(
                lo,
                hi,
                None,
                Some(changed),
                0,
                tid,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if !h.0.is_null() {
                self.watchers.push(h);
            }
        }
        let mut mon = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(
            MonitorFromWindow(source, MONITOR_DEFAULTTONEAREST),
            &mut mon,
        );
        let r = mon.rcWork;
        let w = ((r.right - r.left) * 3 / 4).clamp(320, 1920);
        let h = ((r.bottom - r.top) * 4 / 5).clamp(240, 1440);
        self.max = (w, h);
        // Keep one viewport per session. Only move it when opening.
        let _ = SetWindowPos(
            self.window,
            Some(HWND_TOPMOST),
            (r.left + r.right - w) / 2,
            (r.top + r.bottom - h) / 2,
            w,
            h,
            SWP_NOACTIVATE,
        );
        let workers = self.workers.get_or_insert_with(Workers::new);
        workers.lookup.set(Some(source.0 as isize));
        SetTimer(Some(self.window), FOLLOW_TIMER, FOLLOW_MS, None);
    }
    unsafe fn receive(&mut self) {
        if !VISIBLE.load(Relaxed) {
            return;
        }
        let foreground = GetForegroundWindow();
        if !self.preview.pinned
            && foreground != self.window
            && !foreground.0.is_null()
            && foreground.0 as isize != SOURCE_WINDOW.load(Relaxed)
        {
            self.hide();
            return;
        }
        let Some(work) = self.workers.as_ref() else {
            return;
        };
        if let Some(found) = work.lookup.take() {
            if let Some(p) = found {
                if Some(&p) != self.path.as_ref() {
                    let _ = KillTimer(Some(self.window), ANIMATION_TIMER);
                    self.preview.silence();
                    self.page = 0;
                    self.pages = 0;
                    self.path = Some(p.clone());
                    self.interim = false;
                    self.preview.loading = false;
                    self.delay.start(std::time::Instant::now());
                    SetTimer(Some(self.window), FEEDBACK, crate::geometry::WAIT, None);
                    work.loader.request(p, self.max, 0);
                }
            } else if self.path.is_none() {
                if !self.retried {
                    self.retried = true;
                    SetTimer(Some(self.window), CHANGE_TIMER, 75, None);
                    return;
                }
                self.hide();
                return;
            }
        }
        let Some(ready) = work.loader.take() else {
            return;
        };
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let _ = KillTimer(Some(self.window), ANIMATION_TIMER);
        self.interim = matches!(ready, Ready::Draft(_) | Ready::DraftText(_));
        if !self.interim {
            self.delay.clear();
            let _ = KillTimer(Some(self.window), FEEDBACK);
            self.preview.loading = false;
        }
        let mut label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.preview.filename = label.clone();
        if let Ready::Page(_, n) = &ready {
            label.push_str(&format!("   •   {} / {}", self.page + 1, n))
        }
        let title = wide(&label);
        let _ = SetWindowTextW(self.window, PCWSTR(title.as_ptr()));
        self.preview.page = self.page;
        self.preview.swap(path, ready);
        self.pages = self.preview.pages().unwrap_or(0);
        if !self.shown {
            self.shown = true;
            let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
        }
        if let Some(delay) = self.preview.frame_delay() {
            SetTimer(Some(self.window), ANIMATION_TIMER, delay, None);
        }
        let _ = InvalidateRect(Some(self.window), None, true);
    }
    fn scroll(&mut self, delta: i16) {
        if self.pages == 0 {
            return;
        }
        let target = if delta < 0 {
            (self.page + 1).min(self.pages - 1)
        } else {
            self.page.saturating_sub(1)
        };
        if target != self.page {
            self.page = target;
            if let (Some(w), Some(p)) = (&self.workers, &self.path) {
                self.interim = true;
                self.delay.start(std::time::Instant::now());
                unsafe {
                    SetTimer(Some(self.window), FEEDBACK, crate::geometry::WAIT, None);
                }
                w.loader.request(p.clone(), self.max, target)
            }
        }
    }

    unsafe fn hide(&mut self) {
        VISIBLE.store(false, Relaxed);
        self.delay.clear();
        let _ = KillTimer(Some(self.window), FEEDBACK);
        for hook in self.watchers.drain(..) {
            let _ = UnhookWinEvent(hook);
        }
        let _ = KillTimer(Some(self.window), CHANGE_TIMER);
        self.shown = false;
        self.retried = false;
        if let Some(w) = &mut self.workers {
            w.lookup.set(None);
            w.loader.close();
        }
        self.pages = 0;
        KillTimer(Some(self.window), FOLLOW_TIMER).ok();
        KillTimer(Some(self.window), ANIMATION_TIMER).ok();
        // Frees memory and file locks while idle.
        self.preview.clear();
        self.path = None;
        // If the preview was clicked, hand the keyboard back to Explorer.
        if GetForegroundWindow() == self.window {
            let _ = SetForegroundWindow(HWND(SOURCE_WINDOW.load(Relaxed) as *mut _));
        }
        let _ = ShowWindow(self.window, SW_HIDE);
    }

    /// Follows the Explorer selection, so arrow keys flip through files.
    unsafe fn follow(&mut self) {
        if !VISIBLE.load(Relaxed) {
            return;
        }
        let foreground = GetForegroundWindow();
        if foreground == self.window {
            return;
        }
        if foreground.0 as isize != SOURCE_WINDOW.load(Relaxed) {
            // The user switched to something else. A null handle is only a transition.
            if !self.preview.pinned && !foreground.0.is_null() {
                self.hide();
            }
            return;
        }
        if VISIBLE.load(Relaxed) {
            if let Some(w) = &self.workers {
                w.lookup.set(Some(foreground.0 as isize))
            }
        }
    }
}

fn coords(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER if wparam.0 == FEEDBACK => {
            with_app(|a| a.feedback());
        }
        WM_NCACTIVATE => return DefWindowProcW(window, message, wparam, LPARAM(-1)),
        WM_NCCALCSIZE => {
            // Reserve the monitor work area when maximized, including the taskbar.
            if IsZoomed(window).as_bool() && lparam.0 != 0 {
                let mut m = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut m)
                    .as_bool()
                {
                    *(lparam.0 as *mut windows::Win32::Foundation::RECT) = m.rcWork;
                }
            }
            return LRESULT(0);
        }
        WM_NCHITTEST => {
            let (sx, sy) = coords(lparam);
            let mut pt = windows::Win32::Foundation::POINT { x: sx, y: sy };
            let _ = ScreenToClient(window, &mut pt);
            let (x, y) = (pt.x, pt.y);
            let mut r = windows::Win32::Foundation::RECT::default();
            let _ = GetClientRect(window, &mut r);
            let edge = if IsZoomed(window).as_bool() {
                0
            } else {
                crate::preview::bar::px(GetDpiForWindow(window).max(96) as i32, 4)
            };
            let mut hit = match (
                x < edge,
                x >= r.right - edge,
                y < edge,
                y >= r.bottom - edge,
            ) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ => HTCLIENT,
            };
            if hit == HTCLIENT {
                with_app(|a| {
                    if y < a.preview.toolbar_height() && a.preview.hit(x, y).is_none() {
                        hit = HTCAPTION;
                    }
                });
            }
            return LRESULT(hit as isize);
        }
        WM_NCRBUTTONUP if wparam.0 == HTCAPTION as usize => {
            let (x, y) = coords(lparam);
            let id = TrackPopupMenu(
                GetSystemMenu(window, false),
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                x,
                y,
                None,
                window,
                None,
            )
            .0;
            if id != 0 {
                let _ = PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(id as usize), lparam);
            }
        }
        WM_DPICHANGED => {
            let r = &*(lparam.0 as *const windows::Win32::Foundation::RECT);
            let _ = SetWindowPos(
                window,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        SHORTCUTS => {
            if let Ok(menu) = CreatePopupMenu() {
                for item in [
                    w!("Space / Esc      Close preview"),
                    w!("←  →                 Browse files"),
                    w!("Enter                Open selection"),
                    w!("Scroll               Zoom image or turn PDF page"),
                    w!("Ctrl + scroll      Zoom PDF"),
                    w!("Drag                 Pan zoomed image"),
                    w!("Ctrl + 0             Fit to window"),
                    w!("Ctrl + 1 / 2 / 3    Reader / Code / Split"),
                    w!("Right-click title for theme settings"),
                ] {
                    let _ = AppendMenuW(menu, MF_STRING, 1, item);
                }
                let mut pos = windows::Win32::Foundation::POINT::default();
                let _ = GetCursorPos(&mut pos);
                let _ = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTALIGN,
                    pos.x,
                    pos.y,
                    None,
                    window,
                    None,
                );
                let _ = DestroyMenu(menu);
            }
        }
        WM_SYSCOMMAND
            if (crate::preview::bar::SYSTEM..=crate::preview::bar::DARK)
                .contains(&(wparam.0 as u32)) =>
        {
            with_app(|app| app.preview.refresh_theme(Some(wparam.0 as u32)));
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            with_app(|app| app.preview.refresh_theme(None));
            return DefWindowProcW(window, message, wparam, lparam);
        }
        crate::preview::scroll::UPDATE => {
            with_app(|app| app.preview.refresh_bars());
        }
        WM_TOGGLE | WM_CLOSE_PREVIEW => command(window, message, wparam.0),
        WM_CLOSE => command(window, WM_CLOSE_PREVIEW, 0),
        WM_TIMER if wparam.0 == RETRY_TIMER => {
            let _ = KillTimer(Some(window), RETRY_TIMER);
            if let Some((pending, source)) = PENDING.take() {
                command(window, pending, source);
            }
        }
        CHANGED => {
            if VISIBLE.load(Relaxed) {
                SetTimer(Some(window), CHANGE_TIMER, 12, None);
            }
        }
        WM_TIMER if wparam.0 == CHANGE_TIMER => {
            let _ = KillTimer(Some(window), CHANGE_TIMER);
            with_app(|a| a.follow());
        }
        WAKE | WM_TIMER if message == WAKE || wparam.0 == RESULT_TIMER => {
            let _ = KillTimer(Some(window), RESULT_TIMER);
            if !with_app(|a| a.receive()) {
                SetTimer(Some(window), RESULT_TIMER, 15, None);
            }
        }
        WM_TRAY => {
            if tray::on_event(window, lparam.0 as u32) {
                let _ = DestroyWindow(window);
            }
        }
        WM_TIMER if wparam.0 == FOLLOW_TIMER => {
            with_app(|app| app.follow());
        }
        WM_TIMER if wparam.0 == ANIMATION_TIMER => {
            with_app(|app| {
                if let Some(delay) = app.preview.next_frame() {
                    SetTimer(Some(app.window), ANIMATION_TIMER, delay, None);
                }
            });
        }
        WM_SIZE => {
            with_app(|app| {
                app.preview.layout();
                let _ = InvalidateRect(Some(app.window), None, true);
            });
        }
        WM_MOUSEWHEEL => {
            with_app(|app| {
                let delta = (wparam.0 >> 16) as i16;
                if app.preview.graphic() && (app.pages == 0 || wparam.0 & 8 != 0) {
                    app.preview.action(if delta > 0 {
                        Action::More
                    } else {
                        Action::Less
                    })
                } else {
                    app.scroll(delta)
                }
            });
        }
        WM_LBUTTONDOWN => {
            let (x, y) = coords(lparam);
            with_app(|app| {
                if app.preview.begin_scroll(x, y) {
                    return;
                }
                if let Some(a) = app.preview.hit(x, y) {
                    match a {
                        Action::Close => post(WM_CLOSE_PREVIEW),
                        Action::Help => post(SHORTCUTS),
                        Action::Percent => app.preview.action(Action::Fit),
                        Action::Back => app.scroll(120),
                        Action::Next => app.scroll(-120),
                        _ => app.preview.action(a),
                    }
                } else if app.preview.graphic() && app.preview.zoom > 1. {
                    app.preview.drag = Some((x, y));
                    SetCapture(window);
                } else if y > app.preview.toolbar_height() {
                    app.preview.action(Action::Play)
                }
            });
        }
        WM_MOUSEMOVE => {
            let (x, y) = coords(lparam);
            with_app(|app| {
                if app.preview.drag_scroll(x, y) {
                    return;
                }
                if y <= app.preview.toolbar_height() || app.preview.graphic() {
                    let mut tracking = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        hwndTrack: window,
                        dwFlags: TME_LEAVE,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut tracking);
                }
                app.preview.motion(x, y)
            });
        }
        0x02A3 => {
            with_app(|app| {
                if app.preview.drag.is_none() {
                    app.preview.motion(-1, -1)
                }
            });
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            with_app(|app| {
                if (app.preview.scrolling.take().is_some() || app.preview.drag.take().is_some())
                    && message == WM_LBUTTONUP
                {
                    let _ = ReleaseCapture();
                }
            });
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            if crate::util::class_name(HWND(lparam.0 as *mut _)) == "Edit" {
                return LRESULT(Preview::color(HDC(wparam.0 as *mut _)));
            }
            return DefWindowProcW(window, message, wparam, lparam);
        }
        WM_COMMAND if lparam.0 != 0 && (wparam.0 >> 16) == 0 => {
            with_app(|app| app.preview.action(Action::Play));
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_GETMINMAXINFO => {
            let min = &mut *(lparam.0 as *mut MINMAXINFO);
            min.ptMinTrackSize.x = 360 * GetDpiForWindow(window).max(96) as i32 / 96;
            min.ptMinTrackSize.y = 250 * GetDpiForWindow(window).max(96) as i32 / 96;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            use windows::Win32::UI::Controls::{
                BeginBufferedPaint, EndBufferedPaint, BPBF_COMPATIBLEBITMAP,
            };
            with_app(|app| {
                let mut back = HDC::default();
                let buffer =
                    BeginBufferedPaint(dc, &paint.rcPaint, BPBF_COMPATIBLEBITMAP, None, &mut back);
                if buffer != 0 {
                    app.preview.paint(back);
                    let _ = EndBufferedPaint(buffer, true);
                } else {
                    app.preview.paint(dc)
                }
            });
            let _ = EndPaint(window, &paint);
        }
        WM_DESTROY => {
            tray::remove(window);
            PostQuitMessage(0);
        }
        _ if message != 0 && message == TASKBAR_CREATED.get() => tray::add(window),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    LRESULT(0)
}
