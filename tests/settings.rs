use winter_magic_desktop::settings::{Key::*, Settings};

#[test]
fn old_story_entries_are_ignored_without_changing_other_preferences() {
    let ini = "Privacy=0\nIdleSaver=1\nWind=1\n";
    let prefs = Settings::decode(ini, true);
    assert!(!prefs.on(Privacy) && prefs.on(IdleSaver) && prefs.on(Wind));
    for story in ["Cabins", "SnowyDesktop", "unknown"] {
        let legacy = Settings::decode(&format!("Story={story}\n{ini}"), true);
        assert_eq!(legacy, prefs);
        assert!(!legacy.encode().contains("Story="));
        assert_eq!(Settings::decode(&legacy.encode(), false), prefs);
    }
    assert!(Settings::decode("Story=Cabins", false).on(Privacy));
}

#[test]
fn idle_timer_requires_opt_in_and_a_bounded_delay() {
    for ini in [
        "",
        "Characters=1",
        "IdleSaver=2",
        "IdleSaver=-1",
        "IdleSaver=bad",
    ] {
        let prefs = Settings::decode(ini, true);
        assert!(!prefs.on(IdleSaver));
        assert_eq!(prefs.get(IdleMinutes), 5);
    }
    for (input, expected) in [(-2, 1), (0, 1), (30, 30), (125, 120)] {
        let prefs = Settings::decode(&format!("IdleSaver=1\nIdleMinutes={input}"), false);
        assert!(prefs.on(IdleSaver));
        assert_eq!(prefs.get(IdleMinutes), expected);
        assert_eq!(Settings::decode(&prefs.encode(), true), prefs);
    }
}

#[test]
fn older_profiles_keep_the_group_and_individual_choices_round_trip() {
    use winter_magic_desktop::settings::CAST;
    let mut prefs = Settings::decode("Characters=0\n", true);
    assert!(!prefs.on(Characters));
    assert!(CAST.into_iter().all(|k| prefs.on(k)));
    for k in CAST {
        prefs.set(k, 0);
        assert_eq!(Settings::decode(&prefs.encode(), false), prefs);
    }
}

#[test]
fn bad_values_are_bounded_and_unknown_entries_are_ignored() {
    let prefs = Settings::decode(
        "language=en\nSnow=-3\nWind=2\nEffects=354\nDim=bad\nother\n",
        true,
    );
    assert!(!prefs.ru);
    assert_eq!(prefs.get(Snow), 0);
    assert_eq!(prefs.get(Wind), 1);
    assert_eq!(prefs.get(Effects), 100);
    assert_eq!(prefs.get(Dim), Settings::default().get(Dim));
}

#[test]
fn saved_privacy_requires_an_unambiguous_choice() {
    for text in [
        "",
        "language=en\n",
        "Privacy=1",
        "Privacy=-1",
        "Privacy=bad",
        "Privacy=1\nPrivacy=0",
        "Privacy=0\nPrivacy=1",
        "Privacy=0\nPrivacy=0",
        "Privacy=0\nprivacy = 1",
        "Privacy=0\nPrivacy",
    ] {
        assert!(Settings::decode(text, true).on(Privacy), "{text:?}");
    }
    assert!(!Settings::decode("\u{feff}Privacy=0\r\n", false).on(Privacy));
}

#[test]
fn first_run_is_distinct_from_unreadable_settings() {
    use std::{fs, io::ErrorKind};

    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("settings-read-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("WinterMagicDesktop.ini");
    let first = Settings::load(&path, false).unwrap();
    assert!(!first.ru);
    assert!(!first.on(Privacy));
    assert!(!path.exists());

    fs::write(&path, []).unwrap();
    assert!(Settings::load(&path, true).unwrap().on(Privacy));
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert_eq!(
        Settings::load(&path, true).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    fs::write(&path, format!("Privacy=0\n{}", "x".repeat(16 * 1024))).unwrap();
    assert_eq!(
        Settings::load(&path, true).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    fs::remove_file(path).unwrap();
    fs::remove_dir(folder).unwrap();
}

#[test]
fn portable_file_survives_replacement_in_unicode_path() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("тест настроек-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("WinterMagicDesktop.ini");
    let mut prefs = Settings::default();
    prefs.save(&path).unwrap();
    prefs.set(DesktopSnow, 47);
    prefs.set(Interactive, 0);
    prefs.save(&path).unwrap();
    assert_eq!(Settings::load(&path, false).unwrap(), prefs);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(folder).unwrap();
}
