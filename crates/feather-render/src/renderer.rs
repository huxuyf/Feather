use windows::core::{Interface, Result, HSTRING, IUnknown};
use windows::Win32::Foundation::{BOOL, HMODULE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateDevice, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
    ID2D1Bitmap, ID2D1Brush, ID2D1DeviceContext, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
use windows::Win32::Graphics::Imaging::{
    IWICBitmapDecoder, IWICBitmapFrameDecode, IWICImagingFactory, CLSID_WICImagingFactory,
    GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_PRESENT_PARAMETERS,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

use std::collections::HashMap;
use std::mem::ManuallyDrop;

/// 一段着色文本（UTF-16 单位）。
#[derive(Clone, Copy, Debug)]
pub struct TextSpan {
    pub start: u32,
    pub len: u32,
    pub color: u32,
}

/// 一段带样式的富文本（UTF-16 单位）。
#[derive(Clone, Copy, Debug)]
pub struct RichRun {
    pub start: u32,
    pub len: u32,
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub underline: bool,
    pub strike: bool,
}

struct TextFormatKey {
    family: String,
    size_x10: u32,
    bold: bool,
    wrap: bool,
}

impl PartialEq for TextFormatKey {
    fn eq(&self, other: &Self) -> bool {
        self.family == other.family
            && self.size_x10 == other.size_x10
            && self.bold == other.bold
            && self.wrap == other.wrap
    }
}
impl Eq for TextFormatKey {}
impl std::hash::Hash for TextFormatKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.family.hash(state);
        self.size_x10.hash(state);
        self.bold.hash(state);
        self.wrap.hash(state);
    }
}

/// 基于 DXGI flip-model 交换链 + ID2D1DeviceContext 的渲染器。
pub struct Renderer {
    hwnd: HWND,
    dwrite: IDWriteFactory,
    swap_chain: IDXGISwapChain1,
    context: ID2D1DeviceContext,
    rt: ID2D1RenderTarget,
    width: u32,
    height: u32,
    brushes: HashMap<u32, ID2D1SolidColorBrush>,
    formats: HashMap<TextFormatKey, IDWriteTextFormat>,
    default_family: String,
    pub last_draw_us: u128,
    format_id: usize,
    wic: Option<IWICImagingFactory>,
    images: HashMap<String, Option<(ID2D1Bitmap, u32, u32)>>,
}

/// 一次完整创建的设备管线（D3D11 → DXGI 交换链 → D2D 设备上下文 → 目标位图）。
struct DevicePipeline {
    dwrite: IDWriteFactory,
    swap_chain: IDXGISwapChain1,
    context: ID2D1DeviceContext,
    rt: ID2D1RenderTarget,
}

fn create_pipeline(hwnd: HWND, width: u32, height: u32) -> Result<DevicePipeline> {
    unsafe {
        macro_rules! step {
            ($name:expr, $e:expr) => {
                match $e {
                    Ok(value) => value,
                    Err(err) => {
                        eprintln!("[feather-render] step {} failed: {:?} (size {}x{})", $name, err, width, height);
                        return Err(err);
                    }
                }
            };
        }
        let (d3d_device, _ctx) = step!("D3D11CreateDevice", create_d3d_device());
        let dxgi_device: IDXGIDevice = step!("cast IDXGIDevice", d3d_device.cast());
        let adapter = step!("GetAdapter", dxgi_device.GetAdapter());
        let factory2: IDXGIFactory2 = step!("GetParent factory2", adapter.GetParent());

        let device_unk: IUnknown = step!("cast IUnknown", d3d_device.cast());
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: windows::Win32::Foundation::BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: 0,
        };
        let swap_chain = step!(
            "CreateSwapChainForHwnd",
            factory2.CreateSwapChainForHwnd(&device_unk, hwnd, &desc, None, None)
        );

        let d2d_device = step!("D2D1CreateDevice", D2D1CreateDevice(&dxgi_device, None));
        let context = step!(
            "CreateDeviceContext",
            d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        );
        let rt: ID2D1RenderTarget = step!("cast ID2D1RenderTarget", context.cast());
        context.SetDpi(96.0, 96.0);

        let dwrite: IDWriteFactory = step!(
            "DWriteCreateFactory",
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
        );

        // 把交换链后备缓冲绑定为绘制目标
        let surface: IDXGISurface = step!("GetBuffer", swap_chain.GetBuffer(0));
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET
                | windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        let bitmap = step!(
            "CreateBitmapFromDxgiSurface",
            context.CreateBitmapFromDxgiSurface(&surface, Some(&props))
        );
        context.SetTarget(&bitmap);

        Ok(DevicePipeline {
            dwrite,
            swap_chain,
            context,
            rt,
        })
    }
}

impl Renderer {
    pub fn new(hwnd: HWND, width: u32, height: u32, default_family: &str) -> Result<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let pipeline = create_pipeline(hwnd, width, height)?;
        Ok(Self {
            hwnd,
            dwrite: pipeline.dwrite,
            swap_chain: pipeline.swap_chain,
            context: pipeline.context,
            rt: pipeline.rt,
            width,
            height,
            brushes: HashMap::new(),
            formats: HashMap::new(),
            default_family: default_family.to_string(),
            last_draw_us: 0,
            format_id: 0,
            wic: None,
            images: HashMap::new(),
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn default_family(&self) -> &str {
        &self.default_family
    }

    pub fn set_default_family(&mut self, family: &str) {
        self.default_family = family.to_string();
        self.formats.clear();
    }

    /// 把交换链后备缓冲绑定为绘制目标（resize 后调用）。
    fn bind_target(&mut self) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET
                    | windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            let bitmap = self
                .context
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
            self.context.SetTarget(&bitmap);
        }
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        unsafe {
            self.context.SetTarget(None);
            self.swap_chain
                .ResizeBuffers(0, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0))?;
            self.bind_target()?;
        }
        Ok(())
    }

    /// 设备丢失（驱动更新/睡眠唤醒/远程会话切换）后整体重建；
    /// 失败时保留旧管线，下一次 `end()` 会再次尝试。
    pub fn rebuild(&mut self) -> Result<()> {
        let pipeline = create_pipeline(self.hwnd, self.width, self.height)?;
        self.dwrite = pipeline.dwrite;
        self.swap_chain = pipeline.swap_chain;
        self.context = pipeline.context;
        self.rt = pipeline.rt;
        self.brushes.clear();
        self.formats.clear();
        self.images.clear();
        Ok(())
    }

    pub fn begin(&mut self, clear: u32) {
        unsafe {
            self.rt.BeginDraw();
            let c = color(clear);
            self.rt.Clear(Some(&c));
        }
        self.format_id += 1;
    }

    pub fn end(&mut self) -> Result<()> {
        let t0 = std::time::Instant::now();
        let outcome = unsafe {
            let drawn = self.rt.EndDraw(None, None);
            if drawn.is_err() {
                drawn
            } else {
                let params = DXGI_PRESENT_PARAMETERS::default();
                self.swap_chain.Present1(1, DXGI_PRESENT(0), &params).ok()
            }
        };
        self.last_draw_us = t0.elapsed().as_micros();
        if let Err(err) = outcome {
            // 设备丢失时整体重建，下一帧自动恢复，而不是从此冻结在最后一帧。
            let recovered = self.rebuild().is_ok();
            eprintln!("[feather-render] end failed (recovered={recovered}): {err:?}");
            return Err(err);
        }
        Ok(())
    }

    fn brush(&mut self, argb: u32) -> Result<ID2D1SolidColorBrush> {
        if let Some(b) = self.brushes.get(&argb) {
            return Ok(b.clone());
        }
        let b = unsafe { self.rt.CreateSolidColorBrush(&color(argb), None)? };
        self.brushes.insert(argb, b.clone());
        Ok(b)
    }

    pub fn fill_rect(&mut self, rect: D2D_RECT_F, argb: u32) -> Result<()> {
        let brush = self.brush(argb)?;
        unsafe {
            self.rt.FillRectangle(&rect, &brush);
        }
        Ok(())
    }

    pub fn draw_rect(&mut self, rect: D2D_RECT_F, argb: u32, width: f32) -> Result<()> {
        let brush = self.brush(argb)?;
        unsafe {
            self.rt.DrawRectangle(&rect, &brush, width, None);
        }
        Ok(())
    }

    pub fn fill_round_rect(&mut self, rect: D2D_RECT_F, radius: f32, argb: u32) -> Result<()> {
        let brush = self.brush(argb)?;
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.rt.FillRoundedRectangle(&rr, &brush);
        }
        Ok(())
    }

    pub fn draw_round_rect(
        &mut self,
        rect: D2D_RECT_F,
        radius: f32,
        argb: u32,
        width: f32,
    ) -> Result<()> {
        let brush = self.brush(argb)?;
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.rt.DrawRoundedRectangle(&rr, &brush, width, None);
        }
        Ok(())
    }

    pub fn fill_ellipse(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        argb: u32,
    ) -> Result<()> {
        let brush = self.brush(argb)?;
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: rx,
            radiusY: ry,
        };
        unsafe {
            self.rt.FillEllipse(&ellipse, &brush);
        }
        Ok(())
    }

    pub fn draw_ellipse(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        argb: u32,
        width: f32,
    ) -> Result<()> {
        let brush = self.brush(argb)?;
        let ellipse = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: rx,
            radiusY: ry,
        };
        unsafe {
            self.rt.DrawEllipse(&ellipse, &brush, width, None);
        }
        Ok(())
    }

    pub fn draw_line_seg(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, argb: u32, width: f32) -> Result<()> {
        let brush: ID2D1Brush = self.brush(argb)?.cast()?;
        unsafe {
            self.rt.DrawLine(
                D2D_POINT_2F { x: x0, y: y0 },
                D2D_POINT_2F { x: x1, y: y1 },
                &brush,
                width,
                None,
            );
        }
        Ok(())
    }

    pub fn push_clip(&mut self, rect: D2D_RECT_F) {
        unsafe {
            self.rt
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn pop_clip(&mut self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }

    fn text_format(&mut self, family: &str, size: f32, bold: bool, wrap: bool) -> Result<IDWriteTextFormat> {
        let key = TextFormatKey {
            family: family.to_string(),
            size_x10: (size * 10.0).round() as u32,
            bold,
            wrap,
        };
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }
        let weight: DWRITE_FONT_WEIGHT = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let family_h = HSTRING::from(family);
        let format = unsafe {
            self.dwrite.CreateTextFormat(
                &family_h,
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
            self.dwrite
                .CreateTextLayout(&utf16, &format, max_width.max(1.0), max_height.max(size * 2.0))
        }
    }

    /// 绘制一段文本（可带语法着色），返回布局宽度。
    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color_argb: u32,
        spans: &[TextSpan],
        max_width: f32,
    ) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, false, max_width, size * 4.0)?;
        for span in spans {
            if span.len == 0 {
                continue;
            }
            let brush = self.brush(span.color)?;
            let unk: IUnknown = brush.cast()?;
            unsafe {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: span.start,
                    length: span.len,
                };
                let _ = layout.SetDrawingEffect(&unk, range);
            }
        }
        let base = self.brush(color_argb)?;
        let base_brush: ID2D1Brush = base.cast()?;
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                &base_brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let mut metrics = Default::default();
        unsafe {
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    pub fn measure_text(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let family = family.unwrap_or(&self.default_family).to_string();
        let layout = self.layout(text, &family, size, bold, false, 100000.0, size * 4.0)?;
        let mut metrics = Default::default();
        unsafe {
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    /// 绘制自动换行文本，返回占用高度。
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
        let base_brush: ID2D1Brush = brush.cast()?;
        unsafe {
            self.rt.DrawTextLayout(
                D2D_POINT_2F { x, y },
                &layout,
                &base_brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        let mut metrics = Default::default();
        unsafe {
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(metrics.height)
    }

    /// 绘制带样式的富文本（粗体/斜体/删除线/下划线/行内代码），返回高度或宽度。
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

    /// 测量富文本高度（不绘制）。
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

    /// 富文本点命中测试，返回 UTF-16 文本偏移（已计入落在字符后半的情况）。
    #[allow(clippy::too_many_arguments)]
    pub fn hit_test_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        wrap: bool,
        max_width: f32,
        x: f32,
        y: f32,
    ) -> Option<u32> {
        if text.is_empty() {
            return Some(0);
        }
        let layout = self
            .layout(text, family, size, false, wrap, max_width, 100000.0)
            .ok()?;
        let _ = self.apply_rich_runs(&layout, runs, size, family);
        unsafe {
            let mut trailing = BOOL(0);
            let mut inside = BOOL(0);
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            layout
                .HitTestPoint(x, y, &mut trailing, &mut inside, &mut metrics)
                .ok()?;
            let mut pos = metrics.textPosition;
            if trailing.as_bool() {
                pos = pos.saturating_add(metrics.length.max(1));
            }
            let total = text.encode_utf16().count() as u32;
            Some(pos.min(total))
        }
    }

    /// 富文本区域内各行的高亮矩形（局部坐标，相对文本原点）。
    #[allow(clippy::too_many_arguments)]
    pub fn range_rects_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        wrap: bool,
        max_width: f32,
        start: u32,
        len: u32,
    ) -> Vec<D2D_RECT_F> {
        if text.is_empty() || len == 0 {
            return Vec::new();
        }
        let Ok(layout) = self.layout(text, family, size, false, wrap, max_width, 100000.0) else {
            return Vec::new();
        };
        if self.apply_rich_runs(&layout, runs, size, family).is_err() {
            return Vec::new();
        }
        // 预分配缓冲区：DWrite 的区间命中测试必须以实际数组调用，只传 None 时返回 0 条。
        let mut buffer = vec![DWRITE_HIT_TEST_METRICS::default(); 256];
        let mut actual = 0u32;
        unsafe {
            let _ = layout.HitTestTextRange(
                start,
                len,
                0.0,
                0.0,
                Some(&mut buffer),
                &mut actual,
            );
        }
        buffer
            .iter()
            .take(actual as usize)
            .filter(|m| m.width > 0.0 && m.height > 0.0)
            .map(|m| D2D_RECT_F {
                left: m.left,
                top: m.top,
                right: m.left + m.width,
                bottom: m.top + m.height,
            })
            .collect()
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
            let unknown: IUnknown = brush.cast()?;
            unsafe {
                let _ = layout.SetDrawingEffect(&unknown, range);
            }
        }
        Ok(())
    }

    /// 图片原始尺寸（WIC 解码，失败返回 None）。
    pub fn image_size(&mut self, path: &std::path::Path) -> Option<(u32, u32)> {
        let factory = self.wic_factory()?;
        decode_image_size(factory, path)
    }

    /// 在指定矩形内绘制图片。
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
        let Some(factory) = self.wic_factory() else {
            return false;
        };
        let Some(frame) = decode_frame(factory, path) else {
            self.images.insert(key, None);
            return false;
        };
        let mut w = 0u32;
        let mut h = 0u32;
        if unsafe { frame.GetSize(&mut w, &mut h) }.is_err() {
            return false;
        }
        let converted = unsafe {
            let converter = match factory.CreateFormatConverter() {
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
        let bitmap = match unsafe { self.context.CreateBitmapFromWicBitmap(&converted, None) } {
            Ok(bitmap) => bitmap,
            Err(err) => {
                eprintln!("[feather-render] create wic bitmap failed: {err:?}");
                return false;
            }
        };
        let Ok(base): std::result::Result<ID2D1Bitmap, _> = bitmap.cast() else {
            return false;
        };
        unsafe {
            self.rt.DrawBitmap(
                &base,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        self.images.insert(key, Some((base, w, h)));
        true
    }

    fn wic_factory(&mut self) -> Option<&IWICImagingFactory> {
        if self.wic.is_none() {
            unsafe {
                self.wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .ok();
            }
        }
        self.wic.as_ref()
    }

    /// 仅测量换行文本高度。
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
        unsafe {
            layout.GetMetrics(&mut metrics)?;
        }
        Ok(metrics.height)
    }

    /// 枚举系统字体族（仅在字体下拉框展开时调用）。
    pub fn font_families(&self) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let mut collection: Option<IDWriteFontCollection> = None;
            if self
                .dwrite
                .GetSystemFontCollection(&mut collection, false)
                .is_err()
            {
                return out;
            }
            let Some(collection) = collection else {
                return out;
            };
            let count = collection.GetFontFamilyCount();
            for i in 0..count {
                let Ok(family) = collection.GetFontFamily(i) else {
                    continue;
                };
                let Ok(names) = family.GetFamilyNames() else {
                    continue;
                };
                let Ok(len) = names.GetStringLength(0) else {
                    continue;
                };
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                if names.GetString(0, &mut buf).is_ok() {
                    if let Ok(s) = String::from_utf16(&buf[..len as usize]) {
                        out.push(s);
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

fn decode_frame(factory: &IWICImagingFactory, path: &std::path::Path) -> Option<IWICBitmapFrameDecode> {
    let wide: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let decoder: IWICBitmapDecoder = factory
            .CreateDecoderFromFilename(
                windows::core::PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        decoder.GetFrame(0).ok()
    }
}

fn decode_image_size(
    factory: &IWICImagingFactory,
    path: &std::path::Path,
) -> Option<(u32, u32)> {
    let frame = decode_frame(factory, path)?;
    let mut width = 0u32;
    let mut height = 0u32;
    unsafe { frame.GetSize(&mut width, &mut height) }.ok()?;
    Some((width, height))
}

fn create_d3d_device() -> Result<(ID3D11Device, Option<windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext>)> {
    let levels = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let force_warp = std::env::var_os("FEATHER_WARP").is_some();
    let drivers: &[windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE] = if force_warp {
        &[D3D_DRIVER_TYPE_WARP]
    } else {
        &[D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
    };
    for &driver in drivers {
        let mut device: Option<ID3D11Device> = None;
        let mut ctx = None;
        let hr = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                7,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
        };
        if hr.is_ok() {
            if let Some(d) = device {
                return Ok((d, ctx));
            }
        }
    }
    Err(windows::core::Error::from(
        windows::Win32::Foundation::E_FAIL,
    ))
}

pub fn color(argb: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((argb >> 16) & 0xFF) as f32 / 255.0,
        g: ((argb >> 8) & 0xFF) as f32 / 255.0,
        b: (argb & 0xFF) as f32 / 255.0,
        a: ((argb >> 24) & 0xFF) as f32 / 255.0,
    }
}

pub fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

