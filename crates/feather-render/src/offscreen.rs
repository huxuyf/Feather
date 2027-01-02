//! 离屏渲染：WIC 位图 + Direct2D，用于把预览内容导出为 PNG。

use std::collections::HashMap;

use windows::core::{HSTRING, Interface, Result, PCWSTR};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Brush, ID2D1Factory, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_RANGE,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    IWICBitmap, IWICBitmapDecoder, IWICBitmapEncoder, IWICBitmapFrameDecode, IWICBitmapFrameEncode,
    IWICBitmapSource, IWICImagingFactory, CLSID_WICImagingFactory, GUID_ContainerFormatPng,
    GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER};

use crate::renderer::{RichRun, TextSpan};

#[derive(PartialEq, Eq, Hash)]
struct FormatKey {
    family: String,
    size_x10: u32,
    bold: bool,
    wrap: bool,
}

/// 离屏画布：与窗口渲染器相同的绘制接口，最终可编码为 PNG。
pub struct WicCanvas {
    wic: IWICImagingFactory,
    bitmap: IWICBitmap,
    rt: ID2D1RenderTarget,
    dwrite: IDWriteFactory,
    brushes: HashMap<u32, ID2D1SolidColorBrush>,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    default_family: String,
    width: u32,
    height: u32,
    images: HashMap<String, Option<(ID2D1Bitmap, u32, u32)>>,
}

impl WicCanvas {
    pub fn new(width: u32, height: u32, default_family: &str) -> Result<Self> {
        let width = width.max(1);
        let height = height.max(1);
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = factory.CreateWicBitmapRenderTarget(&bitmap, &props)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                wic,
                bitmap,
                rt,
                dwrite,
                brushes: HashMap::new(),
                formats: HashMap::new(),
                default_family: default_family.to_string(),
                width,
                height,
                images: HashMap::new(),
            })
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn begin(&mut self, clear: u32) {
        unsafe {
            self.rt.BeginDraw();
            let color = color(clear);
            self.rt.Clear(Some(&color));
        }
    }

    pub fn end(&mut self) -> Result<()> {
        unsafe { self.rt.EndDraw(None, None) }
    }

    pub fn fill_rect(&mut self, rect: D2D_RECT_F, argb: u32) -> Result<()> {
        let brush = self.brush(argb)?;
        unsafe { self.rt.FillRectangle(&rect, &brush) };
        Ok(())
    }

    pub fn push_clip(&mut self, rect: D2D_RECT_F) {
        unsafe {
            self.rt
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn pop_clip(&mut self) {
        unsafe { self.rt.PopAxisAlignedClip() };
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color_argb: u32,
        _spans: &[TextSpan],
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, false, max_width, size * 4.0)?;
        let brush = self.brush(color_argb)?;
        let base: ID2D1Brush = brush.cast()?;
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                &base,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    pub fn measure_wrapped(
        &mut self,
        text: &str,
        size: f32,
        family: Option<&str>,
        bold: bool,
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(size * 1.2);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, true, max_width, 100000.0)?;
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.height)
    }

    /// 单行文本宽度（不换行）。
    pub fn measure_text(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, false, 100000.0, size * 4.0)?;
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    pub fn draw_text_wrapped(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color_argb: u32,
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(size * 1.2);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, true, max_width, 100000.0)?;
        let brush = self.brush(color_argb)?;
        let base: ID2D1Brush = brush.cast()?;
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                &base,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.height)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        x: f32,
        y: f32,
        size: f32,
        family: &str,
        wrap: bool,
        base_color: u32,
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(size * 1.2);
        }
        let layout = self.layout(text, family, size, false, wrap, max_width, 100000.0)?;
        self.apply_rich_runs(&layout, runs, size, family)?;
        let brush = self.brush(base_color)?;
        let base: ID2D1Brush = brush.cast()?;
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                &base,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(if wrap { metrics.height } else { metrics.widthIncludingTrailingWhitespace })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn measure_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(size * 1.2);
        }
        let layout = self.layout(text, family, size, false, true, max_width, 100000.0)?;
        self.apply_rich_runs(&layout, runs, size, family)?;
        let mut metrics = Default::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.height)
    }

    fn apply_rich_runs(
        &mut self,
        layout: &IDWriteTextLayout,
        runs: &[RichRun],
        size: f32,
        family: &str,
    ) -> Result<()> {
        for run in runs {
            if run.len == 0 {
                continue;
            }
            let range = DWRITE_TEXT_RANGE {
                startPosition: run.start,
                length: run.len,
            };
            let run_family = if run.code { "Consolas" } else { family };
            let run_size = if run.code { size * 0.92 } else { size };
            unsafe {
                let _ = layout.SetFontFamilyName(&HSTRING::from(run_family), range);
                let _ = layout.SetFontSize(run_size, range);
                let weight: DWRITE_FONT_WEIGHT = if run.bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                };
                let _ = layout.SetFontWeight(weight, range);
                let style = if run.italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                };
                let _ = layout.SetFontStyle(style, range);
                let _ = layout.SetUnderline(run.underline, range);
                let _ = layout.SetStrikethrough(run.strike, range);
            }
            let brush = self.brush(run.color)?;
            let unknown: windows::core::IUnknown = brush.cast()?;
            unsafe {
                let _ = layout.SetDrawingEffect(&unknown, range);
            }
        }
        Ok(())
    }

    pub fn image_size(&mut self, path: &std::path::Path) -> Option<(u32, u32)> {
        let frame = self.decode_frame(path)?;
        let mut width = 0u32;
        let mut height = 0u32;
        unsafe { frame.GetSize(&mut width, &mut height) }.ok()?;
        Some((width, height))
    }

    pub fn draw_image(&mut self, path: &std::path::Path, dest: D2D_RECT_F) -> bool {
        let key = path.to_string_lossy().to_string();
        if let Some(Some((bitmap, _, _))) = self.images.get(&key) {
            unsafe {
                self.rt.DrawBitmap(
                    bitmap,
                    Some(&dest),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            return true;
        }
        let Some(frame) = self.decode_frame(path) else {
            self.images.insert(key, None);
            return false;
        };
        let mut w = 0u32;
        let mut h = 0u32;
        if unsafe { frame.GetSize(&mut w, &mut h) }.is_err() {
            return false;
        }
        let converted = unsafe {
            let converter = match self.wic.CreateFormatConverter() {
                Ok(converter) => converter,
                Err(_) => return false,
            };
            if converter
                .Initialize(
                    &frame,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .is_err()
            {
                return false;
            }
            converter
        };
        let bitmap = match unsafe { self.rt.CreateBitmapFromWicBitmap(&converted, None) } {
            Ok(bitmap) => bitmap,
            Err(_) => return false,
        };
        unsafe {
            self.rt.DrawBitmap(
                &bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        self.images.insert(key, Some((bitmap, w, h)));
        true
    }

    fn decode_frame(&self, path: &std::path::Path) -> Option<IWICBitmapFrameDecode> {
        let wide = wide(&path.to_string_lossy());
        unsafe {
            let decoder: IWICBitmapDecoder = self
                .wic
                .CreateDecoderFromFilename(
                    PCWSTR(wide.as_ptr()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            decoder.GetFrame(0).ok()
        }
    }

    pub fn save_png(&self, path: &std::path::Path) -> Result<()> {
        let path = wide(&path.to_string_lossy());
        unsafe {
            let stream = self.wic.CreateStream()?;
            stream.InitializeFromFilename(PCWSTR(path.as_ptr()), GENERIC_WRITE.0)?;
            let stream: IStream = stream.cast()?;
            let encoder: IWICBitmapEncoder = self
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame: Option<IWICBitmapFrameEncode> = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::from_win32)?;
            frame.Initialize(None::<&IPropertyBag2>)?;
            frame.SetSize(self.width, self.height)?;
            frame.SetResolution(96.0, 96.0)?;
            let mut format = GUID_WICPixelFormat32bppPBGRA;
            frame.SetPixelFormat(&mut format)?;
            let source: IWICBitmapSource = self.bitmap.cast()?;
            frame.WriteSource(&source, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()?;
        }
        Ok(())
    }

    fn brush(&mut self, argb: u32) -> Result<ID2D1SolidColorBrush> {
        if let Some(brush) = self.brushes.get(&argb) {
            return Ok(brush.clone());
        }
        let brush = unsafe { self.rt.CreateSolidColorBrush(&color(argb), None)? };
        self.brushes.insert(argb, brush.clone());
        Ok(brush)
    }

    fn text_format(
        &mut self,
        family: &str,
        size: f32,
        bold: bool,
        wrap: bool,
    ) -> Result<IDWriteTextFormat> {
        let key = FormatKey {
            family: family.to_string(),
            size_x10: (size * 10.0).round() as u32,
            bold,
            wrap,
        };
        if let Some(format) = self.formats.get(&key) {
            return Ok(format.clone());
        }
        let weight: DWRITE_FONT_WEIGHT = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let format = unsafe {
            self.dwrite.CreateTextFormat(
                &HSTRING::from(family),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                &HSTRING::from("zh-cn"),
            )?
        };
        unsafe {
            format.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        }
        self.formats.insert(key, format.clone());
        Ok(format)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        bold: bool,
        wrap: bool,
        max_width: f32,
        max_height: f32,
    ) -> Result<IDWriteTextLayout> {
        let format = self.text_format(family, size, bold, wrap)?;
        let utf16: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dwrite.CreateTextLayout(
                &utf16,
                &format,
                max_width.max(1.0),
                max_height.max(size * 2.0),
            )
        }
    }
}

fn color(argb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((argb >> 16) & 0xFF) as f32 / 255.0,
        g: ((argb >> 8) & 0xFF) as f32 / 255.0,
        b: (argb & 0xFF) as f32 / 255.0,
        a: ((argb >> 24) & 0xFF) as f32 / 255.0,
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn wic_canvas_writes_png() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut canvas = WicCanvas::new(420, 140, "Consolas").expect("canvas");
        canvas.begin(0xFF1E1E22);
        let _ = canvas.fill_rect(
            windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                left: 10.0,
                top: 10.0,
                right: 410.0,
                bottom: 130.0,
            },
            0xFF2B2B33,
        );
        let _ = canvas.draw_text(
            "Feather PNG 导出测试",
            24.0,
            40.0,
            20.0,
            Some("Microsoft YaHei UI"),
            true,
            0xFF9ECBFF,
            &[],
            380.0,
        );
        canvas.end().expect("end draw");
        let path = std::env::temp_dir().join("feather-wic-test.png");
        let _ = std::fs::remove_file(&path);
        canvas.save_png(&path).expect("save png");
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        assert!(len > 1000, "png too small: {len}");
    }
}
