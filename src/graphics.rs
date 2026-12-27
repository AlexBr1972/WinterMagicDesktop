//! Direct2D drawing and per-window DirectComposition surfaces. All operations
//! stay on the host thread. No desktop capture or CPU copy in the render path.
mod diagnostic;
mod lettering;
pub use diagnostic::check;
#[cfg(test)]
pub(crate) use diagnostic::sample_pixels;
pub use lettering::{Fonts, Style};

use windows::Win32::{
    Foundation::{E_FAIL, E_INVALIDARG, HMODULE, HWND},
    Graphics::{
        Direct2D::{Common::*, *},
        Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP},
        Direct3D11::*,
        DirectComposition::*,
        Dxgi::{Common::*, *},
    },
};
use windows::core::{Error, Interface, Result};
use windows_numerics::{Matrix3x2, Vector2};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;

fn bitmap_properties() -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: FORMAT,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        ..Default::default()
    }
}

/// Shared by all displays on one UI thread.
pub struct Graphics {
    device: ID3D11Device,
    factory: IDXGIFactory2,
    drawing: ID2D1Device,
    compositor: IDCompositionDevice,
    driver: D3D_DRIVER_TYPE,
}

impl Graphics {
    pub fn new() -> Result<Self> {
        Self::with_driver(D3D_DRIVER_TYPE_HARDWARE).or_else(|err| {
            eprintln!("Hardware initialization failed ({err}); trying WARP");
            Self::with_driver(D3D_DRIVER_TYPE_WARP)
        })
    }

    fn with_driver(driver: D3D_DRIVER_TYPE) -> Result<Self> {
        // SAFETY: System-selected adapter and feature levels, valid out pointer.
        // All interfaces are derived from the same BGRA-capable device.
        unsafe {
            let mut device = None;
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )?;
            let device = device.ok_or_else(|| Error::from(E_FAIL))?;
            let dxgi: IDXGIDevice = device.cast()?;
            let factory = dxgi.GetAdapter()?.GetParent()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let drawing = d2d.CreateDevice(&dxgi)?;
            let compositor = DCompositionCreateDevice(&dxgi)?;
            Ok(Self {
                device,
                factory,
                drawing,
                compositor,
                driver,
            })
        }
    }

    /// Bind once per host window. The host drops the surface before destroying the HWND.
    pub fn attach(&self, hwnd: HWND, size: (u32, u32)) -> Result<Surface> {
        if size.0 == 0 || size.1 == 0 {
            return Err(Error::new(E_INVALIDARG, "Empty render surface"));
        }
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            ..Default::default()
        };
        // SAFETY: The swap chain and visual belong to this device. DirectComposition
        // retains the visual through the root; the surface retains the HWND target.
        unsafe {
            let chain = self
                .factory
                .CreateSwapChainForComposition(&self.device, &desc, None)?;
            let context = self
                .drawing
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let brush = context.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let target = self.compositor.CreateTargetForHwnd(hwnd, true)?;
            let visual = self.compositor.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            let surface = Surface {
                _target: target,
                chain,
                context,
                brush,
                size,
                backdrop: None,
            };
            surface.bind_buffer()?;
            self.compositor.Commit()?;
            Ok(surface)
        }
    }
}

pub struct Surface {
    _target: IDCompositionTarget,
    chain: IDXGISwapChain1,
    context: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    size: (u32, u32),
    backdrop: Option<ID2D1Bitmap1>,
}

impl Surface {
    pub fn prepared(&self) -> bool {
        self.backdrop.is_some()
    }

    fn bind_buffer(&self) -> Result<()> {
        // SAFETY: Buffer 0 is always the current D3D11 back buffer, with matching format.
        unsafe {
            let buffer: IDXGISurface = self.chain.GetBuffer(0)?;
            let properties = bitmap_properties();
            let bitmap = self
                .context
                .CreateBitmapFromDxgiSurface(&buffer, Some(&properties))?;
            self.context.SetTarget(&bitmap);
            Ok(())
        }
    }

    /// A minimized host has no usable client area. Resume when its size is nonzero.
    /// On a DXGI failure the host must discard this surface and recreate it.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size == self.size || size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        // SAFETY: No drawing is active. Release the final reference to buffer 0
        // before requesting new buffers, keeping format and count unchanged.
        unsafe {
            self.context.SetTarget(None);
            self.chain.ResizeBuffers(
                0,
                size.0,
                size.1,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
        }
        self.bind_buffer()?;
        self.size = size;
        self.backdrop = None;
        Ok(())
    }

    /// Rasterize static details once at the native resolution of this surface.
    pub fn prepare(&mut self, paint: impl FnOnce(&Canvas<'_>) -> Result<()>) -> Result<()> {
        if self.backdrop.is_some() {
            return Ok(());
        }
        self.backdrop = Some(self.rasterize(self.size, paint)?.0);
        Ok(())
    }

    pub fn rasterize(
        &self,
        (width, height): (u32, u32),
        paint: impl FnOnce(&Canvas<'_>) -> Result<()>,
    ) -> Result<Sprite> {
        let size = D2D_SIZE_U { width, height };
        let mut props = bitmap_properties();
        props.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET;
        // SAFETY: Both targets belong to this context. Finish drawing and restore
        // the original target even if a path or gradient could not be created.
        unsafe {
            let original = self.context.GetTarget()?;
            let image = self.context.CreateBitmap(size, None, 0, &props)?;
            self.context.SetTarget(&image);
            let result = self.frame(paint);
            self.context.SetTarget(&original);
            result?;
            Ok(Sprite(image))
        }
    }

    pub fn draw(&mut self, paint: impl FnOnce(&Canvas<'_>) -> Result<()>) -> Result<()> {
        self.frame(|canvas| {
            if let Some(image) = &self.backdrop {
                // SAFETY: The immutable cached image is separate from the back buffer.
                unsafe {
                    self.context.DrawBitmap(
                        image,
                        None,
                        1.,
                        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        None,
                        None,
                    );
                }
            }
            paint(canvas)
        })
    }

    fn frame(&self, paint: impl FnOnce(&Canvas<'_>) -> Result<()>) -> Result<()> {
        // SAFETY: Exclusive surface access pairs BeginDraw with EndDraw; the
        // callback only borrows the drawing tools for the duration of this frame.
        unsafe {
            self.context.BeginDraw();
            self.context.Clear(None);
            let result = paint(&Canvas {
                context: &self.context,
                brush: &self.brush,
            });
            self.context.SetTransform(&Matrix3x2::identity());
            self.context.EndDraw(None, None)?;
            result
        }
    }

    pub fn present(&mut self) -> Result<()> {
        // SAFETY: The swap chain is live and drawing has ended. Sync to refresh.
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() }
    }
}

pub struct Canvas<'a> {
    context: &'a ID2D1DeviceContext,
    brush: &'a ID2D1SolidColorBrush,
}

pub struct Sprite(ID2D1Bitmap1);

impl Surface {
    pub fn sprite(&self, width: u32, height: u32, pixels: &[u8]) -> Result<Sprite> {
        let pitch = width.checked_mul(4).ok_or(E_INVALIDARG)?;
        if pitch.checked_mul(height).map(|n| n as usize) != Some(pixels.len()) {
            return Err(E_INVALIDARG.into());
        }
        let mut props = bitmap_properties();
        props.bitmapOptions = D2D1_BITMAP_OPTIONS_NONE;
        // SAFETY: Direct2D copies the validated premultiplied BGRA buffer here.
        unsafe {
            self.context
                .CreateBitmap(
                    D2D_SIZE_U { width, height },
                    Some(pixels.as_ptr().cast()),
                    pitch,
                    &props,
                )
                .map(Sprite)
        }
    }
}

impl Canvas<'_> {
    pub fn sprite(&self, sprite: &Sprite, src: [f32; 4], dest: [f32; 4], opacity: f32) {
        let rect = |[left, top, right, bottom]: [f32; 4]| D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: Both rectangles and the immutable device bitmap live through DrawBitmap.
        unsafe {
            self.context.DrawBitmap(
                &sprite.0,
                Some(&rect(dest)),
                opacity,
                D2D1_INTERPOLATION_MODE_LINEAR,
                Some(&rect(src)),
                None,
            );
        }
    }

    pub fn scale(&self, scale: f32) {
        // SAFETY: Direct2D copies the matrix during this call.
        unsafe {
            self.context.SetTransform(&Matrix3x2::scale(scale, scale));
        }
    }

    // Desktop sprites use physical pixels. Reflect around their local anchor,
    // or sway around the base without moving the feet or the snow beneath.
    pub fn pose(&self, x: f32, base: f32, flip: bool, sway: f32) {
        let mut transform = Matrix3x2::identity();
        if flip {
            transform.M11 = -1.;
            transform.M31 = 2. * x;
        }
        transform.M21 = sway;
        transform.M31 -= base * sway;
        // SAFETY: Direct2D copies the affine transform by value.
        unsafe { self.context.SetTransform(&transform) };
    }

    pub fn polygon(&self, vertices: &[[f32; 2]], [r, g, b, a]: [f32; 4]) -> Result<()> {
        let Some(([x, y], rest)) = vertices.split_first() else {
            return Ok(());
        };
        // SAFETY: The geometry belongs to this device's factory. Close the sink
        // before drawing; all points are passed by value.
        unsafe {
            let geometry = self.context.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(Vector2::new(*x, *y), D2D1_FIGURE_BEGIN_FILLED);
            for &[x, y] in rest {
                sink.AddLine(Vector2::new(x, y));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.context.FillGeometry(&geometry, self.brush, None);
        }
        Ok(())
    }

    fn stops(&self, colors: &[(f32, [f32; 4])]) -> Result<ID2D1GradientStopCollection> {
        let stops: Vec<_> = colors
            .iter()
            .map(|&(position, [r, g, b, a])| D2D1_GRADIENT_STOP {
                position,
                color: D2D1_COLOR_F { r, g, b, a },
            })
            .collect();
        // SAFETY: The render target copies the supplied slice during creation.
        unsafe {
            ID2D1RenderTarget::CreateGradientStopCollection(
                self.context,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        }
    }

    pub fn wash(&self, w: f32, h: f32, colors: &[(f32, [f32; 4])]) -> Result<()> {
        let stops = self.stops(colors)?;
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2::zero(),
            endPoint: Vector2::new(0., h),
        };
        // SAFETY: Brush, stops and context share the same resource domain.
        unsafe {
            let brush = self
                .context
                .CreateLinearGradientBrush(&props, None, &stops)?;
            self.context.FillRectangle(
                &D2D_RECT_F {
                    left: 0.,
                    top: 0.,
                    right: w,
                    bottom: h,
                },
                &brush,
            );
        }
        Ok(())
    }

    pub fn glow(&self, x: f32, y: f32, rx: f32, ry: f32, [r, g, b, a]: [f32; 4]) -> Result<()> {
        let stops = self.stops(&[
            (0., [r, g, b, a]),
            (0.16, [r, g, b, a * 0.78]),
            (0.38, [r, g, b, a * 0.38]),
            (0.62, [r, g, b, a * 0.13]),
            (0.82, [r, g, b, a * 0.03]),
            (1., [r, g, b, 0.]),
        ])?;
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2::new(x, y),
            radiusX: rx,
            radiusY: ry,
            ..Default::default()
        };
        // SAFETY: The gradient is only used with its originating context.
        unsafe {
            let brush = self
                .context
                .CreateRadialGradientBrush(&props, None, &stops)?;
            self.context.FillEllipse(
                &D2D1_ELLIPSE {
                    point: props.center,
                    radiusX: rx,
                    radiusY: ry,
                },
                &brush,
            );
        }
        Ok(())
    }
    pub fn line(&self, from: [f32; 2], to: [f32; 2], width: f32, [r, g, b, a]: [f32; 4]) {
        // SAFETY: Both points are passed by value; the brush is owned by this context.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            let point = |[x, y]: [f32; 2]| windows_numerics::Vector2::new(x, y);
            self.context
                .DrawLine(point(from), point(to), self.brush, width, None);
        }
    }

    /// Physical pixels and straight RGBA in 0..=1. Direct2D premultiplies once.
    pub fn rectangle(&self, [left, top, right, bottom]: [f32; 4], [r, g, b, a]: [f32; 4]) {
        // SAFETY: Brush and geometry are live and belong to this drawing context.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.context.FillRectangle(
                &D2D_RECT_F {
                    left,
                    top,
                    right,
                    bottom,
                },
                self.brush,
            );
        }
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, [r, g, b, a]: [f32; 4]) {
        self.ellipse(x, y, radius, radius, [r, g, b, a]);
    }

    pub fn ellipse(&self, x: f32, y: f32, rx: f32, ry: f32, [r, g, b, a]: [f32; 4]) {
        let ellipse = D2D1_ELLIPSE {
            point: Vector2::new(x, y),
            radiusX: rx,
            radiusY: ry,
        };
        // SAFETY: The context consumes this geometry synchronously during drawing.
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
            self.context.FillEllipse(&ellipse, self.brush);
        }
    }
}
