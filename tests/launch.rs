use std::{num::NonZeroUsize, process::Command};
use winter_magic_desktop::launch::{Launch, parse};

#[test]
fn default_is_settings_and_desktop_is_explicit() {
    let settings = Launch::Settings { owner: None };
    assert_eq!(parse(&[]), Ok(settings));
    assert_eq!(parse(&["/C"]), Ok(settings));
    assert_eq!(parse(&["--desktop"]), Ok(Launch::Desktop));
    assert_eq!(parse(&["--startup"]), Ok(Launch::Startup));
    assert!(parse(&["--startup", "--desktop"]).is_err());
    assert_eq!(parse(&["/s"]), Ok(Launch::ScreenSaver));
    assert_eq!(parse(&["-S"]), Ok(Launch::ScreenSaver));
}

#[test]
fn panel_drafts_have_separate_launch_modes() {
    assert_eq!(parse(&["--try-saver"]), Ok(Launch::TrySaver));
    assert_eq!(parse(&["--idle-saver"]), Ok(Launch::IdleSaver));
    assert!(parse(&["--idle-saver", "/s"]).is_err());
    assert_eq!(parse(&["--try-desktop"]), Ok(Launch::TryDesktop));
    assert!(parse(&["--try-saver", "/s"]).is_err());
    assert!(parse(&["--try-desktop", "123"]).is_err());
}

#[test]
fn graphics_diagnostic_requires_an_explicit_standalone_switch() {
    assert_eq!(parse(&["--check-graphics"]), Ok(Launch::CheckGraphics));
    assert!(parse(&["--check-graphics", "/s"]).is_err());
}

#[cfg(windows)]
#[test]
#[ignore = "requires an interactive Windows desktop with DirectComposition"]
fn graphics_smoke_test() {
    let result = Command::new(env!("CARGO_BIN_EXE_WinterMagicDesktop"))
        .arg("--check-graphics")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("WARP:"));
}

#[test]
fn accepts_separate_or_inline_native_window_handles() {
    let handle = NonZeroUsize::MAX;
    let value = handle.to_string();
    let preview = Launch::Preview { parent: handle };
    let settings = Launch::Settings {
        owner: Some(handle),
    };
    assert_eq!(parse(&["/P", &value]), Ok(preview));
    assert_eq!(parse(&[&format!("-p:{value}")]), Ok(preview));
    assert_eq!(parse(&[&format!("/c:{value}")]), Ok(settings));
    assert_eq!(parse(&["/C", &value]), Ok(settings));
}

#[test]
fn bad_arguments_cannot_fall_back_to_a_full_screen_session() {
    for args in [
        &["/p"][..],
        &["/p:0"],
        &["/p", "-1"],
        &["/p", "+1"],
        &["/p", "1", "2"],
        &["/c:"],
        &["/c", "18446744073709551616"],
        &["/s:1"],
        &["/s", "/p"],
        &["--desktop", "22"],
        &["/unknown"],
        &[""],
    ] {
        assert!(parse(args).is_err(), "{args:?}");
    }
}

#[test]
fn binary_reports_version_and_rejects_missing_preview_parent() {
    let exe = env!("CARGO_BIN_EXE_WinterMagicDesktop");
    let version = Command::new(exe).arg("--version").output().unwrap();
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
    let invalid = Command::new(exe).arg("/p").output().unwrap();
    assert_eq!(invalid.status.code(), Some(2));
}
