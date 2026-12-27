//! The atlas has six columns of 160 px tiles. For grounded poses row 152
//! meets the snow, for flying poses row 80 tracks the body, not the wings.
//! Saver poses 0..11 and the fir (index 12) use a separate 7-column sheet at 2x.
use super::{Canvas, Sprite, motion, noise, tint};
use winter_magic_desktop::settings::{Key::*, Settings};

pub(super) const PIXELS: &[u8; 960 * 1440 * 4] = include_bytes!("../../../../assets/cast.bgra");
pub(super) const LARGE: &[u8; 2240 * 640 * 4] = include_bytes!("../../../../assets/saver.bgra");

pub(super) struct Actors<'a> {
    pub c: &'a Canvas<'a>,
    pub sheet: &'a Sprite,
    pub large: Option<&'a Sprite>,
    pub alpha: f32,
    pub prefs: Settings,
}

#[derive(Clone, Copy)]
pub(super) struct Visitor {
    pub x: f32,
    pub ground: f32,
    pub size: f32,
    pub reaction: f32,
}

impl Actors<'_> {
    pub fn draw(&self, pose: usize, v: Visitor, flip: bool, sway: f32) {
        let (sheet, tile, columns, index) = match self.large {
            Some(sheet) if pose < 12 || pose == 48 => (sheet, 320, 7, pose.min(12)),
            _ => (self.sheet, 160, 6, pose),
        };
        let left = (index % columns * tile) as f32;
        let top = (index / columns * tile) as f32;
        let flying = matches!(pose,33..=38 | 42..=47 | 49..=52);
        let y = v.ground - v.size * if flying { 0.5 } else { 0.95 };
        let half = v.size * 0.5;
        self.c.pose(v.x, v.ground, flip, sway);
        self.c.sprite(
            sheet,
            [left, top, left + tile as f32, top + tile as f32],
            [v.x - half, y, v.x + half, y + v.size],
            self.alpha,
        );
        self.c.scale(1.);
    }

    pub fn snowman(&self, x: f32, base: f32, k: f32, t: f32, jump: f32) {
        let ground = base - (jump + 1.4 * (t * 1.8).sin()) * k;
        self.snowman_at(x, ground, 84. * k, t, jump);
    }

    pub fn snowman_at(&self, x: f32, ground: f32, size: f32, t: f32, jump: f32) {
        let phase = t % 6.3;
        let pose = if jump > 32. {
            9
        } else if jump > 8. {
            10
        } else if jump > 0. {
            8
        } else if phase < 0.16 {
            7
        } else if phase < 3.8 {
            6
        } else {
            11
        };
        self.draw(
            pose,
            Visitor {
                x,
                ground,
                size,
                reaction: 0.,
            },
            false,
            0.018 * (t * 2.).sin(),
        );
    }

    pub fn holiday(
        &self,
        tree: Visitor,
        frost: Visitor,
        t: f32,
        k: f32,
        magic: f32,
    ) -> ((f32, f32), (f32, f32)) {
        let sway = if self.large.is_some() {
            0.
        } else {
            0.013 * (t * 1.7).sin()
        };
        if self.prefs.on(Tree) {
            self.draw(48, tree, false, sway);
        }
        let pose = if magic > 0.2 {
            5
        } else if magic > 0. {
            4
        } else {
            [1, 3, 2, 3, 2, 3, 1]
                .get(((t % 13.) * 4.) as usize)
                .copied()
                .unwrap_or(0)
        };
        // Mirroring places the crystal next to the tree. Track the actual
        // crystal in each pose so that the first spark leaves its tip.
        if self.prefs.on(Frost) {
            self.draw(pose, frost, true, 0.);
        }
        let (dx, dy) = [
            (19., 77.),
            (19., 77.),
            (19., 77.),
            (20., 77.),
            (23., 80.),
            (41., 80.),
        ][pose];
        let height = tree.size * 105. / 130.;
        (
            (frost.x + dx * k, frost.ground - dy * k),
            (tree.x - height * sway, tree.ground - height),
        )
    }

    pub fn sparks(
        &self,
        staff: (f32, f32),
        crown: (f32, f32),
        t: f32,
        k: f32,
        magic: f32,
    ) -> super::Result<()> {
        let (c, alpha) = (self.c, self.alpha);
        if self.prefs.on(Frost) {
            motion::shine(c, staff.0, staff.1, k * (5. + magic * 9.), alpha);
        }
        if magic > 0. && self.prefs.on(Tree) {
            for i in 0..if self.prefs.on(Frost) { 9 } else { 0 } {
                let f = (t * 1.4 + i as f32 / 9.).fract();
                let x = staff.0 + (crown.0 - staff.0) * f;
                let y = staff.1 + (crown.1 - staff.1) * f - 36. * k * 4. * f * (1. - f);
                motion::shine(c, x, y, k * (2. + 3. * noise(i)), magic * alpha);
            }
            c.glow(
                crown.0,
                crown.1,
                30. * k,
                30. * k,
                tint(0xffc439, magic * alpha),
            )?;
        }
        Ok(())
    }

    pub fn animals(&self, t: f32, k: f32, place: impl Fn(f32, f32) -> Visitor) {
        let mut fox = place(0.10, 73.);
        let pose = if fox.reaction > 0.1 {
            14
        } else {
            match t % 22. {
                p if p < 4. => 12,
                p if p < 7. => 13,
                p if p < 10. => 14,
                p if p < 11. => 15,
                p if p < 12. || p > 21. => 16,
                _ => 17,
            }
        };
        fox.ground -= fox.reaction * k * (9. + 7. * (t * 9.).sin());
        fox.size *= 1. + 0.012 * (t * 2.5).sin();
        if self.prefs.on(Fox) {
            self.draw(pose, fox, false, 0.);
        }

        // A short burst of three bounds followed by a long rest. Reverse at
        // the ends; keep a constant take-off/landing point during each rest.
        for (key, first, center, size, period, clock) in [
            (Hare, 18, 0.64, 61., 7.2, t),
            (Squirrel, 24, 0.43, 69., 9.1, t + 3.),
        ] {
            if !self.prefs.on(key) {
                continue;
            }
            let back = clock % (period * 2.) >= period;
            let phase = clock % period;
            let travel = (phase / 1.65).min(1.);
            let u = if back { 1. - travel } else { travel };
            let mut v = place(center + 0.11 * (u - 0.5), size);
            let mut step = if travel < 1. {
                (phase / 0.55).fract()
            } else {
                0.
            };
            if v.reaction > 0.1 {
                step = (clock / 0.6).fract()
            }
            let pose = if travel < 1. || v.reaction > 0.1 {
                v.ground -= k * (12. + 27. * v.reaction) * 4. * step * (1. - step);
                [2, 3, 4, 4, 5, 2][(step * 6.) as usize]
            } else {
                usize::from(phase % 2.3 < 0.75)
            };
            self.draw(first + pose, v, back, 0.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_saver_poses_have_clean_edges_and_correct_alpha() {
        let mut coverage = [0; 14];
        for (i, p) in LARGE.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 2240, i / 2240);
            assert!(p[..3].iter().all(|&channel| channel <= p[3]));
            if p[3] > 0 {
                assert!((1..319).contains(&(x % 320)) && (1..319).contains(&(y % 320)));
                coverage[y / 320 * 7 + x / 320] += 1;
            }
        }
        assert!(coverage[..13].iter().all(|&n| n > 10000));
        assert_eq!(coverage[13], 0);
    }

    #[test]
    fn poses_have_clear_margins_and_premultiplied_colors() {
        let mut coverage = [0; 54];
        for (i, p) in PIXELS.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 960, i / 960);
            assert!(p[..3].iter().all(|&channel| channel <= p[3]));
            if p[3] > 0 {
                assert!(
                    (1..159).contains(&(x % 160)) && (1..159).contains(&(y % 160)),
                    "{x} {y}"
                );
                coverage[y / 160 * 6 + x / 160] += 1;
            }
        }
        assert!(coverage[..53].iter().all(|&n| n > 1000));
        assert_eq!(coverage[53], 0);
    }
}
