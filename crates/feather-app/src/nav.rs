//! 导航窗格：编辑区左侧的目录树。
//!
//! 状态分两份：每个标签页各自的根目录、展开集合与滚动位置（`Tab::nav`），
//! 以及所有标签页共用的目录内容缓存（`App::nav`，按目录路径缓存、按修改时间刷新）。
//!
//! 纯逻辑（扩展名过滤、排序、展开成可见行、上级目录、可丢弃判定）在
//! `feather-core::nav`；这里只做读盘、绘制与交互。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use feather_core::nav as navcore;
use feather_core::nav::NavEntry;
use feather_render::renderer::rect;
use feather_render::Theme;
use windows::core::PCWSTR;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, SetForegroundWindow, TrackPopupMenu, MF_STRING,
    TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

use crate::app::{clean_path, inside, wide, App};
use crate::types::{Focus, Tab, TabNavState};

/// 标签页是否可丢弃（供「在当前页打开」判断）：空的未命名文档，或没有未保存修改
/// 且从未编辑过（撤销栈与重做栈都为空）。
pub(crate) fn tab_discardable_for(tab: &Tab) -> bool {
    navcore::tab_discardable(
        tab.doc.is_dirty(),
        tab.doc.path.is_none(),
        tab.doc.buffer.len(),
        tab.doc.undo.can_undo(),
        tab.doc.undo.can_redo(),
    )
}

/// 窗格顶部固定两行：当前根目录路径、上级目录入口。
const HEADER_ROWS: f32 = 2.0;

/// 一个目录的缓存：读取时的目录修改时间、过滤排序后的条目，以及读取是否失败。
struct NavListing {
    mtime: Option<SystemTime>,
    entries: Vec<NavEntry>,
    /// 上一次读取失败（目录不存在或无权限）：缓存保留失败标记，避免每帧重试。
    failed: bool,
}

/// 窗格里一行对应的动作。
#[derive(Clone, Debug)]
pub enum NavHit {
    /// 上级目录行：目标目录。
    Up(PathBuf),
    /// 文件夹行；第二个字段表示能否展开（符号链接、目录联接点不可展开）。
    Dir(PathBuf, bool),
    /// 文件行。
    File(PathBuf),
}

/// 窗格的全局状态：目录缓存、格式集合、命中区与一次性刷新标记。
#[derive(Default)]
pub struct NavPaneState {
    listings: HashMap<PathBuf, NavListing>,
    /// 允许显示的扩展名（文件关联格式表 ∪ 语言配置），配置重载时清空。
    allowed: Option<HashSet<String>>,
    /// 上次显示的根目录（未命名标签页沿用）。
    last_root: Option<PathBuf>,
    /// 当前帧的命中区（绘制时写入，点击时读取）。
    hits: Vec<((f32, f32, f32, f32), NavHit)>,
    /// 窗口重新获得焦点后强制刷新一次。
    force: bool,
    /// 下一次绘制把滚动位置定位到该行（点「上级目录」后定位原目录）。
    reveal: Option<PathBuf>,
    /// 正在拖动分隔线调整宽度。
    resize_drag: bool,
    /// 正在拖动窗格滚动条。
    scroll_drag: bool,
    /// 鼠标悬停的行（文件夹或文件）。
    hover: Option<PathBuf>,
}

impl NavPaneState {
    /// 配置重载后清空格式集合与目录缓存（扩展名过滤可能变化）。
    pub fn clear_format_cache(&mut self) {
        self.allowed = None;
        self.listings.clear();
    }
}

/// 窗格滚动条的几何与当前比例。
#[derive(Clone, Copy)]
pub struct NavScrollbarState {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
    pub thumb_y: f32,
    pub thumb_h: f32,
    pub max_scroll: f32,
}

/// 由内容/视口/滚动计算滚动条几何；内容未超出视口时返回 None。
fn nav_scrollbar_geometry(
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    content_h: f32,
    viewport_h: f32,
    scroll: f32,
    scale: f32,
) -> Option<NavScrollbarState> {
    if content_h <= viewport_h + 0.5 || y1 <= y0 {
        return None;
    }
    let track_h = (y1 - y0).max(1.0);
    let max_scroll = (content_h - viewport_h).max(1.0);
    let (offset, thumb_h) =
        navcore::scroll_thumb(content_h, viewport_h, scroll, track_h, 24.0 * scale);
    Some(NavScrollbarState {
        x0,
        x1,
        y0,
        y1,
        thumb_y: y0 + offset,
        thumb_h,
        max_scroll,
    })
}

impl App {
    /// 导航窗格是否显示：设置开启且不在全屏。
    pub fn nav_pane_visible(&self) -> bool {
        self.settings.editor.show_nav_pane && !self.fullscreen
    }

    /// 窗格宽度：设置中的宽度（逻辑像素，钳制到 150–480），且不超过窗口宽度的 40%。
    pub fn nav_pane_width(&self) -> f32 {
        if !self.nav_pane_visible() || self.window_w <= 0.0 {
            return 0.0;
        }
        let logical = self.settings.editor.nav_pane_width.clamp(150.0, 480.0);
        (logical * self.scale).min(self.window_w * 0.4)
    }

    /// 窗格矩形（客户区坐标）：左、上、右、下。
    pub fn nav_pane_rect(&self) -> (f32, f32, f32, f32) {
        let right = self.nav_pane_width();
        let top = self.tab_bar_height() + self.menu_bar_height();
        let bottom = (self.window_h - self.status_height()).max(top);
        (0.0, top, right, bottom)
    }

    /// 鼠标是否落在窗格上（用于把 I 形光标换成箭头）。
    pub fn nav_pane_hit(&self, x: f32, y: f32) -> bool {
        let r = self.nav_pane_rect();
        r.2 > r.0 && inside(x, y, r)
    }

    /// 鼠标是否落在分隔线（窗格右缘 ±3 像素）上：用于调整宽度与改变光标。
    pub fn nav_resize_hit(&self, x: f32, y: f32) -> bool {
        if !self.nav_pane_visible() {
            return false;
        }
        let (_, y0, x1, y1) = self.nav_pane_rect();
        let edge = 3.0 * self.scale;
        x >= x1 - edge && x <= x1 + edge && y >= y0 && y <= y1
    }

    /// 分隔线拖动中：按横坐标更新窗格宽度（逻辑像素，钳制到 150–480）。
    fn nav_resize_to(&mut self, x: f32) {
        let logical = (x / self.scale).clamp(150.0, 480.0);
        if (logical - self.settings.editor.nav_pane_width).abs() > 0.01 {
            self.settings.editor.nav_pane_width = logical;
            self.invalidate();
        }
    }

    /// 鼠标拖动（分隔线或窗格滚动条）中：更新并返回 true。
    pub fn nav_mouse_move(&mut self, x: f32, y: f32) -> bool {
        if self.nav.resize_drag {
            self.nav_resize_to(x);
            return true;
        }
        if self.nav.scroll_drag {
            self.nav_scroll_drag_to(y);
            return true;
        }
        false
    }

    /// 松开鼠标：结束拖动；调整过分隔线宽度时写回设置。
    pub fn nav_on_mouse_up(&mut self) {
        if self.nav.resize_drag {
            // 拖动过程中只改内存，松开时统一写盘，避免每移动一像素写一次配置。
            self.nav.resize_drag = false;
            self.save_settings_file();
        }
        self.nav.scroll_drag = false;
    }

    /// 更新悬停行（仅在非拖动状态下调用）。
    pub fn nav_hover_update(&mut self, x: f32, y: f32) {
        let next = if self.nav_pane_visible() && self.nav_pane_hit(x, y) {
            self.nav
                .hits
                .iter()
                .find(|(r, _)| inside(x, y, *r))
                .and_then(|(_, hit)| match hit {
                    NavHit::Dir(path, _) | NavHit::File(path) => Some(path.clone()),
                    NavHit::Up(_) => None,
                })
        } else {
            None
        };
        if next != self.nav.hover {
            self.nav.hover = next;
            self.invalidate();
        }
    }

    /// 鼠标离开窗口：清掉悬停高亮。
    pub fn nav_clear_hover(&mut self) {
        if self.nav.hover.take().is_some() {
            self.invalidate();
        }
    }

    /// 允许显示的扩展名集合：文件关联格式表与所有语言配置声明扩展名的并集。
    fn nav_build_allowed(&mut self) {
        let mut set = HashSet::new();
        for format in &self.assoc_formats {
            for ext in &format.extensions {
                set.insert(ext.to_ascii_lowercase());
            }
        }
        for spec in self.langs.all() {
            for ext in &spec.extensions {
                set.insert(ext.to_ascii_lowercase());
            }
        }
        self.nav.allowed = Some(set);
    }

    /// 带隐藏或系统属性的条目不显示；其他平台按点开头隐藏。
    fn nav_hidden(entry: &std::fs::DirEntry) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
            const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
            match entry.metadata() {
                Ok(meta) => {
                    meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
                }
                Err(_) => false,
            }
        }
        #[cfg(not(windows))]
        {
            entry.file_name().to_string_lossy().starts_with('.')
        }
    }

    /// 读取一个目录并写入缓存；目录不可读时移除缓存并返回 false。
    fn nav_reload_dir(&mut self, dir: &Path) -> bool {
        if self.nav.allowed.is_none() {
            self.nav_build_allowed();
        }
        let allowed = self.nav.allowed.clone().unwrap_or_default();
        let mtime = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
        let Ok(read) = std::fs::read_dir(dir) else {
            // 保留失败标记：绘制时显示「无法访问此目录」，不在每帧重试。
            self.nav.listings.insert(
                dir.to_path_buf(),
                NavListing {
                    mtime: None,
                    entries: Vec::new(),
                    failed: true,
                },
            );
            return false;
        };
        let mut entries = Vec::new();
        for item in read.flatten() {
            let Ok(file_type) = item.file_type() else {
                continue;
            };
            if Self::nav_hidden(&item) {
                continue;
            }
            let is_dir = file_type.is_dir();
            entries.push(NavEntry::new(
                item.path(),
                item.file_name().to_string_lossy().into_owned(),
                is_dir,
                is_dir && !file_type.is_symlink(),
            ));
        }
        let entries = navcore::filter_sort(entries, &allowed);
        self.nav.listings.insert(
            dir.to_path_buf(),
            NavListing {
                mtime,
                entries,
                failed: false,
            },
        );
        true
    }

    /// 窗口重新获得焦点：下一次定时刷新检查所有已展开目录。
    pub fn nav_on_activate(&mut self) {
        self.nav.force = true;
    }

    /// 当前标签页的根目录。
    pub fn nav_root(&mut self) -> Option<PathBuf> {
        self.nav_root_for(self.active)
    }

    /// 指定标签页的根目录；尚未确定的按「文件所在目录 → 上一标签页的目录 → 回退链」
    /// 确定并记住（FR-5.2、FR-5.3）。
    pub(crate) fn nav_root_for(&mut self, idx: usize) -> Option<PathBuf> {
        if let Some(root) = self.tabs.get(idx).and_then(|t| t.nav.root.clone()) {
            self.nav.last_root = Some(root.clone());
            return Some(root);
        }
        let file_dir = self
            .tabs
            .get(idx)
            .and_then(|t| t.doc.path.as_ref())
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        let root = match file_dir {
            Some(dir) => Some(dir),
            None => self.nav.last_root.clone().or_else(|| self.nav_fallback_root()),
        };
        if let Some(root) = &root {
            if let Some(tab) = self.tabs.get_mut(idx) {
                tab.nav.root = Some(root.clone());
            }
            self.nav.last_root = Some(root.clone());
        }
        root
    }

    /// 未命名标签页且没有上一标签页目录时的回退：最近文件所在目录、用户主目录、配置目录。
    fn nav_fallback_root(&self) -> Option<PathBuf> {
        let recent = self
            .recent_files
            .first()
            .and_then(|p| p.parent())
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf);
        recent
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(PathBuf::from)
                    .filter(|d| d.is_dir())
            })
            .or_else(|| Some(self.config_dir.clone()).filter(|d| d.is_dir()))
    }

    /// 当前根目录下的可见行（含已展开子目录），附带缩进深度。
    fn nav_rows(&mut self) -> Vec<(usize, NavEntry)> {
        let Some(root) = self.nav_root() else {
            return Vec::new();
        };
        if !self.nav.listings.contains_key(&root) {
            self.nav_reload_dir(&root);
        }
        let expanded = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.expanded.clone())
            .unwrap_or_default();
        for dir in &expanded {
            if !self.nav.listings.contains_key(dir) {
                self.nav_reload_dir(dir);
            }
        }
        let lookup = |p: &Path| self.nav.listings.get(p).map(|l| l.entries.as_slice());
        navcore::visible_rows(&root, &expanded, &lookup)
            .into_iter()
            .map(|(depth, entry)| (depth, entry.clone()))
            .collect()
    }

    /// 当前窗格滚动条；内容未超出视口时返回 None。
    pub fn nav_scrollbar(&mut self) -> Option<NavScrollbarState> {
        let rows = self.nav_rows().len();
        self.nav_scrollbar_for_rows(rows)
    }

    /// 按行数计算滚动条几何（绘制与拖动共用）。
    fn nav_scrollbar_for_rows(&mut self, rows: usize) -> Option<NavScrollbarState> {
        if !self.nav_pane_visible() {
            return None;
        }
        let root = self.nav_root()?;
        let row_h = 22.0 * self.scale;
        let header = if navcore::parent_root(&root).is_some() {
            2.0
        } else {
            1.0
        };
        let (_, pane_top, pane_right, pane_bottom) = self.nav_pane_rect();
        let list_top = pane_top + row_h * header;
        let viewport = (pane_bottom - list_top).max(0.0);
        let content = rows as f32 * row_h;
        let scroll = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.scroll)
            .unwrap_or(0.0);
        let x1 = pane_right - 2.0 * self.scale;
        let x0 = x1 - 6.0 * self.scale;
        nav_scrollbar_geometry(
            x0,
            x1,
            list_top,
            pane_bottom - 2.0 * self.scale,
            content,
            viewport,
            scroll,
            self.scale,
        )
    }

    fn nav_scroll_drag_to(&mut self, y: f32) {
        let Some(sb) = self.nav_scrollbar() else {
            return;
        };
        let usable = (sb.y1 - sb.y0 - sb.thumb_h).max(1.0);
        let rel = ((y - sb.y0 - sb.thumb_h * 0.5) / usable).clamp(0.0, 1.0);
        let scroll = rel * sb.max_scroll;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.nav.scroll = scroll;
        }
        self.invalidate();
    }

    /// 目录刷新：根目录与已展开目录的修改时间变化后重新读取。
    /// 由 1 秒共享定时器与窗口焦点事件调用；窗格关闭时不做任何文件系统调用。
    pub fn nav_poll(&mut self) {
        if !self.nav_pane_visible() {
            return;
        }
        let Some(root) = self.nav_root() else {
            return;
        };
        let mut dirs = vec![root.clone()];
        if let Some(tab) = self.tabs.get(self.active) {
            for dir in &tab.nav.expanded {
                if !dirs.contains(dir) {
                    dirs.push(dir.clone());
                }
            }
        }
        let force = std::mem::take(&mut self.nav.force);
        let mut changed = false;
        let mut missing = Vec::new();
        for dir in &dirs {
            let cached = self
                .nav
                .listings
                .get(dir)
                .map(|l| (l.mtime, l.failed));
            let current = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
            let need = force
                || match cached {
                    // 上次读取失败：每秒重试一次，目录恢复后可自愈。
                    Some((_, true)) => true,
                    Some((mtime, false)) => mtime != current,
                    None => true,
                };
            if !need {
                continue;
            }
            changed = true;
            if !self.nav_reload_dir(dir) && dir != &root {
                missing.push(dir.clone());
            }
        }
        if !missing.is_empty() {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                for dir in missing {
                    tab.nav.expanded.remove(&dir);
                }
            }
        }
        if changed {
            self.invalidate();
        }
    }

    /// 文件路径变化（另存为、重命名）后同步根目录：新目录仍在根目录之下时保持，
    /// 否则重置为新目录并清空展开与滚动（FR-5.9）。
    pub fn nav_on_path_changed(&mut self, index: usize) {
        let (new_dir, root) = {
            let Some(tab) = self.tabs.get(index) else {
                return;
            };
            let Some(dir) = tab
                .doc
                .path
                .as_ref()
                .and_then(|p| p.parent())
                .map(Path::to_path_buf)
            else {
                return;
            };
            (dir, tab.nav.root.clone())
        };
        let reset = root.map(|r| !new_dir.starts_with(&r)).unwrap_or(true);
        if reset {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.nav.root = Some(new_dir.clone());
                tab.nav.expanded.clear();
                tab.nav.scroll = 0.0;
            }
        }
        if index == self.active {
            self.nav.last_root = Some(new_dir);
        }
    }

    /// 选中某行并保证它在视口内。
    fn nav_select(&mut self, path: &Path) {
        let rows = self.nav_rows();
        let Some(index) = rows.iter().position(|(_, e)| e.path == path) else {
            return;
        };
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.nav.selected = Some(path.to_path_buf());
        }
        let row_h = 22.0 * self.scale;
        let header = if self
            .nav_root()
            .is_some_and(|r| navcore::parent_root(&r).is_some())
        {
            2.0
        } else {
            1.0
        };
        let (_, pane_top, _, pane_bottom) = self.nav_pane_rect();
        let viewport = (pane_bottom - pane_top - row_h * header).max(0.0);
        let content = rows.len() as f32 * row_h;
        let top = index as f32 * row_h;
        let mut scroll = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.scroll)
            .unwrap_or(0.0);
        if top < scroll {
            scroll = top;
        } else if top + row_h > scroll + viewport {
            scroll = top + row_h - viewport;
        }
        let scroll = navcore::clamp_scroll(scroll, content, viewport);
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.nav.scroll = scroll;
        }
        self.invalidate();
    }

    /// 展开/折叠一个文件夹（鼠标与键盘共用）。
    fn nav_toggle_dir(&mut self, path: &Path) {
        let expanded = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.expanded.contains(path))
            .unwrap_or(false);
        if expanded {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.nav.expanded.remove(path);
            }
        } else {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.nav.expanded.insert(path.to_path_buf());
            }
            if !self.nav.listings.contains_key(path) {
                self.nav_reload_dir(path);
            }
        }
    }

    /// 键盘：移动选中行。
    fn nav_move_selection(&mut self, delta: isize) {
        let rows = self.nav_rows();
        if rows.is_empty() {
            return;
        }
        let selected = self
            .tabs
            .get(self.active)
            .and_then(|t| t.nav.selected.clone());
        let index = selected.and_then(|p| rows.iter().position(|(_, e)| e.path == p));
        let next = match index {
            Some(i) => (i as isize + delta).clamp(0, rows.len() as isize - 1) as usize,
            None if delta > 0 => 0,
            None => rows.len() - 1,
        };
        let path = rows[next].1.path.clone();
        self.nav_select(&path);
    }

    /// 键盘：回车/空格——文件夹展开或折叠，文件在当前页打开。
    fn nav_activate_selection(&mut self) {
        let rows = self.nav_rows();
        let selected = self
            .tabs
            .get(self.active)
            .and_then(|t| t.nav.selected.clone());
        let Some(path) = selected else {
            if let Some((_, first)) = rows.first() {
                let path = first.path.clone();
                self.nav_select(&path);
            }
            return;
        };
        let Some((_, entry)) = rows.iter().find(|(_, e)| e.path == path) else {
            return;
        };
        if entry.is_dir {
            if entry.expandable {
                self.nav_toggle_dir(&path);
                self.invalidate();
            }
        } else {
            self.open_in_active_tab(path.clone());
            if let Some(tab) = self.tab_mut() {
                tab.nav.selected = Some(path);
            }
            // 键盘浏览：打开后仍留在窗格，便于继续上下移动。
            self.focus = Focus::Nav;
            self.invalidate();
        }
    }

    /// 键盘：左方向键——已展开则折叠，否则选到上级行。
    fn nav_collapse_or_parent(&mut self) {
        let rows = self.nav_rows();
        let selected = self
            .tabs
            .get(self.active)
            .and_then(|t| t.nav.selected.clone());
        let Some(path) = selected else {
            return;
        };
        let expanded = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.expanded.contains(&path))
            .unwrap_or(false);
        if expanded {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.nav.expanded.remove(&path);
            }
            self.invalidate();
            return;
        }
        if let Some(parent) = path.parent() {
            if rows.iter().any(|(_, e)| e.path == parent) {
                let parent = parent.to_path_buf();
                self.nav_select(&parent);
            }
        }
    }

    /// 键盘：右方向键——展开选中的文件夹。
    fn nav_expand_selected(&mut self) {
        let rows = self.nav_rows();
        let selected = self
            .tabs
            .get(self.active)
            .and_then(|t| t.nav.selected.clone());
        let Some(path) = selected else {
            return;
        };
        let expanded = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.expanded.contains(&path))
            .unwrap_or(false);
        if expanded {
            return;
        }
        if let Some((_, entry)) = rows.iter().find(|(_, e)| e.path == path) {
            if entry.is_dir && entry.expandable {
                self.nav_toggle_dir(&path);
                self.invalidate();
            }
        }
    }

    /// 窗格持有键盘焦点时的按键；返回 false 表示交给全局快捷键处理。
    pub fn on_nav_key(&mut self, vk: u16, shift: bool, ctrl: bool, alt: bool) -> bool {
        if ctrl || alt {
            return false;
        }
        let _ = shift;
        match vk {
            0x1B => {
                self.focus = Focus::Editor;
                self.invalidate();
                true
            }
            0x26 => {
                self.nav_move_selection(-1);
                true
            }
            0x28 => {
                self.nav_move_selection(1);
                true
            }
            0x25 => {
                self.nav_collapse_or_parent();
                true
            }
            0x27 => {
                self.nav_expand_selected();
                true
            }
            0x24 => {
                let rows = self.nav_rows();
                if let Some((_, first)) = rows.first() {
                    let path = first.path.clone();
                    self.nav_select(&path);
                }
                true
            }
            0x23 => {
                let rows = self.nav_rows();
                if let Some((_, last)) = rows.last() {
                    let path = last.path.clone();
                    self.nav_select(&path);
                }
                true
            }
            0x0D | 0x20 => {
                self.nav_activate_selection();
                true
            }
            _ => false,
        }
    }

    /// 文件在「文件关联」表中对应的图标路径（缺失时返回 None）。
    fn nav_file_icon(&self, path: &Path) -> Option<PathBuf> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let format = self
            .assoc_formats
            .iter()
            .find(|f| f.extensions.iter().any(|e| e.to_ascii_lowercase() == ext))?;
        self.resolve_assoc_icon(&format.icon)
    }

    /// 路径行过长时保留结尾，开头用 … 省略。
    fn nav_elide_left(&mut self, text: &str, font: f32, family: &str, max_w: f32) -> String {
        let fits = |this: &mut Self, s: &str| {
            this.renderer
                .measure_text(s, font, Some(family), false)
                .unwrap_or(f32::MAX)
                <= max_w
        };
        if fits(self, text) {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        let mut best = "…".to_string();
        while lo <= hi {
            let mid = (lo + hi) / 2;
            let mut candidate = String::from("…");
            candidate.extend(chars[chars.len() - mid..].iter());
            if fits(self, &candidate) {
                best = candidate;
                lo = mid + 1;
            } else if mid == 0 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        best
    }

    /// 绘制窗格：路径行、上级目录行、目录树与空状态提示。
    pub fn paint_nav_pane(&mut self, theme: &Theme) {
        let (x0, y0, x1, y1) = self.nav_pane_rect();
        if x1 <= x0 {
            return;
        }
        let scale = self.scale;
        let row_h = 22.0 * scale;
        let font = 12.5 * scale;
        let pad = 8.0 * scale;
        let indent = 14.0 * scale;
        let avail = (x1 - x0 - pad * 2.0).max(10.0);
        let _ = self
            .renderer
            .fill_rect(rect(x0, y0, x1, y1), theme.gutter_bg);
        let _ = self
            .renderer
            .fill_rect(rect(x1 - 1.0 * scale, y0, x1, y1), theme.border);
        self.nav.hits.clear();

        let Some(root) = self.nav_root() else {
            let _ = self.renderer.draw_text(
                "没有可显示的目录",
                x0 + pad,
                y0 + (row_h - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                avail,
            );
            return;
        };

        // 路径行
        let path_text = self.nav_elide_left(&clean_path(&root), font, "Segoe UI", avail);
        let _ = self.renderer.draw_text(
            &path_text,
            x0 + pad,
            y0 + (row_h - font * 1.3) * 0.5,
            font,
            Some("Segoe UI"),
            false,
            theme.dim,
            &[],
            avail,
        );

        // 上级目录行（到盘符根、共享根为止）
        let mut list_top = y0 + row_h;
        if let Some(parent) = navcore::parent_root(&root) {
            let cy = list_top + row_h * 0.5;
            let ax = x0 + pad;
            let _ = self
                .renderer
                .draw_line_seg(ax + 2.0 * scale, cy, ax + 9.0 * scale, cy, theme.dim, 1.2 * scale);
            let _ = self.renderer.draw_line_seg(
                ax + 2.0 * scale,
                cy,
                ax + 6.0 * scale,
                cy - 4.0 * scale,
                theme.dim,
                1.2 * scale,
            );
            let _ = self.renderer.draw_line_seg(
                ax + 2.0 * scale,
                cy,
                ax + 6.0 * scale,
                cy + 4.0 * scale,
                theme.dim,
                1.2 * scale,
            );
            let _ = self.renderer.draw_text(
                "上级目录",
                ax + 14.0 * scale,
                list_top + (row_h - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                theme.fg,
                &[],
                avail,
            );
            self.nav
                .hits
                .push(((x0, list_top, x1, list_top + row_h), NavHit::Up(parent)));
            list_top += row_h;
        }

        // 目录树
        let rows = self.nav_rows();
        let viewport = (y1 - list_top).max(0.0);
        let content_h = rows.len() as f32 * row_h;
        let mut tab_nav = self
            .tabs
            .get(self.active)
            .map(|t| t.nav.clone())
            .unwrap_or_else(TabNavState::default);
        let mut scroll = navcore::clamp_scroll(tab_nav.scroll, content_h, viewport);
        // 点「上级目录」后把视图定位到刚离开的文件夹所在行。
        if let Some(target) = self.nav.reveal.take() {
            if let Some(index) = rows.iter().position(|(_, e)| e.path == target) {
                scroll = navcore::clamp_scroll(index as f32 * row_h, content_h, viewport);
            }
        }
        if (scroll - tab_nav.scroll).abs() > 0.01 {
            tab_nav.scroll = scroll;
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.nav.scroll = scroll;
            }
        }
        let root_missing = self
            .nav
            .listings
            .get(&root)
            .map(|l| l.failed)
            .unwrap_or(true);
        let current_path = self.tabs.get(self.active).and_then(|t| t.doc.path.clone());
        let selected = tab_nav.selected.clone();
        let hover = self.nav.hover.clone();

        self.renderer.push_clip(rect(x0, list_top, x1, y1));
        let mut y = list_top - scroll;
        for (depth, entry) in &rows {
            if y + row_h >= list_top && y <= y1 {
                let is_selected = selected.as_ref() == Some(&entry.path);
                if is_selected {
                    let _ = self
                        .renderer
                        .fill_rect(rect(x0, y, x1, y + row_h), theme.selection);
                } else if Some(&entry.path) == current_path.as_ref()
                    || hover.as_ref() == Some(&entry.path)
                {
                    let _ = self
                        .renderer
                        .fill_rect(rect(x0, y, x1, y + row_h), theme.hover);
                }
                let base_x = x0 + pad + *depth as f32 * indent;
                let cy = y + row_h * 0.5;
                if entry.is_dir {
                    if entry.expandable {
                        let glyph = if tab_nav.expanded.contains(&entry.path) {
                            "▾"
                        } else {
                            "▸"
                        };
                        let _ = self.renderer.draw_text(
                            glyph,
                            base_x,
                            y + (row_h - font * 1.3) * 0.5,
                            font * 0.9,
                            Some("Segoe UI"),
                            false,
                            theme.dim,
                            &[],
                            12.0 * scale,
                        );
                    }
                    // 文件夹图标：圆角矩形加顶部小舌。
                    let fx = base_x + 12.0 * scale;
                    let _ = self.renderer.draw_round_rect(
                        rect(fx, cy - 4.5 * scale, fx + 12.0 * scale, cy + 4.5 * scale),
                        2.0 * scale,
                        theme.dim,
                        1.0 * scale,
                    );
                    let _ = self.renderer.draw_line_seg(
                        fx + 1.0 * scale,
                        cy - 6.0 * scale,
                        fx + 6.0 * scale,
                        cy - 6.0 * scale,
                        theme.dim,
                        1.0 * scale,
                    );
                } else {
                    // 文件图标：优先用「文件关联」里的格式图标，缺失时画通用文件字形。
                    let fx = base_x + 11.0 * scale;
                    let icon_rect = rect(fx, cy - 7.0 * scale, fx + 14.0 * scale, cy + 7.0 * scale);
                    let shown = self
                        .nav_file_icon(&entry.path)
                        .is_some_and(|icon| self.renderer.draw_image(&icon, icon_rect));
                    if !shown {
                        let _ = self.renderer.draw_rect(
                            rect(
                                fx + 2.0 * scale,
                                cy - 5.0 * scale,
                                fx + 12.0 * scale,
                                cy + 5.0 * scale,
                            ),
                            theme.dim,
                            1.0 * scale,
                        );
                        let _ = self.renderer.draw_line_seg(
                            fx + 5.0 * scale,
                            cy - 2.0 * scale,
                            fx + 9.0 * scale,
                            cy - 2.0 * scale,
                            theme.dim,
                            1.0 * scale,
                        );
                        let _ = self.renderer.draw_line_seg(
                            fx + 5.0 * scale,
                            cy + 1.0 * scale,
                            fx + 9.0 * scale,
                            cy + 1.0 * scale,
                            theme.dim,
                            1.0 * scale,
                        );
                    }
                }
                let name_x = base_x + 26.0 * scale;
                let name_avail = (x1 - name_x - pad).max(10.0);
                let name = self.elide_text(&entry.name, font, "Segoe UI", name_avail);
                let _ = self.renderer.draw_text(
                    &name,
                    name_x,
                    y + (row_h - font * 1.3) * 0.5,
                    font,
                    Some("Segoe UI"),
                    false,
                    theme.fg,
                    &[],
                    name_avail,
                );
                let hit = if entry.is_dir {
                    NavHit::Dir(entry.path.clone(), entry.expandable)
                } else {
                    NavHit::File(entry.path.clone())
                };
                self.nav.hits.push(((x0, y, x1, y + row_h), hit));
            }
            y += row_h;
        }
        self.renderer.pop_clip();

        // 滚动条：覆盖在行上，宽度与编辑器滚动条一致。
        if let Some(sb) = self.nav_scrollbar_for_rows(rows.len()) {
            let radius = (sb.x1 - sb.x0) * 0.5;
            let track = (theme.border & 0x00FF_FFFF) | 0x4000_0000;
            let thumb = (theme.accent & 0x00FF_FFFF) | 0x9900_0000;
            let _ = self
                .renderer
                .fill_round_rect(rect(sb.x0, sb.y0, sb.x1, sb.y1), radius, track);
            let _ = self.renderer.fill_round_rect(
                rect(sb.x0, sb.thumb_y, sb.x1, sb.thumb_y + sb.thumb_h),
                radius,
                thumb,
            );
        }

        if rows.is_empty() {
            let hint = if root_missing {
                "无法访问此目录"
            } else {
                "没有可显示的文件"
            };
            let _ = self.renderer.draw_text(
                hint,
                x0 + pad,
                list_top + (row_h - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                avail,
            );
        }
    }

    /// 窗格内鼠标按下：分隔线拖动、滚动条、行点击。返回 true 表示已处理。
    pub fn nav_mouse_down(&mut self, x: f32, y: f32, clicks: u8) -> bool {
        if !self.nav_pane_visible() {
            return false;
        }
        if self.nav_resize_hit(x, y) {
            self.nav.resize_drag = true;
            return true;
        }
        if !self.nav_pane_hit(x, y) {
            return false;
        }
        self.focus = Focus::Nav;
        if let Some(sb) = self.nav_scrollbar() {
            if x >= sb.x0 && x <= sb.x1 && y >= sb.y0 && y <= sb.y1 {
                self.nav.scroll_drag = true;
                self.nav_scroll_drag_to(y);
                return true;
            }
        }
        let hit = self
            .nav
            .hits
            .iter()
            .find(|(r, _)| inside(x, y, *r))
            .map(|(_, h)| h.clone());
        let Some(hit) = hit else {
            return true;
        };
        match hit {
            NavHit::Up(parent) => {
                // 双击的第二次点击不再上移。
                if clicks >= 2 {
                    return true;
                }
                let Some(old_root) = self.nav_root() else {
                    return true;
                };
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    // 原根目录折叠，其后代的展开标记保留，再次展开时恢复。
                    tab.nav.expanded.remove(&old_root);
                    tab.nav.root = Some(parent.clone());
                    tab.nav.selected = None;
                }
                self.nav.last_root = Some(parent);
                self.nav.reveal = Some(old_root);
            }
            NavHit::Dir(path, expandable) => {
                // 双击的第二次点击不再折叠；不可展开的目录（符号链接）不响应。
                if !expandable || clicks >= 2 {
                    return true;
                }
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.nav.selected = Some(path.clone());
                }
                self.nav_toggle_dir(&path);
            }
            NavHit::File(path) => {
                self.open_in_active_tab(path.clone());
                if let Some(tab) = self.tab_mut() {
                    tab.nav.selected = Some(path);
                }
                // 鼠标点文件：打开后把焦点交给编辑器，便于直接输入。
                self.focus = Focus::Editor;
            }
        }
        self.invalidate();
        true
    }

    /// 窗格内右键：文件行弹出「在新标签页打开 / 复制文件路径」。
    pub fn on_nav_rbutton(&mut self, x: f32, y: f32) {
        let hit = self
            .nav
            .hits
            .iter()
            .find(|(r, _)| inside(x, y, *r))
            .map(|(_, h)| h.clone());
        let Some(NavHit::File(path)) = hit else {
            return;
        };
        const CMD_NAV_OPEN_NEW: u16 = 0xE400;
        const CMD_NAV_COPY_PATH: u16 = 0xE401;
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let open_label = wide("在新标签页打开(&O)");
            let copy_label = wide("复制文件路径(&P)");
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_NAV_OPEN_NEW as usize,
                PCWSTR(open_label.as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_NAV_COPY_PATH as usize,
                PCWSTR(copy_label.as_ptr()),
            );
            let mut pt = POINT {
                x: x as i32,
                y: y as i32,
            };
            let _ = ClientToScreen(self.hwnd, &mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            match cmd.0 as u16 {
                CMD_NAV_OPEN_NEW => self.open_path(path),
                CMD_NAV_COPY_PATH => feather_win::clipboard_set_text(&clean_path(&path)),
                _ => {}
            }
        }
    }

    /// 窗格内滚轮：滚动目录树（每格 3 行）。
    pub fn on_nav_wheel(&mut self, delta: i32) {
        let row_h = 22.0 * self.scale;
        let rows = self.nav_rows().len();
        let (_, y0, _, y1) = self.nav_pane_rect();
        let viewport = (y1 - y0 - row_h * HEADER_ROWS).max(0.0);
        let content_h = rows as f32 * row_h;
        let amount = -(delta as f32 / 120.0) * row_h * 3.0;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let next = navcore::clamp_scroll(tab.nav.scroll + amount, content_h, viewport);
            tab.nav.scroll = next;
        }
        self.invalidate();
    }
}
