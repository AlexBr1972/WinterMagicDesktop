//! One UI thread owns the composition device, windows and message queue.
mod idle;
mod live;
mod panel;
mod scene;
#[cfg(test)]
mod tests;
mod tray;

use crate::{
    audio::Player,
    graphics::{Graphics, Surface},
    win32,
};
use idle::diagnostics::Stage;
use std::{num::NonZeroUsize, time::Instant};
use windows::Win32::{
    Foundation::*,
    System::{Com::*, LibraryLoader::GetModuleHandleW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::core::{Error, Result, w};
use winter_magic_desktop::{
    launch::Launch,
    settings::{Key::*, Settings},
};

const CLASS: windows::core::PCWSTR = w!("WinterMagicDesktop.Surface");
const EXIT_HOTKEY: i32 = 1;
const FRAME_TIMER: usize = 1;
#[cfg(not(test))]
const OVERLAY_TITLE: windows::core::PCWSTR = w!("WinterMagicDesktop.Overlay.v2");
#[cfg(test)]
const OVERLAY_TITLE: windows::core::PCWSTR = w!("WinterMagicDesktop.Overlay.Test");
const STOP_OVERLAY: u32 = WM_APP + 12;
#[cfg(not(test))]
const SAVER_TITLE: windows::core::PCWSTR = w!("WinterMagicDesktop.Saver");
#[cfg(test)]
const SAVER_TITLE: windows::core::PCWSTR = w!("WinterMagicDesktop.Saver.Test");
pub(crate) const HOTKEY_BUSY_EXIT: u8 = 4;

/// Only the panel's desktop child uses this exit code to explain why startup failed.
pub(crate) fn failure_exit(command: Launch, error: &Error) -> u8 {
    if command == Launch::TryDesktop
        && error.code() == windows::core::HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0)
    {
        HOTKEY_BUSY_EXIT
    } else {
        1
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Saver,
    Desktop,
    Preview(HWND),
}

fn parent_window(value: NonZeroUsize) -> Result<HWND> {
    let hwnd = HWND(value.get() as *mut _);
    // SAFETY: IsWindow validates the untrusted numeric handle without dereferencing it.
    if unsafe {
        IsWindow(Some(hwnd)).as_bool() && hwnd != GetDesktopWindow() && hwnd != GetShellWindow()
    } {
        Ok(hwnd)
    } else {
        Err(Error::new(E_INVALIDARG, "Invalid parent window"))
    }
}

pub fn run(command: Launch) -> Result<()> {
    // SAFETY: No windows have been created on this thread yet. The matching
    // restoration happens after all views, devices and the class have dropped.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
        .inspect_err(Stage::Startup.report(command == Launch::IdleSaver))?;
    // SAFETY: Set only this thread's DPI context, leaving the parent unchanged.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let result = if previous.0.is_null() {
        Err(Error::from_thread()).inspect_err(Stage::Startup.report(command == Launch::IdleSaver))
    } else {
        panel::dispatch(command)
    };
    // SAFETY: Same thread as initialization; a null context means nothing changed.
    unsafe {
        if !previous.0.is_null() {
            SetThreadDpiAwarenessContext(previous);
        }
        CoUninitialize();
    }
    result
}

struct WindowClass(HINSTANCE);

impl WindowClass {
    fn register(procedure: WNDPROC) -> Result<Self> {
        // SAFETY: The module and window procedure outlive every window in the class.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: procedure,
                hIcon: tray::icon(instance, GetSystemMetrics(SM_CXICON))?,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            Ok(Self(instance))
        }
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        // SAFETY: The session drops its windows before unregistering this class.
        unsafe {
            let _ = UnregisterClassW(CLASS, Some(self.0));
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Arguments come directly from the window manager. No Rust pointers
    // are stored in the HWND; sent messages may arrive during creation or teardown.
    unsafe {
        if tray::forward(hwnd, msg, lp) {
            return LRESULT(0);
        }
        match msg {
            WM_CLOSE | WM_DESTROY | WM_DISPLAYCHANGE => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            // A saver must not remain over a different application receiving input.
            WM_ACTIVATEAPP
                if wp.0 == 0
                    && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
                    && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
                    && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 == 0 =>
            {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_NCHITTEST if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 => {
                LRESULT(HTTRANSPARENT as isize)
            }
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: This window was created on this thread. A preview may already
        // have been destroyed by its parent.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

struct View {
    // Fields drop in declaration order: release composition before HWND.
    surface: Surface,
    window: Window,
    size: (u32, u32),
    scale: f32,
    pressed: bool,
    captured: bool,
    paused: bool,
    origin: (i32, i32),
    hovered: bool,
    scene: scene::Scene,
}

fn client_size(hwnd: HWND) -> Result<(u32, u32)> {
    let mut rect = RECT::default();
    // SAFETY: GetClientRect writes to the supplied stack rectangle.
    unsafe {
        GetClientRect(hwnd, &mut rect)?;
    }
    Ok((rect.right.max(0) as u32, rect.bottom.max(0) as u32))
}

impl View {
    fn create(
        class: &WindowClass,
        graphics: &Graphics,
        mode: Mode,
        origin: (i32, i32),
        size: (u32, u32),
    ) -> Result<Self> {
        let (style, extra, parent) = match mode {
            Mode::Saver => (WS_POPUP, WS_EX_TOPMOST | WS_EX_TOOLWINDOW, None),
            Mode::Desktop => (
                WS_POPUP,
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED,
                None,
            ),
            Mode::Preview(parent) => (WS_CHILD, WS_EX_NOACTIVATE, Some(parent)),
        };
        let size = (size.0.max(1), size.1.max(1));
        // SAFETY: Registered class with no creation data. Windows stay hidden
        // until all surfaces have drawn their first frame and exit controls exist.
        let window = Window(unsafe {
            CreateWindowExW(
                extra | WS_EX_NOREDIRECTIONBITMAP,
                CLASS,
                w!("WinterMagicDesktop.View"),
                style,
                origin.0,
                origin.1,
                size.0 as i32,
                size.1 as i32,
                parent,
                None,
                Some(class.0),
                None,
            )?
        });
        if mode == Mode::Desktop {
            // SAFETY: Only the desktop window uses layered, cross-process click-through.
            unsafe {
                SetLayeredWindowAttributes(window.0, COLORREF(0), 255, LWA_ALPHA)?;
            }
        }
        // SAFETY: The new window belongs to this thread.
        let scale = unsafe { GetDpiForWindow(window.0) }.max(96) as f32 / 96.;
        let surface = graphics.attach(window.0, size)?;
        Ok(Self {
            surface,
            window,
            size,
            scale,
            pressed: false,
            captured: false,
            paused: false,
            origin,
            hovered: false,
            scene: scene::Scene::new(origin, size),
        })
    }

    fn render(&mut self, mode: Mode, seconds: f32) -> Result<()> {
        if mode == Mode::Desktop {
            let pause = !idle::desktop_active()
                || idle::saver_running()
                || (self.scene.prefs.on(Pause) && win32::covered(self.origin, self.size));
            if pause != self.paused {
                self.paused = pause;
                // SAFETY: Only hide or restore our own no-activate overlay.
                unsafe {
                    let _ = ShowWindow(self.window.0, if pause { SW_HIDE } else { SW_SHOWNA });
                }
            }
            if pause {
                return Ok(());
            }
            if self.scene.prefs.on(Wind) {
                let mut point = POINT::default();
                // SAFETY: Read only the current position for this opt-in visual effect.
                if unsafe { GetCursorPos(&mut point) }.is_ok() {
                    self.scene.desktop_pointer(
                        (point.x - self.origin.0) as f32,
                        (point.y - self.origin.1) as f32,
                        seconds,
                    );
                }
            }
        }
        if let Mode::Preview(parent) = mode {
            let size = client_size(parent)?;
            if size.0 == 0 || size.1 == 0 {
                return Ok(());
            }
            if size != self.size {
                // SAFETY: Only reposition our child inside its existing parent.
                unsafe {
                    SetWindowPos(
                        self.window.0,
                        None,
                        0,
                        0,
                        size.0 as i32,
                        size.1 as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )?;
                }
                self.surface.resize(size)?;
                self.size = size;
            }
        }
        self.check_capture(seconds);
        self.scene.render(
            &mut self.surface,
            mode,
            self.size,
            self.scale,
            seconds,
            self.hovered,
        )?;
        self.surface.present()
    }

    fn check_capture(&mut self, seconds: f32) {
        // SAFETY: Query only our own UI thread. Check before dispatch as well
        // as on each frame: a button-up can arrive before the next timer tick.
        if self.captured && unsafe { GetCapture() } != self.window.0 {
            self.captured = false;
            self.pressed = false;
            self.scene.pointer(scene::Pointer::Cancel, 0., 0., seconds);
        }
    }

    fn mouse(&mut self, msg: &MSG, seconds: f32, audio: Option<&mut Player>) -> bool {
        use scene::Pointer;
        self.check_capture(seconds);
        let x = msg.lParam.0 as i16 as f32;
        let y = (msg.lParam.0 >> 16) as i16 as f32;
        self.hovered = scene::exit_hit(self.size, self.scale, x, y);
        let action = match msg.message {
            WM_LBUTTONDOWN => {
                self.pressed = self.hovered;
                // SAFETY: Capture only in an active, visible saver window. No
                // other mode is routed here and hidden tests never take input.
                unsafe {
                    if IsWindowVisible(self.window.0).as_bool() {
                        let _ = SetCapture(self.window.0);
                        self.captured = GetCapture() == self.window.0;
                    }
                }
                if self.pressed {
                    Pointer::Cancel
                } else {
                    Pointer::Down
                }
            }
            WM_LBUTTONUP => {
                // SAFETY: Only release our own capture, even if another view
                // started a gesture between the two mouse messages.
                unsafe {
                    if std::mem::take(&mut self.captured) && GetCapture() == self.window.0 {
                        let _ = ReleaseCapture();
                    }
                }
                if std::mem::take(&mut self.pressed) {
                    return self.hovered;
                }
                if self.hovered
                    || x < 0.
                    || y < 0.
                    || x >= self.size.0 as f32
                    || y >= self.size.1 as f32
                {
                    Pointer::Cancel
                } else {
                    Pointer::Up
                }
            }
            _ if self.pressed => return false,
            _ => Pointer::Move,
        };
        if self.scene.prefs.on(Interactive)
            && let Some(cue) = self.scene.pointer(action, x, y, seconds)
            && let Some(player) = audio
        {
            player.play(cue);
        }
        false
    }
}

fn session(mode: Mode, prefs: Settings) -> Result<()> {
    start_session(mode, prefs, false)
}

fn start_session(mode: Mode, prefs: Settings, automatic: bool) -> Result<()> {
    let class =
        WindowClass::register(Some(window_proc)).inspect_err(Stage::Class.report(automatic))?;
    let graphics = Graphics::new().inspect_err(Stage::Graphics.report(automatic))?;
    let mut views = Vec::new();
    if let Mode::Preview(parent) = mode {
        views.push(View::create(
            &class,
            &graphics,
            mode,
            (0, 0),
            client_size(parent)?,
        )?);
    } else {
        let layout = win32::display_layout()
            .map_err(|msg| Error::new(E_FAIL, msg))
            .inspect_err(Stage::Displays.report(automatic))?;
        let frames = if tracks_windows(mode, prefs) {
            win32::frames()
        } else {
            Vec::new()
        };
        for rect in layout.monitors() {
            let mut view = View::create(&class, &graphics, mode, rect.origin(), rect.size())
                .inspect_err(Stage::Surface.report(automatic))?;
            view.scene.prefs = prefs;
            if mode == Mode::Desktop {
                view.scene
                    .update_desktop(&frames, win32::work_area(view.window.0), 0.);
            } else {
                view.scene.update_saver(&frames, 0.);
            }
            views.push(view);
        }
    }
    for view in &mut views {
        view.scene.prefs = prefs;
        view.render(mode, 0.)
            .inspect_err(Stage::FirstFrame.report(automatic))?;
    }
    let first = views[0].window.0;
    let previous = if automatic {
        idle::focus::foreground()
    } else {
        HWND::default()
    };
    // Graphics setup may take long enough for the user to return.
    if automatic && !idle::can_start(prefs) {
        return Ok(());
    }
    // SAFETY: Timer and hotkey are bound to a live window and this UI thread.
    // Keep the keyboard fallback available alongside the notification icon.
    unsafe {
        let interval = if mode == Mode::Desktop { 50 } else { 33 };
        if SetTimer(Some(first), FRAME_TIMER, interval, None) == 0 {
            return Err(Error::from_thread()).inspect_err(Stage::FrameTimer.report(automatic));
        }
        if mode == Mode::Desktop {
            RegisterHotKey(
                Some(first),
                EXIT_HOTKEY,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                VK_W.0.into(),
            )?;
            // Publish only the window that successfully acquired the shortcut.
            SetWindowTextW(first, OVERLAY_TITLE)?;
        } else if mode == Mode::Saver {
            SetWindowTextW(first, SAVER_TITLE).inspect_err(Stage::WindowTitle.report(automatic))?;
        }
        for view in &views {
            if !view.paused {
                let _ = ShowWindow(view.window.0, SW_SHOWNA);
            }
        }
        if mode == Mode::Saver {
            match idle::focus::activate(&views, prefs, automatic, previous) {
                Ok(true) => (),
                Ok(false) => return Ok(()), // user returned or desktop became busy
                Err(stage) => {
                    return Err(Error::new(E_FAIL, "Screen saver could not acquire focus"))
                        .inspect_err(stage.report(automatic));
                }
            }
        }
    }
    let _tray = if mode == Mode::Desktop {
        Some(tray::Tray::new(&class)?)
    } else {
        None
    };
    let result = pump(
        mode,
        &mut views,
        (mode == Mode::Saver).then(|| Player::new(prefs.get(Music), prefs.get(Effects))),
    );
    // SAFETY: Release this session's registrations even when rendering failed.
    unsafe {
        let _ = KillTimer(Some(first), FRAME_TIMER);
        if mode == Mode::Desktop {
            let _ = UnregisterHotKey(Some(first), EXIT_HOTKEY);
        }
    }
    result.inspect_err(Stage::Playback.report(automatic))
}

fn pump(mode: Mode, views: &mut [View], mut audio: Option<Player>) -> Result<()> {
    let start = Instant::now();
    let mut next_saver_scan = 0.1;
    let passive = mode == Mode::Saver && !views[0].scene.prefs.on(Interactive);
    let mut anchor = None;
    if mode == Mode::Saver {
        let mut pos = POINT::default();
        // SAFETY: Read the initial position once; no global input hooks.
        if unsafe { GetCursorPos(&mut pos) }.is_ok() {
            if passive {
                anchor = Some(pos);
            } else {
                for view in &mut *views {
                    view.scene.hint_cursor(pos.x, pos.y);
                }
            }
        }
    }
    loop {
        let mut msg = MSG::default();
        // SAFETY: Standard blocking thread message loop. No keyboard hooks or polling.
        match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
            -1 => return Err(Error::from_thread()),
            0 => return Ok(()),
            _ => {}
        }
        if passive && passive_exit(&msg, &mut anchor, views[0].scale) {
            return Ok(());
        }
        match msg.message {
            WM_KEYDOWN if mode == Mode::Saver && msg.wParam.0 == VK_ESCAPE.0 as usize => {
                return Ok(());
            }
            WM_KEYDOWN
                if mode == Mode::Saver
                    && msg.wParam.0 == VK_F1.0 as usize
                    && msg.lParam.0 & (1 << 30) == 0 =>
            {
                for view in &mut *views {
                    view.scene.toggle_hint_contrast();
                }
            }
            WM_KEYDOWN
                if mode == Mode::Saver
                    && msg.wParam.0 == VK_M.0 as usize
                    && msg.lParam.0 & (1 << 30) == 0 =>
            {
                if let Some(player) = audio.as_mut() {
                    player.toggle();
                }
            }
            WM_HOTKEY if mode == Mode::Desktop && msg.wParam.0 == EXIT_HOTKEY as usize => {
                return Ok(());
            }
            STOP_OVERLAY if mode == Mode::Desktop && msg.hwnd == views[0].window.0 => return Ok(()),
            live::UPDATE if mode == Mode::Desktop && msg.hwnd == views[0].window.0 => {
                live::apply(views, msg.wParam.0);
            }
            tray::ACTION if mode == Mode::Desktop => {
                if tray::handle(msg.hwnd, msg.lParam.0 as u32, views[0].scene.prefs.ru)? {
                    return Ok(());
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP if mode == Mode::Saver => {
                // Screen coordinates also clear hover on the monitor we just left.
                if !passive {
                    for view in &mut *views {
                        view.scene.hint_cursor(msg.pt.x, msg.pt.y);
                    }
                }
                if views.iter_mut().any(|v| {
                    v.window.0 == msg.hwnd
                        && v.mouse(&msg, start.elapsed().as_secs_f32(), audio.as_mut())
                }) {
                    return Ok(());
                }
            }
            WM_TIMER if msg.hwnd == views[0].window.0 && msg.wParam.0 == FRAME_TIMER => {
                if mode == Mode::Saver
                    && (!idle::desktop_active() || !idle::focus::owns_foreground(views))
                {
                    return Ok(());
                }
                let elapsed = start.elapsed().as_secs_f32();
                let prefs = views[0].scene.prefs;
                let refresh = match mode {
                    Mode::Desktop => views.iter().any(|v| !v.paused) && !idle::saver_running(),
                    Mode::Saver => elapsed >= next_saver_scan,
                    Mode::Preview(_) => false,
                };
                let frames = (refresh && tracks_windows(mode, prefs)).then(win32::frames);
                if mode == Mode::Saver && frames.is_some() {
                    next_saver_scan = elapsed + 0.1;
                }
                for view in &mut *views {
                    if mode == Mode::Desktop && refresh && !view.paused {
                        view.scene.update_desktop(
                            frames.as_deref().unwrap_or_default(),
                            win32::work_area(view.window.0),
                            elapsed,
                        );
                    } else if mode == Mode::Saver
                        && let Some(frames) = &frames
                    {
                        view.scene.update_saver(frames, elapsed);
                    }
                    view.render(mode, elapsed)?;
                }
            }
            _ => {
                // SAFETY: Only dispatch a message retrieved from this thread's queue.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

fn tracks_windows(mode: Mode, prefs: Settings) -> bool {
    match mode {
        Mode::Desktop => !prefs.on(Edges) && prefs.on(DesktopSnow) && prefs.on(Opacity),
        Mode::Saver => !prefs.on(Privacy),
        Mode::Preview(_) => false,
    }
}

fn passive_exit(msg: &MSG, anchor: &mut Option<POINT>, scale: f32) -> bool {
    match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => true,
        WM_MOUSEMOVE => {
            let p = anchor.get_or_insert(msg.pt);
            let dx = msg.pt.x.saturating_sub(p.x) as f32;
            let dy = msg.pt.y.saturating_sub(p.y) as f32;
            dx.hypot(dy) >= 5. * scale
        }
        _ => false,
    }
}
