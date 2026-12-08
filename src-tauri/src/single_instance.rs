//! Review 2026-12 H1: one running copy of the app per Windows session.
//!
//! "Launch with Windows" (on by default) leaves the app in the tray after every
//! boot; opening it again from the desktop or Start menu used to start a second
//! full copy: a second poll loop, sync worker, tray icon and WebView2, every
//! Riot request sent twice and two writers on one SQLite file.
//!
//! No new crate: a named Windows event through `windows-sys` (already in the
//! tree through tokio and mio; only feature flags are added). The first copy
//! creates the event and waits on it in one parked thread; a later launch finds
//! the name taken, signals it and exits. The signal shows, restores and focuses
//! the existing window, like the tray's Show. A later launch with
//! `--minimized` (the Run key) only exits: the copy that is already running
//! stays where it is.
//!
//! Elsewhere (the Linux checks) every launch is the first: the app ships for
//! Windows only.

/// The event's name, in the session's own namespace (`Local\`): another
/// Windows user signed in on the same PC runs their own copy.
pub const EVENT_NAME: &str = "Local\\OPD1-TRCKER-show-window";

/// What a later launch does before it exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondLaunch {
    /// Show and focus the copy that is running (the user opened the app).
    ShowFirst,
    /// Exit without a word (an autostart while a copy already runs).
    Quiet,
}

/// The later launch's choice: only a launch the user made shows the window.
pub fn second_launch(minimized: bool) -> SecondLaunch {
    if minimized {
        SecondLaunch::Quiet
    } else {
        SecondLaunch::ShowFirst
    }
}

/// The outcome of [`claim`].
pub enum Launch {
    /// No other copy: this one runs, and keeps the name.
    First(Primary),
    /// A copy is already running (Windows only).
    #[cfg_attr(not(windows), allow(dead_code))]
    Second(Secondary),
}

/// [`claim`] could not create the event (a Windows error, logged): the app
/// runs as before, without the guard, rather than not at all.
pub fn claim(name: &str) -> Launch {
    imp::claim(name)
}

/// The running copy's end of the event.
pub struct Primary(imp::Handle);

impl Primary {
    /// Calls `show` on its own parked thread each time a later launch asks.
    /// The thread lives as long as the process.
    pub fn on_show(self, show: impl Fn() + Send + 'static) {
        imp::wait_forever(self.0, show);
    }
}

/// A later launch's end of the event.
pub struct Secondary(imp::Handle);

impl Secondary {
    /// Asks the running copy to show its window.
    pub fn show_first(&self) {
        imp::signal(&self.0);
    }
}

#[cfg(windows)]
mod imp {
    use super::{Launch, Primary, Secondary};
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, SetEvent, WaitForSingleObject, INFINITE,
    };

    /// The event's handle. Never closed: it lives as long as the process,
    /// which is exactly how long the name must stay taken.
    pub struct Handle(isize);

    pub fn claim(name: &str) -> Launch {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the
        // call; no security attributes; an auto-reset event, not signalled.
        let (handle, last) = unsafe {
            let h = CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr());
            (h, GetLastError())
        };
        if handle.is_null() {
            log::warn!("single instance: the event could not be created ({last})");
            return Launch::First(Primary(Handle(0)));
        }
        let handle = Handle(handle as isize);
        if last == ERROR_ALREADY_EXISTS {
            Launch::Second(Secondary(handle))
        } else {
            Launch::First(Primary(handle))
        }
    }

    pub fn signal(handle: &Handle) {
        if handle.0 == 0 {
            return;
        }
        // SAFETY: a live event handle from `CreateEventW`.
        if unsafe { SetEvent(handle.0 as _) } == 0 {
            log::warn!("single instance: the running copy could not be signalled");
        }
    }

    pub fn wait_forever(handle: Handle, show: impl Fn() + Send + 'static) {
        if handle.0 == 0 {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || loop {
                // SAFETY: a live event handle, never closed (see `Handle`).
                if unsafe { WaitForSingleObject(handle.0 as _, INFINITE) } != WAIT_OBJECT_0 {
                    log::warn!("single instance: the wait failed; later launches only exit");
                    return;
                }
                show();
            });
        if let Err(e) = spawned {
            log::warn!("single instance: no waiting thread ({e})");
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Launch, Primary};

    pub struct Handle;

    pub fn claim(_name: &str) -> Launch {
        Launch::First(Primary(Handle))
    }

    pub fn signal(_handle: &Handle) {}

    pub fn wait_forever(_handle: Handle, _show: impl Fn() + Send + 'static) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_launch_the_user_made_shows_the_running_window() {
        assert_eq!(second_launch(false), SecondLaunch::ShowFirst);
        assert_eq!(second_launch(true), SecondLaunch::Quiet, "the Run key");
    }

    #[cfg(windows)]
    #[test]
    fn a_second_claim_finds_the_first_and_its_signal_shows_the_window() {
        use std::sync::mpsc;
        use std::time::Duration;

        // A name of this test's own: the real app may be running on the PC.
        let name = format!("Local\\OPD1-TRCKER-test-{}", std::process::id());
        let Launch::First(first) = claim(&name) else {
            panic!("the first claim owns the name");
        };
        let (tx, rx) = mpsc::channel();
        first.on_show(move || {
            let _ = tx.send(());
        });
        let Launch::Second(second) = claim(&name) else {
            panic!("a later claim finds the running copy");
        };
        second.show_first();
        rx.recv_timeout(Duration::from_secs(5))
            .expect("the running copy is asked to show its window");
        second.show_first();
        rx.recv_timeout(Duration::from_secs(5))
            .expect("and again for the next launch");
    }

    #[cfg(not(windows))]
    #[test]
    fn elsewhere_every_launch_is_the_first() {
        assert!(matches!(claim(EVENT_NAME), Launch::First(_)));
        assert!(matches!(claim(EVENT_NAME), Launch::First(_)));
    }
}
