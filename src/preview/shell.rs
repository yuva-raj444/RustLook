//! Hosts the preview handlers that Office, PDF readers and others register for Explorer.
use crate::util::{wide, wide_path};
use std::path::Path;
use windows::{
    core::{w, Interface, Result, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        System::Com::{
            CLSIDFromString, CoCreateInstance, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, STGM_READ,
        },
        UI::{
            Shell::{
                AssocQueryStringW, IPreviewHandler,
                PropertiesSystem::{IInitializeWithFile, IInitializeWithStream},
                SHCreateStreamOnFileEx, ASSOCF_INIT_DEFAULTTOSTAR, ASSOCSTR_SHELLEXTENSION,
            },
            WindowsAndMessaging::*,
        },
    },
};

pub struct Handler {
    handler: Option<IPreviewHandler>,
    host: HWND,
}

/// The preview handler registered for this file type, if any.
unsafe fn class_for(path: &Path) -> Result<GUID> {
    let ext = path
        .extension()
        .ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let ext = wide(&format!(".{}", ext.to_string_lossy()));
    let mut buffer = [0u16; 64];
    let mut length = buffer.len() as u32;
    AssocQueryStringW(
        ASSOCF_INIT_DEFAULTTOSTAR,
        ASSOCSTR_SHELLEXTENSION,
        PCWSTR(ext.as_ptr()),
        w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}"),
        Some(PWSTR(buffer.as_mut_ptr())),
        &mut length,
    )
    .ok()?;
    CLSIDFromString(PCWSTR(buffer.as_ptr()))
}

pub type Prepared = windows::core::AgileReference<IPreviewHandler>;
impl Handler {
    // Only activate out-of-process handlers on a worker. UI-bound in-process
    // implementations stay on the STA. No raw COM pointer crosses apartments.
    pub unsafe fn prepare(path: &Path) -> Result<Prepared> {
        let class = class_for(path)?;
        let handler: IPreviewHandler = CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER)?;
        Self::initialize(&handler, path)?;
        Prepared::new(&handler)
    }
    pub unsafe fn attach(parent: HWND, path: &Path, prepared: Option<Prepared>) -> Result<Self> {
        if let Some(handler) = prepared.and_then(|p| p.resolve().ok()) {
            return Self::host(parent, handler);
        }
        Self::open(parent, path)
    }
    pub unsafe fn open(parent: HWND, path: &Path) -> Result<Self> {
        let class = class_for(path)?;
        // Prefer the separate host process, so a faulty handler cannot crash RustLook.
        let handler: IPreviewHandler = CoCreateInstance(&class, None, CLSCTX_LOCAL_SERVER)
            .or_else(|_| CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER))?;

        Self::initialize(&handler, path)?;
        Self::host(parent, handler)
    }
    unsafe fn initialize(handler: &IPreviewHandler, path: &Path) -> Result<()> {
        let name = wide_path(path);
        if let Ok(init) = handler.cast::<IInitializeWithStream>() {
            let stream =
                SHCreateStreamOnFileEx(PCWSTR(name.as_ptr()), STGM_READ.0, 0, false, None)?;
            init.Initialize(&stream, STGM_READ.0)?;
        } else {
            handler
                .cast::<IInitializeWithFile>()?
                .Initialize(PCWSTR(name.as_ptr()), STGM_READ.0)?;
        }

        Ok(())
    }
    unsafe fn host(parent: HWND, handler: IPreviewHandler) -> Result<Self> {
        let mut area = RECT::default();
        GetClientRect(parent, &mut area)?;
        let host = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
            0,
            0,
            area.right,
            area.bottom,
            Some(parent),
            None,
            None,
            None,
        )?;
        // From here on, Drop cleans up if something fails.
        let this = Self {
            handler: Some(handler.clone()),
            host,
        };
        handler.SetWindow(host, &area)?;
        handler.DoPreview()?;
        Ok(this)
    }

    pub unsafe fn resize(&self, area: RECT) {
        let _ = MoveWindow(
            self.host,
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            true,
        );
        let area = RECT {
            left: 0,
            top: 0,
            right: area.right - area.left,
            bottom: area.bottom - area.top,
        };
        if let Some(handler) = &self.handler {
            let _ = handler.SetRect(&area);
        }
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        unsafe {
            if let Some(handler) = self.handler.take() {
                let _ = handler.Unload();
            }
            let _ = DestroyWindow(self.host);
        }
    }
}
