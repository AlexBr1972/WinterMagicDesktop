//! The timer child reports at most one small record, only on failure. No window
//! titles, user input, paths or system error text go into the diagnostic log.
use super::*;
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    Spawn,
    Startup,
    Class,
    Graphics,
    Displays,
    Surface,
    FirstFrame,
    FrameTimer,
    WindowTitle,
    FocusDenied,
    FocusChanged,
    Playback,
    Exit,
    Wait,
}

use Stage::*;
const CHILD: &[Stage] = &[
    Startup,
    Class,
    Graphics,
    Displays,
    Surface,
    FirstFrame,
    FrameTimer,
    WindowTitle,
    FocusDenied,
    FocusChanged,
    Playback,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Failure {
    pub stage: Stage,
    pub code: u32,
}

impl Stage {
    pub fn report(self, automatic: bool) -> impl FnOnce(&Error) {
        move |error| {
            if automatic {
                // stdout is a private pipe for --idle-saver. Keep stderr independent
                // (e.g. hardware initialization may fail and WARP may succeed).
                let _ = Failure {
                    stage: self,
                    code: error.code().0 as u32,
                }
                .send(io::stdout());
            }
        }
    }

    fn label(self, ru: bool) -> &'static str {
        let (r, e) = match self {
            Spawn => (
                "не удалось запустить процесс",
                "could not start the process",
            ),
            Startup => ("инициализация процесса", "process initialization"),
            Class => ("регистрация окна", "window class registration"),
            Graphics => ("запуск графики", "graphics initialization"),
            Displays => ("определение мониторов", "display enumeration"),
            Surface => ("создание окна и поверхности", "window and surface creation"),
            FirstFrame => ("отрисовка первого кадра", "first frame rendering"),
            FrameTimer => ("запуск таймера анимации", "animation timer setup"),
            WindowTitle => ("установка имени окна", "setting the window title"),
            FocusDenied => (
                "Windows не передала фокус заставке",
                "Windows denied focus to the screen saver",
            ),
            FocusChanged => (
                "после активации у заставки нет фокуса",
                "focus lost after activation",
            ),
            Playback => ("ошибка во время показа", "error during playback"),
            Exit => (
                "процесс завершился без отчёта",
                "process exited without a report",
            ),
            Wait => (
                "не удалось получить код выхода",
                "could not read the exit code",
            ),
        };
        if ru { r } else { e }
    }
}

impl Failure {
    fn send(self, mut out: impl Write) -> io::Result<()> {
        writeln!(out, "{} {:08X}", self.stage as u8, self.code)
    }

    fn read(input: impl Read) -> Option<Self> {
        let mut record = String::new();
        input.take(32).read_to_string(&mut record).ok()?;
        let (tag, hex) = record.strip_suffix('\n')?.split_once(' ')?;
        let tag = tag.parse::<u8>().ok()?;
        let stage = *CHILD.iter().find(|&&stage| stage as u8 == tag)?;
        let code = u32::from_str_radix(hex, 16).ok()?;
        (hex.len() == 8).then_some(Self { stage, code })
    }

    pub fn os(stage: Stage, e: &io::Error) -> Self {
        Self {
            stage,
            code: e.raw_os_error().unwrap_or_default() as u32,
        }
    }

    pub fn finished(exit: io::Result<Option<i32>>, input: Option<impl Read>) -> Option<Self> {
        match exit {
            Ok(Some(0)) => None,
            Ok(Some(code)) => input.and_then(Self::read).or(Some(Self {
                stage: Exit,
                code: code as u32,
            })),
            Ok(None) => Some(Self {
                stage: Wait,
                code: 0,
            }),
            Err(e) => Some(Self::os(Wait, &e)),
        }
    }

    pub fn message(self, ru: bool) -> String {
        let title = if ru { "Таймер" } else { "Idle timer" };
        // SetForegroundWindow has a BOOL result, no documented GetLastError.
        let detail = match self.stage {
            FocusDenied => "SetForegroundWindow = 0".into(),
            FocusChanged => "SetForegroundWindow ≠ 0 · GetForegroundWindow".into(),
            Spawn | Wait if self.code == 0 => String::new(),
            Spawn | Wait => format!("Win32: {}", self.code),
            Exit => format!("Exit: 0x{:08X}", self.code),
            _ => format!("HRESULT: 0x{:08X}", self.code),
        };
        format!("{title}: {}.\n{detail}", self.stage.label(ru))
    }

    pub fn log(self, exe: &Path) {
        let path = exe.with_file_name("WinterMagicDesktop.idle.log");
        // Only an explicitly provisioned diagnostic folder has this file.
        let Ok(mut log) = OpenOptions::new().append(true).open(path) else {
            return;
        };
        // SAFETY: GetLocalTime returns a value and takes no pointers.
        let t = unsafe { GetLocalTime() };
        let _ = writeln!(
            log,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {:?} {}",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            self.stage,
            self.message(false).replace('\n', "; ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_reports_survive_a_pipe_and_keep_the_native_code() {
        for &stage in CHILD {
            let failure = Failure {
                stage,
                code: 0x887a0005,
            };
            let (rx, tx) = io::pipe().unwrap();
            failure.send(tx).unwrap();
            assert_eq!(Failure::finished(Ok(Some(1)), Some(rx)), Some(failure));
            for ru in [true, false] {
                let message = failure.message(ru);
                assert_eq!(message.lines().count(), 2);
                match stage {
                    FocusDenied => assert!(message.contains("SetForegroundWindow = 0")),
                    FocusChanged => assert!(message.contains("GetForegroundWindow")),
                    _ => assert!(message.contains("0x887A0005")),
                }
            }
        }
    }

    #[test]
    fn normal_exit_stays_silent_and_abnormal_exit_falls_back_to_process_code() {
        assert_eq!(Failure::finished(Ok(Some(0)), Some(io::empty())), None);
        for data in ["", "1 8000", "255 80004005\n", "garbage"] {
            let exit = 0xc0000005_u32;
            let failure = Failure::finished(Ok(Some(exit as i32)), Some(data.as_bytes())).unwrap();
            assert_eq!(failure.stage, Exit);
            assert!(failure.message(true).contains("0xC0000005"));
        }
        let error = io::Error::from_raw_os_error(5);
        assert!(
            Failure::os(Spawn, &error)
                .message(true)
                .contains("Win32: 5")
        );
        assert_eq!(
            Failure::finished(Err(error), None::<&[u8]>).unwrap().stage,
            Wait
        );
    }

    #[test]
    fn logging_only_appends_to_an_opted_in_folder() {
        let dir = std::env::temp_dir().join(format!("idle-diagnostic-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("WinterMagicDesktop.exe");
        let log = dir.join("WinterMagicDesktop.idle.log");
        let failure = Failure {
            stage: FocusDenied,
            code: E_FAIL.0 as u32,
        };
        failure.log(&exe);
        assert!(!log.exists());
        std::fs::write(&log, "previous\n").unwrap();
        failure.log(&exe);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.starts_with("previous\n"));
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("FocusDenied") && text.contains("SetForegroundWindow = 0"));
        assert!(!text.contains("80004005"));
        std::fs::remove_file(log).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
