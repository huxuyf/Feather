use std::time::Instant;

use feather_render::renderer::rect;
use feather_render::{Renderer, Theme};
use feather_syntax::Style;
use windows::Win32::UI::WindowsAndMessaging::IsZoomed;

use crate::app::{inside, max_scroll_offset, App, PaintRow, SettingsGeom, SettingsRowGeom};
use crate::types::{CaptureTarget, Focus, SettingControl, SettingRow, SettingsPage};

// 设置界面固定采用浅色，与 fly-island 设置窗口的视觉语言保持一致。
const SETTINGS_WINDOW: u32 = 0xFFF3F3F6;
const SETTINGS_SIDEBAR: u32 = 0xFFE8E8ED;
const SETTINGS_TEXT: u32 = 0xFF1A1A20;
/// 文本次级色：rgba(24, 24, 32, 0.72)。
const SETTINGS_TEXT_MUTED: u32 = 0xB8181820;
/// 文本弱化色：rgba(24, 24, 32, 0.52)。
const SETTINGS_TEXT_SUBTLE: u32 = 0x85181820;
/// 卡片底色：rgba(24, 24, 32, 0.04)。
const SETTINGS_CARD: u32 = 0x0A181820;
/// 边框与细分隔线：rgba(24, 24, 32, 0.06)。
const SETTINGS_BORDER: u32 = 0x0F181820;
const SETTINGS_HOVER: u32 = 0x0F181820;
const SETTINGS_ACCENT: u32 = 0xFF0071B8;
/// 侧栏当前项：rgba(116, 214, 255, 0.14)。
const SETTINGS_ACCENT_TINT: u32 = 0x2474D6FF;
/// 开关 / 滑轨的未选中底色：rgba(24, 24, 32, 0.16)。
const SETTINGS_SWITCH_OFF: u32 = 0x29181820;
/// 控件描边：rgba(24, 24, 32, 0.12)。
const SETTINGS_CONTROL_BORDER: u32 = 0x1F181820;
/// 控件底色：rgba(24, 24, 32, 0.06)。
const SETTINGS_CONTROL_BG: u32 = 0x0F181820;
const SETTINGS_THUMB_SHADOW: u32 = 0x1F000000;
/// 危险操作文字（卸载）：#C7354B。
const SETTINGS_DANGER: u32 = 0xFFC7354B;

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

fn utf16_prefix(text: &str, units: u32) -> String {
    let mut out = String::new();
    let mut used = 0u32;
    for ch in text.chars() {
        if used >= units {
            break;
        }
        out.push(ch);
        used += ch.len_utf16() as u32;
    }
    out
}

/// 标签栏 / 自绘菜单条文字用的字体（排版宽度按它测量，保证与绘制一致）。
const TAB_FONT: &str = "Segoe UI";

/// 中间省略的候选串：从头保留 `head` 个字符、从尾保留其余字符，中间用「…」代替。
/// `drop` 是丢掉的字符数（两侧各至少保留 1 个字符）。
fn ellipsis_candidate(chars: &[char], drop: usize) -> String {
    let keep = chars.len() - drop; // 两侧一共保留的字符数
    let head = (keep + 1) / 2;
    let mut s: String = chars[..head].iter().collect();
    s.push('…');
    s.extend(chars[chars.len() - (keep - head)..].iter());
    s
}

/// 长文件名中间省略：保留开头的主体与结尾的扩展名，二分出「删得最少但仍放得下」的
/// 方案。`measure` 返回排版宽度，返回 `None`（排版失败）视为放不下。
///
/// 删掉的字符越多，留下的字符就越少（后一个候选是前一个的子序列），宽度单调不增，
/// 所以要找的是「能放下的最小可删字符数」。写成「记录最后一个能放下的候选、命中就
/// 往更大处二分」会反向收敛到删得最多的那个（`S…`），加一个「●」脏标记就能把整个
/// 文件名截成几乎看不见。
fn middle_ellipsis_by<F>(label: &str, avail: f32, mut measure: F) -> String
where
    F: FnMut(&str) -> Option<f32>,
{
    let chars: Vec<char> = label.chars().collect();
    if chars.len() < 3 {
        return label.to_string();
    }
    let fits = |m: &mut F, s: &str| m(s).map(|w| w <= avail).unwrap_or(false);
    if fits(&mut measure, label) {
        return label.to_string();
    }
    if !fits(&mut measure, "…") {
        return String::new();
    }
    let mut lo = 1usize; // 原样都放不下，删 0 个（等于原样再插一个「…」）必然也放不下
    let mut hi = chars.len() - 2; // 两侧至少各留 1 个字符
    let mut best: Option<String> = None;
    while lo <= hi {
        let drop = (lo + hi) / 2;
        let candidate = ellipsis_candidate(&chars, drop);
        if fits(&mut measure, &candidate) {
            best = Some(candidate);
            hi = drop - 1;
        } else {
            lo = drop + 1;
        }
    }
    best.unwrap_or_else(|| "…".to_string())
}

/// 画一个以 (cx, cy) 为中心的「×」（标签页关闭按钮、窗口关闭按钮共用）。
fn paint_cross(renderer: &mut Renderer, cx: f32, cy: f32, arm: f32, argb: u32, width: f32) {
    let _ = renderer.draw_line_seg(cx - arm, cy - arm, cx + arm, cy + arm, argb, width);
    let _ = renderer.draw_line_seg(cx + arm, cy - arm, cx - arm, cy + arm, argb, width);
}

impl App {
    pub fn paint(&mut self) {
        self.poll_plugins();
        let (w, h) = self.renderer.size();
        let theme = self.theme.clone();
        self.renderer.begin(theme.bg);
        self.paint_tabs(&theme, w as f32);
        self.paint_menu_bar(&theme, w as f32);
        self.paint_nav_pane(&theme);
        self.paint_editor(&theme, w as f32, h as f32);
        self.paint_find_bar(&theme);
        self.paint_status(&theme, w as f32, h as f32);
        self.paint_palette(&theme, w as f32, h as f32);
        let _ = self.renderer.end();

        if self.first_paint.is_none() {
            self.first_paint = Some(Instant::now());
            if self.bench {
                let ms = self.start_time.elapsed().as_secs_f64() * 1000.0;
                let json = format!(
                    "{{\"scenario\":\"cold_empty\",\"startup_ms\":{:.1},\"first_paint_ms\":{:.1}}}",
                    ms, ms
                );
                let path = self.exe_dir.join("bench.json");
                let _ = std::fs::write(&path, &json);
                println!("{json}");
                std::process::exit(0);
            }
        }
    }

    fn paint_tabs(&mut self, theme: &Theme, w: f32) {
        let h = self.tab_bar_height();
        if h <= 0.0 {
            // 全屏或关闭「标签栏」：整体隐藏。
            return;
        }
        let _ = self.renderer.fill_rect(rect(0.0, 0.0, w, h), theme.tab_bar_bg);
        let metrics = self.tab_layout();
        // 文件名与状态后缀（脏标记 / 外部修改）分开排版：后缀不参与省略，先给它留位，
        // 只在剩下的宽度里截文件名。否则加一个「●」就可能把整个名字截成「S…」。
        let labels: Vec<(String, String, bool)> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let name = tab.doc.display_name();
                let mut suffix = String::new();
                if tab.doc.is_dirty() {
                    suffix.push_str(" ●");
                }
                if tab.external_conflict || tab.external_missing {
                    suffix.push_str(" [外部修改]");
                }
                (name, suffix, i == self.active)
            })
            .collect();
        let font = 12.5 * self.scale;
        let pad = 12.0 * self.scale;
        let show_close = self.settings.editor.show_tab_close_button;
        for (i, (left, right, active)) in metrics.iter().enumerate() {
            let (name, suffix) = labels
                .get(i)
                .map(|(n, s, _)| (n.clone(), s.clone()))
                .unwrap_or_default();
            let bg = if *active {
                theme.tab_active_bg
            } else {
                theme.tab_bg
            };
            let _ = self.renderer.fill_rect(rect(*left, 0.0, *right, h), bg);
            let color = if *active {
                theme.tab_active_fg
            } else {
                theme.tab_fg
            };
            let ty = (h - font * 1.3) * 0.5;
            // 文件名 + 状态后缀在「×」左侧的剩余区域里整体居中；放不下时只把文件名
            // 中间省略（保住扩展名，`very_na…tion.ts`），后缀照常显示。
            let text_left = left + pad;
            let text_right = if show_close {
                right - 26.0 * self.scale
            } else {
                right - pad
            };
            let avail = (text_right - text_left).max(10.0);
            let suffix_w = self.tab_text_width(&suffix, font);
            let name_avail = (avail - suffix_w).max(10.0);
            let name = if self.tab_text_width(&name, font) > name_avail {
                self.middle_ellipsis_label(&name, font, name_avail)
            } else {
                name
            };
            let name_w = self.tab_text_width(&name, font);
            let total_w = (name_w + suffix_w).min(avail);
            let tx = text_left + (avail - total_w).max(0.0) * 0.5;
            let _ = self.renderer.draw_text(
                &name,
                tx,
                ty,
                font,
                Some(TAB_FONT),
                false,
                color,
                &[],
                name_w.max(10.0),
            );
            if !suffix.is_empty() {
                let sx = tx + name_w;
                let _ = self.renderer.draw_text(
                    &suffix,
                    sx,
                    ty,
                    font,
                    Some(TAB_FONT),
                    false,
                    color,
                    &[],
                    (text_right - sx).max(1.0),
                );
            }
            if *active {
                let _ = self.renderer.fill_rect(
                    rect(*left, h - 2.0 * self.scale, *right, h),
                    theme.accent,
                );
            }
            let _ = self.renderer.fill_rect(rect(*right - 1.0, 4.0, *right, h - 4.0), theme.border);
            // 右侧「×」关闭按钮（悬停时加底色）。
            if let Some((c0, c1)) = self.tab_close_rects.get(i) {
                let cy = h * 0.5;
                if self.close_hot == Some(i) {
                    let _ = self.renderer.fill_round_rect(
                        rect(
                            c0 - 4.0 * self.scale,
                            cy - 9.0 * self.scale,
                            c1 + 4.0 * self.scale,
                            cy + 9.0 * self.scale,
                        ),
                        3.0 * self.scale,
                        theme.hover,
                    );
                }
                paint_cross(
                    &mut self.renderer,
                    (c0 + c1) * 0.5,
                    cy,
                    3.5 * self.scale,
                    color,
                    1.2 * self.scale,
                );
            }
        }
        let _ = self
            .renderer
            .fill_rect(rect(0.0, h - 1.0, w, h), theme.border);
        // 标签溢出下拉按钮（tab_layout 已写入 tab_overflow_rect）。
        if self.tab_overflow_start.is_some() {
            let (x0, y0, x1, y1) = self.tab_overflow_rect;
            let _ = self
                .renderer
                .fill_rect(rect(x0, y0 + 4.0, x0 + 1.0, y1 - 4.0), theme.border);
            let glyph = "▾";
            let gw = self
                .renderer
                .measure_text(glyph, font, None, false)
                .unwrap_or(10.0);
            let cx = (x0 + x1 - gw) * 0.5;
            let ty = (h - font * 1.3) * 0.5;
            let _ = self.renderer.draw_text(
                glyph,
                cx,
                ty,
                font,
                Some("Segoe UI"),
                false,
                theme.tab_fg,
                &[],
                (x1 - cx).max(1.0),
            );
        }
        // 最后一个标签页右侧的「＋」：新建标签页（悬停时加底色）。
        {
            let (x0, _, x1, _) = self.tab_plus_rect;
            let (cx, cy) = ((x0 + x1) * 0.5, h * 0.5);
            if self.plus_hot {
                let r = 10.0 * self.scale;
                let _ = self.renderer.fill_round_rect(
                    rect(cx - r, cy - r, cx + r, cy + r),
                    4.0 * self.scale,
                    theme.hover,
                );
            }
            let (color, width, arm) = (theme.tab_fg, 1.2 * self.scale, 4.5 * self.scale);
            let _ = self
                .renderer
                .draw_line_seg(cx - arm, cy, cx + arm, cy, color, width);
            let _ = self
                .renderer
                .draw_line_seg(cx, cy - arm, cx, cy + arm, color, width);
        }
        // 窗口控制按钮（标题栏隐藏时顶替原标题栏右侧的三个按钮）：
        // 最小化 / 最大化·还原 / 关闭。
        if self.title_bar_hidden() {
            let s = self.scale;
            let sep = w - 3.0 * App::CAPTION_BTN_W * s;
            let _ = self.renderer.fill_rect(
                rect(sep, 6.0 * s, sep + 1.0, h - 6.0 * s),
                theme.border,
            );
            let maximized = unsafe { IsZoomed(self.hwnd).as_bool() };
            let line_w = 1.0 * s;
            for (i, (x0, _, x1, _)) in self.caption_btn_rects.iter().enumerate() {
                let close = i == 2;
                // 关闭按钮悬停用系统同款的红底白字，其余按钮用主题的悬停色。
                let (bg, color) = if self.caption_hot != Some(i) {
                    (None, theme.tab_fg)
                } else if close {
                    (Some(0xFFC42B1C), 0xFFFFFFFF)
                } else {
                    (Some(theme.hover), theme.tab_fg)
                };
                if let Some(bg) = bg {
                    let _ = self.renderer.fill_rect(rect(*x0, 0.0, *x1, h), bg);
                }
                let cx = ((x0 + x1) * 0.5).round();
                let cy = h.round() * 0.5;
                let (a, b) = (5.0 * s, 2.0 * s);
                match i {
                    // 最小化：一条横线。
                    0 => {
                        let _ = self
                            .renderer
                            .draw_line_seg(cx - a, cy, cx + a, cy, color, line_w);
                    }
                    // 最大化：方框；还原：前后两个方框，前面的先用按钮底色
                    // 盖住后面的角，再描边。
                    1 if maximized => {
                        let _ = self.renderer.draw_rect(
                            rect(cx - b, cy - a, cx + a, cy + b),
                            color,
                            line_w,
                        );
                        let _ = self.renderer.fill_rect(
                            rect(
                                cx - a - line_w * 0.5,
                                cy - b - line_w * 0.5,
                                cx + b + line_w * 0.5,
                                cy + a + line_w * 0.5,
                            ),
                            bg.unwrap_or(theme.tab_bar_bg),
                        );
                        let _ = self.renderer.draw_rect(
                            rect(cx - a, cy - b, cx + b, cy + a),
                            color,
                            line_w,
                        );
                    }
                    1 => {
                        let _ = self.renderer.draw_rect(
                            rect(cx - a, cy - a, cx + a, cy + a),
                            color,
                            line_w,
                        );
                    }
                    _ => paint_cross(&mut self.renderer, cx, cy, 4.5 * s, color, line_w),
                }
            }
        }
    }

    /// 标题栏隐藏时的自绘菜单条（标签栏下方）：列出顶层菜单，点击弹出原生弹出菜单。
    fn paint_menu_bar(&mut self, theme: &Theme, w: f32) {
        let h = self.menu_bar_height();
        if h <= 0.0 {
            return;
        }
        let top = self.tab_bar_height();
        let s = self.scale;
        let _ = self
            .renderer
            .fill_rect(rect(0.0, top, w, top + h), theme.tab_bar_bg);
        let font = 12.5 * s;
        let ty = top + (h - font * 1.3) * 0.5;
        let titles = Self::MENU_BAR_TITLES;
        self.layout_menu_items();
        let items = self.menu_item_rects.clone();
        for (i, ((x0, x1), title)) in items.iter().zip(titles.iter()).enumerate() {
            if self.menu_open == Some(i) || self.menu_hover == Some(i) || self.menu_press == Some(i) {
                let _ = self.renderer.fill_round_rect(
                    rect(*x0, top + 3.0 * s, *x1, top + h - 3.0 * s),
                    4.0 * s,
                    theme.hover,
                );
            }
            let _ = self.renderer.draw_text(
                title,
                x0 + 10.0 * s,
                ty,
                font,
                Some("Segoe UI"),
                false,
                theme.tab_active_fg,
                &[],
                (x1 - x0 - 20.0 * s).max(1.0),
            );
        }
        let _ = self
            .renderer
            .fill_rect(rect(0.0, top + h - 1.0, w, top + h), theme.border);
    }

    /// 标签文字（文件名 / 状态后缀）的排版宽度，与绘制同字体同字号。
    fn tab_text_width(&mut self, text: &str, font: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.renderer
            .measure_text(text, font, Some(TAB_FONT), false)
            .unwrap_or(0.0)
    }

    /// 长文件名中间省略：保留开头的文件名主体与结尾的扩展名（见 [`middle_ellipsis_by`]）。
    fn middle_ellipsis_label(&mut self, label: &str, font: f32, avail: f32) -> String {
        let renderer = &mut self.renderer;
        middle_ellipsis_by(label, avail, |s| {
            renderer.measure_text(s, font, Some(TAB_FONT), false).ok()
        })
    }

    fn paint_editor(&mut self, theme: &Theme, _w: f32, h: f32) {
        if self.tabs.is_empty() {
            return;
        }
        let active = self.active;
        let layout = self.editor_layout();
        let font = self.font_px();
        let line_h = self.line_height();
        let pad = self.edge_padding();
        let family = self.settings.font.family.clone();
        let show_ln = self.settings.editor.show_line_numbers;
        let hl_current = self.settings.editor.highlight_current_line;
        let focus_editor = self.focus == Focus::Editor;
        let caret_on = self.caret_on;
        let word_wrap = self.settings.editor.word_wrap;
        let current_match = self.find.current;
        let width = (layout.editor_right - layout.text_left - pad).max(40.0);

        let markdown = self.tabs[active].doc.language == "markdown";
        // 先算可折叠区间：代际变化时 fold_ranges() 会把现有折叠对齐过去，
        // 随后读到的 folds 才是本帧的最终状态。
        let fold_ranges = self.fold_ranges();
        let folds = self.tabs[active].folds.clone();
        self.fold_hits.clear();

        // 软换行：先把滚动位置钳回内容范围再取绘制行，这一帧就直接画对。
        // （编辑让内容变短、或会话恢复的状态过期时，残留偏移会把末行顶到视口顶端。）
        if word_wrap {
            self.clamp_wrap_scroll();
        }

        let rows: Vec<PaintRow> = self.build_paint_rows(width);
        let caret_info = if word_wrap && focus_editor {
            Some(self.caret_visual(active, width))
        } else {
            None
        };
        let bracket_ranges = if focus_editor {
            self.bracket_highlight_ranges()
        } else {
            Vec::new()
        };
        let show_occurrences = !(self.find.active && !self.find.query.is_empty());
        let indent_guides = self.settings.editor.indent_guides;
        let show_invisibles = self.settings.editor.show_invisibles;
        // 空格步进宽度（绘制空格点用，一次测量逐格步进，避免每格测量）。
        let space_w = if show_invisibles {
            self.renderer
                .measure_text(" ", font, Some(&family), false)
                .unwrap_or(0.0)
                .max(1.0)
        } else {
            0.0
        };
        let indent_tab_width = self
            .editor_cfg(&self.tabs[active].doc.language)
            .tab_width
            .max(1);

        // 更新可见区高亮缓存（阈值由 settings.files.large_file_highlight_limit_mb 控制）
        if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
            let limit_mb = self.settings.files.large_file_highlight_limit_mb.max(1);
            if self.tabs[active].doc.highlight_enabled(limit_mb) {
                let start = self.tabs[active].doc.buffer.line_start(first.line);
                let end = self.tabs[active].doc.buffer.line_end(last.line);
                let generation = self.tabs[active].doc.buffer.generation();
                let need = {
                    let tab = &self.tabs[active];
                    tab.hl_window != (start, end) || tab.hl_generation != generation
                };
                if need {
                    {
                        let tab = &mut self.tabs[active];
                        if tab.text_cache.as_ref().map(|(g, _)| *g) != Some(generation) {
                            let text = tab.doc.text();
                            tab.text_cache = Some((generation, text));
                        }
                    }
                    let spans = {
                        let tab = &self.tabs[active];
                        let text = tab
                            .text_cache
                            .as_ref()
                            .map(|(_, t)| t.as_str())
                            .unwrap_or("");
                        let langs = &self.langs;
                        tab.syntax.spans_with(
                            text,
                            start,
                            end,
                            Some(&|marker| langs.resolve_fence(marker)),
                        )
                    };
                    let tab = &mut self.tabs[active];
                    tab.highlights = spans;
                    tab.hl_window = (start, end);
                    tab.hl_generation = generation;
                }
            }
        }

        // 背景与行号槽
        let _ = self.renderer.fill_rect(
            rect(
                layout.editor_left,
                layout.editor_top,
                layout.editor_right,
                layout.editor_bottom,
            ),
            theme.bg,
        );
        // 背景与行号槽；折叠列常驻（隐藏行号时仍单独占一列）
        let gutter_right = if show_ln {
            layout.gutter_left + layout.gutter_w
        } else if layout.fold_w > 0.0 {
            layout.gutter_left + layout.fold_w
        } else {
            layout.gutter_left
        };
        if gutter_right > layout.gutter_left {
            let _ = self.renderer.fill_rect(
                rect(
                    layout.gutter_left,
                    layout.editor_top,
                    gutter_right,
                    layout.editor_bottom,
                ),
                theme.gutter_bg,
            );
        }

        let tab = &self.tabs[active];
        let sel_range = tab.sel.range();
        let cursor_head = tab.sel.head;
        let cursor_line = tab.cursor_line();
        let scroll_x = if word_wrap { 0.0 } else { tab.scroll_x };
        let text_x_base = layout.text_left - scroll_x;

        // 拖放指示线定位：投放点所在可视行的行内 UTF-16 列。
        let text_drag_active = self.text_drag.active;
        let (text_drag_line, text_drag_col) = if text_drag_active {
            let drop = self.text_drag.drop.unwrap_or(0);
            let line = tab.doc.buffer.line_of_byte(drop);
            let col = drop.saturating_sub(tab.doc.buffer.line_start(line));
            let col = col.min(tab.doc.buffer.line_end(line) - tab.doc.buffer.line_start(line));
            let col = tab.doc.buffer.utf16_col(line, col);
            // 软换行时只对投放点真正落在的折行段画线。
            (line, col)
        } else {
            (usize::MAX, 0u32)
        };

        self.renderer.push_clip(rect(
            layout.gutter_left,
            layout.editor_top,
            layout.editor_right,
            layout.editor_bottom,
        ));

        for row in &rows {
            let line = row.line;
            let line_start = tab.doc.buffer.line_start(line);
            let content_end = tab.doc.buffer.line_content_end(line);
            let row_text = tab.doc.buffer.byte_slice(row.start, row.end);
            let base_u = tab
                .doc
                .buffer
                .utf16_col(line, row.start.saturating_sub(line_start));
            let to_u = |byte: usize| -> u32 {
                tab.doc
                    .buffer
                    .utf16_col(line, byte.saturating_sub(line_start))
                    .saturating_sub(base_u)
            };
            let y = row.y;

            if hl_current && line == cursor_line {
                let _ = self.renderer.fill_rect(
                    rect(layout.editor_left, y, layout.editor_right, y + line_h),
                    theme.current_line,
                );
            }

            // 缩进参考线（仅物理行首，换行延续行不画）。
            if indent_guides && row.first && row.start < content_end {
                let head_text = tab.doc.buffer.byte_slice(line_start, content_end);
                let bytes = head_text.as_bytes();
                let mut byte_index = 0usize;
                let mut columns = 0usize;
                while byte_index < bytes.len() {
                    let step = match bytes[byte_index] {
                        b' ' => 1,
                        b'\t' => indent_tab_width,
                        _ => break,
                    };
                    columns += step;
                    byte_index += 1;
                    if columns % indent_tab_width != 0 {
                        continue;
                    }
                    let su = to_u(line_start + byte_index);
                    let x = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                            .unwrap_or(0.0);
                    if x > layout.text_left - 1.0 {
                        let _ = self.renderer.draw_line_seg(
                            x,
                            y,
                            x,
                            y + line_h,
                            theme.indent_guide,
                            1.0,
                        );
                    }
                }
            }

            // 查找命中
            if !tab.matches.is_empty() && row.end > row.start {
                let first = tab.matches.partition_point(|m| m.1 <= row.start);
                for (i, (ms, me)) in tab.matches.iter().enumerate().skip(first) {
                    if *ms >= row.end {
                        break;
                    }
                    let s = (*ms).max(row.start);
                    let e = (*me).min(row.end).min(content_end).max(s);
                    if e <= s {
                        continue;
                    }
                    let su = to_u(s);
                    let eu = to_u(e);
                    let x0 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                            .unwrap_or(0.0);
                    let x1 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                            .unwrap_or(0.0);
                    let is_current = i == current_match && self.find.active;
                    let color = if is_current { theme.match_active } else { theme.match_bg };
                    if x1 > x0 {
                        let _ = self
                            .renderer
                            .fill_rect(rect(x0, y + 1.0, x1, y + line_h - 1.0), color);
                    }
                }
            }

            // 选中词全文出现位置（FE-8）。查找栏有查询词时让位。
            if show_occurrences && !tab.occurrences.is_empty() && row.end > row.start {
                let first = tab.occurrences.partition_point(|m| m.1 <= row.start);
                for (ms, me) in tab.occurrences.iter().skip(first) {
                    if *ms >= row.end {
                        break;
                    }
                    let s = (*ms).max(row.start);
                    let e = (*me).min(row.end).min(content_end).max(s);
                    if e <= s {
                        continue;
                    }
                    let su = to_u(s);
                    let eu = to_u(e);
                    let x0 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                            .unwrap_or(0.0);
                    let x1 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                            .unwrap_or(0.0);
                    if x1 > x0 {
                        let _ = self
                            .renderer
                            .fill_rect(rect(x0, y + 1.0, x1, y + line_h - 1.0), theme.occurrence_bg);
                    }
                }
            }

            // 选区
            if sel_range.0 != sel_range.1
                && sel_range.1 > row.start
                && sel_range.0 < row.end.max(row.start + 1)
            {
                let s = sel_range.0.max(row.start);
                let e = sel_range.1.min(row.end).min(content_end).max(s);
                if e > s {
                    let su = to_u(s);
                    let eu = to_u(e);
                    let x0 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                            .unwrap_or(0.0);
                    let mut x1 = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                            .unwrap_or(0.0);
                    if sel_range.1 > row.end
                        && row.end >= content_end
                        && !word_wrap
                    {
                        x1 += self.gutter_char_w;
                    }
                    if x1 > x0 {
                        let _ = self
                            .renderer
                            .fill_rect(rect(x0, y, x1, y + line_h), theme.selection);
                    }
                }
            }

            // 配对括号底色（FE-2）
            for (bs, _be) in bracket_ranges.iter() {
                if *bs < row.start || *bs >= row.end {
                    continue;
                }
                if *bs >= content_end {
                    continue;
                }
                let su = to_u(*bs);
                let eu = to_u((*bs + 1).min(row.end));
                if eu <= su {
                    continue;
                }
                let x0 = text_x_base
                    + self
                        .renderer
                        .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                        .unwrap_or(0.0);
                let x1 = text_x_base
                    + self
                        .renderer
                        .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                        .unwrap_or(0.0);
                if x1 > x0 {
                    let _ = self
                        .renderer
                        .fill_rect(rect(x0, y + 1.0, x1, y + line_h - 1.0), theme.bracket_match_bg);
                }
            }

            // 行号（软换行时只画在第一行）
            if show_ln && row.first {
                let num = (line + 1).to_string();
                let nw = self
                    .renderer
                    .measure_text(&num, font * 0.85, Some(&family), false)
                    .unwrap_or(0.0);
                let color = if line == cursor_line {
                    theme.gutter_active
                } else {
                    theme.gutter_fg
                };
                let _ = self.renderer.draw_text(
                    &num,
                    layout.gutter_left + layout.gutter_w - nw - pad * 0.8,
                    y + line_h * 0.08,
                    font * 0.85,
                    Some(&family),
                    false,
                    color,
                    &[],
                    1000.0,
                );
            }

        // 折叠三角：常显在行号槽左侧的独立一列
        if row.first && layout.fold_w > 0.0 {
            if fold_ranges.iter().any(|(start, _)| *start == line) {
                let folded = folds.iter().any(|(start, _)| *start == line);
                let size = 9.0 * self.scale;
                let x = layout.gutter_left + (layout.fold_w - size * 0.7) * 0.5;
                let cy = y + line_h * 0.5;
                let color = if line == cursor_line {
                    theme.gutter_active
                } else {
                    theme.gutter_fg
                };
                if folded {
                    let _ = self.renderer.draw_line_seg(
                        x,
                        cy - size * 0.5,
                        x + size * 0.7,
                        cy,
                        color,
                        1.4 * self.scale,
                    );
                    let _ = self.renderer.draw_line_seg(
                        x + size * 0.7,
                        cy,
                        x,
                        cy + size * 0.5,
                        color,
                        1.4 * self.scale,
                    );
                } else {
                    let _ = self.renderer.draw_line_seg(
                        x,
                        cy - size * 0.45,
                        x + size * 0.7,
                        cy + size * 0.25,
                        color,
                        1.4 * self.scale,
                    );
                    let _ = self.renderer.draw_line_seg(
                        x + size * 0.7,
                        cy + size * 0.25,
                        x,
                        cy + size * 0.9,
                        color,
                        1.4 * self.scale,
                    );
                }
                self.fold_hits.push((
                    (
                        layout.gutter_left,
                        y,
                        layout.gutter_left + layout.fold_w,
                        y + line_h,
                    ),
                    line,
                ));
            }
        }

            // 语法着色文本
            let mut spans = Vec::new();
            for span in tab.highlights.iter() {
                if span.end as usize <= row.start {
                    continue;
                }
                if span.start as usize >= row.end {
                    break;
                }
                let s = (span.start as usize).max(row.start);
                let e = (span.end as usize).min(row.end);
                if e <= s {
                    continue;
                }
                let su = to_u(s);
                let eu = to_u(e);
                if eu > su {
                    spans.push(feather_render::TextSpan {
                        start: su,
                        len: eu - su,
                        color: style_color(theme, span.style),
                    });
                }
            }
            let _ = self.renderer.draw_text(
                &row_text,
                text_x_base,
                y,
                font,
                Some(&family),
                false,
                theme.fg,
                &spans,
                layout.editor_right - text_x_base + 2000.0,
            );

            // 不可见字符标记：空格「·」、Tab「→」、行尾「¶」（纯叠加，不参与排版）。
            if show_invisibles {
                let bytes = row_text.as_bytes();
                let mut run_start: Option<usize> = None; // 连续空白段起点（字节）
                let mut i = 0usize;
                while i <= bytes.len() {
                    let blank = i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t');
                    if blank && run_start.is_none() {
                        run_start = Some(i);
                    }
                    // 段结束（遇非空白或行尾）：逐个绘制段内标记。
                    if !blank && run_start.is_some() {
                        let rs = run_start.take().unwrap();
                        // 段起点 x（一次测量）；空格按等宽步进，Tab 按实际单元格测量。
                        let su = to_u(row.start + rs);
                        let mut x = text_x_base
                            + self
                                .renderer
                                .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                                .unwrap_or(0.0);
                        for j in rs..i {
                            let is_tab = bytes[j] == b'\t';
                            let glyph = if is_tab { "→" } else { "·" };
                            let cell_end = if is_tab {
                                let su = to_u(row.start + j + 1);
                                text_x_base
                                    + self
                                        .renderer
                                        .measure_text(
                                            &utf16_prefix(&row_text, su),
                                            font,
                                            Some(&family),
                                            false,
                                        )
                                        .unwrap_or(0.0)
                            } else {
                                x + space_w
                            };
                            // 空格点画在单元格中央；Tab 箭头画在单元格起点。
                            let gx = if is_tab { x } else { (x + cell_end) * 0.5 };
                            let _ = self.renderer.draw_text(
                                glyph,
                                gx,
                                y,
                                font,
                                Some(&family),
                                false,
                                theme.invisibles,
                                &[],
                                (cell_end - gx).max(2.0),
                            );
                            x = cell_end;
                        }
                    }
                    i += 1;
                }
                // 行尾标记：仅画在包含行内容结束的行块（软换行延续行不画）。
                if row.end >= content_end && content_end > row.start {
                    let eu = to_u(content_end);
                    let x = text_x_base
                        + self
                            .renderer
                            .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                            .unwrap_or(0.0);
                    let _ = self.renderer.draw_text(
                        "¶",
                        x,
                        y,
                        font,
                        Some(&family),
                        false,
                        theme.invisibles,
                        &[],
                        20.0,
                    );
                }
            }

            // 插件装饰
            for (ds, de, dstyle) in tab.decorations.iter() {
                if *de <= row.start || *ds >= row.end {
                    continue;
                }
                let s = (*ds).max(row.start);
                let e = (*de).min(row.end).min(content_end).max(s);
                if e <= s {
                    continue;
                }
                let su = to_u(s);
                let eu = to_u(e);
                let x0 = text_x_base
                    + self
                        .renderer
                        .measure_text(&utf16_prefix(&row_text, su), font, Some(&family), false)
                        .unwrap_or(0.0);
                let x1 = text_x_base
                    + self
                        .renderer
                        .measure_text(&utf16_prefix(&row_text, eu), font, Some(&family), false)
                        .unwrap_or(0.0);
                if x1 > x0 {
                    let color = match dstyle.as_str() {
                        "error" => 0xFFFF6B6B,
                        "warn" => 0xFFFFC857,
                        "highlight" => 0x55FFD166,
                        _ => theme.accent,
                    };
                    if dstyle == "highlight" {
                        let _ = self
                            .renderer
                            .fill_rect(rect(x0, y + 1.0, x1, y + line_h - 1.0), color);
                    } else {
                        let _ = self.renderer.draw_line_seg(
                            x0,
                            y + line_h - 2.0 * self.scale,
                            x1,
                            y + line_h - 2.0 * self.scale,
                            color,
                            1.5 * self.scale,
                        );
                    }
                }
            }

            // 光标
            if focus_editor && caret_on && tab.sel.is_empty() && line == cursor_line {
                let x = match &caret_info {
                    Some((cl, cr, cx)) => {
                        if *cl == line && *cr == row.row_index {
                            Some(text_x_base + *cx)
                        } else {
                            None
                        }
                    }
                    None => {
                        let col = cursor_head
                            .saturating_sub(line_start)
                            .min(content_end.saturating_sub(line_start));
                        let cu = tab.doc.buffer.utf16_col(line, col);
                        Some(
                            text_x_base
                                + self
                                    .renderer
                                    .measure_text(
                                        &utf16_prefix(&row_text, cu),
                                        font,
                                        Some(&family),
                                        false,
                                    )
                                    .unwrap_or(0.0),
                        )
                    }
                };
                if let Some(x) = x {
                    let _ = self.renderer.draw_line_seg(
                        x,
                        y + 2.0 * self.scale,
                        x,
                        y + line_h - 2.0 * self.scale,
                        theme.caret,
                        1.2 * self.scale,
                    );
                }
            }

            // 选中文本拖放的投放指示线（横贯该行的短竖线对，醒目且不遮挡文本）。
            if text_drag_active && line == text_drag_line {
                let lx = text_x_base
                    + self
                        .renderer
                        .measure_text(&utf16_prefix(&row_text, text_drag_col), font, Some(&family), false)
                        .unwrap_or(0.0);
                for dx in [0.0, 2.5 * self.scale] {
                    let _ = self.renderer.draw_line_seg(
                        lx + dx,
                        y + 1.0 * self.scale,
                        lx + dx,
                        y + line_h - 1.0 * self.scale,
                        theme.accent,
                        2.0 * self.scale,
                    );
                }
            }
        }

        // 专注模式：淡化当前段落以外的行。
        if self.settings.editor.focus_mode && markdown && focus_editor {
            let (pstart, pend) = self.paragraph_lines(active);
            let overlay = (theme.bg & 0x00FF_FFFF) | 0xC800_0000;
            for row in &rows {
                if row.line < pstart || row.line > pend {
                    let _ = self.renderer.fill_rect(
                        rect(layout.editor_left, row.y, layout.editor_right, row.y + line_h),
                        overlay,
                    );
                }
            }
        }

        self.renderer.pop_clip();

        // 视图位置回写与钳制（软换行已在取绘制行之前钳制过）
        if !word_wrap {
            let line_count = self.tabs[active].doc.buffer.line_count();
            let visible =
                feather_core::fold::visible_count(&self.tabs[active].folds, line_count);
            let total = visible as f32 * line_h;
            let editor_h = (layout.editor_bottom - layout.editor_top).max(1.0);
            // 行绘制从 editor_top + pad 开始，滚动上限要把顶部留白算进去。
            let max = max_scroll_offset(pad, total, editor_h);
            let clamped = self.tabs[active].scroll_y.clamp(0.0, max);
            if (self.tabs[active].scroll_y - clamped).abs() > 0.1 {
                self.tabs[active].scroll_y = clamped;
            }
        }

        self.paint_scrollbar(theme);

        // IME 组合串提示：跟随编辑器光标绘制，避免出现在编辑区底部。
        if self.focus == Focus::Editor {
            if let Some(comp) = self.ime_composition.clone() {
                if !comp.is_empty() {
                    let (cx, cy) = self
                        .caret_client_point()
                        .unwrap_or((layout.text_left, layout.editor_bottom - 24.0 * self.scale));
                    let _ = self.renderer.draw_text(
                        &comp,
                        cx,
                        cy,
                        font,
                        Some("Segoe UI"),
                        false,
                        theme.dim,
                        &[],
                        800.0,
                    );
                }
            }
        }
        let _ = h;
    }

    /// 单行输入框的绘制度量：滚动偏移（回写）、光标 x 与选区像素区间。
    /// 查找/替换、命令面板与重命名输入框共用。
    fn text_field_metrics(
        &mut self,
        text: &str,
        caret: usize,
        anchor: usize,
        scroll: &mut f32,
        text_left: f32,
        text_right: f32,
        font: f32,
    ) -> (f32, Option<(f32, f32)>) {
        let inner_w = (text_right - text_left).max(1.0);
        let caret = caret.min(text.len());
        let caret_x = self
            .renderer
            .measure_text(&text[..caret], font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let total_w = self
            .renderer
            .measure_text(text, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let mut sc = *scroll;
        if caret_x - sc > inner_w {
            sc = caret_x - inner_w;
        }
        if caret_x - sc < 0.0 {
            sc = caret_x;
        }
        sc = sc.clamp(0.0, (total_w - inner_w).max(0.0));
        *scroll = sc;
        let selection = if anchor != caret {
            let (a, b) = (anchor.min(caret), anchor.max(caret));
            let ax = self
                .renderer
                .measure_text(&text[..a], font, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            let bx = self
                .renderer
                .measure_text(&text[..b], font, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            Some((ax, bx))
        } else {
            None
        };
        (caret_x, selection)
    }

    /// 编辑器右侧竖向滚动条（覆盖层，不改变文本排版宽度）。
    fn paint_scrollbar(&mut self, theme: &Theme) {
        let Some(sb) = self.scrollbar_state() else {
            return;
        };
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

    fn paint_find_bar(&mut self, theme: &Theme) {
        if !self.find.active {
            return;
        }
        // 绘制与命中判定共用 find_bar_layout() 的坐标，两边不会再各算一套。
        let lay = self.find_bar_layout();
        let _ = self.renderer.fill_rect(
            rect(lay.bar.0, lay.bar.1, lay.bar.2, lay.bar.3),
            theme.find_bar_bg,
        );
        let _ = self.renderer.fill_rect(
            rect(lay.bar.0, lay.bar.3 - 1.0, lay.bar.2, lay.bar.3),
            theme.border,
        );
        let font = lay.font;
        let gap = 2.0 * self.scale;

        // 查询框
        let q = lay.query;
        let focus_query = self.focus == Focus::FindQuery;
        let _ = self.renderer.fill_rect(rect(q.0, q.1, q.2, q.3), theme.bg);
        let _ = self.renderer.draw_rect(
            rect(q.0, q.1, q.2, q.3),
            if focus_query {
                theme.accent
            } else {
                theme.find_bar_border
            },
            1.0,
        );
        let text_y = q.1 + (q.3 - q.1 - font * 1.3) * 0.5;
        let pad = 8.0 * self.scale;
        {
            let text = self.find.query.text.clone();
            let caret = self.find.query.caret_byte();
            let anchor = self
                .find
                .query
                .anchor
                .min(self.find.query.text.len());
            let mut scroll = self.find.query.scroll_x;
            let (caret_x, selection) = self.text_field_metrics(
                &text,
                caret,
                anchor,
                &mut scroll,
                q.0 + pad,
                q.2 - pad,
                font,
            );
            self.find.query.scroll_x = scroll;
            let text_x = q.0 + pad - scroll;
            let _ = self.renderer.push_clip(rect(
                q.0 + 1.0,
                q.1 + 1.0,
                q.2 - 1.0,
                q.3 - 1.0,
            ));
            if let Some((a, b)) = selection {
                let _ = self.renderer.fill_rect(
                    rect(text_x + a, q.1 + 2.0, text_x + b, q.3 - 2.0),
                    theme.selection,
                );
            }
            if text.is_empty() {
                let _ = self.renderer.draw_text(
                    "查找",
                    q.0 + pad,
                    text_y,
                    font,
                    Some("Segoe UI"),
                    false,
                    theme.dim,
                    &[],
                    100000.0,
                );
            } else {
                let _ = self.renderer.draw_text(
                    &text,
                    text_x,
                    text_y,
                    font,
                    Some("Segoe UI"),
                    false,
                    theme.fg,
                    &[],
                    100000.0,
                );
            }
            if focus_query && self.caret_on {
                let cx = text_x + caret_x;
                let _ = self.renderer.draw_line_seg(
                    cx,
                    q.1 + 3.0 * self.scale,
                    cx,
                    q.3 - 3.0 * self.scale,
                    theme.caret,
                    1.5 * self.scale,
                );
            }
            // IME 组合串跟随查找框光标，而不是编辑器光标。
            if focus_query {
                if let Some(comp) = self.ime_composition.clone() {
                    if !comp.is_empty() {
                        let _ = self.renderer.draw_text(
                            &comp,
                            text_x + caret_x,
                            text_y,
                            font,
                            Some("Segoe UI"),
                            false,
                            theme.dim,
                            &[],
                            100000.0,
                        );
                    }
                }
            }
            self.renderer.pop_clip();
        }

        // 开关（Aa / W / .*），底色右侧留 2 像素间隙。
        let toggles = [
            ("Aa", self.find.options.case_sensitive),
            ("W", self.find.options.whole_word),
            (".*", self.find.options.use_regex),
        ];
        for (i, (label, on)) in toggles.iter().enumerate() {
            let r = lay.toggles[i];
            let _ = self.renderer.fill_rect(
                rect(r.0, r.1, r.2 - gap, r.3),
                if *on { theme.accent } else { theme.find_bar_bg },
            );
            let _ = self.renderer.draw_text(
                label,
                r.0 + 6.0 * self.scale,
                r.1 + (r.3 - r.1 - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                *on,
                if *on { theme.status_fg } else { theme.dim },
                &[],
                40.0,
            );
        }

        // 上一个 / 下一个 / 关闭
        for (i, label) in ["↑", "↓", "×"].iter().enumerate() {
            let r = lay.nav[i];
            let color = if *label == "×" { theme.dim } else { theme.fg };
            let _ = self.renderer.draw_text(
                label,
                r.0 + 6.0 * self.scale,
                r.1 + (r.3 - r.1 - 15.0 * self.scale) * 0.5,
                15.0 * self.scale,
                Some("Segoe UI"),
                false,
                color,
                &[],
                40.0,
            );
        }

        // 匹配计数
        if !self.find.matches.is_empty() {
            let info = format!(
                "{}/{}",
                self.find.current + 1,
                self.find.matches.len()
            );
            let _ = self.renderer.draw_text(
                &info,
                lay.count_at.0,
                lay.count_at.1,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                120.0,
            );
        }

        // 替换行
        if self.find.replace_mode {
            let f = lay.replace;
            let focus_replace = self.focus == Focus::FindReplace;
            let _ = self.renderer.fill_rect(rect(f.0, f.1, f.2, f.3), theme.bg);
            let _ = self.renderer.draw_rect(
                rect(f.0, f.1, f.2, f.3),
                if focus_replace {
                    theme.accent
                } else {
                    theme.find_bar_border
                },
                1.0,
            );
            let text_y = f.1 + (f.3 - f.1 - font * 1.3) * 0.5;
            {
                let text = self.find.replacement.text.clone();
                let caret = self.find.replacement.caret_byte();
                let anchor = self
                    .find
                    .replacement
                    .anchor
                    .min(self.find.replacement.text.len());
                let mut scroll = self.find.replacement.scroll_x;
                let (caret_x, selection) = self.text_field_metrics(
                    &text,
                    caret,
                    anchor,
                    &mut scroll,
                    f.0 + pad,
                    f.2 - pad,
                    font,
                );
                self.find.replacement.scroll_x = scroll;
                let text_x = f.0 + pad - scroll;
                let _ = self.renderer.push_clip(rect(
                    f.0 + 1.0,
                    f.1 + 1.0,
                    f.2 - 1.0,
                    f.3 - 1.0,
                ));
                if let Some((a, b)) = selection {
                    let _ = self.renderer.fill_rect(
                        rect(text_x + a, f.1 + 2.0, text_x + b, f.3 - 2.0),
                        theme.selection,
                    );
                }
                if text.is_empty() {
                    let _ = self.renderer.draw_text(
                        "替换为",
                        f.0 + pad,
                        text_y,
                        font,
                        Some("Segoe UI"),
                        false,
                        theme.dim,
                        &[],
                        100000.0,
                    );
                } else {
                    let _ = self.renderer.draw_text(
                        &text,
                        text_x,
                        text_y,
                        font,
                        Some("Segoe UI"),
                        false,
                        theme.fg,
                        &[],
                        100000.0,
                    );
                }
                if focus_replace && self.caret_on {
                    let cx = text_x + caret_x;
                    let _ = self.renderer.draw_line_seg(
                        cx,
                        f.1 + 3.0 * self.scale,
                        cx,
                        f.3 - 3.0 * self.scale,
                        theme.caret,
                        1.5 * self.scale,
                    );
                }
                if focus_replace {
                    if let Some(comp) = self.ime_composition.clone() {
                        if !comp.is_empty() {
                            let _ = self.renderer.draw_text(
                                &comp,
                                text_x + caret_x,
                                text_y,
                                font,
                                Some("Segoe UI"),
                                false,
                                theme.dim,
                                &[],
                                100000.0,
                            );
                        }
                    }
                }
                self.renderer.pop_clip();
            }
            let b1 = lay.replace_btn;
            let _ = self.renderer.fill_rect(
                rect(b1.0, b1.1, b1.2, b1.3),
                theme.accent,
            );
            let _ = self.renderer.draw_text(
                "替换",
                b1.0 + 16.0 * self.scale,
                b1.1 + (b1.3 - b1.1 - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                theme.status_fg,
                &[],
                60.0,
            );
            let b2 = lay.replace_all_btn;
            let _ = self.renderer.fill_rect(
                rect(b2.0, b2.1, b2.2, b2.3),
                theme.find_bar_bg,
            );
            let _ = self.renderer.draw_text(
                "全部替换",
                b2.0 + 8.0 * self.scale,
                b2.1 + (b2.3 - b2.1 - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                theme.fg,
                &[],
                90.0,
            );
        }
    }

    fn paint_status(&mut self, theme: &Theme, w: f32, h: f32) {
        let status_h = self.status_height();
        if status_h <= 0.0 {
            return;
        }
        let top = h - status_h;
        // 状态栏底色与顶部标题栏（标签栏）保持一致
        let status_fg = theme.tab_active_fg;
        let _ = self
            .renderer
            .fill_rect(rect(0.0, top, w, h), theme.tab_bar_bg);
        let font = 12.0 * self.scale;
        let ty = top + (status_h - font * 1.4) * 0.5;

        let (line, col, stats, encoding, eol, language) =
            if let Some(tab) = self.tabs.get(self.active) {
                let line = tab.doc.buffer.line_of_byte(tab.sel.head);
                let col = tab
                    .doc
                    .buffer
                    .utf16_col(line, tab.sel.head.saturating_sub(tab.doc.buffer.line_start(line)));
                (
                    line + 1,
                    col + 1,
                    tab.doc.buffer.stats(),
                    tab.doc.encoding.label().to_string(),
                    tab.doc.eol.label().to_string(),
                    tab.doc.language.clone(),
                )
            } else {
                (
                    0,
                    0,
                    feather_core::TextStats::default(),
                    String::new(),
                    String::new(),
                    String::new(),
                )
            };

        let lang_name = {
            let spec = self.langs.resolve_id(&language);
            if spec.name.is_empty() {
                spec.id.clone()
            } else {
                spec.name.clone()
            }
        };
        // 字符/行统计由 Buffer 随编辑增量维护，这里 O(1) 读取；词数与选区
        // 统计不在内核显示，由插件 word-count 写入状态栏左区提示。
        let counts = format!(
            "字符 {}  行 {}  {}%    ",
            stats.chars,
            stats.lines,
            (self.settings.editor.zoom * 100.0).round() as i32
        );
        let right = format!(
            "行 {}, 列 {}    {}    {}    {}    {}",
            line, col, counts, encoding, eol, lang_name
        );
        let rw = self
            .renderer
            .measure_text(&right, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let _ = self.renderer.draw_text(
            &right,
            w - rw - 12.0 * self.scale,
            ty,
            font,
            Some("Segoe UI"),
            false,
            status_fg,
            &[],
            rw + 20.0,
        );

        // 状态栏三组信息的生命周期：
        // · 瞬时提示 `hint`（toast / ui.notify）：切到其他标签时清空；
        // · 文档状态（行列、编码、换行、语言、字符/行数）：每帧从活动标签页
        //   现算，不在 App 层缓存，不会串文档；
        // · 插件文本段 `plugin_status`（如字数）：由插件维护，切标签时宿主
        //   补发 cursorMove 让其随新文档刷新。
        // 左区依次显示瞬时提示与插件文本段（用 ` · ` 连接），与右区留出间距，
        // 剩余空间不够时截断；窗口窄到右区已占满时不画，避免叠字。
        let avail = w - rw - 32.0 * self.scale;
        let mut hint = String::new();
        if let Some(text) = &self.hint {
            hint.push_str(text);
        }
        for (_, seg) in &self.plugin_status {
            if seg.is_empty() {
                continue;
            }
            if hint.is_empty() {
                hint.push_str(seg);
            } else {
                hint.push_str(" · ");
                hint.push_str(seg);
            }
        }
        if !hint.is_empty() && avail >= 40.0 * self.scale {
            let msg = self.elide_text(&hint, font, "Segoe UI", avail);
            let _ = self.renderer.draw_text(
                &msg,
                10.0 * self.scale,
                ty,
                font,
                Some("Segoe UI"),
                false,
                status_fg,
                &[],
                avail,
            );
        }
    }

    fn paint_palette(&mut self, theme: &Theme, w: f32, h: f32) {
        if !self.palette.active {
            return;
        }
        let _ = self
            .renderer
            .fill_rect(rect(0.0, 0.0, w, h), 0x88000000);
        let geom = self.palette_geometry(w);
        let (panel_w, row_h) = (geom.panel_w, geom.row_h);
        let rows = self.palette.filtered.len().min(geom.max_rows);
        let (x0, y0, panel_h) = (geom.x0, geom.y0, geom.panel_h);
        let _ = self.renderer.fill_rect(
            rect(x0, y0, x0 + panel_w, y0 + panel_h),
            theme.menu_bg,
        );
        let _ = self.renderer.draw_rect(rect(x0, y0, x0 + panel_w, y0 + panel_h), theme.border, 1.0);
        let font = 13.0 * self.scale;
        // 输入框：所有模式共用选区、光标与水平滚动（重命名 / 命令过滤 / Picker）。
        let is_rename = self.palette.mode == crate::types::PaletteMode::Rename;
        let text_x = x0 + 14.0 * self.scale;
        let text_right = x0 + panel_w - 14.0 * self.scale;
        let text = self.palette.input.text.clone();
        let caret = self.palette.input.caret_byte();
        let anchor = self.palette.input.anchor.min(self.palette.input.text.len());
        let mut scroll = self.palette.input.scroll_x;
        let (caret_x, selection) = self.text_field_metrics(
            &text,
            caret,
            anchor,
            &mut scroll,
            text_x,
            text_right,
            font,
        );
        self.palette.input.scroll_x = scroll;
        let draw_x = text_x - scroll;
        let _ = self.renderer.push_clip(rect(
            text_x - 2.0,
            y0 + 4.0 * self.scale,
            text_right + 2.0,
            y0 + 34.0 * self.scale,
        ));
        if let Some((left, right)) = selection {
            let _ = self.renderer.fill_rect(
                rect(
                    (draw_x + left).min(text_right),
                    y0 + 7.0 * self.scale,
                    (draw_x + right).min(text_right),
                    y0 + 31.0 * self.scale,
                ),
                theme.selection,
            );
        }
        if text.is_empty() {
            let placeholder = self
                .palette
                .title
                .clone()
                .unwrap_or_else(|| match self.palette.mode {
                    crate::types::PaletteMode::OnlyCommands => "输入命令（> 前缀）".to_string(),
                    crate::types::PaletteMode::Symbols => "输入符号名（@ 前缀）".to_string(),
                    crate::types::PaletteMode::Lines => "输入行号或文本（: 前缀）".to_string(),
                    _ => "输入命令，或 > 命令 / @ 符号 / : 行号".to_string(),
                });
            let _ = self.renderer.draw_text(
                &placeholder,
                text_x,
                y0 + 10.0 * self.scale,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                100000.0,
            );
        } else {
            let _ = self.renderer.draw_text(
                &text,
                draw_x,
                y0 + 10.0 * self.scale,
                font,
                Some("Segoe UI"),
                false,
                theme.fg,
                &[],
                100000.0,
            );
        }
        if self.caret_on {
            let cx = draw_x + caret_x;
            let _ = self.renderer.draw_line_seg(
                cx,
                y0 + 8.0 * self.scale,
                cx,
                y0 + 30.0 * self.scale,
                theme.caret,
                1.5 * self.scale,
            );
        }
        // IME 组合串跟随面板输入框光标。
        if let Some(comp) = self.ime_composition.clone() {
            if !comp.is_empty() {
                let _ = self.renderer.draw_text(
                    &comp,
                    draw_x + caret_x,
                    y0 + 10.0 * self.scale,
                    font,
                    Some("Segoe UI"),
                    false,
                    theme.dim,
                    &[],
                    100000.0,
                );
            }
        }
        self.renderer.pop_clip();
        let _ = self.renderer.fill_rect(
            rect(
                x0 + 10.0 * self.scale,
                y0 + 38.0 * self.scale,
                x0 + panel_w - 10.0 * self.scale,
                y0 + 39.0 * self.scale,
            ),
            theme.border,
        );

        if is_rename {
            let _ = self.renderer.draw_text(
                "重命名文件 · 回车确认，Esc 取消",
                x0 + 16.0 * self.scale,
                y0 + 50.0 * self.scale,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                panel_w - 32.0,
            );
        } else if self.palette.filtered.is_empty() {
            let _ = self.renderer.draw_text(
                "无匹配项",
                x0 + 16.0 * self.scale,
                y0 + 50.0 * self.scale,
                font,
                Some("Segoe UI"),
                false,
                theme.dim,
                &[],
                panel_w - 32.0,
            );
        }
        for row in 0..rows {
            let idx = self
                .palette
                .filtered
                .get(self.palette.selected.saturating_sub(5) + row)
                .copied();
            let Some(idx) = idx else { break };
            let item = &self.palette.items[idx];
            let ry = geom.rows_y + row as f32 * row_h;
            let selected = Some(idx) == self.palette.filtered.get(self.palette.selected).copied();
            if selected {
                let _ = self.renderer.fill_rect(
                    rect(x0 + 6.0 * self.scale, ry, x0 + panel_w - 6.0 * self.scale, ry + row_h),
                    theme.accent,
                );
            }
            let _ = self.renderer.draw_text(
                &item.label,
                x0 + 16.0 * self.scale,
                ry + (row_h - font * 1.3) * 0.5,
                font,
                Some("Segoe UI"),
                false,
                if selected { theme.status_fg } else { theme.fg },
                &[],
                panel_w - 32.0,
            );
        }
        let _ = (h,);
    }

    pub(crate) fn paint_settings(&mut self, _theme: &Theme, w: f32, h: f32) {
        if !self.settings_ui.active {
            return;
        }
        let s = self.scale;
        let geom = self.settings_geometry();

        let _ = self.renderer.fill_rect(rect(0.0, 0.0, w, h), SETTINGS_WINDOW);
        let _ = self
            .renderer
            .fill_rect(rect(0.0, 0.0, geom.sidebar_w, h), SETTINGS_SIDEBAR);
        let _ = self.renderer.draw_line_seg(
            geom.sidebar_w,
            0.0,
            geom.sidebar_w,
            h,
            SETTINGS_BORDER,
            1.0,
        );

        // 侧栏：分页项，当前页带强调色底与左侧竖条。
        for (page, l, t, r, b) in self.settings_sidebar_layout() {
            let active = page == self.settings_ui.page;
            let hovered = !active && inside(self.mouse_x, self.mouse_y, (l, t, r, b));
            if active {
                let _ = self.renderer.fill_round_rect(
                    rect(l + 8.0 * s, t, r - 8.0 * s, b),
                    8.0 * s,
                    SETTINGS_ACCENT_TINT,
                );
                let _ = self.renderer.fill_round_rect(
                    rect(l + 8.0 * s, t + 7.0 * s, l + 8.0 * s + 3.0 * s, b - 7.0 * s),
                    1.5 * s,
                    SETTINGS_ACCENT,
                );
            } else if hovered {
                let _ = self.renderer.fill_round_rect(
                    rect(l + 8.0 * s, t, r - 8.0 * s, b),
                    8.0 * s,
                    SETTINGS_HOVER,
                );
            }
            let color = if active { SETTINGS_TEXT } else { SETTINGS_TEXT_MUTED };
            let icon_x = l + 18.0 * s;
            let icon_y = (t + b) * 0.5 - 8.0 * s;
            self.settings_icon(
                page,
                icon_x,
                icon_y,
                16.0 * s,
                if active { SETTINGS_ACCENT } else { color },
            );
            let _ = self.renderer.draw_text(
                page.title(),
                icon_x + 25.0 * s,
                (t + b) * 0.5 - 8.5 * s,
                13.0 * s,
                Some("Segoe UI"),
                active,
                color,
                &[],
                (r - icon_x - 34.0 * s).max(40.0),
            );
        }

        // 内容区：页面标题、分组卡片与行（整页随滚动一起移动）。
        self.renderer.push_clip(rect(geom.sidebar_w + 1.0, 0.0, w, h));
        let scroll = self.settings_ui.scroll;
        let page_title_y = geom.title_y - scroll;
        if page_title_y + 28.0 * s >= 0.0 && page_title_y <= h {
            let _ = self.renderer.draw_text(
                self.settings_ui.page.title(),
                geom.content_x,
                page_title_y,
                20.0 * s,
                Some("Segoe UI"),
                true,
                SETTINGS_TEXT,
                &[],
                geom.content_w,
            );
        }

        let groups = self.settings_ui.groups.clone();
        for (gi, group) in groups.iter().enumerate() {
            let Some(g) = geom.groups.get(gi) else { continue };
            if !group.title.is_empty() {
                let title_y = g.title_top - scroll;
                if title_y + 20.0 * s >= 0.0 && title_y <= h {
                    let _ = self.renderer.draw_text(
                        &group.title,
                        geom.content_x + 4.0 * s,
                        title_y,
                        13.0 * s,
                        Some("Segoe UI"),
                        true,
                        SETTINGS_TEXT_MUTED,
                        &[],
                        geom.content_w,
                    );
                }
            }
            let card = rect(
                geom.content_x,
                g.card_top - scroll,
                geom.content_x + geom.content_w,
                g.card_bottom - scroll,
            );
            if card.bottom < 0.0 || card.top > h {
                continue;
            }
            let _ = self.renderer.fill_round_rect(card, 12.0 * s, SETTINGS_CARD);
            if group.rows.is_empty() {
                continue;
            }
            let _ = self
                .renderer
                .draw_round_rect(card, 12.0 * s, SETTINGS_BORDER, 1.0);
            for (ri, row) in group.rows.iter().enumerate() {
                let Some(rg) = geom.rows.get(g.first_row + ri) else {
                    continue;
                };
                let top = rg.top - scroll;
                let bottom = top + rg.height;
                if bottom < 0.0 || top > h {
                    continue;
                }
                if ri > 0 {
                    let _ = self.renderer.draw_line_seg(
                        geom.content_x + 14.0 * s,
                        top,
                        geom.content_x + geom.content_w - 14.0 * s,
                        top,
                        SETTINGS_BORDER,
                        1.0,
                    );
                }
                self.paint_settings_row(&geom, rg, row, top);
            }
        }

        // 内容超出时在右侧绘制细滚动条。
        if geom.content_h > h {
            let width = 7.0 * s;
            let x = w - width - 2.0 * s;
            let _ = self.renderer.fill_round_rect(
                rect(x, 0.0, x + width, h),
                width * 0.5,
                0x12181820,
            );
            let thumb_h = (h * h / geom.content_h).max(24.0 * s);
            let max_scroll = (geom.content_h - h).max(1.0);
            let thumb_y = (scroll / max_scroll) * (h - thumb_h);
            let _ = self.renderer.fill_round_rect(
                rect(x, thumb_y, x + width, thumb_y + thumb_h),
                width * 0.5,
                0x6B74D6FF,
            );
        }

        if self.settings_ui.dropdown_open {
            self.paint_settings_dropdown(&geom, scroll);
        }
        self.renderer.pop_clip();
    }

    /// 字体下拉列表：白色浮层，带悬停与选中勾。
    fn paint_settings_dropdown(&mut self, geom: &SettingsGeom, scroll: f32) {
        let Some(menu) = self.settings_font_dropdown_rect(geom, scroll) else {
            return;
        };
        let s = self.scale;
        let (l, t, r, b) = menu;
        let _ = self.renderer.fill_round_rect(
            rect(l + 1.5 * s, t + 5.0 * s, r + 1.5 * s, b + 5.0 * s),
            10.0 * s,
            0x26000000,
        );
        let _ = self
            .renderer
            .fill_round_rect(rect(l, t, r, b), 10.0 * s, 0xFFFFFFFF);
        let _ = self
            .renderer
            .draw_round_rect(rect(l, t, r, b), 10.0 * s, 0x1F181820, 1.0);

        self.renderer
            .push_clip(rect(l + 1.0, t + 1.0, r - 1.0, b - 1.0));
        let item_h = 32.0 * s;
        let inner_top = t + 4.0 * s;
        let dropdown_scroll = self.settings_ui.dropdown_scroll;
        let hovered = if inside(self.mouse_x, self.mouse_y, menu) {
            ((self.mouse_y - inner_top + dropdown_scroll) / item_h).floor() as isize
        } else {
            -1
        };
        for (index, name) in crate::app::FONT_FAMILIES.iter().enumerate() {
            let y = inner_top + index as f32 * item_h - dropdown_scroll;
            if y + item_h < inner_top || y > b - 4.0 * s {
                continue;
            }
            let x0 = l + 4.0 * s;
            let x1 = r - 4.0 * s;
            if index as isize == hovered {
                let _ = self.renderer.fill_round_rect(
                    rect(x0, y + 1.0 * s, x1, y + item_h - 1.0 * s),
                    6.0 * s,
                    0x0F181820,
                );
            }
            let selected = *name == self.settings.font.family;
            let color = if selected { 0xFF9A6700 } else { 0xD11A1A20 };
            let _ = self.renderer.draw_text(
                name,
                x0 + 9.0 * s,
                y + (item_h - 17.0 * s) * 0.5,
                13.0 * s,
                Some("Segoe UI"),
                selected,
                color,
                &[],
                (x1 - x0 - 40.0 * s).max(40.0),
            );
            if selected {
                let cx = x1 - 15.0 * s;
                let cy = y + item_h * 0.5;
                let _ = self.renderer.draw_line_seg(
                    cx - 4.0 * s,
                    cy,
                    cx - 1.0 * s,
                    cy + 3.0 * s,
                    0xFF9A6700,
                    1.6 * s,
                );
                let _ = self.renderer.draw_line_seg(
                    cx - 1.0 * s,
                    cy + 3.0 * s,
                    cx + 4.0 * s,
                    cy - 3.0 * s,
                    0xFF9A6700,
                    1.6 * s,
                );
            }
        }

        let inner_h = (b - t - 8.0 * s).max(1.0);
        let list_h = crate::app::FONT_FAMILIES.len() as f32 * item_h;
        if list_h > inner_h {
            let width = 5.0 * s;
            let x = r - width - 3.0 * s;
            let _ = self.renderer.fill_round_rect(
                rect(x, t + 4.0 * s, x + width, b - 4.0 * s),
                width * 0.5,
                0x0F181820,
            );
            let thumb_h = (inner_h * inner_h / list_h).max(20.0 * s);
            let max = (list_h - inner_h).max(1.0);
            let thumb_y = t + 4.0 * s + (dropdown_scroll / max) * (inner_h - thumb_h);
            let _ = self.renderer.fill_round_rect(
                rect(x, thumb_y, x + width, thumb_y + thumb_h),
                width * 0.5,
                0x3F0071B8,
            );
        }
        self.renderer.pop_clip();
    }

    fn paint_settings_row(
        &mut self,
        geom: &SettingsGeom,
        rg: &SettingsRowGeom,
        row: &SettingRow,
        top: f32,
    ) {
        let s = self.scale;
        let right = geom.content_x + geom.content_w - 14.0 * s;
        let text_h = if row.description.is_some() {
            40.0 * s
        } else {
            19.0 * s
        };
        let (text_top, main_mid) = if matches!(row.control, SettingControl::Slider { .. }) {
            let t = top + 10.0 * s;
            (t, t + text_h * 0.5)
        } else {
            let t = top + (rg.height - text_h) * 0.5;
            (t, top + rg.height * 0.5)
        };
        let label_w = (geom.content_w - 28.0 * s - 140.0 * s).max(80.0 * s);
        let label = self.elide_text(&row.label, 14.0 * s, "Segoe UI", label_w);
        let _ = self.renderer.draw_text(
            &label,
            geom.content_x + 14.0 * s,
            text_top,
            14.0 * s,
            Some("Segoe UI"),
            false,
            SETTINGS_TEXT,
            &[],
            label_w,
        );
        if let Some(description) = &row.description {
            let desc_w = (geom.content_w - 28.0 * s - 80.0 * s).max(80.0 * s);
            let text = self.elide_text(description, 12.0 * s, "Segoe UI", desc_w);
            let _ = self.renderer.draw_text(
                &text,
                geom.content_x + 14.0 * s,
                text_top + 22.0 * s,
                12.0 * s,
                Some("Segoe UI"),
                false,
                SETTINGS_TEXT_SUBTLE,
                &[],
                desc_w,
            );
        }
        match &row.control {
            SettingControl::Toggle { on } => self.settings_draw_switch(right, main_mid, *on),
            SettingControl::Choice { options } => {
                self.settings_draw_choice(right, main_mid, options)
            }
            SettingControl::Stepper { value } => {
                self.settings_draw_stepper(right, main_mid, value)
            }
            SettingControl::Select { value } => {
                self.settings_draw_select(right, main_mid, value)
            }
            SettingControl::Action { text } => {
                self.settings_draw_action(right, main_mid, text)
            }
            SettingControl::Shortcut {
                key, plugin, value, ..
            } => {
                let captured = match &self.settings_ui.capturing {
                    Some(CaptureTarget::Builtin(k)) => plugin.is_none() && k == key,
                    Some(CaptureTarget::Plugin(p, c)) => plugin
                        .as_ref()
                        .map(|(pp, cc)| pp == p && cc == c)
                        .unwrap_or(false),
                    None => false,
                };
                let shown = if captured { "按下快捷键…" } else { value.as_str() };
                self.settings_draw_binding(right, main_mid, shown, captured);
            }
            SettingControl::Slider {
                text, value, min, max, ..
            } => {
                self.settings_draw_value_pill(right, main_mid, text);
                let (left, _, track_right, _) = self.settings_slider_track(geom, rg);
                self.settings_draw_slider(
                    left,
                    track_right,
                    top + rg.height - 10.0 * s - 9.0 * s,
                    *value,
                    *min,
                    *max,
                );
            }
            SettingControl::Plugin { on, .. } => {
                self.settings_draw_switch(right, main_mid, *on);
                self.settings_draw_uninstall(right, main_mid);
            }
            SettingControl::Assoc { enabled, icon, .. } => {
                self.settings_draw_assoc(right, main_mid, *enabled, icon);
            }
            SettingControl::Note => {}
        }
    }

    fn settings_draw_switch(&mut self, right: f32, mid: f32, on: bool) {
        let s = self.scale;
        let w = 40.0 * s;
        let h = 24.0 * s;
        let x = right - w;
        let y = mid - h * 0.5;
        let _ = self.renderer.fill_round_rect(
            rect(x, y, x + w, y + h),
            h * 0.5,
            if on { SETTINGS_ACCENT } else { SETTINGS_SWITCH_OFF },
        );
        let r = 9.0 * s;
        let cx = if on { x + w - 3.0 * s - r } else { x + 3.0 * s + r };
        let cy = y + h * 0.5;
        let _ = self.renderer.fill_ellipse(
            cx,
            cy + 1.0 * s,
            r + 0.5 * s,
            r + 0.5 * s,
            SETTINGS_THUMB_SHADOW,
        );
        let _ = self.renderer.fill_ellipse(cx, cy, r, r, 0xFFFFFFFF);
    }

    /// 插件行里的“卸载”文字按钮。
    fn settings_draw_uninstall(&mut self, right: f32, mid: f32) {
        let s = self.scale;
        let (l, t, r, b) = self.settings_uninstall_rect(right, mid);
        if inside(self.mouse_x, self.mouse_y, (l, t, r, b)) {
            let _ = self
                .renderer
                .fill_round_rect(rect(l, t, r, b), 6.0 * s, 0x0F181820);
        }
        let font = 13.0 * s;
        let text_w = self
            .renderer
            .measure_text("卸载", font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let _ = self.renderer.draw_text(
            "卸载",
            (l + r) * 0.5 - text_w * 0.5,
            mid - 8.0 * s,
            font,
            Some("Segoe UI"),
            false,
            SETTINGS_DANGER,
            &[],
            (r - l).max(20.0),
        );
    }

    /// 文件关联行：左侧“图标…”胶囊 + 右侧开关。
    fn settings_draw_assoc(&mut self, right: f32, mid: f32, on: bool, icon: &str) {
        let s = self.scale;
        let (l, t, r, b) = self.settings_assoc_icon_rect(right, mid);
        let hovered = inside(self.mouse_x, self.mouse_y, (l, t, r, b));
        let _ = self.renderer.fill_round_rect(
            rect(l, t, r, b),
            7.0 * s,
            if hovered { SETTINGS_HOVER } else { SETTINGS_CONTROL_BG },
        );
        let _ = self.renderer.draw_round_rect(
            rect(l, t, r, b),
            7.0 * s,
            SETTINGS_CONTROL_BORDER,
            1.0,
        );
        let font = 12.0 * s;
        let text = self.elide_text(icon, font, "Segoe UI", (r - l) - 18.0 * s);
        let _ = self.renderer.draw_text(
            &text,
            l + 9.0 * s,
            mid - 7.5 * s,
            font,
            Some("Segoe UI"),
            false,
            SETTINGS_TEXT_MUTED,
            &[],
            (r - l) - 14.0 * s,
        );
        self.settings_draw_switch(right, mid, on);
    }

    fn settings_draw_choice(
        &mut self,
        right: f32,
        mid: f32,
        options: &[(&'static str, bool)],
    ) {
        let s = self.scale;
        let (l, t, r, b, spans) = self.settings_choice_layout(right, mid, options);
        let _ = self
            .renderer
            .fill_round_rect(rect(l, t, r, b), 8.0 * s, SETTINGS_CONTROL_BG);
        for (index, (label, active)) in options.iter().enumerate() {
            let Some((x0, x1)) = spans.get(index) else {
                continue;
            };
            if *active {
                let _ = self.renderer.fill_round_rect(
                    rect(*x0, t + 2.0 * s, *x1, b - 2.0 * s),
                    6.0 * s,
                    SETTINGS_CONTROL_BORDER,
                );
            }
            let tw = self
                .renderer
                .measure_text(label, 13.0 * s, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            let _ = self.renderer.draw_text(
                label,
                (x0 + x1) * 0.5 - tw * 0.5,
                mid - 8.5 * s,
                13.0 * s,
                Some("Segoe UI"),
                *active,
                if *active { SETTINGS_TEXT } else { SETTINGS_TEXT_MUTED },
                &[],
                (x1 - x0).max(20.0),
            );
        }
    }

    fn settings_draw_stepper(&mut self, right: f32, mid: f32, value: &str) {
        let s = self.scale;
        let w = 84.0 * s;
        let h = 28.0 * s;
        let x = right - w;
        let y = mid - h * 0.5;
        let _ = self
            .renderer
            .fill_round_rect(rect(x, y, x + w, y + h), h * 0.5, SETTINGS_CONTROL_BG);
        let _ = self
            .renderer
            .draw_round_rect(rect(x, y, x + w, y + h), h * 0.5, SETTINGS_CONTROL_BORDER, 1.0);
        let btn = 28.0 * s;
        let minus_cx = x + btn * 0.5;
        let _ = self.renderer.draw_line_seg(
            minus_cx - 5.0 * s,
            mid,
            minus_cx + 5.0 * s,
            mid,
            SETTINGS_TEXT_MUTED,
            1.5 * s,
        );
        let plus_cx = x + w - btn * 0.5;
        let _ = self.renderer.draw_line_seg(
            plus_cx - 5.0 * s,
            mid,
            plus_cx + 5.0 * s,
            mid,
            SETTINGS_TEXT_MUTED,
            1.5 * s,
        );
        let _ = self.renderer.draw_line_seg(
            plus_cx,
            mid - 5.0 * s,
            plus_cx,
            mid + 5.0 * s,
            SETTINGS_TEXT_MUTED,
            1.5 * s,
        );
        let tw = self
            .renderer
            .measure_text(value, 13.0 * s, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let _ = self.renderer.draw_text(
            value,
            x + w * 0.5 - tw * 0.5,
            mid - 8.0 * s,
            13.0 * s,
            Some("Segoe UI"),
            false,
            SETTINGS_TEXT,
            &[],
            (w - btn * 2.0).max(20.0),
        );
    }

    fn settings_draw_select(&mut self, right: f32, mid: f32, value: &str) {
        let s = self.scale;
        let font = 14.0 * s;
        let tw = self
            .renderer
            .measure_text(value, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let chevron = 9.0 * s;
        let total = tw + 6.0 * s + chevron;
        let x = right - total;
        let _ = self.renderer.draw_text(
            value,
            x,
            mid - 8.5 * s,
            font,
            Some("Segoe UI"),
            false,
            SETTINGS_TEXT_MUTED,
            &[],
            tw + 4.0,
        );
        let cx = x + tw + 6.0 * s;
        let _ = self.renderer.draw_line_seg(
            cx,
            mid - 2.0 * s,
            cx + chevron * 0.5,
            mid + 3.0 * s,
            SETTINGS_TEXT_SUBTLE,
            1.5 * s,
        );
        let _ = self.renderer.draw_line_seg(
            cx + chevron * 0.5,
            mid + 3.0 * s,
            cx + chevron,
            mid - 2.0 * s,
            SETTINGS_TEXT_SUBTLE,
            1.5 * s,
        );
    }

    fn settings_draw_action(&mut self, right: f32, mid: f32, text: &str) {
        let s = self.scale;
        let font = 13.0 * s;
        let tw = self
            .renderer
            .measure_text(text, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let _ = self.renderer.draw_text(
            text,
            right - tw,
            mid - 8.0 * s,
            font,
            Some("Segoe UI"),
            false,
            SETTINGS_ACCENT,
            &[],
            tw + 4.0,
        );
    }

    fn settings_draw_binding(&mut self, right: f32, mid: f32, text: &str, capturing: bool) {
        let s = self.scale;
        let font = 12.0 * s;
        let tw = self
            .renderer
            .measure_text(text, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let pad = 10.0 * s;
        let h = 24.0 * s;
        let w = (tw + pad * 2.0).max(52.0 * s);
        let x = right - w;
        let y = mid - h * 0.5;
        let _ = self.renderer.fill_round_rect(
            rect(x, y, x + w, y + h),
            h * 0.5,
            if capturing { 0x1A0071B8 } else { SETTINGS_CONTROL_BG },
        );
        let _ = self.renderer.draw_round_rect(
            rect(x, y, x + w, y + h),
            h * 0.5,
            if capturing { SETTINGS_ACCENT } else { SETTINGS_CONTROL_BORDER },
            1.0,
        );
        let color = if capturing {
            SETTINGS_ACCENT
        } else if text == "未设置" {
            SETTINGS_TEXT_SUBTLE
        } else {
            SETTINGS_TEXT_MUTED
        };
        let _ = self.renderer.draw_text(
            text,
            x + pad,
            mid - 7.5 * s,
            font,
            Some("Segoe UI"),
            false,
            color,
            &[],
            (w - pad * 2.0).max(20.0),
        );
    }

    fn settings_draw_value_pill(&mut self, right: f32, mid: f32, text: &str) {
        let s = self.scale;
        let font = 12.0 * s;
        let tw = self
            .renderer
            .measure_text(text, font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let pad = 10.0 * s;
        let h = 24.0 * s;
        let w = (tw + pad * 2.0).max(56.0 * s);
        let x = right - w;
        let y = mid - h * 0.5;
        let _ = self
            .renderer
            .draw_round_rect(rect(x, y, x + w, y + h), h * 0.5, SETTINGS_CONTROL_BORDER, 1.0);
        let _ = self.renderer.draw_text(
            text,
            x + pad,
            mid - 7.5 * s,
            font,
            Some("Segoe UI"),
            false,
            SETTINGS_TEXT_MUTED,
            &[],
            (w - pad * 2.0).max(20.0),
        );
    }

    fn settings_draw_slider(
        &mut self,
        left: f32,
        right: f32,
        center: f32,
        value: f32,
        min: f32,
        max: f32,
    ) {
        let s = self.scale;
        let track_h = 4.0 * s;
        let track_y = center - track_h * 0.5;
        let _ = self.renderer.fill_round_rect(
            rect(left, track_y, right, track_y + track_h),
            track_h * 0.5,
            SETTINGS_SWITCH_OFF,
        );
        let ratio = if max > min {
            ((value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tx = left + (right - left) * ratio;
        if tx > left {
            let _ = self.renderer.fill_round_rect(
                rect(left, track_y, tx, track_y + track_h),
                track_h * 0.5,
                SETTINGS_ACCENT,
            );
        }
        let r = 9.0 * s;
        let _ = self.renderer.fill_ellipse(
            tx,
            center + 1.0 * s,
            r + 0.5 * s,
            r + 0.5 * s,
            SETTINGS_THUMB_SHADOW,
        );
        let _ = self.renderer.fill_ellipse(tx, center, r, r, 0xFFFFFFFF);
        let _ = self
            .renderer
            .draw_ellipse(tx, center, r, r, SETTINGS_CONTROL_BORDER, 1.0);
    }

    /// 侧栏分页图标：用基础线段/圆绘制，保持 16px 的线性风格。
    fn settings_icon(&mut self, page: SettingsPage, x: f32, y: f32, size: f32, color: u32) {
        let unit = size / 16.0;
        let lw = 1.5 * unit;
        let l = |v: f32| x + v * unit;
        let t = |v: f32| y + v * unit;
        match page {
            SettingsPage::General => {
                for (index, ky) in [4.0f32, 8.0, 12.0].iter().enumerate() {
                    let yy = t(*ky);
                    let _ = self
                        .renderer
                        .draw_line_seg(l(2.0), yy, l(14.0), yy, color, lw);
                    let kx = match index {
                        0 => 5.0,
                        1 => 11.0,
                        _ => 7.0,
                    };
                    let _ = self
                        .renderer
                        .fill_ellipse(l(kx), yy, 2.0 * unit, 2.0 * unit, color);
                }
            }
            SettingsPage::Appearance => {
                let _ = self.renderer.draw_ellipse(
                    x + size * 0.5,
                    y + size * 0.5,
                    size * 0.38,
                    size * 0.38,
                    color,
                    lw,
                );
                for (dx, dy) in [(5.0f32, 5.0f32), (11.0, 5.0), (8.5, 11.0)] {
                    let _ = self
                        .renderer
                        .fill_ellipse(l(dx), t(dy), 1.3 * unit, 1.3 * unit, color);
                }
            }
            SettingsPage::Editor => {
                let _ = self
                    .renderer
                    .draw_line_seg(l(6.0), t(3.0), l(2.5), t(8.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(2.5), t(8.0), l(6.0), t(13.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(10.0), t(3.0), l(13.5), t(8.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(13.5), t(8.0), l(10.0), t(13.0), color, lw);
            }
            SettingsPage::Files => {
                let _ = self.renderer.draw_round_rect(
                    rect(l(3.0), t(2.0), l(13.0), t(14.0)),
                    2.0 * unit,
                    color,
                    lw,
                );
                let _ = self
                    .renderer
                    .draw_line_seg(l(6.0), t(6.0), l(10.0), t(6.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(6.0), t(9.0), l(10.0), t(9.0), color, lw);
            }
            SettingsPage::Plugins => {
                let _ = self
                    .renderer
                    .draw_line_seg(l(8.0), t(2.0), l(8.0), t(6.0), color, lw);
                let _ = self.renderer.draw_round_rect(
                    rect(l(4.0), t(6.0), l(12.0), t(11.0)),
                    2.0 * unit,
                    color,
                    lw,
                );
                let _ = self
                    .renderer
                    .draw_line_seg(l(6.0), t(11.0), l(6.0), t(14.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(10.0), t(11.0), l(10.0), t(14.0), color, lw);
            }
            SettingsPage::Associations => {
                let _ = self.renderer.draw_round_rect(
                    rect(l(3.0), t(2.0), l(13.0), t(11.0)),
                    2.0 * unit,
                    color,
                    lw,
                );
                let _ = self
                    .renderer
                    .draw_line_seg(l(5.0), t(11.0), l(8.0), t(14.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(11.0), t(11.0), l(8.0), t(14.0), color, lw);
                let _ = self
                    .renderer
                    .draw_line_seg(l(6.0), t(6.0), l(10.0), t(6.0), color, lw);
            }
            SettingsPage::Shortcuts => {
                let _ = self.renderer.draw_round_rect(
                    rect(l(2.0), t(4.0), l(14.0), t(12.0)),
                    2.0 * unit,
                    color,
                    lw,
                );
                for kx in [4.5f32, 7.0, 9.5, 12.0] {
                    let _ = self
                        .renderer
                        .fill_ellipse(l(kx), t(8.0), 0.9 * unit, 0.9 * unit, color);
                }
            }
        }
    }

    pub(crate) fn elide_text(&mut self, text: &str, font: f32, family: &str, max_w: f32) -> String {
        let fits = self
            .renderer
            .measure_text(text, font, Some(family), false)
            .unwrap_or(0.0)
            <= max_w;
        if fits {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let ell = "…";
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let mut candidate: String = chars[..mid].iter().collect();
            candidate.push_str(ell);
            let width = self
                .renderer
                .measure_text(&candidate, font, Some(family), false)
                .unwrap_or(f32::MAX);
            if width <= max_w {
                lo = mid;
            } else {
                hi = mid.saturating_sub(1);
            }
        }
        let mut out: String = chars[..lo].iter().collect();
        out.push_str(ell);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{ellipsis_candidate, middle_ellipsis_by};

    /// 测试用宽度模型：CJK / 省略号 / 圆点按 12.0，空格 4.0，其余 ASCII 6.0。
    fn width(s: &str) -> f32 {
        s.chars()
            .map(|c| match c {
                ' ' => 4.0,
                c if (c as u32) >= 0x2E80 || c == '…' || c == '●' => 12.0,
                _ => 6.0,
            })
            .sum()
    }

    fn ellipsize(label: &str, avail: f32) -> String {
        middle_ellipsis_by(label, avail, |s| Some(width(s)))
    }

    #[test]
    fn fitting_label_is_untouched() {
        let label = "SelectAction_视觉规范_v0.1.md";
        assert_eq!(ellipsize(label, 182.0), label);
    }

    /// 回归：加上「●」脏标记只多一点宽度，不能把文件名截成几乎看不见。
    #[test]
    fn dirty_marker_keeps_the_file_name() {
        let label = "SelectAction_视觉规范_v0.1.md ●"; // 宽 190，可用 182
        assert_eq!(ellipsize(&label, 182.0), "SelectAction_…规范_v0.1.md ●");
    }

    /// 结果必须是「能放下的、删得最少」的那个候选：再少删一个字就放不下。
    #[test]
    fn result_is_the_widest_fitting_candidate() {
        let labels = [
            "SelectAction_视觉规范_v0.1.md",
            "SelectAction_视觉规范_v0.1.md ●",
            "very_long_project_file_name_with_details_v0.1.md ●",
            "短名字.md",
            "medium_length_file_name.ts [外部修改]",
        ];
        for label in labels {
            for avail in [30.0, 60.0, 90.0, 120.0, 150.0, 182.0, 250.0, 400.0] {
                let out = ellipsize(label, avail);
                if out == label || out == "…" || out.is_empty() {
                    continue; // 原样放得下，或连「…」都放不下
                }
                assert!(width(&out) <= avail, "{label} @ {avail} -> {out}");
                let chars: Vec<char> = label.chars().collect();
                let drop = chars.len() + 1 - out.chars().count();
                let wider = ellipsis_candidate(&chars, drop - 1);
                assert!(
                    width(&wider) > avail,
                    "{label} @ {avail} -> {out}：还能只删 {} 个字（{wider}）",
                    drop - 1
                );
            }
        }
    }

    /// 两侧各留至少一个字符；连「…」都放不下时退化为空串，而不是乱截。
    #[test]
    fn keeps_one_char_on_each_side() {
        let label = "SelectAction_视觉规范_v0.1.md ●";
        let out = ellipsize(label, 120.0); // 宽 190
        assert!(out.starts_with('S'), "{out}");
        assert!(out.ends_with('●'), "{out}");
        assert_eq!(ellipsize(label, 8.0), "");
    }

    /// 排版失败（measure 返回 None）时当作放不下，不 panic。
    #[test]
    fn measure_failure_is_treated_as_overflow() {
        let label = "SelectAction_视觉规范_v0.1.md ●";
        let out = middle_ellipsis_by(label, 182.0, |_| None);
        assert!(out.is_empty(), "{out}");
    }
}
