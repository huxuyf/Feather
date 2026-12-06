use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HWND, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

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

/// 构造 CF_HDROP 数据：DROPFILES 头（20 字节）+ UTF-16 路径列表。
/// 路径以 \0 分隔、列表再以 \0 收尾，fWide = TRUE。
fn dropfiles_blob(paths: &[PathBuf]) -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(&20u32.to_le_bytes()); // pFiles：列表相对文件头的偏移
    blob.extend_from_slice(&[0u8; 8]); // pt（POINT）
    blob.extend_from_slice(&0u32.to_le_bytes()); // fNC
    blob.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for path in paths {
        for unit in path.as_os_str().encode_wide() {
            blob.extend_from_slice(&unit.to_le_bytes());
        }
        blob.extend_from_slice(&0u16.to_le_bytes());
    }
    blob.extend_from_slice(&0u16.to_le_bytes());
    blob
}

/// 把文件对象放进剪贴板（CF_HDROP），可在资源管理器里直接粘贴。
/// 任一文件不存在时不写入；成功返回 true。
pub fn clipboard_set_files(paths: &[PathBuf]) -> bool {
    if paths.is_empty() || paths.iter().any(|path| !path.exists()) {
        return false;
    }
    let blob = dropfiles_blob(paths);
    unsafe {
        let Some(hmem) = alloc_bytes(&blob) else {
            return false;
        };
        if OpenClipboard(HWND::default()).is_err() {
            let _ = GlobalFree(hmem);
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_HDROP, HANDLE(hmem.0)).is_ok();
        let _ = CloseClipboard();
        if !ok {
            // 失败时所有权未转移给系统，需自行释放。
            let _ = GlobalFree(hmem);
        }
        ok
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropfiles_blob_has_wide_header_and_path_list() {
        let paths = vec![PathBuf::from(r"C:\a.txt"), PathBuf::from(r"C:\b c.txt")];
        let blob = dropfiles_blob(&paths);
        // 头：pFiles=20、pt 全 0、fNC=0、fWide=1。
        assert_eq!(&blob[0..4], &20u32.to_le_bytes());
        assert_eq!(&blob[4..12], &[0u8; 8]);
        assert_eq!(&blob[12..16], &0u32.to_le_bytes());
        assert_eq!(&blob[16..20], &1u32.to_le_bytes());
        // 主体：UTF-16 路径，逐个 \0 分隔，最后再补一个 \0。
        let units: Vec<u16> = blob[20..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let expected: Vec<u16> = "C:\\a.txt\0C:\\b c.txt\0\0".encode_utf16().collect();
        assert_eq!(units, expected);
        // 整个缓冲区为偶数字节，GlobalAlloc 拷贝不会越界。
        assert_eq!(blob.len(), 20 + expected.len() * 2);
    }
}
