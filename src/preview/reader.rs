//! Lazy, read-only RichEdit window, destroyed on preview close.
use std::sync::OnceLock;
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::*,
        UI::{Controls::RichEdit::*, WindowsAndMessaging::*},
    },
};
pub struct Reader(pub HWND, std::sync::Arc<str>);
unsafe extern "system" fn read(cookie: usize, dst: *mut u8, count: i32, written: *mut i32) -> u32 {
    let input = &mut *(cookie as *mut &[u8]);
    let len = input.len().min(count.max(0) as usize);
    if len > 0 {
        std::ptr::copy_nonoverlapping(input.as_ptr(), dst, len)
    }
    *written = len as i32;
    *input = &input[len..];
    0
}
impl Reader {
    #[cfg(test)]
    pub unsafe fn open(parent: HWND, rtf: String) -> Option<Self> {
        Self::reuse(parent, rtf.into(), None)
    }
    pub unsafe fn reuse(parent: HWND, rtf: std::sync::Arc<str>, old: Option<Self>) -> Option<Self> {
        static READY: OnceLock<bool> = OnceLock::new();
        if !*READY.get_or_init(|| {
            LoadLibraryExW(w!("Msftedit.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok()
        }) {
            return None;
        }
        let mut view = if let Some(view) = old {
            view
        } else {
            Self(
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("RICHEDIT50W"),
                    w!(""),
                    WS_CHILD
                        | WS_VSCROLL
                        | WINDOW_STYLE(
                            (ES_DISABLENOSCROLL as i32
                                | ES_READONLY
                                | ES_MULTILINE
                                | ES_AUTOVSCROLL) as u32,
                        ),
                    0,
                    0,
                    0,
                    0,
                    Some(parent),
                    None,
                    None,
                    None,
                )
                .ok()?,
                std::sync::Arc::default(),
            )
        };
        view.1 = rtf;
        if !view.load() {
            return None;
        }
        Some(view)
    }
    pub unsafe fn recolor(&self) {
        let mut point = windows::Win32::Foundation::POINT::default();
        let pos = LPARAM((&mut point as *mut _) as isize);
        SendMessageW(self.0, EM_GETSCROLLPOS, None, Some(pos));
        self.load();
        SendMessageW(self.0, EM_SETSCROLLPOS, None, Some(pos));
    }
    unsafe fn load(&self) -> bool {
        use super::bar;
        SendMessageW(
            self.0,
            EM_SETBKGNDCOLOR,
            None,
            Some(LPARAM(bar::rgb(bar::CODE).0 as isize)),
        );
        let dark;
        let mut data = if bar::light() {
            self.1.as_bytes()
        } else {
            dark = self.1.replacen(
                r"\red32\green43\blue60;\red18\green96\blue160;\red241\green245\blue249;",
                r"\red232\green236\blue242;\red136\green230\blue198;\red38\green42\blue50;",
                1,
            );
            dark.as_bytes()
        };
        let mut stream = EDITSTREAM {
            dwCookie: (&mut data as *mut &[u8]) as usize,
            dwError: 0,
            pfnCallback: Some(read),
        };
        SendMessageW(
            self.0,
            EM_STREAMIN,
            Some(WPARAM(SF_RTF as usize)),
            Some(LPARAM((&mut stream as *mut EDITSTREAM) as isize)),
        );
        stream.dwError == 0
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

#[test]
fn native_reader_smoke_test() {
    unsafe {
        let parent = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            640,
            400,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let view = Reader::open(
            parent,
            crate::document::render("# RustLook\n\n**Preview**", true),
        )
        .unwrap();
        let mut buf = [0u16; 128];
        let n = GetWindowTextW(view.0, &mut buf);
        let value = String::from_utf16_lossy(&buf[..n as usize]);
        assert!(value.contains("RustLook") && value.contains("Preview") && !value.contains("**"));
        drop(view);
        DestroyWindow(parent).unwrap();
    }
}
