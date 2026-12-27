//! Test the real swap chain without displaying a window or reading desktop pixels.
use super::*;
use windows::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOREDIRECTIONBITMAP, WS_POPUP,
    },
};
use windows::core::w;

pub fn check() -> Result<()> {
    // SAFETY: This is the diagnostic's main thread. Balance every successful
    // initialization after all COM objects and the test window have been released.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = run();
    // SAFETY: Successful initialization above, on this thread.
    unsafe { CoUninitialize() };
    result
}

fn run() -> Result<()> {
    let graphics = Graphics::new()?;
    verify(&graphics)?;
    if graphics.driver != D3D_DRIVER_TYPE_WARP {
        verify(&Graphics::with_driver(D3D_DRIVER_TYPE_WARP)?)?;
    }
    Ok(())
}

fn verify(graphics: &Graphics) -> Result<()> {
    let driver = if graphics.driver == D3D_DRIVER_TYPE_WARP {
        "WARP"
    } else {
        "Hardware"
    };
    // SAFETY: Built-in window class, hidden by default, no parent or user pointers.
    let window = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            96,
            64,
            None,
            None,
            None,
            None,
        )?
    };
    let result = frames(graphics, window);
    // SAFETY: This thread owns the window. All associated surfaces have dropped.
    unsafe { DestroyWindow(window)? };
    result?;
    println!("{driver}: transparent frames, alpha blending, resize and presentation OK");
    Ok(())
}

fn frames(graphics: &Graphics, window: HWND) -> Result<()> {
    let mut surface = graphics.attach(window, (64, 64))?;
    let layout = crate::win32::display_layout().map_err(|msg| Error::new(E_FAIL, msg))?;
    let displays = layout.monitors().iter().map(|rect| rect.size());
    for size in [(64, 64), (0, 0), (96, 48)].into_iter().chain(displays) {
        surface.resize(size)?;
        if surface.size.0 < 48 || surface.size.1 < 32 {
            return Err(Error::new(E_FAIL, "Display too small for test pattern"));
        }
        let x = surface.size.0 - 10;
        surface.draw(|canvas| {
            canvas.rectangle([4., 4., 32., 32.], [1., 0., 0., 0.5]);
            canvas.circle(24., 24., 6., [0., 0., 1., 0.5]);
            canvas.circle(x as f32, 10., 5., [0., 1., 0., 1.]);
            Ok(())
        })?;
        check_pixels(
            graphics,
            &surface,
            &[
                (0, 0, [0; 4]),
                (8, 8, [0, 0, 128, 128]),
                (24, 24, [128, 0, 64, 192]),
                (x, 10, [0, 255, 0, 255]),
            ],
        )?;
        surface.present()?;
    }
    // Cycle through both buffers to check that previous frame data is cleared.
    for _ in 0..2 {
        surface.draw(|_| Ok(()))?;
        check_pixels(graphics, &surface, &[(24, 24, [0; 4])])?;
        surface.present()?;
    }
    // SAFETY: Wait for the submitted composition tree before destroying its HWND.
    unsafe { graphics.compositor.WaitForCommitCompletion() }
}

fn check_pixels(
    graphics: &Graphics,
    surface: &Surface,
    samples: &[(u32, u32, [u8; 4])],
) -> Result<()> {
    let points: Vec<_> = samples.iter().map(|&(x, y, _)| (x, y)).collect();
    for (&(x, y, expected), actual) in samples
        .iter()
        .zip(sample_pixels(graphics, surface, &points)?)
    {
        if actual.iter().zip(expected).any(|(a, b)| a.abs_diff(b) > 1) {
            return Err(Error::new(
                E_FAIL,
                format!("Pixel ({x},{y}): {actual:?}, expected {expected:?}"),
            ));
        }
    }
    Ok(())
}

pub(crate) fn sample_pixels(
    graphics: &Graphics,
    surface: &Surface,
    points: &[(u32, u32)],
) -> Result<Vec<[u8; 4]>> {
    // SAFETY: Copy only our own BGRA back buffer into an equal-sized CPU-readable
    // texture. Map synchronizes the copy. No mapped pointer escapes this block.
    unsafe {
        let buffer: ID3D11Texture2D = surface.chain.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        buffer.GetDesc(&mut desc);
        if (desc.Width, desc.Height) != surface.size || desc.Format != FORMAT {
            return Err(Error::new(E_FAIL, "Unexpected back buffer size or format"));
        }
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        let mut staging = None;
        graphics
            .device
            .CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.ok_or_else(|| Error::from(E_FAIL))?;
        let context = graphics.device.GetImmediateContext()?;
        context.CopyResource(&staging, &buffer);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let result = points
            .iter()
            .map(|&(x, y)| {
                if x >= desc.Width || y >= desc.Height {
                    return Err(Error::new(E_FAIL, "Sample outside back buffer"));
                }
                let offset = y as usize * mapped.RowPitch as usize + x as usize * 4;
                Ok(*mapped.pData.byte_add(offset).cast::<[u8; 4]>())
            })
            .collect();
        context.Unmap(&staging, 0);
        result
    }
}
