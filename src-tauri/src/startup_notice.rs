//! R221 (user, 2026-12-11; review S2/L10): a native message when the app
//! cannot start. A setup error ends the app before any window or tray icon
//! exists, so without this the user saw nothing at all. The DB refusal itself
//! (a newer or damaged schema, `open_db`) is unchanged: nothing is deleted,
//! migrated or repaired here (no self-heal, R89).
//!
//! The text is plain English like the rest of the UI and names the
//! `startup-error.log` the user can send. On Windows it is a `MessageBoxW`
//! from user32, which every Windows app already loads: no new crate.

use std::fmt;
use std::path::Path;

/// The DB at startup could not be opened (`build_state`): the one setup
/// failure with its own message.
#[derive(Debug)]
pub struct DbOpenFailed(pub String);

impl fmt::Display for DbOpenFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "database: {}", self.0)
    }
}

impl std::error::Error for DbOpenFailed {}

/// The message box's title.
#[cfg(windows)]
const TITLE: &str = "OPD1 TRCKER";

/// The message for a setup failure: `db` when the DB could not be opened;
/// `log` is the written `startup-error.log` (`None` when it could not be
/// written).
pub fn message(db: bool, log: Option<&Path>) -> String {
    let mut text = if db {
        "OPD1 TRCKER can't open its saved data.\n\n\
         The data file may come from a newer version of the app, or it may be damaged. \
         Install the newest OPD1 TRCKER. Nothing was deleted."
            .to_string()
    } else {
        "OPD1 TRCKER couldn't start.".to_string()
    };
    if let Some(log) = log {
        text.push_str("\n\nDetails were saved to:\n");
        text.push_str(&log.display().to_string());
    }
    text
}

/// Shows `text` in a native error box and waits for OK (Windows only; a
/// no-op elsewhere, where the log line is the only trace).
pub fn show(text: &str) {
    #[cfg(windows)]
    win::message_box(TITLE, text);
    #[cfg(not(windows))]
    let _ = text;
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    const MB_OK: u32 = 0x0;
    const MB_ICONERROR: u32 = 0x10;
    const MB_SETFOREGROUND: u32 = 0x1_0000;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32)
            -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn message_box(title: &str, text: &str) {
        let (title, text) = (wide(title), wide(text));
        // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive
        // the call; a null owner window is allowed.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn a_db_failure_says_what_happened_what_to_do_and_names_the_log() {
        let log = PathBuf::from("C:/data/startup-error.log");
        let text = message(true, Some(&log));
        assert!(text.starts_with("OPD1 TRCKER can't open its saved data."));
        assert!(text.contains("newer version"));
        assert!(text.contains("Install the newest OPD1 TRCKER"));
        assert!(text.contains("Nothing was deleted"));
        assert!(text.ends_with("C:/data/startup-error.log"), "{text}");
    }

    #[test]
    fn any_other_failure_is_generic_and_a_missing_log_is_left_out() {
        let text = message(false, None);
        assert_eq!(text, "OPD1 TRCKER couldn't start.");
        assert!(!message(false, Some(Path::new("x.log"))).contains("saved data"));
    }
}
