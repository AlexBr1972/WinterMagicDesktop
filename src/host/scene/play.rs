//! Per-monitor gestures. Positions, velocities and gravity use scene units and
//! seconds, so replay doesn't depend on the Windows timer or pointer report rate.
use super::{Canvas, Stage, holiday, ink, landscape, motion, noise, tint};
use std::{collections::VecDeque, f32::consts::TAU};
use windows_numerics::Vector2 as Point;
use winter_magic_desktop::sound::Cue;

#[derive(Clone, Copy, PartialEq)]
pub(in crate::host) enum Pointer {
    Move,
    Down,
    Up,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Gift(usize),
    Star,
    Ornament(u32),
    Lights,
    Friend,
    Snow,
}

#[derive(Clone, Copy)]
struct Hold {
    target: Target,
    start: Point,
    time: f32,
    anchor: Point,
}

#[derive(Clone, Copy)]
enum Kind {
    Confetti,
    Firework,
    Powder,
}

struct Burst {
    origin: Point,
    start: f32,
    kind: Kind,
    color: u32,
}

const GRAVITY: f32 = 1080.;
const MAX_BURSTS: usize = 10;
const MAX_TRAIL: usize = 36;
const PALETTE: [u32; 5] = [0xffcc51, 0x5df9ed, 0xff5975, 0xffedb1, 0xba8fff];

struct Flight {
    origin: Point,
    velocity: Point,
    start: f32,
    duration: f32,
    radius: f32,
}

impl Flight {
    fn at(&self, dt: f32) -> Point {
        self.origin + self.velocity * dt + Point::new(0., 0.5 * GRAVITY * dt * dt)
    }

    fn launch(
        origin: Point,
        velocity: Point,
        start: f32,
        radius: f32,
        stage: &Stage,
        ledges: &[[f32; 3]],
    ) -> Self {
        // Solve once for the descending intersection with each visible ledge.
        // Even a long frame cannot cause the projectile to skip through a surface.
        let mut ball = Self {
            origin,
            velocity,
            start,
            radius,
            duration: f32::INFINITY,
        };
        let ground = [f32::NEG_INFINITY, f32::INFINITY, stage.h - 18.];
        for &[left, right, y] in ledges.iter().chain([&ground]) {
            let distance = y - radius - origin.Y;
            let discriminant = velocity.Y * velocity.Y + 2. * GRAVITY * distance;
            if discriminant < 0. {
                continue;
            }
            let dt = (discriminant.sqrt() - velocity.Y) / GRAVITY;
            if dt >= 0. && dt < ball.duration && (left..=right).contains(&ball.at(dt).X) {
                ball.duration = dt;
            }
        }
        if !ball.duration.is_finite() {
            ball.duration = 0.;
        }
        ball
    }
}

#[derive(Default)]
pub(super) struct Play {
    hold: Option<Hold>,
    cursor: Option<(Point, f32)>,
    trail: VecDeque<(Point, f32)>,
    bursts: VecDeque<Burst>,
    flights: VecDeque<Flight>,
    opened: [Option<f32>; 4],
    friend_x: Option<f32>,
    near_friend: bool,
    jump: Option<(f32, f32)>,
    swing: Option<(u32, f32, f32)>,
    palette: usize,
}

impl Play {
    pub(super) fn friend(&self, s: &Stage, t: f32) -> Point {
        let mut x = self.friend_x.unwrap_or_else(|| {
            if s.snowy {
                s.cast_width() * 0.25
            } else {
                s.w * 0.495
            }
        });
        let mut lift = 0.;
        if let (Some(h), Some((p, _))) = (self.hold, self.cursor)
            && h.target == Target::Friend
        {
            x = (h.anchor.X + p.X - h.start.X).clamp(110., (s.tree().0 - 300.).max(110.));
            lift = (s.h - 64. - h.anchor.Y + h.start.Y - p.Y).clamp(0., 240.);
        } else if let Some((released, height)) = self.jump {
            let dt = (t - released).max(0.);
            lift = (height + 360. * dt - 900. * dt * dt).max(0.);
        }
        Point::new(x, s.h - 64. - lift)
    }

    fn ornament(&self, s: &Stage, i: u32, t: f32) -> (Point, f32) {
        let (x, y, r) = s.ornament(i);
        let mut dx = 0.;
        if let (Some(h), Some((p, _))) = (self.hold, self.cursor)
            && h.target == Target::Ornament(i)
        {
            dx = (p.X - h.start.X).clamp(-36., 36.);
        } else if let Some((id, release, amplitude)) = self.swing
            && id == i
        {
            let dt = (t - release).max(0.);
            dx = amplitude * (dt * 11.).cos() * (-1.85 * dt).exp();
        }
        (
            Point::new(x + dx, y - 48. + (48. * 48. - dx * dx).sqrt()),
            r,
        )
    }

    fn target(&self, s: &Stage, p: Point, t: f32) -> Target {
        let friend = self.friend(s, t);
        let (half, height) = if s.snowy {
            (s.friend_size() * 0.36, s.friend_size() * 0.83)
        } else {
            (72., 245.)
        };
        if (p.X - friend.X).abs() < half && (friend.Y - height..=friend.Y + 5.).contains(&p.Y) {
            return Target::Friend;
        }
        for (i, (x, y, w, _)) in s.gifts().into_iter().enumerate().rev() {
            let height = if s.snowy { holiday::HEIGHT } else { 1. };
            if (p.X - x).abs() <= w * 0.56 && (y - w * height..=y).contains(&p.Y) {
                return Target::Gift(i);
            }
        }
        let (x, top) = s.star();
        if p.distance(&Point::new(x, top)) < 50. {
            return Target::Star;
        }
        if (p.X - x).abs() < 240. && p.Y > top + 15. {
            for i in (0..s.ornament_count()).rev() {
                let (point, r) = self.ornament(s, i, t);
                if point.distance(&p) < r + 7. {
                    return Target::Ornament(i);
                }
            }
        }
        if s.prefs.on(super::Lights) && p.Y < 104. && p.X < s.w - 100. {
            let span = p.X / s.w * s.spans() as f32;
            let [_, y] = s.cord(span as u32, span.fract());
            if (p.Y - y - 10.).abs() < 26. {
                return Target::Lights;
            }
        }
        Target::Snow
    }

    fn burst(&mut self, origin: Point, start: f32, kind: Kind, color: u32) {
        if self.bursts.len() == MAX_BURSTS {
            self.bursts.pop_front();
        }
        self.bursts.push_back(Burst {
            origin,
            start,
            kind,
            color,
        });
    }

    pub(super) fn input(
        &mut self,
        event: Pointer,
        p: Point,
        t: f32,
        s: &Stage,
        ledges: &[[f32; 3]],
    ) -> Option<Cue> {
        if event == Pointer::Cancel {
            self.near_friend = false;
            self.hold = None;
            self.cursor = None;
            self.trail.clear();
            return None;
        }
        self.cursor = Some((p, t));
        if s.snowy && event == Pointer::Move && self.hold.is_none() {
            let friend = self.friend(s, t);
            let near = (p.X - friend.X).abs() < s.friend_size() * 0.32
                && (friend.Y - s.friend_size() * 0.83..=s.h - 60.).contains(&p.Y);
            if near && !self.near_friend && self.jump.is_none_or(|(start, _)| t - start > 0.65) {
                self.jump = Some((t, 0.));
            }
            self.near_friend = near;
        }
        if self
            .trail
            .back()
            .is_none_or(|(last, _)| p.distance(last) >= 5.)
        {
            if self.trail.len() == MAX_TRAIL {
                self.trail.pop_front();
            }
            self.trail.push_back((p, t));
        }
        if event == Pointer::Down {
            self.trail.clear();
            self.trail.push_back((p, t));
            self.hold = Some(Hold {
                target: self.target(s, p, t),
                start: p,
                time: t,
                anchor: self.friend(s, t),
            });
            return None;
        }
        if event != Pointer::Up {
            return None;
        }
        let h = self.hold?;
        let friend = self.friend(s, t);
        self.hold = None;
        let delta = p - h.start;
        let elapsed = (t - h.time).max(0.);
        Some(match h.target {
            Target::Friend => {
                self.friend_x = Some(friend.X);
                self.jump = Some((t, s.h - 64. - friend.Y));
                self.burst(friend, t, Kind::Powder, 0xe7fbff);
                Cue::Hop
            }
            Target::Ornament(i) => {
                let amplitude = if delta.X.abs() < 4. {
                    22.
                } else {
                    delta.X.clamp(-36., 36.)
                };
                self.swing = Some((i, t, amplitude));
                Cue::Chime(i)
            }
            Target::Snow if elapsed > 0.22 || delta.length() > 20. => {
                let (last, when) = self
                    .trail
                    .iter()
                    .copied()
                    .find(|(_, time)| t - time <= 0.12)
                    .unwrap_or((p, t));
                let mut v = (p - last) * (1. / (t - when).max(0.03));
                if v.length() > 1450. {
                    v = v.normalize() * 1450.;
                }
                if v.length() < 85. {
                    v = Point::new(0., -500.);
                }
                let ball = Flight::launch(p, v, t, radius(elapsed), s, ledges);
                if self.flights.len() == MAX_BURSTS {
                    self.flights.pop_front();
                }
                let seconds = ball.duration;
                self.flights.push_back(ball);
                Cue::Throw { seconds }
            }
            Target::Snow => {
                self.burst(p, t, Kind::Powder, 0xf2fdff);
                Cue::Powder
            }
            _ if self.target(s, p, t) != h.target => return None,
            Target::Gift(i) => {
                self.opened[i] = Some(t);
                let (x, y, w, _) = s.gifts()[i];
                self.burst(
                    Point::new(x, y - w * if s.snowy { holiday::RIM } else { 0.82 }),
                    t + 0.08,
                    Kind::Confetti,
                    PALETTE[i],
                );
                Cue::Unwrap
            }
            Target::Lights => {
                self.palette = (self.palette + 1) % 3;
                Cue::Switch
            }
            Target::Star => {
                for (i, (x, y)) in [(0.42, 0.34), (0.67, 0.22), (0.27, 0.28), (0.52, 0.19)]
                    .into_iter()
                    .enumerate()
                {
                    self.burst(
                        Point::new(x * s.w, y * s.h),
                        t + 0.42 * i as f32,
                        Kind::Firework,
                        PALETTE[i],
                    );
                }
                Cue::Sparkle
            }
        })
    }

    pub(super) fn light_color(&self, index: usize, default: u32) -> u32 {
        match self.palette {
            1 => [0x9fe6ff, 0x809dff, 0x52ebd8][index % 3],
            2 => 0xffbc48,
            _ => default,
        }
    }

    pub(super) fn lamp_response(&self, x: f32, y: f32, time: f32) -> (f32, f32) {
        let mut swing = 0.;
        let mut pulse = 0.;
        for &(p, when) in self.trail.iter().rev() {
            let age = time - when;
            if age >= 0.9 {
                break;
            }
            let distance = (p.X - x).hypot(p.Y - y);
            let energy = (1. - distance / 65.).max(0.) * (1. - age / 0.9).powi(2);
            if energy > pulse {
                swing = 13. * energy * (age * 15.).sin() * if p.X > x { -1. } else { 1. };
                pulse = energy;
            }
        }
        (swing, pulse)
    }

    pub(super) fn deflect(&self, x: f32, y: f32, t: f32) -> (f32, f32) {
        let Some((p, when)) = self.cursor else {
            return (x, y);
        };
        let d = Point::new(x, y) - p;
        if t - when > 0.9 || d.length_squared() > 160. * 160. {
            return (x, y);
        }
        let push = (1. - (t - when) / 0.9) * (1. - d.length() / 160.).powi(2) * 2.3;
        (x + push * (d.X - d.Y * 0.48), y + push * (d.Y + d.X * 0.48))
    }

    pub(super) fn objects(
        &self,
        c: &Canvas<'_>,
        s: &Stage,
        t: f32,
        artwork: Option<&holiday::Artwork>,
    ) -> super::Result<()> {
        for i in 0..s.ornament_count() {
            let (p, r) = self.ornament(s, i, t);
            let (x, y) = (p.X, p.Y);
            let (ax, ay, _) = s.ornament(i);
            c.line([ax, ay - 48.], [x, y], 1., tint(0xffdd8c, 0.55));
            let color = [0xc52e37, 0xffb436, 0x27bcc1, 0xde3842][i as usize % 4];
            if s.snowy {
                let pulse = 0.35 + 0.16 * (t * 2.4 + i as f32 * 1.7).sin();
                c.glow(x, y, r * 2.5, r * 2.5, tint(0xffce62, pulse))?;
            }
            c.rectangle(
                [x - r * 0.27, y - r - 3., x + r * 0.27, y - r + 2.],
                ink(0xffd478),
            );
            c.circle(x, y, r, ink(0x451a32));
            c.circle(x - 1., y - 1., r * 0.9, ink(color));
            if s.snowy {
                c.glow(x - r * 0.26, y - r * 0.33, r, r, tint(0xfff7d5, 0.59))?;
                c.ellipse(
                    x + r * 0.28,
                    y + r * 0.46,
                    r * 0.24,
                    r * 0.08,
                    tint(0xffdc9e, 0.72),
                );
            }
            c.circle(x - r * 0.34, y - r * 0.43, r * 0.26, tint(0xfff3d2, 0.9));
        }
        for (i, gift) in s.gifts().into_iter().enumerate() {
            let f = self.opened[i].map_or(0., |start| ((t - start) / 2.3).clamp(0., 1.));
            let open = (f * 8.).min(1.) * ((1. - f) * 4.).min(1.);
            if let Some(art) = artwork {
                art.gift(c, i, gift, open)?;
            } else {
                let (x, y, w, color) = gift;
                landscape::gift(c, x, y, w, color, open);
            }
        }
        if s.snowy {
            return Ok(());
        }
        let p = self.friend(s, t);
        c.ellipse(p.X, s.h - 62., 107., 13., tint(0x345e8c, 0.25));
        landscape::snowman(c, p.X, p.Y)?;
        let blink = (t + 0.4).rem_euclid(6.7);
        let open = ((blink - 0.12).abs() / 0.12).min(1.);
        let look = self.cursor.map_or(1.7 * (t * 0.59).sin(), |(mouse, _)| {
            ((mouse.X - p.X) * 0.04).clamp(-4., 4.)
        });
        for dx in [-17., 13.] {
            let (x, y) = (p.X + dx + look, p.Y - 164.);
            c.ellipse(x, y, 4., 0.6 + 4.4 * open, ink(0x182b3a));
            c.circle(x - 1., y - 1.6, 1.3, tint(0xffffff, open));
        }
        Ok(())
    }

    pub(super) fn effects(&self, c: &Canvas<'_>, s: &Stage, t: f32) {
        for &(p, when) in &self.trail {
            let f = (t - when) / 0.56;
            if (0. ..1.).contains(&f) {
                motion::shine(c, p.X, p.Y + 22. * f, 6. * (1. - f), 1. - f);
            }
        }
        if let Some((p, when)) = self.cursor {
            if let Some(h) = self.hold
                && h.target == Target::Snow
            {
                ball(c, p, radius(t - h.time));
            } else if t - when < 1.5 && self.target(s, p, t) != Target::Snow {
                motion::shine(c, p.X + 12., p.Y - 12., 9. + 2. * (t * 7.).sin(), 0.95);
            }
        }
        for b in &self.flights {
            let dt = t - b.start;
            if dt >= 0. && dt < b.duration {
                ball(c, b.at(dt), b.radius);
            } else if dt >= b.duration && dt < b.duration + 0.65 {
                Burst {
                    origin: b.at(b.duration),
                    start: b.start + b.duration,
                    kind: Kind::Powder,
                    color: 0xf2fdff,
                }
                .paint(c, t);
            }
        }
        for burst in &self.bursts {
            burst.paint(c, t);
        }
    }
}

fn radius(dt: f32) -> f32 {
    9. + 19. * (dt / 0.85).clamp(0., 1.)
}

fn ball(c: &Canvas<'_>, p: Point, r: f32) {
    c.circle(p.X, p.Y, r, ink(0x7eafd9));
    c.circle(p.X - r * 0.06, p.Y - r * 0.1, r * 0.9, ink(0xe0f5ff));
    c.circle(p.X - r * 0.24, p.Y - r * 0.29, r * 0.54, ink(0xffffff));
}

impl Burst {
    fn paint(&self, c: &Canvas<'_>, time: f32) {
        let t = time - self.start;
        let (count, lifetime) = match self.kind {
            Kind::Firework => (70, 1.9),
            Kind::Confetti => (48, 2.1),
            Kind::Powder => (30, 0.65),
        };
        if t < 0. || t >= lifetime {
            return;
        }
        let f = t / lifetime;
        for i in 0..count {
            let n = noise(i + 317);
            let (dy, dx) = (TAU * noise(i + 114)).sin_cos();
            let distance = (0.48 + 0.52 * n) * (1. - (-3.8 * f).exp());
            let (x, y) = (self.origin.X, self.origin.Y);
            match self.kind {
                Kind::Firework => {
                    let px = x + 245. * dx * distance;
                    let py = y + 245. * dy * distance + 85. * t * t;
                    c.line(
                        [px, py],
                        [px - dx * 14., py - dy * 14. - t * 9.],
                        2.,
                        tint(self.color, 1. - f),
                    );
                    c.circle(px, py, 2.4, tint(0xfffce2, 1. - f));
                }
                Kind::Confetti => {
                    let px = x + dx * distance * 175. + 9. * (t * 9. + dy).sin();
                    let py = y - t * (330. + n * 230.) + 255. * t * t;
                    c.line(
                        [px, py],
                        [
                            px + 8. * (t * 11. + n * 7.).cos(),
                            py + 7. * (t * 8. + dx).sin(),
                        ],
                        4.,
                        tint(PALETTE[i as usize % 5], 1. - f * f),
                    );
                }
                Kind::Powder => c.circle(
                    x + dx * distance * 124.,
                    y - (110. + dy * 95.) * distance + 370. * t * t,
                    1. + 4. * n,
                    tint(self.color, 1. - f),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Pointer::*;

    #[test]
    fn first_descending_contact_is_independent_of_ledge_order() {
        let s = Stage::new((1920, 1080));
        let ledges = [[10., 900., 750.], [300., 450., 420.], [50., 100., 250.]];
        let b = Flight::launch(
            Point::new(200., 300.),
            Point::new(180., -280.),
            1.,
            20.,
            &s,
            &ledges,
        );
        let hit = b.at(b.duration);
        assert!((hit.Y - 400.).abs() < 0.01 && (300. ..450.).contains(&hit.X));
        assert!(b.at(b.duration - 0.01).Y < hit.Y);
    }

    #[test]
    fn cancel_discards_drag_and_unmatched_release() {
        let s = Stage::new((1920, 1080));
        let mut play = Play::default();
        let origin = play.friend(&s, 0.);
        let from = origin - Point::new(0., 75.);
        let to = from - Point::new(230., 140.);
        play.input(Down, from, 0., &s, &[]);
        play.input(Move, to, 0.3, &s, &[]);
        assert!(play.friend(&s, 0.3).distance(&origin) > 220.);
        play.input(Cancel, to, 0.4, &s, &[]);
        assert_eq!(play.input(Up, to, 0.5, &s, &[]), None);
        assert_eq!(play.friend(&s, 0.5), origin);
        assert!(play.bursts.is_empty() && play.flights.is_empty());
        play.input(Down, from, 1., &s, &[]);
        assert_eq!(play.input(Up, to, 1.2, &s, &[]), Some(Cue::Hop));
        let settled = play.friend(&s, 4.);
        assert!((settled.X - origin.X + 230.).abs() < 0.01);
        assert_eq!(settled.Y, origin.Y);
    }

    #[test]
    fn click_requires_matching_target_and_does_not_affect_other_displays() {
        let s = Stage::new((1920, 1080));
        let mut play = Play::default();
        let (x, y, w, _) = s.gifts()[0];
        let p = Point::new(x, y - 0.5 * w);
        play.input(Down, p, 1., &s, &[]);
        play.input(Up, Point::new(200., 400.), 1.2, &s, &[]);
        assert_eq!(play.opened, [None; 4]);
        for event in [Down, Up] {
            play.input(event, p, 2., &s, &[]);
        }
        assert_eq!(play.opened, [Some(2.), None, None, None]);
        let mut other = Play::default();
        other.input(Up, p, 2., &s, &[]);
        assert_eq!(other.opened, [None; 4]);
    }

    #[test]
    fn fast_repeated_gestures_have_bounded_storage_and_speed() {
        let s = Stage::new((1920, 1080));
        let mut play = Play::default();
        for i in 0..100 {
            let t = i as f32 * 0.1;
            let p = Point::new(300., 300.);
            for event in [Down, Up, Down] {
                play.input(event, p, t, &s, &[]);
            }
            play.input(Up, Point::new(900., 400.), t + 0.01, &s, &[]);
        }
        for i in 0..100 {
            play.input(Move, Point::new(10. * i as f32, 220.), 11., &s, &[]);
        }
        assert_eq!(play.bursts.len(), MAX_BURSTS);
        assert_eq!(play.flights.len(), MAX_BURSTS);
        assert_eq!(play.trail.len(), MAX_TRAIL);
        assert!(
            play.flights
                .iter()
                .all(|b| b.velocity.length() <= 1450.01 && b.duration > 0.)
        );
        assert_ne!(play.deflect(1010., 220., 11.), (1010., 220.));
        assert_eq!(play.deflect(1010., 220., 12.), (1010., 220.));
    }

    #[test]
    fn nearby_lamps_swing_and_fade_after_the_pointer_passes() {
        let mut play = Play::default();
        let stage = Stage::new((1920, 1080));
        play.input(Move, Point::new(300., 55.), 1., &stage, &[]);
        let (swing, pulse) = play.lamp_response(310., 55., 1.1);
        assert!(swing > 4. && pulse > 0.5);
        assert_eq!(play.lamp_response(500., 55., 1.1), (0., 0.));
        assert_eq!(play.lamp_response(310., 55., 2.), (0., 0.));
    }

    #[test]
    fn moving_targets_settle_and_light_choices_cycle() {
        let s = Stage::new((1920, 1080));
        let mut play = Play::default();
        let (p, _) = play.ornament(&s, 0, 0.);
        play.input(Down, p, 1., &s, &[]);
        play.input(Up, p + Point::new(29., 0.), 1.4, &s, &[]);
        assert!(play.ornament(&s, 0, 1.4).0.X > p.X + 25.);
        assert!(play.ornament(&s, 0, 9.).0.distance(&p) < 0.01);
        let [x, y] = s.cord(0, 0.5);
        for i in [1, 2, 0] {
            for event in [Down, Up] {
                play.input(event, Point::new(x, y + 15.), 10., &s, &[]);
            }
            assert_eq!(play.palette, i);
        }
        let (x, y) = s.tree();
        for event in [Down, Up] {
            play.input(event, Point::new(x, y - 571.), 11., &s, &[]);
        }
        assert_eq!(play.bursts.len(), 4);
    }
}
