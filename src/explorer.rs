//! Asks the Windows Shell which file is selected.
use crate::util::class_name;
use std::path::PathBuf;
use windows::{
    core::{w, Interface, Result},
    Win32::{
        Foundation::HWND,
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider, CLSCTX_ALL},
            Variant::VARIANT,
        },
        UI::{
            Shell::{
                IFolderView2, IShellBrowser, IShellFolderViewDual, IShellWindows, IWebBrowserApp,
                SID_STopLevelBrowser, ShellWindows, SIGDN_FILESYSPATH, SWC_DESKTOP,
                SWFO_NEEDDISPATCH,
            },
            WindowsAndMessaging::*,
        },
    },
};

/// The first selected file in `window`, which is an Explorer window or the desktop.
pub fn selected_path(window: HWND) -> Option<PathBuf> {
    crate::lookup::status("Reading Windows selection…");
    if class_name(window) == "#32770" {
        let p = crate::dialog::selected(window);
        crate::lookup::status(if p.is_some() {
            "Dialog • selected item found"
        } else {
            "Dialog • no item found"
        });
        return p;
    }
    unsafe {
        let shell: IShellWindows = match CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) {
            Ok(shell) => shell,
            Err(e) => {
                crate::lookup::status(format!("Shell initialization failed 0x{:08X}", e.code().0));
                return crate::dialog::selected(window);
            }
        };
        if matches!(class_name(window).as_str(), "Progman" | "WorkerW") {
            let mut hwnd = 0;
            let desktop = shell
                .FindWindowSW(
                    &VARIANT::from(0i32),
                    &VARIANT::default(),
                    SWC_DESKTOP,
                    &mut hwnd,
                    SWFO_NEEDDISPATCH,
                )
                .ok()?;
            let p = selection_of(&browser_of(&desktop).ok()?);
            crate::lookup::status(if p.is_some() {
                "Desktop • selection found"
            } else {
                "Desktop • no selection"
            });
            return p;
        }

        let (tab, multiple) = focused_tab(window);
        let mut candidates = Vec::new();
        let mut error = String::new();
        let total = match shell.Count() {
            Ok(n) => n,
            Err(e) => {
                crate::lookup::status(format!("Shell enumeration failed 0x{:08X}", e.code().0));
                return crate::dialog::selected(window);
            }
        };
        for i in 0..total {
            let Ok(item) = shell.Item(&VARIANT::from(i)) else {
                continue;
            };
            let app = item.cast::<IWebBrowserApp>().ok();
            let owner = app.as_ref().and_then(|a| a.HWND().ok());
            if owner.is_some_and(|id| id.0 == window.0 as isize) {
                candidates.push((item, app.unwrap()));
            } else if owner.is_none() {
                if let Ok(browser) = browser_of(&item) {
                    if let Ok(h) = browser.GetWindow() {
                        if Some(h) == tab || (!multiple && h == window) {
                            if let Some(p) = selection_of(&browser) {
                                crate::lookup::status("Explorer • direct shell view");
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
        // A single window with one tab can bypass IShellBrowser entirely.
        let single = !multiple && candidates.len() == 1;
        let count = candidates.len();
        for (item, app) in candidates {
            if single {
                match automation(&app) {
                    Ok(p) if p.is_absolute() => {
                        crate::lookup::status("Explorer • STA • SelectedItems succeeded");
                        return Some(p);
                    }
                    Err(e) => error = format!("SelectedItems 0x{:08X}", e.code().0),
                    _ => {}
                }
            }
            let browser = match browser_of(&item) {
                Ok(b) => b,
                Err(e) => {
                    error = format!("QueryService 0x{:08X}", e.code().0);
                    continue;
                }
            };
            let Ok(handle) = browser.GetWindow() else {
                continue;
            };
            if !single && tab != Some(handle) {
                continue;
            }
            if let Some(p) =
                selection_of(&browser).or_else(|| automation(&app).ok().filter(|p| p.is_absolute()))
            {
                crate::lookup::status("Explorer • STA • matched browser selection");
                return Some(p);
            }
        }
        if let Some(p) = crate::dialog::selected(window) {
            crate::lookup::status("Explorer • UI Automation fallback succeeded");
            return Some(p);
        }
        crate::lookup::status(format!("Explorer • selection unavailable\nMatching views: {count}   Multiple tabs: {multiple}\n{error}"));
        None
    }
}
unsafe fn automation(app: &IWebBrowserApp) -> Result<PathBuf> {
    let view = app.Document()?.cast::<IShellFolderViewDual>()?;
    let first = view.SelectedItems()?.Item(&VARIANT::from(0i32))?;
    use std::os::windows::ffi::OsStringExt;
    Ok(std::ffi::OsString::from_wide(&first.Path()?).into())
}
unsafe fn focused_tab(root: HWND) -> (Option<HWND>, bool) {
    let first = FindWindowExW(Some(root), None, w!("ShellTabWindowClass"), None).ok();
    let multiple = first.is_some()
        && FindWindowExW(Some(root), first, w!("ShellTabWindowClass"), None).is_ok();
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(GetWindowThreadProcessId(root, None), &mut info).is_ok() {
        let mut h = info.hwndFocus;
        while !h.0.is_null() && h != root {
            if class_name(h) == "ShellTabWindowClass" && IsChild(root, h).as_bool() {
                return (Some(h), multiple);
            }
            h = GetParent(h).unwrap_or_default()
        }
    }
    (if multiple { None } else { first }, multiple)
}

unsafe fn browser_of(dispatch: &IDispatch) -> Result<IShellBrowser> {
    dispatch
        .cast::<IServiceProvider>()?
        .QueryService(&SID_STopLevelBrowser)
}

unsafe fn selection_of(browser: &IShellBrowser) -> Option<PathBuf> {
    let view: IFolderView2 = browser.QueryActiveShellView().ok()?.cast().ok()?;
    let item = view.GetSelection(false).ok()?.GetItemAt(0).ok()?;
    let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let path = raw.to_string().ok().map(PathBuf::from);
    CoTaskMemFree(Some(raw.0 as *const _));
    path
}
