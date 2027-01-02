use std::path::{Path, PathBuf};

use feather_md::{Align, BlockKind, InlineRun, MdBlock, TableData};
use feather_render::renderer::rect;
use feather_render::{Renderer, RichRun, Theme, WicCanvas};
use feather_syntax::{HighlightSpan, Style};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{ClientToScreen, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetClientRect, SetForegroundWindow,
    SetWindowTextW, TrackPopupMenu, MF_ENABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

use crate::app::{wide, App};

/// 预览窗口中的文本位置（块索引 + 块内 UTF-16 偏移）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewCaret {
    pub block: usize,
    pub offset: u32,
}

impl PartialOrd for PreviewCaret {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some((self.block, self.offset).cmp(&(other.block, other.offset)))
    }
}

/// 预览窗口右键菜单命令。
const PREVIEW_CMD_COPY: u16 = 0xE100;
const PREVIEW_CMD_EXPORT_PNG: u16 = 0xE101;
const PREVIEW_CMD_EXPORT_HTML: u16 = 0xE102;
const PREVIEW_CMD_COPY_WORD: u16 = 0xE103;
const PREVIEW_CMD_SELECT_ALL: u16 = 0xE104;

/// 预览中任务复选框的命中区（窗口坐标 + 源码区间）。
#[derive(Debug, Clone, Copy)]
pub struct PreviewTaskHit {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub source_start: usize,
    pub source_end: usize,
    pub checked: bool,
}

/// 预览中链接的命中区（窗口坐标 + 目标地址），Ctrl+单击跳转用。
#[derive(Debug, Clone)]
pub struct PreviewLinkHit {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub target: String,
}

/// 独立预览窗口中的渲染状态（Markdown / CSV / JSON 等统一使用块模型）。
pub struct PreviewWindow {
    pub hwnd: HWND,
    pub bound_tab: usize,
    pub blocks: Vec<MdBlock>,
    pub heights: Vec<f32>,
    pub heights_width: f32,
    /// 各块顶部相对内容起点的偏移（长度 = heights.len() + 1），命中测试二分用。
    pub heights_offsets: Vec<f32>,
    /// 高度缓存对应的基础字号与 DPI 缩放，变化时需重算。
    pub heights_font: f32,
    pub heights_scale: f32,
    pub content_h: f32,
    pub scroll_y: f32,
    pub needs_refresh: bool,
    /// 选区起点与终点（点击/拖动时更新）。
    pub sel_anchor: Option<PreviewCaret>,
    pub sel_focus: Option<PreviewCaret>,
    pub dragging: bool,
    /// 滚动条拖动中，以及按下点到 thumb 顶部的距离。
    pub scrollbar_drag: bool,
    pub scrollbar_grab: f32,
    /// 每个代码块的高亮区间（字节偏移，相对块文本）。
    pub code_spans: Vec<Vec<HighlightSpan>>,
    /// 任务复选框命中区，每次绘制时重建。
    pub task_hits: Vec<PreviewTaskHit>,
    /// 链接命中区，每次绘制时重建（Ctrl+单击打开）。
    pub link_hits: Vec<PreviewLinkHit>,
    /// 拖动中的指针位置（客户区坐标，允许超出窗口），用于出界自动滚动。
    pub drag_x: f32,
    pub drag_y: f32,
    /// 连击计数（时间、坐标、次数）：双击选词、三击选整块。
    pub last_click: Option<(std::time::Instant, f32, f32, u8)>,
}

pub enum PreviewOpenError {
    NotPreviewable,
    CreateFailed,
}

/// 预览窗口右侧 overlay 滚动条几何（客户区坐标）。
#[derive(Debug, Clone, Copy)]
struct PreviewScrollbar {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    thumb_y0: f32,
    thumb_y1: f32,
}

fn scrollbar_geometry(
    content_h: f32,
    scroll_y: f32,
    w: f32,
    h: f32,
    scale: f32,
) -> Option<PreviewScrollbar> {
    if h <= 0.0 || content_h <= h + 0.5 {
        return None;
    }
    let scale = scale.max(0.5);
    let x1 = (w - 3.0 * scale).max(20.0);
    let x0 = x1 - 8.0 * scale;
    let y0 = 4.0 * scale;
    let y1 = (h - 4.0 * scale).max(y0 + 1.0);
    let track = (y1 - y0).max(1.0);
    let thumb_h = (h / content_h * track).max(24.0 * scale).min(track);
    let max_scroll = (content_h - h).max(1.0);
    let ratio = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y0 = y0 + ratio * (track - thumb_h);
    Some(PreviewScrollbar {
        x0,
        x1,
        y0,
        y1,
        thumb_y0,
        thumb_y1: thumb_y0 + thumb_h,
    })
}

impl App {
    pub fn preview_is_open(&self) -> bool {
        self.preview.is_some()
    }

    pub fn open_preview(&mut self) -> Result<(), PreviewOpenError> {
        if self.preview.is_some() {
            self.show_preview();
            return Ok(());
        }
        let previewable = self
            .tab()
            .map(|tab| {
                crate::preview_formats::native_previewable(
                    &tab.doc.language,
                    tab.doc.path.as_deref(),
                )
            })
            .unwrap_or(false);
        if !previewable {
            return Err(PreviewOpenError::NotPreviewable);
        }
        if crate::create_preview_window(self).is_none() {
            return Err(PreviewOpenError::CreateFailed);
        }
        self.refresh_preview_blocks();
        self.update_preview_title();
        self.sync_menu_checks();
        self.invalidate_preview();
        Ok(())
    }

    fn show_preview(&mut self) {
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                win.hwnd,
                windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
            );
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(win.hwnd);
        }
        self.sync_preview_target();
        self.invalidate_preview();
        self.sync_menu_checks();
    }

    pub fn close_preview(&mut self) {
        self.destroy_preview();
        self.sync_menu_checks();
    }

    /// 彻底销毁预览窗口与渲染器。
    pub fn destroy_preview(&mut self) {
        if let Some(win) = self.preview.take() {
            self.preview_renderer = None;
            self.preview_hwnd = HWND::default();
            if !win.hwnd.is_invalid() {
                unsafe {
                    let _ = DestroyWindow(win.hwnd);
                }
            }
        }
        self.sync_menu_checks();
    }

    pub fn on_preview_closed(&mut self) {
        self.preview = None;
        self.preview_renderer = None;
        self.preview_hwnd = HWND::default();
        self.sync_menu_checks();
    }

    pub fn toggle_preview(&mut self) {
        if self.preview_is_open() {
            self.close_preview();
            return;
        }
        match self.open_preview() {
            Ok(()) => {}
            Err(PreviewOpenError::NotPreviewable) => self.toast("当前文件格式不支持预览"),
            Err(PreviewOpenError::CreateFailed) => self.toast("预览窗口创建失败"),
        }
    }

    /// 关闭标签页后强制重新绑定（索引可能正好等于原来的绑定值）。
    pub fn rebind_preview(&mut self) {
        if let Some(win) = self.preview.as_mut() {
            win.bound_tab = usize::MAX;
        }
        self.sync_preview_target();
    }

    /// 标签页切换或文件关闭后同步预览内容。
    pub fn sync_preview_target(&mut self) {
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        if win.bound_tab == self.active {
            return;
        }
        let previewable = self
            .tab()
            .map(|tab| {
                crate::preview_formats::native_previewable(
                    &tab.doc.language,
                    tab.doc.path.as_deref(),
                )
            })
            .unwrap_or(false);
        if !previewable {
            self.close_preview();
            return;
        }
        if let Some(win) = self.preview.as_mut() {
            win.bound_tab = self.active;
            win.scroll_y = 0.0;
            win.needs_refresh = true;
            // 换了文档：旧选区没有意义，清空（同文档编辑刷新则保留）。
            win.sel_anchor = None;
            win.sel_focus = None;
        }
        self.update_preview_title();
        self.invalidate_preview();
    }

    pub fn mark_preview_dirty(&mut self) {
        if let Some(win) = self.preview.as_mut() {
            win.needs_refresh = true;
        }
        self.invalidate_preview();
    }

    pub fn invalidate_preview(&self) {
        if !self.preview_hwnd.is_invalid() {
            unsafe {
                let _ = InvalidateRect(self.preview_hwnd, None, false);
            }
        }
    }

    pub fn on_preview_resize(&mut self, width: u32, height: u32) {
        if let Some(renderer) = self.preview_renderer.as_mut() {
            let _ = renderer.resize(width, height);
        }
        self.invalidate_preview();
    }

    pub fn on_preview_dpi(&mut self, dpi: u32) {
        self.preview_scale = dpi as f32 / 96.0;
        if let Some(win) = self.preview.as_mut() {
            win.heights.clear();
            win.heights_offsets.clear();
        }
        self.invalidate_preview();
    }

    pub fn on_preview_wheel(&mut self, delta: i32) {
        let amount = -(delta as f32 / 120.0) * self.preview_font_px() * 3.0;
        self.preview_scroll_by(amount);
    }

    /// 预览竖向滚动（正数向下）：滚轮与键盘共用；拖动中同步选区端点。
    pub fn preview_scroll_by(&mut self, amount: f32) {
        let viewport = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size().1 as f32)
            .unwrap_or(0.0);
        let Some(win) = self.preview.as_mut() else {
            return;
        };
        let max = (win.content_h - viewport).max(0.0);
        win.scroll_y = (win.scroll_y + amount).clamp(0.0, max);
        self.sync_drag_focus();
        self.invalidate_preview();
    }

    /// 方向键滚动：按正文字号折算行高。
    pub fn preview_scroll_lines(&mut self, lines: f32) {
        let amount = self.preview_font_px() * 1.5 * lines;
        self.preview_scroll_by(amount);
    }

    /// PgUp/PgDn、Space：按视口高度翻页。
    pub fn preview_scroll_page(&mut self, forward: bool) {
        let viewport = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size().1 as f32)
            .unwrap_or(0.0);
        let amount = viewport * 0.9;
        self.preview_scroll_by(if forward { amount } else { -amount });
    }

    /// Home/End：跳到顶部或底部。
    pub fn preview_scroll_edge(&mut self, bottom: bool) {
        let viewport = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size().1 as f32)
            .unwrap_or(0.0);
        let Some(win) = self.preview.as_mut() else {
            return;
        };
        let max = (win.content_h - viewport).max(0.0);
        win.scroll_y = if bottom { max } else { 0.0 };
        self.sync_drag_focus();
        self.invalidate_preview();
    }

    fn preview_scrollbar(&self) -> Option<PreviewScrollbar> {
        let win = self.preview.as_ref()?;
        let (w, h) = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size())
            .unwrap_or((0, 0));
        scrollbar_geometry(
            win.content_h,
            win.scroll_y,
            w as f32,
            h as f32,
            self.preview_scale,
        )
    }

    /// 拖动滚动条 thumb：按指针位置换算滚动比例。
    fn preview_scrollbar_drag_to(&mut self, y: f32) {
        let Some(sb) = self.preview_scrollbar() else {
            return;
        };
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        let grab = win.scrollbar_grab;
        let viewport = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size().1 as f32)
            .unwrap_or(0.0);
        let max_scroll = (win.content_h - viewport).max(0.0);
        let track = (sb.y1 - sb.y0).max(1.0);
        let thumb_h = (sb.thumb_y1 - sb.thumb_y0).max(1.0);
        let span = (track - thumb_h).max(0.0);
        let ratio = if span > 0.0 {
            ((y - sb.y0 - grab) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(win) = self.preview.as_mut() {
            win.scroll_y = ratio * max_scroll;
        }
        self.invalidate_preview();
    }

    /// Ctrl+滚轮缩放预览：与设置面板共用倍率并写回配置。
    pub fn preview_zoom_step(&mut self, step: f32) {
        self.settings.preview.zoom = (self.settings.preview.zoom + step).clamp(0.5, 3.0);
        if let Some(win) = self.preview.as_mut() {
            win.heights.clear();
            win.heights_offsets.clear();
        }
        self.invalidate_preview();
        self.persist_settings();
    }

    /// 全选预览内容（Ctrl+A / 右键菜单共用）。
    pub fn preview_select_all(&mut self) {
        let Some(win) = self.preview.as_mut() else {
            return;
        };
        let Some(last) = win.blocks.len().checked_sub(1) else {
            return;
        };
        let focus = PreviewCaret {
            block: last,
            offset: block_text_len(&win.blocks[last]),
        };
        win.sel_anchor = Some(PreviewCaret {
            block: 0,
            offset: 0,
        });
        win.sel_focus = Some(focus);
        win.dragging = false;
        self.invalidate_preview();
    }

    /// 预览窗口命令：右键菜单与 WM_COMMAND 共用。
    pub fn run_preview_command(&mut self, id: u16) {
        match id {
            PREVIEW_CMD_COPY => self.copy_preview_selection(),
            PREVIEW_CMD_COPY_WORD => self.copy_preview_selection_word(),
            PREVIEW_CMD_EXPORT_PNG => self.export_preview_png(),
            PREVIEW_CMD_EXPORT_HTML => self.export_html(),
            PREVIEW_CMD_SELECT_ALL => self.preview_select_all(),
            _ => {}
        }
    }

    fn preview_font_px(&self) -> f32 {
        // 与源码编辑器字号保持一致；预览缩放仅作为额外的用户倍率。
        self.font_px() * self.settings.preview.zoom
    }

    /// 鼠标按下：单击定位并开始拖选；双击选词、三击选整块；Shift+单击扩展选区。
    pub fn preview_mouse_down(&mut self, x: f32, y: f32, shift: bool, ctrl: bool, dblclk: bool) {
        // 右侧滚动条优先响应：thumb 拖动 / 空白处翻页。
        if let Some(sb) = self.preview_scrollbar() {
            if x >= sb.x0 && x <= sb.x1 && y >= sb.y0 && y <= sb.y1 {
                let on_thumb = y >= sb.thumb_y0 && y <= sb.thumb_y1;
                if on_thumb {
                    if let Some(win) = self.preview.as_mut() {
                        win.scrollbar_drag = true;
                        win.scrollbar_grab = y - sb.thumb_y0;
                        win.dragging = false;
                    }
                } else {
                    self.preview_scroll_page(y > sb.thumb_y1);
                }
                self.invalidate_preview();
                return;
            }
        }
        let clicks = self.preview_count_click(x, y, dblclk);
        // Ctrl+单击：优先当作链接点击（不进入拖选）。
        if ctrl && !dblclk {
            if self.try_open_preview_link(x, y) {
                return;
            }
        }
        // 任务复选框优先响应。
        let hits = self
            .preview
            .as_ref()
            .map(|win| win.task_hits.clone())
            .unwrap_or_default();
        for hit in hits {
            if x >= hit.x0 && x <= hit.x1 && y >= hit.y0 && y <= hit.y1 {
                self.toggle_preview_task(hit);
                return;
            }
        }
        let Some(caret) = self.preview_hit_test(x, y) else {
            return;
        };
        let Some(win) = self.preview.as_mut() else {
            return;
        };
        win.drag_x = x;
        win.drag_y = y;
        if clicks >= 3 {
            // 三击：选中整块（标题/段落/列表项/代码块，相当于一行）。
            win.dragging = false;
            win.sel_anchor = Some(PreviewCaret {
                block: caret.block,
                offset: 0,
            });
            win.sel_focus = Some(PreviewCaret {
                block: caret.block,
                offset: block_text_len(&win.blocks[caret.block]),
            });
        } else if clicks == 2 {
            // 双击：选中整词；词边界按块内显示文本计算。
            win.dragging = false;
            let (from, to) = word_range_at(&win.blocks[caret.block].text, caret.offset);
            win.sel_anchor = Some(PreviewCaret {
                block: caret.block,
                offset: from,
            });
            win.sel_focus = Some(PreviewCaret {
                block: caret.block,
                offset: to,
            });
        } else if shift && win.sel_anchor.is_some() {
            // Shift+单击：保留锚点，只移动选区另一端，仍可继续拖动。
            win.dragging = true;
            win.sel_focus = Some(caret);
        } else {
            win.dragging = true;
            win.sel_anchor = Some(caret);
            win.sel_focus = Some(caret);
        }
        self.invalidate_preview();
    }

    /// 连击计数：同一位置 500ms 内累加，系统双击消息作为兜底。
    fn preview_count_click(&mut self, x: f32, y: f32, dblclk: bool) -> u8 {
        let now = std::time::Instant::now();
        let Some(win) = self.preview.as_mut() else {
            return 1;
        };
        let mut clicks = 1u8;
        if let Some((t, px, py, prev)) = win.last_click {
            let near = (px - x).abs() < 4.0 && (py - y).abs() < 4.0;
            let fast = now.duration_since(t).as_millis() < 500;
            if near && (fast || dblclk) {
                clicks = (prev + 1).min(3);
            }
        } else if dblclk {
            clicks = 2;
        }
        win.last_click = Some((now, x, y, clicks));
        clicks
    }

    /// 点击预览中的任务框：在源码里把 `[ ]` 与 `[x]` 来回切换。
    fn toggle_preview_task(&mut self, hit: PreviewTaskHit) {
        let Some(tab) = self.tab() else {
            return;
        };
        let text = tab.doc.text();
        let end = hit.source_end.min(text.len());
        let start = hit.source_start.min(end);
        let slice = &text[start..end];
        let found = slice
            .find("[ ]")
            .or_else(|| slice.find("[x]"))
            .or_else(|| slice.find("[X]"));
        let Some(offset) = found else {
            return;
        };
        let at = start + offset + 1;
        let new = if hit.checked { " " } else { "x" };
        self.apply_edit((at, at + 1), new);
        if let Some(win) = self.preview.as_mut() {
            win.needs_refresh = true;
        }
        self.invalidate_preview();
    }

    /// Ctrl+单击命中链接时交给系统打开（仅放行白名单协议）。
    fn try_open_preview_link(&mut self, x: f32, y: f32) -> bool {
        let Some(win) = self.preview.as_ref() else {
            return false;
        };
        let Some(hit) = win
            .link_hits
            .iter()
            .find(|hit| x >= hit.x0 && x <= hit.x1 && y >= hit.y0 && y <= hit.y1)
        else {
            return false;
        };
        let target = hit.target.trim().to_string();
        if !is_openable_link(&target) {
            return false;
        }
        if feather_win::shell_open_url_checked(&target) {
            return true;
        }
        self.toast("无法打开链接（未关联默认浏览器）");
        true
    }

    pub fn preview_mouse_move(&mut self, x: f32, y: f32) {
        let (scrollbar_drag, dragging) = self
            .preview
            .as_ref()
            .map(|win| (win.scrollbar_drag, win.dragging))
            .unwrap_or((false, false));
        if scrollbar_drag {
            self.preview_scrollbar_drag_to(y);
            return;
        }
        if !dragging {
            return;
        }
        if let Some(win) = self.preview.as_mut() {
            win.drag_x = x;
            win.drag_y = y;
        }
        self.sync_drag_focus();
        self.invalidate_preview();
    }

    /// 拖选时指针停在窗口边缘或窗口外：定时滚动并把选区延伸到可见边界。
    /// 由预览窗口 80ms 定时器驱动，指针停住也能持续滚动。
    pub fn preview_drag_autoscroll(&mut self) {
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        if !win.dragging {
            return;
        }
        let drag_y = win.drag_y;
        let (_, viewport) = self
            .preview_renderer
            .as_ref()
            .map(|renderer| {
                let (w, h) = renderer.size();
                (w as f32, h as f32)
            })
            .unwrap_or((0.0, 0.0));
        if viewport <= 0.0 {
            return;
        }
        let line_h = self.preview_font_px() * 1.5;
        let margin = 10.0 * self.preview_scale;
        let above = drag_y < margin;
        let below = drag_y > viewport - margin;
        if !above && !below {
            return;
        }
        let max_scroll = (win.content_h - viewport).max(0.0);
        let mut scroll_y = win.scroll_y;
        if below {
            let steps = ((drag_y - (viewport - margin)) / line_h)
                .ceil()
                .clamp(1.0, 4.0);
            scroll_y += steps * line_h;
        } else {
            let steps = ((margin - drag_y) / line_h).ceil().clamp(1.0, 4.0);
            scroll_y -= steps * line_h;
        }
        scroll_y = scroll_y.clamp(0.0, max_scroll);
        if let Some(win) = self.preview.as_mut() {
            win.scroll_y = scroll_y;
        }
        self.sync_drag_focus();
        self.invalidate_preview();
    }

    /// 拖动中把选区端点重新钉到指针位置（指针钳在视口内，避免拖出窗口就跳到文末）。
    fn sync_drag_focus(&mut self) {
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        if !win.dragging {
            return;
        }
        let (x, y) = (win.drag_x, win.drag_y);
        let (w, h) = self
            .preview_renderer
            .as_ref()
            .map(|renderer| {
                let (w, h) = renderer.size();
                (w as f32, h as f32)
            })
            .unwrap_or((1.0, 1.0));
        let cx = x.clamp(0.0, w.max(1.0) - 1.0);
        let cy = y.clamp(0.0, h.max(1.0) - 1.0);
        if let Some(caret) = self.preview_hit_test(cx, cy) {
            if let Some(win) = self.preview.as_mut() {
                win.sel_focus = Some(caret);
            }
        }
    }

    pub fn preview_mouse_up(&mut self) {
        if let Some(win) = self.preview.as_mut() {
            win.dragging = false;
            win.scrollbar_drag = false;
        }
    }

    pub fn preview_selection(&self) -> Option<(PreviewCaret, PreviewCaret)> {
        window_selection(self.preview.as_ref()?)
    }

    pub fn preview_has_selection(&self) -> bool {
        self.preview_selection().is_some()
    }

    /// 复制预览窗口中选中的富文本（纯文本 + HTML 剪贴板格式）。
    pub fn copy_preview_selection(&mut self) {
        let Some((start, end)) = self.preview_selection() else {
            return;
        };
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        let plain = selection_text(&win.blocks, start, end);
        if plain.is_empty() {
            return;
        }
        let html = selection_html(&win.blocks, start, end);
        feather_win::clipboard_set_html(&plain, &html);
    }

    /// 复制预览选区为 Word / WPS 兼容富文本（表格内联边框、代码块换行）。
    pub fn copy_preview_selection_word(&mut self) {
        let Some((start, end)) = self.preview_selection() else {
            return;
        };
        let Some(win) = self.preview.as_ref() else {
            return;
        };
        let last = win.blocks.len().saturating_sub(1);
        let from = start.block.min(last);
        let to = end.block.min(last).max(from);
        let blocks = &win.blocks[from..=to];
        let plain = feather_md::blocks_to_plain(blocks);
        let html = feather_md::blocks_to_word_html(blocks);
        feather_win::clipboard_set_html(&plain, &html);
        self.toast("已复制为 Word 兼容富文本");
    }

    /// 预览窗口右键菜单：复制 / 导出图片 / 导出 HTML。
    pub fn show_preview_context_menu(&mut self, x: i32, y: i32) {
        unsafe {
            let hwnd = self.preview_hwnd;
            if hwnd.is_invalid() {
                return;
            }
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let select_all = wide("全选(&A)\tCtrl+A");
            let all_flags = MF_STRING
                | if self
                    .preview
                    .as_ref()
                    .map(|win| !win.blocks.is_empty())
                    .unwrap_or(false)
                {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                };
            let _ = AppendMenuW(
                menu,
                all_flags,
                PREVIEW_CMD_SELECT_ALL as usize,
                PCWSTR(select_all.as_ptr()),
            );
            let copy = wide("复制(&C)\tCtrl+C");
            let copy_flags = MF_STRING
                | if self.preview_has_selection() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                };
            let _ = AppendMenuW(menu, copy_flags, PREVIEW_CMD_COPY as usize, PCWSTR(copy.as_ptr()));
            let copy_word = wide("复制为 Word 富文本(&W)");
            let _ = AppendMenuW(
                menu,
                MF_STRING | copy_flags,
                PREVIEW_CMD_COPY_WORD as usize,
                PCWSTR(copy_word.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let png = wide("导出为图片…");
            let _ = AppendMenuW(menu, MF_STRING, PREVIEW_CMD_EXPORT_PNG as usize, PCWSTR(png.as_ptr()));
            let html = wide("导出为 HTML…");
            let _ = AppendMenuW(menu, MF_STRING, PREVIEW_CMD_EXPORT_HTML as usize, PCWSTR(html.as_ptr()));
            let mut pt = POINT { x, y };
            let _ = ClientToScreen(hwnd, &mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            self.run_preview_command(cmd.0 as u16);
        }
    }

    /// 键盘触发右键菜单（Shift+F10 / 菜单键）：在客户区中央弹出。
    pub fn show_preview_context_menu_keyboard(&mut self) {
        if self.preview_hwnd.is_invalid() {
            return;
        }
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.preview_hwnd, &mut rc);
        }
        self.show_preview_context_menu(rc.right / 2, rc.bottom / 2);
    }

    fn preview_hit_test(&mut self, x: f32, y: f32) -> Option<PreviewCaret> {
        let mut renderer = self.preview_renderer.take()?;
        let result = self.preview_hit_test_with(&mut renderer, x, y);
        self.preview_renderer = Some(renderer);
        result
    }

    fn preview_hit_test_with(
        &mut self,
        renderer: &mut Renderer,
        x: f32,
        y: f32,
    ) -> Option<PreviewCaret> {
        let win = self.preview.as_ref()?;
        if win.heights.len() != win.blocks.len()
            || win.heights_offsets.len() != win.blocks.len() + 1
            || win.blocks.is_empty()
        {
            return None;
        }
        let scale = self.preview_scale;
        let font = self.preview_font_px();
        let family = self.settings.font.family.clone();
        let theme = self.theme.clone();
        let padding = 24.0 * scale;
        let width = preview_content_width(renderer, scale);

        // 用块高前缀和二分定位（长文档拖动时不再从头线性扫）。
        let offsets = &win.heights_offsets;
        let target = y - (padding - win.scroll_y);
        let total_h = offsets[win.blocks.len()];
        if target >= total_h {
            let last = win.blocks.len() - 1;
            return Some(PreviewCaret {
                block: last,
                offset: block_text_len(&win.blocks[last]),
            });
        }
        if target < 0.0 {
            return Some(PreviewCaret { block: 0, offset: 0 });
        }
        let index = offsets
            .partition_point(|offset| *offset <= target)
            .saturating_sub(1)
            .min(win.blocks.len() - 1);
        let local_y = (target - offsets[index]).max(0.0);
        let block = &win.blocks[index];
        let text_len = block_text_len(block);
        match &block.kind {
            BlockKind::Code(_) => {
                let lines: Vec<&str> = block.text.lines().collect();
                if lines.is_empty() {
                    return Some(PreviewCaret { block: index, offset: 0 });
                }
                let rel = (local_y - 8.0 * scale).max(0.0);
                let mut line_y = 0.0f32;
                let mut line_start = 0u32;
                let mut line_index = lines.len() - 1;
                let mut in_line_y = 0.0f32;
                for (i, line) in lines.iter().enumerate() {
                    let h = if line.is_empty() {
                        font * 1.35
                    } else {
                        renderer
                            .measure_rich(line, &[], font, &family, width)
                            .unwrap_or(font * 1.35)
                            .max(font * 1.35)
                    };
                    if rel < line_y + h || i == lines.len() - 1 {
                        line_index = i;
                        in_line_y = (rel - line_y).clamp(0.0, h - 0.5);
                        break;
                    }
                    line_y += h;
                    line_start += line.encode_utf16().count() as u32 + 1;
                }
                let line = lines[line_index];
                let offset = renderer
                    .hit_test_rich(
                        line,
                        &[],
                        font,
                        &family,
                        true,
                        width,
                        x - padding,
                        in_line_y,
                    )
                    .unwrap_or(0);
                Some(PreviewCaret {
                    block: index,
                    offset: (line_start + offset).min(text_len),
                })
            }
            BlockKind::Table if block.table.is_some() => {
                let table = block.table.as_ref()?;
                let cols = table_column_count(table);
                let cell_w = width / cols as f32;
                let row_h = font * 1.55 + 6.0 * scale;
                let has_header = !table.header.is_empty();
                let rows_total = table.rows.len() + usize::from(has_header);
                if rows_total == 0 {
                    return Some(PreviewCaret { block: index, offset: 0 });
                }
                let row_index = ((local_y / row_h) as usize).min(rows_total - 1);
                let local_x = (x - padding).max(0.0);
                let col_index = ((local_x / cell_w) as usize).min(cols - 1);
                let ranges = table_cell_ranges(table);
                let (cell_start, cell_end) = match ranges
                    .get(row_index)
                    .and_then(|row| row.get(col_index))
                {
                    Some(&(start, end)) => (start, end),
                    None => {
                        let end = ranges
                            .get(row_index)
                            .and_then(|row| row.last().map(|&(_, end)| end))
                            .unwrap_or(0);
                        (end, end)
                    }
                };
                let cells = if has_header && row_index == 0 {
                    &table.header
                } else {
                    &table.rows[row_index - usize::from(has_header)]
                };
                let (text, runs) = match cells.get(col_index) {
                    Some(cell) => cell_rich(cell, &theme),
                    None => (String::new(), Vec::new()),
                };
                let cell_x = padding + col_index as f32 * cell_w + 5.0 * scale;
                let in_row_y = (local_y - row_index as f32 * row_h - 3.0 * scale).max(0.0);
                let offset = if text.is_empty() {
                    0
                } else {
                    renderer
                        .hit_test_rich(
                            &text,
                            &runs,
                            font,
                            &family,
                            false,
                            (cell_w - 10.0 * scale).max(10.0),
                            x - cell_x,
                            in_row_y,
                        )
                        .unwrap_or(0)
                };
                let offset = (cell_start + offset.min(cell_end.saturating_sub(cell_start)))
                    .min(text_len);
                Some(PreviewCaret {
                    block: index,
                    offset,
                })
            }
            BlockKind::Image { .. } | BlockKind::Rule => Some(PreviewCaret {
                block: index,
                offset: if local_y > 0.5 { text_len } else { 0 },
            }),
            _ => {
                let (text, runs, size, _) = block_rich(block, font, &theme)?;
                let mut dx = 0.0;
                if let BlockKind::ListItem { marker, .. } = &block.kind {
                    dx = renderer.measure_text(marker, font, None, false).unwrap_or(0.0);
                }
                let offset = renderer
                    .hit_test_rich(
                        &text,
                        &runs,
                        size,
                        &family,
                        true,
                        (width - dx).max(40.0),
                        x - padding - dx,
                        local_y,
                    )
                    .unwrap_or(0);
                Some(PreviewCaret {
                    block: index,
                    offset: offset.min(text_len),
                })
            }
        }
    }

    fn preview_base_dir(&self) -> Option<PathBuf> {
        self.tab().and_then(|tab| {
            tab.doc
                .path
                .as_ref()
                .and_then(|path| path.parent().map(|p| p.to_path_buf()))
        })
    }

    fn refresh_preview_blocks(&mut self) {
        let Some(tab) = self.tab() else {
            return;
        };
        let text = tab.doc.text();
        let blocks = crate::preview_formats::build_preview_blocks(
            &text,
            &tab.doc.language,
            tab.doc.path.as_deref(),
        );
        let mut code_spans = Vec::with_capacity(blocks.len());
        for block in &blocks {
            let spans = match &block.kind {
                BlockKind::Code(lang) if !lang.is_empty() => {
                    self.langs.resolve_alias(lang).map_or_else(Vec::new, |spec| {
                        let mut syntax = feather_syntax::Syntax::new(spec);
                        syntax.parse(&block.text);
                        syntax.spans(&block.text, 0, block.text.len())
                    })
                }
                _ => Vec::new(),
            };
            code_spans.push(spans);
        }
        let bound = self.active;
        let (old_anchor, old_focus) = self
            .preview
            .as_ref()
            .map(|win| (win.sel_anchor, win.sel_focus))
            .unwrap_or((None, None));
        if let Some(win) = self.preview.as_mut() {
            win.blocks = blocks;
            win.code_spans = code_spans;
            win.task_hits.clear();
            win.bound_tab = bound;
            win.heights.clear();
            win.heights_offsets.clear();
            win.heights_font = 0.0;
            win.heights_scale = 0.0;
            win.needs_refresh = false;
            // 同文档编辑刷新：按新块数夹取保留选区，避免每敲一个字选区就消失。
            win.sel_anchor = clamp_preview_caret(old_anchor, &win.blocks);
            win.sel_focus = clamp_preview_caret(old_focus, &win.blocks);
            win.dragging = false;
            win.scrollbar_drag = false;
        }
    }

    fn update_preview_title(&self) {
        if self.preview_hwnd.is_invalid() {
            return;
        }
        let name = self
            .tab()
            .map(|tab| tab.doc.display_name())
            .unwrap_or_else(|| "预览".to_string());
        let title = format!("预览 - {name}");
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.preview_hwnd, PCWSTR(wide.as_ptr()));
        }
    }

    pub fn paint_preview_window(&mut self) {
        let Some(mut renderer) = self.preview_renderer.take() else {
            return;
        };
        let theme = self.theme.clone();
        let (w, h) = renderer.size();
        let w = w as f32;
        let h = h as f32;
        renderer.begin(theme.bg);

        let needs_refresh = self
            .preview
            .as_ref()
            .map(|win| win.needs_refresh)
            .unwrap_or(false);
        if needs_refresh {
            self.refresh_preview_blocks();
        }
        let font = self.preview_font_px();
        let scale = self.preview_scale;
        let family = self.settings.font.family.clone();
        let base_dir = self.preview_base_dir();
        let padding = 24.0 * scale;
        let width = (w - padding * 2.0).max(40.0);

        let Some(mut win) = self.preview.take() else {
            let _ = renderer.end();
            self.preview_renderer = Some(renderer);
            return;
        };

        if win.heights.len() != win.blocks.len()
            || (win.heights_width - width).abs() > 1.0
            || (win.heights_font - font).abs() > 0.01
            || (win.heights_scale - scale).abs() > 0.01
        {
            let mut heights = Vec::with_capacity(win.blocks.len());
            for block in &win.blocks {
                heights.push(block_height(
                    &mut renderer,
                    block,
                    font,
                    scale,
                    width,
                    &family,
                    base_dir.as_deref(),
                    &theme,
                ));
            }
            let mut offsets = Vec::with_capacity(heights.len() + 1);
            let mut total = 0.0f32;
            offsets.push(total);
            for height in &heights {
                total += *height;
                offsets.push(total);
            }
            win.heights = heights;
            win.heights_offsets = offsets;
            win.heights_width = width;
            win.heights_font = font;
            win.heights_scale = scale;
        }
        win.content_h = win.heights.iter().sum::<f32>() + padding * 2.0;
        let max_scroll = (win.content_h - h).max(0.0);
        win.scroll_y = win.scroll_y.clamp(0.0, max_scroll);
        let selection = window_selection(&win);

        win.task_hits.clear();
        win.link_hits.clear();
        draw_blocks(
            &mut renderer,
            &win.blocks,
            &win.heights,
            font,
            scale,
            width,
            padding,
            padding - win.scroll_y,
            &theme,
            &family,
            h,
            base_dir.as_deref(),
            selection,
            &win.code_spans,
            &mut win.task_hits,
            &mut win.link_hits,
        );

        // 右侧 overlay 滚动条：位置指示 + 可拖动（不占内容宽度）。
        if let Some(sb) = scrollbar_geometry(win.content_h, win.scroll_y, w, h, scale) {
            let track = (theme.border & 0x00FF_FFFF) | 0x4000_0000;
            let thumb = (theme.dim & 0x00FF_FFFF) | 0xB000_0000;
            renderer.fill(rect(sb.x0, sb.y0, sb.x1, sb.y1), track);
            renderer.fill(rect(sb.x0, sb.thumb_y0, sb.x1, sb.thumb_y1), thumb);
        }

        win.scroll_y = win.scroll_y.clamp(0.0, max_scroll);
        self.preview = Some(win);
        let _ = renderer.end();
        self.preview_renderer = Some(renderer);
    }

    pub fn export_html(&mut self) {
        if !self.preview_is_open() {
            self.toast("请先打开预览窗口");
            return;
        }
        let Some(tab) = self.tab() else { return };
        if tab.doc.language != "markdown" {
            self.toast("仅 Markdown 文件可导出 HTML");
            return;
        }
        let html = feather_md::to_html(&tab.doc.text());
        let default = tab
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.html", s.to_string_lossy()))
            .unwrap_or_else(|| "untitled.html".to_string());
        let Some(path) = feather_win::save_file_dialog(
            self.preview_hwnd,
            &default,
            "html",
            &[("HTML 文件", "*.html")],
        ) else {
            return;
        };
        let page = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title></head><body>{}</body></html>",
            default, html
        );
        match feather_win::atomic_write(&path, page.as_bytes()) {
            Ok(()) => self.toast(format!("已导出: {}", path.display())),
            Err(err) => self.toast(format!("导出失败: {err}")),
        }
    }

    pub fn export_preview_png(&mut self) {
        if !self.preview_is_open() {
            self.toast("请先打开预览窗口");
            return;
        }
        let Some(tab) = self.tab() else { return };
        if !crate::preview_formats::native_previewable(
            &tab.doc.language,
            tab.doc.path.as_deref(),
        ) {
            self.toast("当前文件格式不支持导出预览图片");
            return;
        }
        let default = tab
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.png", s.to_string_lossy()))
            .unwrap_or_else(|| "preview.png".to_string());
        let Some(path) = feather_win::save_file_dialog(
            self.preview_hwnd,
            &default,
            "png",
            &[("PNG 图片", "*.png")],
        ) else {
            return;
        };

        let text = tab.doc.text();
        let blocks = crate::preview_formats::build_preview_blocks(
            &text,
            &tab.doc.language,
            tab.doc.path.as_deref(),
        );
        let theme = self.theme.clone();
        let family = self.settings.font.family.clone();
        let font = self.preview_font_px();
        let scale = self.preview_scale;
        let base_dir = self.preview_base_dir();
        let width = self
            .preview_renderer
            .as_ref()
            .map(|renderer| renderer.size().0 as f32)
            .unwrap_or(900.0 * scale);
        let padding = 24.0 * scale;
        let text_width = (width - padding * 2.0).max(40.0);

        let mut probe = match WicCanvas::new(
            width.round().max(1.0) as u32,
            (400.0 * scale) as u32,
            &family,
        ) {
            Ok(canvas) => canvas,
            Err(err) => {
                self.toast(format!("创建离屏画布失败: {}", err.message()));
                return;
            }
        };
        let heights: Vec<f32> = blocks
            .iter()
            .map(|block| {
                block_height(
                    &mut probe,
                    block,
                    font,
                    scale,
                    text_width,
                    &family,
                    base_dir.as_deref(),
                    &theme,
                )
            })
            .collect();
        let content_h = heights.iter().sum::<f32>() + padding * 2.0;
        let canvas_height = content_h.ceil().max(64.0) as u32;
        drop(probe);
        let mut canvas = match WicCanvas::new(
            width.round().max(1.0) as u32,
            canvas_height,
            &family,
        ) {
            Ok(canvas) => canvas,
            Err(err) => {
                self.toast(format!("创建离屏画布失败: {}", err.message()));
                return;
            }
        };
        canvas.begin(theme.bg);
        let mut code_spans: Vec<Vec<HighlightSpan>> = Vec::with_capacity(blocks.len());
        for block in &blocks {
            let spans = match &block.kind {
                BlockKind::Code(lang) if !lang.is_empty() => {
                    self.langs.resolve_alias(lang).map_or_else(Vec::new, |spec| {
                        let mut syntax = feather_syntax::Syntax::new(spec);
                        syntax.parse(&block.text);
                        syntax.spans(&block.text, 0, block.text.len())
                    })
                }
                _ => Vec::new(),
            };
            code_spans.push(spans);
        }
        let mut task_hits = Vec::new();
        let mut link_hits = Vec::new();
        draw_blocks(
            &mut canvas,
            &blocks,
            &heights,
            font,
            scale,
            text_width,
            padding,
            padding,
            &theme,
            &family,
            content_h,
            base_dir.as_deref(),
            None,
            &code_spans,
            &mut task_hits,
            &mut link_hits,
        );
        if let Err(err) = canvas.end() {
            self.toast(format!("渲染预览失败: {}", err.message()));
            return;
        }
        match canvas.save_png(&path) {
            Ok(()) => self.toast(format!("已导出图片: {}", path.display())),
            Err(err) => self.toast(format!("保存图片失败: {}", err.message())),
        }
    }
}

fn heading_size(font: f32, level: u8) -> f32 {
    let factor = match level {
        1 => 1.7,
        2 => 1.38,
        3 => 1.2,
        4 => 1.1,
        5 => 1.04,
        _ => 1.0,
    };
    font * factor
}

trait Canvas {
    fn fill(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, color: u32);
    fn measure(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool, width: f32)
        -> f32;
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color: u32,
        width: f32,
    ) -> f32;
    fn measure_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        width: f32,
    ) -> f32;
    #[allow(clippy::too_many_arguments)]
    fn draw_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        x: f32,
        y: f32,
        size: f32,
        family: &str,
        wrap: bool,
        base_color: u32,
        width: f32,
    ) -> f32;
    fn image_size(&mut self, path: &Path) -> Option<(u32, u32)>;
    fn draw_image(&mut self, path: &Path, dest: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F)
        -> bool;
    fn clip(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F);
    fn unclip(&mut self);
    /// 单行文本宽度（不换行），用于代码块选区的精确坐标。
    fn text_width(&mut self, _text: &str, _size: f32, _family: Option<&str>, _bold: bool) -> f32 {
        0.0
    }
    /// 文本区间在各行上的高亮矩形（局部坐标）。
    #[allow(clippy::too_many_arguments)]
    fn range_rects(
        &mut self,
        _text: &str,
        _runs: &[RichRun],
        _size: f32,
        _family: &str,
        _wrap: bool,
        _width: f32,
        _start: u32,
        _len: u32,
    ) -> Vec<D2D_RECT_F> {
        Vec::new()
    }
}

impl Canvas for Renderer {
    fn fill(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, color: u32) {
        let _ = self.fill_rect(rect, color);
    }

    fn measure(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool, width: f32) -> f32 {
        self.measure_wrapped(text, size, family, bold, width)
            .unwrap_or(size * 1.5)
    }

    fn text_width(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool) -> f32 {
        self.measure_text(text, size, family, bold).unwrap_or(0.0)
    }

    fn range_rects(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        wrap: bool,
        width: f32,
        start: u32,
        len: u32,
    ) -> Vec<D2D_RECT_F> {
        self.range_rects_rich(text, runs, size, family, wrap, width, start, len)
    }

    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color: u32,
        width: f32,
    ) -> f32 {
        self.draw_text(text, x, y, size, family, bold, color, &[], width)
            .unwrap_or(0.0)
    }

    fn measure_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        width: f32,
    ) -> f32 {
        self.measure_rich(text, runs, size, family, width)
            .unwrap_or(size * 1.5)
    }

    fn draw_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        x: f32,
        y: f32,
        size: f32,
        family: &str,
        wrap: bool,
        base_color: u32,
        width: f32,
    ) -> f32 {
        self.draw_rich(text, runs, x, y, size, family, wrap, base_color, width)
            .unwrap_or(size * 1.2)
    }

    fn image_size(&mut self, path: &Path) -> Option<(u32, u32)> {
        self.image_size(path)
    }

    fn draw_image(&mut self, path: &Path, dest: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) -> bool {
        self.draw_image(path, dest)
    }

    fn clip(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) {
        self.push_clip(rect);
    }

    fn unclip(&mut self) {
        self.pop_clip();
    }
}

impl Canvas for WicCanvas {
    fn fill(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F, color: u32) {
        let _ = self.fill_rect(rect, color);
    }

    fn measure(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool, width: f32) -> f32 {
        self.measure_wrapped(text, size, family, bold, width)
            .unwrap_or(size * 1.5)
    }

    fn text_width(&mut self, text: &str, size: f32, family: Option<&str>, bold: bool) -> f32 {
        self.measure_text(text, size, family, bold).unwrap_or(0.0)
    }

    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        family: Option<&str>,
        bold: bool,
        color: u32,
        width: f32,
    ) -> f32 {
        self.draw_text(text, x, y, size, family, bold, color, &[], width)
            .unwrap_or(0.0)
    }

    fn measure_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        size: f32,
        family: &str,
        width: f32,
    ) -> f32 {
        self.measure_rich(text, runs, size, family, width)
            .unwrap_or(size * 1.5)
    }

    fn draw_rich(
        &mut self,
        text: &str,
        runs: &[RichRun],
        x: f32,
        y: f32,
        size: f32,
        family: &str,
        wrap: bool,
        base_color: u32,
        width: f32,
    ) -> f32 {
        self.draw_rich(text, runs, x, y, size, family, wrap, base_color, width)
            .unwrap_or(size * 1.2)
    }

    fn image_size(&mut self, path: &Path) -> Option<(u32, u32)> {
        self.image_size(path)
    }

    fn draw_image(&mut self, path: &Path, dest: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) -> bool {
        self.draw_image(path, dest)
    }

    fn clip(&mut self, rect: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F) {
        self.push_clip(rect);
    }

    fn unclip(&mut self) {
        self.pop_clip();
    }
}

fn rich_runs(
    block: &MdBlock,
    base_color: u32,
    theme: &Theme,
    bold_all: bool,
) -> (String, Vec<RichRun>) {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut position = 0u32;
    for run in &block.runs {
        let len = run.text.encode_utf16().count() as u32;
        if len == 0 {
            continue;
        }
        let color = if run.style.dim {
            theme.dim
        } else if run.style.code {
            theme.code
        } else if run.style.link {
            theme.link
        } else {
            base_color
        };
        runs.push(RichRun {
            start: position,
            len,
            color,
            bold: run.style.bold || bold_all,
            italic: run.style.italic,
            code: run.style.code,
            underline: run.style.link,
            strike: run.style.strike,
        });
        text.push_str(&run.text);
        position += len;
    }
    if runs.is_empty() && !block.text.is_empty() {
        text = block.text.clone();
        runs.push(RichRun {
            start: 0,
            len: text.encode_utf16().count() as u32,
            color: base_color,
            bold: bold_all,
            italic: false,
            code: false,
            underline: false,
            strike: false,
        });
    }
    (text, runs)
}

/// 百分号解码（`%XX`）；非法序列原样保留。
fn percent_decode(text: &str) -> String {
    fn hex_val(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Windows 保留设备名（CON/PRN/AUX/NUL/COM1-9/LPT1-9）；
/// 带扩展名形式（如 `CON.txt`）同样指向设备。
fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    let digits_1_to_9 = |prefix: &str| {
        stem.len() == prefix.len() + 1
            && stem.starts_with(prefix)
            && stem.as_bytes()[prefix.len()].is_ascii_digit()
            && stem.as_bytes()[prefix.len()] != b'0'
    };
    stem == "CON"
        || stem == "PRN"
        || stem == "AUX"
        || stem == "NUL"
        || digits_1_to_9("COM")
        || digits_1_to_9("LPT")
}

fn has_windows_device_component(path: &Path) -> bool {
    path.components().any(|component| match component {
        std::path::Component::Normal(name) => {
            name.to_str().map(is_windows_device_name).unwrap_or(false)
        }
        _ => false,
    })
}

fn has_parent_component(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
}

/// 形如 `scheme:` 的前缀（含 `javascript:` 与驱动器相对 `C:x`），
/// 相对路径出现时会让 join 脱离文档目录，需拒绝。
fn looks_like_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    let mut has_colon = false;
    for ch in chars {
        if ch == ':' {
            has_colon = true;
            break;
        }
        if !(ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.')) {
            return false;
        }
    }
    has_colon
}

/// 预览链接是否允许交给系统打开：仅放行 http/https/mailto，
/// 拒绝相对路径、`file:`、`javascript:` 等，防止不可信文档读取本地文件。
fn is_openable_link(target: &str) -> bool {
    let target = target.trim();
    if target.chars().any(|ch| ch.is_control()) {
        return false;
    }
    let lower = target.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

fn resolve_image(src: &str, base: Option<&Path>) -> Option<PathBuf> {
    if src.is_empty()
        || src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("data:")
    {
        return None;
    }
    let decoded = percent_decode(src);
    let decoded = decoded.strip_prefix("file:///").unwrap_or(&decoded);
    let path = PathBuf::from(decoded);
    if path.is_absolute() {
        // 拒绝 UNC / 设备路径（//server/share、\\server\share、\\?\...）：
        // 预览不可信文档时不应向外部主机发起 SMB 认证（NTLM 凭据外泄面）。
        let raw = path.as_os_str().to_string_lossy();
        if raw.starts_with("\\\\") || raw.starts_with("//") {
            return None;
        }
        if has_windows_device_component(&path) {
            return None;
        }
        Some(path)
    } else {
        // 相对路径只接受纯相对形式：URL 式 scheme（含驱动器相对 `C:x`）会
        // 在 join 时脱离文档目录；`..` 组件可穿越到目录之外。
        if looks_like_scheme(decoded) {
            return None;
        }
        let dir = base?;
        let joined = dir.join(path);
        if has_parent_component(&joined) || has_windows_device_component(&joined) {
            return None;
        }
        Some(joined)
    }
}

fn image_height(canvas: &mut dyn Canvas, path: &Path, width: f32, scale: f32) -> Option<f32> {
    let (iw, ih) = canvas.image_size(path)?;
    if iw == 0 || ih == 0 {
        return None;
    }
    let scaled = ih as f32 * (width / iw as f32);
    Some(scaled.max(font_floor(scale)))
}

fn font_floor(scale: f32) -> f32 {
    20.0 * scale
}

/// 代码块行号列宽度：两行及以上的代码块显示行号；返回 0 表示不显示。
fn code_gutter_width(
    canvas: &mut dyn Canvas,
    text: &str,
    font: f32,
    family: &str,
    scale: f32,
) -> f32 {
    let lines = text.split_inclusive('\n').count();
    if lines < 2 {
        return 0.0;
    }
    let digits = lines.to_string().len();
    let digit_w = canvas.text_width("0", font, Some(family), false).max(1.0);
    digits as f32 * digit_w + 8.0 * scale
}

#[allow(clippy::too_many_arguments)]
fn block_height(
    canvas: &mut dyn Canvas,
    block: &MdBlock,
    font: f32,
    scale: f32,
    width: f32,
    family: &str,
    base: Option<&Path>,
    theme: &Theme,
) -> f32 {
    match &block.kind {
        BlockKind::Heading(level) => {
            let size = heading_size(font, *level);
            let (text, runs) = rich_runs(block, 0, theme, true);
            canvas.measure_rich(&text, &runs, size, family, width) + 10.0 * scale
        }
        BlockKind::Code(_) => {
            // 长行会按宽度换行：逐行测量真实高度（与绘制保持一致，行号列占宽度）。
            let gutter = code_gutter_width(canvas, &block.text, font, family, scale);
            let code_w = (width - gutter).max(40.0);
            let mut total = 16.0 * scale;
            let mut any = false;
            for raw in block.text.split_inclusive('\n').take(2000) {
                any = true;
                let content = raw.trim_end_matches(|c| c == '\n' || c == '\r');
                let line_h = if content.is_empty() {
                    font * 1.35
                } else {
                    canvas
                        .measure_rich(content, &[], font, family, code_w)
                        .max(font * 1.35)
                };
                total += line_h;
            }
            if !any {
                total += font * 1.35;
            }
            total
        }
        BlockKind::Rule => 16.0 * scale,
        BlockKind::Image { src, alt, .. } => {
            if let Some(path) = resolve_image(src, base) {
                if let Some(height) = image_height(canvas, &path, width, scale) {
                    return height + 12.0 * scale;
                }
            }
            let placeholder = format!("[图片: {alt}]");
            canvas.measure(&placeholder, font, Some(family), false, width) + 8.0 * scale
        }
        BlockKind::ListItem { marker, .. } => {
            let marker_w = canvas.measure(marker, font, None, false, width);
            let (text, runs) = rich_runs(block, 0, theme, false);
            canvas.measure_rich(&text, &runs, font, family, (width - marker_w).max(40.0))
                + 8.0 * scale
        }
        BlockKind::Table => {
            if let Some(table) = block.table.as_ref() {
                let rows = table.rows.len() + usize::from(!table.header.is_empty());
                let row_h = font * 1.55 + 6.0 * scale;
                rows.max(1) as f32 * row_h + 6.0 * scale
            } else {
                let (text, runs) = rich_runs(block, 0, theme, false);
                canvas.measure_rich(&text, &runs, font, family, width) + 8.0 * scale
            }
        }
        _ => {
            let (text, runs) = rich_runs(block, 0, theme, false);
            canvas.measure_rich(&text, &runs, font, family, width) + 8.0 * scale
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_blocks(
    canvas: &mut dyn Canvas,
    blocks: &[MdBlock],
    heights: &[f32],
    font: f32,
    scale: f32,
    width: f32,
    left: f32,
    top: f32,
    theme: &Theme,
    family: &str,
    viewport_h: f32,
    base: Option<&Path>,
    selection: Option<(PreviewCaret, PreviewCaret)>,
    code_spans: &[Vec<HighlightSpan>],
    task_hits: &mut Vec<PreviewTaskHit>,
    link_hits: &mut Vec<PreviewLinkHit>,
) {
    let clip = rect(0.0, 0.0, width + left * 2.0, viewport_h);
    canvas.clip(clip);
    let mut y = top;
    for (index, block) in blocks.iter().enumerate() {
        let bh = heights.get(index).copied().unwrap_or(font * 1.5);
        if y + bh < 0.0 {
            y += bh;
            continue;
        }
        if y > viewport_h {
            break;
        }
        let block_sel = selection.and_then(|(start, end)| block_selection_range(index, start, end));
        match &block.kind {
            BlockKind::Heading(level) => {
                let level = (*level).clamp(1, 6);
                if let Some((text, runs, size, color)) = block_rich(block, font, theme) {
                    if let Some((start, end)) = block_sel {
                        draw_block_selection(
                            canvas, block, start, end, font, scale, width, left, y, theme, family,
                        );
                    }
                    canvas.draw_rich(&text, &runs, left, y, size, family, true, color, width);
                }
                collect_link_hits(canvas, block, font, theme, left, y, width, family, link_hits);
                if level == 1 {
                    let size = heading_size(font, level);
                    canvas.fill(
                        rect(left, y + size * 1.4, left + width * 0.4, y + size * 1.4 + 1.0),
                        theme.border,
                    );
                }
            }
            BlockKind::Code(_) => {
                canvas.fill(
                    rect(left - 6.0 * scale, y, left + width + 6.0 * scale, y + bh),
                    theme.current_line,
                );
                if let Some((start, end)) = block_sel {
                    draw_block_selection(
                        canvas, block, start, end, font, scale, width, left, y, theme, family,
                    );
                }
                let spans = code_spans.get(index).map(|v| v.as_slice()).unwrap_or(&[]);
                let gutter = code_gutter_width(canvas, &block.text, font, family, scale);
                let code_x = left + gutter;
                let code_w = (width - gutter).max(40.0);
                let mut line_y = y + 8.0 * scale;
                let mut line_start = 0usize;
                let mut line_no: usize = 1;
                for raw in block.text.split_inclusive('\n').take(2000) {
                    let content = raw.trim_end_matches(|c| c == '\n' || c == '\r');
                    let runs = code_line_runs(content, spans, line_start, theme);
                    if gutter > 0.0 {
                        // 行号右对齐画在逻辑行首行，换行续行不重复。
                        let label = line_no.to_string();
                        let label_w = canvas.text_width(&label, font, Some(family), false);
                        let x = (code_x - 4.0 * scale - label_w).max(left);
                        canvas.text(&label, x, line_y, font, Some(family), false, theme.dim, gutter);
                    }
                    // 长行按内容宽度换行，避免被视口直接裁掉。
                    let drawn = canvas.draw_rich(
                        content,
                        &runs,
                        code_x,
                        line_y,
                        font,
                        family,
                        true,
                        theme.code,
                        code_w,
                    );
                    line_start += raw.len();
                    line_no += 1;
                    line_y += drawn.max(font * 1.35);
                }
            }
            BlockKind::Rule => {
                canvas.fill(
                    rect(left, y + 8.0 * scale, left + width, y + 9.0 * scale),
                    theme.border,
                );
            }
            BlockKind::Image { src, alt, .. } => {
                let mut drawn = false;
                if let Some(path) = resolve_image(src, base) {
                    if let Some(height) = image_height(canvas, &path, width, scale) {
                        drawn = canvas.draw_image(&path, rect(left, y, left + width, y + height));
                    }
                }
                if !drawn {
                    let placeholder = format!("[图片: {alt}]");
                    let runs = vec![RichRun {
                        start: 0,
                        len: placeholder.encode_utf16().count() as u32,
                        color: theme.dim,
                        bold: false,
                        italic: true,
                        code: false,
                        underline: false,
                        strike: false,
                    }];
                    canvas.draw_rich(
                        &placeholder,
                        &runs,
                        left,
                        y,
                        font,
                        family,
                        true,
                        theme.dim,
                        width,
                    );
                }
            }
            BlockKind::Quote => {
                canvas.fill(
                    rect(left - 6.0 * scale, y, left - 3.0 * scale, y + bh - 4.0 * scale),
                    theme.accent,
                );
                if let Some((start, end)) = block_sel {
                    draw_block_selection(
                        canvas, block, start, end, font, scale, width, left, y, theme, family,
                    );
                }
                if let Some((text, runs, size, color)) = block_rich(block, font, theme) {
                    canvas.draw_rich(&text, &runs, left, y, size, family, true, color, width);
                }
                collect_link_hits(canvas, block, font, theme, left, y, width, family, link_hits);
            }
            BlockKind::ListItem { marker, .. } => {
                let is_task = block.task.is_some();
                let marker_w = if is_task {
                    0.0
                } else {
                    canvas.measure(marker, font, None, false, width)
                };
                if let Some((start, end)) = block_sel {
                    draw_block_selection(
                        canvas, block, start, end, font, scale, width, left, y, theme, family,
                    );
                }
                if let Some(task) = block.task.as_ref() {
                    task_hits.push(PreviewTaskHit {
                        x0: left,
                        y0: y,
                        x1: left + font * 1.5,
                        y1: y + font * 1.5,
                        source_start: task.source.start,
                        source_end: task.source.end,
                        checked: task.checked,
                    });
                }
                if !is_task {
                    canvas.text(marker, left, y, font, None, false, theme.dim, width);
                }
                if let Some((text, runs, size, color)) = block_rich(block, font, theme) {
                    canvas.draw_rich(
                        &text,
                        &runs,
                        left + marker_w,
                        y,
                        size,
                        family,
                        true,
                        color,
                        (width - marker_w).max(40.0),
                    );
                }
                collect_link_hits(
                    canvas,
                    block,
                    font,
                    theme,
                    left + marker_w,
                    y,
                    width,
                    family,
                    link_hits,
                );
            }
            BlockKind::Table => {
                if let Some(table) = block.table.as_ref() {
                    draw_table(
                        canvas, table, left, y, width, font, scale, theme, family, block_sel,
                        link_hits,
                    );
                } else if let Some((text, runs, size, color)) = block_rich(block, font, theme) {
                    if let Some((start, end)) = block_sel {
                        draw_block_selection(
                            canvas, block, start, end, font, scale, width, left, y, theme, family,
                        );
                    }
                    canvas.draw_rich(&text, &runs, left, y, size, family, true, color, width);
                }
            }
            BlockKind::Paragraph => {
                if let Some((start, end)) = block_sel {
                    draw_block_selection(
                        canvas, block, start, end, font, scale, width, left, y, theme, family,
                    );
                }
                if let Some((text, runs, size, color)) = block_rich(block, font, theme) {
                    canvas.draw_rich(&text, &runs, left, y, size, family, true, color, width);
                }
                collect_link_hits(canvas, block, font, theme, left, y, width, family, link_hits);
            }
        }
        y += bh;
    }
    canvas.unclip();
}

/// 富文本块（标题/引用/列表/表格/段落）的绘制文本、行内样式、字号与基色。
fn style_color(theme: &Theme, style: Style) -> u32 {
    match style {
        Style::Plain => theme.fg,
        Style::Keyword => theme.keyword,
        Style::StringLit => theme.string,
        Style::Comment => theme.comment,
        Style::Number => theme.number,
        Style::Type => theme.type_color,
        Style::Function => theme.function,
        Style::Property => theme.property,
        Style::Constant => theme.constant,
        Style::Tag => theme.tag,
        Style::Attribute => theme.attribute,
        Style::Operator => theme.operator,
        Style::Heading => theme.heading,
        Style::Link => theme.link,
        Style::Emphasis => theme.emphasis,
        Style::CodeBlock => theme.code,
        Style::Escape => theme.escape,
    }
}

fn floor_str_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// 把代码块的高亮区间裁剪到某一行，转换为 UTF-16 富文本片段。
fn code_line_runs(
    line: &str,
    spans: &[HighlightSpan],
    line_start: usize,
    theme: &Theme,
) -> Vec<RichRun> {
    let line_end = line_start + line.len();
    let mut runs: Vec<RichRun> = Vec::new();
    for span in spans {
        let start = (span.start as usize).max(line_start);
        let end = (span.end as usize).min(line_end);
        if end <= start {
            continue;
        }
        let rel_start = floor_str_boundary(line, start - line_start);
        let rel_end = floor_str_boundary(line, end - line_start);
        if rel_end <= rel_start {
            continue;
        }
        let su = line[..rel_start].encode_utf16().count() as u32;
        let eu = line[..rel_end].encode_utf16().count() as u32;
        let color = style_color(theme, span.style);
        if let Some(last) = runs.last_mut() {
            if last.start + last.len == su && last.color == color {
                last.len += eu - su;
                continue;
            }
        }
        runs.push(RichRun {
            start: su,
            len: eu - su,
            color,
            bold: false,
            italic: false,
            code: false,
            underline: false,
            strike: false,
        });
    }
    runs
}

fn table_column_count(table: &TableData) -> usize {
    table
        .header
        .len()
        .max(table.rows.iter().map(|row| row.len()).max().unwrap_or(0))
        .max(1)
}

/// 表格单元格在块文本中的 UTF-16 区间（行→单元格）。
/// block.text 的顺序是：单元格 + 两个空格分隔 + 行尾换行；末尾空白在解析时被裁掉。
fn table_cell_ranges(table: &TableData) -> Vec<Vec<(u32, u32)>> {
    let mut rows = Vec::new();
    let mut offset = 0u32;
    let has_header = !table.header.is_empty();
    let row_count = table.rows.len() + usize::from(has_header);
    for row_index in 0..row_count {
        let cells = if has_header && row_index == 0 {
            &table.header
        } else {
            &table.rows[row_index - usize::from(has_header)]
        };
        let mut ranges = Vec::with_capacity(cells.len());
        for cell in cells {
            let len: u32 = cell
                .iter()
                .map(|run| run.text.encode_utf16().count() as u32)
                .sum();
            ranges.push((offset, offset + len));
            offset += len + 2; // 单元格后的两个空格
        }
        offset += 1; // 行尾换行
        rows.push(ranges);
    }
    rows
}

fn cell_plain(cell: &[InlineRun]) -> String {
    let mut text = String::new();
    for run in cell {
        text.push_str(&run.text);
    }
    text
}

/// 表格选区的纯文本：单元格用制表符、行用换行，便于粘贴到表格软件。
fn table_selection_text(table: &TableData, from: u32, to: u32) -> String {
    if from >= to {
        return String::new();
    }
    let has_header = !table.header.is_empty();
    let ranges = table_cell_ranges(table);
    let mut lines: Vec<String> = Vec::new();
    for (row_index, row_ranges) in ranges.iter().enumerate() {
        let cells = if has_header && row_index == 0 {
            &table.header
        } else {
            &table.rows[row_index - usize::from(has_header)]
        };
        let mut pieces = Vec::new();
        for (col, &(start, end)) in row_ranges.iter().enumerate() {
            let piece_from = from.max(start);
            let piece_to = to.min(end);
            if piece_from >= piece_to {
                continue;
            }
            let Some(cell) = cells.get(col) else {
                continue;
            };
            let text = cell_plain(cell);
            pieces.push(slice_utf16(
                &text,
                piece_from - start,
                piece_to - start,
            ));
        }
        if !pieces.is_empty() {
            lines.push(pieces.join("\t"));
        }
    }
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
fn draw_table_selection(
    canvas: &mut dyn Canvas,
    table: &TableData,
    left: f32,
    top: f32,
    width: f32,
    font: f32,
    scale: f32,
    theme: &Theme,
    family: &str,
    from: u32,
    to: u32,
) {
    if from >= to {
        return;
    }
    let cols = table_column_count(table);
    let cell_w = width / cols as f32;
    let row_h = font * 1.55 + 6.0 * scale;
    let has_header = !table.header.is_empty();
    let ranges = table_cell_ranges(table);
    for (row_index, row_ranges) in ranges.iter().enumerate() {
        let cells = if has_header && row_index == 0 {
            &table.header
        } else {
            &table.rows[row_index - usize::from(has_header)]
        };
        let row_top = top + row_index as f32 * row_h;
        for (col, &(cell_start, cell_end)) in row_ranges.iter().enumerate() {
            if cell_end <= from || cell_start >= to {
                continue;
            }
            let cell_left = left + col as f32 * cell_w;
            let inner = rect(
                cell_left + 1.0 * scale,
                row_top + 1.0 * scale,
                cell_left + cell_w - 1.0 * scale,
                row_top + row_h - 1.0 * scale,
            );
            // 整格选中：直接铺满单元格内部（保留 1px 网格线）。
            if from <= cell_start && to >= cell_end {
                canvas.fill(inner, theme.selection);
                continue;
            }
            let Some(cell) = cells.get(col) else {
                continue;
            };
            let (text, runs) = cell_rich(cell, theme);
            let local_from = from.max(cell_start) - cell_start;
            let local_to = to.min(cell_end) - cell_start;
            if local_from >= local_to {
                continue;
            }
            let text_left = cell_left + 5.0 * scale;
            let rects = canvas.range_rects(
                &text,
                &runs,
                font,
                family,
                false,
                (cell_w - 10.0 * scale).max(10.0),
                local_from,
                local_to - local_from,
            );
            for r in rects {
                let x0 = (text_left + r.left).max(inner.left);
                let x1 = (text_left + r.right).min(inner.right);
                let y0 = (row_top + 3.0 * scale + r.top).max(inner.top);
                let y1 = (row_top + 3.0 * scale + r.bottom).min(inner.bottom);
                if x1 > x0 && y1 > y0 {
                    canvas.fill(rect(x0, y0, x1, y1), theme.selection);
                }
            }
        }
    }
}

fn cell_rich(cell: &[InlineRun], theme: &Theme) -> (String, Vec<RichRun>) {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut position = 0u32;
    for run in cell {
        let len = run.text.encode_utf16().count() as u32;
        if len == 0 {
            continue;
        }
        let color = if run.style.code {
            theme.code
        } else if run.style.link {
            theme.link
        } else {
            theme.fg
        };
        runs.push(RichRun {
            start: position,
            len,
            color,
            bold: run.style.bold,
            italic: run.style.italic,
            code: run.style.code,
            underline: run.style.link,
            strike: run.style.strike,
        });
        text.push_str(&run.text);
        position += len;
    }
    (text, runs)
}

/// 按列对齐计算单元格文本的 x 起点（内容超宽时退回左对齐留白）。
#[allow(clippy::too_many_arguments)]
fn cell_x(
    canvas: &mut dyn Canvas,
    text: &str,
    bold: bool,
    cell_left: f32,
    cell_w: f32,
    size: f32,
    family: &str,
    scale: f32,
    align: Align,
) -> f32 {
    let pad = 5.0 * scale;
    match align {
        Align::Center | Align::Right => {
            let w = canvas.text_width(text, size, Some(family), bold);
            let x = if align == Align::Center {
                cell_left + (cell_w - w) / 2.0
            } else {
                cell_left + cell_w - w - pad
            };
            x.max(cell_left + pad)
        }
        _ => cell_left + pad,
    }
}

/// 收集表格单元格内链接的命中矩形（绘制后调用，坐标与绘制一致）。
#[allow(clippy::too_many_arguments)]
fn collect_cell_link_hits(
    canvas: &mut dyn Canvas,
    cell: &[InlineRun],
    text: &str,
    runs: &[RichRun],
    x: f32,
    y: f32,
    size: f32,
    family: &str,
    width: f32,
    hits: &mut Vec<PreviewLinkHit>,
) {
    if !cell.iter().any(|run| run.style.link) {
        return;
    }
    let mut position = 0u32;
    for run in cell {
        let len = run.text.encode_utf16().count() as u32;
        if run.style.link {
            if let Some(target) = run.link_target.clone() {
                let rects =
                    canvas.range_rects(text, runs, size, family, false, width, position, len);
                for r in rects {
                    hits.push(PreviewLinkHit {
                        x0: x + r.left,
                        y0: y + r.top,
                        x1: x + r.right,
                        y1: y + r.bottom,
                        target: target.clone(),
                    });
                }
            }
        }
        position += len;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_table(
    canvas: &mut dyn Canvas,
    table: &TableData,
    left: f32,
    top: f32,
    width: f32,
    font: f32,
    scale: f32,
    theme: &Theme,
    family: &str,
    selection: Option<(u32, u32)>,
    link_hits: &mut Vec<PreviewLinkHit>,
) {
    let cols = table_column_count(table);
    let cell_w = width / cols as f32;
    let row_h = font * 1.55 + 6.0 * scale;
    let has_header = !table.header.is_empty();
    let rows_total = table.rows.len() + usize::from(has_header);
    let bottom = top + rows_total as f32 * row_h;
    if has_header {
        canvas.fill(rect(left, top, left + width, top + row_h), theme.current_line);
    }
    let border = theme.border;
    for r in 0..=rows_total {
        let y = top + r as f32 * row_h;
        canvas.fill(rect(left, y, left + width, y + 1.0 * scale), border);
    }
    for c in 0..=cols {
        let x = left + c as f32 * cell_w;
        canvas.fill(rect(x, top, x + 1.0 * scale, bottom), border);
    }
    if let Some((from, to)) = selection {
        draw_table_selection(
            canvas, table, left, top, width, font, scale, theme, family, from, to,
        );
    }
    let size = font;
    let align_of = |col: usize| table.aligns.get(col).copied().unwrap_or(Align::None);
    if has_header {
        let y = top + 3.0 * scale;
        for (index, cell) in table.header.iter().enumerate() {
            let cell_left = left + index as f32 * cell_w;
            let (text, runs) = cell_rich(cell, theme);
            let bold = cell.iter().any(|run| run.style.bold);
            let x = cell_x(
                canvas, &text, bold, cell_left, cell_w, size, family, scale, align_of(index),
            );
            let content_w = (cell_w - 10.0 * scale).max(10.0);
            canvas.draw_rich(&text, &runs, x, y, size, family, false, theme.heading, content_w);
            collect_cell_link_hits(
                canvas, cell, &text, &runs, x, y, size, family, content_w, link_hits,
            );
        }
    }
    for (row_index, row) in table.rows.iter().enumerate() {
        let y = top + (row_index + usize::from(has_header)) as f32 * row_h + 3.0 * scale;
        for (index, cell) in row.iter().enumerate() {
            let cell_left = left + index as f32 * cell_w;
            let (text, runs) = cell_rich(cell, theme);
            let bold = cell.iter().any(|run| run.style.bold);
            let x = cell_x(
                canvas, &text, bold, cell_left, cell_w, size, family, scale, align_of(index),
            );
            let content_w = (cell_w - 10.0 * scale).max(10.0);
            canvas.draw_rich(&text, &runs, x, y, size, family, false, theme.fg, content_w);
            collect_cell_link_hits(
                canvas, cell, &text, &runs, x, y, size, family, content_w, link_hits,
            );
        }
    }
}

fn block_rich(block: &MdBlock, font: f32, theme: &Theme) -> Option<(String, Vec<RichRun>, f32, u32)> {
    match &block.kind {
        BlockKind::Heading(level) => {
            let level = (*level).clamp(1, 6);
            let (text, runs) = rich_runs(block, theme.heading, theme, true);
            Some((text, runs, heading_size(font, level), theme.heading))
        }
        BlockKind::Quote => {
            let (text, runs) = rich_runs(block, theme.dim, theme, false);
            Some((text, runs, font, theme.dim))
        }
        BlockKind::ListItem { .. } => {
            let (text, runs) = rich_runs(block, theme.fg, theme, false);
            Some((text, runs, font, theme.fg))
        }
        BlockKind::Table => {
            let (text, runs) = rich_runs(block, theme.fg, theme, false);
            Some((text, runs, font, theme.fg))
        }
        BlockKind::Paragraph => {
            let (text, runs) = rich_runs(block, theme.fg, theme, false);
            Some((text, runs, font, theme.fg))
        }
        _ => None,
    }
}

/// 收集富文本块内链接的命中矩形（客户区坐标，与绘制参数保持一致）。
#[allow(clippy::too_many_arguments)]
fn collect_link_hits(
    canvas: &mut dyn Canvas,
    block: &MdBlock,
    font: f32,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    family: &str,
    hits: &mut Vec<PreviewLinkHit>,
) {
    if !block.runs.iter().any(|run| run.style.link) {
        return;
    }
    let Some((text, runs, size, _)) = block_rich(block, font, theme) else {
        return;
    };
    let mut dx = 0.0f32;
    if let BlockKind::ListItem { marker, .. } = &block.kind {
        dx = canvas.text_width(marker, font, None, false);
    }
    let mut position = 0u32;
    for run in &block.runs {
        let len = run.text.encode_utf16().count() as u32;
        if len > 0 && run.style.link {
            if let Some(target) = run.link_target.clone() {
                let rects = canvas.range_rects(
                    &text,
                    &runs,
                    size,
                    family,
                    true,
                    (width - dx).max(40.0),
                    position,
                    len,
                );
                for r in rects {
                    hits.push(PreviewLinkHit {
                        x0: x + dx + r.left,
                        y0: y + r.top,
                        x1: x + dx + r.right,
                        y1: y + r.bottom,
                        target: target.clone(),
                    });
                }
            }
        }
        position += len;
    }
}

fn block_selection_range(
    index: usize,
    start: PreviewCaret,
    end: PreviewCaret,
) -> Option<(u32, u32)> {
    if index < start.block || index > end.block {
        return None;
    }
    let from = if index == start.block { start.offset } else { 0 };
    let to = if index == end.block { end.offset } else { u32::MAX };
    if from >= to {
        return None;
    }
    Some((from, to))
}

/// 在块内绘制选区高亮（文本绘制之前调用，避免遮挡文字）。
#[allow(clippy::too_many_arguments)]
fn draw_block_selection(
    canvas: &mut dyn Canvas,
    block: &MdBlock,
    start: u32,
    end: u32,
    font: f32,
    scale: f32,
    width: f32,
    left: f32,
    top: f32,
    theme: &Theme,
    family: &str,
) {
    let color = theme.selection;
    if let BlockKind::Code(_) = block.kind {
        // 与绘制一致：代码文本让出左侧行号列。
        let gutter = code_gutter_width(canvas, &block.text, font, family, scale);
        let code_x = left + gutter;
        let code_w = (width - gutter).max(40.0);
        let mut line_start = 0u32;
        let mut line_y = top + 8.0 * scale;
        for line in block.text.lines().take(2000) {
            let len = line.encode_utf16().count() as u32;
            let line_end = line_start + len;
            let from = start.max(line_start);
            let to = end.min(line_end);
            if from < to {
                let rects = canvas.range_rects(
                    line,
                    &[],
                    font,
                    family,
                    true,
                    code_w,
                    from - line_start,
                    to - from,
                );
                for r in rects {
                    canvas.fill(
                        rect(code_x + r.left, line_y + r.top, code_x + r.right, line_y + r.bottom),
                        color,
                    );
                }
            }
            let line_h = if line.is_empty() {
                font * 1.35
            } else {
                canvas
                    .measure_rich(line, &[], font, family, code_w)
                    .max(font * 1.35)
            };
            line_start = line_end + 1;
            line_y += line_h;
        }
        return;
    }
    let Some((text, runs, size, _)) = block_rich(block, font, theme) else {
        return;
    };
    let text_len = text.encode_utf16().count() as u32;
    let from = start.min(text_len);
    let to = end.min(text_len);
    if from >= to {
        return;
    }
    let mut dx = 0.0;
    if let BlockKind::ListItem { marker, .. } = &block.kind {
        dx = canvas.text_width(marker, font, None, false);
    }
    let rects = canvas.range_rects(
        &text,
        &runs,
        size,
        family,
        true,
        (width - dx).max(40.0),
        from,
        to - from,
    );
    for r in rects {
        canvas.fill(
            rect(left + dx + r.left, top + r.top, left + dx + r.right, top + r.bottom),
            color,
        );
    }
}

fn window_selection(win: &PreviewWindow) -> Option<(PreviewCaret, PreviewCaret)> {
    let anchor = win.sel_anchor?;
    let focus = win.sel_focus?;
    if anchor == focus {
        return None;
    }
    Some(if anchor < focus {
        (anchor, focus)
    } else {
        (focus, anchor)
    })
}

/// 文档刷新后把旧选区夹取到新的块数与文本长度内。
fn clamp_preview_caret(caret: Option<PreviewCaret>, blocks: &[MdBlock]) -> Option<PreviewCaret> {
    let caret = caret?;
    let last = blocks.len().checked_sub(1)?;
    let block = caret.block.min(last);
    let offset = caret.offset.min(block_text_len(&blocks[block]));
    Some(PreviewCaret { block, offset })
}

fn preview_content_width(renderer: &Renderer, scale: f32) -> f32 {
    (renderer.size().0 as f32 - 48.0 * scale).max(40.0)
}

fn block_text_len(block: &MdBlock) -> u32 {
    // CSV/JSON 预览的表格块只有 table 数据、没有 block.text：
    // 选区偏移按「单元格 + 分隔符」的合成文本长度计算。
    if let BlockKind::Table = block.kind {
        if let Some(table) = block.table.as_ref() {
            let ranges = table_cell_ranges(table);
            let end = ranges
                .iter()
                .rev()
                .find_map(|row| row.last().map(|&(_, end)| end))
                .unwrap_or(0);
            return end;
        }
    }
    block.text.encode_utf16().count() as u32
}

fn slice_utf16(text: &str, start: u32, end: u32) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let from = (start as usize).min(units.len());
    let to = (end as usize).min(units.len()).max(from);
    String::from_utf16_lossy(&units[from..to])
}

/// UTF-16 偏移转为 UTF-8 字节位置（用于在块文本内找词边界）。
fn utf16_to_byte(text: &str, offset: u32) -> usize {
    let mut units = 0u32;
    for (index, ch) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += ch.len_utf16() as u32;
    }
    text.len()
}

/// 双击选词：返回块文本内按 UTF-16 计的区间（词首、词尾）。
fn word_range_at(text: &str, offset: u32) -> (u32, u32) {
    let click = utf16_to_byte(text, offset);
    let mut start = click;
    while start > 0 {
        let prev = text[..start]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
        let ch = text[prev..start].chars().next().unwrap_or('\0');
        if !feather_core::selection::is_word_char(ch) {
            break;
        }
        start = prev;
    }
    let mut end = click;
    while end < text.len() {
        let ch = text[end..].chars().next().unwrap_or('\0');
        if !feather_core::selection::is_word_char(ch) {
            break;
        }
        end += ch.len_utf8();
    }
    (
        text[..start].encode_utf16().count() as u32,
        text[..end].encode_utf16().count() as u32,
    )
}

/// 选区在纯文本剪贴板中的内容（预览窗口显示的文字，而非 Markdown 源码）。
fn selection_text(blocks: &[MdBlock], start: PreviewCaret, end: PreviewCaret) -> String {
    let mut out = String::new();
    let last = blocks.len().saturating_sub(1);
    for index in start.block..=end.block.min(last) {
        let block = &blocks[index];
        let from = if index == start.block { start.offset } else { 0 };
        let to = if index == end.block { end.offset } else { u32::MAX };
        let piece = match &block.kind {
            BlockKind::Rule => String::new(),
            BlockKind::Image { alt, .. } => format!("[图片: {alt}]"),
            BlockKind::ListItem { marker, .. } => {
                let text = slice_utf16(&block.text, from, to);
                if from == 0 {
                    format!("{marker}{text}")
                } else {
                    text
                }
            }
            BlockKind::Table if block.table.is_some() => {
                table_selection_text(block.table.as_ref().unwrap(), from, to)
            }
            _ => slice_utf16(&block.text, from, to),
        };
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&piece);
    }
    out
}

/// 选区对应的 HTML 片段，用于粘贴到富文本目标。
fn selection_html(blocks: &[MdBlock], start: PreviewCaret, end: PreviewCaret) -> String {
    let mut out = String::new();
    let last = blocks.len().saturating_sub(1);
    for index in start.block..=end.block.min(last) {
        let block = &blocks[index];
        let from = if index == start.block { start.offset } else { 0 };
        let to = if index == end.block { end.offset } else { u32::MAX };
        out.push_str(&block_html(block, from, to));
    }
    out
}

fn block_html(block: &MdBlock, from: u32, to: u32) -> String {
    match &block.kind {
        BlockKind::Heading(level) => {
            let level = (*level).clamp(1, 6);
            format!("<h{level}>{}</h{level}>", inline_html(block, from, to))
        }
        BlockKind::Code(_) => {
            let text = slice_utf16(&block.text, from, to);
            format!("<pre><code>{}</code></pre>", escape_html(&text))
        }
        BlockKind::Quote => format!("<blockquote><p>{}</p></blockquote>", inline_html(block, from, to)),
        BlockKind::Rule => "<hr>".to_string(),
        BlockKind::Image { alt, .. } => format!("<p><em>[图片: {}]</em></p>", escape_html(alt)),
        BlockKind::ListItem { marker, .. } => {
            let marker = escape_html(marker.trim_end());
            format!("<p>{marker} {}</p>", inline_html(block, from, to))
        }
        _ => format!("<p>{}</p>", inline_html(block, from, to)),
    }
}

fn inline_html(block: &MdBlock, from: u32, to: u32) -> String {
    let mut out = String::new();
    let mut position = 0u32;
    for run in &block.runs {
        let len = run.text.encode_utf16().count() as u32;
        let run_start = position;
        let run_end = position + len;
        position = run_end;
        let start = from.max(run_start);
        let end = to.min(run_end);
        if start >= end {
            continue;
        }
        let text = escape_html(&slice_utf16(&run.text, start - run_start, end - run_start));
        let mut fragment = text;
        if run.style.code {
            fragment = format!("<code>{fragment}</code>");
        }
        if run.style.bold {
            fragment = format!("<strong>{fragment}</strong>");
        }
        if run.style.italic {
            fragment = format!("<em>{fragment}</em>");
        }
        if run.style.strike {
            fragment = format!("<s>{fragment}</s>");
        }
        out.push_str(&fragment);
    }
    out
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_preview_caret, scrollbar_geometry, table_cell_ranges, table_selection_text,
        utf16_to_byte, word_range_at, PreviewCaret,
    };

    #[test]
    fn utf16_to_byte_handles_astral_units() {
        let text = "a😀b";
        assert_eq!(utf16_to_byte(text, 0), 0);
        assert_eq!(utf16_to_byte(text, 1), 1);
        assert_eq!(utf16_to_byte(text, 3), 5);
        assert_eq!(utf16_to_byte(text, 4), 6);
        assert_eq!(utf16_to_byte(text, 99), 6);
    }

    #[test]
    fn word_range_expands_ascii_and_cjk() {
        assert_eq!(word_range_at("hello world", 2), (0, 5));
        assert_eq!(word_range_at("hello world", 7), (6, 11));
        assert_eq!(word_range_at("中文 测试", 1), (0, 2));
        // 点在', '这类非单词字符上时向前收词，与编辑器双击行为一致。
        assert_eq!(word_range_at("a, b", 1), (0, 1));
    }

    #[test]
    fn word_range_offsets_are_utf16() {
        // “😀” 占两个 UTF-16 单元，词首/词尾偏移必须按 UTF-16 计。
        let text = "😀abc";
        assert_eq!(word_range_at(text, 3), (2, 5));
    }

    #[test]
    fn table_ranges_and_copy_use_grid() {
        let blocks = feather_md::parse_blocks("| a | b |\n|---|---|\n| c | d |\n");
        let table = blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .expect("table block");
        assert_eq!(
            table_cell_ranges(table),
            vec![vec![(0, 1), (3, 4)], vec![(7, 8), (10, 11)]]
        );
        assert_eq!(table_selection_text(table, 0, u32::MAX), "a\tb\nc\td");
        assert_eq!(table_selection_text(table, 3, 8), "b\nc");
    }

    #[test]
    fn csv_table_uses_synthetic_offsets() {
        let blocks = crate::preview_formats::build_preview_blocks(
            "a,b\n1,2\n",
            "csv",
            Some(std::path::Path::new("x.csv")),
        );
        let block = blocks
            .iter()
            .find(|block| matches!(block.kind, feather_md::BlockKind::Table))
            .expect("table block");
        assert!(block.text.is_empty());
        assert_eq!(super::block_text_len(block), 11);
        let table = block.table.as_ref().expect("table data");
        assert_eq!(table_selection_text(table, 0, u32::MAX), "a\tb\n1\t2");
    }

    #[test]
    fn clamp_caret_keeps_selection_after_refresh() {
        let blocks = feather_md::parse_blocks("one\n\ntwo\n");
        let caret = clamp_preview_caret(Some(PreviewCaret { block: 9, offset: 99 }), &blocks)
            .expect("clamped caret");
        assert_eq!(caret.block, blocks.len() - 1);
        assert_eq!(caret.offset, 3);
        assert!(clamp_preview_caret(None, &blocks).is_none());
    }

    #[test]
    fn scrollbar_geometry_only_when_overflowing() {
        assert!(scrollbar_geometry(100.0, 0.0, 800.0, 600.0, 1.0).is_none());
        let top = scrollbar_geometry(1200.0, 0.0, 800.0, 600.0, 1.0).expect("scrollbar");
        assert!(top.thumb_y0 < top.thumb_y1);
        let bottom = scrollbar_geometry(1200.0, 600.0, 800.0, 600.0, 1.0).expect("scrollbar");
        assert!(bottom.thumb_y1 <= bottom.y1 + 0.01);
        assert!(bottom.thumb_y0 > top.thumb_y0);
    }

    #[test]
    fn code_block_height_grows_when_wrapped() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let long = "w".repeat(200);
        let source = format!("```\n{long}\nshort\n```\n");
        let blocks = feather_md::parse_blocks(&source);
        let block = blocks
            .iter()
            .find(|block| matches!(block.kind, feather_md::BlockKind::Code(_)))
            .expect("code block");
        let theme = feather_render::Theme::dark();
        let mut canvas = feather_render::WicCanvas::new(800, 400, "Consolas").expect("canvas");
        let wide = super::block_height(
            &mut canvas, block, 14.0, 1.0, 800.0, "Consolas", None, &theme,
        );
        let narrow = super::block_height(
            &mut canvas, block, 14.0, 1.0, 120.0, "Consolas", None, &theme,
        );
        assert!(narrow > wide, "narrow={narrow} wide={wide}");
    }

    #[test]
    fn code_gutter_width_only_for_multiline() {
        let _ = unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        };
        let mut canvas = feather_render::WicCanvas::new(800, 100, "Consolas").expect("canvas");
        assert_eq!(super::code_gutter_width(&mut canvas, "let a = 1;", 14.0, "Consolas", 1.0), 0.0);
        assert_eq!(super::code_gutter_width(&mut canvas, "let a = 1;\n", 14.0, "Consolas", 1.0), 0.0);
        let wide = super::code_gutter_width(&mut canvas, "let a = 1;\nlet b = 2;\n", 14.0, "Consolas", 1.0);
        assert!(wide > 0.0, "两行代码块应显示行号列");
    }

    #[test]
    fn resolve_image_rejects_traversal_and_devices() {
        let base = std::path::Path::new("C:\\docs");
        // `..` 穿越（明文与百分号编码形式）。
        assert!(super::resolve_image("../secret.png", Some(base)).is_none());
        assert!(super::resolve_image("img/../../secret.png", Some(base)).is_none());
        assert!(super::resolve_image("img/%2e%2e/secret.png", Some(base)).is_none());
        // Windows 设备名（含带扩展名与子目录形式）。
        assert!(super::resolve_image("CON", Some(base)).is_none());
        assert!(super::resolve_image("com1.png", Some(base)).is_none());
        assert!(super::resolve_image("img/lpt9.png", Some(base)).is_none());
        // URL 式 scheme / 驱动器相对路径会脱离文档目录。
        assert!(super::resolve_image("javascript:alert(1)", Some(base)).is_none());
        assert!(super::resolve_image("C:evil.png", Some(base)).is_none());
        // 远程与 data URI 一律不加载。
        assert!(super::resolve_image("https://evil/x.png", None).is_none());
        assert!(super::resolve_image("data:image/png;base64,AAAA", None).is_none());
        // 合法相对路径与绝对路径、百分号解码仍可用。
        let ok = super::resolve_image("img/pic%20a.png", Some(base)).expect("合法相对路径");
        assert!(ok.ends_with("img\\pic a.png"));
        assert!(super::resolve_image("C:\\docs\\pic.png", None).is_some());
    }

    #[test]
    fn openable_link_whitelist() {
        assert!(super::is_openable_link("https://example.com/a?b=1"));
        assert!(super::is_openable_link("HTTP://Example.com"));
        assert!(super::is_openable_link("mailto:me@example.com"));
        // 相对路径、file、javascript、含控制字符的一律拒绝。
        assert!(!super::is_openable_link("readme.md"));
        assert!(!super::is_openable_link("file:///C:/secret.txt"));
        assert!(!super::is_openable_link("javascript:alert(1)"));
        assert!(!super::is_openable_link("https://evil.com\nx"));
    }
}
