//! The few things a window program without a console needs from Windows.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetUserDefaultUILanguage() -> u16;
    }
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(owner: *mut c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }

    pub fn use_terminal() -> bool {
        const PARENT: u32 = u32::MAX;
        // SAFETY: takes a plain number and has no other preconditions.
        unsafe { AttachConsole(PARENT) != 0 }
    }

    pub fn language() -> Option<String> {
        // SAFETY: takes nothing and returns a plain number.
        let id = unsafe { GetUserDefaultUILanguage() };
        // The lower ten bits hold the language, the rest the country.
        let code = match id & 0x3ff {
            0x07 => "de",
            0x0a => "es",
            0x0c => "fr",
            0x14 => "nb",
            0x15 => "pl",
            _ => "en",
        };
        Some(code.into())
    }

    pub fn message(text: &str) {
        const WARNING: u32 = 0x30;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(text), wide("GPX Eval"));
        // SAFETY: both strings end in a zero and outlive the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), WARNING) };
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn use_terminal() -> bool {
        true
    }
    pub fn language() -> Option<String> {
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    }
    pub fn message(text: &str) {
        eprintln!("{text}");
    }
}

/// Prints to the terminal the program was started from, if there is one.
pub use imp::use_terminal;
/// Language code of the user interface, such as "de" or "de_AT.UTF-8".
pub use imp::language;
/// Shows a message box and waits until it is closed.
pub use imp::message;
