//! The sign-in setting belongs to this user and this copy, never to a portable INI.
use super::*;
use std::{
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::PathBuf,
};
use windows::{
    Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
        System::{
            Registry::*,
            WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
        },
    },
    core::PCWSTR,
};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("WinterMagicDesktop");

fn command(exe: &Path) -> io::Result<Vec<u16>> {
    let mut text = vec![b'"' as u16];
    text.extend(exe.as_os_str().encode_wide());
    text.extend("\" --startup\0".encode_utf16());
    if !exe.is_absolute()
        || text.len() > 260
        || !exe
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(text)
}

fn registered() -> io::Result<Option<Vec<u16>>> {
    let mut data = [0u16; 261];
    let mut bytes = size_of_val(&data) as u32;
    // SAFETY: Fixed UTF-16 names and bounded local output buffer. Only REG_SZ is accepted.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        ERROR_SUCCESS if bytes.is_multiple_of(2) => Ok(Some(data[..bytes as usize / 2].to_vec())),
        ERROR_SUCCESS => Err(io::ErrorKind::InvalidData.into()),
        error => Err(io::Error::from_raw_os_error(error.0 as i32)),
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) enum Registration {
    #[default]
    Off,
    Here,
    Other(PathBuf),
    Unavailable,
}

pub(super) fn read(exe: &Path) -> Registration {
    classify(exe, registered())
}

fn classify(exe: &Path, entry: io::Result<Option<Vec<u16>>>) -> Registration {
    let Ok(expected) = command(exe) else {
        return Registration::Unavailable;
    };
    match entry {
        Ok(None) => Registration::Off,
        Ok(Some(value)) if value == expected => Registration::Here,
        Ok(Some(value)) => previous_exe(&value, exe)
            .map(Registration::Other)
            .unwrap_or(Registration::Unavailable),
        Err(_) => Registration::Unavailable,
    }
}

fn write_registration(command: Option<&[u16]>) -> io::Result<()> {
    // SAFETY: Only our named value under HKCU. The quoted, NUL-terminated
    // command is live for the call and the size includes its terminator.
    let code = unsafe {
        if let Some(data) = command {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                KEY,
                NAME,
                REG_SZ.0,
                Some(data.as_ptr().cast()),
                size_of_val(data) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME)
        }
    };
    code.ok().map_err(io::Error::other)
}

// Recognize only the exact command written by this app. Never interpret an
// arbitrary command line or follow a network/device path from the registry.
fn previous_exe(value: &[u16], current: &Path) -> Option<PathBuf> {
    let text = String::from_utf16(value).ok()?;
    let path = text.strip_prefix('"')?.strip_suffix("\" --startup\0")?;
    if !path.as_bytes().first()?.is_ascii_alphabetic() || !path.get(1..)?.starts_with(":\\") {
        return None;
    }
    for part in path[3..].split('\\') {
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(['"', '/', ':', '*', '?', '<', '>', '|'])
            || part.chars().any(char::is_control)
        {
            return None;
        }
    }
    let old = PathBuf::from(path);
    let name = old.file_name()?;
    if !name.eq_ignore_ascii_case("WinterMagicDesktop.exe")
        && !name.eq_ignore_ascii_case(current.file_name()?)
    {
        return None;
    }
    (command(&old).ok()? == value && old != current).then_some(old)
}

fn missing_on_local_drive(path: &Path) -> bool {
    let mut components = path.components();
    let mut prefix: PathBuf = components.by_ref().take(2).collect();
    // SAFETY: previous_exe accepts only an absolute drive-letter path. The
    // NUL-terminated drive root lives for the duration of this query.
    let kind = unsafe { GetDriveTypeW(&HSTRING::from(prefix.as_os_str())) };
    if !matches!(kind, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK) || !prefix.is_dir() {
        return false;
    }
    for part in components {
        prefix.push(part);
        match prefix.symlink_metadata() {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            _ => return false,
        }
    }
    false
}

fn repair(
    exe: &Path,
    mut load: impl FnMut() -> io::Result<Option<Vec<u16>>>,
    mut missing: impl FnMut(&Path) -> bool,
    confirm: impl FnOnce(&Path) -> bool,
    apply: impl FnOnce(&[u16]) -> io::Result<()>,
) -> io::Result<bool> {
    let new = command(exe)?;
    let Some(before) = load()? else {
        return Ok(false);
    };
    let Some(old) = previous_exe(&before, exe) else {
        return Ok(false);
    };
    if !missing(&old) || !confirm(&old) {
        return Ok(false);
    }
    // The old drive, file or registration could have changed during the dialog.
    if !missing(&old) || load()?.as_deref() != Some(before.as_slice()) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    apply(&new)?;
    Ok(true)
}

pub(super) fn offer_move(hwnd: HWND, exe: &Path, ru: bool) -> io::Result<bool> {
    repair(
        exe,
        registered,
        missing_on_local_drive,
        |old| {
            let message = if ru {
                format!(
                    "Программа не найдена по прежнему пути:\n{}\n\nОбновить путь автозагрузки Windows?\nПри входе будет запускаться эта копия:\n{}",
                    old.display(),
                    exe.display()
                )
            } else {
                format!(
                    "The app is missing from its previous location:\n{}\n\nUpdate the Windows startup path?\nThis copy will start at sign-in:\n{}",
                    old.display(),
                    exe.display()
                )
            };
            // SAFETY: The settings window owns the dialog. Only an explicit Yes
            // authorizes this change, independently of any INI preferences.
            unsafe {
                MessageBoxW(
                    Some(hwnd),
                    &HSTRING::from(message),
                    w!("Winter Magic Desktop"),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                ) == IDYES
            }
        },
        |data| write_registration(Some(data)),
    )
}

pub(super) fn confirm_replacement(old: &Path, ru: bool) -> io::Result<bool> {
    let exe = env::current_exe()?;
    let message = if ru {
        format!(
            "В автозагрузке уже указана другая копия программы:\n{}\n\nЗаменить её текущей копией?\n{}\n\nНовый путь вступит в силу после сохранения настроек.",
            old.display(),
            exe.display()
        )
    } else {
        format!(
            "Windows starts another copy at sign-in:\n{}\n\nSwitch to this copy instead?\n{}\n\nThe new path takes effect when you save your settings.",
            old.display(),
            exe.display()
        )
    };
    // SAFETY: Modal question owned by the panel; no registry changes here.
    Ok(unsafe {
        MessageBoxW(
            tray::panel_window(),
            &HSTRING::from(message),
            w!("Winter Magic Desktop"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    })
}

pub(super) fn save(
    previous: &Registration,
    enabled: bool,
    write: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let here = command(&env::current_exe()?)?;
    let before = match previous {
        Registration::Off => None,
        Registration::Here => Some(here.clone()),
        Registration::Other(path) if enabled => Some(command(path)?),
        _ => return Err(io::ErrorKind::PermissionDenied.into()),
    };
    persist(
        before.as_deref(),
        enabled.then_some(&here),
        registered,
        write_registration,
        write,
    )
}

fn persist(
    before: Option<&[u16]>,
    after: Option<&[u16]>,
    mut load: impl FnMut() -> io::Result<Option<Vec<u16>>>,
    mut apply: impl FnMut(Option<&[u16]>) -> io::Result<()>,
    write: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    // Only replace the exact command the user saw. A third copy may have
    // registered itself while the settings panel was open.
    if load()?.as_deref() != before {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    apply(after)?;
    if let Err(error) = write() {
        if load()?.as_deref() == after {
            apply(before)?;
        }
        return Err(error);
    }
    Ok(())
}

#[test]
fn moving_the_folder_requires_confirmation_and_keeps_the_startup_argument() -> io::Result<()> {
    use std::fs;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("тест переноса {}", std::process::id()));
    let from = dir.join("Прежняя папка");
    let to = dir.join("Новая папка");
    fs::create_dir(&dir)?;
    fs::create_dir(&from)?;
    let old = from.join("WinterMagicDesktop.exe");
    let current = to.join("WinterMagicDesktop.exe");
    // This is a data-only placeholder. Neither file is run and the test uses
    // an in-memory registration, never the user's actual Windows startup key.
    fs::write(&old, [])?;
    assert_eq!(previous_exe(&command(&old)?, &current).as_ref(), Some(&old));
    let load = || command(&old).map(Some);
    assert!(!repair(
        &current,
        load,
        missing_on_local_drive,
        |_| panic!("existing copy"),
        |_| panic!("unexpected write")
    )?);
    fs::rename(&from, &to)?;
    assert!(missing_on_local_drive(&old));
    assert!(!repair(
        &current,
        load,
        missing_on_local_drive,
        |_| false,
        |_| panic!("declined")
    )?);
    let mut written = Vec::new();
    assert!(repair(
        &current,
        load,
        missing_on_local_drive,
        |path| path == old,
        |value| {
            written.extend_from_slice(value);
            Ok(())
        }
    )?);
    assert_eq!(written, command(&current)?);
    assert!(!missing_on_local_drive(&current));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn unknown_commands_and_network_locations_are_never_probed() {
    let current = Path::new(r"C:\App\WinterMagicDesktop.exe");
    let mut values = vec![None, Some(command(current).unwrap())];
    for text in [
        r#""C:\old\Other.exe" --startup"#,
        r#""C:\old\WinterMagicDesktop.exe" --startup --desktop"#,
        r#""C:\old\..\WinterMagicDesktop.exe" --startup"#,
        r#""\\server\folder\WinterMagicDesktop.exe" --startup"#,
        r#""\\?\C:\old\WinterMagicDesktop.exe" --startup"#,
        r#""C:\old\WinterMagicDesktop.exe""#,
        r#"C:\old\WinterMagicDesktop.exe --startup"#,
    ] {
        values.push(Some(text.encode_utf16().chain([0]).collect()));
    }
    for value in values {
        assert!(
            !repair(
                current,
                || Ok(value.clone()),
                |_| panic!("unexpected probe"),
                |_| panic!("unexpected dialog"),
                |_| panic!("unexpected write")
            )
            .unwrap()
        );
    }
}

#[test]
fn changes_during_the_dialog_abort_the_move() {
    let current = Path::new(r"C:\App\WinterMagicDesktop.exe");
    let original = command(Path::new(r"C:\Old\WinterMagicDesktop.exe")).unwrap();
    let mut registration = Some(original.clone());
    assert!(
        repair(
            current,
            || Ok(registration.take()),
            |_| true,
            |_| true,
            |_| panic!("registration was removed")
        )
        .is_err()
    );
    let mut missing = [true, false].into_iter();
    assert!(
        repair(
            current,
            || Ok(Some(original.clone())),
            |_| missing.next().unwrap(),
            |_| true,
            |_| panic!("file returned")
        )
        .is_err()
    );
    let denied = repair(
        current,
        || Ok(Some(original.clone())),
        |_| true,
        |_| true,
        |_| Err(io::ErrorKind::PermissionDenied.into()),
    );
    assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn classify_distinguishes_another_copy_from_an_unknown_command() {
    let exe = Path::new(r"C:\New\WinterMagicDesktop.exe");
    let old = Path::new(r"C:\Old\WinterMagicDesktop.exe");
    assert_eq!(classify(exe, Ok(None)), Registration::Off);
    assert_eq!(classify(exe, command(exe).map(Some)), Registration::Here);
    assert_eq!(
        classify(exe, command(old).map(Some)),
        Registration::Other(old.into())
    );
    assert_eq!(
        classify(exe, command(Path::new(r"C:\Old\Other.exe")).map(Some)),
        Registration::Unavailable
    );
    assert_eq!(
        classify(exe, Err(io::ErrorKind::PermissionDenied.into())),
        Registration::Unavailable
    );
}

#[test]
fn save_replaces_only_the_approved_entry_and_rolls_back_on_ini_failure() {
    use std::cell::RefCell;
    let old = command(Path::new(r"C:\Прежняя папка\WinterMagicDesktop.exe")).unwrap();
    let new = command(Path::new(r"C:\Новая папка\WinterMagicDesktop.exe")).unwrap();
    for (before, after) in [
        (Some(old.as_slice()), Some(new.as_slice())),
        (None, Some(new.as_slice())),
        (Some(new.as_slice()), None),
    ] {
        let entry = RefCell::new(before.map(<[u16]>::to_vec));
        let load = || Ok(entry.borrow().clone());
        let apply = |data: Option<&[u16]>| {
            *entry.borrow_mut() = data.map(<[u16]>::to_vec);
            Ok(())
        };
        let denied = || Err(io::ErrorKind::PermissionDenied.into());
        assert!(
            persist(
                before,
                after,
                load,
                |_| denied(),
                || panic!("unexpected INI write")
            )
            .is_err()
        );
        assert!(persist(before, after, load, apply, denied).is_err());
        assert_eq!(entry.borrow().as_deref(), before);
        persist(before, after, load, apply, || Ok(())).unwrap();
        assert_eq!(entry.borrow().as_deref(), after);
    }
    let mismatch = persist(
        Some(&old),
        Some(&new),
        || Ok(None),
        |_| panic!("stale confirmation"),
        || panic!("unexpected INI write"),
    );
    assert_eq!(mismatch.unwrap_err().kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn sign_in_command_quotes_unicode_and_limits_paths() {
    let path = Path::new(r"C:\Зимний лес\WinterMagicDesktop.exe");
    assert_eq!(
        String::from_utf16(&command(path).unwrap()).unwrap(),
        "\"C:\\Зимний лес\\WinterMagicDesktop.exe\" --startup\0"
    );
    assert!(command(Path::new("relative.exe")).is_err());
    assert!(command(&path.with_extension("scr")).is_err());
    assert!(command(&path.with_file_name(format!("{}.exe", "x".repeat(260)))).is_err());
}
