#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod nav;
mod paint;
mod preview;
mod preview_formats;
mod types;

use std::path::PathBuf;

use app::{App, ChromeHit};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, EndPaint, GetMonitorInfoW, MonitorFromRect,
    MonitorFromWindow, ScreenToClient, UpdateWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE, VK_A, VK_APPS, VK_C, VK_CONTROL,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F10, VK_HOME, VK_INSERT, VK_MENU, VK_NEXT, VK_PRIOR, VK_SHIFT,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AllowSetForegroundWindow, CreateIconFromResourceEx, CreateWindowExW,
    DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, GetCursorPos, GetWindowRect, HICON, HMENU, HWND_TOP, IDC_ARROW, IDC_SIZEALL,
    IsIconic, IsZoomed, KillTimer, LoadCursorW, MINMAXINFO, MSG, NCCALCSIZE_PARAMS, PostQuitMessage,
    RegisterClassW, SendMessageW, SetTimer, ASFW_ANY, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS, CS_HREDRAW,
    CS_VREDRAW, GWLP_USERDATA, IDC_IBEAM, IDC_SIZEWE, LR_DEFAULTCOLOR, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY,
    WM_GETMINMAXINFO,
    WM_INITMENUPOPUP, WM_DPICHANGED, WM_DISPLAYCHANGE, WM_DROPFILES, WM_ERASEBKGND,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_SYSKEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETFOCUS,
    WM_SETCURSOR, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WM_ACTIVATE, WNDCLASSW,
    WS_MAXIMIZEBOX, WS_OVERLAPPEDWINDOW,
};

/// 从嵌入的 .ico 目录中挑选最贴近目标尺寸的帧（优先不小于目标的帧），
/// 避免使用 LookupIconIdFromDirectoryEx 时把 .ico 文件的 16 字节目录项
/// 误当作 RT_GROUP_ICON 的 14 字节目录项解析，从而选错尺寸导致图标模糊。
unsafe fn load_app_icon(cx: i32, _cy: i32) -> Option<HICON> {
    const ICON_BYTES: &[u8] = include_bytes!("../assets/quill.ico");
    if ICON_BYTES.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ICON_BYTES[4], ICON_BYTES[5]]) as usize;
    let mut best: Option<(i64, usize, usize, i32, i32)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        if base + 16 > ICON_BYTES.len() {
            break;
        }
        let w = if ICON_BYTES[base] == 0 {
            256
        } else {
            ICON_BYTES[base] as i32
        };
        let h = if ICON_BYTES[base + 1] == 0 {
            256
        } else {
            ICON_BYTES[base + 1] as i32
        };
        let len = u32::from_le_bytes([
            ICON_BYTES[base + 8],
            ICON_BYTES[base + 9],
            ICON_BYTES[base + 10],
            ICON_BYTES[base + 11],
        ]) as usize;
        let off = u32::from_le_bytes([
            ICON_BYTES[base + 12],
            ICON_BYTES[base + 13],
            ICON_BYTES[base + 14],
            ICON_BYTES[base + 15],
        ]) as usize;
        if off + len > ICON_BYTES.len() {
            continue;
        }
        let score = if w >= cx {
            (w - cx) as i64 * 2
        } else {
            1000 + (cx - w) as i64
        };
        if best.map(|(s, ..)| score < s).unwrap_or(true) {
            best = Some((score, off, len, w, h));
        }
    }
    let (_, off, len, w, h) = best?;
    CreateIconFromResourceEx(
        &ICON_BYTES[off..off + len],
        true,
        0x0003_0000,
        w,
        h,
        LR_DEFAULTCOLOR,
    )
    .ok()
}

/// 按 DPI 缩放加载大/小图标并应用到窗口，避免系统拉伸导致模糊。
unsafe fn apply_window_icons(hwnd: HWND, scale: f32) {
    let big = (32.0 * scale).round().clamp(16.0, 256.0) as i32;
    let small = (16.0 * scale).round().clamp(16.0, 256.0) as i32;
    if let Some(icon) = load_app_icon(big, big) {
        SendMessageW(hwnd, WM_SETICON, WPARAM(1), LPARAM(icon.0 as isize));
    }
    if let Some(icon) = load_app_icon(small, small) {
        SendMessageW(hwnd, WM_SETICON, WPARAM(0), LPARAM(icon.0 as isize));
    }
}

/// 当前指针在主窗口客户区内的坐标（物理像素，与 WM_MOUSEMOVE 的坐标一致）。
unsafe fn cursor_client_pos(hwnd: HWND) -> Option<(f32, f32)> {
    let mut pt = POINT::default();
    GetCursorPos(&mut pt).ok()?;
    let _ = ScreenToClient(hwnd, &mut pt);
    Some((pt.x as f32, pt.y as f32))
}

// WM_NCHITTEST 结果（windows crate 里这几个常量是 HWND 类型，这里按整数用）。
const HTCLIENT: i32 = 1;
const HTCAPTION: i32 = 2;
/// HTLEFT..HTBOTTOMRIGHT 连续占用 10..=17。
const HTFIRST_RESIZE: i32 = 10;
const HTLAST_RESIZE: i32 = 17;
const HTTOP: i32 = 12;
const HTTOPLEFT: i32 = 13;
const HTTOPRIGHT: i32 = 14;
/// WM_MOUSELEAVE（windows crate 把它放在未启用的 Win32_UI_Controls 特性下，这里按数值用）。
const WM_MOUSELEAVE: u32 = 0x02A3;

/// 标题栏隐藏时的顶部缩放边框：客户区贴到窗口上沿后系统不再把顶边判成
/// HTTOP，这里把客户区顶部一条与侧边框等宽的窄带按缩放边框补回（两角为
/// HTTOPLEFT / HTTOPRIGHT）。点不在这条窄带内时返回 None。
unsafe fn top_border_hit(hwnd: HWND, pt: POINT) -> Option<i32> {
    let mut win = RECT::default();
    let mut cli = RECT::default();
    let mut origin = POINT::default();
    if GetWindowRect(hwnd, &mut win).is_err()
        || GetClientRect(hwnd, &mut cli).is_err()
        || !ClientToScreen(hwnd, &mut origin).as_bool()
    {
        return None;
    }
    let frame = origin.x - win.left;
    if frame <= 0 || pt.y < 0 || pt.y >= frame || pt.x < 0 || pt.x >= cli.right {
        return None;
    }
    let corner = frame * 2;
    Some(if pt.x < corner {
        HTTOPLEFT
    } else if pt.x >= cli.right - corner {
        HTTOPRIGHT
    } else {
        HTTOP
    })
}

/// WM_COPYDATA 的载荷结构（与 Win32 COPYDATASTRUCT 二进制布局一致）。
#[repr(C)]
struct CopyData {
    dw_data: usize,
    cb_data: u32,
    lp_data: *mut core::ffi::c_void,
}

/// 创建单实例互斥量；返回 (句柄, 是否已有实例)。
unsafe fn acquire_single_instance() -> (Option<HANDLE>, bool) {
    let name = w!("Local\\Feather.SingleInstance");
    match CreateMutexW(None, false, name) {
        Ok(handle) => (Some(handle), GetLastError() == ERROR_ALREADY_EXISTS),
        Err(_) => (None, false),
    }
}

/// 把打开文件/设置请求转发给已有主窗口。
fn try_forward_to_existing(
    files: &[PathBuf],
    open_settings: bool,
    page: Option<&str>,
) -> bool {
    let payload = serde_json::json!({
        "files": files.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "settings": open_settings,
        "page": page,
    })
    .to_string();
    let data = payload.as_bytes();
    let cds = CopyData {
        dw_data: 1,
        cb_data: data.len() as u32,
        lp_data: data.as_ptr() as *mut core::ffi::c_void,
    };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    // 窗口可能已创建但 App 尚未挂到 GWLP_USERDATA 上，此时 DefWindowProc
    // 会丢弃 WM_COPYDATA 并返回 0，因此按返回值重试，直到真正被处理。
    for _ in 0..120 {
        if let Ok(found) = unsafe { FindWindowW(w!("FeatherWindowClass"), PCWSTR::null()) } {
            if !found.is_invalid() {
                let result = unsafe {
                    SendMessageW(
                        found,
                        WM_COPYDATA,
                        WPARAM(0),
                        LPARAM(&cds as *const CopyData as isize),
                    )
                };
                if result.0 != 0 {
                    return true;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// 绿色软件前提：exe 所在目录必须可写。不可写时明确报错并退出，绝不回退到系统目录。
fn ensure_exe_dir_writable() -> bool {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    let probe = dir.join(".feather-write-test");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(err) => {
            let text = format!(
                "Feather 需要向所在目录写入数据，但该目录不可写：\n{}\n\n{}\n\n请将 Feather 解压或移动到可写目录后再运行。",
                dir.display(),
                err
            );
            feather_win::window::message_box(
                HWND::default(),
                "Feather 无法启动",
                &text,
                feather_win::window::MsgBoxKind::Error,
            );
            false
        }
    }
}

/// 读取上次关闭时记住的窗口位置；仅在开启记忆、记录完整且仍在某个显示器上时返回。
/// 显示器拔掉后旧位置失效，自动回退到默认尺寸逻辑。
fn load_saved_window_placement() -> Option<(i32, i32, i32, i32, bool)> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join("settings.jsonc");
    let text = std::fs::read_to_string(&path).ok()?;
    let settings = feather_core::Settings::from_str(&text);
    if !settings.window.remember {
        return None;
    }
    let w = settings.window;
    if w.width < 400 || w.height < 300 {
        return None;
    }
    let rect = RECT {
        left: w.x,
        top: w.y,
        right: w.x.saturating_add(w.width),
        bottom: w.y.saturating_add(w.height),
    };
    unsafe {
        if MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_invalid() {
            return None;
        }
    }
    Some((w.x, w.y, w.width, w.height, w.maximized))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("Feather {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let bench = args.iter().any(|a| a == "--bench");
    let settings_page = args
        .iter()
        .find_map(|a| a.strip_prefix("--settings-page=").map(|s| s.to_string()))
        .or_else(|| {
            args.iter()
                .position(|a| a == "--settings-page")
                .and_then(|i| args.get(i + 1).cloned())
        });
    let open_settings = args.iter().any(|a| a == "--settings") || settings_page.is_some();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut skip_next = false;
    for arg in &args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--settings-page" {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        files.push(PathBuf::from(arg));
    }

    feather_win::enable_dpi_awareness();
    // 单实例：已有主窗口时把文件/设置请求转发过去，不再创建第二个窗口。
    let (single_instance, already_running) = if bench {
        (None, false)
    } else {
        unsafe { acquire_single_instance() }
    };
    if already_running {
        if try_forward_to_existing(&files, open_settings, settings_page.as_deref()) {
            return;
        }
        // 等待后仍没有可用主窗口（例如旧进程已卡死）：继续创建新窗口，
        // 保证“没有窗口打开时仍能启动”。
    }
    let _single_instance = single_instance;

    if !ensure_exe_dir_writable() {
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    unsafe {
        let hinstance: HINSTANCE = match GetModuleHandleW(None) {
            Ok(h) => h.into(),
            Err(_) => return,
        };
        let class_name = w!("FeatherWindowClass");
        let icon = load_app_icon(32, 32);
        let wc = WNDCLASSW {
            // CS_DBLCLKS：注册后系统才会投递 WM_LBUTTONDBLCLK，双击/三击判定依赖它。
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: icon.unwrap_or_default(),
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_IBEAM).unwrap_or_default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
        };
        RegisterClassW(&wc);

        // 窗口位置记忆：有完整且仍在屏幕内的记录时直接恢复，否则按工作区百分比计算。
        let placement = load_saved_window_placement();
        let (win_x, win_y, win_w, win_h) = match placement {
            Some((x, y, w, h, _)) => (x, y, w, h),
            None => {
                let mut work = RECT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
                    windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
                    0,
                    Some(&mut work as *mut RECT as *mut core::ffi::c_void),
                    Default::default(),
                );
                let work_w = (work.right - work.left).max(800);
                let work_h = (work.bottom - work.top).max(500);
                let ww = ((work_w as f32 * 0.9) as i32).min(1280).max(720);
                let wh = ((work_h as f32 * 0.85) as i32).min(860).max(480);
                (work.left + ((work_w - ww) / 2).max(0), work.top + ((work_h - wh) / 3).max(0), ww, wh)
            }
        };
        let hwnd = match CreateWindowExW(
            Default::default(),
            class_name,
            w!("Feather"),
            WS_OVERLAPPEDWINDOW,
            win_x,
            win_y,
            win_w,
            win_h,
            HWND::default(),
            windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
            hinstance,
            None,
        ) {
            Ok(h) => h,
            Err(_) => return,
        };
        // 按当前 DPI 加载对应尺寸的图标，避免系统拉伸导致模糊
        apply_window_icons(hwnd, feather_win::dpi_scale(hwnd));

        // 仅默认尺寸路径需要适配工作区；恢复的位置已通过显示器校验。
        if placement.is_none() {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let work = info.rcWork;
                let avail_w = (work.right - work.left).max(640);
                let avail_h = (work.bottom - work.top).max(480);
                let ww = ((avail_w as f32 * 0.92) as i32).min(1400).max(720);
                let wh = ((avail_h as f32 * 0.88) as i32).min(900).max(480);
                let x = work.left + ((avail_w - ww) / 2).max(0);
                let y = work.top + ((avail_h - wh) / 2).max(0);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    x,
                    y,
                    ww,
                    wh,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }

        let mut rect = RECT::default();
        let _ = GetClientRect(hwnd, &mut rect);
        let width = (rect.right - rect.left).max(200) as u32;
        let height = (rect.bottom - rect.top).max(120) as u32;

        let app = Box::new(App::new(
            hwnd,
            width,
            height,
            files,
            bench,
            open_settings,
            settings_page,
        ));
        let raw = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        // App 挂到窗口后再触发一次非客户区重算：App::new 里那次时尚未挂上，
        // WM_NCCALCSIZE 交不到「标题栏隐藏」的处理，启动后会残留系统标题栏区域。
        (*raw).apply_window_frame();

        DragAcceptFiles(hwnd, true);
        let maximized = placement.map(|p| p.4).unwrap_or(false);
        let _ = ShowWindow(hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if !ptr.is_null() {
        let app = &mut *ptr;
        if let Some(result) = handle(app, hwnd, msg, wparam, lparam) {
            return result;
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn handle(
    app: &mut App,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    match msg {
        WM_PAINT => {
            let mut ps = Default::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            app.paint();
            let _ = EndPaint(hwnd, &ps);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_SETCURSOR => {
            // 只在命中客户区时接管光标；标题栏等非客户区交给 DefWindowProc。
            if (lparam.0 & 0xFFFF) as i32 == HTCLIENT {
                let cursor = if app.text_drag.active {
                    // 选中文本拖动中：把 I 形光标换成移动光标。
                    IDC_SIZEALL
                } else if cursor_client_pos(hwnd)
                    .is_some_and(|(x, y)| !matches!(app.chrome_hit(x, y), ChromeHit::None))
                {
                    // 标签栏 / 自绘菜单条是控件区：用箭头，不用窗口类的 I 形光标。
                    IDC_ARROW
                } else if cursor_client_pos(hwnd).is_some_and(|(x, y)| app.nav_resize_hit(x, y)) {
                    // 窗格分隔线：水平调整光标。
                    IDC_SIZEWE
                } else if cursor_client_pos(hwnd).is_some_and(|(x, y)| app.nav_pane_hit(x, y)) {
                    // 导航窗格是控件区：同样用箭头。
                    IDC_ARROW
                } else {
                    return None;
                };
                let cur = LoadCursorW(HINSTANCE::default(), cursor).unwrap_or_default();
                let _ = SetCursor(cur);
                Some(LRESULT(1))
            } else {
                None
            }
        }
        WM_NCCALCSIZE => {
            // 标题栏隐藏：把客户区顶边提到窗口上沿，标题栏让位给标签栏。左/右/底
            // 仍走系统默认（不可见的缩放边框留在可见轮廓之外，不占客户区）。
            // 最大化时窗口比显示器工作区大一圈（标题栏与边框都落在屏幕外），顶边
            // 要收回工作区上沿，否则标签栏顶部被裁掉。
            if wparam.0 != 0 && app.title_bar_hidden() {
                // 先记下窗口上沿，再让系统算默认框架（引用须在 DefWindowProc 之后重建）。
                let original_top = (*(lparam.0 as *const NCCALCSIZE_PARAMS)).rgrc[0].top;
                let result = DefWindowProcW(hwnd, msg, wparam, lparam);
                let rc = &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                rc.top = original_top;
                if IsZoomed(hwnd).as_bool() {
                    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                    let mut info = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(monitor, &mut info).as_bool() {
                        rc.top = rc.top.max(info.rcWork.top);
                    }
                }
                return Some(result);
            }
            None
        }
        WM_NCHITTEST => {
            // lParam 是屏幕坐标（物理像素）；换成客户区坐标，与 WM_MOUSEMOVE 一致。
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let (x, y) = (pt.x as f32, pt.y as f32);
            let hidden = app.title_bar_hidden();
            let zoomed = IsZoomed(hwnd).as_bool();
            // 标题栏隐藏且未最大化：补回顶部缩放边框（最大化时窗口顶边在屏幕外）。
            if hidden && !zoomed {
                if let Some(hit) = top_border_hit(hwnd, pt) {
                    return Some(LRESULT(hit as isize));
                }
            }
            // 标签栏空白处按标题栏处理：可拖动窗口、双击最大化/还原、右键系统菜单。
            let mut blank_caption = || matches!(app.chrome_hit(x, y), ChromeHit::Blank);
            let hit = DefWindowProcW(hwnd, msg, wparam, lparam).0 as i32;
            let hit = if hidden {
                // 样式里保留着 WS_CAPTION（阴影/圆角/贴边分屏挂在它上面），系统会按
                // 样式把顶部一带判成 HTCAPTION、HTCLOSE 等；这一带现在是客户区，
                // 按自绘区域重新判定。缩放边框的命中原样保留（最大化时都在屏幕外）。
                match hit {
                    HTFIRST_RESIZE..=HTLAST_RESIZE if zoomed => HTCLIENT,
                    HTFIRST_RESIZE..=HTLAST_RESIZE => hit,
                    // 窗口外等无效命中（HTNOWHERE / HTTRANSPARENT / HTERROR）原样返回。
                    ..=0 => hit,
                    _ if blank_caption() => HTCAPTION,
                    _ => HTCLIENT,
                }
            } else if hit == HTCLIENT && blank_caption() {
                HTCAPTION
            } else {
                hit
            };
            Some(LRESULT(hit as isize))
        }
        WM_NCMOUSEMOVE => {
            // 指针移到标题栏或标签栏空白处（按标题栏处理）后不再有 WM_MOUSEMOVE，
            // 在这里清掉悬停高亮。
            app.clear_chrome_hover();
            None
        }
        WM_MOUSELEAVE => {
            app.mouse_in_window = false;
            app.clear_chrome_hover();
            app.nav_clear_hover();
            Some(LRESULT(0))
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                app.on_resize(w, h);
            }
            Some(LRESULT(0))
        }
        WM_DPICHANGED => {
            let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
            app.on_dpi_changed(dpi);
            apply_window_icons(hwnd, dpi as f32 / 96.0);
            let rect = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            Some(LRESULT(0))
        }
        WM_KEYDOWN => {
            let vk = windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(wparam.0 as u16);
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            app.on_keydown(vk, shift, ctrl, alt);
            Some(LRESULT(0))
        }
        WM_SYSKEYDOWN => {
            let vk = windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(wparam.0 as u16);
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(
                windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32,
            ) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            if app.on_sys_keydown(vk, shift, ctrl, alt) {
                Some(LRESULT(0))
            } else {
                None
            }
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                app.on_char(ch);
            }
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            if !app.mouse_in_window {
                // 登记离开追踪：指针移出客户区后清掉标签栏/菜单条的悬停高亮。
                app.mouse_in_window = true;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut track);
            }
            app.on_mouse_move(x, y);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
            app.on_lbutton_down(x, y, shift, false);
            Some(LRESULT(0))
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
            app.on_lbutton_down(x, y, shift, true);
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            app.on_mouse_up(x, y);
            Some(LRESULT(0))
        }
        WM_MBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            app.on_tab_aux_click(x, y);
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            app.on_rbutton_up(x, y, shift);
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(
                windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32,
            ) < 0;
            app.on_wheel(delta, pt.x as f32, pt.y as f32, shift, ctrl);
            Some(LRESULT(0))
        }
        WM_TIMER => {
            app.on_timer(wparam.0);
            Some(LRESULT(0))
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) != 0;
            app.on_window_activate(active);
            Some(LRESULT(0))
        }
        WM_SETFOCUS => {
            app.on_focus(true);
            Some(LRESULT(0))
        }
        WM_KILLFOCUS => {
            app.on_focus(false);
            Some(LRESULT(0))
        }
        WM_IME_STARTCOMPOSITION => {
            app.update_ime_position();
            Some(LRESULT(0))
        }
        WM_IME_COMPOSITION => {
            app.handle_ime_composition(lparam);
            Some(LRESULT(0))
        }
        WM_IME_ENDCOMPOSITION => {
            app.ime_composition = None;
            Some(LRESULT(0))
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            app.command(id);
            Some(LRESULT(0))
        }
        WM_INITMENUPOPUP => {
            // 菜单弹出前按当前状态刷新置灰（wParam 为弹出菜单句柄）。
            // 返回 None 交给 DefWindowProc 继续默认处理。
            app.update_menu_enable_states(HMENU(wparam.0 as *mut _));
            None
        }
        WM_COPYDATA => {
            let cds = &*(lparam.0 as *const CopyData);
            if !cds.lp_data.is_null() && cds.cb_data > 0 {
                let bytes = std::slice::from_raw_parts(
                    cds.lp_data as *const u8,
                    cds.cb_data as usize,
                );
                if let Ok(text) = std::str::from_utf8(bytes) {
                    app.handle_external_request(text);
                }
            }
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
            Some(LRESULT(1))
        }
        WM_CLOSE => {
            app.request_exit();
            Some(LRESULT(0))
        }
        WM_DISPLAYCHANGE => {
            // 显示器拔掉/分辨率变化后，把可能落到屏幕外的窗口移回可见区域。
            app.ensure_window_visible();
            None
        }
        WM_SETTINGCHANGE => {
            // 系统主题深浅色变化：跟随系统开启时自动切换 light/dark。
            app.on_system_setting_change();
            None
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            Some(LRESULT(0))
        }
        WM_DROPFILES => {
            // WM_DROPFILES 的 HDROP 句柄在 wParam，lParam 恒为 0
            let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                let path = PathBuf::from(path);
                if path.is_file() {
                    app.open_path(path);
                }
            }
            DragFinish(hdrop);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

#[allow(dead_code)]
fn destroy(hwnd: HWND) {
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// 独立预览窗口：原生 Direct2D 绘制 Markdown，支持滚动与导出。
/// 拖选自动滚动定时器 ID（仅用于预览窗口自身）。
const PREVIEW_SCROLL_TIMER: usize = 1;

pub fn create_preview_window(app: &mut App) -> Option<HWND> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class_name = w!("FeatherPreviewWindowClass");
        let bg = app.theme.bg;
        let color = COLORREF((bg & 0xFFFF) | (((bg >> 16) & 0xFF) << 16));
        let wc = WNDCLASSW {
            // CS_DBLCLKS：双击选词/三击选整块依赖系统投递 WM_LBUTTONDBLCLK。
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(preview_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: load_app_icon(32, 32).unwrap_or_default(),
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_IBEAM).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(color),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
        };
        RegisterClassW(&wc);

        let scale = feather_win::dpi_scale(app.hwnd).max(1.0);
        let width = (900.0 * scale).round() as i32;
        let height = (760.0 * scale).round() as i32;
        let mut main_rect = RECT::default();
        let _ = GetWindowRect(app.hwnd, &mut main_rect);
        let x = (main_rect.left + (main_rect.right - main_rect.left - width) / 2).max(0);
        let y = (main_rect.top + (main_rect.bottom - main_rect.top - height) / 2).max(0);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("预览"),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            width,
            height,
            app.hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
            hinstance,
            None,
        )
        .ok()?;
        apply_window_icons(hwnd, scale);
        feather_win::set_dark_title_bar(hwnd, app.theme.name != "light");

        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let cw = (rc.right).max(200) as u32;
        let ch = (rc.bottom).max(120) as u32;
        let renderer = match feather_render::Renderer::new(hwnd, cw, ch, &app.settings.font.family) {
            Ok(renderer) => renderer,
            Err(_) => {
                let _ = DestroyWindow(hwnd);
                app.toast("预览窗口渲染器初始化失败");
                return None;
            }
        };

        app.preview_hwnd = hwnd;
        app.preview_scale = scale;
        app.preview_renderer = Some(renderer);
        app.preview = Some(preview::PreviewWindow {
            hwnd,
            bound_tab: app.active,
            blocks: Vec::new(),
            heights: Vec::new(),
            heights_width: 0.0,
            heights_offsets: Vec::new(),
            heights_font: 0.0,
            heights_scale: 0.0,
            content_h: 0.0,
            scroll_y: 0.0,
            needs_refresh: true,
            sel_anchor: None,
            sel_focus: None,
            dragging: false,
            scrollbar_drag: false,
            scrollbar_grab: 0.0,
            code_spans: Vec::new(),
            task_hits: Vec::new(),
            link_hits: Vec::new(),
            drag_x: 0.0,
            drag_y: 0.0,
            last_click: None,
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as *mut App as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        Some(hwnd)
    }
}

unsafe extern "system" fn preview_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if !ptr.is_null() {
        let app = &mut *ptr;
        match msg {
            WM_PAINT => {
                let mut ps = Default::default();
                let _hdc = BeginPaint(hwnd, &mut ps);
                app.paint_preview_window();
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    app.on_preview_resize(w, h);
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                app.on_preview_dpi(dpi);
                let rect = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let ctrl = GetKeyState(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32,
                ) < 0;
                if ctrl {
                    // Ctrl+滚轮：缩放预览（与设置面板的倍率共用）。
                    let step = if delta > 0 {
                        0.1
                    } else if delta < 0 {
                        -0.1
                    } else {
                        0.0
                    };
                    if step != 0.0 {
                        app.preview_zoom_step(step);
                    }
                } else {
                    app.on_preview_wheel(delta);
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let dblclk = msg == WM_LBUTTONDBLCLK;
                windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                app.preview_mouse_down(x, y, shift, ctrl, dblclk);
                // 拖选期间用 80ms 定时器维持出界自动滚动（指针停住也能滚）。
                if app
                    .preview
                    .as_ref()
                    .map(|win| win.dragging)
                    .unwrap_or(false)
                {
                    let _ = SetTimer(hwnd, PREVIEW_SCROLL_TIMER, 80, None);
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                app.preview_mouse_move(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = KillTimer(hwnd, PREVIEW_SCROLL_TIMER);
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                app.preview_mouse_up();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                // Alt+Tab / 弹窗等抢走捕获时结束拖选，避免"没按键也在选"。
                let _ = KillTimer(hwnd, PREVIEW_SCROLL_TIMER);
                app.preview_mouse_up();
                return LRESULT(0);
            }
            WM_TIMER => {
                if wparam.0 == PREVIEW_SCROLL_TIMER {
                    app.preview_drag_autoscroll();
                    return LRESULT(0);
                }
            }
            WM_RBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                app.show_preview_context_menu(x, y);
                return LRESULT(0);
            }
            WM_CONTEXTMENU => {
                // 键盘（Shift+F10 / 菜单键）传入 (-1,-1)，其余为屏幕坐标。
                let sx = lparam.0 as i16 as i32;
                let sy = (lparam.0 >> 16) as i16 as i32;
                if sx == -1 && sy == -1 {
                    app.show_preview_context_menu_keyboard();
                } else {
                    let mut pt = POINT { x: sx, y: sy };
                    let _ = ScreenToClient(hwnd, &mut pt);
                    app.show_preview_context_menu(pt.x, pt.y);
                }
                return LRESULT(0);
            }
            WM_COMMAND => {
                app.run_preview_command((wparam.0 & 0xFFFF) as u16);
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let key = wparam.0 as u16;
                let ctrl = GetKeyState(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32,
                ) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                if ctrl && key == VK_A.0 {
                    app.preview_select_all();
                } else if ctrl && (key == VK_C.0 || key == VK_INSERT.0) {
                    app.copy_preview_selection();
                } else if key == VK_APPS.0 || (shift && key == VK_F10.0) {
                    app.show_preview_context_menu_keyboard();
                } else if key == VK_UP.0 {
                    app.preview_scroll_lines(-1.0);
                } else if key == VK_DOWN.0 {
                    app.preview_scroll_lines(1.0);
                } else if key == VK_PRIOR.0 {
                    app.preview_scroll_page(false);
                } else if key == VK_NEXT.0 {
                    app.preview_scroll_page(true);
                } else if key == VK_HOME.0 {
                    app.preview_scroll_edge(false);
                } else if key == VK_END.0 {
                    app.preview_scroll_edge(true);
                } else if key == VK_SPACE.0 {
                    app.preview_scroll_page(!shift);
                } else if key == VK_ESCAPE.0 {
                    app.close_preview();
                }
                return LRESULT(0);
            }
            WM_CHAR => return LRESULT(0),
            WM_CLOSE => {
                app.close_preview();
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, PREVIEW_SCROLL_TIMER);
                app.on_preview_closed();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// 设置窗口客户区宽度：侧栏 164 + 左间距 20 + 内容 600 + 右间距 20。
/// 与 `App::settings_geometry` 中的布局常量保持一致，内容列刚好取到 600 的上限。
const SETTINGS_CLIENT_WIDTH: f32 = 804.0;

/// 设置窗口样式：去掉最大化按钮，保留可调整高度的厚边框。
fn settings_window_style() -> WINDOW_STYLE {
    WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 & !WS_MAXIMIZEBOX.0)
}

/// 客户区宽度换算为窗口宽度（含边框）；设置窗口宽度固定为此值。
fn settings_window_width(scale: f32) -> i32 {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: (SETTINGS_CLIENT_WIDTH * scale).round() as i32,
        bottom: 100,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rc, settings_window_style(), false, WINDOW_EX_STYLE(0));
    }
    rc.right - rc.left
}

/// 按当前 DPI 调整设置窗口宽度（保持窗口中心与高度不变）。
fn fit_settings_width(hwnd: HWND, scale: f32) {
    unsafe {
        let target = settings_window_width(scale.max(1.0));
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return;
        }
        let width = wr.right - wr.left;
        let height = wr.bottom - wr.top;
        if width == target {
            return;
        }
        let cx = (wr.left + wr.right) / 2;
        let cy = (wr.top + wr.bottom) / 2;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOP,
            cx - target / 2,
            cy - height / 2,
            target,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 独立设置窗口：拥有自己的窗口类与渲染器，悬浮在主窗口之上。
pub fn create_settings_window(app: &mut App) -> Option<HWND> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class_name = w!("FeatherSettingsWindowClass");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: load_app_icon(32, 32).unwrap_or_default(),
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
        };
        RegisterClassW(&wc);

        let scale = feather_win::dpi_scale(app.hwnd).max(1.0);
        let style = settings_window_style();
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: (SETTINGS_CLIENT_WIDTH * scale).round() as i32,
            bottom: (720.0 * scale).round() as i32,
        };
        let _ = AdjustWindowRectEx(&mut frame, style, false, WINDOW_EX_STYLE(0));
        let width = frame.right - frame.left;
        let height = frame.bottom - frame.top;
        let mut main_rect = RECT::default();
        let _ = GetWindowRect(app.hwnd, &mut main_rect);
        let x = (main_rect.left + (main_rect.right - main_rect.left - width) / 2).max(0);
        let y = (main_rect.top + (main_rect.bottom - main_rect.top - height) / 2).max(0);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Feather 设置"),
            style,
            x,
            y,
            width,
            height,
            app.hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
            hinstance,
            None,
        )
        .ok()?;
        apply_window_icons(hwnd, scale);

        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let cw = (rc.right - rc.left).max(320) as u32;
        let ch = (rc.bottom - rc.top).max(240) as u32;
        let renderer = match feather_render::Renderer::new(hwnd, cw, ch, &app.settings.font.family)
        {
            Ok(renderer) => renderer,
            Err(_) => {
                let _ = DestroyWindow(hwnd);
                return None;
            }
        };
        app.settings_renderer = Some(renderer);
        app.settings_hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as *mut App as isize);
        feather_win::set_dark_title_bar(hwnd, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        // 窗口显示后 DPI 才稳定：按实际 DPI 校正一次宽度。
        fit_settings_width(hwnd, feather_win::dpi_scale(hwnd));
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        Some(hwnd)
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if !ptr.is_null() {
        let app = &mut *ptr;
        match msg {
            WM_PAINT => {
                let mut ps = Default::default();
                let _hdc = BeginPaint(hwnd, &mut ps);
                app.paint_settings_window();
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_GETMINMAXINFO => {
                // 宽度锁定为内容适配宽度；高度仍可拖动。
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                let _ = DefWindowProcW(hwnd, msg, wparam, lparam);
                let fixed = settings_window_width(feather_win::dpi_scale(hwnd).max(1.0));
                mmi.ptMinTrackSize.x = fixed;
                mmi.ptMaxTrackSize.x = fixed;
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xFFFF) as u32;
                app.on_dpi_changed(dpi);
                fit_settings_width(hwnd, dpi as f32 / 96.0);
                return LRESULT(0);
            }
            WM_SIZE => {
                let w = (lparam.0 & 0xFFFF) as u32;
                let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                if w > 0 && h > 0 {
                    app.on_settings_resize(w, h);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let vk = windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(wparam.0 as u16);
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let ctrl =
                    GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL.0 as i32)
                        < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                app.on_settings_keydown(vk, shift, ctrl, alt);
                return LRESULT(0);
            }
            WM_CHAR => return LRESULT(0),
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                app.on_settings_mouse_move(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                app.on_settings_mouse_down(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                app.on_settings_mouse_up();
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                app.on_settings_wheel(delta);
                return LRESULT(0);
            }
            WM_CLOSE => {
                app.close_settings();
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

