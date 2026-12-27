use super::{Canvas, Stage, ink, noise, play::Play, tint};
use std::f32::consts::{PI, TAU};
use winter_magic_desktop::settings::Key::*;

pub(super) fn paint(
    c: &Canvas<'_>,
    s: &Stage,
    time: f32,
    seed: u32,
    desktop: bool,
    play: &Play,
) -> super::Result<()> {
    if s.snowy {
        sparks(c, s, time);
        if s.prefs.on(Lights) {
            garland(c, s, time, play, s.prefs.on(Interactive))?;
        }
        return Ok(());
    }
    if !desktop {
        sparks(c, s, time);
        smoke(c, s, time);
        visitors(c, s, time)?;
        if s.prefs.on(Lights) {
            garland(c, s, time, play, false)?;
        }
        play.objects(c, s, time, None)?;
        tree_lights(c, s, time)?;
    } else if s.prefs.on(DesktopLights) {
        garland(c, s, time, play, s.prefs.on(Wind))?;
    }
    if !desktop {
        snowfall(c, s, time, seed, play);
        play.effects(c, s, time);
    }
    Ok(())
}

pub(super) fn shine(c: &Canvas<'_>, x: f32, y: f32, r: f32, alpha: f32) {
    let color = tint(0xfff8df, alpha);
    c.line([x - r * 0.68, y], [x + r * 0.68, y], 1.25, color);
    c.line([x, y - r], [x, y + r], 1.25, color);
    c.circle(x, y, r * 0.22, color);
    c.circle(x, y, r * 0.62, tint(0xffdc85, 0.18 * alpha));
}

fn sparks(c: &Canvas<'_>, s: &Stage, time: f32) {
    for i in 0..46 {
        let x = s.w * noise(i + 168);
        let y = (s.h - 348.) * noise(i + 230);
        let pulse = (0.5 + 0.5 * (time * (0.8 + noise(i)) + i as f32 * 2.37).sin()).powi(5);
        if pulse > 0.05 {
            shine(c, x, y, 2. + pulse * 6., pulse);
        }
    }
    let f = (time + 6.).rem_euclid(23.) / 1.45;
    if f < 1. {
        let x = s.w * (0.43 + 0.27 * f);
        let y = s.h * (0.115 + 0.18 * f);
        for i in 0..20 {
            let d = i as f32 / 20.;
            c.circle(
                x - d * 114.,
                y - d * 76. * s.h / s.w,
                2.8 - 2. * d,
                tint(0xffeda4, (1. - d) * (f * PI).sin()),
            );
        }
        shine(c, x, y, 12., (f * PI).sin());
    }
}

fn smoke(c: &Canvas<'_>, s: &Stage, time: f32) {
    let (cx, cy) = s.cabin();
    for (offset, k) in [(211., 0.55), (-167., 0.67), (0., 1.)] {
        for i in 0..18 {
            let f = (i as f32 / 18. + time * 0.098 + offset).rem_euclid(1.);
            let x = cx + offset + k * (-71. + f * (80. + 24. * (time * 0.77 - f * 10.).sin()));
            let y = cy - (1. - k) * 60. - k * (242. + 143. * f);
            c.circle(
                x,
                y,
                k * (4. + f * 27.),
                tint(0xfff0d4, 0.22 * (1. - f).powi(2)),
            );
        }
    }
}

pub(super) fn light(
    c: &Canvas<'_>,
    x: f32,
    y: f32,
    r: f32,
    rgb: u32,
    power: f32,
) -> super::Result<()> {
    c.glow(x, y, r * 5.6, r * 5.6, tint(rgb, 0.56 * power))?;
    c.circle(x, y, r, tint(rgb, 0.74 + power * 0.26));
    c.circle(x - r * 0.1, y - r * 0.12, r * 0.59, tint(0xfffcd4, power));
    Ok(())
}

fn garland(c: &Canvas<'_>, s: &Stage, time: f32, play: &Play, reactive: bool) -> super::Result<()> {
    for i in 0..s.spans() {
        let point = |f: f32| s.cord(i, f);
        for j in 0..32 {
            c.line(
                point(j as f32 / 32.),
                point((j + 1) as f32 / 32.),
                3.,
                ink(0x15262f),
            );
        }
        for j in 0..13 {
            let index = i * 13 + j;
            let [x, y] = point((j as f32 + 0.5) / 13.);
            if x > s.w - 107. {
                continue;
            }
            let phase = index as f32 * 0.71;
            let length = 10. + 8. * noise(index);
            let (swing, pulse) = if reactive {
                play.lamp_response(x, y + length + 5., time)
            } else {
                (0., 0.)
            };
            let dx = 2.7 * (time * 1.15 + phase * 0.25).sin() + swing;
            c.line([x, y], [x + dx, y + length], 2., ink(0x283e41));
            c.line(
                [x + dx, y + length - 5.],
                [x + dx, y + length],
                6.,
                ink(0x9d723e),
            );
            let rgb = [0xffae37, 0xff6546, 0xffc34e, 0x57e5d7, 0xffbd4d][index as usize % 5];
            light(
                c,
                x + dx,
                y + length + 5.,
                5.6 + 3. * pulse,
                if pulse > 0.45 {
                    0xffed9e
                } else {
                    play.light_color(index as usize, rgb)
                },
                (0.69 + 0.31 * (time * 1.84 - phase).sin() + pulse).min(1.),
            )?;
        }
    }
    Ok(())
}

fn tree_lights(c: &Canvas<'_>, s: &Stage, time: f32) -> super::Result<()> {
    let (x, y) = s.tree();
    let top = y - 571.;
    shine(c, x, top, 26. + (time * 1.6).sin() * 10., 0.9);
    for row in 0..6 {
        let radius = 44. + row as f32 * 29.;
        let mut last = None;
        for j in 0..=8 + row * 4 {
            let f = j as f32 / (8. + row as f32 * 4.);
            let px = x - radius * (PI * f).cos();
            let py =
                top + 69. + 79. * row as f32 + radius * (0.28 * (PI * f).sin() + 0.16 * (f - 0.5));
            if let Some(p) = last {
                c.line(p, [px, py], 1.6, tint(0xffcc63, 0.75));
            }
            last = Some([px, py]);
            let power = 0.72 + 0.28 * (time * 2.7 - j as f32 + row as f32 * 1.43).sin();
            light(c, px, py, 3.6 + noise(j) * 1.6, 0xffb632, power)?;
            if power > 0.975 && j % 5 == 0 {
                shine(c, px, py, 11., (power - 0.975) * 36.);
            }
        }
    }
    Ok(())
}

// A short passage across the upper sky. Body and leg phases share a stride.
fn visitors(c: &Canvas<'_>, s: &Stage, time: f32) -> super::Result<()> {
    let t = (time + 66.).rem_euclid(83.);
    if t > 16. {
        return Ok(());
    }
    let x = -300. + (s.w + 410.) * t / 16.;
    let y = s.h * 0.215 + 27. * (t * 0.76).sin();
    let silhouette = ink(0x08172e);
    for i in 0..32 {
        let age = (time * 0.65 + i as f32 / 32.).fract();
        let px = x - 36. - age * 212.;
        let py = y + 24. + age * 35. * (age * 6. + i as f32).sin();
        c.circle(px, py, 1. + noise(i), tint(0xffdb82, 1. - age));
    }
    c.line([x - 39., y + 23.], [x + 48., y + 23.], 3., silhouette);
    c.line([x + 48., y + 23.], [x + 58., y + 15.], 3., silhouette);
    for d in [-24., 24.] {
        c.line([x + d, y + 13.], [x + d, y + 23.], 3., silhouette);
    }
    c.ellipse(x, y + 5., 42., 12., silhouette);
    c.line([x - 35., y + 4.], [x - 48., y - 25.], 8., silhouette);
    c.line([x + 35., y + 5.], [x + 48., y - 9.], 6., silhouette);
    c.circle(x - 18., y - 9., 16., ink(0x652c33));
    c.ellipse(x + 13., y - 9., 13., 15., ink(0xb22534));
    c.circle(x + 15., y - 26., 9., ink(0xf5c08a));
    c.ellipse(x + 21., y - 21., 7., 9., ink(0xffeed8));
    c.line([x + 20., y - 35.], [x + 1., y - 39.], 9., ink(0xbe2633));
    c.circle(x, y - 39., 4., ink(0xfff5d0));
    let mut prev = [x + 27., y - 7.];
    for i in 0..3 {
        let phase = t * 7.3 + i as f32 * 1.6;
        let bx = x + 91. + 73. * i as f32;
        let by = y - 11. - 8. * i as f32 + phase.sin() * 3.;
        c.line(prev, [bx, by], 1.6, ink(0xe6b165));
        prev = [bx + 9., by];
        c.ellipse(bx, by, 18., 8., silhouette);
        c.line([bx + 12., by], [bx + 20., by - 16.], 7., silhouette);
        c.ellipse(bx + 22., by - 16., 8., 5., silhouette);
        for dx in [-7., 1.] {
            c.line(
                [bx + 20., by - 17.],
                [bx + dx + 13., by - 30.],
                1.9,
                silhouette,
            );
            c.line(
                [bx + dx + 16., by - 25.],
                [bx + dx + 17., by - 32.],
                1.6,
                silhouette,
            );
        }
        for side in [-1., 1.] {
            for leg in [-1., 1.] {
                c.line(
                    [bx + 10. * side, by + 2.],
                    [
                        bx + side * (17. + leg * 11. * phase.cos()),
                        by + 15. + 4. * leg * phase.sin(),
                    ],
                    3.,
                    silhouette,
                );
            }
        }
        if i == 2 {
            light(c, bx + 30., by - 16., 2.6, 0xff3626, 0.95)?;
        }
    }
    Ok(())
}

fn snowfall(c: &Canvas<'_>, s: &Stage, time: f32, seed: u32, play: &Play) {
    let density = s.prefs.get(Snow) as f32 * 5.05;
    let count = (density * s.w * s.h / 2_073_600.).min(850.) as u32;
    let breeze = 42. * (time * 0.22).sin() + 19. * (time * 0.54).sin();
    for i in 0..count {
        let n = i ^ seed;
        let z = noise(n);
        let speed = 18. + z * z * 83.;
        let y = (noise(n ^ 0x4000) * (s.h + 30.) + speed * time).rem_euclid(s.h + 30.) - 15.;
        let phase = TAU * noise(n ^ 0x8000);
        let wind = breeze
            + 27. * (time * 0.67 + y * 0.005 + phase).sin()
            + 12. * (time * 0.31 + phase).cos();
        let x = (noise(n ^ 0x2000) * (s.w + 48.) + wind * (0.28 + z) + time * 6.)
            .rem_euclid(s.w + 48.)
            - 24.;
        let a = (0.3 + 0.57 * z) * (0.91 + 0.09 * (phase + time * 1.2).sin());
        let (x, y) = play.deflect(x, y, time);
        let r = 0.9 + z * z * 2.9;
        if z > 0.953 {
            crystal(c, x, y, phase + time * 0.46, r * 2.65, a);
        } else {
            c.circle(x, y, r, tint(0xebfbff, a));
        }
    }
}

pub(super) fn crystal(c: &Canvas<'_>, x: f32, y: f32, angle: f32, arm: f32, a: f32) {
    for k in 0..6 {
        let (dy, dx) = (angle + TAU * k as f32 / 6.).sin_cos();
        c.line(
            [x, y],
            [x + dx * arm, y + dy * arm],
            1.35,
            tint(0xffffff, a),
        );
        for sign in [-1., 1.] {
            c.line(
                [x + dx * 0.5 * arm, y + dy * 0.5 * arm],
                [
                    x + (dx * 0.75 + dy * 0.21 * sign) * arm,
                    y + (dy * 0.75 - dx * 0.21 * sign) * arm,
                ],
                1.,
                tint(0xdcf9ff, a),
            );
        }
    }
}
