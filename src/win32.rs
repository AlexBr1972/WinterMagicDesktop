//! OS boundary. Keep native handles and callbacks out of the portable core.
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetWindowLongW, IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
    },
};
use windows::core::BOOL;
use winter_magic_desktop::layout::{Layout, Rect};

/// Compare the foreground client area with this specific monitor. A normally
/// maximized window has borders or a title bar and should not suspend the overlay.
pub fn covered((x, y): (i32, i32), size: (u32, u32)) -> bool {
    use windows::Win32::{
        Foundation::POINT, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::*,
    };
    // SAFETY: Query-only calls; every output points to a stack buffer. If the
    // foreground window disappears between calls the overlay stays available.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() || hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        if ["Progman", "WorkerW"]
            .iter()
            .any(|name| class[..n].iter().copied().eq(name.encode_utf16()))
        {
            return false;
        }
        let mut origin = POINT::default();
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect).is_ok()
            && ClientToScreen(hwnd, &mut origin).as_bool()
            && origin.x <= x
            && origin.y <= y
            && origin.x.saturating_add(rect.right) >= x.saturating_add_unsigned(size.0)
            && origin.y.saturating_add(rect.bottom) >= y.saturating_add_unsigned(size.1)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Frame {
    pub id: usize,
    pub rect: RECT,
}

/// Reserve the taskbar's space, including when it is docked on the side.
pub fn work_area(hwnd: HWND) -> Option<RECT> {
    use windows::Win32::Graphics::Gdi::*;
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Read the current work area of the monitor containing our overlay.
    unsafe {
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
            .as_bool()
            .then_some(info.rcWork)
    }
}

/// Geometry in front-to-back order. The handle is only an identity for matching
/// consecutive samples; no window contents, process names or captions are read.
pub fn frames() -> Vec<Frame> {
    let mut frames = Vec::<Frame>::new();
    let data = LPARAM(std::ptr::from_mut(&mut frames) as isize);
    // SAFETY: EnumWindows synchronously passes this pointer to the callback.
    if unsafe { EnumWindows(Some(collect_frame), data) }.is_err() {
        frames.clear();
    }
    frames
}

unsafe extern "system" fn collect_frame(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: The OS supplied the window handle. Attribute buffers match the
    // requested DWORD and RECT. Only this callback accesses the caller's vector.
    unsafe {
        let frames = &mut *(data.0 as *mut Vec<Frame>);
        if frames.len() >= 64
            || !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let mut rect = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked == 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                std::ptr::from_mut(&mut rect).cast(),
                size_of::<RECT>() as u32,
            )
            .is_ok()
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            frames.push(Frame {
                id: hwnd.0 as usize,
                rect,
            });
        }
    }
    BOOL(1)
}

pub fn display_layout() -> Result<Layout, &'static str> {
    let mut monitors = Vec::<Rect>::new();
    // SAFETY: Per-monitor V2 is a predefined DPI context. Restore the previous
    // thread context before handling any errors or returning to the caller.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // Only NULL is an error here; -1 is the valid DPI-unaware context.
    if previous.0.is_null() {
        return Err("Could not select physical display coordinates");
    }
    let data = LPARAM(std::ptr::from_mut(&mut monitors) as isize);
    // SAFETY: Enumeration is synchronous. Only the callback uses the vector
    // during this call, and Windows passes data through unchanged.
    let ok = unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), data) };
    // SAFETY: The saved context came from the same thread above.
    unsafe { SetThreadDpiAwarenessContext(previous) };
    if !ok.as_bool() {
        return Err("Display enumeration failed");
    }
    Layout::new(monitors).ok_or("No active displays found")
}

unsafe extern "system" fn collect_monitor(
    _: HMONITOR,
    _: HDC,
    bounds: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: EnumDisplayMonitors supplies the RECT for this callback and the
    // caller provides exclusive access to the vector until enumeration ends.
    let (bounds, monitors) = unsafe { (&*bounds, &mut *(data.0 as *mut Vec<Rect>)) };
    let Some(rect) = Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom) else {
        return BOOL(0);
    };
    monitors.push(rect);
    BOOL(1)
}
