//! Notification area icon and its menu.
use crate::{autostart, util::wide};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, POINT},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub const WM_TRAY: u32 = WM_APP + 3;
const CMD_AUTOSTART: usize = 1;
const CMD_EXIT: usize = 2;

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

// LR_SHARED keeps the resource owned by Windows across taskbar restarts.
pub unsafe fn app_icon(small: bool) -> HICON {
    let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
        .ok()
        .map(Into::into);
    let edge = GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON });
    LoadImageW(
        module,
        PCWSTR(101usize as *const u16),
        IMAGE_ICON,
        edge,
        edge,
        LR_SHARED,
    )
    .map(|h| HICON(h.0))
    .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
}
pub unsafe fn add(window: HWND) {
    let mut icon = data(window);
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = WM_TRAY;
    icon.hIcon = app_icon(true);
    let tip = wide("RustLook: press Space to preview");
    icon.szTip[..tip.len()].copy_from_slice(&tip);
    let _ = Shell_NotifyIconW(NIM_ADD, &icon);
}

pub unsafe fn remove(window: HWND) {
    let _ = Shell_NotifyIconW(NIM_DELETE, &data(window));
}

/// Handles a mouse event on the tray icon. Returns true if the user chose Exit.
pub unsafe fn on_event(window: HWND, event: u32) -> bool {
    if event != WM_RBUTTONUP && event != WM_LBUTTONUP {
        return false;
    }
    let Ok(menu) = CreatePopupMenu() else {
        return false;
    };
    let enabled = autostart::is_enabled();
    let check = if enabled { MF_CHECKED } else { MF_UNCHECKED };
    let item = |flags, id, text: PCWSTR| {
        let _ = AppendMenuW(menu, flags, id, text);
    };
    item(MF_STRING | check, CMD_AUTOSTART, w!("Start with Windows"));
    item(MF_STRING, 3, w!("Diagnostics…"));
    item(MF_SEPARATOR, 0, PCWSTR::null());
    item(MF_STRING, CMD_EXIT, w!("Exit"));

    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    // Required so the menu closes when the user clicks elsewhere.
    let _ = SetForegroundWindow(window);
    let choice = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        at.x,
        at.y,
        None,
        window,
        None,
    );
    let _ = DestroyMenu(menu);
    match choice.0 as usize {
        CMD_AUTOSTART => autostart::set(!enabled),
        3 => {
            let last = crate::lookup::STATUS.lock().unwrap().clone();
            let text = wide(&format!(
                "RustLook {}  •  x64\n\nLast selection check\n{}",
                env!("CARGO_PKG_VERSION"),
                if last.is_empty() {
                    "No preview request received."
                } else {
                    &last
                }
            ));
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                w!("RustLook diagnostics"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        CMD_EXIT => return true,
        _ => {}
    }
    false
}
