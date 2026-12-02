//! 剪贴板图片：读取位图并保存为 PNG（WIC 编码，无需第三方依赖）。

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateDIBitmap, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, CBM_INIT,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    IWICBitmapFrameEncode, IWICImagingFactory, CLSID_WICImagingFactory, GUID_ContainerFormatPng,
    WICBitmapEncoderNoCache, WICBitmapIgnoreAlpha,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::System::Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

use windows::core::w;

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

/// 剪贴板中是否有可用的图片（PNG 或位图）。
pub fn clipboard_has_image() -> bool {
    unsafe {
        IsClipboardFormatAvailable(CF_DIB).is_ok()
            || IsClipboardFormatAvailable(CF_DIBV5).is_ok()
            || {
                let fmt = RegisterClipboardFormatW(w!("PNG"));
                fmt != 0 && IsClipboardFormatAvailable(fmt).is_ok()
            }
    }
}

/// 把剪贴板中的图片保存为 PNG。成功返回 `true`。
pub fn clipboard_image_to_png(path: &Path) -> bool {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let result = write_clipboard_image(path);
        let _ = CloseClipboard();
        result
    }
}

unsafe fn write_clipboard_image(path: &Path) -> bool {
    // 许多应用（浏览器、截图工具）会直接提供 PNG 字节，优先使用。
    let png_format = RegisterClipboardFormatW(w!("PNG"));
    if png_format != 0 {
        if let Ok(handle) = GetClipboardData(png_format) {
            if !handle.is_invalid() {
                if let Some(bytes) = global_bytes(HGLOBAL(handle.0)) {
                    if std::fs::write(path, &bytes).is_ok() {
                        return true;
                    }
                }
            }
        }
    }

    for format in [CF_DIB, CF_DIBV5] {
        if let Some(hbitmap) = dib_to_bitmap(format) {
            let ok = encode_png(hbitmap, path);
            let _ = DeleteObject(hbitmap);
            if ok {
                return true;
            }
        }
    }
    false
}

unsafe fn global_bytes(handle: HGLOBAL) -> Option<Vec<u8>> {
    let size = GlobalSize(handle);
    if size == 0 {
        return None;
    }
    let ptr = GlobalLock(handle) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(handle);
    Some(bytes)
}

/// `CF_DIB` / `CF_DIBV5` → HBITMAP（GDI 负责解析调色板与位深）。
unsafe fn dib_to_bitmap(format: u32) -> Option<HBITMAP> {
    let handle = GetClipboardData(format).ok()?;
    if handle.is_invalid() {
        return None;
    }
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let base = GlobalLock(hglobal) as *const u8;
    if base.is_null() {
        return None;
    }
    let header = base as *const BITMAPINFOHEADER;
    let header_size = (*header).biSize as usize;
    let bpp = (*header).biBitCount as usize;
    let clr_used = (*header).biClrUsed as usize;
    let compression = (*header).biCompression;
    let palette_entries = if bpp <= 8 {
        if clr_used > 0 {
            clr_used
        } else {
            1usize << bpp
        }
    } else if compression == 3 {
        // BI_BITFIELDS：三个 4 字节掩码
        3
    } else {
        0
    };
    let bits_offset = header_size + palette_entries * 4;
    if header_size < 40 || bits_offset >= size {
        let _ = GlobalUnlock(hglobal);
        return None;
    }
    let bits = base.add(bits_offset) as *const core::ffi::c_void;
    let bmi = base as *const BITMAPINFO;
    let hdc = GetDC(HWND::default());
    let bitmap = CreateDIBitmap(
        hdc,
        Some(header),
        CBM_INIT as u32,
        Some(bits),
        Some(bmi),
        DIB_RGB_COLORS,
    );
    let _ = ReleaseDC(HWND::default(), hdc);
    let _ = GlobalUnlock(hglobal);
    if bitmap.is_invalid() {
        None
    } else {
        Some(bitmap)
    }
}

unsafe fn encode_png(bitmap: HBITMAP, path: &Path) -> bool {
    let factory: IWICImagingFactory =
        match CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
            Ok(factory) => factory,
            Err(_) => return false,
        };
    let source = match factory.CreateBitmapFromHBITMAP(bitmap, None, WICBitmapIgnoreAlpha) {
        Ok(source) => source,
        Err(_) => return false,
    };
    let stream = match factory.CreateStream() {
        Ok(stream) => stream,
        Err(_) => return false,
    };
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // GENERIC_WRITE
    if stream
        .InitializeFromFilename(PCWSTR(wide.as_ptr()), 0x4000_0000)
        .is_err()
    {
        return false;
    }
    let encoder = match factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) {
        Ok(encoder) => encoder,
        Err(_) => return false,
    };
    let istream: IStream = match stream.cast() {
        Ok(stream) => stream,
        Err(_) => return false,
    };
    if encoder.Initialize(&istream, WICBitmapEncoderNoCache).is_err() {
        return false;
    }
    let mut frame: Option<IWICBitmapFrameEncode> = None;
    let mut properties: Option<IPropertyBag2> = None;
    if encoder.CreateNewFrame(&mut frame, &mut properties).is_err() {
        return false;
    }
    let Some(frame) = frame else {
        return false;
    };
    if frame.Initialize(None::<&IPropertyBag2>).is_err() {
        return false;
    }
    if frame.WriteSource(&source, std::ptr::null()).is_err() {
        return false;
    }
    if frame.Commit().is_err() {
        return false;
    }
    encoder.Commit().is_ok()
}
