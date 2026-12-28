//! The overlay owns one notification icon across all monitors. A separate
//! hidden owner can receive the Shell's messages while the overlay is paused.
use super::*;
use std::{cell::Cell, process::Command};
use windows::Win32::UI::Shell::*;
use windows::core::PCWSTR;

const CALLBACK: u32 = WM_APP + 14;
pub(super) const ACTION: u32 = WM_APP + 15;
pub(super) const EXIT_PANEL: u32 = WM_APP + 16;
pub(super) const SHOW_ABOUT: u32 = WM_APP + 17;
const SETTINGS: usize = 1;
const EXIT: usize = 2;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
thread_local! {
    static OWNER: Cell<Option<(HWND,u32)>> = const { Cell::new(None) };
}

pub(super) fn icon(instance: HINSTANCE, size: i32) -> Result<HICON> {
    // SAFETY: MAKEINTRESOURCE(1) names the group in build.rs. LR_SHARED icons
    // are owned by Windows and remain available for the lifetime of the class.
    let handle = unsafe {
        LoadImageW(
            Some(instance),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            size,
            size,
            LR_SHARED,
        )?
    };
    Ok(HICON(handle.0))
}

fn notify(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> Result<()> {
    // SAFETY: The icon owner is alive and the Shell copies the structure.
    unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: CALLBACK,
            hIcon: icon(
                HINSTANCE(GetModuleHandleW(None)?.0),
                GetSystemMetrics(SM_CXSMICON),
            )?,
            ..Default::default()
        };
        for (slot, value) in data
            .szTip
            .iter_mut()
            .zip("Winter Magic Desktop".encode_utf16())
        {
            *slot = value;
        }
        if !Shell_NotifyIconW(action, &data).as_bool() {
            return Err(Error::new(E_FAIL, "Cannot update the notification icon"));
        }
        Ok(())
    }
}

pub(super) fn announce(panel: HWND, message: &str) {
    // SAFETY: The Shell copies the bounded text; the icon belongs either to
    // the panel or to the overlay's hidden notification window.
    unsafe {
        let hwnd = FindWindowW(CLASS, w!("WinterMagicDesktop.Tray")).unwrap_or(panel);
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        for (slot, ch) in data
            .szInfoTitle
            .iter_mut()
            .zip("Winter Magic Desktop".encode_utf16())
        {
            *slot = ch;
        }
        for (slot, ch) in data.szInfo.iter_mut().take(255).zip(message.encode_utf16()) {
            *slot = ch;
        }
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

pub(super) struct Tray {
    hwnd: HWND,
    _owned: Option<Window>,
}

impl Tray {
    pub(super) fn new(class: &WindowClass) -> Result<Self> {
        // SAFETY: A hidden top-level window receives the Explorer restart broadcast.
        let window = Window(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("WinterMagicDesktop.Tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(class.0),
                None,
            )?
        });
        let mut tray = Self::attach(window.0)?;
        tray._owned = Some(window);
        Ok(tray)
    }

    // When only the timer is active the panel itself can own the icon. Do
    // not destroy that window when handing the icon back to the overlay.
    pub(super) fn attach(hwnd: HWND) -> Result<Self> {
        // SAFETY: Static, null-terminated message name.
        let restart = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        notify(hwnd, NIM_ADD)?;
        OWNER.set(Some((hwnd, restart)));
        Ok(Self { hwnd, _owned: None })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        OWNER.set(None);
        let _ = notify(self.hwnd, NIM_DELETE);
    }
}

pub(super) fn forward(hwnd: HWND, message: u32, lp: LPARAM) -> bool {
    let Some((owner, restart)) = OWNER.get() else {
        return false;
    };
    if hwnd != owner {
        return false;
    }
    if message == CALLBACK {
        if matches!(
            lp.0 as u32,
            WM_LBUTTONUP
                | WM_RBUTTONUP
                | WM_CONTEXTMENU
                | NIN_SELECT
                | NIN_KEYSELECT
                | NIN_BALLOONUSERCLICK
        ) {
            // SAFETY: Defer menu handling to the pump, including sent callbacks.
            unsafe {
                let _ = PostMessageW(Some(hwnd), ACTION, WPARAM(0), lp);
            }
        }
        return true;
    }
    if restart != 0 && message == restart {
        let _ = notify(hwnd, NIM_ADD);
        return true;
    }
    false
}

fn menu(hwnd: HWND, ru: bool) -> Result<usize> {
    // SAFETY: The menu is transient and destroyed on both selection and failure.
    unsafe {
        let menu = CreatePopupMenu()?;
        let result = (|| {
            AppendMenuW(
                menu,
                MF_STRING,
                SETTINGS,
                if ru {
                    w!("Настройки…")
                } else {
                    w!("Settings…")
                },
            )?;
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(
                menu,
                MF_STRING,
                EXIT,
                if ru { w!("Выход") } else { w!("Exit") },
            )?;
            let mut pt = POINT::default();
            GetCursorPos(&mut pt)?;
            let _ = SetForegroundWindow(hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                pt.x,
                pt.y,
                None,
                hwnd,
                None,
            )
            .0;
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(selected as usize)
        })();
        let _ = DestroyMenu(menu);
        result
    }
}

#[cfg(test)]
pub(super) fn check_callbacks(hwnd: HWND) {
    OWNER.set(Some((hwnd, 0)));
    for event in [
        WM_LBUTTONUP,
        WM_RBUTTONUP,
        WM_CONTEXTMENU,
        NIN_KEYSELECT,
        NIN_BALLOONUSERCLICK,
    ] {
        let mut msg = MSG::default();
        // SAFETY: Exercise only our test window, without publishing a tray icon.
        unsafe {
            SendMessageW(
                hwnd,
                CALLBACK,
                Some(WPARAM(1)),
                Some(LPARAM(event as isize)),
            );
            assert!(PeekMessageW(&mut msg, Some(hwnd), ACTION, ACTION, PM_REMOVE).as_bool());
        }
        assert_eq!(msg.lParam.0 as u32, event);
    }
    OWNER.set(None);
}

pub(super) fn panel_window() -> Option<HWND> {
    // SAFETY: Only our settings panel has this class/title pair.
    unsafe { FindWindowW(CLASS, w!("Winter Magic Desktop")).ok() }
}

pub(super) fn restore(hwnd: HWND) {
    // SAFETY: Show and focus the existing panel without blocking its UI thread.
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(super) fn handle(hwnd: HWND, event: u32, ru: bool) -> Result<bool> {
    if OWNER.get().is_none_or(|(owner, _)| owner != hwnd) {
        return Ok(false);
    }
    let selected = match event {
        WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => SETTINGS,
        WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd, ru)?,
        _ => return Ok(false),
    };
    match (selected, panel_window()) {
        (SETTINGS, Some(window)) => {
            if event == NIN_BALLOONUSERCLICK {
                // SAFETY: Only ask the panel to show its update status, never open a URL.
                unsafe {
                    let _ = PostMessageW(Some(window), SHOW_ABOUT, WPARAM(0), LPARAM(0));
                }
            }
            restore(window);
        }
        (SETTINGS, None) => {
            let _panel = Command::new(std::env::current_exe()?)
                .arg("/c")
                .env_remove("WINTERMAGIC_PREVIEW")
                .spawn()?;
        }
        (EXIT, Some(window)) if window != hwnd => {
            // Let the settings panel ask about unsaved changes. It will stop
            // the overlay on confirmed exit; cancellation keeps both running.
            // SAFETY: Pointer-free request to the existing panel.
            unsafe {
                PostMessageW(Some(window), EXIT_PANEL, WPARAM(0), LPARAM(0))?;
            }
            return Ok(false);
        }
        _ => {}
    }
    Ok(selected == EXIT)
}
