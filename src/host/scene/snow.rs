//! Desktop snow lives in monitor-local physical pixels. A bank follows its HWND,
//! not its screen coordinates; covered cells keep their depth under other windows.
use super::{Canvas, Result, Stage, Surface, motion, noise, play::Play, tint};
use crate::{graphics::Sprite, win32::Frame};
use std::collections::VecDeque;
use windows::Win32::Foundation::RECT;
use winter_magic_desktop::settings::Key::*;

mod birds;
mod cast;
mod ice;

const DRIFT: &[u8; 1024 * 64 * 4] = include_bytes!("../../../assets/drift.bgra");
const GROUND: usize = 0;
const MAX_POWDER: usize = 540;

// Reflect individual texels, not entire groups of four, so the mirrored
// ridges stay continuous even where neighboring cells have equal depths.
fn mirrored_snow() -> Vec<u8> {
    let mut strip = Vec::with_capacity(2 * DRIFT.len());
    for row in DRIFT.as_chunks::<4096>().0 {
        strip.extend_from_slice(row);
        for pixel in row.as_chunks::<4>().0.iter().rev() {
            strip.extend_from_slice(pixel);
        }
    }
    strip
}

struct Art {
    snow: Sprite,
    visitors: Sprite,
    large: Option<Sprite>,
}

#[derive(Default)]
pub(super) struct Snowfield {
    art: Option<Art>,
    banks: Vec<Bank>,
    powder: Vec<Grain>,
    flakes: Vec<Flake>,
    cursor: Option<(f32, f32)>,
    hop: Option<f32>,
    near_friend: bool,
    birds: birds::Visits,
    shards: Vec<ice::Shard>,
    time: f32,
    unit: f32,
    frames: Vec<Frame>,
    area: Option<RECT>,
}

struct Cell {
    source: f32,
    height: f32,
    fill: f32,
    visible: bool,
}

struct Bank {
    id: usize,
    left: f32,
    base: f32,
    step: f32,
    cells: Vec<Cell>,
    movement: VecDeque<(f32, f32, f32)>,
    displacement: (f32, f32),
    ice: Vec<ice::Icicle>,
    shaken: bool,
}

struct Grain {
    source: usize,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    life: f32,
}

struct Flake {
    x: f32,
    y: f32,
    depth: f32,
    phase: f32,
    screen: (f32, f32),
}

impl Bank {
    fn new(id: usize, left: f32, base: f32, step: f32) -> Self {
        Self {
            id,
            left,
            base,
            step,
            cells: Vec::new(),
            movement: VecDeque::new(),
            displacement: (0., 0.),
            ice: Vec::new(),
            shaken: false,
        }
    }

    fn resize(&mut self, width: f32) {
        let count = ((width / self.step) as usize).min(4096);
        let offset = (noise(self.id as u32) * 256.) as usize;
        let start = self.cells.len();
        self.cells.truncate(count);
        if self.id != GROUND && start != count {
            self.resize_ice(count);
        }
        for i in start..count {
            // Fold the strip at each end to avoid a hard seam on wide displays.
            let k = (i + offset) % 512;
            let source = k.min(511 - k) * 4;
            let ridge = (0..54)
                .find(|y| DRIFT[(y * 1024 + source + 2) * 4 + 3] > 100)
                .unwrap_or(53);
            self.cells.push(Cell {
                source: (k * 4) as f32,
                height: (54 - ridge) as f32,
                fill: 0.,
                visible: true,
            });
        }
    }

    fn index(&self, x: f32) -> Option<usize> {
        let i = ((x - self.left) / self.step).floor();
        (i >= 0. && i < self.cells.len() as f32 && self.cells[i as usize].visible)
            .then_some(i as usize)
    }

    fn scale(&self, i: usize) -> f32 {
        let edge = (i + 1).min(self.cells.len() - i);
        let taper = if self.id == GROUND {
            1.12
        } else {
            (edge as f32 / 4.).min(1.).sqrt()
        };
        self.step * 0.25 * self.cells[i].fill * taper
    }

    fn top(&self, i: usize) -> f32 {
        self.base - self.cells[i].height * self.scale(i)
    }

    fn scatter(&mut self, i: usize, strength: f32, vx: f32, powder: &mut Vec<Grain>) {
        if !self.cells[i].visible || self.cells[i].fill < 0.02 {
            return;
        }
        let y = self.top(i);
        let amount = self.cells[i].fill * strength;
        self.cells[i].fill -= amount;
        for k in 0..(amount * 9.).ceil() as u32 {
            if powder.len() >= MAX_POWDER {
                break;
            }
            let n = i as u32 * 17 + k;
            powder.push(Grain {
                source: self.id,
                x: self.left + (i as f32 + noise(n)) * self.step,
                y: y + (self.base - y) * noise(n + 700),
                vx: vx + 168. * (noise(n + 43) - 0.5),
                vy: -32. - 126. * noise(n + 1200),
                life: 1.5 + noise(n + 99) * 0.8,
            });
        }
    }

    // Look for a turn in the recent path rather than requiring two adjacent
    // frames to move far enough. A real drag slows down at the turning point.
    fn shake(&mut self, x: f32, y: f32, t: f32) -> Option<f32> {
        while self
            .movement
            .front()
            .is_some_and(|&(_, _, at)| t - at > 0.45)
        {
            self.movement.pop_front();
        }
        if self.movement.is_empty() {
            self.movement.push_back((self.left, self.base, t));
        }
        let (start_x, start_y, _) = self.movement[0];
        let threshold = self.step * 4.;
        for &(tx, ty, _) in &self.movement {
            let (ax, ay) = (tx - start_x, ty - start_y);
            let (bx, by) = (x - tx, y - ty);
            let (a, b) = (ax.hypot(ay), bx.hypot(by));
            if a >= threshold && b >= threshold && ax * bx + ay * by < -0.55 * a * b {
                self.movement.clear();
                return Some((ax * 3.).clamp(-180., 180.));
            }
        }
        if self.movement.len() >= 16 {
            self.movement.pop_front();
        }
        self.movement.push_back((x, y, t));
        None
    }

    fn relocate(
        &mut self,
        left: f32,
        base: f32,
        t: f32,
        interactive: bool,
        powder: &mut Vec<Grain>,
    ) {
        self.displacement = (left - self.left, base - self.base);
        self.shaken = false;
        if !interactive {
            self.movement.clear();
        } else if self.displacement != (0., 0.)
            && let Some(velocity) = self.shake(left, base, t)
        {
            // Interleave the samples so a long ledge sheds across its whole
            // width even if the bounded powder buffer fills up.
            self.shaken = true;
            let count = self.cells.len();
            let stride = (count / 64).max(1);
            for i in (0..stride).flat_map(|offset| (offset..count).step_by(stride)) {
                self.scatter(i, 0.88, velocity, powder);
            }
        }
        self.left = left;
        self.base = base;
    }

    fn friend(&self) -> Option<(f32, f32, f32)> {
        if self.id != GROUND || self.cells.len() <= 70 {
            return None;
        }
        let i = self.cells.len() / 4;
        let k = self.step * 0.25;
        Some((
            self.left + i as f32 * self.step,
            (self.top(i) + 9. * k).min(self.base),
            k,
        ))
    }

    fn paint_friend(&self, actors: &cast::Actors, time: f32, jump: f32) {
        if let Some((x, base, k)) = self.friend() {
            actors.snowman(x, base, k, time, jump);
        }
    }

    fn visitors(
        &self,
        c: &Canvas<'_>,
        actors: &cast::Actors,
        t: f32,
        alpha: f32,
        cursor: Option<(f32, f32)>,
    ) -> Result<()> {
        if self.cells.len() < 220 {
            return Ok(());
        }
        let k = self.step * 0.25;
        let width = self.cells.len() as f32 * self.step;
        let place = |fraction: f32, size: f32| {
            let x = self.left + fraction * width;
            let i = (fraction * self.cells.len() as f32) as usize;
            let ground = (self.top(i) + 4. * k).min(self.base);
            let size = size * k;
            let reaction = cursor.map_or(0., |(px, py)| {
                (1. - (px - x).hypot(py - ground + size * 0.44) / (size * 0.86)).clamp(0., 1.)
            });
            cast::Visitor {
                x,
                ground,
                size,
                reaction,
            }
        };
        let tree = place(0.93, 130.);
        let frost = place(0.93 - 97. * k / width, 100.);
        actors.animals(t, k, place);
        let has_tree = actors.prefs.on(Tree);
        let has_frost = actors.prefs.on(Frost);
        let magic = (if has_tree { tree.reaction } else { 0. }).max(if has_frost {
            frost.reaction
        } else {
            0.
        });
        let (staff, crown) = actors.holiday(tree, frost, t, k, magic);
        actors.sparks(staff, crown, t, k, magic)?;
        if !has_tree {
            return Ok(());
        }
        for i in 0..16 {
            let u = i as f32 / 16.;
            let x = tree.x + k * (8. + 31. * u) * (i as f32 * 2.4).cos();
            let y = crown.1 + k * (20. + 77. * u);
            let pulse = 0.55 + 0.45 * (t * 2.5 + magic * 2. - u * 17.).sin();
            let rgb = [0xffba38, 0xff4d52, 0x72edff, 0xffeeab][i % 4];
            let radius = k * (6. + magic * 6.);
            c.glow(x, y, radius, radius, tint(rgb, alpha * (0.5 + 0.4 * pulse)))?;
            c.circle(x, y, k * (1.3 + pulse + magic), tint(rgb, alpha));
        }
        Ok(())
    }

    fn paint(&self, c: &Canvas<'_>, art: &Art, alpha: f32) {
        for (i, cell) in self.cells.iter().enumerate() {
            if !cell.visible {
                continue;
            }
            let x = self.left + i as f32 * self.step;
            let k = self.scale(i);
            let neighbor = |j: usize| {
                if self.cells.get(j).is_some_and(|v| v.visible) {
                    self.scale(j)
                } else {
                    k
                }
            };
            let prev = neighbor(i.saturating_sub(1));
            let next = neighbor(i + 1);
            // Interpolate depth at physical pixel centres. Flat sections stay
            // batched; a brushed edge no longer jumps a whole cell at a time.
            let slices = if (prev - k).abs().max((next - k).abs()) < 0.008 {
                1
            } else {
                self.step as usize
            };
            for j in 0..slices {
                let a = j as f32 / slices as f32;
                let b = (j + 1) as f32 / slices as f32;
                let f = (a + b) * 0.5;
                let h = k + 0.5 * ((prev - k) * (1. - f).powi(2) + (next - k) * f * f);
                if h < 0.01 {
                    continue;
                }
                c.sprite(
                    &art.snow,
                    [cell.source + 4. * a, 0., cell.source + 4. * b, 64.],
                    [
                        x + a * self.step,
                        self.base - 54. * h,
                        x + b * self.step,
                        self.base + 10. * h,
                    ],
                    alpha,
                );
            }
        }
    }
}

impl Snowfield {
    pub(super) fn cancel_input(&mut self) {
        self.cursor = None;
        self.hop = None;
        self.near_friend = false;
        for b in &mut self.banks {
            b.movement.clear();
        }
    }
    pub(super) fn sync(
        &mut self,
        s: &Stage,
        origin: (i32, i32),
        frames: &[Frame],
        area: Option<RECT>,
        time: f32,
    ) {
        let frames = if s.prefs.on(Edges) { &[] } else { frames };
        for b in &mut self.banks {
            b.displacement = (0., 0.);
            b.shaken = false;
        }
        // Geometry and occlusion need no work while the windows are still.
        if !self.banks.is_empty() && self.frames == frames && self.area == area {
            return;
        }
        self.frames.clear();
        self.frames.extend_from_slice(frames);
        self.area = area;
        self.unit = if s.snowy {
            s.unit
        } else {
            s.unit.clamp(0.65, 3.)
        };
        let step = (4. * self.unit).round().max(1.);
        let width = (s.w * s.unit).round();
        let height = (s.h * s.unit).round();
        let x = |p: i32| p.saturating_sub(origin.0) as f32;
        let y = |p: i32| p.saturating_sub(origin.1) as f32;
        let (l, r, bottom) = area.map_or((0., width, height), |a| {
            (
                x(a.left).max(0.),
                x(a.right).min(width),
                y(a.bottom).min(height),
            )
        });
        let mut old = std::mem::replace(
            &mut self.banks,
            Vec::with_capacity(frames.len().min(16) + 1),
        );
        let mut bank = |id, left, base| {
            old.iter()
                .position(|b| b.id == id)
                .map(|i| old.swap_remove(i))
                .unwrap_or_else(|| Bank::new(id, left, base, step))
        };
        for (z, frame) in frames.iter().enumerate() {
            let rect = frame.rect;
            let (left, right, base) = (x(rect.left), x(rect.right), y(rect.top));
            if base < 4.
                || base >= bottom
                || right <= l
                || left >= r
                || right - left < 70.
                || self.banks.len() >= 16
            {
                continue;
            }
            let mut b = bank(frame.id, left, base);
            let same_width = b.cells.len() == ((right - left) / step) as usize;
            b.relocate(
                left,
                base,
                time,
                s.prefs.on(Wind) && same_width,
                &mut self.powder,
            );
            if b.shaken {
                b.drop_ice(&mut self.shards);
            }
            b.resize(right - left);
            for (i, cell) in b.cells.iter_mut().enumerate() {
                let a = left + i as f32 * step;
                cell.visible = a >= l
                    && a + step <= r
                    && !frames[..z].iter().any(|f| {
                        let above = f.rect;
                        x(above.left) < a + step
                            && x(above.right) > a
                            && y(above.top) <= base
                            && y(above.bottom) > base - cell.height * step * 0.25
                    });
            }
            self.banks.push(b);
        }
        let mut floor = bank(GROUND, l, bottom);
        floor.left = l;
        floor.base = bottom;
        floor.resize(r - l);
        self.banks.push(floor);
        for mut lost in old {
            if !s.prefs.on(Edges) && lost.id != GROUND && !frames.iter().any(|f| f.id == lost.id) {
                for i in (0..lost.cells.len()).step_by(3) {
                    lost.scatter(i, 1., 0., &mut self.powder);
                }
            }
        }
    }

    pub(super) fn brush(&mut self, x: f32, y: f32, time: f32) {
        let near = self
            .banks
            .last()
            .and_then(Bank::friend)
            .is_some_and(|(cx, base, k)| {
                (x - cx).abs() < 35. * k && (base - 57. * k..=base).contains(&y)
            });
        if near && !self.near_friend && self.hop.is_none_or(|t| time - t > 0.65) {
            self.hop = Some(time);
        }
        self.near_friend = near;
        self.sweep(x, y);
    }

    pub(super) fn sweep(&mut self, x: f32, y: f32) {
        let Some((px, py)) = self.cursor.replace((x, y)) else {
            return;
        };
        if (x, y) == (px, py) {
            return;
        }
        // Sweep the whole segment so a fast pointer cannot skip a thin ridge.
        for b in &mut self.banks {
            // Dragging by the title bar should carry the snow along with the mouse.
            let (px, py) = (px + b.displacement.0, py + b.displacement.1);
            let (dx, dy) = (x - px, y - py);
            let d2 = dx * dx + dy * dy;
            if d2 < 1. || d2 > (450. * self.unit).powi(2) {
                continue;
            }
            b.sweep_ice((px, py), (dx, dy), &mut self.shards);
            let radius = 23. * self.unit;
            for i in 0..b.cells.len() {
                let cx = b.left + (i as f32 + 0.5) * b.step;
                if cx < x.min(px) - radius || cx > x.max(px) + radius {
                    continue;
                }
                let cy = (b.top(i) + b.base) * 0.5;
                let f = (((cx - px) * dx + (cy - py) * dy) / d2).clamp(0., 1.);
                let sy = py + f * dy;
                let d = (cx - px - f * dx).hypot(sy.clamp(b.top(i), b.base) - sy);
                if d < radius {
                    b.scatter(
                        i,
                        0.95 * (1. - (d / radius).powi(2)),
                        (dx * 2.).clamp(-160., 160.),
                        &mut self.powder,
                    );
                }
            }
        }
    }

    // A throw uses the visible caps at release, including gaps swept by the pointer.
    pub(super) fn ledges(&self, out: &mut Vec<[f32; 3]>, unit: f32) {
        out.clear();
        for b in self.banks.iter().filter(|b| b.id != GROUND) {
            for (i, cell) in b.cells.iter().enumerate() {
                if cell.visible {
                    let left = b.left + b.step * i as f32;
                    out.push([left / unit, (left + b.step) / unit, b.top(i) / unit]);
                }
            }
        }
    }

    fn settle(banks: &mut [Bank], x: f32, from: f32, to: f32, source: Option<usize>) -> bool {
        let mut hit = None;
        let mut nearest = f32::INFINITY;
        for b in banks {
            if Some(b.id) == source {
                continue;
            }
            if let Some(i) = b.index(x) {
                let top = b.top(i);
                if from <= top && to >= top && top < nearest {
                    nearest = top;
                    hit = Some((b, i));
                }
            }
        }
        let Some((b, i)) = hit else { return false };
        let deposit = if source.is_some() { 0.009 } else { 0.024 };
        for j in i.saturating_sub(7)..(i + 8).min(b.cells.len()) {
            if b.cells[j].visible {
                let delta = deposit * (1. - j.abs_diff(i) as f32 / 8.);
                b.cells[j].fill = (b.cells[j].fill + delta).min(1.);
            }
        }
        true
    }

    pub(super) fn advance(
        &mut self,
        surface: &Surface,
        s: &Stage,
        time: f32,
        seed: u32,
        play: &Play,
    ) -> Result<()> {
        if !s.snowy && (!s.prefs.on(DesktopSnow) || !s.prefs.on(Opacity)) {
            return Ok(());
        }
        if self.art.is_none() {
            self.art = Some(Art {
                snow: surface.sprite(2048, 64, &mirrored_snow())?,
                visitors: surface.sprite(960, 1440, cast::PIXELS)?,
                large: s
                    .snowy
                    .then(|| surface.sprite(2240, 640, cast::LARGE))
                    .transpose()?,
            });
        }
        self.simulate(s, time, seed, play);
        Ok(())
    }

    pub(super) fn simulate(&mut self, s: &Stage, time: f32, seed: u32, play: &Play) {
        let dt = (time - self.time).clamp(0., 0.12);
        self.time = time;
        let unit = if s.snowy { s.unit } else { self.unit.max(0.65) };
        let (w, h) = (s.w * s.unit, s.h * s.unit);
        if s.prefs.on(Characters)
            && !s.prefs.on(Edges)
            && (s.prefs.on(Bullfinch) || s.prefs.on(Tit))
        {
            self.update_birds(s, time, seed);
        } else {
            self.birds = birds::Visits::default();
        }
        let density = if s.snowy { 82. } else { 55. };
        let count = ((s.prefs.get(DesktopSnow) as f32).sqrt() * density * s.w * s.h / 2_073_600.)
            .min(900.) as usize;
        self.flakes.truncate(count);
        for i in self.flakes.len()..count {
            let n = seed ^ i as u32;
            let x = w * noise(n ^ 0x2000);
            let y = h * noise(n ^ 0x4000);
            self.flakes.push(Flake {
                x,
                y,
                depth: noise(n),
                phase: std::f32::consts::TAU * noise(n ^ 0x8000),
                screen: (x, y),
            });
        }
        for f in &mut self.flakes {
            let prev = f.screen.1;
            f.y += (23. + 66. * f.depth.powi(2)) * unit * dt;
            f.x = (f.x
                + (7. + 19. * (time * 0.84 + f.phase).sin() + 11. * (time * 0.28).sin())
                    * unit
                    * dt)
                .rem_euclid(w);
            let (x, y) = play.deflect(f.x / s.unit, f.y / s.unit, time);
            f.screen = (x * s.unit, y * s.unit);
            // Foreground flakes pass in front of windows, even after a long run.
            if f.y > h + 12.
                || (f.depth < 0.6
                    && Self::settle(&mut self.banks, f.screen.0, prev, f.screen.1, None))
            {
                f.y = -12. * unit;
                f.x = (f.x + w * 0.382).rem_euclid(w);
                f.screen = (f.x, f.y);
            }
        }
        // Fine powder fills the gaps between individual landings. Its rate
        // depends on snowfall, independent of the monitor's aspect ratio.
        let rate = if s.snowy { 0.022 } else { 0.007 };
        let dust = dt * rate * (s.prefs.get(DesktopSnow) as f32 / 100.).sqrt();
        self.update_ice(dt, dust);
        for b in &mut self.banks {
            for cell in &mut b.cells {
                if cell.visible {
                    cell.fill = (cell.fill + dust).min(1.);
                }
            }
        }
        self.powder.retain_mut(|p| {
            let prev = p.y;
            p.life -= dt;
            p.x += p.vx * dt * unit;
            p.vy += 670. * dt;
            p.y += p.vy * dt * unit;
            p.life > 0.
                && !(p.vy > 0. && Self::settle(&mut self.banks, p.x, prev, p.y, Some(p.source)))
                && p.y < h
        });
    }

    fn jump(&self, time: f32) -> f32 {
        let t = self
            .hop
            .map_or(1., |start| ((time - start) / 0.58).clamp(0., 1.));
        4. * 49. * t * (1. - t)
    }

    fn saver_cast(
        &self,
        actors: &cast::Actors,
        s: &Stage,
        t: f32,
        play: &Play,
        artwork: &super::holiday::Artwork,
    ) -> Result<()> {
        let c = actors.c;
        let u = s.unit;
        let place = |x: f32, base: f32, size: f32| {
            let reaction = self.cursor.map_or(0., |(px, py)| {
                let distance = (px / u - x).hypot(py / u - base + size * 0.44);
                (1. - distance / (size * 0.67)).max(0.)
            });
            c.ellipse(
                x * u,
                base * u,
                size * u * 0.30,
                size * u * 0.034,
                tint(0x284e7d, 0.18),
            );
            cast::Visitor {
                x: x * u,
                ground: base * u,
                size: size * u,
                reaction,
            }
        };
        let (tx, ty) = s.tree();
        let tree = place(tx, ty, 570.);
        let frost = place(tx - 296., s.h - 75., 340.);
        let magic = tree.reaction.max(frost.reaction);
        let (staff, _) = actors.holiday(tree, frost, t, 3.4 * u, magic);
        let (x, y) = s.star();
        actors.sparks(staff, (x * u, y * u), t, 3.4 * u, magic)?;
        let width = s.cast_width();
        let k = (width / 510.).clamp(1.65, 2.45);
        actors.animals(t, k * u, |fraction, size| {
            place(
                width * fraction,
                s.h - 65. + 10. * (fraction * 36.).sin(),
                size * k,
            )
        });
        let friend = play.friend(s, t);
        let jump = s.h - 64. - friend.Y;
        c.glow(
            friend.X * u,
            (s.h - 62.) * u,
            s.friend_size() * u * 0.55,
            22. * u,
            tint(0x284e7d, 0.43),
        )?;
        actors.snowman_at(friend.X * u, friend.Y * u, s.friend_size() * u, t, jump);
        c.scale(u);
        c.glow(x, y, 78., 78., tint(0xffb12e, 0.46 + 0.22 * (t * 2.).sin()))?;
        motion::shine(c, x, y, 25. + 9. * (t * 1.6).sin(), 0.95);
        for i in 0..32 {
            let depth = i as f32 / 32.;
            let px = x + (35. + 145. * depth) * (i as f32 * 2.4).cos();
            let py = y + 72. + 326. * depth;
            let pulse = 0.57 + 0.43 * (t * 2.5 + magic * 2. - depth * 17.).sin();
            motion::light(c, px, py, 2.5 + 1.4 * pulse, 0xffb12a, pulse)?;
            if pulse > 0.94 {
                motion::shine(c, px, py, 9., (pulse - 0.94) * 16.);
            }
        }
        play.objects(c, s, t, Some(artwork))
    }

    pub(super) fn paint(
        &self,
        c: &Canvas<'_>,
        s: &Stage,
        time: f32,
        play: &Play,
        artwork: Option<&super::holiday::Artwork>,
    ) -> Result<()> {
        let Some(art) = &self.art else { return Ok(()) };
        if !s.snowy && (!s.prefs.on(DesktopSnow) || !s.prefs.on(Opacity)) {
            return Ok(());
        }
        let alpha = s.prefs.get(Opacity) as f32 / 100.;
        let actors = cast::Actors {
            c,
            sheet: &art.visitors,
            large: art.large.as_ref(),
            alpha,
            prefs: s.prefs,
        };
        for b in &self.banks {
            b.paint_ice(c, alpha, time);
            if b.id == GROUND && !s.snowy && s.prefs.on(Characters) {
                if s.prefs.on(Snowman) {
                    b.paint_friend(&actors, time, self.jump(time));
                }
                b.visitors(c, &actors, time, alpha, self.cursor)?;
            }
            b.paint(c, art, alpha);
        }
        if !s.prefs.on(Edges) {
            self.paint_shards(c, alpha);
        }
        if s.prefs.on(Characters) && !s.prefs.on(Edges) {
            self.birds.draw(
                &actors,
                time,
                if s.snowy { 1.55 * s.unit } else { self.unit },
            );
        }
        if let Some(artwork) = artwork {
            // Fly in front of window snow and icicles, behind the foreground flakes.
            c.scale(s.unit);
            artwork.flight(c, s, time)?;
            c.scale(1.);
            self.saver_cast(&actors, s, time, play, artwork)?;
        }
        c.scale(s.unit);
        for f in &self.flakes {
            let (x, y) = (f.screen.0 / s.unit, f.screen.1 / s.unit);
            let mut a = alpha * (0.36 + 0.49 * f.depth);
            if s.prefs.on(Edges) {
                a *= (1. - x.min(s.w - x).min(y.min(s.h - y)) / 155.).clamp(0., 1.);
            }
            if a <= 0. {
                continue;
            }
            if f.depth > 0.947 {
                motion::crystal(
                    c,
                    x,
                    y,
                    time * 0.36 + f.phase,
                    5. + 3. * f.phase.sin().abs(),
                    a * 0.82,
                );
            } else {
                let r = 0.7 + 1.65 * f.depth.powi(3);
                c.circle(x, y, r * 1.65, tint(0xcdeaff, a * 0.15));
                c.circle(x, y, r, tint(0xf4fbff, a));
            }
        }
        for (i, p) in self.powder.iter().enumerate() {
            c.circle(
                p.x / s.unit,
                p.y / s.unit,
                0.65 + 1.9 * noise(i as u32),
                tint(0xe5f5ff, alpha * (p.life * 3.).min(1.)),
            );
        }
        if s.snowy {
            play.effects(c, s, time);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ORIGIN: (i32, i32) = (-1920, -80);
    const AREA: RECT = RECT {
        left: -1920,
        top: -80,
        right: 0,
        bottom: 952,
    };

    fn window(id: usize, x: i32, y: i32) -> Frame {
        Frame {
            id,
            rect: RECT {
                left: x + ORIGIN.0,
                top: y + ORIGIN.1,
                right: x + ORIGIN.0 + 640,
                bottom: y + ORIGIN.1 + 400,
            },
        }
    }

    fn accumulate(snow: &mut Snowfield, stage: &Stage, seconds: u32) {
        let play = Play::default();
        let start = snow.time;
        for i in 1..=seconds * 10 {
            snow.simulate(stage, start + i as f32 / 10., 0, &play);
        }
    }

    #[test]
    fn snow_stays_bounded_when_windows_move_and_disappear() {
        let mut prefs = winter_magic_desktop::settings::Settings::default();
        prefs.set(Snow, 100);
        prefs.set(DesktopSnow, 100);
        prefs.set(Wind, 1);
        let size = (1920, 1080);
        let long = std::env::var("WINTERMAGIC_BENCH").as_deref() == Ok("1");
        let ticks = if long { 36_000 } else { 600 };
        for stage in [
            Stage {
                prefs,
                ..Stage::new(size)
            },
            Stage::saver(size, prefs),
        ] {
            let mut snow = Snowfield::default();
            let play = Play::default();
            for i in 0..ticks {
                let t = i as f32 * 0.1;
                let x = 450 + (300. * (t * 1.5).sin()) as i32;
                let windows = [window(1, x, 200), window(2, 510, 440), window(3, 250, 680)];
                let count = 3 - (i / 150) % 4;
                snow.sync(&stage, ORIGIN, &windows[..count], Some(AREA), t);
                snow.sweep(620., 440. + 80. * (t * 3.).sin());
                snow.simulate(&stage, t, 0, &play);
                assert_eq!(snow.banks.len(), count + 1);
                assert!(snow.flakes.len() <= 900 && snow.powder.len() <= MAX_POWDER);
                assert!(snow.shards.len() <= 128);
                if i % 10 == 0 {
                    assert!(
                        snow.flakes
                            .iter()
                            .all(|f| f.x.is_finite() && f.y.is_finite())
                    );
                    assert!(
                        snow.banks
                            .iter()
                            .flat_map(|b| &b.cells)
                            .all(|c| (0. ..=1.).contains(&c.fill))
                    );
                }
            }
        }
    }

    #[test]
    fn snowfall_starts_on_bare_surfaces_and_new_windows_start_empty() {
        let mut s = Stage::new((1920, 1080));
        s.prefs.set(DesktopSnow, 100);
        let mut snow = Snowfield::default();
        let first = window(1, 100, 220);
        snow.sync(&s, ORIGIN, &[first], Some(AREA), 0.);
        assert!(
            snow.banks
                .iter()
                .all(|b| b.cells.iter().all(|c| c.fill == 0.))
        );
        let average = |b: &Bank| b.cells.iter().map(|c| c.fill).sum::<f32>() / b.cells.len() as f32;
        accumulate(&mut snow, &s, 5);
        let first_depth = average(&snow.banks[0]);
        assert!((0.03..0.25).contains(&first_depth));
        accumulate(&mut snow, &s, 15);
        assert!(average(&snow.banks[0]) > first_depth);
        assert!(average(&snow.banks[1]) > 0.1);
        snow.sync(&s, ORIGIN, &[first, window(2, 980, 220)], Some(AREA), 20.);
        assert_eq!(average(&snow.banks[1]), 0.);
        assert!(average(&snow.banks[0]) > first_depth);
        let mut larger = first;
        larger.rect.right += 100;
        snow.sync(&s, ORIGIN, &[larger], Some(AREA), 20.1);
        assert_eq!(snow.banks[0].cells.last().unwrap().fill, 0.);
        assert!(snow.banks[0].cells[30].fill > 0.);
    }

    #[test]
    fn short_steps_count_towards_a_shake_but_steady_motion_does_not() {
        let mut b = Bank::new(1, 100., 200., 5.);
        b.resize(600.);
        for c in &mut b.cells {
            c.fill = 0.45;
        }
        let mut powder = vec![];
        for i in 1..=5 {
            b.relocate(
                100. + 5. * i as f32,
                200.,
                0.05 * i as f32,
                true,
                &mut powder,
            );
        }
        assert!(powder.is_empty());
        for i in 1..=4 {
            b.relocate(
                125. - 5. * i as f32,
                200.,
                0.25 + 0.05 * i as f32,
                true,
                &mut powder,
            );
        }
        assert!(!powder.is_empty());
        assert!(b.cells.iter().all(|c| c.fill < 0.1));
    }

    #[test]
    fn shaken_powder_lands_below_its_original_window() {
        let mut snow = Snowfield::default();
        let s = Stage::new((1920, 1080));
        snow.sync(&s, ORIGIN, &[window(1, 100, 120)], Some(AREA), 0.);
        assert!(Snowfield::settle(&mut snow.banks, 180., 0., 1080., Some(1)));
        assert_eq!(snow.banks[0].cells[20].fill, 0.);
        assert!(snow.banks[1].cells[45].fill > 0.);
    }

    #[test]
    fn mirrored_texture_is_continuous_at_both_seams() {
        let texture = mirrored_snow();
        for row in texture.as_chunks::<8192>().0 {
            for i in 0..1024 {
                let a = i * 4;
                let b = (2047 - i) * 4;
                assert_eq!(&row[a..a + 4], &row[b..b + 4]);
            }
        }
    }

    #[test]
    fn friend_hops_once_per_visit() {
        let mut snow = Snowfield::default();
        let s = Stage::new((1920, 1080));
        snow.sync(&s, ORIGIN, &[], Some(AREA), 0.);
        snow.brush(480., 1000., 1.);
        assert!(snow.jump(1.28) > 45.);
        snow.brush(480., 1000., 2.);
        assert_eq!(snow.jump(2.1), 0.);
        snow.brush(800., 1000., 2.2);
        snow.brush(480., 1000., 2.3);
        assert!(snow.jump(2.55) > 40.);
    }

    #[test]
    fn covered_cap_keeps_its_depth_and_floor_respects_taskbar() {
        let mut s = Stage::new((1920, 1080));
        let mut snow = Snowfield::default();
        let back = window(2, 500, 350);
        snow.sync(&s, ORIGIN, &[window(1, 100, 110), back], Some(AREA), 0.);
        let bank = &mut snow.banks[1];
        assert!(bank.index(620.).is_none());
        assert!(bank.index(800.).is_some());
        bank.cells[30].fill = 0.35;
        snow.sync(&s, ORIGIN, &[back], Some(AREA), 0.1);
        let bank = &snow.banks[0];
        assert_eq!(bank.index(620.), Some(30));
        assert_eq!(bank.cells[30].fill, 0.35);
        assert_eq!(snow.banks[1].base, 1032.);
        s.prefs.set(Edges, 1);
        snow.sync(&s, ORIGIN, &[back], Some(AREA), 0.2);
        assert_eq!(snow.banks.len(), 1);
        assert_eq!(snow.banks[0].id, GROUND);
    }

    #[test]
    fn first_visible_surface_catches_flakes_and_depth_is_bounded() {
        let s = Stage::new((1920, 1080));
        let mut snow = Snowfield::default();
        snow.sync(&s, ORIGIN, &[window(1, 100, 120)], None, 0.);
        for _ in 0..80 {
            assert!(Snowfield::settle(&mut snow.banks, 180., 10., 1080., None));
        }
        assert_eq!(snow.banks[0].cells[20].fill, 1.);
        assert_eq!(snow.banks[1].cells[45].fill, 0.);
        assert!(!Snowfield::settle(&mut snow.banks, 180., 220., 300., None));
    }

    #[test]
    fn sweeping_removes_only_local_snow_and_moving_keeps_the_gap() {
        let mut s = Stage::new((1920, 1080));
        s.prefs.set(Wind, 1);
        let mut snow = Snowfield::default();
        snow.sync(&s, ORIGIN, &[window(1, 100, 200)], None, 0.);
        for c in &mut snow.banks[0].cells {
            c.fill = 0.5;
        }
        snow.brush(182., 110., 0.);
        snow.brush(182., 235., 0.05);
        assert!(!snow.powder.is_empty());
        snow.sync(&s, ORIGIN, &[window(1, 220, 260)], None, 0.1);
        let b = &snow.banks[0];
        assert_eq!((b.left, b.base), (220., 260.));
        assert!(b.cells[b.index(302.).unwrap()].fill < 0.1);
        assert_eq!(b.cells[80].fill, 0.5);
    }

    #[test]
    fn moving_a_window_under_the_pointer_preserves_the_cap_during_drag() {
        let mut s = Stage::new((1920, 1080));
        s.prefs.set(Wind, 1);
        let mut snow = Snowfield::default();
        snow.sync(&s, ORIGIN, &[window(1, 100, 200)], None, 0.);
        accumulate(&mut snow, &s, 12);
        snow.brush(300., 208., 12.);
        snow.sync(&s, ORIGIN, &[window(1, 140, 220)], None, 12.05);
        snow.brush(340., 228., 12.05);
        assert!(snow.powder.is_empty());
        snow.sync(&s, ORIGIN, &[window(1, 140, 220)], None, 12.1);
        snow.brush(400., 228., 12.1);
        assert!(!snow.powder.is_empty());
    }

    #[test]
    fn only_an_interactive_shake_breaks_icicles() {
        for enabled in [false, true] {
            let mut s = Stage::new((1920, 1080));
            s.prefs.set(Wind, i32::from(enabled));
            let mut snow = Snowfield::default();
            let frame = window(5, 150, 240);
            snow.sync(&s, ORIGIN, &[frame], Some(AREA), 0.);
            accumulate(&mut snow, &s, 90);
            snow.sync(&s, ORIGIN, &[window(5, 190, 240)], Some(AREA), 90.1);
            assert!(snow.shards.is_empty());
            snow.sync(&s, ORIGIN, &[frame], Some(AREA), 90.2);
            assert_eq!(!snow.shards.is_empty(), enabled);
            assert!(snow.shards.len() <= 128);
        }
    }

    #[test]
    fn shake_requires_a_fast_reversal_and_opt_in() {
        for (enabled, end) in [(false, 0.2), (true, 0.2), (true, 0.8)] {
            let mut s = Stage::new((1920, 1080));
            s.prefs.set(Wind, i32::from(enabled));
            let mut snow = Snowfield::default();
            snow.sync(&s, ORIGIN, &[window(1, 100, 200)], None, 0.);
            for c in &mut snow.banks[0].cells {
                c.fill = 0.5;
            }
            for (time, x) in [(0.1, 155), (end, 100)] {
                snow.sync(&s, ORIGIN, &[window(1, x, 200)], None, time);
            }
            assert_eq!(snow.banks[0].cells[15].fill < 0.3, enabled && end < 0.4);
            assert_eq!(!snow.powder.is_empty(), enabled && end < 0.4);
            snow.sync(&s, ORIGIN, &[], None, 1.);
            assert!(!snow.powder.is_empty() && snow.powder.len() <= MAX_POWDER);
            assert_eq!(snow.banks.len(), 1);
        }
    }
}
