//! Persistent, click-through help for the full-screen saver.
use super::{Stage, Surface, ink, tint};
use crate::graphics::{Fonts, Sprite, Style};
use windows::core::Result;
use winter_magic_desktop::settings::Key::{Interactive, Lights};

const RESTING_ALPHA: f32 = 0.68;

#[derive(Default)]
pub(super) struct Hint {
    pub(super) cursor: Option<(f32, f32)>,
    pub(super) pinned: bool,
    image: Option<Sprite>,
}

impl Hint {
    fn opacity(&self, [left, top, right, bottom]: [f32; 4]) -> f32 {
        if self.pinned
            || self
                .cursor
                .is_some_and(|(x, y)| (left..right).contains(&x) && (top..bottom).contains(&y))
        {
            1.
        } else {
            RESTING_ALPHA
        }
    }

    // A saver session has fixed dimensions, language and interaction settings.
    // Rasterize once at native DPI and apply opacity to the whole group.
    pub(super) fn prepare(
        &mut self,
        surface: &Surface,
        stage: &Stage,
        dpi: f32,
    ) -> Result<(&Sprite, [f32; 4], f32)> {
        let prefs = stage.prefs;
        let interactive = prefs.on(Interactive);
        let (w, h) = if interactive {
            (384., 114.)
        } else {
            (356., 42.)
        };
        let scale = dpi
            .min(stage.w * stage.unit / (w + 48.))
            .min(stage.h * stage.unit / (h + 140.));
        let width = (scale * w).ceil();
        let height = (scale * h).ceil();
        let x = (24. * scale).round();
        let y = if prefs.on(Lights) {
            (106. * stage.unit + 9. * scale).round()
        } else {
            x
        };
        if self.image.is_none() {
            let fonts = Fonts::new()?;
            self.image = Some(surface.rasterize((width as u32, height as u32), |c| {
                c.scale(scale);
                c.rounded([0., 0., w, h], 12., ink(0x07192f));
                let text = ink(0xe4eff9);
                if interactive {
                    for (left, key, ru, en) in [(16.,"Esc","Выход","Exit"),(128.,"M","Звук","Sound")] {
                        let rect = [left, 12., left+34., 36.];
                        c.rounded(rect, 5., tint(0xbcddf8, 0.16));
                        c.text(&fonts,Style::Button,key,rect,ink(0xffdfa0));
                        c.text(&fonts,Style::Hint,if prefs.ru { ru } else { en },[left+41.,12.,left+121.,36.],text);
                    }
                    let gestures = if prefs.ru {
                        "Используйте мышь для взаимодействия с объектами.\nПеретащите снеговика или нажмите на подарок.\nСнежок: зажмите левую кнопку и отпустите на ходу."
                    } else {
                        "Use the mouse to interact with objects.\nDrag the snowman or click a gift to open it.\nHold, flick and release to throw a snowball."
                    };
                    c.text(&fonts,Style::Hint,gestures,[16.,40.,w-12.,h-8.],text);
                } else {
                    let exit = if prefs.ru { "Выход: движение мыши или любая клавиша." } else { "Move the mouse or press any key to exit." };
                    c.text(&fonts,Style::Hint,exit,[16.,2.,w-12.,h-2.],text);
                }
                Ok(())
            })?);
        }
        let rect = [x, y, x + width, y + height];
        Ok((self.image.as_ref().unwrap(), rect, self.opacity(rect)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contrast_follows_pointer_and_can_be_pinned() {
        let mut hint = Hint::default();
        let rect = [24., 80., 386., 176.];
        assert_eq!(hint.opacity(rect), RESTING_ALPHA);
        for pos in [(24., 80.), (385., 175.), (175., 125.)] {
            hint.cursor = Some(pos);
            assert_eq!(hint.opacity(rect), 1.);
        }
        for pos in [(23., 120.), (386., 120.), (50., 79.), (50., 176.)] {
            hint.cursor = Some(pos);
            assert_eq!(hint.opacity(rect), RESTING_ALPHA);
        }
        hint.pinned = true;
        assert_eq!(hint.opacity(rect), 1.);
    }
}
