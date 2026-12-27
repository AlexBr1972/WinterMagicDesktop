//! Icicles hang below visible window ridges. Their growth is independent of
//! the snow depth so a broken tip cannot reappear on the next frame.
use super::{Bank, Canvas, Snowfield, noise, tint};

pub(super) struct Icicle {
    column: usize,
    max: f32,
    length: f32,
}

pub(super) struct Shard {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
    length: f32,
}

impl Icicle {
    fn snap(&mut self, x: f32, y: f32, k: f32, shards: &mut Vec<Shard>) {
        let len = std::mem::take(&mut self.length);
        if len < 2. {
            return;
        }
        for i in 0..4 {
            if shards.len() >= 128 {
                break;
            }
            let r = noise(self.column as u32 * 4 + i);
            shards.push(Shard {
                x,
                y: y + k * len * i as f32 / 4.,
                vx: 110. * (r - 0.5),
                vy: 8. - 32. * r,
                age: 0.,
                length: len * 0.25,
            });
        }
    }
}

impl Bank {
    pub(super) fn resize_ice(&mut self, count: usize) {
        // Leave the caption buttons clear. Each group has its own stable
        // offset so a resize preserves both the old lengths and the gaps.
        let groups = (count.saturating_sub(32) / 24).min(32);
        self.ice.truncate(groups);
        for j in self.ice.len()..groups {
            let n = self.id as u32 ^ (j as u32 * 53);
            let column = 3 + j * 24 + (noise(n) * 17.) as usize;
            self.ice.push(Icicle {
                column,
                max: 7. + noise(n ^ 287) * 12.,
                length: 0.,
            });
        }
    }

    pub(super) fn drop_ice(&mut self, shards: &mut Vec<Shard>) {
        for ice in &mut self.ice {
            if self.cells[ice.column].visible {
                let x = self.left + (ice.column as f32 + 0.5) * self.step;
                ice.snap(x, self.base, self.step / 4., shards);
            }
        }
    }

    pub(super) fn sweep_ice(
        &mut self,
        (px, py): (f32, f32),
        (dx, dy): (f32, f32),
        shards: &mut Vec<Shard>,
    ) {
        let k = self.step / 4.;
        for ice in &mut self.ice {
            if ice.length < 1. || !self.cells[ice.column].visible {
                continue;
            }
            let x = self.left + (ice.column as f32 + 0.5) * self.step;
            let y = self.base + ice.length * k * 0.5;
            let u = (((x - px) * dx + (y - py) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
            let sy = py + u * dy;
            if (x - px - u * dx).hypot(sy - sy.clamp(self.base, self.base + ice.length * k))
                < 6. * k
            {
                ice.snap(x, self.base, k, shards);
            }
        }
    }

    pub(super) fn paint_ice(&self, c: &Canvas<'_>, alpha: f32, t: f32) {
        let k = self.step / 4.;
        for ice in &self.ice {
            if ice.length < 1. || !self.cells[ice.column].visible {
                continue;
            }
            let x = self.left + (ice.column as f32 + 0.5) * self.step;
            let y = self.base;
            let len = ice.length * k;
            let r = (ice.length * 0.21).clamp(0.7, 3.3) * k;
            let tip = [x + 0.32 * k, y + len];
            c.line(
                [x, y - k],
                [x, y + len * 0.32],
                r * 1.7,
                tint(0x82c8f4, alpha * 0.53),
            );
            c.line(
                [x + r * 0.57, y],
                tip,
                1.32 * k,
                tint(0x8dbce4, alpha * 0.86),
            );
            c.line(
                [x - r * 0.65, y],
                tip,
                1.1 * k,
                tint(0xf4fcff, alpha * 0.94),
            );
            let cycle = (t * 0.143 + noise(ice.column as u32)).fract();
            if ice.length > 7. && cycle > 0.82 {
                let fall = ((cycle - 0.94) * 17.).max(0.);
                let a = ((cycle - 0.82) * 10.).min(1.) * (1. - fall).max(0.);
                c.ellipse(
                    x,
                    y + len + fall * fall * 19. * k,
                    k,
                    1.75 * k,
                    tint(0xe1f7ff, alpha * a),
                );
            }
        }
    }
}

impl Snowfield {
    pub(super) fn update_ice(&mut self, dt: f32, dust: f32) {
        for b in &mut self.banks {
            for ice in &mut b.ice {
                let cell = &b.cells[ice.column];
                if cell.visible && cell.fill > 0.035 {
                    ice.length = (ice.length + dust * (27. + ice.max * 1.6)).min(ice.max);
                }
            }
        }
        let k = self.unit;
        self.shards.retain_mut(|p| {
            p.age += dt;
            p.vy += 580. * dt;
            p.x += p.vx * dt * k;
            p.y += p.vy * dt * k;
            p.age < 0.52
        });
    }

    pub(super) fn paint_shards(&self, c: &Canvas<'_>, alpha: f32) {
        for p in &self.shards {
            let (dx, dy) = (p.age * p.vx * 0.52).sin_cos();
            let size = self.unit * p.length;
            c.line(
                [p.x, p.y],
                [p.x + dx * size, p.y + dy * size],
                1.6 * self.unit,
                tint(0xd4f4ff, alpha * (1. - p.age / 0.52)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::scene::snow::GROUND;

    #[test]
    fn ice_only_grows_on_exposed_windows_and_breaks_locally() {
        let mut snow = Snowfield {
            unit: 1.,
            ..Default::default()
        };
        for id in [12, GROUND] {
            let mut b = Bank::new(id, 0., 140., 4.);
            b.resize(700.);
            for c in &mut b.cells {
                c.fill = 1.;
            }
            snow.banks.push(b);
        }
        assert!(snow.banks[1].ice.is_empty());
        let i = snow.banks[0].ice[0].column;
        snow.banks[0].cells[i].visible = false;
        snow.update_ice(0.1, 1.);
        assert_eq!(snow.banks[0].ice[0].length, 0.);
        snow.banks[0].cells[i].visible = true;
        snow.update_ice(0.1, 1.);
        let x = (i as f32 + 0.5) * 4.;
        snow.brush(x - 22., 145., 2.);
        snow.brush(x + 22., 145., 2.1);
        assert_eq!(snow.banks[0].ice[0].length, 0.);
        assert!(snow.banks[0].ice[1].length > 0.);
        assert_eq!(snow.shards.len(), 4);
        snow.update_ice(0.6, 0.001);
        assert!(snow.shards.is_empty());
        assert!(snow.banks[0].ice[0].length < 1.);
        snow.banks[0].drop_ice(&mut snow.shards);
        assert!(snow.banks[0].ice.iter().all(|ice| ice.length == 0.));
    }
}
