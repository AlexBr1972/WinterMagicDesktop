use super::{Canvas, Result, Stage, ink, noise, tint};
use std::f32::consts::{FRAC_PI_2, PI};

pub(super) fn paint(
    c: &Canvas<'_>,
    s: &Stage,
    live: bool,
    ledges: &[[f32; 3]],
    artwork: Option<&super::holiday::Artwork>,
) -> Result<()> {
    let (w, h) = (s.w, s.h);
    if let Some(art) = artwork {
        let dim = if live {
            s.prefs.get(super::Dim) as f32 / 100.
        } else {
            1.
        };
        c.wash(
            w,
            h,
            &[
                (0., tint(0x071932, dim)),
                (0.48, tint(0x103054, dim * 0.78)),
                (0.80, tint(0x225079, dim * 0.87)),
                (1., tint(0x77abd0, dim)),
            ],
        )?;
        if !live {
            c.glow(w * 0.29, h * 0.42, w * 0.53, h * 0.65, tint(0x3698b6, 0.40))?;
            for i in 0..190 {
                c.circle(
                    w * noise(i),
                    h * noise(i + 300),
                    0.6 + noise(i + 700),
                    tint(0xe6fbff, 0.54),
                );
            }
        }
        art.ground(c, s);
        let (x, y) = s.tree();
        c.glow(x, y - 175., 345., 361., tint(0xffc76a, 0.17))?;
        c.glow(x, y + 12., 311., 43., tint(0x395d85, 0.52))?;
        return Ok(());
    }
    let alpha = |value: f32| {
        if live {
            (value * s.prefs.get(super::Dim) as f32 / 75.).min(1.)
        } else {
            1.
        }
    };
    c.wash(
        w,
        h,
        &[
            (0., tint(0x06132d, alpha(0.96))),
            (0.34, tint(0x0a2347, alpha(0.74))),
            (0.62, tint(0x193f66, alpha(0.72))),
            (0.84, tint(0x748eb7, alpha(0.94))),
            (1., ink(0x607fa9)),
        ],
    )?;
    let (mx, my) = (w * 0.198, h * 0.235);
    c.glow(mx, my, 390., 390., tint(0x77dfff, 0.55))?;
    c.glow(mx, my, 142., 142., tint(0xffecc3, 0.78))?;
    c.circle(mx, my, 62., ink(0xffe5af));
    c.circle(mx - 2., my - 2., 59., ink(0xfff9dc));
    for (dx, dy, r) in [
        (28., 21., 13.),
        (1., 40., 6.),
        (37., 0., 5.),
        (-37., -11., 8.),
        (-21., -31., 4.),
    ] {
        c.circle(mx + dx, my + dy, r, tint(0xedbb86, 0.18));
    }
    for i in 0..310 {
        let (x, y) = (w * noise(i), h * 0.75 * noise(500 + i));
        if (x - mx).hypot(y - my) > 70. {
            c.circle(
                x,
                y,
                0.5 + noise(i + 2000),
                tint(0xd9f6ff, 0.22 + 0.46 * noise(i + 800)),
            );
        }
    }
    // Only exposed window edges receive a cap, beneath all foreground layers.
    for &[l, r, y] in ledges {
        let n = ((r - l) / 9.).ceil() as u32;
        for i in 0..n {
            let f = (i as f32 + 0.5) / n as f32;
            let x = l + (r - l) * f;
            let d = (4. + 5. * (x * 0.03).sin().abs() + 4. * noise(i)) * (PI * f).sin().sqrt();
            c.ellipse(x, y, 7., d * 0.65, tint(0x3b668e, 0.85));
            c.ellipse(x, y - d * 0.48, 7., d * 0.67, ink(0xc1dcf2));
            c.ellipse(x, y - d * 0.83, 7., d * 0.37, ink(0xeffcff));
        }
    }
    // Successive ridges with different spatial frequencies break up the skyline.
    for (layer, color) in [0x59779c, 0x385c80, 0x1e4261].into_iter().enumerate() {
        let k = layer as f32;
        let mut ridge = vec![[0., h]];
        for i in 0..=96 {
            let x = w * i as f32 / 96.;
            let y = h - 258.
                + 63. * k
                + 34. * (x * 0.009 + 2. * k).sin()
                + 48. * (x * 0.005 - k).sin()
                + noise(i + 90 * layer as u32) * 16.;
            ridge.push([x, y]);
            if layer > 0 {
                pine(c, x, y + 25., 28. + noise(i + 150) * 56., color)?;
            }
        }
        ridge.push([w, h]);
        c.polygon(&ridge, ink(color))?;
    }
    c.ellipse(w * 0.52, h + 90., w * 0.81, 277., ink(0x84a6cb));
    let (cx, cy) = s.cabin();
    for i in 0..17 {
        let x = w * noise(421 + i);
        pine(
            c,
            x,
            h - 145. + noise(i) * 38.,
            95. + 145. * noise(321 + i),
            0x113451,
        )?;
    }
    for (x, scale) in [(cx + 211., 0.55), (cx - 167., 0.67), (cx, 1.)] {
        cabin(c, x, cy - (1. - scale) * 60., scale)?;
    }
    c.ellipse(w * 0.14, h + 114., w * 0.81, 269., ink(0xb3d0e9));
    c.ellipse(w * 0.94, h + 90., w * 0.63, 231., ink(0xd4e9f7));
    c.ellipse(w * 0.41, h + 168., w * 0.85, 257., ink(0xf1fbff));
    c.glow(cx + 2., cy + 24., 198., 55., tint(0xffce7a, 0.78))?;
    for i in 0..380 {
        let x = w * noise(520 + i);
        let y = h - 97. * noise(1900 + i);
        c.ellipse(x, y, 1. + noise(i) * 4., 1.1, tint(0x5084af, 0.24));
    }
    let (tx, ty) = s.tree();
    fir(c, tx, ty)?;
    Ok(())
}

fn pine(c: &Canvas<'_>, x: f32, y: f32, h: f32, color: u32) -> Result<()> {
    let mut points = Vec::with_capacity(22);
    for side in [-1., 1.] {
        for i in 0..=10 {
            let j = if side < 0. { i } else { 10 - i };
            let f = j as f32 * 0.1;
            let offset = if j % 2 == 0 { 0.29 } else { 0.14 };
            points.push([x + side * offset * f * h, y - h * (1. - f)]);
        }
    }
    c.polygon(&points, ink(color))
}

fn cabin(c: &Canvas<'_>, x: f32, y: f32, s: f32) -> Result<()> {
    let p = |a: f32, b: f32| [x + a * s, y + b * s];
    let rect = |l: f32, t: f32, r: f32, b: f32, color| {
        c.rectangle([x + l * s, y + t * s, x + r * s, y + b * s], ink(color))
    };
    let line = |a, b, d, e, width, color| c.line(p(a, b), p(d, e), width * s, ink(color));
    rect(-114., -127., 111., 2., 0x47293a);
    rect(-114., -127., -36., 2., 0x28405a);
    c.polygon(
        &[p(-40., -118.), p(36., -208.), p(112., -118.)],
        ink(0x77403a),
    )?;
    for i in 0..9 {
        let top = -112. + 13. * i as f32;
        line(-36., top, 110., top, 2., 0x61353a);
    }
    rect(-85., -231., -58., -165., 0x5a3540);
    rect(-89., -238., -53., -228., 0xb9d9ed);
    c.polygon(
        &[
            p(-137., -117.),
            p(-59., -218.),
            p(36., -218.),
            p(-42., -117.),
        ],
        ink(0x91bada),
    )?;
    c.polygon(
        &[
            p(-132., -128.),
            p(-58., -220.),
            p(36., -220.),
            p(-38., -128.),
        ],
        ink(0xe3f5ff),
    )?;
    for (a, b, d, e) in [
        (-135., -116., -49., -116.),
        (-50., -115., 36., -217.),
        (34., -217., 125., -114.),
    ] {
        line(a, b, d, e, 18., 0x31273b);
        line(a, b - 9., d, e - 9., 12., 0xf4fcff);
    }
    for (a, b) in [(-76., -68.), (4., -68.), (76., -68.), (36., -155.)] {
        rect(a - 18., b - 22., a + 18., b + 22., 0x201f34);
        rect(a - 15., b - 19., a + 15., b + 19., 0xffaf43);
        rect(a - 13., b - 17., a + 13., b + 9., 0xffefae);
        line(a, b - 19., a, b + 19., 3., 0x9a4f32);
        line(a - 15., b, a + 15., b, 3., 0x9a4f32);
        rect(a - 21., b + 21., a + 21., b + 26., 0xbadaef);
        c.glow(x + a * s, y + b * s, 56. * s, 59. * s, tint(0xff9b34, 0.45))?;
    }
    for i in 0..12 {
        c.circle(
            x + (-130. + 7. * i as f32) * s,
            y - 110. * s,
            2. * s,
            ink(0xffcf60),
        );
    }
    Ok(())
}

fn fir(c: &Canvas<'_>, x: f32, y: f32) -> Result<()> {
    c.ellipse(x, y + 9., 250., 27., tint(0x305986, 0.35));
    c.glow(x, y - 247., 427., 425., tint(0x63b7b5, 0.22))?;
    c.rectangle([x - 25., y - 120., x + 25., y], ink(0x462c31));
    let top = y - 571.;
    for level in 0..9 {
        let k = level as f32;
        let width = 51. + k * 20.;
        let base = top + 97. + k * 52.;
        let apex = base - 101. - k * 10.;
        c.polygon(
            &[
                [x, apex],
                [x - width, base],
                [x, base + 25.],
                [x + width, base],
            ],
            ink(0x062636),
        )?;
        // Each fan contains drooping boughs, short needles and patches of frost.
        for j in 0..25 {
            let n = level * 100 + j;
            let f = j as f32 / 12. - 1.;
            let dx = f * width;
            let end = base + 17. * (1. - f.abs()) + noise(n) * 17.;
            let start = apex + noise(n + 1800) * 33.;
            let color = [0x0a4c4b, 0x0b5750, 0x126356, 0x08413e][(n % 4) as usize];
            let half = width * 0.075 + 2.;
            c.polygon(
                &[
                    [x, start],
                    [x + dx - half, end - 26.],
                    [x + dx, end],
                    [x + dx + half, end - 24.],
                ],
                ink(color),
            )?;
            for needle in 0..12 {
                let t = 0.4 + needle as f32 * 0.049;
                let ax = x + dx * t;
                let ay = start + (end - start) * t;
                let sign = if needle % 2 == 0 { -1. } else { 1. };
                c.line(
                    [ax, ay],
                    [ax + dx * 0.06 + sign * half, ay + 12.],
                    2.4,
                    tint(0x57a98a, 0.4),
                );
            }
            if noise(900 + n) > 0.59 {
                c.ellipse(x + dx * 0.97, end - 14., half, 5., ink(0x92c7d0));
                c.ellipse(x + dx * 0.97, end - 17., half * 0.94, 3.8, ink(0xe4f9fd));
            }
        }
    }
    c.glow(x, top, 121., 121., tint(0xffb731, 0.84))?;
    let point = |i: usize| {
        let theta = i as f32 * PI / 5. - FRAC_PI_2;
        let r = if i % 2 == 0 { 47. } else { 21. };
        [x + r * theta.cos(), top + r * theta.sin()]
    };
    for i in 0..10 {
        c.polygon(
            &[[x, top], point(i), point(i + 1)],
            ink(if i % 2 == 0 { 0xfffaab } else { 0xffa327 }),
        )?;
    }
    Ok(())
}

pub(super) fn gift(c: &Canvas<'_>, x: f32, y: f32, w: f32, color: u32, open: f32) {
    let top = y - w * 0.82;
    c.ellipse(x, y, w * 0.72, 8., tint(0x264670, 0.28));
    c.rectangle([x - w * 0.5, top, x + w * 0.5, y], ink(color));
    c.rectangle([x, top, x + w * 0.5, y], tint(0x251633, 0.21));
    c.rectangle([x - w * 0.08, top, x + w * 0.08, y], ink(0xffc253));
    let t = top - w * open * 0.72;
    if open > 0. {
        c.ellipse(x, top, w * 0.5, w * 0.07, tint(0xfff3b2, open));
        c.ellipse(x, top, w * 0.57, w * 0.36, tint(0xffcc43, open * 0.28));
    }
    let x = x + w * open * 0.32;
    c.rectangle([x - w * 0.54, t, x + w * 0.54, t + 0.17 * w], ink(color));
    c.rectangle([x - w * 0.08, t, x + w * 0.08, t + 0.17 * w], ink(0xffc253));
    for sign in [-1., 1.] {
        c.ellipse(
            x + sign * w * 0.13,
            t - w * 0.07,
            w * 0.15,
            w * 0.092,
            ink(0xffd365),
        );
        c.ellipse(
            x + sign * w * 0.14,
            t - w * 0.065,
            w * 0.086,
            w * 0.039,
            ink(0xab5330),
        );
    }
}

pub(super) fn snowman(c: &Canvas<'_>, x: f32, y: f32) -> Result<()> {
    for sign in [-1., 1.] {
        c.line([x, y - 62.], [x + sign * 107., y - 126.], 7., ink(0x402737));
        c.line(
            [x + sign * 89., y - 114.],
            [x + sign * 88., y - 140.],
            5.,
            ink(0x402737),
        );
    }
    for (dy, r) in [(65., 69.), (153., 49.)] {
        c.circle(x, y - dy, r, ink(0x8bb2d7));
        c.circle(x - r * 0.08, y - dy - r * 0.09, r * 0.91, ink(0xe4f6ff));
        c.glow(
            x - r * 0.3,
            y - dy - r * 0.35,
            r * 0.72,
            r * 0.66,
            ink(0xffffff),
        )?;
    }
    for dy in [39., 63., 87.] {
        c.circle(x - 4., y - dy, 5., ink(0x14293f));
    }
    c.rectangle([x + 21., y - 121., x + 41., y - 58.], ink(0xa51d3b));
    for dy in [67., 77., 87.] {
        c.rectangle([x + 21., y - dy, x + 41., y - dy + 4.], ink(0xffc555));
    }
    c.ellipse(x, y - 117., 53., 14., ink(0xcb2d40));
    c.ellipse(x, y - 181., 61., 10., ink(0x112337));
    c.rectangle([x - 37., y - 237., x + 37., y - 180.], ink(0x192f47));
    c.rectangle([x - 37., y - 202., x + 37., y - 188.], ink(0xc32f3b));
    c.ellipse(x, y - 236., 39., 7., ink(0xe7f7ff));
    for dx in [-28., 26.] {
        c.circle(x + dx, y - 146., 7., tint(0xff9479, 0.62));
    }
    c.polygon(
        &[[x - 4., y - 159.], [x - 35., y - 148.], [x - 3., y - 146.]],
        ink(0xef7028),
    )?;
    for i in -2..=2 {
        c.circle(
            x + i as f32 * 6.,
            y - 134. - (i * i) as f32,
            2.2,
            ink(0x1f3451),
        );
    }
    Ok(())
}
