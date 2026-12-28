//! Explorer automation lives on an STA with a real message loop. Only owned
//! paths and window numbers cross threads. Collapse bursts into one pending read.
use std::{
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::{Com::*, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::*,
};
const READ: u32 = WM_APP + 210;
#[derive(Default)]
struct Mailbox {
    revision: u64,
    pending: Option<isize>,
    result: Option<Option<PathBuf>>,
}
pub struct Lookup {
    tid: u32,
    mail: Arc<Mutex<Mailbox>>,
}
pub static STATUS: Mutex<String> = Mutex::new(String::new());
pub fn status(s: impl Into<String>) {
    *STATUS.lock().unwrap() = s.into()
}
impl Lookup {
    pub fn new(notify: fn()) -> Self {
        let mail = Arc::new(Mutex::new(Mailbox::default()));
        let queue = mail.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let _ = tx.send(GetCurrentThreadId());
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if com.is_err() {
                status(format!(
                    "Explorer STA initialization failed ({:08X})",
                    com.0
                ))
            }
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message != READ || !msg.hwnd.0.is_null() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    continue;
                }
                loop {
                    let (revision, source) = {
                        let mut m = queue.lock().unwrap();
                        let Some(source) = m.pending.take() else {
                            break;
                        };
                        (m.revision, source)
                    };
                    let path = crate::explorer::selected_path(HWND(source as *mut _));
                    let mut m = queue.lock().unwrap();
                    if m.revision == revision {
                        m.result = Some(path);
                        drop(m);
                        notify()
                    }
                }
            }
            if com.is_ok() {
                CoUninitialize()
            }
        });
        Self {
            tid: rx.recv().unwrap(),
            mail,
        }
    }
    pub fn set(&self, source: Option<isize>) {
        let mut m = self.mail.lock().unwrap();
        m.revision = m.revision.wrapping_add(1);
        m.result = None;
        let wake = m.pending.is_none() && source.is_some();
        m.pending = source;
        drop(m);
        if wake {
            unsafe {
                let _ = PostThreadMessageW(self.tid, READ, WPARAM(0), LPARAM(0));
            }
        }
    }
    pub fn take(&self) -> Option<Option<PathBuf>> {
        self.mail.lock().unwrap().result.take()
    }
}
impl Drop for Lookup {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
