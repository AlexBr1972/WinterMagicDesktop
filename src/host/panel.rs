//! Native settings window. A preview receives a copy of the draft, never a
//! temporary file. Closing the panel without saving discards the draft.
mod paint;
mod placement;
mod preview;
#[cfg(test)]
mod tests;
use super::*;
use crate::graphics::Fonts;
use preview::{Event, Previews, Status};
use std::{env, io, path::Path};
#[cfg(test)]
pub(super) use tests::{check_artwork, check_stop};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::core::HSTRING;
use winter_magic_desktop::settings::{CAST, DESKTOP, Key, MAX_IDLE_MINUTES, SAVER};

const PREVIEW_CONFIG: &str = "WINTERMAGIC_PREVIEW";
const WIDTH: f32 = 760.;
const HEIGHT: f32 = 548.;
const TRACK_LEFT: f32 = 479.;
const TRACK_RIGHT: f32 = 668.;
const TRACK_STEP: f32 = (TRACK_RIGHT - TRACK_LEFT) / 100.;
const THUMB_RADIUS: f32 = 8.;

fn draft(text: &str) -> Result<Settings> {
    let prefs = Settings::decode(text, false);
    // The panel always sends a complete, canonical snapshot. Never fall back
    // to a different profile when the private preview argument is misused.
    if prefs.encode() != text {
        return Err(Error::from(E_INVALIDARG));
    }
    Ok(prefs)
}

pub(super) fn dispatch(command: Launch) -> Result<()> {
    if matches!(command, Launch::TrySaver | Launch::TryDesktop) {
        let text = env::var(PREVIEW_CONFIG).map_err(|_| Error::from(E_INVALIDARG))?;
        let mode = if command == Launch::TrySaver {
            Mode::Saver
        } else {
            Mode::Desktop
        };
        return session(mode, draft(&text)?);
    }
    let exe = env::current_exe()?;
    let path = exe.with_file_name("WinterMagicDesktop.ini");
    // SAFETY: No parameters; reads the current UI language only.
    let ru = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x19;
    let prefs = match Settings::load(&path, ru) {
        Ok(prefs) => prefs,
        Err(error) if matches!(command, Launch::Settings { .. }) => {
            let message = if ru {
                w!(
                    "Не удалось прочитать WinterMagicDesktop.ini. Проверьте файл и права доступа. Настройки не изменены."
                )
            } else {
                w!(
                    "Could not read WinterMagicDesktop.ini. Check the file and permissions. Settings were not changed."
                )
            };
            // SAFETY: Both strings are static. No panel has been created yet.
            unsafe {
                MessageBoxW(
                    None,
                    message,
                    w!("Winter Magic Desktop"),
                    MB_OK | MB_ICONERROR,
                );
            }
            return Err(error.into());
        }
        Err(_) => {
            // Automatic launches must not show a dialog or expose the desktop
            // through the saver when the saved preferences cannot be read.
            let mut prefs = Settings::default();
            prefs.set(Privacy, 1);
            prefs
        }
    };
    match command {
        Launch::Settings { owner } => show(
            owner.map(parent_window).transpose()?,
            prefs,
            &path,
            &exe,
            false,
        ),
        Launch::ScreenSaver => session(Mode::Saver, prefs),
        Launch::IdleSaver if idle::can_start(prefs) => start_session(Mode::Saver, prefs, true),
        Launch::IdleSaver => Ok(()),
        Launch::Desktop
            if prefs.on(IdleSaver)
                && tray::panel_window().is_none()
                && overlay_window().is_none() =>
        {
            // Keep a single scheduler, even when launched directly into desktop mode.
            show(None, prefs, &path, &exe, true)
        }
        Launch::Desktop => session(Mode::Desktop, prefs),
        Launch::Preview { parent } => session(Mode::Preview(parent_window(parent)?), prefs),
        _ => Err(Error::from(E_INVALIDARG)),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Control {
    Language,
    Saver,
    Desktop,
    Row(Key),
    Picker,
    Member(Key),
    Less,
    More,
    WindowsSaver,
    Reset,
    TryMode,
    Cancel,
    Save,
}
use Control::*;

const ACTIONS: [Control; 4] = [Reset, TryMode, Cancel, Save];

#[derive(Clone, Copy)]
struct Press {
    control: Control,
    before: Settings,
    offset: f32,
}

#[derive(Default)]
struct Panel {
    prefs: Settings,
    desktop: bool,
    expanded: bool,
    system: idle::SystemSaver,
    overlay: Option<HWND>,
    owned: bool,
    saved: Settings,
    saved_once: bool,
    previews: [Status; 2],
    hover: Option<Control>,
    pressed: Option<Press>,
    focus: Option<Control>,
}

impl Panel {
    fn tr<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.prefs.ru { ru } else { en }
    }
    fn rows(&self) -> &'static [Key] {
        if self.desktop { &DESKTOP } else { &SAVER }
    }
    fn preview_status(&self) -> Status {
        self.previews[usize::from(self.desktop)]
    }
    fn preview_finished(&mut self, desktop: bool, status: Status) -> bool {
        self.previews[usize::from(desktop)] = status;
        self.desktop == desktop
    }
    fn enabled(&self, c: Control) -> bool {
        match c {
            Less => !self.desktop && self.prefs.get(IdleMinutes) > 1,
            More => !self.desktop && self.prefs.get(IdleMinutes) < MAX_IDLE_MINUTES,
            WindowsSaver => {
                !self.desktop
                    && self.system != idle::SystemSaver::Off
                    && self.preview_status() != Status::Failed
            }
            Picker => self.desktop,
            Member(k) => self.desktop && self.expanded && CAST.contains(&k),
            TryMode => self.stoppable() || self.preview_status() != Status::Running,
            Row(k) => self.rows().contains(&k) && !(k == Dim && self.prefs.on(Privacy)),
            _ => true,
        }
    }
    fn stoppable(&self) -> bool {
        self.desktop && self.overlay.is_some()
    }
    fn hide_on_close(&self) -> bool {
        !self.owned && self.saved.on(IdleSaver)
    }
    fn dismiss_label(&self) -> &'static str {
        if self.saved != self.prefs {
            self.tr("Отмена", "Cancel")
        } else if self.hide_on_close() || self.overlay.is_some() {
            self.tr("Свернуть в трей", "Minimize to tray")
        } else {
            self.tr("Закрыть", "Close")
        }
    }
    fn controls(&self) -> impl Iterator<Item = Control> + '_ {
        let popup = self.expanded && self.desktop;
        [Language, Saver, Desktop]
            .into_iter()
            .chain(self.rows().iter().copied().flat_map(|k| {
                [Some(Row(k)), (k == Characters).then_some(Picker)]
                    .into_iter()
                    .flatten()
            }))
            .chain([Less, More, WindowsSaver])
            .chain(ACTIONS)
            .chain(CAST.into_iter().map(Member))
            .filter(move |c| popup == matches!(c, Member(_)) || *c == Picker)
            .filter(|c| self.enabled(*c))
    }
    fn bounds(&self, c: Control) -> [f32; 4] {
        match c {
            Language => [626., 28., 728., 60.],
            Saver => [276., 81., 490., 119.],
            Desktop => [495., 81., 728., 119.],
            Less => [508., 378., 542., 410.],
            More => [629., 378., 663., 410.],
            WindowsSaver => [555., 420., 728., 459.],
            Row(k) => {
                let i = self
                    .rows()
                    .iter()
                    .position(|key| *key == k)
                    .unwrap_or_default();
                let step = if self.desktop { 40. } else { 35. };
                let y = 132. + i as f32 * step;
                [276., y, 728., y + step - 2.]
            }
            Picker => [512., 255., 664., 287.],
            Member(k) => {
                let i = CAST.iter().position(|&key| key == k).unwrap();
                let x = 280. + (i % 2) as f32 * 226.;
                let y = 299. + (i / 2) as f32 * 40.;
                [x, y, x + 218., y + 38.]
            }
            Reset => [276., 487., 355., 527.],
            TryMode => [362., 487., 482., 527.],
            Cancel => [489., 487., 618., 527.],
            Save => [625., 487., 728., 527.],
        }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Control> {
        let [l, t, r, b] = self.bounds(Picker);
        if self.desktop && (l..r).contains(&x) && (t..b).contains(&y) {
            return Some(Picker);
        }
        self.controls().find(|&c| {
            let [l, t, r, b] = self.bounds(c);
            let in_x = match c {
                Row(IdleSaver) => (l..r).contains(&x) && !(508. ..677.).contains(&x),
                Row(k) if k.slider() => {
                    (TRACK_LEFT - THUMB_RADIUS..=TRACK_RIGHT + THUMB_RADIUS).contains(&x)
                }
                _ => (l..r).contains(&x),
            };
            in_x && (t..b).contains(&y)
        })
    }
    fn thumb_x(&self, k: Key) -> f32 {
        TRACK_LEFT + TRACK_STEP * f32::from(self.prefs.get(k))
    }
    fn is_pressed(&self, c: Control) -> bool {
        self.pressed.is_some_and(|press| press.control == c)
    }
    fn begin_press(&mut self, control: Control, x: f32) {
        if !self.enabled(control) {
            return;
        }
        // Preserve the point grabbed on the thumb. A track click jumps directly.
        let offset = match control {
            Row(k) if k.slider() && (x - self.thumb_x(k)).abs() <= THUMB_RADIUS => {
                x - self.thumb_x(k)
            }
            _ => 0.,
        };
        self.pressed = Some(Press {
            control,
            before: self.prefs,
            offset,
        });
    }
    fn drag(&mut self, x: f32) {
        if let Some(press) = self.pressed
            && let Row(k) = press.control
            && k.slider()
        {
            let value = (x - press.offset - TRACK_LEFT) / TRACK_STEP;
            self.prefs.set(k, value.round() as i32);
        }
    }
    fn end_press(&mut self, hit: Option<Control>) -> Option<Control> {
        let control = self.pressed.take()?.control;
        if matches!(control, Row(k) if k.slider()) {
            self.focus = Some(control);
            return None;
        }
        self.focus = hit.filter(|&c| c == control && self.enabled(c));
        self.focus
    }
    fn cancel_press(&mut self) {
        if let Some(press) = self.pressed.take() {
            self.prefs = press.before;
            self.focus = None;
            self.hover = None;
        }
    }
    fn navigate(&mut self, back: bool) {
        // Keep the launch button as a tab stop anchor while it is disabled.
        if self.focus == Some(TryMode) && !self.enabled(TryMode) {
            self.focus = Some(if back { Reset } else { Cancel });
            return;
        }
        let list: Vec<_> = self.controls().collect();
        let index = list.iter().position(|&c| Some(c) == self.focus);
        let n = list.len();
        self.focus = Some(
            list[match (index, back) {
                (None, true) => n - 1,
                (None, false) => 0,
                (Some(i), true) => (i + n - 1) % n,
                (Some(i), false) => (i + 1) % n,
            }],
        );
    }
    fn adjust(&mut self, key: VIRTUAL_KEY) {
        if let Some(Row(k)) = self.focus
            && k.slider()
            && self.enabled(Row(k))
        {
            let n = self.prefs.get(k) as i32;
            self.prefs.set(
                k,
                match key {
                    VK_HOME => 0,
                    VK_END => 100,
                    VK_LEFT => n - 5,
                    _ => n + 5,
                },
            );
        } else if matches!(self.focus, Some(Desktop | Saver)) {
            self.desktop = key == VK_RIGHT || key == VK_END;
            self.focus = Some(if self.desktop { Desktop } else { Saver });
        }
    }
    fn close_picker(&mut self) {
        self.expanded = false;
        self.focus = Some(Picker);
        self.hover = None;
    }
    fn key(&mut self, key: VIRTUAL_KEY, shift: bool, repeat: bool) -> Option<Control> {
        if self.pressed.is_some() {
            if key == VK_ESCAPE {
                self.cancel_press();
            }
            return None;
        }
        if self.expanded {
            if key == VK_ESCAPE && !repeat {
                self.close_picker();
                return None;
            }
            if let Some(Member(k)) = self.focus {
                let i = CAST.iter().position(|&entry| entry == k).unwrap();
                let target = match key {
                    VK_RIGHT | VK_LEFT => Some(i ^ 1),
                    VK_DOWN => Some((i + 2) % CAST.len()),
                    VK_UP => Some((i + CAST.len() - 2) % CAST.len()),
                    VK_HOME => Some(0),
                    VK_END => Some(CAST.len() - 1),
                    _ => None,
                };
                if let Some(j) = target {
                    self.focus = Some(Member(CAST[j]));
                    return None;
                }
            }
        }
        match key {
            VK_ESCAPE if !repeat => return Some(Cancel),
            VK_TAB => self.navigate(shift),
            VK_UP => self.navigate(true),
            VK_DOWN => self.navigate(false),
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => self.adjust(key),
            VK_SPACE | VK_RETURN if !repeat => return self.focus.filter(|&c| self.enabled(c)),
            _ => {}
        }
        None
    }
    fn activate(
        &mut self,
        c: Control,
        path: &Path,
        launch: impl FnOnce(bool, Settings) -> io::Result<()>,
    ) -> io::Result<bool> {
        if !self.enabled(c) {
            return Ok(false);
        }
        match c {
            Less | More => self.prefs.set(
                IdleMinutes,
                i32::from(self.prefs.get(IdleMinutes)) + if c == Less { -1 } else { 1 },
            ),
            WindowsSaver => idle::open_settings()?,
            Picker => {
                if self.expanded {
                    self.close_picker();
                } else {
                    self.expanded = true;
                    self.focus = Some(Member(CAST[0]));
                }
            }
            Member(k) => {
                self.prefs.set(k, i32::from(!self.prefs.on(k)));
                if self.prefs.on(k) {
                    self.prefs.set(Characters, 1);
                }
                if CAST.iter().all(|&key| !self.prefs.on(key)) {
                    self.prefs.set(Characters, 0);
                }
            }
            Row(Characters) => {
                if !self.prefs.on(Characters) && CAST.iter().all(|&key| !self.prefs.on(key)) {
                    for k in CAST {
                        self.prefs.set(k, 1);
                    }
                }
                self.prefs
                    .set(Characters, i32::from(!self.prefs.on(Characters)));
            }
            Saver | Desktop => self.desktop = c == Desktop,
            Language => self.prefs.ru = !self.prefs.ru,
            Row(k) if !k.slider() => self.prefs.set(k, (!self.prefs.on(k)) as i32),
            Row(_) => {}
            Reset => {
                for &k in self.rows() {
                    self.prefs.set(k, Settings::default().get(k).into());
                }
                if self.desktop {
                    for k in CAST {
                        self.prefs.set(k, 1);
                    }
                } else {
                    self.prefs
                        .set(IdleMinutes, Settings::default().get(IdleMinutes).into());
                }
            }
            Cancel => return Ok(true),
            Save => {
                self.prefs.save(path)?;
                self.saved = self.prefs;
                self.saved_once = true;
            }
            TryMode if self.stoppable() => {
                if let Some(hwnd) = self.overlay.take()
                    && Some(hwnd) == overlay_window()
                {
                    // SAFETY: Send a private, pointer-free request only to the overlay.
                    unsafe { PostMessageW(Some(hwnd), STOP_OVERLAY, WPARAM(0), LPARAM(0)) }
                        .map_err(io::Error::other)?;
                }
            }
            TryMode => {
                let status = &mut self.previews[usize::from(self.desktop)];
                *status = Status::Idle;
                launch(self.desktop, self.prefs)?;
                *status = Status::Running;
                self.hover = None;
            }
        }
        Ok(false)
    }
}

fn overlay_window() -> Option<HWND> {
    // SAFETY: Both strings are static. Also finds a paused (hidden) overlay.
    unsafe { FindWindowW(CLASS, OVERLAY_TITLE).ok() }
}

struct LiveDraft {
    original: Settings,
    sent: Option<(HWND, usize)>,
}

impl LiveDraft {
    fn sync(&mut self, panel: &Panel) -> Result<()> {
        let Some(hwnd) = panel.overlay else {
            self.sent = None;
            return Ok(());
        };
        let key = (hwnd, live::pack(panel.prefs));
        if self.sent != Some(key) && overlay_window() == Some(hwnd) {
            if let Err(err) = live::send(hwnd, panel.prefs)
                && overlay_window() == Some(hwnd)
            {
                return Err(err);
            }
            self.sent = Some(key);
        }
        Ok(())
    }
}

impl Drop for LiveDraft {
    fn drop(&mut self) {
        if let Some((hwnd, last)) = self.sent
            && last != live::pack(self.original)
            && overlay_window() == Some(hwnd)
        {
            let _ = live::send(hwnd, self.original);
        }
    }
}

fn show(
    owner: Option<HWND>,
    prefs: Settings,
    path: &Path,
    exe: &Path,
    start_desktop: bool,
) -> Result<()> {
    if let Some(hwnd) = tray::panel_window() {
        tray::restore(hwnd);
        return Ok(());
    }
    let class = WindowClass::register(Some(placement::procedure))?;
    let mut graphics = Graphics::new()?;
    let fonts = Fonts::new()?;
    let overlay = overlay_window();
    let mut panel = Panel {
        prefs,
        saved: prefs,
        owned: owner.is_some(),
        overlay,
        system: idle::system_saver(),
        desktop: overlay.is_some() || start_desktop,
        ..Default::default()
    };
    let mut previews = Previews::default();
    let mut live = LiveDraft {
        original: prefs,
        sent: overlay.map(|h| (h, live::pack(prefs))),
    };
    let window = placement::create(&class, owner)?;
    let hwnd = window.0;
    let mut icon = None;
    let mut timer = idle::Timer::default();
    let mut size = client_size(hwnd)?;
    let mut scale = placement::scale(size);
    let mut surface = graphics.attach(hwnd, size)?;
    if start_desktop {
        previews.start(exe, true, prefs)?;
        panel.previews[1] = Status::Running;
    }
    panel.paint(&mut surface, &fonts, scale)?;
    // SAFETY: Show only after the first frame is complete.
    unsafe {
        // The window owns this timer; Windows removes it on destruction.
        if SetTimer(Some(hwnd), 2, 350, None) == 0 || SetTimer(Some(hwnd), 3, 1000, None) == 0 {
            return Err(Error::from_thread());
        }
        if !start_desktop {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }
    loop {
        // A saved timer outlives the visible panel. The overlay provides its
        // own tray icon whenever it is running, even when paused.
        if live.original.on(IdleSaver) && panel.overlay.is_none() {
            if icon.is_none() {
                icon = Some(tray::Tray::attach(hwnd)?);
            }
        } else {
            icon = None;
        }
        let msg = match previews.next_event()? {
            Event::Finished { desktop, status } => {
                if desktop {
                    if panel.desktop && panel.is_pressed(TryMode) {
                        panel.cancel_press();
                        release_capture(hwnd);
                    }
                    panel.overlay = overlay_window();
                }
                if panel.preview_finished(desktop, status) || desktop {
                    panel.paint(&mut surface, &fonts, scale)?;
                    if start_desktop && panel.desktop && desktop && status != Status::Idle {
                        tray::restore(hwnd);
                    }
                }
                continue;
            }
            Event::Message(msg) if msg.message == WM_QUIT => return Ok(()),
            Event::Message(msg) => msg,
        };
        // A menu or another window can take capture between queued messages.
        // SAFETY: Query only this thread's mouse capture.
        if panel.pressed.is_some() && unsafe { GetCapture() } != hwnd {
            panel.cancel_press();
            live.sync(&panel)?;
            panel.paint(&mut surface, &fonts, scale)?;
        }
        let mut activate = None;
        match msg.message {
            tray::EXIT_PANEL if msg.hwnd == hwnd => return Ok(()),
            tray::ACTION if msg.hwnd == hwnd => {
                if tray::handle(hwnd, msg.lParam.0 as u32, panel.prefs.ru)? {
                    return Ok(());
                }
                continue;
            }
            placement::DISMISS if msg.hwnd == hwnd => activate = Some(Cancel),
            WM_TIMER if msg.hwnd == hwnd && msg.wParam.0 == 3 => {
                let system = idle::system_saver();
                let mut refresh = panel.system != system && !panel.desktop;
                panel.system = system;
                let busy = panel.previews[0] == Status::Running || panel.pressed.is_some();
                if timer.tick(live.original, system, busy) {
                    panel.previews[0] = if previews.idle(exe).is_ok() {
                        Status::Running
                    } else {
                        Status::Failed
                    };
                    refresh |= !panel.desktop;
                }
                if !refresh {
                    continue;
                }
            }
            WM_TIMER if msg.hwnd == hwnd && msg.wParam.0 == 2 => {
                let current = overlay_window();
                if panel.overlay == current {
                    continue;
                }
                // A disappearing Stop target must never turn a pending click into Start.
                if panel.desktop && panel.is_pressed(TryMode) {
                    panel.cancel_press();
                    release_capture(hwnd);
                }
                panel.overlay = current;
                live.sync(&panel)?;
            }
            placement::REFIT if msg.hwnd == hwnd => {
                // Windows may briefly have no usable monitor during a display
                // change. Keep the draft and retry on the next notification.
                let Ok(new_size) = placement::refit(hwnd) else {
                    continue;
                };
                if new_size == size || new_size.0 == 0 || new_size.1 == 0 {
                    continue;
                }
                if panel.pressed.is_some() {
                    panel.cancel_press();
                    release_capture(hwnd);
                }
                panel.hover = None;
                if surface.resize(new_size).is_err() {
                    // A monitor switch may invalidate the swap chain. Release
                    // the previous composition target before reusing this HWND.
                    drop(surface);
                    drop(graphics);
                    graphics = Graphics::new()?;
                    surface = graphics.attach(hwnd, new_size)?;
                }
                size = new_size;
                scale = placement::scale(size);
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP if msg.hwnd == hwnd => {
                let (x, y) = placement::pointer(msg.lParam, scale);
                let mut hit = panel.hit(x, y);
                if msg.message == WM_LBUTTONDOWN && panel.expanded && hit.is_none() {
                    if (272. ..732.).contains(&x) && (292. ..465.).contains(&y) {
                        continue;
                    }
                    panel.close_picker();
                    hit = panel.hit(x, y);
                }
                if msg.message == WM_LBUTTONDOWN {
                    panel.focus = None;
                    if let Some(control) = hit {
                        // SAFETY: Capture only our visible window for this button gesture.
                        unsafe {
                            let _ = SetCapture(hwnd);
                            if GetCapture() == hwnd {
                                panel.begin_press(control, x);
                            }
                        }
                    }
                }
                if panel.pressed.is_some() {
                    panel.drag(x);
                    if msg.message == WM_LBUTTONUP {
                        activate = panel.end_press(hit);
                        release_capture(hwnd);
                    }
                } else if panel.hover == hit && msg.message == WM_MOUSEMOVE {
                    continue;
                }
                panel.hover = hit;
            }
            WM_KEYDOWN if msg.hwnd == hwnd => {
                let key = VIRTUAL_KEY(msg.wParam.0 as u16);
                // SAFETY: Read the shift modifier for this keyboard message.
                let shift = key == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let was_pressed = panel.pressed.is_some();
                activate = panel.key(key, shift, msg.lParam.0 & (1 << 30) != 0);
                if was_pressed && panel.pressed.is_none() {
                    release_capture(hwnd);
                }
            }
            _ => {
                // SAFETY: Unhandled messages follow the native window procedure.
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                continue;
            }
        }
        if let Some(c) = activate {
            let stopping = c == TryMode && panel.stoppable();
            match panel.activate(c, path, |desktop, prefs| {
                // Start with the saved profile. The first live message applies
                // the draft, even if the user changes it during initialisation.
                previews.start(exe, desktop, if desktop { live.original } else { prefs })
            }) {
                Ok(true) if panel.hide_on_close() => {
                    panel.cancel_press();
                    release_capture(hwnd);
                    panel.prefs = live.original;
                    panel.expanded = false;
                    panel.hover = None;
                    panel.focus = None;
                    // SAFETY: Hide only the panel created on this thread. Its
                    // message loop and tray entry remain available until Exit.
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                Ok(true) => return Ok(()),
                Ok(false) => {
                    if c == Save {
                        live.original = panel.prefs;
                    }
                }
                Err(error) => {
                    let reason = if c == Save {
                        panel.tr(
                            "Не удалось сохранить настройки. Проверьте права на запись в папку программы.",
                            "Could not save settings. Check write access to the application folder.",
                        )
                    } else if c == WindowsSaver {
                        panel.tr(
                            "Не удалось открыть настройки заставки Windows.",
                            "Could not open Windows screen saver settings.",
                        )
                    } else if stopping {
                        panel.tr(
                            "Не удалось выключить снег. Нажмите Ctrl + Alt + Shift + W.",
                            "Could not stop the overlay. Press Ctrl + Alt + Shift + W.",
                        )
                    } else {
                        panel.tr("Не удалось запустить режим.", "Could not start this mode.")
                    };
                    let text = HSTRING::from(format!("{reason}\n{error}"));
                    // SAFETY: Valid panel owner and live UTF-16 message.
                    unsafe {
                        MessageBoxW(
                            Some(hwnd),
                            &text,
                            w!("Winter Magic Desktop"),
                            MB_OK | MB_ICONERROR,
                        );
                    }
                }
            }
        }
        live.sync(&panel)?;
        panel.paint(&mut surface, &fonts, scale)?;
    }
}

fn release_capture(hwnd: HWND) {
    // SAFETY: Never release another window's capture.
    unsafe {
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
}
