//! Both executable names use the Windows screen saver command line.
use std::num::NonZeroUsize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Launch {
    Settings { owner: Option<NonZeroUsize> },
    ScreenSaver,
    IdleSaver,
    Preview { parent: NonZeroUsize },
    Desktop,
    Startup,
    TrySaver,
    TryDesktop,
    Check,
    CheckGraphics,
    CheckAudio,
    Help,
    Version,
}

/// Arguments exclude the program name. Invalid input never starts a full-screen session.
pub fn parse(args: &[&str]) -> Result<Launch, &'static str> {
    let (option, value) = match args {
        [] => return Ok(Launch::Settings { owner: None }),
        ["--desktop"] => return Ok(Launch::Desktop),
        ["--startup"] => return Ok(Launch::Startup),
        ["--try-saver"] => return Ok(Launch::TrySaver),
        ["--idle-saver"] => return Ok(Launch::IdleSaver),
        ["--try-desktop"] => return Ok(Launch::TryDesktop),
        ["--check"] => return Ok(Launch::Check),
        ["--check-graphics"] => return Ok(Launch::CheckGraphics),
        ["--check-audio"] => return Ok(Launch::CheckAudio),
        ["--help" | "/?"] => return Ok(Launch::Help),
        ["--version"] => return Ok(Launch::Version),
        [arg] => match arg.split_once(':') {
            Some((option, value)) => (option, Some(value)),
            None => (*arg, None),
        },
        [option, value] => (*option, Some(*value)),
        _ => return Err("Too many arguments"),
    };

    let handle = value.map(parse_handle).transpose()?;
    match option.strip_prefix(['/', '-']) {
        Some("s" | "S") if handle.is_none() => Ok(Launch::ScreenSaver),
        Some("c" | "C") => Ok(Launch::Settings { owner: handle }),
        Some("p" | "P") => Ok(Launch::Preview {
            parent: handle.ok_or("Preview requires a parent window")?,
        }),
        _ => Err("Invalid launch arguments"),
    }
}

fn parse_handle(value: &str) -> Result<NonZeroUsize, &'static str> {
    // The actual window must also be validated by the host before use.
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Expected a decimal window handle");
    }
    value.parse().map_err(|_| "Invalid window handle")
}
