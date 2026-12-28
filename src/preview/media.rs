//! Audio and video through Media Foundation's simple player.
use crate::util::wide_path;
use std::path::Path;
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::{HWND, RECT},
        Media::MediaFoundation::*,
        UI::WindowsAndMessaging::*,
    },
};

// Resolve the optional Windows media runtime only on the first media preview.
// Keep the DLL loaded while COM may still own player callbacks.
type CreatePlayer = unsafe extern "system" fn(
    PCWSTR,
    windows::core::BOOL,
    MFP_CREATION_OPTIONS,
    *mut std::ffi::c_void,
    HWND,
    *mut *mut std::ffi::c_void,
) -> windows::core::HRESULT;
unsafe fn factory() -> Option<CreatePlayer> {
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::*;
    static FACTORY: OnceLock<Option<CreatePlayer>> = OnceLock::new();
    *FACTORY.get_or_init(|| {
        let module = LoadLibraryExW(w!("mfplay.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let function = GetProcAddress(module, windows::core::s!("MFPCreateMediaPlayer"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            CreatePlayer,
        >(function))
    })
}

pub struct Media {
    player: IMFPMediaPlayer,
    surface: Option<HWND>,
    paused: bool,
}

impl Media {
    pub unsafe fn open(parent: HWND, path: &Path, video: bool) -> Result<Self> {
        let create = factory().ok_or(windows::Win32::Foundation::E_FAIL)?;
        let surface = if video {
            // SS_NOTIFY (0x100) makes the control report clicks to the parent.
            Some(CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x100),
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )?)
        } else {
            None
        };
        let name = wide_path(path);
        let mut player: Option<IMFPMediaPlayer> = None;
        let created = create(
            PCWSTR(name.as_ptr()),
            true.into(),
            MFP_OPTION_NONE,
            std::ptr::null_mut(),
            surface.unwrap_or_default(),
            std::ptr::from_mut(&mut player).cast(),
        )
        .ok();
        match (created, player) {
            (Ok(()), Some(player)) => Ok(Self {
                player,
                surface,
                paused: false,
            }),
            (result, _) => {
                if let Some(s) = surface {
                    let _ = DestroyWindow(s);
                }
                result?;
                Err(windows::Win32::Foundation::E_FAIL.into())
            }
        }
    }

    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn has_video(&self) -> bool {
        self.surface.is_some()
    }

    pub unsafe fn resize(&self, area: RECT) {
        if let Some(surface) = self.surface {
            let _ = MoveWindow(
                surface,
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                true,
            );
            let _ = self.player.UpdateVideo();
        }
    }

    pub unsafe fn pause(&mut self) {
        if !self.paused {
            self.toggle()
        }
    }
    pub unsafe fn toggle(&mut self) {
        let done = if self.paused {
            self.player.Play()
        } else {
            self.player.Pause()
        };
        if done.is_ok() {
            self.paused = !self.paused;
        }
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        unsafe {
            let _ = self.player.Shutdown();
            if let Some(surface) = self.surface {
                let _ = DestroyWindow(surface);
            }
        }
    }
}
