//! Portable settings shared by the EXE, SCR and preview processes.
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Snow,
    Dim,
    Privacy,
    Lights,
    Interactive,
    Music,
    Effects,
    DesktopSnow,
    Opacity,
    DesktopLights,
    Edges,
    Wind,
    Pause,
    Characters,
    Tree,
    Frost,
    Snowman,
    Fox,
    Hare,
    Squirrel,
    Bullfinch,
    Tit,
    IdleSaver,
    IdleMinutes,
    StartSnow,
    CheckUpdates,
    InstallUpdates,
    CloseToTray,
}
use Key::*;
pub const SAVER: [Key; 8] = [
    Snow,
    Dim,
    Privacy,
    Lights,
    Interactive,
    Music,
    Effects,
    IdleSaver,
];
pub const DESKTOP: [Key; 7] = [
    DesktopSnow,
    Opacity,
    DesktopLights,
    Characters,
    Edges,
    Wind,
    Pause,
];
pub const CAST: [Key; 8] = [Tree, Frost, Snowman, Fox, Hare, Squirrel, Bullfinch, Tit];
pub const APP: [Key; 4] = [StartSnow, CloseToTray, CheckUpdates, InstallUpdates];
const COUNT: usize = SAVER.len() + DESKTOP.len() + CAST.len() + 1 + APP.len();
pub const MAX_IDLE_MINUTES: u8 = 120;
const MAX_INI_BYTES: u64 = 16 * 1024;

impl Key {
    pub fn slider(self) -> bool {
        matches!(self, Snow | Dim | Music | Effects | DesktopSnow | Opacity)
    }
    pub fn label(self, ru: bool) -> &'static str {
        let (r, e) = match self {
            Snow | DesktopSnow => ("Снегопад", "Snowfall"),
            Dim => ("Затемнение", "Dimming"),
            Privacy => ("Скрыть рабочий стол", "Hide the desktop"),
            Lights | DesktopLights => ("Гирлянда", "String lights"),
            Interactive => ("Реакция на мышь", "Mouse interaction"),
            Music => ("Музыка", "Music"),
            Effects => ("Звуковые эффекты", "Sound effects"),
            Opacity => ("Видимость снега", "Snow opacity"),
            Edges => ("Снег только по краям", "Snow along the edges only"),
            Wind => ("Интерактивность", "Interactive effects"),
            Characters => ("Ёлка и персонажи", "Tree and characters"),
            Tree => ("Ёлка", "Tree"),
            Frost => ("Дед Мороз", "Father Frost"),
            Snowman => ("Снеговик", "Snowman"),
            Fox => ("Лисичка", "Fox"),
            Hare => ("Зайчик", "Hare"),
            Squirrel => ("Белочка", "Squirrel"),
            Bullfinch => ("Снегирь", "Bullfinch"),
            Tit => ("Синичка", "Great tit"),
            IdleSaver => ("Запуск при бездействии", "Start when idle"),
            IdleMinutes => ("мин", "min"),
            StartSnow => ("Включать снег при входе", "Start the overlay at sign-in"),
            CloseToTray => (
                "Сворачивать в трей при нажатии ×",
                "Minimize to tray when clicking ×",
            ),
            CheckUpdates => ("Проверять обновления на GitHub", "Check GitHub for updates"),
            InstallUpdates => (
                "Скачивать и устанавливать при выходе",
                "Download and install on exit",
            ),
            Pause => (
                "Пауза в полноэкранных приложениях",
                "Pause for full-screen apps",
            ),
        };
        if ru { r } else { e }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub ru: bool,
    levels: [u8; COUNT],
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            ru: true,
            levels: [
                65, 75, 0, 1, 1, 40, 55, 20, 55, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 5, 0, 0,
                0, 0,
            ],
        }
    }
}

impl Settings {
    /// A missing file is a normal first run. Other errors must not silently
    /// replace the user's privacy choice with first-run defaults.
    pub fn load(path: &Path, ru: bool) -> io::Result<Self> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    ru,
                    ..Self::default()
                });
            }
            Err(e) => return Err(e),
        };
        let mut text = String::new();
        file.take(MAX_INI_BYTES + 1).read_to_string(&mut text)?;
        if text.len() as u64 > MAX_INI_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "INI too large"));
        }
        Ok(Self::decode(&text, ru))
    }

    pub fn get(self, k: Key) -> u8 {
        self.levels[k as usize]
    }
    pub fn on(self, k: Key) -> bool {
        self.get(k) != 0
    }
    pub fn set(&mut self, k: Key, value: i32) {
        self.levels[k as usize] = match k {
            IdleMinutes => value.clamp(1, MAX_IDLE_MINUTES.into()) as u8,
            IdleSaver | StartSnow | CheckUpdates | InstallUpdates | CloseToTray => {
                u8::from(value == 1)
            }
            _ => value.clamp(0, if k.slider() { 100 } else { 1 }) as u8,
        };
    }
    pub fn decode(text: &str, ru: bool) -> Self {
        let mut config = Self {
            ru,
            ..Self::default()
        };
        // Only one explicit Privacy=0 permits a live desktop in a saved file.
        // Missing, malformed or repeated privacy settings keep it hidden.
        let mut privacy_seen = false;
        let mut seen = [false; APP.len()];
        config.set(Privacy, 1);
        for line in text.trim_start_matches('\u{feff}').lines() {
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            let (key, value) = (key.trim(), value.trim());
            if key.eq_ignore_ascii_case("Privacy") {
                config.set(Privacy, i32::from(privacy_seen || value != "0"));
                privacy_seen = true;
                continue;
            }
            if let Some(i) = APP.iter().position(|k| format!("{k:?}") == key) {
                config.set(APP[i], i32::from(!seen[i] && value == "1"));
                seen[i] = true;
                continue;
            }
            match (key, value) {
                // Accept the earlier preview's languageOverride as well.
                ("language" | "languageOverride", "ru" | "en") => config.ru = value == "ru",
                _ => {
                    if let Ok(n) = value.parse::<i32>()
                        && let Some(k) = SAVER
                            .into_iter()
                            .chain(DESKTOP)
                            .chain(CAST)
                            .chain([IdleMinutes])
                            .find(|k| format!("{k:?}") == key)
                    {
                        config.set(k, n);
                    }
                }
            }
        }
        if !config.on(CheckUpdates) {
            config.set(InstallUpdates, 0);
        }
        config
    }
    pub fn encode(self) -> String {
        let mut text = format!("language={}\n", if self.ru { "ru" } else { "en" });
        for k in SAVER
            .into_iter()
            .chain(DESKTOP)
            .chain(CAST)
            .chain([IdleMinutes])
            .chain(APP)
        {
            text.push_str(&format!("{k:?}={}\n", self.get(k)));
        }
        text
    }
    pub fn save(self, path: &Path) -> io::Result<()> {
        let temp = path.with_extension(format!("ini.{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp)?;
        let result = file
            .write_all(self.encode().as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
}
