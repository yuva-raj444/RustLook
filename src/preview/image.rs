//! Pictures: decoding with the Windows Imaging Component (no extra libraries) and drawing.
use crate::util::wide_path;
use std::{ffi::c_void, path::Path, ptr};
use windows::{
    core::{w, Interface, Result, PCWSTR},
    Win32::{
        Foundation::{E_FAIL, GENERIC_READ, RECT, SIZE},
        Graphics::{Gdi::*, Imaging::*},
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            Variant::VT_UI2,
        },
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK},
    },
};

const MAX_FRAMES: u32 = 200;
const MAX_ANIMATION_BYTES: usize = 24 << 20;

struct Frame {
    bitmap: HBITMAP,
    delay_ms: u32,
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

// A frame owns a completed, unselected DIB. Workers never select it into a DC.
// Only the UI draws it, and the final Arc releases it after drawing ends.
unsafe impl Send for Frame {}
unsafe impl Sync for Frame {}
#[derive(Clone)]
pub struct Picture {
    frames: std::sync::Arc<[Frame]>,
    current: usize,
    pub width: i32,
    pub height: i32,
}

impl Picture {
    pub fn bytes(&self) -> usize {
        self.frames.len() * self.width as usize * self.height as usize * 4
    }
    pub fn delay(&self) -> Option<u32> {
        (self.frames.len() > 1).then(|| self.frames[self.current].delay_ms)
    }

    pub fn advance(&mut self) {
        self.current = (self.current + 1) % self.frames.len();
    }

    /// Scale within the viewport, then apply user zoom and bounded panning.
    pub unsafe fn draw(&self, dc: HDC, area: RECT, dpi: i32, zoom: f32, pan: (i32, i32)) {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let scale = crate::geometry::fit(self.width, self.height, width, height, dpi) * zoom;
        let w = ((self.width as f32 * scale) as i32).max(1);
        let h = ((self.height as f32 * scale) as i32).max(1);
        let dx = (w - width).max(0) / 2;
        let dy = (h - height).max(0) / 2;
        let memory = CreateCompatibleDC(Some(dc));
        let old = SelectObject(memory, self.frames[self.current].bitmap.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = AlphaBlend(
            dc,
            area.left + (width - w) / 2 + pan.0.clamp(-dx, dx),
            area.top + (height - h) / 2 + pan.1.clamp(-dy, dy),
            w,
            h,
            memory,
            0,
            0,
            self.width,
            self.height,
            blend,
        );
        SelectObject(memory, old);
        let _ = DeleteDC(memory);
    }
}

unsafe fn factory() -> Result<IWICImagingFactory> {
    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
}

/// Top-down 32-bit bitmap, returning the handle and its pixel buffer.
unsafe fn new_bitmap(width: i32, height: i32) -> Result<(HBITMAP, *mut u8)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = ptr::null_mut();
    let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    Ok((bitmap, bits.cast()))
}

/// Converts to premultiplied BGRA, scaled to fit `max`.
unsafe fn render(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    max: (i32, i32),
) -> Result<(HBITMAP, i32, i32)> {
    let (mut w, mut h) = (0, 0);
    source.GetSize(&mut w, &mut h)?;
    if w == 0 || h == 0 {
        return Err(E_FAIL.into());
    }
    let scale = (max.0 as f64 / f64::from(w))
        .min(max.1 as f64 / f64::from(h))
        .min(1.0);
    let width = ((f64::from(w) * scale) as u32).max(1);
    let height = ((f64::from(h) * scale) as u32).max(1);

    let input: IWICBitmapSource = if width == w && height == h {
        source.clone()
    } else {
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(source, width, height, WICBitmapInterpolationModeFant)?;
        scaler.cast()?
    };
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        &input,
        &GUID_WICPixelFormat32bppPBGRA,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )?;

    let (bitmap, bits) = new_bitmap(width as i32, height as i32)?;
    let buffer = std::slice::from_raw_parts_mut(bits, (width * height * 4) as usize);
    if let Err(e) = converter.CopyPixels(ptr::null(), width * 4, buffer) {
        let _ = DeleteObject(bitmap.into());
        return Err(e);
    }
    Ok((bitmap, width as i32, height as i32))
}

/// Reads a small unsigned number from image metadata.
unsafe fn metadata(frame: &IWICBitmapFrameDecode, query: PCWSTR) -> Option<u16> {
    let reader = frame.GetMetadataQueryReader().ok()?;
    let mut value = Default::default();
    reader.GetMetadataByName(query, &mut value).ok()?;
    let value = &value.Anonymous.Anonymous;
    (value.vt == VT_UI2).then(|| value.Anonymous.uiVal)
}

/// Applies the camera's EXIF rotation so phone photos are upright.
unsafe fn oriented(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    max: (i32, i32),
) -> Result<IWICBitmapSource> {
    let transform = match metadata(frame, w!("/app1/ifd/{ushort=274}")) {
        Some(3) => WICBitmapTransformRotate180,
        Some(6) => WICBitmapTransformRotate90,
        Some(8) => WICBitmapTransformRotate270,
        _ => return frame.cast(),
    };
    let rotator = factory.CreateBitmapFlipRotator()?;
    // Rotate from a cached copy: rotating straight from a JPEG decoder is very slow.
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    // Scale before rotating so large camera photos never require a full-size cached copy.
    if w == 0 || h == 0 {
        return Err(E_FAIL.into());
    }
    let (mw, mh) = if transform == WICBitmapTransformRotate180 {
        max
    } else {
        (max.1, max.0)
    };
    let ratio = (mw as f64 / w as f64).min(mh as f64 / h as f64).min(1.);
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(
        frame,
        ((w as f64 * ratio) as u32).max(1),
        ((h as f64 * ratio) as u32).max(1),
        WICBitmapInterpolationModeFant,
    )?;
    let cached = factory.CreateBitmapFromSource(&scaler, WICBitmapCacheOnLoad)?;
    rotator.Initialize(&cached, transform)?;
    rotator.cast()
}

unsafe fn decode(
    decoder: &IWICBitmapDecoder,
    max: (i32, i32),
    stop: &dyn Fn() -> bool,
) -> Result<Picture> {
    let factory = factory()?;
    let is_gif = decoder.GetContainerFormat()? == GUID_ContainerFormatGif;
    let count = decoder.GetFrameCount()?;
    if is_gif && count > 1 {
        return animate(&factory, decoder, count.min(MAX_FRAMES), max, stop);
    }
    let mut best = decoder.GetFrame(0)?;
    if count > 1 && decoder.GetContainerFormat()? == GUID_ContainerFormatIco {
        let (mut w, mut h) = (0, 0);
        best.GetSize(&mut w, &mut h)?;
        let mut pixels = u64::from(w) * u64::from(h);
        for i in 1..count.min(256) {
            if stop() {
                return Err(E_FAIL.into());
            }
            if let Ok(f) = decoder.GetFrame(i) {
                if f.GetSize(&mut w, &mut h).is_ok() && u64::from(w) * u64::from(h) > pixels {
                    pixels = u64::from(w) * u64::from(h);
                    best = f;
                }
            }
        }
    }
    let source = oriented(&factory, &best, max)?;
    let (bitmap, width, height) = render(&factory, &source, max)?;
    Ok(Picture {
        frames: vec![Frame {
            bitmap,
            delay_ms: 0,
        }]
        .into(),
        current: 0,
        width,
        height,
    })
}

/// GIF frames are often partial patches, so each one is layered on the previous image.
unsafe fn animate(
    factory: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    count: u32,
    max: (i32, i32),
    stop: &dyn Fn() -> bool,
) -> Result<Picture> {
    let first = decoder.GetFrame(0)?;
    let (mut w, mut h) = (0u32, 0u32);
    first.GetSize(&mut w, &mut h)?;
    let (w, h) = (w as usize, h as usize);
    if w * h > 8_388_608 {
        return Err(E_FAIL.into());
    }
    let mut canvas = vec![0u8; w * h * 4];
    let mut frames = Vec::new();
    let mut size = (0, 0);

    for index in 0..count {
        if stop() {
            return Err(E_FAIL.into());
        }
        let frame = decoder.GetFrame(index)?;
        let left = metadata(&frame, w!("/imgdesc/Left")).unwrap_or(0) as usize;
        let top = metadata(&frame, w!("/imgdesc/Top")).unwrap_or(0) as usize;
        let delay = u32::from(metadata(&frame, w!("/grctlext/Delay")).unwrap_or(10));

        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut fw, mut fh) = (0u32, 0u32);
        converter.GetSize(&mut fw, &mut fh)?;
        let (fw, fh) = (fw as usize, fh as usize);
        if fw * fh > 8_388_608 {
            return Err(E_FAIL.into());
        }
        let mut patch = vec![0u8; fw * fh * 4];
        converter.CopyPixels(ptr::null(), (fw * 4) as u32, &mut patch)?;

        for y in 0..fh.min(h.saturating_sub(top)) {
            for x in 0..fw.min(w.saturating_sub(left)) {
                let from = (y * fw + x) * 4;
                if patch[from + 3] != 0 {
                    let to = ((top + y) * w + left + x) * 4;
                    canvas[to..to + 4].copy_from_slice(&patch[from..from + 4]);
                }
            }
        }

        let image = factory.CreateBitmapFromMemory(
            w as u32,
            h as u32,
            &GUID_WICPixelFormat32bppPBGRA,
            (w * 4) as u32,
            &canvas,
        )?;
        let (bitmap, width, height) = render(factory, &image.cast()?, max)?;
        size = (width, height);
        frames.push(Frame {
            bitmap,
            delay_ms: if delay < 2 { 100 } else { delay * 10 },
        });
        // Stop before a huge GIF eats all the memory.
        if (frames.len() + 1) * (width * height * 4) as usize > MAX_ANIMATION_BYTES {
            break;
        }
    }
    Ok(Picture {
        frames: frames.into(),
        current: 0,
        width: size.0,
        height: size.1,
    })
}

pub unsafe fn load_file(path: &Path, max: (i32, i32), stop: &dyn Fn() -> bool) -> Result<Picture> {
    let name = wide_path(path);
    let decoder = factory()?.CreateDecoderFromFilename(
        PCWSTR(name.as_ptr()),
        None,
        GENERIC_READ,
        WICDecodeMetadataCacheOnDemand,
    )?;
    decode(&decoder, max, stop)
}

pub unsafe fn load_bytes(bytes: &[u8], max: (i32, i32)) -> Result<Picture> {
    let factory = factory()?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromMemory(bytes)?;
    let decoder =
        factory.CreateDecoderFromStream(&stream, ptr::null(), WICDecodeMetadataCacheOnDemand)?;
    decode(&decoder, max, &|| false)
}

/// Explorer's own thumbnail or large icon, for files we have no viewer for.
pub unsafe fn thumbnail(path: &Path, max: (i32, i32), cached: bool) -> Result<Picture> {
    let name = wide_path(path);
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None)?;
    let edge = max.0.min(max.1).min(256);
    use windows::Win32::UI::Shell::{SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY};
    let flags = if cached {
        SIIGBF_INCACHEONLY | SIIGBF_THUMBNAILONLY
    } else {
        SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK
    };
    let handle = item.GetImage(SIZE { cx: edge, cy: edge }, flags)?;
    let factory = factory();
    let source = factory.and_then(|f| {
        let bitmap =
            f.CreateBitmapFromHBITMAP(handle, HPALETTE::default(), WICBitmapUsePremultipliedAlpha)?;
        render(&f, &bitmap.cast()?, max)
    });
    let _ = DeleteObject(handle.into());
    let (bitmap, width, height) = source?;
    Ok(Picture {
        frames: vec![Frame {
            bitmap,
            delay_ms: 0,
        }]
        .into(),
        current: 0,
        width,
        height,
    })
}

pub unsafe fn vector(path: &Path, max: (i32, i32)) -> Option<Picture> {
    let mut pix = crate::extra::svg(path, max)?;
    let (width, height) = (pix.width() as i32, pix.height() as i32);
    for pixel in pix.data_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2)
    }
    let (bitmap, bits) = new_bitmap(width, height).ok()?;
    ptr::copy_nonoverlapping(pix.data().as_ptr(), bits, pix.data().len());
    Some(Picture {
        frames: vec![Frame {
            bitmap,
            delay_ms: 0,
        }]
        .into(),
        width,
        height,
        current: 0,
    })
}
