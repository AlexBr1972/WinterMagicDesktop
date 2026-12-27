use super::*;

fn no_launch(_: bool, _: Settings) -> io::Result<()> {
    panic!("Unexpected preview request")
}

pub(in crate::host) fn check_stop(hwnd: HWND) -> Result<()> {
    let mut panel = Panel {
        overlay: overlay_window(),
        desktop: true,
        ..Default::default()
    };
    assert_eq!(panel.overlay, Some(hwnd));
    let original = panel.prefs;
    {
        let mut draft = LiveDraft {
            original,
            sent: None,
        };
        panel.prefs.set(Opacity, 37);
        panel.prefs.set(Fox, 0);
        draft.sync(&panel)?;
        draft.sync(&panel)?;
    }
    for expected in [panel.prefs, original] {
        let mut msg = MSG::default();
        // SAFETY: Read only this test's value-only messages on its hidden window.
        unsafe {
            assert!(
                PeekMessageW(&mut msg, Some(hwnd), live::UPDATE, live::UPDATE, PM_REMOVE).as_bool()
            );
        }
        assert_eq!(msg.wParam.0, live::pack(expected));
    }
    assert!(panel.stoppable());
    assert_eq!(panel.hit(430., 505.), Some(TryMode));
    panel.activate(TryMode, Path::new("."), no_launch)?;
    assert!(!panel.stoppable());
    Ok(())
}

pub(in crate::host) fn check_artwork(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let fonts = Fonts::new()?;
    let mut panel = Panel::default();
    for zoom in [0.75, 1., 1.25, 1.5, 2.] {
        surface.resize(((WIDTH * zoom) as u32, (HEIGHT * zoom) as u32))?;
        let points: Vec<_> = (1..54)
            .flat_map(|y| {
                (1..75).map(move |x| {
                    (
                        (x as f32 * 10. * zoom) as u32,
                        (y as f32 * 10. * zoom) as u32,
                    )
                })
            })
            .collect();
        for ru in [true, false] {
            panel.prefs.ru = ru;
            panel.system = idle::SystemSaver::Off;
            for (desktop, private, interactive, status) in [
                (true, false, false, Status::Idle),
                (false, true, true, Status::Idle),
                (false, false, true, Status::Idle),
                (false, false, false, Status::Idle),
                (true, false, false, Status::HotkeyBusy),
                (true, false, false, Status::Failed),
                (false, false, true, Status::Failed),
                (true, false, false, Status::Running),
                (false, false, true, Status::Running),
            ] {
                panel.desktop = desktop;
                panel.previews[usize::from(desktop)] = status;
                panel.prefs.set(Privacy, i32::from(private));
                panel.prefs.set(Interactive, i32::from(interactive));
                panel.frame(surface, &fonts, zoom)?;
                let samples = crate::graphics::sample_pixels(graphics, surface, &points)?;
                let colors: std::collections::HashSet<_> = samples
                    .iter()
                    .zip(&points)
                    .filter(|(_, p)| p.0 < (244. * zoom) as u32 && p.1 > (140. * zoom) as u32)
                    .map(|(p, _)| p)
                    .collect();
                assert!(
                    colors.len() > 20,
                    "Panel illustration was not rendered ({} colors)",
                    colors.len()
                );
                assert!(samples.iter().all(|p| p[3] == 255));
                surface.present()?;
            }
            panel.desktop = false;
            panel.previews[0] = Status::Idle;
            panel.prefs.set(IdleSaver, 1);
            panel.prefs.set(IdleMinutes, 120);
            panel.saved = panel.prefs;
            panel.saved_once = true;
            for system in [
                idle::SystemSaver::On,
                idle::SystemSaver::Off,
                idle::SystemSaver::Unknown,
            ] {
                panel.system = system;
                panel.frame(surface, &fonts, zoom)?;
                surface.present()?;
            }
            panel.prefs.set(IdleSaver, 0);
            panel.desktop = true;
            panel.previews[1] = Status::Idle;
            panel.expanded = true;
            panel.prefs.set(Hare, 0);
            panel.frame(surface, &fonts, zoom)?;
            let marks = [Tree, Hare].map(|k| {
                let [x, y, _, _] = panel.bounds(Member(k));
                (((x + 14.) * zoom) as u32, ((y + 14.) * zoom) as u32)
            });
            let pixels = crate::graphics::sample_pixels(graphics, surface, &marks)?;
            assert_ne!(pixels[0], pixels[1]);
            surface.present()?;
            panel.expanded = false;
            panel.frame(surface, &fonts, zoom)?;
            surface.present()?;
        }
    }
    // The focused row should have an even tint on both sides of the label.
    surface.resize((WIDTH as u32, HEIGHT as u32))?;
    panel.desktop = false;
    panel.focus = Some(Row(Snow));
    panel.frame(surface, &fonts, 1.)?;
    let [left, top, _, bottom] = panel.bounds(Row(Snow));
    let y = ((top + bottom) / 2.) as u32;
    let x = left as u32;
    let points = [(x - 10, y), (x - 3, y), (TRACK_LEFT as u32 - 20, y)];
    let pixels = crate::graphics::sample_pixels(graphics, surface, &points)?;
    assert_ne!(pixels[0], pixels[1], "Focus highlight is missing");
    assert_eq!(pixels[1], pixels[2], "Unexpected stripe on the left edge");
    surface.present()?;
    Ok(())
}

#[test]
fn dismiss_label_describes_what_remains_in_the_tray() {
    let mut panel = Panel::default();
    assert_eq!(panel.dismiss_label(), "Закрыть");
    panel.prefs.set(IdleSaver, 1);
    assert_eq!(panel.dismiss_label(), "Отмена");
    assert!(!panel.hide_on_close());
    panel.saved = panel.prefs;
    assert!(panel.hide_on_close());
    assert_eq!(panel.dismiss_label(), "Свернуть в трей");
    panel.prefs.set(IdleSaver, 0);
    assert_eq!(panel.dismiss_label(), "Отмена");
    assert!(panel.hide_on_close());
    panel.prefs = panel.saved;
    panel.owned = true;
    assert_eq!(panel.dismiss_label(), "Закрыть");
    panel.prefs.set(IdleSaver, 0);
    panel.saved = panel.prefs;
    panel.owned = false;
    panel.overlay = Some(HWND::default());
    for desktop in [true, false] {
        panel.desktop = desktop;
        assert_eq!(panel.dismiss_label(), "Свернуть в трей");
    }
    panel.prefs.ru = false;
    assert_eq!(panel.dismiss_label(), "Cancel");
    panel.saved = panel.prefs;
    assert_eq!(panel.dismiss_label(), "Minimize to tray");
    panel.overlay = None;
    assert_eq!(panel.dismiss_label(), "Close");
}

#[test]
fn snowfall_is_the_first_setting_after_the_profile_tabs() {
    let mut panel = Panel {
        focus: Some(Desktop),
        ..Default::default()
    };
    panel.key(VK_TAB, false, false);
    assert_eq!(panel.focus, Some(Row(Snow)));
    assert_eq!(panel.hit(550., 141.), Some(Row(Snow)));
    assert_eq!(panel.hit(700., 141.), None);
    panel.key(VK_TAB, true, false);
    assert_eq!(panel.focus, Some(Desktop));
}

#[test]
fn idle_timer_has_independent_delay_and_manual_preview() {
    let mut panel = Panel {
        system: idle::SystemSaver::On,
        ..Default::default()
    };
    let path = Path::new(".");
    assert_eq!(panel.hit(560., 394.), None);
    assert_eq!(panel.hit(708., 394.), Some(Row(IdleSaver)));
    assert_eq!(panel.hit(525., 394.), Some(Less));
    assert_eq!(panel.hit(650., 394.), Some(More));
    assert_eq!(panel.hit(635., 437.), Some(WindowsSaver));
    panel.activate(Row(IdleSaver), path, no_launch).unwrap();
    panel.activate(More, path, no_launch).unwrap();
    assert_eq!(panel.prefs.get(IdleMinutes), 6);
    panel
        .activate(TryMode, path, |desktop, prefs| {
            assert!(!desktop && prefs.on(IdleSaver));
            Ok(())
        })
        .unwrap();
    panel.activate(Desktop, path, no_launch).unwrap();
    panel.activate(Reset, path, no_launch).unwrap();
    assert!(panel.prefs.on(IdleSaver));
    assert!(!panel.enabled(WindowsSaver));
    panel.activate(Saver, path, no_launch).unwrap();
    panel.activate(Reset, path, no_launch).unwrap();
    assert!(!panel.prefs.on(IdleSaver));
    assert_eq!(panel.prefs.get(IdleMinutes), 5);
    panel.system = idle::SystemSaver::Off;
    assert!(!panel.enabled(WindowsSaver));
}

#[test]
fn character_picker_stays_open_and_preserves_the_subset() {
    let mut panel = Panel {
        desktop: true,
        ..Default::default()
    };
    let path = Path::new(".");
    assert_eq!(panel.hit(585., 271.), Some(Picker));
    panel.activate(Picker, path, no_launch).unwrap();
    assert_eq!(panel.focus, Some(Member(Tree)));
    for id in panel.controls() {
        let [l, t, r, b] = panel.bounds(id);
        assert_eq!(panel.hit((l + r) / 2., (t + b) / 2.), Some(id));
        assert!(matches!(id, Member(_) | Picker));
    }
    panel.key(VK_DOWN, false, false);
    panel.key(VK_RIGHT, false, false);
    assert_eq!(panel.key(VK_SPACE, false, false), Some(Member(Fox)));
    panel.activate(Member(Fox), path, no_launch).unwrap();
    assert!(panel.expanded && !panel.prefs.on(Fox));
    assert_eq!(panel.key(VK_ESCAPE, false, false), None);
    assert_eq!(panel.focus, Some(Picker));
    assert!(!panel.expanded);
    for on in [false, true] {
        panel.activate(Row(Characters), path, no_launch).unwrap();
        assert_eq!(panel.prefs.on(Characters), on);
        assert!(!panel.prefs.on(Fox));
    }
    panel.activate(Reset, path, no_launch).unwrap();
    assert!(CAST.into_iter().all(|k| panel.prefs.on(k)));
}

#[test]
fn clearing_all_characters_and_reenabling_the_group_restores_them() {
    let mut panel = Panel {
        desktop: true,
        ..Default::default()
    };
    let path = Path::new(".");
    panel.activate(Picker, path, no_launch).unwrap();
    for k in CAST {
        panel.activate(Member(k), path, no_launch).unwrap();
    }
    assert!(!panel.prefs.on(Characters));
    panel.activate(Picker, path, no_launch).unwrap();
    panel.activate(Row(Characters), path, no_launch).unwrap();
    assert!(panel.prefs.on(Characters) && CAST.iter().all(|&k| panel.prefs.on(k)));
}

#[test]
fn previews_accept_only_a_complete_panel_draft() {
    let mut prefs = Settings::default();
    for private in [0, 1] {
        prefs.set(Privacy, private);
        let text = prefs.encode();
        assert_eq!(draft(&text).unwrap(), prefs);
        assert!(draft(text.trim_end()).is_err());
        assert!(draft(&format!("{text}Privacy=0\n")).is_err());
    }
    assert!(draft("").is_err());
    assert!(draft("Privacy=0\n").is_err());
}

#[test]
fn a_running_preview_rejects_duplicate_clicks_and_keys() {
    let mut panel = Panel {
        focus: Some(TryMode),
        ..Default::default()
    };
    let path = Path::new(".");
    panel.prefs.set(Music, 17);
    let expected = panel.prefs;
    panel
        .activate(TryMode, path, |desktop, prefs| {
            assert!(!desktop);
            assert_eq!(prefs, expected);
            Ok(())
        })
        .unwrap();
    assert_eq!(panel.preview_status(), Status::Running);
    assert_eq!(panel.hit(450., 507.), None);
    assert_eq!(panel.key(VK_RETURN, false, false), None);
    assert!(!panel.activate(TryMode, path, no_launch).unwrap());
    panel.navigate(false);
    assert_eq!(panel.focus, Some(Cancel));
    panel.navigate(true);
    assert_eq!(panel.focus, Some(Reset));
    assert!(panel.preview_finished(false, Status::finished(false, Some(0))));
    assert_eq!(panel.hit(450., 507.), Some(TryMode));
    assert_eq!(panel.focus, Some(Reset));
    assert_eq!(panel.prefs, expected);
}

#[test]
fn a_background_exit_is_reported_on_the_original_tab() {
    let mut panel = Panel::default();
    let path = Path::new(".");
    panel.activate(Desktop, path, no_launch).unwrap();
    panel
        .activate(TryMode, path, |desktop, _| {
            assert!(desktop);
            Ok(())
        })
        .unwrap();
    panel.activate(Saver, path, no_launch).unwrap();
    assert!(panel.enabled(TryMode));
    panel.activate(TryMode, path, |_, _| Ok(())).unwrap();
    let busy = Status::finished(true, Some(i32::from(HOTKEY_BUSY_EXIT)));
    assert!(!panel.preview_finished(true, busy));
    assert_eq!(panel.preview_status(), Status::Running);
    panel.activate(Desktop, path, no_launch).unwrap();
    assert_eq!(panel.preview_status(), Status::HotkeyBusy);
    assert!(panel.enabled(TryMode));
    assert_eq!(
        Status::finished(false, Some(i32::from(HOTKEY_BUSY_EXIT))),
        Status::Failed
    );
    assert_eq!(Status::finished(true, None), Status::Failed);
}

#[test]
fn failed_launch_preserves_the_draft_and_allows_retry() {
    let mut panel = Panel::default();
    let path = Path::new(".");
    panel.prefs.set(Privacy, 1);
    let draft = panel.prefs;
    let err = panel
        .activate(TryMode, path, |_, _| {
            Err(io::ErrorKind::PermissionDenied.into())
        })
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(panel.preview_status(), Status::Idle);
    assert!(panel.enabled(TryMode));
    panel.activate(TryMode, path, |_, _| Ok(())).unwrap();
    assert!(panel.preview_finished(false, Status::finished(false, Some(1))));
    assert_eq!(panel.preview_status(), Status::Failed);
    assert!(panel.enabled(TryMode));
    assert_eq!(panel.prefs, draft);
}

#[test]
fn physical_clicks_stay_aligned_after_monitor_changes() {
    let mut panel = Panel::default();
    for size in [
        (570, 411),
        (950, 685),
        (1140, 822),
        (1520, 1096),
        (676, 487),
    ] {
        let zoom = placement::scale(size);
        for desktop in [false, true] {
            panel.desktop = desktop;
            for control in panel.controls() {
                let [l, t, r, b] = panel.bounds(control);
                let px = ((l + r) * 0.5 * zoom).round() as isize;
                let py = ((t + b) * 0.5 * zoom).round() as isize;
                let (x, y) = placement::pointer(LPARAM((py << 16) | px), zoom);
                assert_eq!(panel.hit(x, y), Some(control));
            }
        }
        let (x, y) = placement::pointer(LPARAM(-1), zoom);
        assert!(x < 0. && y < 0.);
        assert_eq!(panel.hit(x, y), None);
    }
}

#[test]
fn panel_hit_regions_and_keyboard_navigation() {
    let mut panel = Panel::default();
    for desktop in [true, false] {
        panel.desktop = desktop;
        for id in panel.controls() {
            let [l, t, r, b] = panel.bounds(id);
            assert!(l >= 244. && r <= WIDTH && t > 0. && b <= HEIGHT);
            assert_eq!(panel.hit((l + r) / 2., (t + b) / 2.), Some(id));
        }
    }
    panel.focus = Some(Row(Snow));
    panel.adjust(VK_END);
    assert_eq!(panel.prefs.get(Snow), 100);
    panel.prefs.set(Privacy, 1);
    panel.navigate(false);
    assert_eq!(panel.focus, Some(Row(Privacy)));
    panel.navigate(true);
    assert_eq!(panel.focus, Some(Row(Snow)));
    panel.begin_press(Row(Snow), TRACK_RIGHT);
    panel.drag(-10.);
    assert_eq!(panel.end_press(None), None);
    assert_eq!(panel.prefs.get(Snow), 0);
}

#[test]
fn only_the_focused_action_can_be_triggered_from_the_keyboard() {
    let mut panel = Panel::default();
    for key in [VK_SPACE, VK_RETURN] {
        assert_eq!(panel.key(key, false, false), None);
    }
    assert_eq!(panel.key(VK_TAB, true, false), None);
    assert_eq!(panel.focus, Some(Save));
    assert_eq!(panel.key(VK_SPACE, false, true), None);
    assert_eq!(panel.key(VK_RETURN, false, false), Some(Save));
    assert_eq!(panel.key(VK_TAB, true, false), None);
    assert_eq!(panel.key(VK_SPACE, false, false), Some(Cancel));
    assert_eq!(panel.key(VK_ESCAPE, false, false), Some(Cancel));
}

#[test]
fn slider_grab_preserves_offset_and_escape_restores_the_draft() {
    let mut panel = Panel::default();
    panel.prefs.set(Music, 57);
    let draft = panel.prefs;
    let [_, top, right, _] = panel.bounds(Row(Music));
    let grab = panel.thumb_x(Music) + 6.;
    assert_eq!(panel.hit(right - 8., top + 19.), None);
    assert_eq!(panel.hit(grab, top + 19.), Some(Row(Music)));
    panel.begin_press(Row(Music), grab);
    panel.drag(grab);
    assert_eq!(panel.prefs, draft);
    panel.drag(grab + 10. * TRACK_STEP);
    assert_eq!(panel.prefs.get(Music), 67);
    assert_eq!(panel.key(VK_TAB, false, false), None);
    assert_eq!(panel.focus, None);
    assert_eq!(panel.key(VK_ESCAPE, false, false), None);
    assert_eq!(panel.prefs, draft);
    assert_eq!(panel.end_press(Some(Save)), None);
    assert_eq!(panel.key(VK_ESCAPE, false, true), None);
}

#[test]
fn interrupted_click_never_activates_a_different_button() {
    let mut panel = Panel::default();
    panel.begin_press(TryMode, 400.);
    assert_eq!(panel.end_press(Some(Save)), None);
    panel.begin_press(Save, 650.);
    panel.cancel_press();
    assert_eq!(panel.end_press(Some(Save)), None);
    panel.begin_press(Cancel, 550.);
    assert_eq!(panel.end_press(Some(Cancel)), Some(Cancel));
}

#[test]
fn disabled_and_other_profile_controls_cannot_change_values() {
    let mut panel = Panel::default();
    panel.prefs.set(Privacy, 1);
    let draft = panel.prefs;
    for k in [Dim, DesktopSnow] {
        panel.focus = Some(Row(k));
        panel.adjust(VK_HOME);
        panel.begin_press(Row(k), TRACK_LEFT);
        panel.drag(TRACK_LEFT);
        assert!(panel.pressed.is_none());
        assert_eq!(panel.key(VK_RETURN, false, false), None);
    }
    assert_eq!(panel.prefs, draft);
}

#[test]
fn cancel_keeps_the_saved_profiles_and_save_replaces_both() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("panel-save-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("WinterMagicDesktop.ini");
    let original = Settings::default();
    original.save(&path).unwrap();
    let mut panel = Panel::default();
    panel.prefs.set(Music, 7);
    panel.prefs.set(Opacity, 83);
    panel.prefs.set(Tit, 0);
    panel.prefs.set(Privacy, 1);
    panel.prefs.set(Interactive, 0);
    panel.prefs.set(Wind, 1);
    let expected = panel.prefs;
    panel
        .activate(TryMode, &path, |desktop, prefs| {
            assert!(!desktop);
            assert_eq!(draft(&prefs.encode()).unwrap(), expected);
            assert_eq!(Settings::load(&path, false)?, original);
            Ok(())
        })
        .unwrap();
    panel.preview_finished(false, Status::Idle);
    assert!(panel.activate(Cancel, &path, no_launch).unwrap());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original.encode());
    assert!(!panel.activate(Save, &path, no_launch).unwrap());
    assert!(panel.saved_once);
    assert_eq!(panel.saved, panel.prefs);
    assert_eq!(Settings::load(&path, false).unwrap(), panel.prefs);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(folder).unwrap();
}

#[test]
fn reset_is_scoped_to_active_profile() {
    let mut panel = Panel::default();
    let unused = Path::new(".");
    panel.prefs.set(DesktopSnow, 88);
    panel.prefs.set(Music, 0);
    panel.activate(Language, unused, no_launch).unwrap();
    panel.activate(Reset, unused, no_launch).unwrap();
    assert_eq!(panel.prefs.get(Music), 40);
    assert_eq!(panel.prefs.get(DesktopSnow), 88);
    assert!(!panel.prefs.ru);
}
