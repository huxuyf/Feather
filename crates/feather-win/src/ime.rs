use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow,
    ImmSetCompositionWindow, CANDIDATEFORM, COMPOSITIONFORM, CFS_CANDIDATEPOS, CFS_POINT,
    GCS_COMPSTR, GCS_RESULTSTR,
};

/// 把 IME 组合窗口/候选框定位到光标处。
pub fn set_ime_position(hwnd: HWND, x: i32, y: i32, line_height: i32) {
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_invalid() {
            return;
        }
        let form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT { x, y },
            rcArea: RECT {
                left: 0,
                top: y,
                right: 0,
                bottom: y + line_height,
            },
        };
        let _ = ImmSetCompositionWindow(himc, &form);
        let candidate = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_CANDIDATEPOS,
            ptCurrentPos: POINT { x, y: y + line_height },
            rcArea: RECT::default(),
        };
        let _ = ImmSetCandidateWindow(himc, &candidate);
        let _ = ImmReleaseContext(hwnd, himc);
    }
}

/// 读取组合串或上屏结果（gcs 为 GCS_COMPSTR / GCS_RESULTSTR）。
pub fn composition_string(hwnd: HWND, result: bool) -> Option<String> {
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_invalid() {
            return None;
        }
        let flag = if result { GCS_RESULTSTR } else { GCS_COMPSTR };
        let bytes = ImmGetCompositionStringW(himc, flag, None, 0);
        let text = if bytes > 0 {
            let mut buf = vec![0u16; (bytes as usize / 2) + 1];
            let read = ImmGetCompositionStringW(
                himc,
                flag,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                bytes as u32,
            );
            if read > 0 {
                let len = read as usize / 2;
                Some(String::from_utf16_lossy(&buf[..len]))
            } else {
                None
            }
        } else {
            None
        };
        let _ = ImmReleaseContext(hwnd, himc);
        text
    }
}
