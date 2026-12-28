//! Wait on this panel's children and the UI queue together.
use super::*;
use idle::diagnostics::Failure;
use std::{
    os::windows::io::AsRawHandle,
    process::{Child, Command, Stdio},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Status {
    #[default]
    Idle,
    Running,
    TimerRunning,
    HotkeyBusy,
    Failed,
    TimerFailed(Failure),
}

impl Status {
    pub(super) fn running(self) -> bool {
        matches!(self, Self::Running | Self::TimerRunning)
    }

    pub(super) fn finished(desktop: bool, code: Option<i32>) -> Self {
        match code {
            Some(0) => Self::Idle,
            Some(n) if desktop && n == i32::from(HOTKEY_BUSY_EXIT) => Self::HotkeyBusy,
            _ => Self::Failed,
        }
    }
}

pub(super) enum Event {
    Message(MSG),
    Finished { desktop: bool, status: Status },
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Desktop,
    Preview,
    Timer,
}

impl Kind {
    fn desktop(self) -> bool {
        self == Self::Desktop
    }
}

#[derive(Default)]
pub(super) struct Previews(Vec<(Kind, Child)>);

fn preview_command(exe: &Path, desktop: bool, prefs: Settings) -> Command {
    let mut command = Command::new(exe);
    let arg = if desktop {
        "--try-desktop"
    } else {
        "--try-saver"
    };
    command.arg(arg).env(PREVIEW_CONFIG, prefs.encode());
    command
}

impl Previews {
    pub(super) fn shutdown(&mut self) -> Result<()> {
        // The overlay can also have been started independently via --desktop.
        if let Some(hwnd) = overlay_window() {
            // SAFETY: Private stop request, no pointers across processes.
            unsafe {
                let _ = PostMessageW(Some(hwnd), STOP_OVERLAY, WPARAM(0), LPARAM(0));
            }
        }
        for (kind, child) in &mut self.0 {
            let title = if kind.desktop() {
                OVERLAY_TITLE
            } else {
                SAVER_TITLE
            };
            let mut sent = false;
            let start = Instant::now();
            while child.try_wait()?.is_none() {
                if start.elapsed().as_secs() >= 5 {
                    return Err(Error::new(E_FAIL, "Child did not close"));
                }
                if !sent {
                    // SAFETY: A child may still be creating its window. Only send
                    // WM_CLOSE to the matching process, never another saver.
                    unsafe {
                        let mut pid = 0;
                        if let Ok(hwnd) = FindWindowW(CLASS, title) {
                            GetWindowThreadProcessId(hwnd, Some(&mut pid));
                            if pid == child.id() {
                                sent = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
                                    .is_ok();
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        Ok(())
    }

    pub(super) fn idle(&mut self, exe: &Path) -> io::Result<()> {
        if self.0.iter().any(|(kind, _)| !kind.desktop()) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let child = Command::new(exe)
            .arg("--idle-saver")
            .env_remove(PREVIEW_CONFIG)
            .stdout(Stdio::piped())
            .spawn()?;
        // SAFETY: Grant only our newly started saver the panel's activation
        // rights, if any. Windows can decline when the panel is in the tray.
        unsafe {
            let _ = AllowSetForegroundWindow(child.id());
        }
        self.0.push((Kind::Timer, child));
        Ok(())
    }

    pub(super) fn start(&mut self, exe: &Path, desktop: bool, prefs: Settings) -> io::Result<()> {
        if self.0.iter().any(|(kind, _)| kind.desktop() == desktop) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let child = preview_command(exe, desktop, prefs).spawn()?;
        self.0.push((
            if desktop {
                Kind::Desktop
            } else {
                Kind::Preview
            },
            child,
        ));
        Ok(())
    }

    pub(super) fn next_event(&mut self) -> Result<Event> {
        let mut msg = MSG::default();
        if self.0.is_empty() {
            // SAFETY: Normal UI thread queue. GetMessageW also retrieves WM_QUIT.
            return match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
                -1 => Err(Error::from_thread()),
                _ => Ok(Event::Message(msg)),
            };
        }
        let mut handles = [HANDLE::default(); 2];
        for (slot, (_, child)) in handles.iter_mut().zip(&self.0) {
            *slot = HANDLE(child.as_raw_handle());
        }
        let active = &handles[..self.0.len()];
        loop {
            // SAFETY: The children own these process handles throughout the wait.
            // Include previously seen input so queued messages from modal loops
            // cannot be stranded.
            let event = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(active),
                    u32::MAX,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if event == WAIT_FAILED {
                return Err(Error::from_thread());
            }
            let index = (event.0 - WAIT_OBJECT_0.0) as usize;
            if index < active.len() {
                let (kind, mut child) = self.0.swap_remove(index);
                let desktop = kind.desktop();
                // A signalled process has already exited; this cannot stall the UI.
                let code = child.wait().map(|exit| exit.code());
                let status = if kind == Kind::Timer {
                    Failure::finished(code, child.stdout.take())
                        .map_or(Status::Idle, Status::TimerFailed)
                } else {
                    Status::finished(desktop, code.ok().flatten())
                };
                return Ok(Event::Finished { desktop, status });
            }
            // SAFETY: Only the current UI thread's queue is read. A sent message
            // can wake the wait without leaving a posted message to retrieve.
            if unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                return Ok(Event::Message(msg));
            }
        }
    }
}

#[test]
fn preview_command_round_trips_both_modes_without_spawning() {
    use winter_magic_desktop::launch::parse;

    let exe = Path::new("тест панели/WinterMagicDesktop.scr");
    let mut prefs = Settings::default();
    prefs.set(Privacy, 1);
    prefs.set(Opacity, 42);
    for (desktop, expected) in [(false, Launch::TrySaver), (true, Launch::TryDesktop)] {
        let command = preview_command(exe, desktop, prefs);
        assert_eq!(command.get_program(), exe.as_os_str());
        let args: Vec<_> = command.get_args().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(parse(&args), Ok(expected));
        let mut vars = command.get_envs();
        let (key, value) = vars.next().unwrap();
        assert_eq!(key, PREVIEW_CONFIG);
        assert_eq!(
            draft(value.unwrap().to_str().unwrap(), prefs.ru).unwrap(),
            prefs
        );
        assert!(vars.next().is_none());
    }
}
