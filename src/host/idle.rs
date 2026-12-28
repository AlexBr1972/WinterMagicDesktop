//! Portable idle timer. Only the time of the last input is queried. Windows
//! owns its own screen saver, desktop lock, login and power management.
pub(super) mod diagnostics;
pub(super) mod focus;
use super::*;
use std::{io, path::PathBuf, process::Command};
use windows::Win32::{
    System::{
        Registry::*, StationsAndDesktops::*, SystemInformation::*, Threading::GetCurrentThreadId,
    },
    UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME, SHQueryUserNotificationState},
};
use windows::core::BOOL;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(super) enum SystemSaver {
    Off,
    On,
    #[default]
    Unknown,
}

fn query(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Option<bool> {
    let mut value = BOOL::default();
    // SAFETY: Both callers use SPI_GET operations with one writable BOOL.
    unsafe {
        SystemParametersInfoW(
            action,
            0,
            Some(std::ptr::from_mut(&mut value).cast()),
            Default::default(),
        )
    }
    .ok()?;
    Some(value.as_bool())
}

// Choosing "None" can remove SCRNSAVE.EXE while SPI_GETSCREENSAVEACTIVE
// still reports TRUE. Read only the selection, never resolve or run its path.
fn selected(key: windows::core::PCWSTR) -> Option<bool> {
    let mut value = [0u16; 1024];
    let mut bytes = size_of_val(&value) as u32;
    // SAFETY: Both key and value names are static, null-terminated UTF-16.
    // RegGetValueW receives the writable buffer's byte capacity and checks type.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            w!("SCRNSAVE.EXE"),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Some(false),
        ERROR_SUCCESS => {
            let end = value.iter().position(|&ch| ch == 0)?;
            Some(!String::from_utf16(&value[..end]).ok()?.trim().is_empty())
        }
        _ => None,
    }
}

fn configured(active: Option<bool>, policy: Option<bool>, user: Option<bool>) -> SystemSaver {
    match active {
        Some(true) => match (policy, user) {
            (Some(true), _) | (_, Some(true)) => SystemSaver::On,
            (Some(false), Some(false)) => SystemSaver::Off,
            _ => SystemSaver::Unknown,
        },
        Some(false) => SystemSaver::Off,
        None => SystemSaver::Unknown,
    }
}

pub(super) fn system_saver() -> SystemSaver {
    let active = query(SPI_GETSCREENSAVEACTIVE);
    if active != Some(true) {
        return configured(active, None, None);
    }
    configured(
        active,
        selected(w!(
            "Software\\Policies\\Microsoft\\Windows\\Control Panel\\Desktop"
        )),
        selected(w!("Control Panel\\Desktop")),
    )
}

pub(super) fn saver_running() -> bool {
    other_saver(None)
}

fn other_saver(ours: Option<HWND>) -> bool {
    // SAFETY: Static window identifiers; no data is read from the other process.
    (unsafe { FindWindowW(CLASS, SAVER_TITLE) }.is_ok_and(|hwnd| Some(hwnd) != ours))
        || query(SPI_GETSCREENSAVERRUNNING) != Some(false)
}

pub(super) fn desktop_active() -> bool {
    let mut input = BOOL::default();
    // SAFETY: The current thread borrows its desktop handle. UOI_IO writes
    // one BOOL; it does not switch desktops or request access to the lock screen.
    unsafe {
        let Ok(desktop) = GetThreadDesktop(GetCurrentThreadId()) else {
            return false;
        };
        GetUserObjectInformationW(
            HANDLE(desktop.0),
            UOI_IO,
            Some(std::ptr::from_mut(&mut input).cast()),
            size_of::<BOOL>() as u32,
            None,
        )
        .is_ok()
            && input.as_bool()
    }
}

fn idle_ms() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The API returns only a session-local tick count in this buffer.
    unsafe {
        GetLastInputInfo(&mut info).ok().ok()?;
        let elapsed = (GetTickCount64() as u32).wrapping_sub(info.dwTime);
        // Ignore a stale or future timestamp instead of interpreting it as weeks of idle time.
        (elapsed <= i32::MAX as u32).then_some(elapsed)
    }
}

fn unobstructed() -> bool {
    available(None)
}

fn available(ours: Option<HWND>) -> bool {
    // After ShowWindow the Shell can report our own full-screen surface as
    // busy. The initial check must run before showing it. For the immediate
    // handoff, recheck the actual foreground window and all remaining guards.
    if ours.is_none()
        && !matches!(
            // SAFETY: Query-only Shell status. Suppress presentations and exclusive games.
            unsafe { SHQueryUserNotificationState() },
            Ok(QUNS_ACCEPTS_NOTIFICATIONS | QUNS_QUIET_TIME)
        )
    {
        return false;
    }
    desktop_active()
        && !other_saver(ours)
        && win32::display_layout().is_ok_and(|layout| {
            !layout
                .monitors()
                .iter()
                .any(|r| win32::covered(r.origin(), r.size()))
        })
}

fn delay(prefs: Settings) -> u32 {
    u32::from(prefs.get(IdleMinutes)) * 60_000
}

pub(super) fn can_start(prefs: Settings) -> bool {
    prefs.on(IdleSaver)
        && system_saver() == SystemSaver::Off
        && unobstructed()
        && idle_ms().is_some_and(|ms| ms >= delay(prefs))
}

#[derive(Default)]
pub(super) struct Timer {
    attempted: bool,
}

impl Timer {
    pub fn tick(&mut self, prefs: Settings, system: SystemSaver, busy: bool) -> bool {
        if !prefs.on(IdleSaver) {
            self.attempted = false;
            return false;
        }
        self.due(prefs, system, busy, idle_ms(), unobstructed)
    }

    fn due(
        &mut self,
        prefs: Settings,
        system: SystemSaver,
        busy: bool,
        elapsed: Option<u32>,
        available: impl FnOnce() -> bool,
    ) -> bool {
        let Some(ms) = elapsed else {
            return false;
        };
        if ms < delay(prefs) {
            self.attempted = false;
            return false;
        }
        if self.attempted || busy || system != SystemSaver::Off || !available() {
            return false;
        }
        // Don't reopen on every tick after a focus loss or a failed launch.
        self.attempted = true;
        true
    }
}

pub(super) fn open_settings() -> io::Result<()> {
    let mut buf = [0u16; 1024];
    // SAFETY: The system directory is copied to the bounded UTF-16 slice.
    let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    let dir = PathBuf::from(String::from_utf16(&buf[..n]).map_err(io::Error::other)?);
    let _control = Command::new(dir.join("control.exe"))
        .current_dir(dir)
        .arg("desk.cpl,screensaver,@screensaver")
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn none_in_windows_allows_one_minute_timer_despite_active_flag() {
        let mut timer = Timer::default();
        let p = Settings::decode("IdleSaver=1\nIdleMinutes=1\n", true);
        let off = configured(Some(true), Some(false), Some(false));
        assert_eq!(off, SystemSaver::Off);
        assert!(!timer.due(p, off, false, Some(59_999), || true));
        for (policy, user) in [(true, false), (false, true), (true, true)] {
            let on = configured(Some(true), Some(policy), Some(user));
            assert_eq!(on, SystemSaver::On);
            assert!(!timer.due(p, on, false, Some(60_000), || true));
        }
        assert!(timer.due(p, off, false, Some(60_000), || true));
        assert!(!timer.due(p, off, false, Some(61_000), || true));
        assert_eq!(
            configured(Some(true), None, Some(false)),
            SystemSaver::Unknown
        );
        assert_eq!(
            configured(Some(true), Some(false), None),
            SystemSaver::Unknown
        );
        assert_eq!(
            configured(None, Some(false), Some(false)),
            SystemSaver::Unknown
        );
        assert_eq!(configured(Some(false), None, Some(true)), SystemSaver::Off);
    }
    #[test]
    fn windows_has_priority_and_failed_queries_do_not_launch() {
        let mut timer = Timer::default();
        let mut p = Settings::default();
        assert!(!timer.tick(p, SystemSaver::Off, false));
        p.set(IdleSaver, 1);
        for system in [SystemSaver::On, SystemSaver::Unknown] {
            assert!(!timer.due(p, system, false, Some(500_000), || true));
        }
        assert!(!timer.due(p, SystemSaver::Off, false, None, || true));
        assert!(!timer.due(p, SystemSaver::Off, true, Some(500_000), || true));
        assert!(!timer.due(p, SystemSaver::Off, false, Some(500_000), || false));
        assert!(timer.due(p, SystemSaver::Off, false, Some(500_000), || true));
    }
    #[test]
    fn only_one_attempt_per_idle_period() {
        let mut timer = Timer::default();
        let mut p = Settings::default();
        p.set(IdleSaver, 1);
        for (ms, expected) in [
            (299_999, false),
            (300_000, true),
            (350_000, false),
            (10, false),
            (310_000, true),
        ] {
            assert_eq!(
                timer.due(p, SystemSaver::Off, false, Some(ms), || true),
                expected
            );
        }
    }
    #[test]
    #[ignore = "requires an interactive Windows desktop"]
    fn system_queries_use_no_settings_writes() {
        println!(
            "Windows saver: {:?}; free desktop: {}",
            system_saver(),
            unobstructed()
        );
        assert_ne!(system_saver(), SystemSaver::Unknown);
        assert!(query(SPI_GETSCREENSAVERRUNNING).is_some());
        assert!(idle_ms().is_some());
        assert!(desktop_active());
    }
}
