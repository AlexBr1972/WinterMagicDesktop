use super::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::w;

#[derive(Clone, Copy)]
pub enum Style {
    Brand,
    Subtitle,
    Heading,
    Body,
    Hint,
    Button,
    Value,
}
pub struct Fonts(Vec<IDWriteTextFormat>);

impl Fonts {
    pub fn new() -> Result<Self> {
        // SAFETY: The formats retain the selected system fonts. No font files
        // or registration are needed. DirectWrite falls back for missing glyphs.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut formats = Vec::new();
            let ui = w!("Segoe UI");
            for (family, size, bold, align) in [
                (w!("Georgia"), 35., false, DWRITE_TEXT_ALIGNMENT_LEADING),
                (ui, 15., true, DWRITE_TEXT_ALIGNMENT_LEADING),
                (ui, 26., true, DWRITE_TEXT_ALIGNMENT_LEADING),
                (ui, 15., false, DWRITE_TEXT_ALIGNMENT_LEADING),
                (ui, 13., false, DWRITE_TEXT_ALIGNMENT_LEADING),
                (ui, 14., true, DWRITE_TEXT_ALIGNMENT_CENTER),
                (ui, 14., true, DWRITE_TEXT_ALIGNMENT_TRAILING),
            ] {
                let font = factory.CreateTextFormat(
                    family,
                    None,
                    if bold {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ru-RU"),
                )?;
                font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                font.SetTextAlignment(align)?;
                font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                formats.push(font);
            }
            Ok(Self(formats))
        }
    }
}

impl Canvas<'_> {
    pub fn text(
        &self,
        fonts: &Fonts,
        style: Style,
        text: &str,
        [left, top, right, bottom]: [f32; 4],
        [r, g, b, a]: [f32; 4],
    ) {
        let units: Vec<_> = text.encode_utf16().collect();
        #[cfg(test)]
        // SAFETY: Measure the same formatting and bounds as DrawText below.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let layout = factory
                .CreateTextLayout(&units, &fonts.0[style as usize], right - left, bottom - top)
                .unwrap();
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics).unwrap();
            assert!(
                metrics.width <= right - left + 0.5 && metrics.height <= bottom - top + 0.5,
                "Clipped text: {text}"
            );
        }
        // SAFETY: The UTF-16 buffer, brush and text format remain valid throughout drawing.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.context.DrawText(
                &units,
                &fonts.0[style as usize],
                &D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom,
                },
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn rounded(
        &self,
        [left, top, right, bottom]: [f32; 4],
        radius: f32,
        [r, g, b, a]: [f32; 4],
    ) {
        let shape = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right,
                bottom,
            },
            radiusX: radius,
            radiusY: radius,
        };
        // SAFETY: Both the brush and shape are live for this call.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.context.FillRoundedRectangle(&shape, self.brush);
        }
    }
}
