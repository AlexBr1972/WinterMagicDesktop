//! Illustrated props for the snowy saver. All coordinates are in scene units.
use super::{Canvas, Result, Stage, Surface, motion, noise, tint};
use crate::graphics::Sprite;

const PIXELS: &[u8; 1664 * 512 * 4] = include_bytes!("../../../assets/holiday.bgra");
pub(super) struct Artwork(Sprite);

// Each gift is 184 texels wide, with 121 texels below the detachable lid.
pub(super) const RIM: f32 = 121. / 184.;
pub(super) const HEIGHT: f32 = 225. / 184.;

impl Artwork {
    pub fn load(surface: &Surface) -> Result<Self> {
        surface.sprite(1664, 512, PIXELS).map(Self)
    }

    pub fn ground(&self, c: &Canvas<'_>, s: &Stage) {
        c.sprite(
            &self.0,
            [1., 1., 1663., 215.],
            [0., s.h - 153., s.w, s.h + 1.],
            1.,
        );
    }

    pub fn gift(
        &self,
        c: &Canvas<'_>,
        index: usize,
        (x, y, w, _): (f32, f32, f32, u32),
        open: f32,
    ) -> Result<()> {
        let left = index as f32 * 200.;
        let half = w * 100. / 184.;
        let rim = y - w * RIM;
        c.glow(x, y, w * 0.94, w * 0.16, tint(0x173962, 0.64))?;
        c.sprite(
            &self.0,
            [left, 358., left + 200., 479.],
            [x - half, rim, x + half, y],
            1.,
        );
        if open > 0. {
            c.ellipse(x, rim, w * 0.45, w * 0.055, tint(0xffed94, open));
            c.glow(x, rim - w * 0.13, w * 0.77, w * 0.81, tint(0xffcf4e, open))?;
        }
        let lid = x + w * 0.32 * open;
        let edge = rim + 0.8 - w * 0.82 * open;
        c.sprite(
            &self.0,
            [left, 240., left + 200., 358.],
            [lid - half, edge - w * 118. / 184., lid + half, edge],
            1.,
        );
        Ok(())
    }

    pub fn flight(&self, c: &Canvas<'_>, s: &Stage, time: f32) -> Result<()> {
        let t = (time + 66.).rem_euclid(83.);
        if t >= 16. {
            return Ok(());
        }
        let x = -600. + (s.w + 925.) * t / 16.;
        let y = s.h * 0.245 + 29. * (t * 0.76).sin();
        for i in 0..48 {
            let f = (time * 0.66 + i as f32 / 48.).fract();
            let px = x - 72. - 238. * f;
            let py = y + 46. + 52. * f + (noise(i) - 0.5) * (18. + 62. * f);
            motion::shine(c, px, py, (2. + 6. * noise(i + 57)) * (1. - f), 1. - f);
        }
        c.glow(x, y + 55., 139., 39., tint(0xffbb59, 0.46))?;
        c.sprite(
            &self.0,
            [808., 232., 1192., 488.],
            [x - 114., y - 76., x + 114., y + 76.],
            1.,
        );
        let mut hitch = [x + 89., y - 24.];
        for i in 0..3 {
            // Offset each stride, keeping the shoulder at the harness anchor.
            let phase = t * 1.65 + i as f32 * 0.27;
            let pose = (phase.fract() * 4.) as usize;
            let sx = 1200. + (pose % 2) as f32 * 224.;
            let sy = 224. + (pose / 2) as f32 * 144.;
            let cx = x + 196. + i as f32 * 156.;
            let cy = y - 28. - i as f32 * 13. - 5. * (phase * std::f32::consts::TAU).sin();
            let shoulder = [cx + 12., cy + 2.];
            let mid = [
                (hitch[0] + shoulder[0]) * 0.5,
                (hitch[1] + shoulder[1]) * 0.5 + 8.,
            ];
            for (a, b) in [(hitch, mid), (mid, shoulder)] {
                c.line(a, b, 2.8, tint(0x602411, 0.94));
                c.line(a, b, 1.2, tint(0xffd57b, 0.98));
            }
            hitch = shoulder;
            let dx = [0., 2., 4., 0.][pose];
            c.sprite(
                &self.0,
                [sx, sy, sx + 224., sy + 144.],
                [cx + dx - 77., cy - 49.5, cx + dx + 77., cy + 49.5],
                1.,
            );
            motion::light(c, shoulder[0], shoulder[1], 2.3, 0xffb336, 0.85)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holiday_tiles_are_keyed_and_fit_their_cells() {
        for pixel in PIXELS.as_chunks::<4>().0 {
            assert!(pixel[..3].iter().all(|&v| v <= pixel[3]));
        }
        let alpha = |x: usize, y: usize| PIXELS[4 * (1664 * y + x) + 3];
        assert!((0..1664).all(|x| alpha(x, 0) == 0 && alpha(x, 215) == 255));
        for i in 0..4 {
            let x = i * 200;
            assert!((240..496).all(|y| alpha(x, y) == 0 && alpha(x + 199, y) == 0));
            assert!(alpha(x + 100, 320) > 240 && alpha(x + 100, 382) > 240);
            let x = 1200 + (i % 2) * 224;
            let y = 224 + (i / 2) * 144;
            assert!(alpha(x + 112, y + 72) > 240);
            assert!((x..x + 224).all(|px| alpha(px, y) == 0 && alpha(px, y + 143) == 0));
        }
        assert!(alpha(1000, 360) > 240 && alpha(810, 234) == 0);
    }
}
