//! Standard Windows common file dialogs expose the focused item and the
//! breadcrumb toolbar through UI Automation. Only inspect the foreground dialog.
use std::{
    path::{Path, PathBuf},
    sync::{mpsc::*, OnceLock},
    time::Duration,
};
use windows::{
    core::*,
    Win32::{
        Foundation::HWND,
        System::{Com::*, Variant::VARIANT},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};
type Query = (isize, SyncSender<Option<PathBuf>>);
static WORKER: OnceLock<SyncSender<Query>> = OnceLock::new();
pub fn selected(window: HWND) -> Option<PathBuf> {
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = sync_channel::<Query>(1);
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                return;
            }
            let api: Result<IUIAutomation> =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
            if let Ok(api) = api {
                for (id, reply) in rx {
                    let _ = reply.send(query(&api, HWND(id as *mut _)));
                }
            }
            CoUninitialize();
        });
        tx
    });
    let (tx, rx) = sync_channel(1);
    worker.try_send((window.0 as isize, tx)).ok()?;
    rx.recv_timeout(Duration::from_millis(350)).ok()?
}
unsafe fn query(api: &IUIAutomation, window: HWND) -> Option<PathBuf> {
    if GetForegroundWindow() != window {
        return None;
    }
    let focus = api.GetFocusedElement().ok()?;
    let ty = focus.CurrentControlType().ok()?;
    if ty != UIA_ListItemControlTypeId && ty != UIA_DataItemControlTypeId {
        return None;
    }
    let label = focus.CurrentName().ok()?.to_string();
    let root = api.ElementFromHandle(window).ok()?;
    let condition = api
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_ToolBarControlTypeId.0),
        )
        .ok()?;
    let bars = root.FindAll(TreeScope_Descendants, &condition).ok()?;
    for i in 0..bars.Length().ok()?.min(32) {
        let Ok(bar) = bars.GetElement(i) else {
            continue;
        };
        let Ok(title) = bar.CurrentName() else {
            continue;
        };
        let title = title.to_string();
        // Handles localized "Address: C:\..." prefixes and bare paths.
        for candidate in [
            title.as_str(),
            title.split_once(':').map_or("", |(_, s)| s.trim()),
        ] {
            let folder = Path::new(candidate);
            if let Some(file) = crate::selection::resolve(folder, &label) {
                if GetForegroundWindow() == window {
                    return Some(file);
                }
            }
        }
    }
    None
}
