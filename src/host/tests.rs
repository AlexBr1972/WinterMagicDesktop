use super::*;
mod performance;

#[test]
fn window_geometry_is_only_requested_for_visible_desktops() {
    let mut prefs = Settings::default();
    for hidden in [true, false] {
        prefs.set(Privacy, i32::from(hidden));
        assert!(!tracks_windows(Mode::Preview(HWND::default()), prefs));
        assert_eq!(tracks_windows(Mode::Saver, prefs), !hidden);
        assert!(tracks_windows(Mode::Desktop, prefs));
        prefs.set(Edges, 1);
        assert!(!tracks_windows(Mode::Desktop, prefs));
        assert_eq!(tracks_windows(Mode::Saver, prefs), !hidden);
        prefs.set(Edges, 0);
    }
}

#[test]
fn passive_saver_filters_jitter_but_detects_slow_motion_and_buttons() {
    let mut anchor = None;
    let mut msg = MSG {
        message: WM_MOUSEMOVE,
        ..Default::default()
    };
    for x in [-100, -99, -102, -98, -97, -96] {
        msg.pt.x = x;
        assert!(!passive_exit(&msg, &mut anchor, 1.));
    }
    msg.pt.x = -95;
    assert!(!passive_exit(&msg, &mut anchor, 2.));
    assert!(passive_exit(&msg, &mut anchor, 1.));
    for id in [
        WM_SYSKEYDOWN,
        WM_KEYDOWN,
        WM_MBUTTONDOWN,
        WM_LBUTTONDOWN,
        WM_RBUTTONDOWN,
        WM_XBUTTONDOWN,
        WM_MOUSEWHEEL,
    ] {
        msg.message = id;
        assert!(passive_exit(&msg, &mut anchor, 1.));
    }
    msg.message = WM_KEYDOWN;
    msg.wParam = WPARAM(VK_F1.0 as usize);
    assert!(passive_exit(&msg, &mut anchor, 1.));
}

#[test]
fn only_the_panel_overlay_reports_a_hotkey_conflict() {
    let code = windows::core::HRESULT::from_win32(ERROR_HOTKEY_ALREADY_REGISTERED.0);
    let busy = Error::from(code);
    assert_eq!(failure_exit(Launch::TryDesktop, &busy), HOTKEY_BUSY_EXIT);
    assert_eq!(failure_exit(Launch::Desktop, &busy), 1);
    assert_eq!(failure_exit(Launch::TrySaver, &busy), 1);
    assert_eq!(failure_exit(Launch::TryDesktop, &Error::from(E_FAIL)), 1);
}

#[test]
fn exit_target_scales_with_the_monitor() {
    assert!(scene::exit_hit((2560, 1440), 2., 2472., 88.));
    assert!(!scene::exit_hit((2560, 1440), 2., 2520., 88.));
    assert!(!scene::exit_hit((1920, 1080), 1., 0., 0.));
}

#[test]
fn preview_rejects_invalid_parent_before_opening_a_window() {
    assert!(
        run(Launch::Preview {
            parent: NonZeroUsize::MAX
        })
        .is_err()
    );
}

// Exercise the normal queue, without sending keyboard or mouse input to the user.
fn exercise_pump(mode: Mode, view: &mut View, events: &[(u32, usize, isize)]) -> Result<()> {
    let hwnd = view.window.0;
    // SAFETY: Only our own hidden window receives these value-only messages.
    unsafe {
        for &(id, wp, lp) in events {
            PostMessageW(Some(hwnd), id, WPARAM(wp), LPARAM(lp))?;
        }
        // A regression must terminate the loop rather than hang the test. The
        // close message remains queued only if the requested input worked.
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    pump(mode, std::slice::from_mut(view), None)?;
    let mut next = MSG::default();
    // SAFETY: Read back this test thread's pending input or fallback message.
    unsafe {
        assert!(PeekMessageW(&mut next, Some(hwnd), 0, 0, PM_REMOVE).as_bool());
    }
    assert_eq!(
        next.message, WM_CLOSE,
        "unexpected or premature termination"
    );
    Ok(())
}

#[test]
#[ignore = "requires a Windows desktop with DirectComposition"]
fn hidden_native_windows_and_controls() -> Result<()> {
    // SAFETY: The test executes on its own thread and releases its COM objects first.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = check_views();
    // SAFETY: Balanced initialization on this test thread.
    unsafe { CoUninitialize() };
    result
}

fn check_views() -> Result<()> {
    let class = WindowClass::register(Some(window_proc))?;
    let graphics = Graphics::new()?;
    let mut saver = View::create(&class, &graphics, Mode::Saver, (0, 0), (640, 480))?;
    saver.render(Mode::Saver, 0.)?;
    let middle = (200 << 16) | 300;
    let margin = (44. * saver.scale).round() as isize;
    let button = (margin << 16) | (640 - margin);
    let escape = (WM_KEYDOWN, VK_ESCAPE.0 as usize, 0);
    // Simulate losing capture after pressing the exit control. This hidden
    // window does not own system capture, so the release must be ignored.
    saver.pressed = true;
    saver.captured = true;
    exercise_pump(
        Mode::Saver,
        &mut saver,
        &[(WM_LBUTTONUP, 0, button), escape],
    )?;
    assert!(!saver.captured && !saver.pressed);
    exercise_pump(
        Mode::Saver,
        &mut saver,
        &[
            (WM_MOUSEMOVE, 0, middle),
            (WM_LBUTTONDOWN, 0, middle),
            (WM_LBUTTONUP, 0, middle),
            (WM_KEYDOWN, 65, 0),
            escape,
        ],
    )?;
    exercise_pump(
        Mode::Saver,
        &mut saver,
        &[
            (WM_LBUTTONUP, 0, button),
            (WM_LBUTTONDOWN, 0, middle),
            (WM_MOUSEMOVE, 0, button),
            (WM_LBUTTONUP, 0, button),
            (WM_LBUTTONDOWN, 0, button),
            (WM_LBUTTONUP, 0, middle),
            (WM_LBUTTONDOWN, 0, button),
            (WM_LBUTTONUP, 0, button),
        ],
    )?;
    let parent = saver.window.0;
    let mode = Mode::Preview(parent);
    let mut preview = View::create(&class, &graphics, mode, (0, 0), (100, 80))?;
    preview.render(mode, 1.)?;
    assert_eq!(client_size(preview.window.0)?, client_size(parent)?);
    let mut desktop = View::create(&class, &graphics, Mode::Desktop, (0, 0), (160, 120))?;
    desktop.render(Mode::Desktop, 1.)?;
    let hwnd = desktop.window.0;
    tray::check_callbacks(hwnd);
    // SAFETY: Test the hit-test handler and native styles on the owned HWND.
    unsafe {
        assert_eq!(GetParent(preview.window.0)?, parent);
        let styles = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        assert!(styles.contains(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE));
        let hit = SendMessageW(hwnd, WM_NCHITTEST, None, None);
        assert_eq!(hit.0, HTTRANSPARENT as isize);
    }
    exercise_pump(
        Mode::Desktop,
        &mut desktop,
        &[escape, (WM_HOTKEY, EXIT_HOTKEY as usize, 0)],
    )?;
    // Simulate rediscovery by a fresh panel with no child process handle.
    // SAFETY: Mark this test's own hidden window for the duration of the check.
    unsafe {
        SetWindowTextW(hwnd, OVERLAY_TITLE)?;
    }
    let mut draft = desktop.scene.prefs;
    draft.set(Wind, 1);
    draft.set(DesktopSnow, 87);
    draft.set(Characters, 0);
    live::send(hwnd, draft)?;
    exercise_pump(Mode::Desktop, &mut desktop, &[(STOP_OVERLAY, 0, 0)])?;
    assert_eq!(desktop.scene.prefs, draft);
    panel::check_stop(hwnd)?;
    exercise_pump(Mode::Desktop, &mut desktop, &[])?;
    // SAFETY: Restore the test window's original name.
    unsafe {
        SetWindowTextW(hwnd, w!("Winter Magic Desktop"))?;
    }
    exercise_pump(
        Mode::Saver,
        &mut saver,
        &[
            (WM_KEYDOWN, VK_F1.0 as usize, 0),
            (WM_KEYDOWN, VK_M.0 as usize, 0),
            escape,
        ],
    )?;
    saver.scene.prefs.set(Interactive, 0);
    exercise_pump(
        Mode::Saver,
        &mut saver,
        &[(WM_KEYDOWN, VK_F1.0 as usize, 0)],
    )?;
    exercise_pump(Mode::Saver, &mut saver, &[(WM_KEYDOWN, VK_M.0 as usize, 0)])?;
    exercise_pump(Mode::Saver, &mut saver, &[(WM_RBUTTONDOWN, 0, middle)])?;
    check_overlay_pause(&class, &graphics, parent)?;
    check_snow(&graphics, &mut desktop.surface)?;
    check_lamp(&graphics, &mut desktop.surface)?;
    compare_frames(&graphics, &mut saver.surface)?;
    check_private_frames(&graphics, &mut saver.surface, parent)?;
    check_saver_snow(&graphics, &mut saver.surface)?;
    check_sleigh(&graphics, &mut saver.surface)?;
    check_sleigh_over_snow(&graphics, &mut saver.surface)?;
    check_hints(&graphics, &mut saver.surface)?;
    panel::check_artwork(&graphics, &mut saver.surface)?;
    if std::env::var("WINTERMAGIC_BENCH").as_deref() == Ok("1") {
        performance::measure(&class, &graphics)?;
    }
    Ok(())
}

fn check_overlay_pause(class: &WindowClass, graphics: &Graphics, parent: HWND) -> Result<()> {
    // Exercise the real hide/restore path in a child of a permanently hidden
    // parent. This lets us inspect WS_VISIBLE without displaying the overlay.
    let mut child = View::create(class, graphics, Mode::Preview(parent), (0, 0), (320, 180))?;
    child.scene.prefs.set(Pause, 0); // A saver must always pause the overlay.
    for (i, running) in [true, false, true, false].into_iter().enumerate() {
        let title = if running {
            SAVER_TITLE
        } else {
            w!("WinterMagicDesktop.View")
        };
        // SAFETY: Only this test's hidden top-level window gets the test title.
        unsafe { SetWindowTextW(parent, title)? };
        assert_eq!(idle::saver_running(), running);
        child.render(Mode::Desktop, i as f32)?;
        assert_eq!(child.paused, running);
        // SAFETY: The child and its parent are owned by the test thread.
        unsafe {
            let style = WINDOW_STYLE(GetWindowLongW(child.window.0, GWL_STYLE) as u32);
            assert_eq!(style.contains(WS_VISIBLE), !running);
            assert!(!IsWindowVisible(child.window.0).as_bool());
        }
    }
    Ok(())
}

fn check_snow(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let size = (1600, 900);
    surface.resize(size)?;
    let mut scene = scene::Scene::new((0, 0), size);
    scene.prefs.set(Opacity, 100);
    scene.prefs.set(DesktopSnow, 64);
    scene.prefs.set(Characters, 0);
    let frame = win32::Frame {
        id: 42,
        rect: RECT {
            left: 200,
            top: 165,
            right: 1380,
            bottom: 710,
        },
    };
    let area = RECT {
        left: 0,
        top: 0,
        right: 1600,
        bottom: 855,
    };
    scene.update_desktop(&[frame], Some(area), 0.);
    scene.render(surface, Mode::Desktop, size, 1., 0., false)?;
    let ridge: Vec<_> = (205..1375).map(|x| (x, 162)).collect();
    let opaque = |samples: Vec<[u8; 4]>| samples.iter().filter(|p| p[3] > 180).count();
    let floor: Vec<_> = (0..1600).map(|x| (x, 851)).collect();
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &ridge)?) < 30);
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &floor)?) < 60);
    for i in 1..=1200 {
        scene.advance_snow(i as f32 / 10.);
    }
    scene.prefs.set(Characters, 1);
    scene.prefs.set(DesktopLights, 1);
    scene.prefs.set(Wind, 1);
    scene.desktop_pointer(400., 815., 119.71);
    scene.desktop_pointer(1410., 795., 119.8);
    scene.render(surface, Mode::Desktop, size, 1., 120., false)?;
    let region = |x0: u32, y0: u32, w: u32, h: u32| {
        (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| (x, y)))
            .collect::<Vec<_>>()
    };
    let friends = region(1370, 765, 170, 60);
    let body = region(390, 797, 20, 12);
    assert!(
        opaque(crate::graphics::sample_pixels(graphics, surface, &body)?) > 110,
        "snowman's lower body missing"
    );
    assert!(
        opaque(crate::graphics::sample_pixels(graphics, surface, &friends)?) > 1200,
        "missing holiday characters"
    );
    scene.prefs.set(Characters, 0);
    scene.render(surface, Mode::Desktop, size, 1., 120., false)?;
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &friends)?) < 300);
    // A single unchecked character must not leave lights or a floating staff.
    scene.prefs.set(Characters, 1);
    scene.prefs.set(Tree, 0);
    scene.prefs.set(Frost, 0);
    scene.prefs.set(Snowman, 0);
    scene.render(surface, Mode::Desktop, size, 1., 120., false)?;
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &friends)?) < 300);
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &body)?) < 20);
    for (key, x) in [(Tree, 1488), (Frost, 1415)] {
        scene.prefs.set(key, 1);
        scene.render(surface, Mode::Desktop, size, 1., 120., false)?;
        let own = region(x - 18, 787, 36, 41);
        assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &own)?) > 240);
        scene.prefs.set(key, 0);
    }
    scene.prefs.set(Characters, 0);
    scene.prefs.set(DesktopLights, 0);
    scene.set_desktop_prefs({
        let mut p = scene.prefs;
        p.set(Wind, 0);
        p
    });
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &ridge)?) > 1080);
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &floor)?) > 1500);
    scene.desktop_pointer(600., 100., 120.);
    scene.desktop_pointer(600., 190., 120.);
    scene.render(surface, Mode::Desktop, size, 1., 120., false)?;
    let swept: Vec<_> = (595..606).map(|x| (x, 162)).collect();
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &swept)?) >= 9);
    scene.prefs.set(Wind, 1);
    scene.desktop_pointer(600., 100., 120.);
    scene.desktop_pointer(600., 190., 120.05);
    scene.render(surface, Mode::Desktop, size, 1., 120.05, false)?;
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &swept)?) < 6);
    let deep: Vec<_> = (280..1300).map(|x| (x, 153)).collect();
    let before = opaque(crate::graphics::sample_pixels(graphics, surface, &deep)?);
    let mut shifted = frame;
    shifted.rect.left += 48;
    shifted.rect.right += 48;
    scene.update_desktop(&[shifted], Some(area), 120.1);
    scene.update_desktop(&[frame], Some(area), 120.2);
    scene.render(surface, Mode::Desktop, size, 1., 120.2, false)?;
    let after = opaque(crate::graphics::sample_pixels(graphics, surface, &deep)?);
    assert!(
        before > 450 && after < before / 2,
        "shake: {before} -> {after}"
    );
    scene.update_desktop(&[], Some(area), 120.25);
    scene.render(surface, Mode::Desktop, size, 1., 120.25, false)?;
    assert!(opaque(crate::graphics::sample_pixels(graphics, surface, &ridge)?) < 120);
    scene.prefs.set(Opacity, 0);
    scene.render(surface, Mode::Desktop, size, 1., 120.3, false)?;
    assert!(
        crate::graphics::sample_pixels(graphics, surface, &floor)?
            .iter()
            .all(|p| p[3] == 0)
    );
    surface.present()
}

fn check_lamp(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    surface.draw(scene::test_lamp)?;
    let points: Vec<_> = (12..53).map(|x| (80 + x, 80)).collect();
    let samples = crate::graphics::sample_pixels(graphics, surface, &points)?;
    assert!(samples.windows(2).all(|w| w[0][3] >= w[1][3]));
    assert!(samples.windows(2).filter(|w| w[0][3] != w[1][3]).count() > 25);
    surface.present()
}

fn check_private_frames(graphics: &Graphics, surface: &mut Surface, parent: HWND) -> Result<()> {
    for (mode, size) in [
        (Mode::Saver, (801, 451)),
        (Mode::Preview(parent), (317, 179)),
    ] {
        surface.resize(size)?;
        let mut scene = scene::Scene::new((0, 0), size);
        scene.prefs.set(Dim, 0);
        scene.prefs.set(Privacy, i32::from(mode == Mode::Saver));
        scene.render(surface, mode, size, 1., 0., false)?;
        let points: Vec<_> = (0..size.1)
            .flat_map(|y| (0..size.0).map(move |x| (x, y)))
            .collect();
        assert!(
            crate::graphics::sample_pixels(graphics, surface, &points)?
                .iter()
                .all(|p| p[3] == 255)
        );
        surface.present()?;
    }
    Ok(())
}

fn check_saver_snow(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let size = (1600, 900);
    surface.resize(size)?;
    let mut scene = scene::Scene::new((0, 0), size);
    for key in [Dim, DesktopSnow, Opacity, Wind, Characters, Tree, Snowman] {
        scene.prefs.set(key, 0);
    }
    scene.prefs.set(Edges, 1);
    let frame = win32::Frame {
        id: 7,
        rect: RECT {
            left: 210,
            top: 280,
            right: 1320,
            bottom: 695,
        },
    };
    scene.update_saver(&[frame], 0.);
    let ridge: Vec<_> = (220..1310).map(|x| (x, 277)).collect();
    let opaque = |points: &[_], surface: &Surface| -> Result<usize> {
        Ok(crate::graphics::sample_pixels(graphics, surface, points)?
            .iter()
            .filter(|p| p[3] > 180)
            .count())
    };
    scene.render(surface, Mode::Saver, size, 1., 0., false)?;
    assert!(opaque(&ridge, surface)? < 30);
    for i in 1..=400 {
        scene.advance_saver(i as f32 / 10.);
    }
    scene.render(surface, Mode::Saver, size, 1., 40., false)?;
    assert!(opaque(&ridge, surface)? > 1000);
    scene.pointer(scene::Pointer::Move, 625., 220., 40.);
    scene.pointer(scene::Pointer::Move, 625., 305., 40.05);
    scene.render(surface, Mode::Saver, size, 1., 40.05, false)?;
    assert!(opaque(&ridge[401..410], surface)? < 6);
    // With snowfall and all interaction disabled, animation and the cast remain.
    let mut still = scene::Scene::new((0, 0), size);
    still.prefs = scene.prefs;
    still.prefs.set(Snow, 0);
    still.prefs.set(Interactive, 0);
    still.update_saver(&[frame], 0.);
    let body: Vec<_> = (720..820)
        .flat_map(|y| (303..343).map(move |x| (x, y)))
        .collect();
    still.render(surface, Mode::Saver, size, 1., 0., false)?;
    let before = crate::graphics::sample_pixels(graphics, surface, &body)?;
    still.render(surface, Mode::Saver, size, 1., 3., false)?;
    assert!(opaque(&body, surface)? > 2500);
    assert_ne!(
        before,
        crate::graphics::sample_pixels(graphics, surface, &body)?
    );
    assert!(opaque(&ridge, surface)? < 5);
    surface.present()
}

fn check_hints(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let size = (1280, 720);
    surface.resize(size)?;
    for ru in [true, false] {
        for interactive in [true, false] {
            let mut scene = scene::Scene::new((0, 0), size);
            scene.prefs.ru = ru;
            scene.prefs.set(Interactive, i32::from(interactive));
            scene.prefs.set(Dim, 0);
            scene.prefs.set(Snow, 0);
            scene.update_saver(&[], 0.);
            let points: Vec<_> = (94..116)
                .flat_map(|y| (50..356).map(move |x| (x, y)))
                .collect();
            let opacity = |surface: &Surface| -> Result<u8> {
                let pixels = crate::graphics::sample_pixels(graphics, surface, &points)?;
                assert!(pixels.iter().filter(|p| p[2] > 100).count() > 35);
                Ok(pixels.iter().map(|p| p[3]).min().unwrap())
            };
            for time in [0., 12., 600.] {
                scene.render(surface, Mode::Saver, size, 1., time, false)?;
                assert!((170..=175).contains(&opacity(surface)?));
            }
            if interactive {
                scene.hint_cursor(110, 105);
                scene.render(surface, Mode::Saver, size, 1., 601., false)?;
                assert_eq!(opacity(surface)?, 255);
                scene.hint_cursor(-200, 105);
                for pinned in [false, true, false] {
                    scene.render(surface, Mode::Saver, size, 1., 602., false)?;
                    assert_eq!(opacity(surface)? == 255, pinned);
                    scene.toggle_hint_contrast();
                }
            }
        }
    }
    surface.present()
}

fn check_sleigh(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let size = (1920, 1080);
    surface.resize(size)?;
    let mut scene = scene::Scene::new((0, 0), size);
    scene.prefs.set(Dim, 0);
    scene.prefs.set(Snow, 0);
    scene.update_saver(&[], 0.);
    let sky: Vec<_> = (118..420)
        .step_by(2)
        .flat_map(|y| (300..1600).step_by(2).map(move |x| (x, y)))
        .collect();
    let mut flight = |time| -> Result<usize> {
        scene.render(surface, Mode::Saver, size, 1., time, false)?;
        let pixels = crate::graphics::sample_pixels(graphics, surface, &sky)?;
        Ok(pixels.iter().filter(|p| p[3] > 220 && p[2] > p[0]).count())
    };
    assert!(flight(16.)? < 100);
    assert!(flight(24.)? > 4000);
    assert!(flight(34.)? < 100);
    // Click the bow of the large red parcel. Its lid lifts and its base remains.
    let raised: Vec<_> = (834..846)
        .flat_map(|y| (1514..1543).map(move |x| (x, y)))
        .collect();
    let base: Vec<_> = (950..974)
        .flat_map(|y| (1442..1492).map(move |x| (x, y)))
        .collect();
    let red = |points: &[_], surface: &Surface| -> Result<usize> {
        Ok(crate::graphics::sample_pixels(graphics, surface, points)?
            .iter()
            .filter(|p| p[2] > p[0].saturating_add(60))
            .count())
    };
    let closed = red(&raised, surface)?;
    scene.pointer(scene::Pointer::Down, 1472., 890., 34.1);
    assert_eq!(
        scene.pointer(scene::Pointer::Up, 1472., 890., 34.2),
        Some(winter_magic_desktop::sound::Cue::Unwrap)
    );
    scene.render(surface, Mode::Saver, size, 1., 34.6, false)?;
    let lifted = red(&raised, surface)?;
    assert!(
        lifted > 220 && lifted > closed + 100,
        "pixels at raised lid: {closed} -> {lifted}"
    );
    assert!(red(&base, surface)? > 500);
    surface.present()
}

fn check_sleigh_over_snow(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    let size = (1920, 1080);
    surface.resize(size)?;
    // At 24 s the sleigh is centred at (645, 241). Place a snowy window
    // through the body, with exposed snow on both sides of the runners.
    let window = win32::Frame {
        id: 17,
        rect: RECT {
            left: 400,
            top: 264,
            right: 1450,
            bottom: 750,
        },
    };
    let points: Vec<_> = (260..263)
        .flat_map(|y| (430..760).map(move |x| (x, y)))
        .collect();
    let mut sample = |frames: &[win32::Frame]| -> Result<_> {
        let mut scene = scene::Scene::new((0, 0), size);
        scene.prefs.set(Dim, 0);
        scene.prefs.set(Snow, 100);
        scene.update_saver(frames, 0.);
        for i in 1..=240 {
            scene.advance_saver(i as f32 / 10.);
        }
        // Remove falling flakes at the same instant, retaining the bank.
        scene.prefs.set(Snow, 0);
        scene.render(surface, Mode::Saver, size, 1., 24., false)?;
        crate::graphics::sample_pixels(graphics, surface, &points)
    };
    let clear = sample(&[])?;
    let snowy = sample(&[window])?;
    let mut visible_snow = 0;
    let mut sleigh = 0;
    for ((&(x, y), before), after) in points.iter().zip(clear).zip(snowy) {
        if x < 510 && before[3] < 50 && after[3] > 200 {
            visible_snow += 1;
        }
        if (560..730).contains(&x) && before[3] == 255 && before[2] > before[0] {
            assert_eq!(before, after, "snow covered the sleigh at ({x}, {y})");
            sleigh += 1;
        }
    }
    assert!(
        visible_snow > 180 && sleigh > 150,
        "snow: {visible_snow}, sleigh: {sleigh}"
    );
    surface.present()
}

fn compare_frames(graphics: &Graphics, surface: &mut Surface) -> Result<()> {
    for size in [(320, 180), (1080, 1920), (2560, 1440), (3840, 2160)] {
        surface.resize(size)?;
        let mut scene = scene::Scene::new((0, 0), size);
        scene.update_saver(&[], 0.);
        let points: Vec<_> = (0..120)
            .flat_map(|y| (0..180).map(move |x| (x * size.0 / 180, y * size.1 / 120)))
            .collect();
        let mut frame = |time| -> Result<Vec<[u8; 4]>> {
            scene.render(surface, Mode::Saver, size, 1., time, false)?;
            let samples = crate::graphics::sample_pixels(graphics, surface, &points)?;
            surface.present()?;
            Ok(samples)
        };
        let a = frame(1.)?;
        let repeated = frame(1.)?;
        assert!(a == repeated, "frame at the same time changed for {size:?}");
        // Freeze the clock to distinguish a real pointer response from ambient motion.
        let (x, y) = (size.0 as f32 * 0.5, size.1 as f32 * 0.42);
        scene.pointer(scene::Pointer::Down, x, y, 0.2);
        scene.render(surface, Mode::Saver, size, 1., 1., false)?;
        let after = crate::graphics::sample_pixels(graphics, surface, &points)?;
        assert!(a != after, "no input response for {size:?}");
        scene.pointer(scene::Pointer::Cancel, x, y, 1.);
        scene.render(surface, Mode::Saver, size, 1., 1., false)?;
        let restored = crate::graphics::sample_pixels(graphics, surface, &points)?;
        assert!(a == restored, "input survived cancellation at {size:?}");
        scene.render(surface, Mode::Saver, size, 1., 25., false)?;
        let b = crate::graphics::sample_pixels(graphics, surface, &points)?;
        surface.present()?;
        let changed = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        assert!(changed > 50, "no motion at {size:?}");
        assert!(
            a.iter().filter(|p| (160..245).contains(&p[3])).count() > 2000,
            "no translucent region at {size:?}"
        );
        assert!(
            a.iter().filter(|p| p[3] == 255).count() > 1000,
            "missing opaque details at {size:?}"
        );
    }
    Ok(())
}
