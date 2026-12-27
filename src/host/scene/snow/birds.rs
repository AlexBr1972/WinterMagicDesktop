//! One visitor per monitor. Only a window ID and a local snow column are
//! retained between frames, never references into a reordered window list.
use super::{
    Bank, Bullfinch, GROUND, Snowfield, Stage, Tit, Wind,
    cast::{Actors, Visitor},
    noise,
};

type Point = (f32, f32);

#[derive(Clone, Copy)]
struct Perch {
    id: usize,
    column: usize,
}

impl Perch {
    fn position(self, banks: &[Bank]) -> Option<Point> {
        let b = banks.iter().find(|b| b.id == self.id)?;
        let i = self.column;
        if !b
            .cells
            .get(i.checked_sub(5)?..=i + 5)?
            .iter()
            .all(|c| c.visible)
            || b.top(i) < b.step * 10.
        {
            return None;
        }
        Some((b.left + (i as f32 + 0.5) * b.step, b.top(i)))
    }

    fn choose(banks: &[Bank], seed: u32) -> Option<Self> {
        let mut best = None;
        let mut score = -1.;
        for b in banks.iter().filter(|b| b.id != GROUND) {
            for column in (6..b.cells.len().saturating_sub(5)).step_by(8) {
                let p = Self { id: b.id, column };
                let rank = noise(seed ^ b.id as u32 ^ (column as u32).rotate_left(8));
                if rank > score && p.position(banks).is_some() {
                    score = rank;
                    best = Some(p);
                }
            }
        }
        best
    }
}

#[derive(Clone, Copy)]
enum Action {
    Waiting,
    Flying {
        from: Point,
        to: Point,
        landing: Option<Perch>,
    },
    Sitting(Perch),
}

pub(super) struct Visits {
    action: Action,
    position: Point,
    start: f32,
    end: f32,
    number: u32,
    left: bool,
    tit: bool,
}

impl Default for Visits {
    fn default() -> Self {
        Self {
            action: Action::Waiting,
            position: (0., 0.),
            start: 0.,
            end: 5.,
            number: 0,
            left: false,
            tit: false,
        }
    }
}

impl Visits {
    fn fly(&mut self, t: f32, to: Point, landing: Option<Perch>, k: f32) {
        let from = self.position;
        self.left = to.0 < from.0;
        self.start = t;
        self.end = t + ((to.0 - from.0).hypot(to.1 - from.1) / (420. * k)).clamp(0.7, 8.);
        self.action = Action::Flying { from, to, landing };
    }

    pub fn draw(&self, actors: &Actors, t: f32, k: f32) {
        let age = t - self.start;
        let pose = match self.action {
            Action::Waiting => return,
            Action::Sitting(_) => {
                let idle = match age % 3.8 {
                    a if a < 0.8 => 0,
                    a if a < 1.14 => 2,
                    a if a > 2.7 && a < 3.2 => 1,
                    _ => 0,
                };
                if self.tit { 39 + idle } else { 30 + idle }
            }
            Action::Flying { landing, .. } => {
                let cycle = if self.tit {
                    [43, 44, 51, 52, 45, 46, 47, 46, 45, 52, 51, 44]
                } else {
                    [34, 35, 49, 50, 36, 37, 38, 37, 36, 50, 49, 35]
                };
                if age < 0.08 || (landing.is_some() && self.end - t < 0.11) {
                    if self.tit { 42 } else { 33 }
                } else {
                    cycle[(age * 36.) as usize % cycle.len()]
                }
            }
        };
        let (x, ground) = self.position;
        actors.draw(
            pose,
            Visitor {
                x,
                ground,
                size: k * if self.tit { 48. } else { 54. },
                reaction: 0.,
            },
            self.left,
            0.,
        );
    }
}

impl Snowfield {
    pub(super) fn update_birds(&mut self, s: &Stage, t: f32, seed: u32) {
        let (w, h) = (s.w * s.unit, s.h * s.unit);
        let k = if s.snowy {
            s.unit * 1.55
        } else {
            self.unit.max(0.65)
        };
        let v = &mut self.birds;
        let n = seed ^ v.number;
        let edge = |left: bool| if left { -36. * k } else { w + 36. * k };
        let altitude = |key| h * (0.12 + 0.37 * noise(n ^ key));
        let interactive = s.prefs.on(Wind);
        if !matches!(v.action, Action::Waiting) && !s.prefs.on(if v.tit { Tit } else { Bullfinch })
        {
            v.action = Action::Waiting;
            v.end = t + 3.;
        }
        match v.action {
            Action::Waiting if t >= v.end => {
                let left = noise(n ^ 553) < 0.5;
                v.tit = s.prefs.on(Tit) && (!s.prefs.on(Bullfinch) || n % 2 == 1);
                v.position = (edge(!left), altitude(174));
                let landing = if v.number % 4 == 2 {
                    None
                } else {
                    Perch::choose(&self.banks, n)
                };
                let to = landing
                    .and_then(|p| p.position(&self.banks))
                    .map_or((edge(left), altitude(53)), |(x, y)| (x, y - 11. * k));
                v.fly(t, to, landing, k);
            }
            Action::Waiting => (),
            Action::Flying { from, to, landing } => {
                let u = ((t - v.start) / (v.end - v.start)).clamp(0., 1.);
                let p = landing.and_then(|p| p.position(&self.banks));
                if landing.is_some() && p.is_none() {
                    v.fly(t, (edge(v.left), altitude(884)), None, k);
                    return;
                }
                let target = p.map_or(to, |(x, y)| (x, y - 11. * k));
                let arc = 4. * u * (1. - u);
                v.position = (
                    from.0 + u * (target.0 - from.0),
                    from.1 + u * (target.1 - from.1) + arc * k * (9. * (t * 5.).sin() - 35.),
                );
                if u >= 1. {
                    v.start = t;
                    if let Some(perch) = landing {
                        v.action = Action::Sitting(perch);
                        v.position.1 += 11. * k;
                        v.end = t + 5. + noise(n ^ 76) * 6.;
                    } else {
                        v.action = Action::Waiting;
                        v.end = t + 13. + noise(n ^ 227) * 22.;
                        v.number = v.number.wrapping_add(1);
                    }
                }
            }
            Action::Sitting(perch) => {
                let old = v.position;
                let next = perch.position(&self.banks);
                let (x, y) = next.unwrap_or(old);
                let startled = interactive
                    && (self.banks.iter().any(|b| b.id == perch.id && b.shaken)
                        || (x - old.0).hypot(y - old.1) > 24. * k
                        || self
                            .cursor
                            .is_some_and(|(mx, my)| (x - mx).hypot(y - 13. * k - my) < 58. * k));
                if next.is_none() || startled || t >= v.end {
                    if startled
                        && next.is_some()
                        && let Some(b) = self.banks.iter_mut().find(|b| b.id == perch.id)
                    {
                        for i in perch.column - 2..=perch.column + 2 {
                            b.scatter(i, 0.18, 0., &mut self.powder);
                        }
                    }
                    v.position.1 -= 11. * k;
                    v.fly(
                        t,
                        (
                            edge(v.left),
                            altitude(884).min((old.1 - 100. * k).max(42. * k)),
                        ),
                        None,
                        k,
                    );
                } else {
                    v.position = (x, y);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landing_follows_visible_window_and_only_reacts_to_cursor_if_enabled() {
        let mut s = Stage::new((1920, 1080));
        let mut snow = Snowfield {
            unit: 1.,
            ..Default::default()
        };
        let mut b = Bank::new(1, 150., 230., 4.);
        b.resize(700.);
        for c in &mut b.cells {
            c.fill = 0.6;
        }
        snow.banks.push(b);
        snow.update_birds(&s, 6., 0);
        snow.update_birds(&s, 15., 0);
        assert!(matches!(snow.birds.action, Action::Sitting(_)));
        let old = snow.birds.position;
        snow.banks[0].left += 10.;
        snow.cursor = Some(old);
        snow.update_birds(&s, 15.1, 0);
        assert_eq!(snow.birds.position.0, old.0 + 10.);
        assert!(matches!(snow.birds.action, Action::Sitting(_)));
        s.prefs.set(Wind, 1);
        snow.update_birds(&s, 15.2, 0);
        assert!(matches!(
            snow.birds.action,
            Action::Flying { landing: None, .. }
        ));
        assert!(!snow.powder.is_empty());
    }

    #[test]
    fn changing_species_while_in_flight_hides_the_old_bird() {
        let mut s = Stage::new((1920, 1080));
        let mut snow = Snowfield {
            unit: 1.,
            ..Default::default()
        };
        for (time, on, off) in [(5., Tit, Bullfinch), (10., Bullfinch, Tit)] {
            s.prefs.set(on, 1);
            s.prefs.set(off, 0);
            snow.update_birds(&s, time, 0);
            assert!(matches!(snow.birds.action, Action::Flying { .. }));
            assert_eq!(snow.birds.tit, on == Tit);
            s.prefs.set(on, 0);
            s.prefs.set(off, 1);
            snow.update_birds(&s, time + 0.1, 0);
            assert!(matches!(snow.birds.action, Action::Waiting));
        }
    }

    #[test]
    fn visits_are_spaced_and_species_alternate_even_without_windows() {
        let s = Stage::new((1920, 1080));
        let mut snow = Snowfield {
            unit: 1.,
            ..Default::default()
        };
        for (n, t) in [5., 50., 95., 140.].into_iter().enumerate() {
            snow.update_birds(&s, t, 0);
            assert!(matches!(
                snow.birds.action,
                Action::Flying { landing: None, .. }
            ));
            assert_eq!(snow.birds.tit, n % 2 == 1);
            snow.update_birds(&s, t + 9., 0);
            assert!(matches!(snow.birds.action, Action::Waiting));
            assert!((t + 22. ..=t + 44.).contains(&snow.birds.end));
        }
    }

    #[test]
    fn a_lost_or_covered_perch_aborts_landing() {
        let s = Stage::new((1920, 1080));
        for closed in [false, true] {
            let mut snow = Snowfield {
                unit: 1.,
                ..Default::default()
            };
            let mut b = Bank::new(7, 200., 230., 4.);
            b.resize(350.);
            snow.banks.push(b);
            snow.update_birds(&s, 6., 0);
            assert!(matches!(
                snow.birds.action,
                Action::Flying {
                    landing: Some(_),
                    ..
                }
            ));
            if closed {
                snow.banks.clear()
            } else {
                for c in &mut snow.banks[0].cells {
                    c.visible = false;
                }
            }
            snow.update_birds(&s, 6.1, 0);
            assert!(matches!(
                snow.birds.action,
                Action::Flying { landing: None, .. }
            ));
        }
    }
}
