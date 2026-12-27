//! Optional timings on hidden surfaces. No desktop enumeration, input or audio.
use super::*;

const WARMUP: usize = 30;
const SAMPLES: usize = 240;

pub(super) fn measure(class: &WindowClass, graphics: &Graphics) -> Result<()> {
    for (mode, size, snow) in [
        (Mode::Desktop, (2560, 1440), 20),
        (Mode::Saver, (2560, 1440), 65),
        (Mode::Desktop, (3840, 2160), 100),
        (Mode::Saver, (3840, 2160), 100),
    ] {
        let desktop = mode == Mode::Desktop;
        let name = if desktop { "desktop" } else { "saver" };
        let interval = if desktop { 50 } else { 33 };
        let mut view = View::create(class, graphics, mode, (0, 0), size)?;
        let scene = &mut view.scene;
        scene
            .prefs
            .set(if desktop { DesktopSnow } else { Snow }, snow);
        scene.prefs.set(Opacity, 100);
        scene.prefs.set(DesktopLights, 1);
        scene.prefs.set(Wind, 1);
        let (w, h) = (size.0 as i32, size.1 as i32);
        let mut frames = [1, 2, 3, 4].map(|id| {
            let left = w * (id as i32 - 1) / 5;
            let top = h * (5 - id as i32) / 7;
            win32::Frame {
                id,
                rect: RECT {
                    left,
                    top,
                    right: left + w / 3,
                    bottom: top + h / 3,
                },
            }
        });
        // Accumulate snow before measuring. The sample includes the sleigh at 24 s.
        for tick in 0..=200 {
            let t = tick as f32 / 10.;
            if desktop {
                scene.update_desktop(&frames, None, t);
                scene.advance_snow(t);
            } else {
                scene.update_saver(&frames, t);
                scene.advance_saver(t);
            }
        }
        let mut draw = Vec::with_capacity(SAMPLES);
        let mut total = Vec::with_capacity(SAMPLES);
        let mut next_scan = 0;
        for i in 0..WARMUP + SAMPLES {
            let ms = i * interval;
            let t = 20. + ms as f32 / 1000.;
            let left = (w as f32 * (0.12 + 0.1 * t.sin())) as i32;
            frames[0].rect.left = left;
            frames[0].rect.right = left + w / 3;
            let start = Instant::now();
            if desktop {
                scene.update_desktop(&frames, None, t);
            } else if ms >= next_scan {
                scene.update_saver(&frames, t);
                next_scan = ms + 100;
            }
            scene.render(&mut view.surface, mode, size, view.scale, t, false)?;
            let rendered = start.elapsed();
            view.surface.present()?;
            let presented = start.elapsed();
            if i >= WARMUP {
                draw.push(rendered);
                total.push(presented);
            }
        }
        for (phase, mut values) in [("draw", draw), ("with Present", total)] {
            values.sort_unstable();
            let ms = |n: usize| values[n - 1].as_secs_f64() * 1000.;
            let budget = std::time::Duration::from_millis(interval as u64);
            let late = values.iter().filter(|&&d| d > budget).count();
            println!(
                "{name} {w}x{h} snow={snow}% {phase}: p50={:.3} p95={:.3} max={:.3} ms, >{interval}ms: {late}/{SAMPLES}",
                ms(SAMPLES / 2),
                ms(SAMPLES * 95 / 100),
                ms(SAMPLES)
            );
        }
    }
    Ok(())
}
