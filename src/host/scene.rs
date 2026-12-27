//! A shared physical coordinate system keeps the illustrated layers and moving
//! details registered across previews, portrait screens and mixed-DPI displays.
mod hint;
mod holiday;
mod landscape;
mod motion;
mod play;
mod snow;
use super::Mode;
use crate::graphics::{Canvas, Surface};
pub(super) use play::Pointer;
use windows::{Win32::Foundation::RECT, core::Result};
use winter_magic_desktop::settings::{CAST, Key::*, Settings};

type Color = [f32; 4];
#[cfg(test)]
pub(super) fn test_lamp(c: &Canvas<'_>) -> Result<()> {
    motion::light(c, 80., 80., 10., 0xffae37, 1.)
}
fn tint(rgb: u32, alpha: f32) -> Color {
    let channel = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
    [channel(16), channel(8), channel(0), alpha]
}
fn ink(rgb: u32) -> Color {
    tint(rgb, 1.)
}

// Index each detail independently so that resizing cannot reshuffle the others.
fn noise(index: u32) -> f32 {
    let n = (index ^ 0x79b9_243f).wrapping_mul(0x7feb_352d);
    let n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    (n >> 8) as f32 / 16_777_216.
}

struct Stage {
    w: f32,
    h: f32,
    unit: f32,
    prefs: Settings,
    snowy: bool,
}
impl Stage {
    fn new((w, h): (u32, u32)) -> Self {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        // Bound the amount of geometry while a preview is resized through a 1px strip.
        let unit = (w / 1300.).min(h / 1080.).max(w.max(h) / 8192.);
        Self {
            w: w / unit,
            h: h / unit,
            unit,
            prefs: Settings::default(),
            snowy: false,
        }
    }
    fn saver(size: (u32, u32), mut prefs: Settings) -> Self {
        // Give the shared snow simulation a local profile. Never inherit
        // opacity, cast exclusions, or input settings from the overlay.
        prefs.set(DesktopSnow, prefs.get(Snow).into());
        prefs.set(Opacity, 100);
        prefs.set(Wind, prefs.get(Interactive).into());
        prefs.set(Edges, 0);
        prefs.set(Characters, 1);
        for key in CAST {
            prefs.set(key, 1);
        }
        Self {
            prefs,
            snowy: true,
            ..Self::new(size)
        }
    }
    fn tree(&self) -> (f32, f32) {
        if self.snowy {
            return (self.w - (self.w * 0.17).clamp(270., 420.), self.h - 88.);
        }
        (self.w - (self.w * 0.205).clamp(270., 460.), self.h - 88.)
    }
    fn star(&self) -> (f32, f32) {
        let (x, y) = self.tree();
        (x, y - if self.snowy { 470. } else { 571. })
    }
    fn cast_width(&self) -> f32 {
        // The hare's last landing is at 69.5% of this span, left of the staff.
        (self.tree().0 - 411.).max(500.) / 0.76
    }
    fn friend_size(&self) -> f32 {
        (self.cast_width() * 0.22).clamp(175., 250.)
    }
    fn cabin(&self) -> (f32, f32) {
        ((self.w * 0.16).clamp(210., 410.), self.h - 146.)
    }

    fn gifts(&self) -> [(f32, f32, f32, u32); 4] {
        let (x, y) = self.tree();
        [
            (x - 122., y - 7., 93., 0xb72841),
            (x + 89., y + 9., 78., 0x147c84),
            (x - 63., y + 36., 61., 0x245381),
            (x + 154., y + 31., 55., 0xcc3440),
        ]
    }

    fn ornament_count(&self) -> u32 {
        if self.snowy { BAUBLES.len() as u32 } else { 38 }
    }
    fn ornament(&self, i: u32) -> (f32, f32, f32) {
        let (x, y) = self.tree();
        if self.snowy {
            let (dx, height) = BAUBLES[i as usize];
            return (x + dx, y - height, 10. + noise(i) * 5.);
        }
        let t = (i as f32 + 0.5) / 38.;
        (
            x + (i as f32 * 2.4).sin() * (28. + t * 151.),
            y - 571. + 83. + 425. * t,
            8. + noise(i) * 6.,
        )
    }

    fn spans(&self) -> u32 {
        (self.w / 430.).round().max(2.) as u32
    }

    fn cord(&self, index: u32, f: f32) -> [f32; 2] {
        let depth = 49. + noise(index) * 29.;
        [
            self.w / self.spans() as f32 * (index as f32 + f),
            -9. + 4. * depth * f * (1. - f),
        ]
    }
}

// Branch anchors on the illustrated fir, in scene units from the trunk.
const BAUBLES: [(f32, f32); 15] = [
    (-23., 390.),
    (32., 354.),
    (-53., 320.),
    (3., 294.),
    (76., 277.),
    (-89., 249.),
    (-34., 218.),
    (45., 211.),
    (110., 180.),
    (-124., 162.),
    (-62., 139.),
    (10., 152.),
    (67., 108.),
    (145., 100.),
    (-13., 87.),
];

pub(super) struct Scene {
    pub(super) prefs: Settings,
    origin: (i32, i32),
    size: (u32, u32),
    ledges: Vec<[f32; 3]>,
    seed: u32,
    play: play::Play,
    snow: snow::Snowfield,
    artwork: Option<holiday::Artwork>,
    hint: hint::Hint,
}

impl Scene {
    pub(super) fn new(origin: (i32, i32), size: (u32, u32)) -> Self {
        let seed = (origin.0 as u32).rotate_left(13) ^ origin.1 as u32;
        Self {
            prefs: Settings::default(),
            origin,
            size,
            ledges: Vec::new(),
            seed,
            play: play::Play::default(),
            snow: snow::Snowfield::default(),
            artwork: None,
            hint: hint::Hint::default(),
        }
    }

    pub(super) fn toggle_hint_contrast(&mut self) {
        self.hint.pinned = !self.hint.pinned;
    }

    pub(super) fn hint_cursor(&mut self, x: i32, y: i32) {
        self.hint.cursor = Some((
            x.saturating_sub(self.origin.0) as f32,
            y.saturating_sub(self.origin.1) as f32,
        ));
    }

    pub(super) fn pointer(
        &mut self,
        action: Pointer,
        x: f32,
        y: f32,
        time: f32,
    ) -> Option<winter_magic_desktop::sound::Cue> {
        if !self.prefs.on(Interactive) && action != Pointer::Cancel {
            return None;
        }
        let stage = Stage::saver(self.size, self.prefs);
        let pos = windows_numerics::Vector2::new(x / stage.unit, y / stage.unit);
        if action == Pointer::Cancel {
            self.snow.cancel_input();
        } else {
            self.snow.sweep(x, y);
            if action == Pointer::Up {
                self.snow.ledges(&mut self.ledges, stage.unit);
            }
        }
        self.play.input(action, pos, time, &stage, &self.ledges)
    }

    pub(super) fn update_saver(&mut self, frames: &[crate::win32::Frame], time: f32) {
        let stage = Stage::saver(self.size, self.prefs);
        let frames = if self.prefs.on(Privacy) { &[] } else { frames };
        self.snow.sync(&stage, self.origin, frames, None, time);
    }

    pub(super) fn update_desktop(
        &mut self,
        frames: &[crate::win32::Frame],
        area: Option<RECT>,
        time: f32,
    ) {
        let stage = Stage {
            prefs: self.prefs,
            ..Stage::new(self.size)
        };
        self.snow.sync(&stage, self.origin, frames, area, time);
    }

    pub(super) fn desktop_pointer(&mut self, x: f32, y: f32, time: f32) {
        if self.prefs.on(Wind) {
            self.snow.brush(x, y, time);
            let stage = Stage::new(self.size);
            let pos = windows_numerics::Vector2::new(x / stage.unit, y / stage.unit);
            self.play.input(Pointer::Move, pos, time, &stage, &[]);
        }
    }

    pub(super) fn set_desktop_prefs(&mut self, prefs: Settings) {
        if self.prefs.on(Wind) && !prefs.on(Wind) {
            self.play = play::Play::default();
            self.snow.cancel_input();
        }
        self.prefs = prefs;
    }

    #[cfg(test)]
    pub(super) fn advance_saver(&mut self, time: f32) {
        let stage = Stage::saver(self.size, self.prefs);
        self.snow.simulate(&stage, time, self.seed, &self.play);
    }

    #[cfg(test)]
    pub(super) fn advance_snow(&mut self, time: f32) {
        let stage = Stage {
            prefs: self.prefs,
            ..Stage::new(self.size)
        };
        self.snow.simulate(&stage, time, self.seed, &self.play);
    }

    pub(super) fn render(
        &mut self,
        surface: &mut Surface,
        mode: Mode,
        size: (u32, u32),
        dpi: f32,
        time: f32,
        hovered: bool,
    ) -> Result<()> {
        let stage = if mode == Mode::Desktop {
            Stage {
                prefs: self.prefs,
                ..Stage::new(size)
            }
        } else {
            Stage::saver(size, self.prefs)
        };
        if self.size != size {
            self.size = size;
            self.snow = snow::Snowfield::default();
        }
        if stage.snowy && self.artwork.is_none() {
            self.artwork = Some(holiday::Artwork::load(surface)?);
        }
        let artwork = self.artwork.as_ref().filter(|_| stage.snowy);
        if mode != Mode::Desktop {
            let live = mode == Mode::Saver && !self.prefs.on(Privacy);
            if !live {
                self.snow.sync(&stage, self.origin, &[], None, time);
            }
            surface.prepare(|c| {
                if !live {
                    c.rectangle([0., 0., size.0 as f32, size.1 as f32], ink(0x06132d));
                }
                c.scale(stage.unit);
                landscape::paint(c, &stage, live, &self.ledges, artwork)
            })?;
        }
        self.snow
            .advance(surface, &stage, time, self.seed, &self.play)?;
        let hint = if mode == Mode::Saver {
            Some(self.hint.prepare(surface, &stage, dpi)?)
        } else {
            None
        };
        surface.draw(|c| {
            c.scale(stage.unit);
            motion::paint(
                c,
                &stage,
                time,
                self.seed,
                mode == Mode::Desktop,
                &self.play,
            )?;
            c.scale(1.);
            self.snow.paint(c, &stage, time, &self.play, artwork)?;
            if let Some((image, rect, alpha)) = hint {
                c.scale(1.);
                c.sprite(
                    image,
                    [0., 0., rect[2] - rect[0], rect[3] - rect[1]],
                    rect,
                    alpha,
                );
            }
            if mode == Mode::Saver && self.prefs.on(Interactive) {
                c.scale(1.);
                exit_button(c, size, dpi, hovered);
            }
            Ok(())
        })
    }
}

fn exit_center(size: (u32, u32), scale: f32) -> (f32, f32) {
    let margin = (44. * scale).min(size.0.min(size.1) as f32 / 2.);
    (size.0 as f32 - margin, margin)
}

pub(super) fn exit_hit(size: (u32, u32), scale: f32, x: f32, y: f32) -> bool {
    let (cx, cy) = exit_center(size, scale);
    (x - cx).hypot(y - cy) <= 23. * scale
}

fn exit_button(canvas: &Canvas<'_>, size: (u32, u32), scale: f32, hovered: bool) {
    let (x, y) = exit_center(size, scale);
    let r = 23. * scale;
    canvas.circle(x, y, r, tint(0xcce6ff, if hovered { 1. } else { 0.5 }));
    canvas.circle(
        x,
        y,
        r - scale,
        ink(if hovered { 0x2b4a6b } else { 0x0a172b }),
    );
    let d = 7. * scale;
    for dy in [-d, d] {
        canvas.line([x - d, y - dy], [x + d, y + dy], 2. * scale, ink(0xf2f7ff));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snowy_saver_uses_visual_anchors_for_gestures_at_each_scale() {
        use winter_magic_desktop::sound::Cue;
        for size in [(320, 180), (1080, 1920), (1920, 1080), (3840, 2160)] {
            let mut scene = Scene::new((0, 0), size);
            let s = Stage::saver(size, scene.prefs);
            let u = s.unit;
            let friend = scene.play.friend(&s, 0.);
            assert!(friend.X < s.w * 0.4 && s.tree().0 > s.w * 0.7);
            let mut click = |x: f32, y: f32| {
                scene.pointer(Pointer::Down, x * u, y * u, 1.);
                scene.pointer(Pointer::Up, x * u, y * u, 1.1)
            };
            let (x, y) = s.star();
            assert_eq!(click(x, y), Some(Cue::Sparkle));
            for (x, y, w, _) in s.gifts() {
                assert_eq!(click(x, y - w * 0.5), Some(Cue::Unwrap));
            }
            for i in 0..s.ornament_count() {
                let (x, y, _) = s.ornament(i);
                assert_eq!(click(x, y), Some(Cue::Chime(i)));
            }
            let [x, y] = s.cord(0, 0.5);
            assert_eq!(click(x, y + 15.), Some(Cue::Switch));
            let start = (friend.X * u, (friend.Y - 90.) * u);
            scene.pointer(Pointer::Down, start.0, start.1, 2.);
            let end = (start.0 + 90. * u, start.1 - 120. * u);
            scene.pointer(Pointer::Move, end.0, end.1, 2.1);
            let held = scene.play.friend(&s, 2.1);
            assert!(
                (held.X - friend.X - 90.).abs() < 0.01 && (held.Y - friend.Y + 120.).abs() < 0.01
            );
            assert_eq!(
                scene.pointer(Pointer::Up, end.0, end.1, 2.2),
                Some(Cue::Hop)
            );
            scene.prefs.set(Interactive, 0);
            scene.prefs.set(Wind, 1);
            scene.pointer(Pointer::Down, x * u, y * u, 3.);
            assert_eq!(scene.pointer(Pointer::Up, x * u, y * u, 3.1), None);
        }
    }

    #[test]
    fn throws_land_on_current_window_snow_unless_private() {
        use winter_magic_desktop::sound::Cue;
        let frame = crate::win32::Frame {
            id: 12,
            rect: RECT {
                left: -1800,
                top: 500,
                right: -800,
                bottom: 800,
            },
        };
        let flight = |private, seconds| {
            let mut scene = Scene::new((-1920, 0), (1920, 1080));
            scene.prefs.set(Privacy, private);
            scene.update_saver(&[frame], 0.);
            for i in 1..=seconds * 10 {
                scene.advance_saver(i as f32 / 10.);
            }
            scene.pointer(Pointer::Down, 500., 300., 50.);
            let Some(Cue::Throw { seconds }) = scene.pointer(Pointer::Up, 500., 300., 50.5) else {
                panic!("missing throw")
            };
            seconds
        };
        assert!(flight(0, 40) < flight(0, 0));
        assert!(flight(0, 0) < flight(1, 40));
    }

    #[test]
    fn covered_edges_are_split_and_clipped_in_monitor_coordinates() {
        let mut scene = Scene::new((-1920, 0), (1920, 1080));
        let rects = [
            RECT {
                left: -1520,
                top: 150,
                right: -920,
                bottom: 650,
            },
            RECT {
                left: -2080,
                top: 280,
                right: 800,
                bottom: 900,
            },
            RECT {
                left: -1300,
                top: 310,
                right: -1000,
                bottom: 740,
            },
        ];
        let frames = std::array::from_fn::<_, 3, _>(|i| crate::win32::Frame {
            id: i + 1,
            rect: rects[i],
        });
        scene.update_saver(&frames, 0.);
        scene.snow.ledges(&mut scene.ledges, 1.);
        let expected: Vec<_> = [(400, 1000, 150.), (0, 400, 280.), (1000, 1920, 280.)]
            .into_iter()
            .flat_map(|(left, right, y)| {
                (left..right)
                    .step_by(4)
                    .map(move |x| [x as f32, (x + 4) as f32, y])
            })
            .collect();
        assert_eq!(scene.ledges, expected);
        scene.update_saver(&[], 1.);
        scene.snow.ledges(&mut scene.ledges, 1.);
        assert!(scene.ledges.is_empty());
    }

    #[test]
    fn scene_geometry_is_bounded_during_extreme_resizes() {
        for size in [
            (1, 1),
            (8192, 1),
            (1, 8192),
            (3840, 2160),
            (900, 1600),
            (3440, 1440),
        ] {
            let stage = Stage::new(size);
            assert!(stage.w <= 8192. && stage.h <= 8192. && stage.unit > 0.);
        }
    }
}
