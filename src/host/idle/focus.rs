//! Activation is required before a saver may cover an application that could
//! still receive keyboard input. Only the isolated idle child gets a fallback.
use super::*;
use std::{sync::mpsc, thread, time::Duration};
use windows::Win32::System::Threading::AttachThreadInput;

pub(in crate::host) fn foreground() -> HWND {
    // SAFETY: No data from the foreground window is accessed.
    unsafe { GetForegroundWindow() }
}

pub(in crate::host) fn owns_foreground(views: &[View]) -> bool {
    let active = foreground();
    views.iter().any(|view| view.window.0 == active)
}

fn quiet_window(window: HWND, info: &GUITHREADINFO) -> bool {
    let busy = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE | GUI_INMOVESIZE;
    !window.0.is_null()
        && info.hwndActive == window
        && info.hwndCapture.0.is_null()
        && info.hwndMenuOwner.0.is_null()
        && info.hwndMoveSize.0.is_null()
        && (info.flags & busy).0 == 0
}

fn responsive_thread(window: HWND) -> Option<u32> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The OS fills a sized stack structure. WM_NULL carries no data;
    // skip the fallback if the original foreground window is not responding.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        if thread == 0 || thread == GetCurrentThreadId() {
            return None;
        }
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if !quiet_window(window, &info) {
            return None;
        }
        let ok = SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            100,
            None,
        );
        (ok.0 != 0).then_some(thread)
    }
}

fn still_idle(prefs: Settings, previous: HWND) -> bool {
    desktop_active() && foreground() == previous && idle_ms().is_some_and(|ms| ms >= delay(prefs))
}

// A foreground app could stop processing messages even after WM_NULL. Bound
// the synchronous handoff independently of the UI thread. This process owns
// only the automatic saver, never the panel, settings or another application.
fn guard_handoff() -> Option<mpsc::Sender<()>> {
    let (done, wait) = mpsc::channel();
    thread::Builder::new()
        .name("Saver activation".into())
        .spawn(move || {
            if wait.recv_timeout(Duration::from_secs(2)) == Err(mpsc::RecvTimeoutError::Timeout) {
                std::process::exit(5);
            }
        })
        .ok()?;
    Some(done)
}

fn retry(first: HWND, previous: HWND, prefs: Settings) -> std::result::Result<bool, Stage> {
    let Some(thread) = responsive_thread(previous) else {
        return Ok(false);
    };
    // Our own saver title has already been published for the overlay to pause.
    if system_saver() != SystemSaver::Off || !available(Some(first)) {
        return Ok(false);
    }
    let _guard = guard_handoff().ok_or(Stage::FocusDenied)?;
    if !still_idle(prefs, previous) {
        return Ok(false);
    }
    // SAFETY: Both thread IDs come from Windows. The temporary association
    // lasts for one activation of our own window only. Never pump messages,
    // inspect keys or wait for user input while the queues are joined.
    unsafe {
        let current = GetCurrentThreadId();
        if GetWindowThreadProcessId(previous, None) != thread {
            return Ok(false);
        }
        if !AttachThreadInput(current, thread, true).as_bool() {
            return Err(Stage::FocusDenied);
        }
        let proceed = still_idle(prefs, previous);
        if proceed {
            let _ = SetForegroundWindow(first);
        }
        if !AttachThreadInput(current, thread, false).as_bool() {
            // Never enter the message loop with shared input state.
            std::process::exit(6);
        }
        Ok(proceed)
    }
}

/// A changed foreground means another application took over. Never take it
/// back or loop on a refusal. Verify the actual foreground after detaching:
/// the BOOL returned during activation alone doesn't tell us who has focus.
pub(in crate::host) fn activate(
    views: &[View],
    prefs: Settings,
    automatic: bool,
    previous: HWND,
) -> std::result::Result<bool, Stage> {
    let first = views[0].window.0;
    activate_once(
        automatic,
        previous,
        || still_idle(prefs, previous),
        || {
            // SAFETY: The saver has prepared and shown all its windows on this thread.
            unsafe { SetForegroundWindow(first) }.as_bool()
        },
        || owns_foreground(views),
        || retry(first, previous, prefs),
    )
}

fn activate_once(
    automatic: bool,
    previous: HWND,
    still_idle: impl Fn() -> bool,
    request: impl FnOnce() -> bool,
    owns: impl Fn() -> bool,
    retry: impl FnOnce() -> std::result::Result<bool, Stage>,
) -> std::result::Result<bool, Stage> {
    if automatic && !still_idle() {
        return Ok(false);
    }
    let accepted = request();
    if owns() {
        return Ok(true);
    }
    if automatic && !accepted && !previous.0.is_null() && still_idle() {
        let attempted = retry()?;
        if owns() {
            return Ok(true);
        }
        if !attempted {
            return Ok(false);
        }
    }
    if automatic && !still_idle() {
        return Ok(false);
    }
    Err(if accepted {
        Stage::FocusChanged
    } else {
        Stage::FocusDenied
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_retry_idle_denial_and_require_verified_focus() {
        let previous = HWND(std::ptr::dangling_mut());
        let retried = Cell::new(false);
        for success in [true, false] {
            retried.set(false);
            let result = activate_once(
                true,
                previous,
                || true,
                || false,
                || retried.get() && success,
                || {
                    retried.set(true);
                    Ok(true)
                },
            );
            assert!(retried.get());
            assert_eq!(
                result,
                if success {
                    Ok(true)
                } else {
                    Err(Stage::FocusDenied)
                }
            );
        }
        let never = || panic!("unexpected activation retry");
        assert_eq!(
            activate_once(false, previous, || true, || false, || false, never),
            Err(Stage::FocusDenied)
        );
        assert_eq!(
            activate_once(true, previous, || true, || false, || true, never),
            Ok(true)
        );
        assert_eq!(
            activate_once(true, previous, || true, || true, || false, never),
            Err(Stage::FocusChanged)
        );
    }

    #[test]
    fn stop_if_activity_resumes_before_or_during_activation() {
        let previous = HWND(std::ptr::dangling_mut());
        for initially_idle in [true, false] {
            let idle = Cell::new(initially_idle);
            let result = activate_once(
                true,
                previous,
                || idle.get(),
                || {
                    assert!(idle.replace(false));
                    false
                },
                || false,
                || panic!("foreground changed"),
            );
            assert_eq!(result, Ok(false));
        }
        assert_eq!(
            activate_once(true, previous, || true, || false, || false, || Ok(false)),
            Ok(false)
        );
    }

    #[test]
    fn menus_capture_moves_and_changed_foreground_are_excluded() {
        let h = HWND(std::ptr::dangling_mut());
        let mut info = GUITHREADINFO {
            hwndActive: h,
            flags: GUI_CARETBLINKING,
            ..Default::default()
        };
        assert!(quiet_window(h, &info));
        assert!(!quiet_window(HWND::default(), &GUITHREADINFO::default()));
        assert!(!quiet_window(h, &GUITHREADINFO::default()));
        for flags in [
            GUI_INMENUMODE,
            GUI_POPUPMENUMODE,
            GUI_SYSTEMMENUMODE,
            GUI_INMOVESIZE,
        ] {
            info.flags = flags | GUI_CARETBLINKING;
            assert!(!quiet_window(h, &info));
        }
        info.flags = GUI_CARETBLINKING;
        info.hwndCapture = h;
        assert!(!quiet_window(h, &info));
    }
}
