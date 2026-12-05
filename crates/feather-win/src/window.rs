use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, SetLayeredWindowAttributes,
    SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA, MessageBoxW, IDYES, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO, MESSAGEBOX_RESULT,
    MESSAGEBOX_STYLE, SW_SHOWNORMAL, WS_EX_LAYERED,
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

/// 系统应用是否处于深色模式（读 `AppsUseLightTheme`；读取失败默认按深色）。
pub fn system_prefers_dark() -> bool {
    unsafe {
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let value = w!("AppsUseLightTheme");
        let mut data: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        );
        if status.is_err() {
            return true;
        }
        data == 0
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
    let _ = shell_open_url_checked(url);
}

/// 用系统默认浏览器打开 URL；返回是否成功交给 ShellExecute。
pub fn shell_open_url_checked(url: &str) -> bool {
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            w!("open"),
            windows::core::PCWSTR(target.as_ptr()),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        result.0 as isize > 32
    }
}

/// 应用 manifest 之外的兜底：把焦点窗口设置为自身。
pub fn focus_window(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
    }
}

pub const APP_TITLE: windows::core::PCWSTR = w!("Feather");

/// 启用/关闭非活动窗口变暗所需的 `WS_EX_LAYERED` 样式，并恢复 100% 不透明。
pub fn set_dim_inactive(hwnd: HWND, enabled: bool) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if enabled {
            if style & (WS_EX_LAYERED.0 as isize) == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            }
            let _ = SetLayeredWindowAttributes(
                hwnd,
                windows::Win32::Foundation::COLORREF(0),
                255,
                LWA_ALPHA,
            );
        } else {
            let _ = SetLayeredWindowAttributes(
                hwnd,
                windows::Win32::Foundation::COLORREF(0),
                255,
                LWA_ALPHA,
            );
            if style & (WS_EX_LAYERED.0 as isize) != 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
            }
        }
    }
}

/// 调整分层窗口整体不透明度（0~255）。未启用分层样式时系统会忽略。
pub fn set_window_alpha(hwnd: HWND, alpha: u8) {
    unsafe {
        let _ = SetLayeredWindowAttributes(
            hwnd,
            windows::Win32::Foundation::COLORREF(0),
            alpha,
            LWA_ALPHA,
        );
    }
}

/// 当前前台窗口是否属于本进程（用于自身对话框豁免变暗）。
pub fn foreground_is_own_process() -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        pid == windows::Win32::System::Threading::GetCurrentProcessId()
    }
}
