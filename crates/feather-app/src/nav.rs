//! 导航窗格：编辑区左侧的目录树。
//!
//! 状态分两份：每个标签页各自的根目录、展开集合与滚动位置（`Tab::nav`），
//! 以及所有标签页共用的目录内容缓存（`App::nav`，按目录路径缓存并按修改时间刷新）。

use crate::app::{inside, App};
use feather_render::renderer::rect;
use feather_render::Theme;

impl App {
    /// 导航窗格是否显示：设置开启且不在全屏。
    pub fn nav_pane_visible(&self) -> bool {
        self.settings.editor.show_nav_pane && !self.fullscreen
    }

    /// 窗格宽度：固定 220 逻辑像素，且不超过窗口宽度的 40%。
    pub fn nav_pane_width(&self) -> f32 {
        if !self.nav_pane_visible() || self.window_w <= 0.0 {
            return 0.0;
        }
        (220.0 * self.scale).min(self.window_w * 0.4)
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

    /// 绘制窗格：底色与右侧分隔线。
    pub fn paint_nav_pane(&mut self, theme: &Theme) {
        let (x0, y0, x1, y1) = self.nav_pane_rect();
        if x1 <= x0 {
            return;
        }
        let _ = self
            .renderer
            .fill_rect(rect(x0, y0, x1, y1), theme.gutter_bg);
        let _ = self
            .renderer
            .fill_rect(rect(x1 - 1.0 * self.scale, y0, x1, y1), theme.border);
    }
}
