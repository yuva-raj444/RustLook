//! "Start with Windows" through the per-user Run key (no admin rights needed).
use crate::util::{wide, wide_path};
use windows::{
    core::{w, PCWSTR},
    Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    },
};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("RustLook");

pub fn is_enabled() -> bool {
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok()
    }
}

pub fn set(enabled: bool) {
    unsafe {
        if !enabled {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, VALUE);
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut command = wide("\"");
        command.pop();
        command.extend(wide_path(&exe));
        command.pop();
        command.extend(wide("\""));
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            KEY,
            VALUE,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            (command.len() * 2) as u32,
        );
    }
}
