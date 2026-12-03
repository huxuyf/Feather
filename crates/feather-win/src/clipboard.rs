use windows::core::w;
use windows::Win32::Foundation::{HWND, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

/// 剪贴板中是否含有可粘贴的文本格式（CF_UNICODETEXT）。
/// 不打开剪贴板，可在菜单刷新等高频场景安全调用。
pub fn clipboard_has_text() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() }
}

pub fn clipboard_get_text() -> Option<String> {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            if handle.is_invalid() {
                return None;
            }
            let ptr = GlobalLock(HGLOBAL(handle.0)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
                if len > 64 * 1024 * 1024 {
                    break;
                }
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(handle.0));
            Some(text)
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn clipboard_set_text(text: &str) {
    unsafe {
        let Some(hmem) = alloc_utf16(text) else {
            return;
        };
        if OpenClipboard(HWND::default()).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let _ = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0));
        let _ = CloseClipboard();
    }
}

/// 同时写入纯文本与 HTML（CF_HTML），让粘贴目标保留粗体、代码等富文本样式。
pub fn clipboard_set_html(plain: &str, fragment: &str) {
    const PREFIX: &str = "<html><body>\r\n<!--StartFragment-->";
    const SUFFIX: &str = "<!--EndFragment-->\r\n</body></html>";
    // CF_HTML 头部固定 105 字节（各偏移字段补足 10 位）。
    let start_html = 105usize;
    let start_fragment = start_html + PREFIX.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = start_html + PREFIX.len() + fragment.len() + SUFFIX.len();
    let header = format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
    );
    let doc = format!("{header}{PREFIX}{fragment}{SUFFIX}");
    unsafe {
        let Some(text_mem) = alloc_utf16(plain) else {
            return;
        };
        let Some(html_mem) = alloc_bytes(doc.as_bytes()) else {
            return;
        };
        if OpenClipboard(HWND::default()).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let _ = SetClipboardData(CF_UNICODETEXT, HANDLE(text_mem.0));
        let format = RegisterClipboardFormatW(w!("HTML Format"));
        if format != 0 {
            let _ = SetClipboardData(format, HANDLE(html_mem.0));
        }
        let _ = CloseClipboard();
    }
}

unsafe fn alloc_bytes(bytes: &[u8]) -> Option<HGLOBAL> {
    let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
    let dst = GlobalLock(hmem) as *mut u8;
    if dst.is_null() {
        return None;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    let _ = GlobalUnlock(hmem);
    Some(hmem)
}

unsafe fn alloc_utf16(text: &str) -> Option<HGLOBAL> {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    alloc_bytes(std::slice::from_raw_parts(
        units.as_ptr() as *const u8,
        units.len() * std::mem::size_of::<u16>(),
    ))
}
