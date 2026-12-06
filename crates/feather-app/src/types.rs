use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use feather_core::{Document, SearchOptions, Selection, SnippetStop};
use feather_syntax::{HighlightSpan, LangKind, LangSpec, Syntax};

/// 软换行布局缓存：按行缓存折行后的字节区间。
pub struct WrapCache {
    pub generation: u64,
    pub width: f32,
    pub segments: HashMap<usize, Vec<(usize, usize)>>,
}

impl WrapCache {
    pub fn new(generation: u64, width: f32) -> Self {
        Self {
            generation,
            width,
            segments: HashMap::new(),
        }
    }
}

/// 一个标签页：文档 + 语法树 + 视图状态。
pub struct Tab {
    pub doc: Document,
    pub syntax: Syntax,
    pub sel: Selection,
    pub scroll_y: f32,
    pub scroll_x: f32,
    pub highlights: Vec<HighlightSpan>,
    pub hl_generation: u64,
    pub hl_window: (usize, usize),
    pub matches: Vec<(usize, usize)>,
    pub readonly_reason: Option<String>,
    pub external_conflict: bool,
    /// 磁盘文件已被外部删除（标签保留，保存时重建）。
    pub external_missing: bool,
    /// 最近一次文本修改时间，供自动保存判定。
    pub last_edit: std::time::Instant,
    /// 当前代际的全文快照，供高亮/插件复用，避免每帧克隆。
    pub text_cache: Option<(u64, String)>,
    /// 插件装饰：字节区间 + 样式名。
    pub decorations: Vec<(usize, usize, String)>,
    /// 光标处配对括号高亮缓存：(缓冲代际, 光标, 高亮字符区间)。
    pub bracket_cache: Option<(u64, usize, Vec<(usize, usize)>)>,
    /// 选中词全文出现位置（FE-8）。
    pub occurrences: Vec<(usize, usize)>,
    /// 计算 occurrence 时的 (代际, 选区起, 选区止)。
    pub occurrence_key: Option<(u64, usize, usize)>,
    /// 软换行视图：顶部行号与行内像素偏移。
    pub wrap_top: usize,
    pub wrap_off: f32,
    pub wrap_cache: Option<WrapCache>,
    /// 上次写入临时快照时的缓冲代际。
    pub snap_generation: u64,
    /// 折叠区间：`(起始行, 闭合行)`，起始行与闭合行保持可见，中间的行隐藏。
    pub folds: Vec<(usize, usize)>,
    /// 按 (缓冲代际, 语言) 缓存的可折叠区间。
    pub fold_cache: Option<(u64, String, Vec<(usize, usize)>)>,
    /// 软换行下的内容总高度缓存：(缓冲代际, 宽度, 折叠数, 总高度)。
    pub wrap_total: Option<(u64, f32, usize, f32)>,
    /// 导航窗格状态：根目录、已展开文件夹与滚动位置，各标签页互不影响。
    pub nav: TabNavState,
}

/// 单个标签页的导航窗格状态（只存内存，不写入会话文件）。
#[derive(Debug, Clone, Default)]
pub struct TabNavState {
    /// 当前根目录；`None` 表示尚未确定（首次显示时按文件目录或上一标签页确定）。
    pub root: Option<PathBuf>,
    /// 已展开的文件夹。
    pub expanded: HashSet<PathBuf>,
    /// 目录树的滚动偏移（像素）。
    pub scroll: f32,
    /// 目录树中选中的行（键盘导航与点击共用；路径）。
    pub selected: Option<PathBuf>,
}

impl Tab {
    pub fn new(doc: Document, spec: Arc<LangSpec>) -> Self {
        let mut syntax = Syntax::new(spec.clone());
        if doc.buffer.len() <= 256 * 1024 {
            let text = doc.text();
            syntax.parse(&text);
        }
        let mut doc = doc;
        doc.language = spec.id.clone();
        Self {
            doc,
            syntax,
            sel: Selection::default(),
            scroll_y: 0.0,
            scroll_x: 0.0,
            highlights: Vec::new(),
            hl_generation: 0,
            hl_window: (usize::MAX, usize::MAX),
            matches: Vec::new(),
            readonly_reason: None,
            external_conflict: false,
            external_missing: false,
            last_edit: std::time::Instant::now(),
            text_cache: None,
            decorations: Vec::new(),
            bracket_cache: None,
            occurrences: Vec::new(),
            occurrence_key: None,
            wrap_top: 0,
            wrap_off: 0.0,
            wrap_cache: None,
            snap_generation: 0,
            folds: Vec::new(),
            fold_cache: None,
            wrap_total: None,
            nav: TabNavState::default(),
        }
    }

    pub fn cursor_line(&self) -> usize {
        self.doc.buffer.line_of_byte(self.sel.head)
    }

    /// 当前文档的可折叠区间（已规范化）。来源按语言选择：Markdown 用标题/围栏扫描，
    /// 有整棵语法树的代码走语法结构，其余代码退回括号与块注释的词法扫描。
    /// 超过 `FOLD_LIMIT` 的大文件不提供折叠。
    pub fn fold_ranges(&self) -> Vec<(usize, usize)> {
        use feather_core::fold;
        let buffer = &self.doc.buffer;
        if buffer.len() > fold::FOLD_LIMIT {
            return Vec::new();
        }
        let generation = buffer.generation();
        let owned;
        let text: &str = match self.text_cache.as_ref() {
            Some((cached, text)) if *cached == generation => text.as_str(),
            _ => {
                owned = buffer.text();
                owned.as_str()
            }
        };
        let mut ranges = match self.syntax.spec.kind {
            LangKind::Markdown => fold::markdown_ranges(buffer),
            LangKind::Code | LangKind::Markup => {
                if self.syntax.has_tree() {
                    self.syntax.fold_ranges(text)
                } else {
                    // 没有语法树：字符串/注释里的括号不算括号，块注释本身可折叠
                    let skip = self.syntax.string_comment_spans(text);
                    let pairs: &[(u8, u8)] = if self.syntax.spec.kind == LangKind::Code {
                        &[(b'(', b')'), (b'[', b']'), (b'{', b'}')]
                    } else {
                        &[]
                    };
                    fold::bracket_ranges(buffer, text, &skip, pairs)
                }
            }
            _ => Vec::new(),
        };
        fold::normalize(&mut ranges);
        ranges
    }
}

#[cfg(test)]
mod fold_tests {
    use super::*;
    use feather_syntax::LanguageRegistry;

    fn tab(id: &str, text: &str) -> Tab {
        let spec = LanguageRegistry::builtin().resolve_id(id);
        Tab::new(Document::from_text(text.to_string(), None, 1), spec)
    }

    // 折叠来源按语言分发：Markdown 词法、有关键语法树、无语法树退回括号。
    #[test]
    fn fold_ranges_dispatch_by_language() {
        // Markdown：标题 + 围栏
        let ranges = tab("markdown", "# 标题\ntext\n```sh\nls\n```\n").fold_ranges();
        assert!(ranges.contains(&(0, 6)), "{ranges:?}");
        assert!(ranges.contains(&(2, 4)), "{ranges:?}");

        // Python：语法树给出的类主体
        assert_eq!(
            tab("python", "class A:\n    def m(self):\n        pass\n").fold_ranges(),
            vec![(0, 2)]
        );

        // C++：没有语法树（也没配 grammar），走括号扫描
        assert_eq!(
            tab("cpp", "void f() {\n    int x = 0;\n}\n").fold_ranges(),
            vec![(0, 2)]
        );

        // JSON：对象与数组
        let ranges = tab("json", "{\n  \"a\": [\n    1\n  ]\n}\n").fold_ranges();
        assert_eq!(ranges, vec![(0, 4), (1, 3)]);

        // 纯文本不提供折叠
        assert!(tab("plain", "a\nb\n").fold_ranges().is_empty());
    }

    // 超过 FOLD_LIMIT 的大文件不做扫描。
    #[test]
    fn fold_ranges_skip_large_files() {
        let text = "void f() {\n".repeat(200_000);
        assert!(text.len() > feather_core::fold::FOLD_LIMIT);
        assert!(tab("cpp", &text).fold_ranges().is_empty());
    }

    // CRLF 文档的行号与 LF 一致。
    #[test]
    fn fold_ranges_handle_crlf() {
        let ranges = tab("markdown", "# A\r\ntext\r\n## B\r\nb\r\n").fold_ranges();
        assert!(ranges.contains(&(0, 5)), "{ranges:?}");
    }
}

/// 选中文本拖放的手势状态机：按下（选区内）→ 移动越阈值 → 拖动 → 释放投放。
#[derive(Default)]
pub struct TextDragState {
    /// 已按下且未判定是拖动还是原地释放（移动越阈值→拖动，释放→按来源收尾）。
    pub armed: bool,
    /// armed 的进入来源：true=单击按在选区内（原地释放补做单击收起）；
    /// false=双击选词后按住（原地释放保持词选区）。
    pub armed_from_click: bool,
    /// armed 时按下的坐标与字节偏移（阈值判定 / 释放收起光标用）。
    pub down_x: f32,
    pub down_y: f32,
    pub down_offset: usize,
    /// armed 时的选区快照：触摸板双击（第二击落回原选区内）可恢复为拖动手势。
    pub armed_sel: Option<(usize, usize)>,
    /// 拖动进行中（已越过阈值，源文本保持选中显示）。
    pub active: bool,
    /// 拖动源区间（字节偏移），启动后不再变化。
    pub src: (usize, usize),
    /// 源文本快照；期间编辑被取消路径拦截，投放时不会失效。
    pub text: String,
    /// 当前投放点（字节偏移）；None 表示尚未定位。
    pub drop: Option<usize>,
}

impl TextDragState {
    /// 清空 armed/active 两种中间态（投放与取消共用）。
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 片段插入后的占位符会话：Tab / Shift+Tab 在占位符之间移动。
#[derive(Debug, Clone)]
pub struct SnippetSession {
    /// 会话所属的标签页下标；切换标签后自动失效。
    pub tab: usize,
    /// 绝对字节区间，按 Tab 顺序排列。
    pub stops: Vec<SnippetStop>,
    pub active: usize,
    /// 没有更多占位符时的落点。
    pub final_offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Editor,
    FindQuery,
    FindReplace,
    Palette,
    Settings,
    /// 导航窗格持有键盘焦点：方向键/回车操作目录树，Esc 返回编辑器。
    Nav,
}

pub struct FindState {
    pub active: bool,
    pub replace_mode: bool,
    pub query: String,
    pub replacement: String,
    pub options: SearchOptions,
    pub matches: Vec<(usize, usize)>,
    pub current: usize,
    pub focus_replace: bool,
    pub error: Option<String>,
    /// 匹配列表对应的缓冲代际：切换标签/撤销/自动重载后偏移会过期，
    /// 替换前据此判断是否需要先刷新。
    pub matches_generation: u64,
    /// 搜索历史（最近在前，退出时写入 settings.find.history）。
    pub history: Vec<String>,
    /// 上下键浏览历史时的位置；None 表示不在浏览（query 为当前草稿）。
    pub history_nav: Option<usize>,
    /// 浏览历史前的查询词草稿，按 Down 回到最底时恢复。
    pub draft: String,
}

impl Default for FindState {
    fn default() -> Self {
        Self {
            active: false,
            replace_mode: false,
            query: String::new(),
            replacement: String::new(),
            options: SearchOptions::default(),
            matches: Vec::new(),
            current: 0,
            focus_replace: false,
            error: None,
            matches_generation: 0,
            history: Vec::new(),
            history_nav: None,
            draft: String::new(),
        }
    }
}

/// 命令面板中一个条目要做的事。
#[derive(Clone)]
pub enum PaletteAction {
    /// 内置命令。
    Command(u16),
    /// 插件命令。
    Plugin { plugin: String, command: String },
    /// 跳转到指定行（1-based）。
    GotoLine(usize),
    /// 跳转到符号（字节偏移）。
    Symbol { offset: usize },
    /// 打开文件。
    File(std::path::PathBuf),
    /// 从模板新建。
    Template(usize),
    /// 插入代码片段。
    Snippet(usize),
    /// 卸载插件。
    PluginUninstall(String),
}

#[derive(Clone)]
pub struct CommandItem {
    pub label: String,
    pub action: PaletteAction,
}

/// 命令面板的工作模式，由输入前缀决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    /// 默认：命令 + 最近文件。
    #[default]
    Commands,
    /// `>`：仅命令。
    OnlyCommands,
    /// `@`：当前文件符号。
    Symbols,
    /// `:`：跳转到行。
    Lines,
    /// 外部调用（ui.pick / 模板 / 片段等）的纯列表选择。
    Picker,
    /// 重命名文件：单行文件名输入（带选区），回车执行。
    Rename,
}

pub struct PaletteState {
    pub active: bool,
    pub query: String,
    pub items: Vec<CommandItem>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub mode: PaletteMode,
    /// 面板顶部提示（Picker 模式使用）。
    pub title: Option<String>,
    /// 输入光标（字符索引），仅 Rename 模式使用。
    pub caret: usize,
    /// 选区锚点（字符索引）：与 `caret` 组成选区，`None` 表示无选区。
    pub anchor: Option<usize>,
}

impl Default for PaletteState {
    fn default() -> Self {
        Self {
            active: false,
            query: String::new(),
            items: Vec::new(),
            filtered: Vec::new(),
            selected: 0,
            mode: PaletteMode::Commands,
            title: None,
            caret: 0,
            anchor: None,
        }
    }
}

/// 新建模板 / 代码片段：`templates/` 与 `snippets/` 下的 JSON 数据。
#[derive(Debug, Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct TemplateEntry {
    pub name: String,
    pub language: String,
    pub body: String,
}

#[derive(Debug, Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct TemplatePack {
    pub templates: Vec<TemplateEntry>,
}

#[derive(Debug, Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct SnippetEntry {
    pub name: String,
    pub language: String,
    pub body: String,
}

#[derive(Debug, Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct SnippetPack {
    pub snippets: Vec<SnippetEntry>,
}

/// 图形化设置界面的条目标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingId {
    Theme,
    FontFamily,
    FontSize,
    LineHeight,
    TabWidth,
    UseSpaces,
    WordWrap,
    LineNumbers,
    NavPane,
    Folding,
    HighlightCurrent,
    AutoIndent,
    ContinueLists,
    ContinueComments,
    FocusMode,
    TypewriterMode,
    CloseTabMiddle,
    CloseTabRight,
    CloseTabDouble,
    TabCloseButton,
    RestoreSession,
    FormatOnSave,
    TrimTrailingWsOnSave,
    SmartHome,
    AutoSave,
    AutoSaveDelay,
    AutoReload,
    IndentGuides,
    CtrlTabMru,
    DimInactive,
    EditorZoom,
    PreviewZoom,
    Ligatures,
    PluginEnabled,
    PluginInstall,
    PluginUpdate,
    PluginUninstall,
    PluginReloadAll,
    PluginOpenDir,
    PluginLog,
    PluginErrors,
    LanguageDir,
    NotepadReplacement,
    ExternalTerminal,
    ResetKeybindings,
}

#[derive(Debug, Clone)]
pub enum SettingControl {
    /// 开关。
    Toggle { on: bool },
    /// 少量选项并排（如主题），点击直接选中。
    Choice { options: Vec<(&'static str, bool)> },
    /// 数值步进器：减 / 值 / 加。
    Stepper { value: String },
    /// 当前值 + 下拉箭头，点击循环切换（如字体）。
    Select { value: String },
    /// 数值滑块，附带一个数值胶囊。
    Slider {
        text: String,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
    },
    /// 文字按钮（如打开目录、恢复默认）。
    Action { text: String },
    /// 快捷键绑定；点击进入捕获状态。
    Shortcut {
        key: String,
        plugin: Option<(String, String)>,
        value: String,
    },
    /// 单个已安装插件的启用开关。
    Plugin { id: String, on: bool },
    /// 文件关联：格式 id + 开关 + 图标文件名。
    Assoc {
        id: String,
        enabled: bool,
        icon: String,
    },
    /// 仅展示说明，没有右侧控件（如加载失败、空列表）。
    Note,
}

/// 设置页中的一行：标题、可选说明，右侧控件。
#[derive(Debug, Clone)]
pub struct SettingRow {
    pub label: String,
    pub description: Option<String>,
    /// 普通设置项对应的设置键；快捷键行没有。
    pub id: Option<SettingId>,
    pub control: SettingControl,
}

/// 一组设置：标题 + 一张卡片（行之间由细分隔线相连）。
#[derive(Debug, Clone)]
pub struct SettingsGroup {
    pub title: String,
    pub rows: Vec<SettingRow>,
}

/// 设置界面左侧导航的分页。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Appearance,
    Editor,
    Files,
    Plugins,
    Associations,
    Shortcuts,
}

impl SettingsPage {
    /// 侧栏分页项，按显示顺序排列（各项目之间用统一间距）。
    pub const SIDEBAR_PAGES: &'static [SettingsPage] = &[
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Editor,
        SettingsPage::Files,
        SettingsPage::Plugins,
        SettingsPage::Associations,
        SettingsPage::Shortcuts,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SettingsPage::General => "通用",
            SettingsPage::Appearance => "外观",
            SettingsPage::Editor => "编辑器",
            SettingsPage::Files => "文件与预览",
            SettingsPage::Plugins => "插件",
            SettingsPage::Associations => "文件关联",
            SettingsPage::Shortcuts => "快捷键",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureTarget {
    Builtin(String),
    Plugin(String, String),
}

pub struct SettingsState {
    pub active: bool,
    pub page: SettingsPage,
    pub groups: Vec<SettingsGroup>,
    /// 当前页所有行（跨组连续编号）的选中下标。
    pub selected: usize,
    pub scroll: f32,
    pub capturing: Option<CaptureTarget>,
    /// 正在拖动滑块的行的下标。
    pub drag_slider: Option<usize>,
    /// 字体下拉列表是否展开。
    pub dropdown_open: bool,
    /// 字体下拉列表的滚动偏移。
    pub dropdown_scroll: f32,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            active: false,
            page: SettingsPage::General,
            groups: Vec::new(),
            selected: 0,
            scroll: 0.0,
            capturing: None,
            drag_slider: None,
            dropdown_open: false,
            dropdown_scroll: 0.0,
        }
    }
}
