//! One background check per launch and day. Only the panel can install a
//! verified package, on explicit exit. No downloaded code runs in this session.
mod http;
mod install;
use super::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use windows::{
    Data::Json::JsonObject,
    Win32::{Security::Cryptography::*, System::WinRT::*},
};

const EXE: &str = "WinterMagicDesktop.exe";
const MAX_BYTES: usize = 128 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(86400);
type Version = [u16; 3];

fn invalid() -> Error {
    Error::new(E_FAIL, "Invalid release or download")
}

fn version(tag: &str) -> Option<Version> {
    let mut parts = tag.strip_prefix('v')?.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        *n = part.parse().ok()?;
        if n.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(numbers)
}

fn current() -> Version {
    [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|s| s.parse().unwrap())
}

fn digest(data: &[u8]) -> Result<String> {
    let mut hash = [0u8; 32];
    // SAFETY: Windows' SHA-256 pseudo-handle, bounded input and 32-byte output.
    unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash).ok()?;
    }
    Ok(format!(
        "sha256:{}",
        hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

struct Asset {
    size: usize,
    sha: String,
}
struct Release {
    tag: String,
    asset: Option<Asset>,
}

fn metadata(data: &[u8]) -> Result<Release> {
    // SAFETY: This worker owns its MTA initialization. All JSON objects are
    // released before the matching uninitialization on this same thread.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = parse_metadata(data).ok();
    // SAFETY: Balanced with the successful initialization above.
    unsafe {
        RoUninitialize();
    }
    result.ok_or_else(invalid)
}

fn parse_metadata(data: &[u8]) -> Result<Release> {
    let text = std::str::from_utf8(data).map_err(|_| invalid())?;
    // JsonObject::Parse caches its activation factory across RoUninitialize.
    // Bind it to this check instead, so repeated checks can run on fresh threads.
    use windows::{Data::Json::IJsonObjectStatics, core::Interface};
    let factory = windows::core::factory::<JsonObject, IJsonObjectStatics>()?;
    let input = HSTRING::from(text);
    let mut raw = std::ptr::null_mut();
    // SAFETY: This is the IJsonObjectStatics::Parse ABI. The input HSTRING is
    // borrowed for the call; success transfers a single JsonObject reference.
    let root = unsafe {
        (factory.vtable().Parse)(factory.as_raw(), std::mem::transmute_copy(&input), &mut raw)
            .ok()?;
        if raw.is_null() {
            return Err(invalid());
        }
        JsonObject::from_raw(raw)
    };
    if root.GetNamedBoolean(&"draft".into())? || root.GetNamedBoolean(&"prerelease".into())? {
        return Err(invalid());
    }
    let tag = root.GetNamedString(&"tag_name".into())?.to_string();
    version(&tag).ok_or_else(invalid)?;
    let assets = root.GetNamedArray(&"assets".into())?;
    let mut asset = None;
    for i in 0..assets.Size()? {
        let entry = assets.GetObjectAt(i)?;
        if entry.GetNamedString(&"name".into())? != EXE {
            continue;
        }
        if asset.is_some() {
            return Err(invalid());
        }
        let size = entry.GetNamedNumber(&"size".into())?;
        let sha = entry
            .GetNamedString(&"digest".into())
            .unwrap_or_default()
            .to_string();
        if entry.GetNamedString(&"state".into())? == "uploaded"
            && (1.0..=MAX_BYTES as f64).contains(&size)
            && size.fract() == 0.
            && sha
                .strip_prefix("sha256:")
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            asset = Some(Asset {
                size: size as usize,
                sha: sha.to_ascii_lowercase(),
            });
        }
    }
    Ok(Release { tag, asset })
}

struct Package {
    tag: String,
    data: Vec<u8>,
    sha: String,
}
impl Package {
    fn verify(tag: String, asset: Asset, data: Vec<u8>) -> Result<Self> {
        if data.len() != asset.size || digest(&data)? != asset.sha {
            return Err(invalid());
        }
        let offset =
            u32::from_le_bytes(data.get(60..64).ok_or_else(invalid)?.try_into().unwrap()) as usize;
        if !data.starts_with(b"MZ") || data.get(offset..offset + 6) != Some(b"PE\0\0\x64\x86") {
            return Err(invalid());
        }
        Ok(Self {
            tag,
            data,
            sha: asset.sha,
        })
    }
}

enum Outcome {
    Current,
    Available(String),
    Unverified(String),
    Ready(Package),
}

fn check(install: bool, cancel: &AtomicBool) -> Result<Outcome> {
    evaluate(metadata(&http::latest()?)?, install, cancel, http::asset)
}

fn evaluate(
    Release { tag, asset }: Release,
    install: bool,
    cancel: &AtomicBool,
    download: impl FnOnce(&str, usize) -> Result<Vec<u8>>,
) -> Result<Outcome> {
    let remote = version(&tag).ok_or_else(invalid)?;
    if remote < current() || (remote == current() && env!("CARGO_PKG_VERSION_PRE").is_empty()) {
        return Ok(Outcome::Current);
    }
    if !install || cancel.load(Ordering::Relaxed) {
        return Ok(Outcome::Available(tag));
    }
    let Some(asset) = asset else {
        return Ok(Outcome::Unverified(tag));
    };
    let data = download(&tag, asset.size)?;
    Ok(match Package::verify(tag.clone(), asset, data) {
        Ok(package) => Outcome::Ready(package),
        Err(_) => Outcome::Unverified(tag),
    })
}

#[derive(Default, Debug, PartialEq)]
pub(super) enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(String),
    Unverified(String),
    Ready(String),
    Failed,
}

impl State {
    pub(super) fn has_release(&self) -> bool {
        matches!(
            self,
            Self::Available(_) | Self::Ready(_) | Self::Unverified(_)
        )
    }
    pub(super) fn message(&self, ru: bool) -> String {
        match (self, ru) {
            (Self::Idle, true) => {
                "Автопроверка: при запуске и раз в сутки. Только стабильные версии.".into()
            }
            (Self::Idle, false) => {
                "Stable GitHub releases only. Check at startup and once a day.".into()
            }
            (Self::Checking, true) => "Проверяем обновления на GitHub…".into(),
            (Self::Checking, false) => "Checking GitHub for updates…".into(),
            (Self::Current, true) => "Новых версий на GitHub нет.".into(),
            (Self::Current, false) => "No newer releases on GitHub.".into(),
            (Self::Available(v), true) => format!("Доступна версия {v}. Откройте «Релизы GitHub»."),
            (Self::Available(v), false) => {
                format!("Version {v} is available. Open GitHub releases.")
            }
            (Self::Ready(v), true) => {
                format!("{v} проверена. Для установки выберите «Выход» в трее.")
            }
            (Self::Ready(v), false) => {
                format!("{v} verified. Choose Exit from the tray menu to install.")
            }
            (Self::Unverified(v), true) => {
                format!("{v}: файл не прошёл проверку. Установка отменена.")
            }
            (Self::Unverified(v), false) => {
                format!("{v}: file verification failed. Installation canceled.")
            }
            (Self::Failed, true) => "Ошибка загрузки с GitHub. Повторите попытку позже.".into(),
            (Self::Failed, false) => {
                "Could not reach GitHub or read the release. Try again later.".into()
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Updates {
    pub(super) state: State,
    job: Option<thread::JoinHandle<Result<Outcome>>>,
    cancel: Arc<AtomicBool>,
    last: Option<Instant>,
    package: Option<Package>,
}

impl Updates {
    pub(super) fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        *self = Self::default();
    }
    pub(super) fn start(&mut self, saved: Settings) {
        if self.job.is_some() || self.package.is_some() {
            return;
        }
        let install = saved.on(CheckUpdates) && saved.on(InstallUpdates);
        let cancel = self.cancel.clone();
        self.last = Some(Instant::now());
        self.job = thread::Builder::new()
            .name("GitHub".into())
            .spawn(move || check(install, &cancel))
            .ok();
        self.state = if self.job.is_some() {
            State::Checking
        } else {
            State::Failed
        };
    }
    fn collect(&mut self) -> bool {
        if self.job.as_ref().is_some_and(|job| job.is_finished()) {
            self.state = match self.job.take().unwrap().join() {
                Ok(Ok(Outcome::Current)) => State::Current,
                Ok(Ok(Outcome::Available(v))) => State::Available(v),
                Ok(Ok(Outcome::Unverified(v))) => State::Unverified(v),
                Ok(Ok(Outcome::Ready(p))) => {
                    let tag = p.tag.clone();
                    self.package = Some(p);
                    State::Ready(tag)
                }
                _ => State::Failed,
            };
            return true;
        }
        false
    }
    pub(super) fn tick(&mut self, saved: Settings) -> bool {
        if self.collect() {
            return true;
        }
        if saved.on(CheckUpdates)
            && self.package.is_none()
            && self.job.is_none()
            && self.last.is_none_or(|t| t.elapsed() >= DAY)
        {
            self.start(saved);
            return true;
        }
        false
    }
    pub(super) fn install(&mut self, exe: &Path, saved: Settings) -> Result<()> {
        self.collect();
        if saved.on(CheckUpdates)
            && saved.on(InstallUpdates)
            && let Some(p) = self.package.take()
        {
            install::replace(exe, &p)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
