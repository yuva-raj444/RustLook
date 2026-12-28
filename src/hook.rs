//! Global keyboard hook. It runs on its own thread so a slow preview never delays typing.
use crate::util::class_name;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN,
            VK_SHIFT, VK_SPACE,
        },
        WindowsAndMessaging::*,
    },
};

pub const WM_TOGGLE: u32 = WM_APP + 1;
pub const WM_CLOSE_PREVIEW: u32 = WM_APP + 2;

/// Shared with the UI thread.
pub static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);
pub static SOURCE_WINDOW: AtomicIsize = AtomicIsize::new(0);
pub static VISIBLE: AtomicBool = AtomicBool::new(false);

/// True while we are holding back the current Space press.
static SPACE_TAKEN: AtomicBool = AtomicBool::new(false);

pub fn start() {
    std::thread::spawn(|| unsafe {
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0).is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
    });
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode as u16;
        let message = wparam.0 as u32;
        // Some shell views omit accessibility events. Schedule one check
        // after Explorer has processed a navigation key, without swallowing it.
        if VISIBLE.load(Relaxed)
            && message == WM_KEYDOWN
            && (0x21..=0x28).contains(&key)
            && GetForegroundWindow().0 as isize == SOURCE_WINDOW.load(Relaxed)
        {
            let _ = PostMessageW(
                Some(HWND(MAIN_WINDOW.load(Relaxed) as *mut _)),
                crate::app::CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
        if message == WM_KEYDOWN && handle_key_down(key) {
            return LRESULT(1);
        }
        if message == WM_KEYUP && key == VK_SPACE.0 && SPACE_TAKEN.swap(false, Relaxed) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Returns true when the key must not reach the focused application.
unsafe fn handle_key_down(key: u16) -> bool {
    if ![VK_SPACE.0, VK_ESCAPE.0, VK_RETURN.0].contains(&key) {
        return false;
    }
    let held = |k: u16| GetAsyncKeyState(k.into()) < 0;
    if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| held(k.0))
    {
        return false;
    }

    let main = HWND(MAIN_WINDOW.load(Relaxed) as *mut _);
    let foreground = GetForegroundWindow();
    let visible = VISIBLE.load(Relaxed);
    let ours = visible && foreground == main;
    let from_source = visible && foreground.0 as isize == SOURCE_WINDOW.load(Relaxed);
    let post = |msg: u32| {
        let _ = PostMessageW(Some(main), msg, WPARAM(foreground.0 as usize), LPARAM(0));
    };

    if key == VK_SPACE.0 {
        // Auto-repeat while held: stay swallowed, do not toggle again.
        if SPACE_TAKEN.load(Relaxed) {
            return true;
        }
        if ours || file_view_has_focus(foreground) {
            SPACE_TAKEN.store(true, Relaxed);
            post(WM_TOGGLE);
            return true;
        }
    } else if key == VK_ESCAPE.0 && (ours || from_source) {
        post(WM_CLOSE_PREVIEW);
        return true;
    } else if key == VK_RETURN.0 && from_source {
        // Let Explorer open the file, just get out of the way.
        post(WM_CLOSE_PREVIEW);
    }
    false
}

/// Only the file list counts, so Space still types in rename, search and address boxes.
unsafe fn file_view_has_focus(window: HWND) -> bool {
    if !matches!(
        class_name(window).as_str(),
        "#32770" | "CabinetWClass" | "Progman" | "WorkerW"
    ) {
        return false;
    }
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let thread = GetWindowThreadProcessId(window, None);
    if GetGUIThreadInfo(thread, &mut info).is_err() || class_name(info.hwndFocus) == "Edit" {
        return false;
    }
    let mut current = info.hwndFocus;
    while !current.0.is_null() {
        if class_name(current) == "SHELLDLL_DefView" {
            return true;
        }
        current = GetParent(current).unwrap_or_default();
    }
    false
}

pub unsafe fn resume_navigation(msg: &MSG, window: HWND) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP};
    let key = msg.wParam.0 as u16;
    if !VISIBLE.load(Relaxed)
        || GetForegroundWindow() != window
        || ![VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_RETURN]
            .iter()
            .any(|v| v.0 == key)
        || [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|v| GetAsyncKeyState(v.0.into()) < 0)
    {
        return false;
    }
    let source = HWND(SOURCE_WINDOW.load(Relaxed) as *mut _);
    if !file_view_has_focus(source) || !SetForegroundWindow(source).as_bool() {
        return false;
    }
    if GetForegroundWindow() != source || !file_view_has_focus(source) {
        return false;
    }
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(GetWindowThreadProcessId(source, None), &mut info).is_err() {
        return false;
    }
    if key == VK_RETURN.0 {
        let _ = PostMessageW(Some(window), WM_CLOSE_PREVIEW, WPARAM(0), LPARAM(0));
        // Never confirm a Save dialog on behalf of the user after changing focus.
        if class_name(source) == "#32770" {
            return true;
        }
    }
    PostMessageW(Some(info.hwndFocus), WM_KEYDOWN, msg.wParam, msg.lParam).is_ok()
}
