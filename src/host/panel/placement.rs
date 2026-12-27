//! Keep panel layout and hit testing in the same physical client coordinates.
use super::*;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow,
};

pub(super) const REFIT: u32 = WM_APP + 1;
pub(super) const DISMISS: u32 = WM_APP + 2;

pub(super) unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    // SAFETY: Defer layout until the UI loop owns the surface again. Only a
    // notification is queued; no pointers from a sent message outlive this call.
    unsafe {
        if msg == WM_CLOSE {
            let _ = PostMessageW(Some(hwnd), DISMISS, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        if matches!(
            msg,
            WM_DISPLAYCHANGE
                | WM_DPICHANGED
                | WM_SETTINGCHANGE
                | WM_EXITSIZEMOVE
                | WM_SIZE
                | WM_MOVE
        ) {
            if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                let _ = PostMessageW(Some(hwnd), REFIT, WPARAM(0), LPARAM(0));
            }
            // The shared window procedure exits full-screen sessions on
            // WM_DISPLAYCHANGE. A settings window must retain its draft.
            if matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED) {
                return LRESULT(0);
            }
        }
        window_proc(hwnd, msg, wp, lp)
    }
}

fn work_area(window: Option<HWND>) -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The window is the validated owner or our own HWND. The primary
    // monitor contains the virtual origin. Windows only writes to `info`.
    unsafe {
        let monitor = match window {
            Some(hwnd) => MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(Error::new(E_FAIL, "Monitor work area unavailable"));
        }
    }
    Ok(info.rcWork)
}

/// Compute the outer rectangle, including the native title bar and borders.
/// Center once, then preserve the user's position as far as the work area allows.
fn bounds(area: RECT, frame: (i32, i32), dpi: u32, origin: Option<(i32, i32)>) -> Option<RECT> {
    let w = area.right.checked_sub(area.left)?;
    let h = area.bottom.checked_sub(area.top)?;
    let (fw, fh) = frame;
    if fw < 0 || fh < 0 || w <= fw || h <= fh || dpi == 0 {
        return None;
    }
    let zoom = (f64::from(dpi) / 96.)
        .min(f64::from(w - fw) / f64::from(WIDTH))
        .min(f64::from(h - fh) / f64::from(HEIGHT));
    let width = fw + ((f64::from(WIDTH) * zoom).ceil() as i32).min(w - fw);
    let height = fh + ((f64::from(HEIGHT) * zoom).ceil() as i32).min(h - fh);
    let (x, y) = origin.unwrap_or((area.left + (w - width) / 2, area.top + (h - height) / 2));
    let left = x.clamp(area.left, area.right - width);
    let top = y.clamp(area.top, area.bottom - height);
    Some(RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    })
}

pub(super) fn scale((w, h): (u32, u32)) -> f32 {
    (w as f32 / WIDTH).min(h as f32 / HEIGHT)
}

pub(super) fn pointer(position: LPARAM, scale: f32) -> (f32, f32) {
    // Captured mouse messages can carry negative coordinates outside the client.
    let x = position.0 as i16;
    let y = (position.0 >> 16) as i16;
    (f32::from(x) / scale, f32::from(y) / scale)
}

fn style() -> WINDOW_STYLE {
    WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX
}

pub(super) fn create(class: &WindowClass, owner: Option<HWND>) -> Result<Window> {
    let area = work_area(owner)?;
    // Seed the hidden window on the chosen monitor. Its own per-monitor DPI
    // is authoritative even when the owning application is DPI-unaware.
    let seed = bounds(area, (0, 0), 96, None).ok_or_else(|| Error::from(E_FAIL))?;
    // SAFETY: The class outlives the window; no creation data is attached.
    let window = Window(unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            CLASS,
            w!("Winter Magic Desktop"),
            style(),
            seed.left,
            seed.top,
            seed.right - seed.left,
            seed.bottom - seed.top,
            owner,
            None,
            Some(class.0),
            None,
        )?
    });
    position(window.0, area, true)?;
    Ok(window)
}

pub(super) fn refit(hwnd: HWND) -> Result<(u32, u32)> {
    // SAFETY: Query the panel owned by this UI thread. A notification can
    // remain queued while the window is being minimized.
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return Ok((0, 0));
    }
    position(hwnd, work_area(Some(hwnd))?, false)?;
    client_size(hwnd)
}

fn position(hwnd: HWND, area: RECT, center: bool) -> Result<()> {
    let mut current = RECT::default();
    let mut frame = RECT::default();
    // SAFETY: The window belongs to the current UI thread. The style matches
    // CreateWindowExW, and all output rectangles are local to this call.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        GetWindowRect(hwnd, &mut current)?;
        AdjustWindowRectExForDpi(&mut frame, style(), false, WS_EX_NOREDIRECTIONBITMAP, dpi)?;
        let trim = (frame.right - frame.left, frame.bottom - frame.top);
        let origin = (!center).then_some((current.left, current.top));
        let target = bounds(area, trim, dpi, origin).ok_or_else(|| Error::from(E_FAIL))?;
        // SetWindowPos itself can send WM_SIZE and WM_MOVE.
        if current != target {
            SetWindowPos(
                hwnd,
                None,
                target.left,
                target.top,
                target.right - target.left,
                target.bottom - target.top,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn centers_the_whole_window_on_a_secondary_monitor() {
        let work = area(-1600, -120, 0, 880);
        let frame = bounds(work, (16, 48), 144, None).unwrap();
        assert_eq!(frame, area(-1378, -55, -222, 815));
    }

    #[test]
    fn moving_preserves_a_valid_origin_and_recovers_an_offscreen_window() {
        let work = area(40, 32, 1320, 752);
        let fit = |origin| bounds(work, (12, 36), 96, Some(origin)).unwrap();
        assert_eq!(fit((65, 48)), area(65, 48, 837, 632));
        assert_eq!(fit((-1600, 1100)), area(40, 168, 812, 752));
        assert_eq!(fit((2048, -300)), area(548, 32, 1320, 616));
    }

    #[test]
    fn fits_portrait_and_short_work_areas_at_high_dpi() {
        for (w, h) in [(640, 960), (1024, 520), (800, 560), (3840, 2080)] {
            let outer = bounds(area(0, 0, w, h), (18, 64), 192, None).unwrap();
            assert!(outer.left >= 0 && outer.right <= w);
            assert!(outer.top >= 0 && outer.bottom <= h);
            let cw = (outer.right - outer.left - 18) as u32;
            let ch = (outer.bottom - outer.top - 64) as u32;
            let zoom = scale((cw, ch));
            assert!(zoom > 0. && zoom <= 2.);
            assert!((cw as f32 - WIDTH * zoom).abs() < 1.01);
            assert!((ch as f32 - HEIGHT * zoom).abs() < 1.01);
            assert!(cw == 1520 || cw == (w - 18) as u32 || ch == (h - 64) as u32);
        }
    }

    #[test]
    fn unavailable_geometry_is_rejected_without_invalid_clamping() {
        let work = area(0, 0, 800, 600);
        assert!(bounds(work, (0, 0), 0, None).is_none());
        assert!(bounds(work, (800, 20), 96, None).is_none());
        assert!(bounds(work, (10, 601), 96, None).is_none());
        assert!(bounds(area(i32::MIN, 0, i32::MAX, 100), (0, 0), 96, None).is_none());
    }
}
