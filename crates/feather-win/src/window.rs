use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING,
    MB_OK, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, SW_SHOWNORMAL,
};

/// 进程级 Per-Monitor V2 DPI 感知；失败时由系统决定（不崩）。
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

/// 1809+ 系统深色标题栏；调用失败静默回退。
pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    let value: i32 = if dark { 1 } else { 0 };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

pub enum MsgBoxKind {
    Info,
    Warn,
    Error,
    Question,
}

pub fn message_box(hwnd: HWND, title: &str, text: &str, kind: MsgBoxKind) -> bool {
    let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let m: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let style: MESSAGEBOX_STYLE = match kind {
        MsgBoxKind::Info => MB_OK | MB_ICONINFORMATION,
        MsgBoxKind::Warn => MB_OK | MB_ICONWARNING,
        MsgBoxKind::Error => MB_OK | MB_ICONERROR,
        MsgBoxKind::Question => MB_YESNO | MB_ICONQUESTION,
    };
    let result: MESSAGEBOX_RESULT = unsafe {
        MessageBoxW(
            hwnd,
            windows::core::PCWSTR(m.as_ptr()),
            windows::core::PCWSTR(t.as_ptr()),
            style,
        )
    };
    result == IDYES
}

/// 用系统默认浏览器打开 URL（预览内链接外开）。
pub fn shell_open_url(url: &str) {
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            w!("open"),
            windows::core::PCWSTR(target.as_ptr()),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// 应用 manifest 之外的兜底：把焦点窗口设置为自身。
pub fn focus_window(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
    }
}

pub const APP_TITLE: windows::core::PCWSTR = w!("Feather");
