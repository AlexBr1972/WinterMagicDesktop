use super::*;
use crate::graphics::{Canvas, Style::*};

type Color = [f32; 4];
const PAPER: Color = [0.975, 0.982, 0.994, 1.];
const INK: Color = [0.055, 0.143, 0.225, 1.];
const MUTED: Color = [0.285, 0.355, 0.443, 1.];
const WARNING: Color = [0.60, 0.20, 0.12, 1.];
const TEAL: Color = [0.025, 0.355, 0.414, 1.];
const TINT: Color = [0.872, 0.931, 0.941, 1.];
const TRACK: Color = [0.774, 0.831, 0.854, 1.];
const WHITE: Color = [1.; 4];
const COVER: &[u8; 488 * 1096 * 4] = include_bytes!("../../../assets/panel.bgra");

impl Panel {
    fn preview_hint(&self) -> Option<(&'static str, Color)> {
        if self.stoppable() {
            return Some((self.tr(
                "Изменения видны сразу. Esc вернёт сохранённые значения.\nДля полного выхода выберите «Выход» в меню снежинки.",
                "Changes appear immediately. Esc restores saved settings.\nTo quit, right-click the snowflake and choose Exit.",
            ), MUTED));
        }
        let message = match self.preview_status() {
            Status::Idle | Status::TimerFailed(_) => return None,
            Status::TimerRunning => {
                return Some((
                    self.tr(
                        "Запуск заставки по таймеру. Для выхода нажмите Esc.",
                        "Starting the screen saver on idle. Press Esc to exit.",
                    ),
                    MUTED,
                ));
            }
            Status::Running if self.desktop => {
                return Some((
                    self.tr(
                        "Запуск оформления рабочего стола…\nОстановка: Ctrl + Alt + Shift + W.",
                        "Starting the desktop overlay…\nPress Ctrl + Alt + Shift + W to stop.",
                    ),
                    MUTED,
                ));
            }
            Status::Running => {
                return Some((
                    self.tr(
                        "Для выхода из предпросмотра нажмите Esc.",
                        "Press Esc to exit the preview.",
                    ),
                    MUTED,
                ));
            }
            Status::HotkeyBusy => self.tr(
                "Сочетание Ctrl + Alt + Shift + W уже занято.\nОсвободите его и повторите запуск.",
                "Ctrl + Alt + Shift + W is already in use.\nFree the shortcut and try again.",
            ),
            Status::Failed if self.desktop => self.tr(
                "Фоновый режим завершился с ошибкой.\nНастройки остались в панели.",
                "The desktop overlay exited with an error.\nYour settings are still here.",
            ),
            Status::Failed => self.tr(
                "Предпросмотр завершился с ошибкой.\nНастройки остались в панели.",
                "The preview exited with an error.\nYour settings are still here.",
            ),
        };
        Some((message, WARNING))
    }

    pub(super) fn paint(&self, surface: &mut Surface, fonts: &Fonts, scale: f32) -> Result<()> {
        self.frame(surface, fonts, scale)?;
        surface.present()
    }

    pub(super) fn frame(&self, surface: &mut Surface, fonts: &Fonts, scale: f32) -> Result<()> {
        if !surface.prepared() {
            let cover = surface.sprite(488, 1096, COVER)?;
            surface.prepare(|c| {
                c.scale(scale);
                c.rectangle([0., 0., WIDTH + 2., HEIGHT + 2.], PAPER);
                c.rectangle([0., 0., 244., HEIGHT + 2.], INK);
                c.sprite(&cover, [0., 0., 488., 1096.], [0., 0., 244., HEIGHT], 1.);
                c.text(fonts, Brand, "Winter", [26., 30., 216., 74.], WHITE);
                c.text(fonts, Brand, "Magic", [26., 66., 216., 110.], WHITE);
                c.text(
                    fonts,
                    Subtitle,
                    "D E S K T O P",
                    [28., 112., 218., 138.],
                    [1., 0.863, 0.592, 1.],
                );
                c.rectangle([276., 117., 728., 118.], TRACK);
                c.rectangle([276., 471., 728., 472.], TRACK);
                Ok(())
            })?;
        }
        surface.draw(|c| {
            c.scale(scale);
            c.text(
                fonts,
                Heading,
                self.tr("Настройки", "Settings"),
                [276., 20., 618., 66.],
                INK,
            );
            for ctrl in [Language, Saver, Desktop, About]
                .into_iter()
                .chain(self.actions())
            {
                self.button(c, fonts, ctrl);
            }
            for &key in self.rows() {
                self.row(c, fonts, key);
            }
            if self.about {
                self.about_page(c, fonts);
            } else {
                self.profile_footer(c, fonts);
            }
            if let Some(focus) = self.focus.filter(|&c| self.enabled(c)) {
                let [l, t, r, b] = self.bounds(focus);
                c.rounded(
                    [l - 3., t - 3., r + 3., b + 3.],
                    9.,
                    [0.05, 0.31, 0.55, 0.1],
                );
            }
            Ok(())
        })
    }

    fn about_page(&self, c: &Canvas<'_>, fonts: &Fonts) {
        use update::State;
        c.text(
            fonts,
            Subtitle,
            concat!("Winter Magic Desktop  ", env!("CARGO_PKG_VERSION")),
            [276., 132., 578., 158.],
            INK,
        );
        c.text(
            fonts,
            Hint,
            "© 2026 AlexBr1972  ·  Windows x64",
            [276., 157., 578., 181.],
            MUTED,
        );
        self.button(c, fonts, Github);
        for y in [191., 306.] {
            c.rectangle([276., y, 728., y + 1.], TRACK);
        }
        self.toggle(
            c,
            fonts,
            Startup,
            self.tr("Запускать с Windows в трее", "Start in the tray at sign-in"),
            self.startup,
        );
        let info = if matches!(self.registration, Registration::Other(_)) && self.startup {
            self.tr(
                "Нажмите «Сохранить», чтобы при входе в Windows\nзапускалась эта копия программы.",
                "Click Save to start this copy when you sign in to Windows.",
            )
        } else if matches!(self.registration, Registration::Other(_)) {
            self.tr(
                "В автозагрузке указана другая копия программы.\nВключите «Запускать с Windows в трее», чтобы заменить её.",
                "Windows starts another copy at sign-in.\nTurn on “Start in the tray at sign-in” to switch to this copy.",
            )
        } else if self.registration == Registration::Unavailable {
            self.tr(
                "Автозагрузка недоступна. Проверьте путь и другие копии программы.",
                "Startup unavailable. Check the path and other copies of this app.",
            )
        } else if self.hover == Some(Startup) || self.focus == Some(Startup) {
            self.tr(
                "После переноса запустите EXE из новой папки.\nЕсли прежнего файла нет, подтвердите смену пути.",
                "After moving the app, open the EXE in the new folder.\nIf the old file is gone, confirm the new startup path.",
            )
        } else if self.hover == Some(Row(CloseToTray)) || self.focus == Some(Row(CloseToTray)) {
            self.tr(
                "Нажмите «Сохранить», чтобы изменить действие ×.\n«Выход» в меню снежинки всегда завершает программу.",
                "Click Save to change what × does.\nExit in the snowflake menu always quits the app.",
            )
        } else if self.prefs.on(InstallUpdates) {
            self.tr(
                "Проверяем SHA-256 по данным GitHub. Старый EXE останется в .bak.",
                "SHA-256 is checked against GitHub. The previous EXE is kept as a .bak file.",
            )
        } else {
            self.tr(
                "При входе в Windows таймер использует сохранённые настройки.",
                "The idle timer uses your saved settings at sign-in.",
            )
        };
        c.text(
            fonts,
            Hint,
            info,
            [276., 385., 730., 428.],
            if self.registration == Registration::Unavailable {
                WARNING
            } else {
                MUTED
            },
        );
        let state = &self.updates.state;
        let color = if matches!(state, State::Failed | State::Unverified(_)) {
            WARNING
        } else {
            TEAL
        };
        c.text(
            fonts,
            Hint,
            &state.message(self.prefs.ru),
            [276., 428., 732., 468.],
            color,
        );
    }

    fn profile_footer(&self, c: &Canvas<'_>, fonts: &Fonts) {
        if !self.desktop {
            self.button(c, fonts, Less);
            self.button(c, fonts, More);
            let time = format!(
                "{} {}",
                self.prefs.get(IdleMinutes),
                IdleMinutes.label(self.prefs.ru)
            );
            c.text(fonts, Button, &time, [542., 378., 629., 410.], INK);
        }
        let hint = if self.desktop && self.prefs.on(Wind) {
            self.tr(
                    "Смахните снег курсором или встряхните окно.\nОстановка: Ctrl + Alt + Shift + W.",
                    "Brush snow away with the pointer or shake a window.\nStop the overlay with Ctrl + Alt + Shift + W.",
                )
        } else if self.desktop {
            self.tr(
                    "Клики проходят к окнам. Звук выключен.\nОстановить оформление: Ctrl + Alt + Shift + W.",
                    "Clicks pass through to your apps. Audio is off.\nStop the overlay with Ctrl + Alt + Shift + W.",
                )
        } else if self.prefs.on(IdleSaver) && self.saved.on(IdleSaver) && self.timer_paused {
            self.tr(
                "Таймер на паузе: другое приложение использует экран.\nКогда экран освободится, отсчёт начнётся заново.",
                "Timer paused: another app is using the display.\nThe full delay starts again when the display is free.",
            )
        } else if self.prefs.on(IdleSaver) {
            self.tr("После сохранения таймер работает через значок в трее.\nЗаставка не блокирует Windows. Блокировка: Win + L.",
                        "Once saved, the timer runs from the notification area.\nThe screen saver does not lock Windows. Press Win + L to lock.")
        } else if !self.prefs.on(Interactive) {
            self.tr(
                    "Для выхода пошевелите мышью или нажмите любую клавишу.\nЗаставка не блокирует Windows. Блокировка: Win + L.",
                    "Move the mouse or press any key to exit.\nThe screen saver does not lock Windows. Press Win + L to lock.",
                )
        } else if self.prefs.on(Privacy) {
            self.tr(
                    "Заставка скрывает рабочий стол, но не блокирует Windows.\nБлокировка компьютера: Win + L. Выход из заставки: Esc.",
                    "Hiding the desktop does not lock Windows.\nPress Win + L to lock your PC or Esc to exit the screen saver.",
                )
        } else {
            self.tr(
                    "Выход: Esc или кнопка ×. Звук: клавиша M.\nЗаставка не блокирует Windows. Блокировка: Win + L.",
                    "Press Esc or click × to exit. Press M to toggle sound.\nThe screen saver does not lock Windows. Press Win + L to lock.",
                )
        };
        let diagnostic;
        let (hint, color) = if let Status::TimerFailed(failure) = self.preview_status() {
            diagnostic = failure.message(self.prefs.ru);
            (diagnostic.as_str(), WARNING)
        } else {
            self.preview_hint().unwrap_or((hint, MUTED))
        };
        if self.enabled(WindowsSaver) {
            let message = if self.system == idle::SystemSaver::On {
                self.tr(
                    "Включена заставка Windows.\nНаш таймер приостановлен.",
                    "Windows screen saver is enabled.\nOur timer is paused.",
                )
            } else {
                self.tr(
                    "Нет данных о заставке Windows.\nНаш таймер приостановлен.",
                    "Windows screen saver status unknown.\nOur timer is paused.",
                )
            };
            c.text(fonts, Hint, message, [276., 416., 550., 462.], WARNING);
            self.button(c, fonts, WindowsSaver);
        } else {
            c.text(fonts, Hint, hint, [276., 416., 735., 462.], color);
        }
        if self.desktop {
            self.picker(c, fonts);
        }
    }

    fn button(&self, c: &Canvas<'_>, fonts: &Fonts, id: Control) {
        let rect = self.bounds(id);
        let [l, t, r, b] = rect;
        let hot = self.hover == Some(id);
        let pressed = self.is_pressed(id) && hot;
        let label = match id {
            Language => self.tr("English", "Русский"),
            Saver => self.tr("Заставка", "Screen saver"),
            Desktop => self.tr("Рабочий стол", "Desktop"),
            About => self.tr("О приложении", "About"),
            Github if self.updates.state.has_release() => {
                self.tr("Релизы GitHub", "GitHub releases")
            }
            Github => self.tr("Проект на GitHub", "View on GitHub"),
            CheckNow => self.tr("Проверить", "Check now"),
            Less => "−",
            More => "+",
            WindowsSaver => self.tr("Заставка Windows…", "Windows screen saver…"),
            Reset => self.tr("Сбросить", "Reset"),
            TryMode if self.stoppable() => self.tr("Выключить", "Stop overlay"),
            TryMode if !self.enabled(id) => self.tr("Запущено", "Running"),
            TryMode if self.desktop => self.tr("Включить", "Start overlay"),
            TryMode => self.tr("Предпросмотр", "Preview"),
            Minimize => self.tr("Свернуть в трей", "Minimize to tray"),
            Save if self.saved_once && !self.changed() => self.tr("Сохранено", "Saved"),
            Save => self.tr("Сохранить", "Save"),
            Row(_) | Picker | Member(_) | Startup => return,
        };
        let color = match id {
            Less | More if !self.enabled(id) => MUTED,
            TryMode | CheckNow if !self.enabled(id) => {
                c.rounded(rect, 7., TINT);
                MUTED
            }
            Saver | Desktop | About => {
                if hot {
                    c.rounded([l, t, r, b - 3.], 6., TINT);
                }
                if id == self.tab() {
                    c.rounded([l, 115., r, 118.], 1.5, TEAL);
                    TEAL
                } else {
                    MUTED
                }
            }
            Save => {
                c.rounded(
                    rect,
                    7.,
                    if self.changed() {
                        if pressed {
                            [0.55, 0.06, 0.09, 1.]
                        } else if hot {
                            [0.84, 0.14, 0.18, 1.]
                        } else {
                            [0.76, 0.10, 0.14, 1.]
                        }
                    } else if pressed {
                        INK
                    } else if hot {
                        [0.02, 0.42, 0.48, 1.]
                    } else {
                        TEAL
                    },
                );
                WHITE
            }
            _ => {
                if hot || !matches!(id, Reset | Minimize) {
                    c.rounded(
                        rect,
                        7.,
                        if pressed {
                            TRACK
                        } else if hot {
                            [0.81, 0.9, 0.92, 1.]
                        } else {
                            TINT
                        },
                    );
                }
                TEAL
            }
        };
        c.text(fonts, Button, label, rect, color);
    }

    fn picker(&self, c: &Canvas<'_>, fonts: &Fonts) {
        let rect = self.bounds(Picker);
        let [l, t, r, b] = rect;
        let n = CAST.iter().filter(|&&key| self.prefs.on(key)).count();
        let label = if self.prefs.ru {
            format!("Выбрать · {n} из 8")
        } else {
            format!("Choose · {n} of 8")
        };
        c.rounded(
            rect,
            6.,
            if self.expanded || self.hover == Some(Picker) {
                [0.8, 0.9, 0.92, 1.]
            } else {
                TINT
            },
        );
        c.text(fonts, Button, &label, [l, t, r - 22., b], TEAL);
        let cy = (t + b) * 0.5;
        let dy = if self.expanded { -2. } else { 2. };
        for dx in [-5., 5.] {
            c.line([r - 17. + dx, cy - dy], [r - 17., cy + dy], 1.8, TEAL);
        }
        if !self.expanded {
            return;
        }
        c.rounded([271., 296., 733., 469.], 10., [0.04, 0.15, 0.22, 0.09]);
        c.rounded([272., 292., 732., 465.], 9., TRACK);
        c.rounded([273., 293., 731., 464.], 8., WHITE);
        for key in CAST {
            let id = Member(key);
            let [x, y, right, bottom] = self.bounds(id);
            if self.hover == Some(id) {
                c.rounded(self.bounds(id), 6., TINT);
            }
            let on = self.prefs.on(key);
            let cy = (y + bottom) * 0.5;
            c.rounded(
                [x + 10., cy - 9., x + 28., cy + 9.],
                4.,
                if on { TEAL } else { MUTED },
            );
            if on {
                c.line([x + 14., cy], [x + 18., cy + 4.], 2., WHITE);
                c.line([x + 17., cy + 4.], [x + 24., cy - 4.], 2., WHITE);
            } else {
                c.rounded([x + 11.5, cy - 7.5, x + 26.5, cy + 7.5], 3., WHITE);
            }
            c.text(
                fonts,
                Body,
                key.label(self.prefs.ru),
                [x + 39., y, right, bottom],
                INK,
            );
        }
    }

    fn row(&self, c: &Canvas<'_>, fonts: &Fonts, k: Key) {
        let id = Row(k);
        if !k.slider() {
            return self.toggle(c, fonts, id, k.label(self.prefs.ru), self.prefs.on(k));
        }
        let [l, t, r, b] = self.bounds(id);
        let cy = (t + b) / 2.;
        let active = self.enabled(id);
        if self.hover == Some(id) && active {
            c.rounded([l - 9., t, r + 9., b], 6., [0.92, 0.953, 0.963, 1.]);
        }
        c.text(
            fonts,
            Body,
            k.label(self.prefs.ru),
            [l, t, 465., b],
            if active { INK } else { MUTED },
        );
        if !active {
            c.text(
                fonts,
                Value,
                self.tr("Рабочий стол скрыт", "Desktop hidden"),
                [470., t, r, b],
                MUTED,
            );
            return;
        }
        let n = self.prefs.get(k);
        let x = self.thumb_x(k);
        c.rounded([TRACK_LEFT, cy - 2., TRACK_RIGHT, cy + 2.], 2., TRACK);
        if n != 0 {
            c.rounded([TRACK_LEFT, cy - 2., x, cy + 2.], 2., TEAL);
        }
        let radius = if self.is_pressed(id) {
            10.
        } else {
            THUMB_RADIUS
        };
        c.circle(x, cy, radius, TEAL);
        c.circle(x, cy, 3., WHITE);
        c.text(fonts, Value, &format!("{n}%"), [677., t, r, b], INK);
    }

    fn toggle(&self, c: &Canvas<'_>, fonts: &Fonts, id: Control, label: &str, on: bool) {
        let [l, t, r, b] = self.bounds(id);
        let active = self.enabled(id);
        let cy = (t + b) / 2.;
        if self.hover == Some(id) && active {
            c.rounded([l - 9., t, r + 9., b], 6., [0.92, 0.953, 0.963, 1.]);
        }
        c.text(
            fonts,
            Body,
            label,
            [l, t, 671., b],
            if active { INK } else { MUTED },
        );
        c.rounded(
            [r - 40., cy - 11., r, cy + 11.],
            11.,
            if !active {
                TRACK
            } else if on {
                TEAL
            } else {
                MUTED
            },
        );
        c.circle(r - if on { 11. } else { 29. }, cy, 8., WHITE);
    }
}
