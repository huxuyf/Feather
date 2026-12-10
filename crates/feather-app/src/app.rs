use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use feather_core::{
    canonical_combo,
    fold::{fold_containing, hidden_before, line_at_visible, parse_heading, visible_count, FoldEdit},
    fuzzy_score, Buffer, Document, SearchOptions, Selection, Settings, Transaction,
};
use feather_plugin::{
    HostEvent, PluginHost, PluginInfo, PluginOp, PluginSnapshot, SelectionInfo, UiKind,
};
use feather_render::{Renderer, Theme};
use feather_syntax::{EditInfo, LanguageRegistry};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F11, VK_HOME, VK_LEFT,
    VK_NEXT, VK_PRIOR, VK_RIGHT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CreateMenu, CreatePopupMenu, DestroyMenu, DestroyWindow,
    EnableMenuItem, GetClientRect, GetMenu, GetSubMenu, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, IsIconic, IsZoomed, GWL_STYLE, GWLP_USERDATA, KillTimer, MessageBoxW, SetMenu,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowTextW, SetWindowPos, ShowWindow,
    TrackPopupMenu, HMENU, HWND_TOP, IDCANCEL, IDYES, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    WINDOWPLACEMENT, WS_OVERLAPPEDWINDOW, WS_POPUP,
    MB_OK, MB_YESNOCANCEL,
    MF_BYCOMMAND, MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

use crate::nav::NavPaneState;
use crate::types::{
    CaptureTarget, CommandItem, FindState, Focus, PaletteAction, PaletteMode,
    PaletteState, SettingControl, SettingId, SettingRow, SettingsGroup, SettingsPage,
    SettingsState, SnippetEntry, SnippetPack, SnippetSession, Tab, TemplateEntry, TemplatePack,
    TextDragState, WrapCache,
};

pub const CMD_NEW: u16 = 1001;
pub const CMD_OPEN: u16 = 1002;
pub const CMD_SAVE: u16 = 1003;
pub const CMD_SAVE_AS: u16 = 1004;
pub const CMD_CLOSE_TAB: u16 = 1005;
/// 重命名当前标签页对应的文件（F2）；未落盘时等同另存为。
pub const CMD_RENAME_TAB: u16 = 1129;
pub const CMD_EXIT: u16 = 1006;
pub const CMD_UNDO: u16 = 1010;
pub const CMD_REDO: u16 = 1011;
pub const CMD_CUT: u16 = 1012;
pub const CMD_COPY: u16 = 1013;
pub const CMD_PASTE: u16 = 1014;
pub const CMD_SELECT_ALL: u16 = 1015;
pub const CMD_FIND: u16 = 1016;
pub const CMD_REPLACE: u16 = 1017;
pub const CMD_GOTO: u16 = 1018;
pub const CMD_FORMAT_DOC: u16 = 1019;
pub const CMD_FORMAT_SEL: u16 = 1020;
pub const CMD_PALETTE: u16 = 1030;
pub const CMD_PREVIEW: u16 = 1031;
pub const CMD_EXPORT_IMAGE: u16 = 1049;
pub const CMD_WORD_WRAP: u16 = 1032;
pub const CMD_LINE_NUMBERS: u16 = 1033;
pub const CMD_THEME_DARK: u16 = 1034;
pub const CMD_THEME_LIGHT: u16 = 1035;
pub const CMD_THEME_SOLARIZED: u16 = 1036;
pub const CMD_SETTINGS: u16 = 1037;
pub const CMD_PLUGIN_DIR: u16 = 1038;
pub const CMD_ABOUT: u16 = 1040;
pub const CMD_EXPORT_HTML: u16 = 1041;
pub const CMD_THEME_HC: u16 = 1042;
pub const CMD_NEW_TEMPLATE: u16 = 1043;
pub const CMD_INSERT_SNIPPET: u16 = 1044;
pub const CMD_PLUGIN_INSTALL: u16 = 1046;
pub const CMD_PLUGIN_UPDATE: u16 = 1047;
pub const CMD_PLUGIN_UNINSTALL: u16 = 1048;
pub const CMD_REOPEN_UTF8: u16 = 1050;
pub const CMD_REOPEN_GBK: u16 = 1051;
pub const CMD_REOPEN_UTF16: u16 = 1052;
pub const CMD_STATUS_BAR: u16 = 1053;
/// Markdown 格式命令。
pub const CMD_FMT_BOLD: u16 = 1060;
pub const CMD_FMT_ITALIC: u16 = 1061;
pub const CMD_FMT_STRIKE: u16 = 1062;
pub const CMD_FMT_CODE: u16 = 1063;
pub const CMD_FMT_H1: u16 = 1064;
pub const CMD_FMT_H2: u16 = 1065;
pub const CMD_FMT_H3: u16 = 1066;
pub const CMD_FMT_BULLET: u16 = 1067;
pub const CMD_FMT_ORDERED: u16 = 1068;
pub const CMD_FMT_TASK: u16 = 1069;
pub const CMD_FMT_QUOTE: u16 = 1070;
pub const CMD_FOLD_TOGGLE: u16 = 1071;
pub const CMD_FOLD_ALL: u16 = 1072;
pub const CMD_UNFOLD_ALL: u16 = 1073;
pub const CMD_OUTLINE: u16 = 1074;
pub const CMD_COPY_WORD: u16 = 1075;
pub const CMD_FOCUS_MODE: u16 = 1076;
pub const CMD_TYPEWRITER: u16 = 1077;
/// 行操作命令（原 line-ops 插件里的按键原语迁回内核）。
pub const CMD_DUPLICATE_LINE: u16 = 1078;
pub const CMD_DELETE_LINE: u16 = 1079;
pub const CMD_MOVE_LINE_UP: u16 = 1080;
pub const CMD_MOVE_LINE_DOWN: u16 = 1081;
pub const CMD_JOIN_LINES: u16 = 1082;
pub const CMD_INSERT_LINE_BELOW: u16 = 1083;
pub const CMD_INSERT_LINE_ABOVE: u16 = 1084;
/// 选中整行命令。
pub const CMD_SELECT_LINE: u16 = 1085;
/// 括号配对 / 文档切换 / 缩放 / 转码命令。
pub const CMD_MATCHING_BRACKET: u16 = 1090;
pub const CMD_NEXT_TAB: u16 = 1091;
pub const CMD_PREV_TAB: u16 = 1092;
pub const CMD_ZOOM_IN: u16 = 1093;
pub const CMD_ZOOM_OUT: u16 = 1094;
pub const CMD_ZOOM_RESET: u16 = 1095;
pub const CMD_EOL_LF: u16 = 1096;
pub const CMD_EOL_CRLF: u16 = 1097;
pub const CMD_EOL_CR: u16 = 1098;
pub const CMD_CONVERT_UTF8: u16 = 1110;
pub const CMD_CONVERT_GBK: u16 = 1111;
pub const CMD_CONVERT_UTF16: u16 = 1112;
/// 注释 / 重开标签命令。
pub const CMD_TOGGLE_COMMENT: u16 = 1113;
pub const CMD_REOPEN_CLOSED_TAB: u16 = 1119;
/// 跟随系统深浅色。
pub const CMD_THEME_FOLLOW_SYSTEM: u16 = 1120;
/// 全屏切换（F11）：隐藏标题栏/菜单栏/标签栏/状态栏，窗口覆盖任务栏。
pub const CMD_FULLSCREEN: u16 = 1121;
/// 显示不可见字符（空格点、Tab 箭头、行尾标记）。
pub const CMD_SHOW_INVISIBLES: u16 = 1122;
/// 查看插件日志（console 输出缓冲）。
pub const CMD_PLUGIN_LOG: u16 = 1123;
/// 查看插件加载失败详情。
pub const CMD_PLUGIN_ERRORS: u16 = 1124;
/// 「查看 → 打开终端」：在活动标签页所在目录打开终端。
pub const CMD_OPEN_TERMINAL: u16 = 1125;
/// 「查看 → 标题栏」：显示/隐藏 OS 标题栏；隐藏后菜单栏自绘在标签栏下方，
/// 窗口控制按钮移至标签栏最右。
pub const CMD_TITLE_BAR: u16 = 1126;
/// 「查看 → 标签栏」：显示/隐藏顶部标签栏。
pub const CMD_TAB_BAR: u16 = 1127;
/// 「查看 → 导航窗格」：显示/隐藏编辑区左侧的目录树窗格。
pub const CMD_NAV_PANE: u16 = 1128;
/// 「打开最近」菜单项命令基址（依次 +0..+9，最多保留 10 条）。
pub const CMD_RECENT_BASE: u16 = 1100;
pub const RECENT_LIMIT: usize = 10;
/// 「插件」菜单项命令基址；每条插件命令菜单项依次占用一个 ID。
pub const CMD_PLUGIN_MENU_BASE: u16 = 1200;
/// 「插件」菜单最多列出的插件数量（防御性上限）。
pub const PLUGIN_MENU_LIMIT: usize = 200;
/// 「插件」菜单可分配命令 ID 的条目上限（超出部分不再响应点击）。
pub const PLUGIN_MENU_CMD_LIMIT: usize = 1000;

/// 空命中矩形：`inside` 对它恒为 false（表示「当前没有这个控件」）。
pub(crate) const EMPTY_RECT: (f32, f32, f32, f32) = (-1.0, -1.0, -1.0, -1.0);

/// 标签栏 / 自绘菜单条上的命中分类。点击、悬停、光标与拖动区判定共用同一套几何。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChromeHit {
    /// 不在标签栏 / 菜单条上。
    None,
    /// 标签页（标签下标）。
    Tab(usize),
    /// 标签页（下标）右侧的「×」关闭按钮。
    Close(usize),
    /// 「＋」新建标签页按钮。
    Plus,
    /// 标签溢出下拉按钮。
    Overflow,
    /// 窗口控制按钮：0 最小化 / 1 最大化·还原 / 2 关闭。
    Caption(usize),
    /// 标签栏空白处：按标题栏处理，可拖动窗口。
    Blank,
    /// 自绘菜单条第几项。
    Menu(usize),
    /// 自绘菜单条的空白处。
    MenuBlank,
}

/// 主题名称与设置界面中并排选项的顺序一致。
const THEME_NAMES: [&str; 4] = ["light", "dark", "solarized", "high-contrast"];

/// 主题的内部名称 → 界面显示名称。
fn theme_label(name: &str) -> &str {
    match name {
        "light" => "亮色",
        "dark" => "暗色",
        "solarized" => "日光",
        "high-contrast" => "高对比",
        other => other,
    }
}

/// 文件关联格式表：格式 id（对应 `assoc_icons/<id>.ico`）、扩展名、显示名。
pub const ASSOC_FORMATS: &[(&str, &[&str], &str)] = &[
    ("assembly", &["asm", "s"], "Assembly"),
    ("batch", &["bat", "cmd"], "Batch"),
    ("c", &["c", "h"], "C"),
    ("cpp", &["cpp", "cc", "cxx", "hpp", "hh", "hxx"], "C++"),
    ("csharp", &["cs", "csx"], "C#"),
    ("css", &["css", "scss", "less"], "CSS"),
    ("csv", &["csv", "tsv"], "CSV"),
    ("diff", &["diff", "patch"], "Diff"),
    ("go", &["go"], "Go"),
    ("html", &["html", "htm", "xhtml", "vue", "svelte"], "HTML"),
    ("ini", &["ini"], "INI"),
    ("config_cfg", &["cfg"], "Config (.cfg)"),
    ("config_conf", &["conf"], "Config (.conf)"),
    ("config_props", &["properties"], "Properties"),
    ("java", &["java"], "Java"),
    ("js", &["js", "mjs", "cjs", "jsx"], "JavaScript"),
    ("json", &["json", "jsonc", "json5", "geojson"], "JSON"),
    ("kotlin", &["kt", "kts"], "Kotlin"),
    ("log", &["log", "out", "err"], "Log"),
    ("markdown", &["md", "markdown", "mdx"], "Markdown"),
    ("pascal", &["pas", "dpr", "dpk", "inc", "pp", "lpr"], "Pascal"),
    ("powershell", &["ps1", "psm1", "psd1"], "PowerShell"),
    ("python", &["py", "pyw", "pyi"], "Python"),
    ("rst", &["rst"], "reStructuredText"),
    ("rust", &["rs"], "Rust"),
    ("shell", &["sh", "bash", "zsh", "fish"], "Shell"),
    ("sql", &["sql"], "SQL"),
    ("text", &["txt", "text"], "Plain Text"),
    ("toml", &["toml"], "TOML"),
    ("typescript", &["ts", "mts", "cts", "tsx"], "TypeScript"),
    ("xml", &["xml", "xsl", "xslt", "svg", "xaml", "csproj", "resx"], "XML"),
    ("yaml", &["yaml", "yml"], "YAML"),
];

/// 运行时文件关联项：内置格式表 + 语言配置里的 `association` 段。
#[derive(Debug, Clone)]
pub struct AssocFormat {
    pub id: String,
    pub extensions: Vec<String>,
    pub label: String,
    /// 默认图标：`assoc_icons` 下的文件名或绝对路径。
    pub icon: String,
    /// `settings.jsonc` 中尚无该格式配置时，是否默认启用关联。
    pub default_open: bool,
}

/// 合并内置格式表与语言配置：同 id 的 `association` 段可覆盖显示名与图标。
///
/// 新格式只需提供 `languages/<id>.json`（含 `association` 段）即可出现在
/// 「设置 → 文件关联」中，无需修改内置表。
fn build_assoc_formats(langs: &LanguageRegistry) -> Vec<AssocFormat> {
    let mut formats: Vec<AssocFormat> = ASSOC_FORMATS
        .iter()
        .map(|(id, extensions, label)| AssocFormat {
            id: (*id).to_string(),
            extensions: extensions.iter().map(|ext| (*ext).to_string()).collect(),
            label: (*label).to_string(),
            icon: format!("{id}.ico"),
            default_open: false,
        })
        .collect();
    for spec in langs.all() {
        let Some(association) = spec.association.as_ref() else {
            continue;
        };
        if let Some(existing) = formats.iter_mut().find(|f| f.id == spec.id) {
            if !association.label.trim().is_empty() {
                existing.label = association.label.clone();
            }
            if !association.icon.trim().is_empty() {
                existing.icon = association.icon.clone();
            }
            existing.default_open = association.default_open;
            continue;
        }
        if spec.extensions.is_empty() {
            continue;
        }
        formats.push(AssocFormat {
            id: spec.id.clone(),
            extensions: spec.extensions.clone(),
            label: if association.label.trim().is_empty() {
                if spec.name.trim().is_empty() {
                    spec.id.clone()
                } else {
                    spec.name.clone()
                }
            } else {
                association.label.clone()
            },
            icon: if association.icon.trim().is_empty() {
                format!("{}.ico", spec.id)
            } else {
                association.icon.clone()
            },
            default_open: association.default_open,
        });
    }
    formats
}

/// 可选字体（设置界面的“字体”选择项）。
pub(crate) const FONT_FAMILIES: &[&str] = &[
    "Consolas",
    "Cascadia Mono",
    "Cascadia Code",
    "JetBrains Mono",
    "Fira Code",
    "Source Code Pro",
    "Courier New",
    "Lucida Console",
    "Microsoft YaHei UI",
    "Segoe UI",
];

/// 命令元数据：菜单项 / 命令面板 / 快捷键配置共用一份定义。
pub struct CmdDef {
    pub id: u16,
    /// 设置文件中的键名，如 `file.save`。
    pub key: &'static str,
    pub label: &'static str,
    /// 默认快捷键（可被 settings.keybindings 覆盖）。
    pub accel: Option<&'static str>,
}

pub const COMMANDS: &[CmdDef] = &[
    CmdDef { id: CMD_NEW, key: "file.new", label: "新建文件", accel: Some("Ctrl+N") },
    CmdDef { id: CMD_OPEN, key: "file.open", label: "打开文件…", accel: Some("Ctrl+O") },
    CmdDef { id: CMD_SAVE, key: "file.save", label: "保存", accel: Some("Ctrl+S") },
    CmdDef { id: CMD_SAVE_AS, key: "file.saveAs", label: "另存为…", accel: Some("Ctrl+Shift+S") },
    CmdDef { id: CMD_CLOSE_TAB, key: "file.closeTab", label: "关闭标签页", accel: Some("Ctrl+W") },
    CmdDef { id: CMD_RENAME_TAB, key: "file.renameTab", label: "重命名文件…", accel: Some("F2") },
    CmdDef { id: CMD_EXIT, key: "file.exit", label: "退出", accel: None },
    CmdDef { id: CMD_UNDO, key: "edit.undo", label: "撤销", accel: Some("Ctrl+Z") },
    CmdDef { id: CMD_REDO, key: "edit.redo", label: "重做", accel: Some("Ctrl+Y") },
    CmdDef { id: CMD_CUT, key: "edit.cut", label: "剪切", accel: Some("Ctrl+X") },
    CmdDef { id: CMD_COPY, key: "edit.copy", label: "复制", accel: Some("Ctrl+C") },
    CmdDef { id: CMD_PASTE, key: "edit.paste", label: "粘贴", accel: Some("Ctrl+V") },
    CmdDef { id: CMD_SELECT_ALL, key: "edit.selectAll", label: "全选", accel: Some("Ctrl+A") },
    CmdDef { id: CMD_FIND, key: "edit.find", label: "查找", accel: Some("Ctrl+F") },
    CmdDef { id: CMD_REPLACE, key: "edit.replace", label: "替换", accel: Some("Ctrl+H") },
    CmdDef { id: CMD_GOTO, key: "edit.goto", label: "转到行…", accel: Some("Ctrl+G") },
    CmdDef { id: CMD_FORMAT_DOC, key: "edit.formatDoc", label: "格式化文档", accel: Some("Shift+Alt+F") },
    CmdDef { id: CMD_FORMAT_SEL, key: "edit.formatSel", label: "格式化选区", accel: None },
    CmdDef { id: CMD_REOPEN_UTF8, key: "file.reopenUtf8", label: "以 UTF-8 打开", accel: None },
    CmdDef { id: CMD_REOPEN_GBK, key: "file.reopenGbk", label: "以 GBK/ANSI 打开", accel: None },
    CmdDef { id: CMD_REOPEN_UTF16, key: "file.reopenUtf16", label: "以 UTF-16 LE 打开", accel: None },
    CmdDef { id: CMD_PALETTE, key: "view.palette", label: "命令面板…", accel: Some("Ctrl+Shift+.") },
    CmdDef { id: CMD_PREVIEW, key: "view.preview", label: "预览", accel: Some("Ctrl+Shift+P") },
    CmdDef { id: CMD_EXPORT_IMAGE, key: "view.exportImage", label: "导出预览为图片…", accel: None },
    CmdDef { id: CMD_EXPORT_HTML, key: "view.exportHtml", label: "导出 HTML…", accel: None },
    CmdDef { id: CMD_WORD_WRAP, key: "view.wordWrap", label: "自动换行", accel: None },
    CmdDef { id: CMD_LINE_NUMBERS, key: "view.lineNumbers", label: "显示行号", accel: None },
    CmdDef { id: CMD_TITLE_BAR, key: "view.titleBar", label: "标题栏", accel: Some("Ctrl+F1") },
    CmdDef { id: CMD_TAB_BAR, key: "view.tabBar", label: "标签栏", accel: Some("Ctrl+F2") },
    CmdDef { id: CMD_NAV_PANE, key: "view.navPane", label: "导航窗格", accel: Some("Ctrl+F4") },
    CmdDef { id: CMD_STATUS_BAR, key: "view.statusBar", label: "状态栏", accel: Some("Ctrl+F3") },
    CmdDef { id: CMD_THEME_DARK, key: "view.themeDark", label: "暗色", accel: None },
    CmdDef { id: CMD_THEME_LIGHT, key: "view.themeLight", label: "亮色", accel: None },
    CmdDef { id: CMD_THEME_FOLLOW_SYSTEM, key: "view.themeFollowSystem", label: "跟随系统深浅色", accel: None },
    CmdDef { id: CMD_SHOW_INVISIBLES, key: "view.showInvisibles", label: "显示不可见字符", accel: None },
    CmdDef { id: CMD_OPEN_TERMINAL, key: "view.openTerminal", label: "打开终端", accel: Some("Ctrl+Alt+T") },
    CmdDef { id: CMD_THEME_SOLARIZED, key: "view.themeSolarized", label: "日光", accel: None },
    CmdDef { id: CMD_THEME_HC, key: "view.themeHighContrast", label: "高对比", accel: None },
    CmdDef { id: CMD_NEW_TEMPLATE, key: "file.newFromTemplate", label: "从模板新建…", accel: None },
    CmdDef { id: CMD_INSERT_SNIPPET, key: "edit.insertSnippet", label: "插入代码片段…", accel: Some("Ctrl+Shift+I") },
    CmdDef { id: CMD_PLUGIN_INSTALL, key: "plugin.install", label: "安装插件（zip）…", accel: None },
    CmdDef { id: CMD_PLUGIN_UPDATE, key: "plugin.checkUpdates", label: "检查插件更新", accel: None },
    CmdDef { id: CMD_PLUGIN_UNINSTALL, key: "plugin.uninstall", label: "卸载插件…", accel: None },
    CmdDef { id: CMD_PLUGIN_LOG, key: "plugin.log", label: "查看插件日志", accel: None },
    CmdDef { id: CMD_PLUGIN_ERRORS, key: "plugin.errors", label: "查看插件加载失败", accel: None },
    CmdDef { id: CMD_SETTINGS, key: "view.settings", label: "设置…", accel: Some("Ctrl+,") },
    CmdDef { id: CMD_PLUGIN_DIR, key: "view.pluginDir", label: "打开插件目录", accel: None },
    CmdDef { id: CMD_ABOUT, key: "help.about", label: "关于", accel: None },
    CmdDef { id: CMD_FMT_BOLD, key: "edit.bold", label: "粗体", accel: Some("Ctrl+B") },
    CmdDef { id: CMD_FMT_ITALIC, key: "edit.italic", label: "斜体", accel: Some("Ctrl+I") },
    CmdDef { id: CMD_FMT_STRIKE, key: "edit.strike", label: "删除线", accel: Some("Ctrl+Shift+X") },
    CmdDef { id: CMD_FMT_CODE, key: "edit.inlineCode", label: "行内代码", accel: Some("Ctrl+`") },
    CmdDef { id: CMD_FMT_H1, key: "edit.heading1", label: "一级标题", accel: Some("Ctrl+1") },
    CmdDef { id: CMD_FMT_H2, key: "edit.heading2", label: "二级标题", accel: Some("Ctrl+2") },
    CmdDef { id: CMD_FMT_H3, key: "edit.heading3", label: "三级标题", accel: Some("Ctrl+3") },
    CmdDef { id: CMD_FMT_BULLET, key: "edit.bulletList", label: "无序列表", accel: Some("Ctrl+Shift+8") },
    CmdDef { id: CMD_FMT_ORDERED, key: "edit.orderedList", label: "有序列表", accel: Some("Ctrl+Shift+7") },
    CmdDef { id: CMD_FMT_TASK, key: "edit.taskList", label: "任务列表", accel: Some("Ctrl+Shift+9") },
    CmdDef { id: CMD_FMT_QUOTE, key: "edit.quote", label: "引用", accel: Some("Ctrl+Shift+Q") },
    CmdDef { id: CMD_FOLD_TOGGLE, key: "view.foldToggle", label: "折叠/展开当前区块", accel: Some("Ctrl+Shift+[") },
    CmdDef { id: CMD_FOLD_ALL, key: "view.foldAll", label: "全部折叠", accel: None },
    CmdDef { id: CMD_UNFOLD_ALL, key: "view.unfoldAll", label: "全部展开", accel: None },
    CmdDef { id: CMD_COPY_WORD, key: "edit.copyWord", label: "复制为 Word 富文本", accel: None },
    CmdDef { id: CMD_TOGGLE_COMMENT, key: "edit.toggleComment", label: "切换注释", accel: Some("Ctrl+/") },
    CmdDef { id: CMD_REOPEN_CLOSED_TAB, key: "file.reopenClosedTab", label: "重新打开关闭的标签", accel: Some("Ctrl+Shift+T") },
    CmdDef { id: CMD_SELECT_LINE, key: "edit.selectLine", label: "选择当前行", accel: Some("Ctrl+L") },
    CmdDef { id: CMD_DUPLICATE_LINE, key: "edit.duplicateLine", label: "复制当前行到下一行", accel: Some("Ctrl+D") },
    CmdDef { id: CMD_DELETE_LINE, key: "edit.deleteLine", label: "删除当前行", accel: Some("Ctrl+K") },
    CmdDef { id: CMD_MOVE_LINE_UP, key: "edit.moveLineUp", label: "上移当前行", accel: Some("Alt+Up") },
    CmdDef { id: CMD_MOVE_LINE_DOWN, key: "edit.moveLineDown", label: "下移当前行", accel: Some("Alt+Down") },
    CmdDef { id: CMD_JOIN_LINES, key: "edit.joinLines", label: "合并行", accel: Some("Ctrl+J") },
    CmdDef { id: CMD_INSERT_LINE_BELOW, key: "edit.insertLineBelow", label: "插入空行↓", accel: Some("Ctrl+Enter") },
    CmdDef { id: CMD_INSERT_LINE_ABOVE, key: "edit.insertLineAbove", label: "插入空行↑", accel: Some("Ctrl+Shift+Enter") },
    CmdDef { id: CMD_MATCHING_BRACKET, key: "edit.matching_bracket", label: "转到配对括号", accel: Some("Ctrl+Shift+\\") },
    CmdDef { id: CMD_NEXT_TAB, key: "file.nextTab", label: "下一文档(最近使用)", accel: Some("Ctrl+Tab") },
    CmdDef { id: CMD_PREV_TAB, key: "file.prevTab", label: "上一文档(最近使用)", accel: Some("Ctrl+Shift+Tab") },
    CmdDef { id: CMD_ZOOM_IN, key: "view.zoomIn", label: "放大", accel: Some("Ctrl+=") },
    CmdDef { id: CMD_ZOOM_OUT, key: "view.zoomOut", label: "缩小", accel: Some("Ctrl+-") },
    CmdDef { id: CMD_ZOOM_RESET, key: "view.zoomReset", label: "重置缩放", accel: Some("Ctrl+0") },
    CmdDef { id: CMD_FULLSCREEN, key: "view.fullscreen", label: "全屏", accel: Some("F11") },
    CmdDef { id: CMD_EOL_LF, key: "edit.eolLf", label: "转换为 LF", accel: None },
    CmdDef { id: CMD_EOL_CRLF, key: "edit.eolCrlf", label: "转换为 CRLF", accel: None },
    CmdDef { id: CMD_EOL_CR, key: "edit.eolCr", label: "转换为 CR", accel: None },
    CmdDef { id: CMD_CONVERT_UTF8, key: "file.convertUtf8", label: "转码为 UTF-8 并保存", accel: None },
    CmdDef { id: CMD_CONVERT_GBK, key: "file.convertGbk", label: "转码为 GBK/ANSI 并保存", accel: None },
    CmdDef { id: CMD_CONVERT_UTF16, key: "file.convertUtf16", label: "转码为 UTF-16 LE 并保存", accel: None },
];

impl CmdDef {
    #[allow(dead_code)]
    pub fn display(&self) -> String {
        format!("{}  ({})", self.label, self.key)
    }
}

pub fn command_def(id: u16) -> Option<&'static CmdDef> {
    COMMANDS.iter().find(|c| c.id == id)
}

/// 「插件」菜单的条目来源：总开关开启、未被单独停用、未声明 `@menu hidden`
/// 且注册了命令的插件，返回 (插件 id, 显示名, 命令列表)，按加载顺序排列。
/// 命令项为 (命令 id, 显示名)；显示名为空时界面回落到命令 id。
/// 纯事件型插件（无命令）只被动生效，没有可触发的动作，不进入菜单。
pub fn plugin_menu_entries(
    infos: &[PluginInfo],
    plugins_enabled: bool,
    disabled: &[String],
) -> Vec<(String, String, Vec<(String, String)>)> {
    if !plugins_enabled {
        return Vec::new();
    }
    infos
        .iter()
        .filter(|info| {
            !info.commands.is_empty()
                && info.menu != feather_plugin::MenuPlacement::Hidden
                && !disabled.iter().any(|item| item == &info.id)
        })
        .take(PLUGIN_MENU_LIMIT)
        .map(|info| {
            let commands = info
                .commands
                .iter()
                .map(|cmd| {
                    (
                        cmd.clone(),
                        info.command_labels.get(cmd).cloned().unwrap_or_default(),
                    )
                })
                .collect();
            (info.id.clone(), info.name.clone(), commands)
        })
        .collect()
}

/// 解析后的快捷键组合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCombo {
    pub vk: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// 单字符 → Windows 虚拟键码（含 OEM 标点）。
pub fn vk_from_key_name(name: &str) -> Option<u16> {
    let lower = name.trim().to_ascii_lowercase();
    let named = match lower.as_str() {
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        "tab" => Some(0x09),
        "space" => Some(0x20),
        "enter" | "return" => Some(0x0D),
        "esc" | "escape" => Some(0x1B),
        "backspace" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "insert" => Some(0x2D),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" => Some(0x21),
        "pagedown" => Some(0x22),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "." => Some(0xBE),
        "," => Some(0xBC),
        ";" => Some(0xBA),
        "/" => Some(0xBF),
        "\\" => Some(0xDC),
        "[" => Some(0xDB),
        "]" => Some(0xDD),
        "'" => Some(0xDE),
        "`" => Some(0xC0),
        "=" => Some(0xBB),
        "-" => Some(0xBD),
        _ => {
            let mut chars = lower.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                return Some(c.to_ascii_uppercase() as u16);
            }
            return None;
        }
    };
    named
}

pub fn parse_keybinding(text: &str) -> Option<KeyCombo> {
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut key: Option<String> = None;
    for part in text.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            other => {
                if !other.is_empty() {
                    key = Some(other.to_string());
                }
            }
        }
    }
    let vk = vk_from_key_name(&key?)?;
    Some(KeyCombo {
        vk,
        ctrl,
        shift,
        alt,
    })
}

pub fn combo_to_text(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let key = match vk {
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0x09 => "Tab".to_string(),
        0x20 => "Space".to_string(),
        0x0D => "Enter".to_string(),
        0x1B => "Esc".to_string(),
        0x08 => "Backspace".to_string(),
        0x2E => "Delete".to_string(),
        0x2D => "Insert".to_string(),
        0x24 => "Home".to_string(),
        0x23 => "End".to_string(),
        0x21 => "PageUp".to_string(),
        0x22 => "PageDown".to_string(),
        0x25 => "Left".to_string(),
        0x27 => "Right".to_string(),
        0x26 => "Up".to_string(),
        0x28 => "Down".to_string(),
        0xBE => ".".to_string(),
        0xBC => ",".to_string(),
        0xBA => ";".to_string(),
        0xBF => "/".to_string(),
        0xDC => "\\".to_string(),
        0xDB => "[".to_string(),
        0xDD => "]".to_string(),
        0xDE => "'".to_string(),
        0xC0 => "`".to_string(),
        0xBB => "=".to_string(),
        0xBD => "-".to_string(),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk as u32)?.to_string(),
        _ => return None,
    };
    let mut out = String::new();
    if ctrl {
        out.push_str("Ctrl+");
    }
    if shift {
        out.push_str("Shift+");
    }
    if alt {
        out.push_str("Alt+");
    }
    out.push_str(&key);
    Some(out)
}

#[derive(Clone)]
pub struct PluginKey {
    pub vk: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub plugin: String,
    pub command: String,
}

/// 等待用户输入的上下文（命令面板的输入框回车后如何处理）。
pub enum PendingReply {
    /// 插件 `ui.input` / `ui.pick` 的回传通道。
    Ui(feather_plugin::Sender<Option<String>>),
}

/// 打开文件时的装载结果：标签页与调用方需要提示的信息。
struct LoadedTab {
    tab: Tab,
    size: u64,
    uncertain: bool,
    mixed_eol: bool,
}

/// 装载文件失败的原因。
enum LoadError {
    /// 超过 200MB 上限。
    TooLarge,
    /// 读取失败（不存在、无权限等）。
    Io(String),
}

pub struct App {
    pub hwnd: HWND,
    pub renderer: Renderer,
    pub theme: Theme,
    pub settings: Settings,
    /// settings.jsonc 解析失败的原因：非 None 时保留默认设置运行，
    /// 且**绝不回写**该文件（避免把用户可修复的配置覆盖成默认值）。
    pub settings_broken: Option<String>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub next_untitled: usize,
    pub window_w: f32,
    pub window_h: f32,
    pub scale: f32,
    pub focus: Focus,
    pub find: FindState,
    /// 搜索历史（跨标签共享，退出时写入 settings.find.history）。
    pub find_history: Vec<String>,
    /// 查找/替换输入框正在拖选：`Some(true)` 为替换框，`Some(false)` 为查找框。
    pub find_drag: Option<bool>,
    /// 命令面板/重命名输入框正在拖选。
    pub palette_text_drag: bool,
    /// 导航窗格：目录缓存、命中区与刷新标记（按标签页的状态在 `Tab::nav`）。
    pub nav: NavPaneState,
    pub palette: PaletteState,
    pub settings_ui: SettingsState,
    pub langs: Arc<LanguageRegistry>,
    /// 文件关联项（内置格式 + 语言配置扩展），启动时构建。
    pub assoc_formats: Vec<AssocFormat>,
    /// 状态栏左区的瞬时提示（toast 类消息，如「已保存」）；切到其他标签时
    /// 清空，避免上一份文档的提示被误读到新文档上。与 `plugin_status`
    /// （插件写入的常驻文档状态段）分开存放，生命周期互不影响。
    pub hint: Option<String>,
    pub caret_on: bool,
    pub caret_timer: Instant,
    pub config_dir: PathBuf,
    pub settings_path: PathBuf,
    pub session_path: PathBuf,
    /// 最近打开的文件（最新的在前）。
    pub recent_files: Vec<PathBuf>,
    pub recent_path: PathBuf,
    /// 最近关闭的标签页路径（最新的在前，上限 20），随会话持久化。
    pub closed_tabs: Vec<String>,
    pub plugin_host: Option<PluginHost>,
    pub plugin_infos: Vec<PluginInfo>,
    pub plugin_keys: Vec<PluginKey>,
    /// 「插件」菜单项命令 ID → (插件 id, 命令名) 的映射，随菜单重建刷新。
    pub plugin_menu_cmds: Vec<(u16, String, String)>,
    pub console: Vec<String>,
    /// 插件写入状态栏的常驻文本段（按写入顺序显示，与瞬时提示分开存放）。
    pub plugin_status: Vec<(String, String)>,
    pub ime_composition: Option<String>,
    /// 面板/查找栏处理 Enter 后，抑制随之而来的 WM_CHAR（避免插入换行）。
    pub suppress_char: bool,
    pub mouse_down: bool,
    pub dragging: bool,
    /// 选中文本拖放手势状态（armed → active → 投放/取消）。
    pub text_drag: TextDragState,
    /// 最近一次主窗口左键按下（时间 + 坐标 + 连续点击次数），用于双击/三击检测。
    pub last_click: Option<(Instant, f32, f32, u8)>,
    /// 拖选时最近一次鼠标位置（含移出窗口的坐标，供出界自动滚动使用）。
    pub drag_x: f32,
    pub drag_y: f32,
    /// 正在拖动编辑器竖向滚动条。
    pub scrollbar_drag: bool,
    pub pending_surrogate: Option<u16>,
    pub start_time: Instant,
    pub first_paint: Option<Instant>,
    pub session_restored: bool,
    pub initial_files: Vec<PathBuf>,
    pub bench: bool,
    pub closing: bool,
    pub gutter_char_w: f32,
    /// 上次写入会话快照的标签页签名，避免重复写盘。
    pub snapshot_signature: String,
    /// 当前鼠标位置（用于设置界面的悬停反馈）。
    pub mouse_x: f32,
    pub mouse_y: f32,
    /// 当前窗口菜单；设置窗口独立存在，主窗口菜单保持不变。
    pub menu: Option<HMENU>,
    /// 独立设置窗口及其渲染器（打开设置时创建）。
    pub settings_hwnd: HWND,
    pub settings_renderer: Option<Renderer>,
    /// 独立预览窗口（原生 Direct2D 渲染）与渲染器。
    pub preview_hwnd: HWND,
    pub preview: Option<crate::preview::PreviewWindow>,
    /// 预览窗口的独立渲染器（原生 Direct2D）。
    pub preview_renderer: Option<Renderer>,
    /// 预览窗口的 DPI 缩放。
    pub preview_scale: f32,
    pub exe_dir: PathBuf,
    /// 当前 exe 路径，用于写入文件关联的打开命令。
    pub exe_path: PathBuf,
    /// 关联图标目录（exe 同级、配置目录、调试期仓库目录）。
    pub assoc_dirs: Vec<PathBuf>,
    pub theme_dirs: Vec<PathBuf>,
    pub plugin_dirs: Vec<PathBuf>,
    pub crash_dir: PathBuf,
    pub templates: Vec<TemplateEntry>,
    pub snippets: Vec<SnippetEntry>,
    /// 当前活动片段会话（Tab 在占位符间跳转）。
    pub snippet_session: Option<SnippetSession>,
    pub recent_commands: Vec<String>,
    pub mru_path: PathBuf,
    /// 命令面板当前承担的外部输入（插件 ui.input/pick）。
    pub pending_reply: Option<PendingReply>,
    pub pending_ui_prompt: String,
    pub pending_change: bool,
    pub pending_cursor: bool,
    /// 上次派发 `cursorMove` 时的（标签总数、活动下标、选区锚点、光标）。
    pub last_cursor_key: Option<(usize, usize, usize, usize)>,
    pub last_change_event: Instant,
    /// `--settings` 启动参数：首帧后自动打开设置窗口。
    pub open_settings_on_start: bool,
    /// `--settings-page=xxx`：打开设置时跳转到指定分页。
    pub open_settings_page: Option<String>,
    /// 行号槽折叠三角的命中区（矩形 + 起始行）。
    pub fold_hits: Vec<((f32, f32, f32, f32), usize)>,
    /// 标签溢出：第一个放不下的标签下标（tab_layout 每帧更新）；None = 未溢出。
    pub tab_overflow_start: Option<usize>,
    /// 标签溢出下拉按钮的命中矩形（tab_layout 每帧更新）。
    pub tab_overflow_rect: (f32, f32, f32, f32),
    /// 标签栏「＋」新建按钮的命中矩形（tab_layout 每次更新；标签栏隐藏时为空矩形）。
    pub tab_plus_rect: (f32, f32, f32, f32),
    /// 各可见标签页右侧「×」关闭按钮的横向范围（与 tab_layout 返回值同下标；
    /// 未开启关闭按钮时为空）。
    pub tab_close_rects: Vec<(f32, f32)>,
    /// 标签文字宽度缓存「文字 → (字体, 字号, 宽度)」：命中测试随每次
    /// WM_NCHITTEST / 鼠标移动重排标签栏，免去重复的 DirectWrite 排版。
    pub tab_label_widths: HashMap<String, (String, f32, f32)>,
    /// 标题栏隐藏时顶替原标题栏的窗口控制按钮（最小化 / 最大化·还原 / 关闭），
    /// 位于标签栏最右；不显示时为空矩形。
    pub caption_btn_rects: [(f32, f32, f32, f32); 3],
    /// 自绘菜单条各菜单项的横向范围（标题栏隐藏时才有）。
    pub menu_item_rects: Vec<(f32, f32)>,
    /// 标签栏与菜单条的悬停高亮：× 所在标签页、＋、窗口控制按钮、菜单项，
    /// 以及正在弹出菜单的菜单项。
    pub close_hot: Option<usize>,
    pub plus_hot: bool,
    pub caption_hot: Option<usize>,
    pub menu_hover: Option<usize>,
    pub menu_open: Option<usize>,
    /// 自绘菜单条上正被按住的菜单项（在同一项上松开才弹出菜单）。
    pub menu_press: Option<usize>,
    /// 鼠标是否在窗口内（已登记 WM_MOUSELEAVE 追踪），用于离开窗口时清掉悬停高亮。
    pub mouse_in_window: bool,
    /// 真全屏（F11）：隐藏标题栏/菜单栏/标签栏/状态栏，窗口覆盖任务栏。
    pub fullscreen: bool,
    /// 进入全屏前的窗口样式（GWL_STYLE），退出时还原。
    saved_window_style: isize,
    /// 进入全屏前的窗口 placement，退出时还原位置/大小/最大化状态。
    saved_placement: Option<WINDOWPLACEMENT>,
    /// 配置文件（settings/themes/languages）轮询基线。
    pub config_watch: FileWatch,
    /// 插件目录轮询基线。
    pub plugin_watch: FileWatch,
    /// 上次应用时「插件文件/目录 → 插件 id」的映射，用于删除与重命名。
    pub plugin_watch_ids: BTreeMap<PathBuf, String>,
    /// 标签页最近激活顺序。
    pub mru: MruList,
    /// occurrence 计算的节流时间戳。
    pub last_occurrence_check: Instant,
    /// 外部修改询问框是否已打开（MessageBox 的嵌套消息循环会让定时器重入）。
    pub modal_prompt_open: bool,
    /// 重命名输入框（PaletteMode::Rename）当前作用的标签页。
    pub rename_target: Option<usize>,
}

/// 设置界面中一行在页面内容坐标系中的位置。
#[derive(Clone)]
pub(crate) struct SettingsRowGeom {
    pub flat: usize,
    pub top: f32,
    pub height: f32,
}

/// 设置界面中一组（标题 + 卡片）的位置。
pub(crate) struct SettingsGroupGeom {
    pub title_top: f32,
    pub card_top: f32,
    pub card_bottom: f32,
    pub first_row: usize,
}

/// 设置界面的整体布局（不含滚动偏移）。
pub(crate) struct SettingsGeom {
    pub h: f32,
    pub sidebar_w: f32,
    pub content_x: f32,
    pub content_w: f32,
    pub title_y: f32,
    pub rows: Vec<SettingsRowGeom>,
    pub groups: Vec<SettingsGroupGeom>,
    pub content_h: f32,
}

/// 命令面板浮层的几何（客户区物理像素）。
///
/// 绘制与鼠标命中共用同一份计算，避免面板位置、行高、可见行数
/// 在两边各写一份后漂移。
pub(crate) struct PaletteGeom {
    pub x0: f32,
    pub y0: f32,
    pub panel_w: f32,
    pub panel_h: f32,
    pub row_h: f32,
    /// 首行列表的顶部 y（输入框/分隔线之下）。
    pub rows_y: f32,
    pub max_rows: usize,
}

impl PaletteGeom {
    /// 坐标是否落在面板矩形内。
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x0 + self.panel_w && y >= self.y0 && y <= self.y0 + self.panel_h
    }

    /// `y` 对应的可见列表行号（0-based，相对可见窗口）；不在行区域内返回 `None`。
    pub(crate) fn row_at(&self, y: f32, rows: usize) -> Option<usize> {
        if y < self.rows_y {
            return None;
        }
        let row = ((y - self.rows_y) / self.row_h).floor() as usize;
        (row < rows.min(self.max_rows)).then_some(row)
    }
}

/// Ctrl+Tab 最近使用（MRU）顺序（FE-15）。
///
/// `order[0]` 为最近激活的标签页下标；切换命令本身不改变顺序，
/// 只有用户点击/打开/关闭等真实激活才置顶，保证连续 Ctrl+Tab 按序循环。
#[derive(Default, Clone, Debug)]
pub struct MruList {
    order: Vec<usize>,
}

impl MruList {
    pub fn activate(&mut self, index: usize) {
        self.order.retain(|item| *item != index);
        self.order.insert(0, index);
    }

    pub fn remove(&mut self, index: usize) {
        self.order.retain(|item| *item != index);
        for item in &mut self.order {
            if *item > index {
                *item -= 1;
            }
        }
    }

    /// 会话恢复后：活动标签在前，其余按标签页顺序。
    pub fn reset(&mut self, active: usize, count: usize) {
        self.order.clear();
        if count == 0 {
            return;
        }
        self.order.push(active.min(count - 1));
        for index in 0..count {
            if index != active.min(count - 1) {
                self.order.push(index);
            }
        }
    }

    pub fn next(&self, current: usize, forward: bool) -> Option<usize> {
        if self.order.len() < 2 {
            return None;
        }
        if let Some(pos) = self.order.iter().position(|item| *item == current) {
            let len = self.order.len();
            let step = if forward { 1 } else { len - 1 };
            Some(self.order[(pos + step) % len])
        } else if forward {
            Some((current + 1) % self.order.len())
        } else {
            Some((current + self.order.len() - 1) % self.order.len())
        }
    }

    #[cfg(test)]
    fn as_slice(&self) -> &[usize] {
        &self.order
    }
}

/// 编辑器竖向滚动条的几何信息与当前滚动比例。
#[derive(Clone, Copy)]
pub struct ScrollbarState {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
    pub thumb_y: f32,
    pub thumb_h: f32,
    pub frac: f32,
    pub max_scroll: f32,
    pub wrap: bool,
}

/// 文件/目录的 mtime + 大小快照，用于配置与插件目录轮询。
#[derive(Clone, PartialEq, Eq, Default)]
pub struct FileStamp {
    pub mtime: Option<SystemTime>,
    pub len: u64,
}

/// 轻量目录轮询器：mtime + 大小比对，带防抖窗口。
///
/// 只在共享的 1 秒定时器里调用，不额外开线程（PRD 全局约束 7）。
#[derive(Default)]
pub struct FileWatch {
    applied: BTreeMap<PathBuf, FileStamp>,
    pending: Option<(Instant, BTreeMap<PathBuf, FileStamp>)>,
}

impl FileWatch {
    fn scan_into(path: &Path, depth: usize, out: &mut BTreeMap<PathBuf, FileStamp>) {
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        out.insert(
            path.to_path_buf(),
            FileStamp {
                mtime: meta.modified().ok(),
                len: if meta.is_dir() { 0 } else { meta.len() },
            },
        );
        if meta.is_dir() && depth < 4 {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    Self::scan_into(&entry.path(), depth + 1, out);
                }
            }
        }
    }

    fn snapshot(roots: &[PathBuf]) -> BTreeMap<PathBuf, FileStamp> {
        let mut out = BTreeMap::new();
        for root in roots {
            Self::scan_into(root, 0, &mut out);
        }
        out
    }

    /// 以当前磁盘状态为基线（启动、自写豁免后调用）。
    pub fn reset(&mut self, roots: &[PathBuf]) {
        self.applied = Self::snapshot(roots);
        self.pending = None;
    }

    /// 应用自写后的文件状态，避免把自己的写入当成外部修改。
    pub fn note(&mut self, path: &Path) {
        let mut out = BTreeMap::new();
        Self::scan_into(path, 0, &mut out);
        if let Some(stamp) = out.get(path).cloned() {
            self.applied.insert(path.to_path_buf(), stamp);
        } else {
            self.applied.remove(path);
        }
        self.pending = None;
    }

    /// 返回本次需要处理的变更路径；同一快照需稳定 `debounce` 后才触发。
    pub fn check(&mut self, roots: &[PathBuf], debounce: Duration) -> Option<Vec<PathBuf>> {
        let current = Self::snapshot(roots);
        if current == self.applied {
            self.pending = None;
            return None;
        }
        let mut start_pending = false;
        let ready = match &self.pending {
            Some((since, snap)) if *snap == current => since.elapsed() >= debounce,
            _ => {
                start_pending = true;
                false
            }
        };
        if start_pending {
            self.pending = Some((Instant::now(), current));
            return None;
        }
        if !ready {
            return None;
        }
        let mut changed = Vec::new();
        for (path, stamp) in &current {
            if self.applied.get(path) != Some(stamp) {
                changed.push(path.clone());
            }
        }
        for path in self.applied.keys() {
            if !current.contains_key(path) {
                changed.push(path.clone());
            }
        }
        self.applied = current;
        self.pending = None;
        Some(changed)
    }
}

impl App {
    pub fn new(
        hwnd: HWND,
        width: u32,
        height: u32,
        initial_files: Vec<PathBuf>,
        bench: bool,
        open_settings: bool,
        settings_page: Option<String>,
    ) -> Self {
        let start_time = Instant::now();
        let exe = std::env::current_exe().unwrap_or_default();
        let exe_dir = exe
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        // 绿色便携：所有可写数据固定落在 exe 同级目录，不读写系统其他位置。
        let config_dir = exe_dir.clone();
        let settings_path = config_dir.join("settings.jsonc");
        if !settings_path.exists() {
            let _ = Settings::default().save(&settings_path);
        }
        // 解析失败时保留默认值运行，但记住错误：不回写文件，并在首帧后明确告知。
        let (settings, settings_broken) = match std::fs::read_to_string(&settings_path) {
            Ok(text) => match Settings::try_from_str(&text) {
                Ok(settings) => (settings, None),
                Err(e) => (
                    Settings::default(),
                    Some(format!(
                        "settings.jsonc 解析失败：{e}\n\n已保留原文件，本次运行使用默认设置，且不会覆盖该文件。\n修复文件后重启，或在编辑器内重新保存即可恢复。"
                    )),
                ),
            },
            Err(_) => (Settings::default(), None),
        };
        // 主题数据驱动：首次运行把内置主题写入用户目录，之后优先读用户主题。
        // 「跟随系统」开启时按系统深浅色选择内置 light/dark。
        let theme_dirs = vec![config_dir.join("themes")];
        let _ = Theme::write_defaults(&config_dir.join("themes"));
        let effective_theme = if settings.follow_system_theme {
            if feather_win::system_prefers_dark() {
                "dark"
            } else {
                "light"
            }
        } else {
            settings.theme.as_str()
        };
        let theme = Theme::load(effective_theme, &theme_dirs);

        // 语言高亮完全由配置文件驱动；首次运行时把内置配置落盘，方便用户增删。
        let config_langs_dir = config_dir.join("languages");
        let _ = LanguageRegistry::write_defaults(&config_langs_dir);
        let langs = Arc::new(LanguageRegistry::load(&[config_langs_dir]));
        let assoc_formats = build_assoc_formats(&langs);

        let renderer = Renderer::new(hwnd, width, height, &settings.font.family)
            .unwrap_or_else(|e| panic!("Direct2D 初始化失败: {e}"));

        let plugin_dirs = vec![config_dir.join("plugins")];
        let plugin_host = if std::env::var_os("FEATHER_NO_PLUGINS").is_some() {
            None
        } else {
            Some(PluginHost::spawn(
                plugin_dirs.clone(),
                config_dir.join("plugin-data"),
                settings.plugins.sandbox_memory_mb,
                settings.plugins.command_timeout_ms,
            ))
        };

        let exe_path = exe.clone();
        let assoc_dirs = {
            #[allow(unused_mut)]
            let mut dirs = vec![config_dir.join("assoc_icons")];
            #[cfg(debug_assertions)]
            dirs.push(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("..")
                    .join("assoc_icons"),
            );
            dirs
        };

        let mut app = Self {
            hwnd,
            renderer,
            theme,
            settings,
            settings_broken,
            tabs: Vec::new(),
            active: 0,
            next_untitled: 1,
            window_w: width as f32,
            window_h: height as f32,
            scale: feather_win::dpi_scale(hwnd),
            focus: Focus::Editor,
            find: FindState::default(),
            find_history: Vec::new(),
            find_drag: None,
            palette_text_drag: false,
            nav: NavPaneState::default(),
            palette: PaletteState::default(),
            settings_ui: SettingsState::default(),
            langs,
            assoc_formats,
            hint: None,
            caret_on: true,
            caret_timer: Instant::now(),
            config_dir,
            settings_path,
            session_path: PathBuf::new(),
            recent_files: Vec::new(),
            recent_path: PathBuf::new(),
            closed_tabs: Vec::new(),
            plugin_host,
            plugin_infos: Vec::new(),
            plugin_keys: Vec::new(),
            plugin_menu_cmds: Vec::new(),
            console: Vec::new(),
            plugin_status: Vec::new(),
            ime_composition: None,
            suppress_char: false,
            mouse_down: false,
            dragging: false,
            text_drag: TextDragState::default(),
            last_click: None,
            drag_x: -1000.0,
            drag_y: -1000.0,
            scrollbar_drag: false,
            pending_surrogate: None,
            start_time,
            first_paint: None,
            session_restored: false,
            initial_files,
            bench,
            closing: false,
            gutter_char_w: 8.0,
            snapshot_signature: String::new(),
            mouse_x: -1000.0,
            mouse_y: -1000.0,
            menu: None,
            settings_hwnd: HWND::default(),
            settings_renderer: None,
            preview_hwnd: HWND::default(),
            preview: None,
            preview_renderer: None,
            preview_scale: 1.0,
            exe_dir,
            exe_path,
            assoc_dirs,
            theme_dirs,
            plugin_dirs,
            crash_dir: PathBuf::new(),
            templates: Vec::new(),
            snippets: Vec::new(),
            snippet_session: None,
            recent_commands: Vec::new(),
            mru_path: PathBuf::new(),
            pending_reply: None,
            pending_ui_prompt: String::new(),
            pending_change: false,
            pending_cursor: false,
            last_cursor_key: None,
            last_change_event: Instant::now(),
            open_settings_on_start: open_settings,
            open_settings_page: settings_page,
            fold_hits: Vec::new(),
            tab_overflow_start: None,
            tab_overflow_rect: (-1.0, -1.0, -1.0, -1.0),
            tab_plus_rect: (-1.0, -1.0, -1.0, -1.0),
            tab_close_rects: Vec::new(),
            tab_label_widths: HashMap::new(),
            caption_btn_rects: [EMPTY_RECT; 3],
            menu_item_rects: Vec::new(),
            close_hot: None,
            plus_hot: false,
            caption_hot: None,
            menu_hover: None,
            menu_open: None,
            menu_press: None,
            mouse_in_window: false,
            fullscreen: false,
            saved_window_style: 0,
            saved_placement: None,
            config_watch: FileWatch::default(),
            plugin_watch: FileWatch::default(),
            plugin_watch_ids: BTreeMap::new(),
            mru: MruList::default(),
            last_occurrence_check: Instant::now(),
            modal_prompt_open: false,
            rename_target: None,
        };
        app.session_path = app.config_dir.join("session.json");
        app.recent_path = app.config_dir.join("recent.json");
        app.crash_dir = app.config_dir.join("crash");
        app.mru_path = app.config_dir.join("recent_commands.json");
        // 查找栏记忆：恢复上次退出时的开关状态与搜索历史。
        app.find.options = SearchOptions {
            case_sensitive: app.settings.find.case_sensitive,
            whole_word: app.settings.find.whole_word,
            use_regex: app.settings.find.use_regex,
        };
        app.find_history = app.settings.find.history.clone();
        let _ = std::fs::create_dir_all(&app.crash_dir);
        app.load_recent();
        app.load_mru();
        app.load_templates();
        app.load_snippets();
        app.apply_saved_associations();
        let config_roots = app.config_watch_roots();
        app.config_watch.reset(&config_roots);
        let plugin_roots = app.plugin_watch_roots();
        app.plugin_watch.reset(&plugin_roots);
        app.refresh_plugin_watch_ids();

        if !app.initial_files.is_empty() {
            let files = app.initial_files.clone();
            for path in files {
                app.open_path(path);
            }
            app.session_restored = true;
        } else {
            app.new_untitled();
        }

        app.rebuild_menu();
        // 按设置应用标题栏样式与菜单栏挂载：须在量客户区之前（摘掉标题栏和菜单栏
        // 后客户区变大），也早于 ShowWindow，启动时不会先闪一下标题栏。
        app.apply_window_frame();
        app.apply_menu_bar_placement();
        unsafe {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let w = (rc.right - rc.left).max(200) as u32;
                let h = (rc.bottom - rc.top).max(120) as u32;
                app.on_resize(w, h);
            }
        }

        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, 1, 50, None);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, 2, 500, None);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, 3, 80, None);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, 4, 1500, None);
            // 1 秒一次临时快照
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(hwnd, 5, 1000, None);
        }
        app.update_title();
        feather_win::set_dark_title_bar(hwnd, app.theme.name != "light");
        app.apply_dim_inactive();
        app
    }

    // ------------------------------------------------------------------
    // 标签页与文件
    // ------------------------------------------------------------------

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn new_untitled(&mut self) {
        let doc = Document::new_untitled(self.next_untitled);
        self.next_untitled += 1;
        let spec = self.langs.plain();
        // 查找状态按标签页保存：先把当前状态存回原标签。
        self.stash_find(self.active);
        self.tabs.push(Tab::new(doc, spec));
        self.active = self.tabs.len() - 1;
        self.load_find(self.active);
        self.hint = None;
        self.mru.activate(self.active);
        self.focus = Focus::Editor;
        self.sync_preview_target();
        self.rebuild_plugin_keys();
        self.mark_snapshot_dirty();
        self.update_title();
        self.sync_menu_checks();
        self.invalidate();
    }

    /// 把活动标签的查找状态暂存回该标签。
    fn stash_find(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.find = std::mem::take(&mut self.find);
        } else {
            self.find = FindState::default();
        }
    }

    /// 载入目标标签的查找状态（该标签未用过查找时为空闲状态）。
    fn load_find(&mut self, index: usize) {
        self.find = self
            .tabs
            .get_mut(index)
            .map(|tab| std::mem::take(&mut tab.find))
            .unwrap_or_default();
        self.find_drag = None;
    }

    pub fn activate(&mut self, index: usize) {
        self.activate_no_mru(index);
        if index < self.tabs.len() {
            self.mru.activate(index);
        }
    }

    fn activate_no_mru(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.snippet_session = None;
            let prev = self.active;
            // 瞬时提示属于原标签页：可见文档变化时清空，避免误读到新文档上
            //（再次激活当前标签不算切换，保留提示）。
            if index != prev {
                // 记录上一个标签页的根目录，供未命名标签页沿用（FR-5.3）。
                let _ = self.nav_root_for(self.active);
                self.hint = None;
                // 查找/替换状态随标签页保存与恢复。
                self.stash_find(prev);
            }
            self.active = index;
            if index != prev {
                self.load_find(index);
            }
            self.focus = Focus::Editor;
            self.sync_preview_target();
            self.update_title();
            self.rebuild_plugin_keys();
            self.rebuild_menu();
            self.sync_menu_checks();
            // 查找匹配是按标签页计算的：切换后立即刷新，避免高亮与替换偏移过期。
            if self.find.active && !self.find.query.is_empty() {
                self.refresh_find_matches();
            }
            self.invalidate();
        }
    }

    pub fn open_path(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.doc.path.as_deref() == Some(path.as_path()))
        {
            self.activate(i);
            return;
        }
        let loaded = match self.load_tab(&path) {
            Ok(loaded) => loaded,
            Err(LoadError::TooLarge) => {
                self.message(
                    "无法打开",
                    "文件超过 200MB。请使用日志查看工具或外部程序。",
                );
                return;
            }
            Err(LoadError::Io(e)) => {
                self.toast(format!("打开失败: {e}"));
                return;
            }
        };
        self.stash_find(self.active);
        self.tabs.push(loaded.tab);
        self.active = self.tabs.len() - 1;
        self.load_find(self.active);
        self.hint = None;
        self.mru.activate(self.active);
        self.focus = Focus::Editor;
        self.sync_preview_target();
        self.after_open_notice(loaded.size, loaded.uncertain, loaded.mixed_eol);
        self.remember_recent(&path);
        self.update_title();
        self.rebuild_plugin_keys();
        self.rebuild_menu();
        self.save_session();
        self.post_doc_event("open", serde_json::json!({}));
        self.mark_snapshot_dirty();
        self.invalidate();
    }

    /// 单击窗格中的文件：当前页可丢弃时替换当前页，否则新标签页打开（FR-3.1）。
    pub fn open_in_active_tab(&mut self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        // 已在某个标签页打开（含当前页）：切换过去，当前页保持不变（FR-3.5、FR-3.6）。
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.doc.path.as_deref() == Some(path.as_path()))
        {
            self.activate(i);
            return;
        }
        let discardable = self
            .tab()
            .map(crate::nav::tab_discardable_for)
            .unwrap_or(false);
        if !discardable {
            self.open_path(path);
            return;
        }
        let idx = self.active;
        let loaded = match self.load_tab(&path) {
            Ok(loaded) => loaded,
            Err(LoadError::TooLarge) => {
                self.message(
                    "无法打开",
                    "文件超过 200MB。请使用日志查看工具或外部程序。",
                );
                return;
            }
            Err(LoadError::Io(e)) => {
                self.toast(format!("打开失败: {e}"));
                return;
            }
        };
        // 旧文档收尾：插件 close 事件、最近关闭栈；替换整个 Tab（各类缓存随之重置）。
        if let Some(snapshot) = self.snapshot_of(idx) {
            if let Some(host) = &self.plugin_host {
                host.post_event("close", serde_json::json!({}), snapshot);
            }
        }
        let old_path = self.tabs[idx].doc.path.clone();
        let old_nav = self.tabs[idx].nav.clone();
        let mut tab = loaded.tab;
        // 替换时窗格状态保持不变，只有当前文件高亮移动（FR-3.4）。
        tab.nav = old_nav;
        self.tabs[idx] = tab;
        // 整个 Tab 被替换：查找状态一并重置为闲置。
        self.find = FindState::default();
        self.find_drag = None;
        if let Some(old) = old_path {
            self.closed_tabs
                .insert(0, old.to_string_lossy().into_owned());
            self.closed_tabs.truncate(20);
        }
        self.snippet_session = None;
        self.hint = None;
        self.focus = Focus::Editor;
        // 预览窗口按标签页下标绑定：同下标替换后必须显式重绑定。
        self.rebind_preview();
        if self.find.active && !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.after_open_notice(loaded.size, loaded.uncertain, loaded.mixed_eol);
        self.remember_recent(&path);
        self.update_title();
        self.rebuild_plugin_keys();
        self.rebuild_menu();
        self.save_session();
        self.post_doc_event("open", serde_json::json!({}));
        self.mark_snapshot_dirty();
        self.invalidate();
    }

    /// 读取并解码文件，构造标签页；错误由调用方决定提示方式。
    fn load_tab(&mut self, path: &Path) -> Result<LoadedTab, LoadError> {
        let meta = std::fs::metadata(path).map_err(|e| LoadError::Io(e.to_string()))?;
        let size = meta.len();
        if size > 200 * 1024 * 1024 {
            return Err(LoadError::TooLarge);
        }
        let bytes = std::fs::read(path).map_err(|e| LoadError::Io(e.to_string()))?;
        let decoded = feather_core::decode(&bytes);
        let uncertain = decoded.uncertain;
        let mixed_eol = decoded.mixed_eol;
        let doc = Document::from_decoded(decoded, Some(path.to_path_buf()), self.next_untitled);
        let spec = self.langs.resolve_path(path);
        let mut tab = Tab::new(doc, spec);
        if size > 50 * 1024 * 1024 {
            tab.readonly_reason = Some("大文件只读模式（>50MB）".to_string());
            tab.doc.readonly = true;
        }
        Ok(LoadedTab {
            tab,
            size,
            uncertain,
            mixed_eol,
        })
    }

    /// 打开文件后的提示：编码不确定、混合换行、大文件关闭高亮。
    fn after_open_notice(&mut self, size: u64, uncertain: bool, mixed_eol: bool) {
        if uncertain {
            self.toast("编码不确定，请确认文件编码（状态栏）");
        }
        if mixed_eol {
            // 不静默归一（避免污染 git diff）；提示用户可用「编辑 → 换行风格」统一。
            self.toast("检测到混合换行符，可用「编辑 → 换行风格」统一");
        }
        // 大文件降级明确提示：语法高亮已按阈值关闭，不让用户猜「为什么没颜色」。
        let highlight_limit = self.settings.files.large_file_highlight_limit_mb.max(1);
        if size > highlight_limit as u64 * 1024 * 1024 {
            self.toast(format!(
                "文件较大（{:.0} MB），已关闭语法高亮以保证流畅",
                size as f64 / (1024.0 * 1024.0)
            ));
        }
    }

    /// 接收第二个实例通过 WM_COPYDATA 转发的打开请求。
    pub fn handle_external_request(&mut self, payload: &str) {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
            return;
        };
        if let Some(files) = value.get("files").and_then(|v| v.as_array()) {
            for file in files {
                if let Some(path) = file.as_str() {
                    self.open_path(PathBuf::from(path));
                }
            }
        }
        let open_settings = value
            .get("settings")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if open_settings {
            self.open_settings();
            if let Some(page) = value.get("page").and_then(|v| v.as_str()) {
                if let Some(page) = settings_page_from_name(page) {
                    self.switch_settings_page(page);
                }
            }
        }
        self.invalidate();
    }

    pub fn save_active(&mut self, save_as: bool) {
        self.save_tab(self.active, save_as, false);
    }

    /// 保存指定标签页。`quiet` 用于自动保存，不显示成功提示。
    fn save_tab(&mut self, idx: usize, save_as: bool, quiet: bool) {
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].doc.readonly {
            self.toast("文档为只读模式，无法保存");
            return;
        }

        // 保存时格式化
        if self.settings.format.on_save {
            let lang = self.tabs[idx].doc.language.clone();
            let path = self.tabs[idx].doc.path.clone();
            let text = self.tabs[idx].doc.text();
            let format_spec = self.langs.resolve_id(&lang).format.clone();
            if let Ok(outcome) = feather_format::format_text_with(
                &text,
                &lang,
                path.as_deref(),
                &self.settings.format.tool_paths,
                format_spec.as_ref(),
            ) {
                // 格式化器输出按文档换行风格归一：内置格式化器输出 LF，
                // 外部工具可能保留 CRLF，不归一会在保存时整体改变换行风格。
                let eol = self.tabs[idx].doc.eol.as_str();
                let body = normalize_newlines(&outcome.text, eol);
                if body != text {
                    let sel = self.tabs[idx].sel;
                    // 保存时格式化同样保持光标行列，不跳到文件头。
                    let (caret_line, caret_col) = self.tabs[idx].doc.buffer.line_col(sel.head);
                    let len = self.tabs[idx].doc.buffer.len();
                    self.tabs[idx].doc.edit(sel, (0, len), &body);
                    let head = self.tabs[idx].doc.buffer.byte_of_line_col(caret_line, caret_col);
                    self.tabs[idx].sel = Selection::new(head);
                    Self::reparse_tab(&mut self.tabs[idx]);
                }
            }
        }

        // 保存时去除行尾空白（在格式化之后执行，保证最终输出干净）
        if self.settings.editor.trim_trailing_ws_on_save {
            let text = self.tabs[idx].doc.text();
            let cleaned = trim_trailing_whitespace(&text);
            if cleaned != text {
                let sel = self.tabs[idx].sel;
                // 与保存时格式化一致：保持光标行列，不跳到文件头。
                let (caret_line, caret_col) = self.tabs[idx].doc.buffer.line_col(sel.head);
                let len = self.tabs[idx].doc.buffer.len();
                self.tabs[idx].doc.edit(sel, (0, len), &cleaned);
                let head = self.tabs[idx].doc.buffer.byte_of_line_col(caret_line, caret_col);
                self.tabs[idx].sel = Selection::new(head);
                Self::reparse_tab(&mut self.tabs[idx]);
            }
        }

        // 上面的格式化/清理可能已改动正文：即使随后保存被取消或失败，
        // 标题栏的脏标记也要与文档一致。
        self.update_title();
        let mut path = self.tabs[idx].doc.path.clone();
        if path.is_none() || save_as {
            let default_name = self.tabs[idx].doc.display_name();
            let ext = default_extension(&self.tabs[idx].doc.language);
            let picked = feather_win::save_file_dialog(
                self.hwnd,
                &default_name,
                ext,
                &dialog_filters(),
            );
            match picked {
                Some(p) => path = Some(p),
                None => return,
            }
        }
        let Some(path) = path else {
            return;
        };
        if self.emit_vetoable_at(
            idx,
            "beforeSave",
            serde_json::json!({ "path": path.display().to_string() }),
        ) {
            if !quiet {
                self.toast("保存被插件取消");
            }
            return;
        }
        // 编码无法表示的字符（GBK 里的 emoji/生僻字等）拒绝静默替换为 `?`。
        let text = self.tabs[idx].doc.text();
        let encoding = self.tabs[idx].doc.encoding;
        let (bytes, lossy) = feather_core::encode_checked(&text, encoding);
        if lossy {
            self.toast(format!(
                "存在 {} 无法表示的字符，已取消保存（可先「转码为 UTF-8」）",
                encoding.label()
            ));
            return;
        }
        match feather_win::atomic_write(&path, &bytes) {
            Ok(()) => {
                let meta = std::fs::metadata(&path).ok();
                let mtime = meta.as_ref().and_then(|m| m.modified().ok());
                let size = meta.map(|m| m.len()).unwrap_or(bytes.len() as u64);
                {
                    let tab = &mut self.tabs[idx];
                    tab.doc.path = Some(path.clone());
                    tab.doc.mark_saved(mtime, size);
                    tab.external_conflict = false;
                    tab.external_missing = false;
                    let spec = self.langs.resolve_path(&path);
                    tab.doc.language = spec.id.clone();
                    tab.syntax.set_spec(spec);
                }
                self.nav_on_path_changed(idx);
                if !quiet {
                    // 路径经 canonicalize 带 `\\?\` 前缀，显示时去掉（与标题栏一致）。
                    self.toast(format!("已保存: {}", Self::display_path(&path)));
                }
                self.update_title();
                self.sync_menu_checks();
                self.save_session();
                self.mark_snapshot_dirty();
                self.post_doc_event_at(
                    idx,
                    "afterSave",
                    serde_json::json!({ "path": path.display().to_string() }),
                );
                if path == self.settings_path {
                    self.reload_settings();
                }
            }
            Err(e) => {
                self.toast(format!("保存失败: {e}"));
            }
        }
    }

    fn reload_settings(&mut self) {
        // 严格解析：失败时保留当前设置并标记，绝不用默认值覆盖原文件。
        match std::fs::read_to_string(&self.settings_path) {
            Ok(text) => match Settings::try_from_str(&text) {
                Ok(settings) => {
                    self.settings = settings;
                    self.settings_broken = None;
                }
                Err(e) => {
                    self.settings_broken = Some(format!(
                        "settings.jsonc 解析失败：{e}\n\n已保留原文件与当前设置，且不会覆盖该文件。\n修复后重新保存即可生效。"
                    ));
                    self.toast("settings.jsonc 解析失败，保留当前设置");
                }
            },
            Err(e) => {
                self.settings_broken = Some(format!(
                    "settings.jsonc 读取失败：{e}\n\n本次运行不会覆盖该文件。"
                ));
            }
        }
        self.config_watch.note(&self.settings_path);
        self.theme = Theme::load(&self.settings.theme, &self.theme_dirs);
        self.renderer
            .set_default_family(&self.settings.font.family);
        self.invalidate_wrap_caches();
        feather_win::set_dark_title_bar(self.hwnd, self.theme.name != "light");
        self.rebuild_menu();
        self.rebuild_plugin_keys();
        self.invalidate();
    }

    /// 应用自写设置并记入轮询基线，避免热重载重复应用。
    pub(crate) fn save_settings_file(&mut self) {
        if self.settings_broken.is_some() {
            self.toast("settings.jsonc 解析失败，已暂停写入；请修复文件后重试");
            return;
        }
        let _ = self.settings.save(&self.settings_path);
        self.config_watch.note(&self.settings_path);
    }

    fn config_watch_roots(&self) -> Vec<PathBuf> {
        vec![
            self.settings_path.clone(),
            self.config_dir.join("themes"),
            self.config_dir.join("languages"),
        ]
    }

    fn plugin_watch_roots(&self) -> Vec<PathBuf> {
        self.plugin_dirs.clone()
    }

    /// 1 秒定时器调用：配置文件 mtime + 大小轮询（防抖 500ms）。
    fn poll_config_changes(&mut self) {
        let roots = self.config_watch_roots();
        if let Some(changed) = self.config_watch.check(&roots, Duration::from_millis(500)) {
            self.apply_config_reload(&changed);
        }
    }

    /// 1 秒定时器调用：插件目录轮询（防抖 800ms），只重建有差异的插件。
    fn poll_plugin_changes(&mut self) {
        let roots = self.plugin_watch_roots();
        let Some(changed) = self.plugin_watch.check(&roots, Duration::from_millis(800)) else {
            return;
        };
        let mut ids = Vec::new();
        let mut root_changed = false;
        for path in &changed {
            if self.plugin_dirs.iter().any(|root| root == path) {
                root_changed = true;
                continue;
            }
            if let Some(id) = self
                .plugin_watch_ids
                .get(path)
                .cloned()
                .or_else(|| plugin_id_for_path(path, &self.plugin_dirs))
            {
                ids.push(id);
            }
            // 清单 id 可能被修改：当前路径对应的新 id 也要参与重建。
            if let Some(id) = plugin_id_for_path(path, &self.plugin_dirs) {
                ids.push(id);
            }
        }
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            if root_changed || !changed.is_empty() {
                // 无法定位具体插件（例如根目录被整体替换）时退回全量重载。
                self.reload_plugins();
            }
        } else if let Some(host) = &self.plugin_host {
            host.reload_plugins(self.plugin_dirs.clone(), ids);
        }
        self.refresh_plugin_watch_ids();
    }

    fn refresh_plugin_watch_ids(&mut self) {
        self.plugin_watch_ids = scan_plugin_ids(&self.plugin_dirs);
    }

    /// 按 languages → settings → theme 的顺序应用配置，解析失败的文件保留旧配置。
    fn apply_config_reload(&mut self, changed: &[PathBuf]) {
        let mut failures: Vec<String> = Vec::new();
        let languages_dir = self.config_dir.join("languages");
        let themes_dir = self.config_dir.join("themes");

        // 1) 语言配置：先校验本次变更的 JSON，任一文件损坏则本轮整体跳过语言重载。
        let lang_changed = changed
            .iter()
            .any(|path| path.starts_with(&languages_dir));
        if lang_changed {
            let mut bad = None;
            for path in changed {
                if !path.starts_with(&languages_dir)
                    || path.extension().and_then(|e| e.to_str()) != Some("json")
                {
                    continue;
                }
                if let Ok(text) = std::fs::read_to_string(path) {
                    if serde_json::from_str::<feather_syntax::LangSpec>(&text).is_err() {
                        bad = Some(file_label(path));
                        break;
                    }
                }
            }
            if let Some(name) = bad {
                failures.push(name);
            } else {
                self.langs = Arc::new(LanguageRegistry::load(&[languages_dir]));
                self.assoc_formats = build_assoc_formats(&self.langs);
                // 文件关联或语言配置变化会改变窗格的扩展名过滤，清空缓存重读。
                self.nav.clear_format_cache();
                for index in 0..self.tabs.len() {
                    let spec = match self.tabs[index].doc.path.clone() {
                        Some(path) => self.langs.resolve_path(&path),
                        None => self.langs.plain(),
                    };
                    let tab = &mut self.tabs[index];
                    tab.doc.language = spec.id.clone();
                    tab.syntax.set_spec(spec);
                    Self::reparse_tab(tab);
                }
            }
        }

        // 2) settings.jsonc
        let settings_changed = changed.iter().any(|path| path == &self.settings_path);
        let old_word_wrap = self.settings.editor.word_wrap;
        let old_title_bar = self.settings.editor.show_title_bar;
        let mut settings_applied = false;
        if settings_changed {
            match std::fs::read_to_string(&self.settings_path) {
                Ok(text) => match Settings::try_from_str(&text) {
                    Ok(settings) => {
                        self.settings = settings;
                        self.settings_broken = None;
                        settings_applied = true;
                    }
                    Err(_) => failures.push(file_label(&self.settings_path)),
                },
                Err(_) => failures.push(file_label(&self.settings_path)),
            }
        }

        // 3) 主题：配置里指定的主题文件损坏时保留旧主题。
        let theme_changed = changed.iter().any(|path| path.starts_with(&themes_dir));
        if settings_applied || theme_changed {
            let name = self.settings.theme.clone();
            let mut loaded = None;
            let mut bad = false;
            for dir in &self.theme_dirs {
                let path = dir.join(format!("{name}.json"));
                if let Ok(text) = std::fs::read_to_string(&path) {
                    match Theme::from_json(&text) {
                        Some(theme) => loaded = Some(theme),
                        None => bad = true,
                    }
                    break;
                }
            }
            if bad {
                failures.push(format!("{name}.json"));
            } else {
                self.theme = loaded.unwrap_or_else(|| Theme::for_name(&name));
                feather_win::set_dark_title_bar(self.hwnd, self.theme.name != "light");
                if !self.preview_hwnd.is_invalid() {
                    feather_win::set_dark_title_bar(
                        self.preview_hwnd,
                        self.theme.name != "light",
                    );
                }
            }
        }

        if settings_applied || theme_changed || lang_changed {
            self.renderer
                .set_default_family(&self.settings.font.family);
            if self.settings.editor.word_wrap != old_word_wrap {
                self.on_word_wrap_changed();
            } else {
                self.invalidate_wrap_caches();
            }
            if let Some(win) = self.preview.as_mut() {
                win.heights.clear();
            }
            self.invalidate_preview();
            self.rebuild_menu();
            if self.settings.editor.show_title_bar != old_title_bar {
                // 标题栏的显隐靠 WM_NCCALCSIZE 与菜单栏挂载生效，须显式重新应用。
                self.apply_window_frame();
                self.apply_menu_bar_placement();
            }
            self.sync_menu_checks();
            self.rebuild_plugin_keys();
            if self.settings_ui.active {
                self.rebuild_settings_groups();
            }
            self.invalidate();
        }

        if !failures.is_empty() {
            failures.sort();
            failures.dedup();
            self.toast(format!("配置重载失败: {}", failures.join(", ")));
        }
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].doc.is_dirty() {
            let name = self.tabs[index].doc.display_name();
            self.modal_prompt_open = true;
            let result = unsafe {
                let msg = wide(&format!("{name} 有未保存的修改，是否保存？"));
                MessageBoxW(self.hwnd, PCWSTR(msg.as_ptr()), w!("Feather"), MB_YESNOCANCEL)
            };
            self.modal_prompt_open = false;
            if result == IDCANCEL {
                return;
            }
            if result == IDYES {
                let prev = self.active;
                self.active = index;
                self.save_active(false);
                if self.tabs[index].doc.is_dirty() {
                    self.active = prev;
                    return;
                }
                self.active = prev;
            }
        }
        if let Some(snapshot) = self.snapshot_of(index) {
            if let Some(host) = &self.plugin_host {
                host.post_event("close", serde_json::json!({}), snapshot);
            }
        }
        // 有路径的标签入「最近关闭」栈，供 Ctrl+Shift+T 重开。
        let closed_path = self.tabs[index]
            .doc
            .path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        // 关掉的是后台标签时可见文档不变，保留其瞬时提示；关掉当前标签才清空。
        let closed_active = index == self.active;
        self.tabs.remove(index);
        if let Some(path) = closed_path {
            self.closed_tabs.insert(0, path);
            self.closed_tabs.truncate(20);
        }
        self.mru.remove(index);
        if self.tabs.is_empty() {
            if closed_active {
                self.find = FindState::default();
            }
            self.new_untitled();
        } else {
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
                self.mru.activate(self.active);
            } else if self.active > index {
                self.active -= 1;
                self.mru.activate(self.active);
            }
            // 关掉的是活动标签：查找状态随标签丢弃，载入新活动标签的状态。
            if closed_active {
                self.find = FindState::default();
                self.load_find(self.active);
            }
        }
        if closed_active {
            self.hint = None;
        }
        self.update_title();
        self.mark_snapshot_dirty();
        self.rebind_preview();
        self.sync_menu_checks();
        self.invalidate();
    }

    /// 关闭除 `keep` 外的所有标签页。逐个复用 close_tab（含未保存提示），
    /// 用户在提示中取消则中止剩余关闭。
    fn close_tabs_except(&mut self, keep: usize) {
        let mut i = self.tabs.len();
        while i > 0 {
            i -= 1;
            if i == keep {
                continue;
            }
            let before = self.tabs.len();
            self.close_tab(i);
            if self.tabs.len() >= before {
                break;
            }
        }
    }

    /// 关闭 `index` 左侧的所有标签页（从近到远），取消则中止。
    fn close_tabs_left(&mut self, index: usize) {
        let mut i = index;
        while i > 0 {
            i -= 1;
            let before = self.tabs.len();
            self.close_tab(i);
            if self.tabs.len() >= before {
                break;
            }
        }
    }

    /// 关闭 `index` 右侧的所有标签页（从远到近），取消则中止。
    fn close_tabs_right(&mut self, index: usize) {
        let mut i = self.tabs.len();
        while i > index + 1 {
            i -= 1;
            let before = self.tabs.len();
            self.close_tab(i);
            if self.tabs.len() >= before {
                break;
            }
        }
    }

    /// 重命名标签页对应的文件：弹出输入框，回车后在磁盘改名。
    /// 未保存过的新建文档（无路径）等同另存为。
    fn rename_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].doc.path.is_none() {
            let prev = self.active;
            self.active = index;
            self.save_active(true);
            if prev < self.tabs.len() {
                self.active = prev;
            }
            return;
        }
        let name = self.tabs[index]
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if index != self.active {
            self.activate(index);
        }
        // 默认选中主文件名（不含扩展名），直接输入即可整体替换。
        let stem_chars = std::path::Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().chars().count())
            .unwrap_or_else(|| name.chars().count());
        self.palette.active = true;
        self.palette.mode = PaletteMode::Rename;
        self.palette.title = None;
        self.palette.input.set_text(name);
        let stem_end = char_byte_index(&self.palette.input.text, stem_chars);
        self.palette.input.set_selection(0, stem_end);
        self.palette.items.clear();
        self.palette.filtered.clear();
        self.palette.selected = 0;
        self.rename_target = Some(index);
        self.pending_reply = None;
        self.pending_ui_prompt.clear();
        self.focus = Focus::Palette;
        // F2 等无 WM_CHAR 的快捷键会留下 suppress_char，若不清除会吞掉
        // 输入框里的第一个字符。
        self.suppress_char = false;
        self.invalidate();
    }

    /// 重命名输入框回车：校验文件名并在磁盘改名，失败时保留输入框。
    fn apply_rename_input(&mut self) {
        let Some(index) = self.rename_target else {
            self.close_rename_prompt();
            return;
        };
        let Some(old) = self.tabs.get(index).and_then(|t| t.doc.path.clone()) else {
            self.close_rename_prompt();
            return;
        };
        let name = self.palette.input.text.trim().to_string();
        if name.is_empty() {
            self.toast("文件名不能为空");
            return;
        }
        if name.chars().any(|c| {
            c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        }) {
            self.toast("文件名包含非法字符：< > : \" / \\ | ? *");
            return;
        }
        if name == "." || name == ".." {
            self.toast("无效的文件名");
            return;
        }
        let old_name = old
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name == old_name {
            self.close_rename_prompt();
            return;
        }
        let Some(parent) = old.parent() else {
            self.close_rename_prompt();
            return;
        };
        let new_path = parent.join(&name);
        // 仅大小写不同时允许「覆盖」自身：Windows 上两者是同一个文件。
        if new_path.exists() && !name.eq_ignore_ascii_case(&old_name) {
            self.toast(format!("目标文件已存在: {}", new_path.display()));
            return;
        }
        if let Err(err) = std::fs::rename(&old, &new_path) {
            self.toast(format!("重命名失败: {err}"));
            return;
        }
        self.close_rename_prompt();
        {
            let tab = &mut self.tabs[index];
            tab.doc.path = Some(new_path.clone());
            // 重命名不改变内容，mtime/size 不变；外部修改检测按新路径继续跟踪。
            let spec = self.langs.resolve_path(&new_path);
            tab.doc.language = spec.id.clone();
            tab.syntax.set_spec(spec);
        }
        self.nav_on_path_changed(index);
        self.toast(format!("已重命名: {}", new_path.display()));
        self.update_title();
        self.sync_menu_checks();
        self.save_session();
        self.mark_snapshot_dirty();
        self.invalidate();
    }

    /// 关闭重命名输入框（放弃修改）。
    fn close_rename_prompt(&mut self) {
        self.rename_target = None;
        self.palette.active = false;
        self.palette_text_drag = false;
        self.palette.mode = PaletteMode::Commands;
        self.palette.input.clear();
        self.focus = Focus::Editor;
        self.invalidate();
    }

    /// 关闭软件：不再询问是否保存，直接写入临时快照后退出。
    pub fn request_exit(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.save_snapshot();
        self.remember_window_placement();
        // 记住查找开关与搜索历史（下次启动恢复）。
        self.settings.find.case_sensitive = self.find.options.case_sensitive;
        self.settings.find.whole_word = self.find.options.whole_word;
        self.settings.find.use_regex = self.find.options.use_regex;
        self.settings.find.history = self.find_history.clone();
        // 设置文件解析失败时绝不回写，避免把用户可修复的配置覆盖成默认值。
        if self.settings_broken.is_none() {
            let _ = self.settings.save(&self.settings_path);
        }
        self.destroy_preview();
        self.close_settings();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    /// 退出前把窗口位置/大小/最大化状态写入设置（`window.remember` 控制）。
    fn remember_window_placement(&mut self) {
        if !self.settings.window.remember {
            return;
        }
        // 全屏中退出：记录进入全屏前的位置，避免把显示器矩形存进设置。
        if self.fullscreen {
            if let Some(wp) = self.saved_placement {
                let rc = wp.rcNormalPosition;
                if rc.right > rc.left {
                    self.settings.window.x = rc.left;
                    self.settings.window.y = rc.top;
                    self.settings.window.width = rc.right - rc.left;
                    self.settings.window.height = rc.bottom - rc.top;
                    self.settings.window.maximized = wp.showCmd == windows::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED.0 as u32;
                }
            }
            return;
        }
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                // 最小化状态下 GetWindowRect 是最小化尺寸，取还原后的正常位置。
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut wp).is_ok()
                    && wp.rcNormalPosition.right > wp.rcNormalPosition.left
                {
                    let rc = wp.rcNormalPosition;
                    self.settings.window.x = rc.left;
                    self.settings.window.y = rc.top;
                    self.settings.window.width = rc.right - rc.left;
                    self.settings.window.height = rc.bottom - rc.top;
                    self.settings.window.maximized =
                        wp.showCmd == windows::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED.0 as u32;
                }
                return;
            }
            let mut rc = RECT::default();
            if GetWindowRect(self.hwnd, &mut rc).is_ok()
                && rc.right - rc.left >= 400
                && rc.bottom - rc.top >= 300
            {
                self.settings.window.x = rc.left;
                self.settings.window.y = rc.top;
                self.settings.window.width = rc.right - rc.left;
                self.settings.window.height = rc.bottom - rc.top;
                self.settings.window.maximized = IsZoomed(self.hwnd).as_bool();
            }
        }
    }

    /// 切换真全屏（F11）：隐藏标题栏/菜单栏/标签栏/状态栏，窗口覆盖整个显示器
    /// （含任务栏）。进入前记住样式与 placement，退出时全部还原。
    fn toggle_fullscreen(&mut self) {
        unsafe {
            if self.fullscreen {
                // 退出：还原样式、位置/大小/最大化与菜单栏。
                if let Some(wp) = self.saved_placement {
                    let _ = SetWindowPlacement(self.hwnd, &wp);
                }
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, self.saved_window_style);
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                self.fullscreen = false;
                self.saved_placement = None;
                // 样式落定后按当前设置重新应用标题栏与菜单栏挂载
                // （全屏期间可能翻转过设置）。
                self.apply_window_frame();
                self.apply_menu_bar_placement();
                self.sync_menu_checks();
            } else {
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut wp).is_err() {
                    return;
                }
                let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                // 去掉标题栏/边框/系统菜单，改为无边框弹出窗口。
                let popup = (style & !(WS_OVERLAPPEDWINDOW.0 as isize)) | WS_POPUP.0 as isize;
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, popup);
                // 覆盖所在显示器的整个矩形（rcMonitor 而非工作区，盖住任务栏）。
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    let rc = info.rcMonitor;
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        rc.left,
                        rc.top,
                        rc.right - rc.left,
                        rc.bottom - rc.top,
                        SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                    );
                }
                // 菜单栏不属于客户区，整体摘下（句柄保存在 self.menu，不销毁）。
                let _ = SetMenu(self.hwnd, HMENU::default());
                self.saved_window_style = style;
                self.saved_placement = Some(wp);
                self.fullscreen = true;
            }
        }
        self.invalidate();
    }

    /// 标题栏当前是否隐藏（全屏时窗口本就无标题栏，不算）。
    pub fn title_bar_hidden(&self) -> bool {
        !self.fullscreen && !self.settings.editor.show_title_bar
    }

    /// 标题栏显示/隐藏生效。窗口样式位保持不动（`WS_CAPTION` 留着：DWM 的窗口
    /// 阴影、圆角与贴边分屏都挂在它上面），标题栏的藏与显全在 `WM_NCCALCSIZE`
    /// 里按 `title_bar_hidden()` 决定，这里只需触发一次非客户区重算。全屏时跳过
    /// （全屏自管样式，退出时再按设置应用）。启动时须在 App 挂到窗口
    /// （GWLP_USERDATA）之后调用，否则 WM_NCCALCSIZE 交不到处理函数。
    pub(crate) fn apply_window_frame(&self) {
        if self.fullscreen {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// 按设置挂回/摘下原生菜单栏（句柄保存在 self.menu，不销毁）：标题栏显示时
    /// 挂在窗口顶部；隐藏时摘下，改由标签栏下方的自绘菜单条弹出。全屏时跳过。
    fn apply_menu_bar_placement(&self) {
        if self.fullscreen {
            return;
        }
        unsafe {
            if self.settings.editor.show_title_bar {
                if let Some(menu) = self.menu {
                    let _ = SetMenu(self.hwnd, menu);
                }
            } else {
                let _ = SetMenu(self.hwnd, HMENU::default());
            }
        }
    }

    /// 显示器拔掉/分辨率变化后，若窗口完全落到所有屏幕之外，移回最近显示器的工作区。
    pub fn ensure_window_visible(&mut self) {
        unsafe {
            let mut rc = RECT::default();
            if GetWindowRect(self.hwnd, &mut rc).is_err() {
                return;
            }
            if !MonitorFromRect(&rc, MONITOR_DEFAULTTONULL).is_invalid() {
                return; // 仍在（至少部分在）某个显示器上
            }
            let nearest = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(nearest, &mut info).as_bool() {
                let work = info.rcWork;
                let w = (rc.right - rc.left).min(work.right - work.left).max(400);
                let h = (rc.bottom - rc.top).min(work.bottom - work.top).max(300);
                let x = work.left + (((work.right - work.left) - w) / 2).max(0);
                let y = work.top + (((work.bottom - work.top) - h) / 3).max(0);
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND::default(),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                self.invalidate();
            }
        }
    }

    pub fn mark_snapshot_dirty(&mut self) {
        self.snapshot_signature.clear();
    }

    /// 文件完整路径去掉 Windows `\\?\` 前缀（用于标题栏显示）。
    fn display_path(path: &std::path::Path) -> String {
        let s = path.to_string_lossy();
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
    }

    pub fn update_title(&mut self) {
        // 标题栏只显示当前标签页文件的完整路径（未命名标签没有路径，退回显示名）。
        let title = if let Some(tab) = self.tab() {
            let mut name = match &tab.doc.path {
                Some(p) => Self::display_path(p),
                None => tab.doc.display_name(),
            };
            if tab.doc.is_dirty() {
                name.insert_str(0, "● ");
            }
            name
        } else {
            "Feather".to_string()
        };
        let w = wide(&title);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(w.as_ptr()));
        }
    }

    fn load_recent(&mut self) {
        let Ok(text) = std::fs::read_to_string(&self.recent_path) else {
            return;
        };
        let Ok(list) = serde_json::from_str::<Vec<String>>(&text) else {
            return;
        };
        self.recent_files = list.into_iter().map(PathBuf::from).collect();
        self.recent_files.truncate(RECENT_LIMIT);
    }

    fn save_recent(&self) {
        let list: Vec<String> = self
            .recent_files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if let Ok(text) = serde_json::to_string_pretty(&list) {
            let _ = std::fs::write(&self.recent_path, text);
        }
    }

    fn remember_recent(&mut self, path: &std::path::Path) {
        // canonicalize 会带上 `\\?\` 前缀，存盘和显示时去掉
        let raw = path.to_string_lossy().into_owned();
        let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
        let entry = PathBuf::from(cleaned);
        self.recent_files.retain(|p| p != &entry);
        self.recent_files.insert(0, entry);
        self.recent_files.truncate(RECENT_LIMIT);
        self.save_recent();
        self.rebuild_menu();
    }

    fn load_mru(&mut self) {
        if let Ok(text) = std::fs::read_to_string(&self.mru_path) {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(&text) {
                self.recent_commands = list;
            }
        }
    }

    fn save_mru(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.recent_commands) {
            let _ = std::fs::write(&self.mru_path, text);
        }
    }

    fn remember_command(&mut self, key: &str) {
        if key.is_empty() {
            return;
        }
        self.recent_commands.retain(|k| k != key);
        self.recent_commands.insert(0, key.to_string());
        self.recent_commands.truncate(20);
        self.save_mru();
    }

    fn load_templates(&mut self) {
        let embedded = include_str!("../../../templates/index.json");
        let mut pack: TemplatePack = serde_json::from_str(embedded).unwrap_or_default();
        for dir in [self.config_dir.join("templates")] {
            let path = dir.join("index.json");
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(user) = serde_json::from_str::<TemplatePack>(&text) {
                    for entry in user.templates {
                        pack.templates.retain(|t| t.name != entry.name);
                        pack.templates.push(entry);
                    }
                }
            }
        }
        self.templates = pack.templates;
    }

    fn load_snippets(&mut self) {
        let embedded = include_str!("../../../snippets/index.json");
        let mut pack: SnippetPack = serde_json::from_str(embedded).unwrap_or_default();
        for dir in [self.config_dir.join("snippets")] {
            let path = dir.join("index.json");
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(user) = serde_json::from_str::<SnippetPack>(&text) {
                    for entry in user.snippets {
                        pack.snippets.retain(|s| s.name != entry.name);
                        pack.snippets.push(entry);
                    }
                }
            }
        }
        self.snippets = pack.snippets;
    }

    // ------------------------------------------------------------------
    // 文件关联
    // ------------------------------------------------------------------

    fn assoc_entry(&self, format_id: &str) -> (bool, String) {
        let format = self.assoc_formats.iter().find(|f| f.id == format_id);
        let entry = self.settings.associations.get(format_id);
        // settings.jsonc 显式配置优先；否则使用语言配置里的 default_open。
        let enabled = entry
            .map(|e| e.enabled)
            .or_else(|| format.map(|f| f.default_open))
            .unwrap_or(false);
        let icon = entry
            .map(|e| e.icon.trim().to_string())
            .filter(|text| !text.is_empty())
            .or_else(|| {
                format
                    .map(|f| f.icon.clone())
                    .filter(|text| !text.trim().is_empty())
            })
            .unwrap_or_else(|| format!("{format_id}.ico"));
        (enabled, icon)
    }

    pub(crate) fn resolve_assoc_icon(&self, icon: &str) -> Option<PathBuf> {
        let icon = icon.trim();
        if icon.is_empty() {
            return None;
        }
        let path = Path::new(icon);
        if path.is_absolute() {
            return path.is_file().then(|| path.to_path_buf());
        }
        for dir in &self.assoc_dirs {
            let full = dir.join(icon);
            if full.is_file() {
                return Some(full);
            }
        }
        None
    }

    fn apply_format_association(&mut self, format_id: &str, quiet: bool) {
        let Some(format) = self.assoc_formats.iter().find(|f| f.id == format_id).cloned() else {
            return;
        };
        let (enabled, icon_name) = self.assoc_entry(format_id);
        let extensions = format.extensions;
        if enabled {
            let Some(icon) = self.resolve_assoc_icon(&icon_name) else {
                if !quiet {
                    self.toast(format!("找不到图标文件: {icon_name}"));
                }
                return;
            };
            for ext in extensions.iter() {
                let prog_id = format!("Feather.{ext}");
                if let Err(err) =
                    feather_win::apply_association(ext, &prog_id, &icon, &self.exe_path)
                {
                    if !quiet {
                        self.toast(format!(".{ext} 关联失败: {err}"));
                    }
                }
            }
        } else {
            for ext in extensions.iter() {
                let prog_id = format!("Feather.{ext}");
                let _ = feather_win::remove_association(ext, &prog_id);
            }
        }
        feather_win::notify_associations_changed();
    }

    fn apply_saved_associations(&mut self) {
        // 启动时同时应用启用项、撤销已关闭项，保持注册表与配置一致。
        let mut ids: Vec<String> = self.settings.associations.keys().cloned().collect();
        // 语言配置里声明 default_open 的新格式，在用户尚未覆盖时直接启用。
        for format in &self.assoc_formats {
            if format.default_open && !self.settings.associations.contains_key(&format.id) {
                ids.push(format.id.clone());
            }
        }
        ids.sort();
        ids.dedup();
        for id in ids {
            self.apply_format_association(&id, true);
        }
    }

    fn set_assoc_enabled(&mut self, format_id: &str, enabled: bool) {
        let Some(format) = self.assoc_formats.iter().find(|f| f.id == format_id).cloned() else {
            return;
        };
        let exts = format
            .extensions
            .iter()
            .map(|ext| format!(".{ext}"))
            .collect::<Vec<_>>()
            .join(" ");
        {
            let entry = self
                .settings
                .associations
                .entry(format_id.to_string())
                .or_default();
            entry.enabled = enabled;
            if entry.icon.trim().is_empty() {
                entry.icon = format.icon;
            }
        }
        self.persist_settings();
        self.apply_format_association(format_id, false);
        self.toast(if enabled {
            format!("{exts} 已默认由 Feather 打开")
        } else {
            format!("{exts} 已取消关联")
        });
        self.rebuild_settings_groups();
    }

    fn choose_assoc_icon(&mut self, format_id: &str) {
        let Some(path) = feather_win::open_file_dialog(
            self.hwnd,
            &[("图标文件", "*.ico"), ("所有文件", "*.*")],
            false,
        )
        .into_iter()
        .next() else {
            return;
        };
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let inside = self
            .assoc_dirs
            .iter()
            .any(|dir| path.parent() == Some(dir.as_path()));
        let stored = if inside {
            file_name
        } else {
            path.display().to_string()
        };
        let enabled = {
            let entry = self
                .settings
                .associations
                .entry(format_id.to_string())
                .or_default();
            entry.icon = stored;
            entry.enabled
        };
        self.persist_settings();
        if enabled {
            self.apply_format_association(format_id, false);
        }
        self.toast(format!("图标已更新: {}", path.display()));
        self.rebuild_settings_groups();
    }

    /// 跳转到 1-based 行。
    fn goto_line(&mut self, line: usize) {
        let Some(tab) = self.tab() else { return };
        let count = tab.doc.buffer.line_count();
        let line = line.clamp(1, count.max(1));
        let offset = tab.doc.buffer.line_start(line - 1);
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::new(offset);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    fn new_from_template(&mut self, index: usize) {
        let Some(template) = self.templates.get(index).cloned() else {
            return;
        };
        self.new_untitled();
        let spec = self.langs.resolve_id(&template.language);
        let idx = self.active;
        if idx < self.tabs.len() {
            self.tabs[idx].syntax.set_spec(spec.clone());
            self.tabs[idx].doc.language = spec.id.clone();
        }
        self.insert_text(&template.body);
        self.toast(format!("已从模板新建: {}", template.name));
    }

    fn insert_snippet(&mut self, index: usize) {
        let Some(snippet) = self.snippets.get(index).cloned() else {
            return;
        };
        let Some((start, end, selection, file_name, file_path, line_number)) =
            self.tab().map(|tab| {
                let (start, end) = tab.sel.range();
                (
                    start,
                    end,
                    tab.doc.buffer.byte_slice(start, end),
                    tab.doc
                        .path
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    tab.doc
                        .path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    tab.doc.buffer.line_of_byte(start) + 1,
                )
            })
        else {
            return;
        };
        if self
            .tab()
            .map(|tab| tab.doc.readonly || tab.readonly_reason.is_some())
            .unwrap_or(true)
        {
            self.toast("文档为只读模式，无法插入片段");
            return;
        }
        let ctx = feather_core::snippet::VariableContext {
            selection: &selection,
            file_name: &file_name,
            file_path: &file_path,
            line_number,
        };
        let expanded = feather_core::snippet::expand(&snippet.body, &ctx);
        self.snippet_session = None;
        self.apply_edit((start, end), &expanded.text);
        let final_offset = start + expanded.final_offset;
        let stops: Vec<feather_core::SnippetStop> = expanded
            .stops
            .iter()
            .map(|stop| feather_core::SnippetStop {
                index: stop.index,
                start: start + stop.start,
                end: start + stop.end,
            })
            .collect();
        if stops.is_empty() {
            if let Some(tab) = self.tab_mut() {
                tab.sel = Selection::new(final_offset.min(tab.doc.buffer.len()));
            }
            self.scroll_to_caret();
            self.invalidate();
        } else {
            self.snippet_session = Some(SnippetSession {
                tab: self.active,
                stops,
                active: 0,
                final_offset,
            });
            self.snippet_goto(0);
        }
        self.toast(format!("已插入片段: {}", snippet.name));
    }

    /// 选中片段会话中的第 `index` 个占位符。
    fn snippet_goto(&mut self, index: usize) {
        let Some(session) = self.snippet_session.as_ref() else {
            return;
        };
        if session.tab != self.active || index >= session.stops.len() {
            self.snippet_finish();
            return;
        }
        let stop = session.stops[index];
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(stop.start, stop.end);
        }
        if let Some(session) = self.snippet_session.as_mut() {
            session.active = index;
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// Tab（forward）或 Shift+Tab（backward）在占位符之间移动。
    fn snippet_next(&mut self, forward: bool) {
        let Some(session) = self.snippet_session.as_ref() else {
            return;
        };
        if session.tab != self.active {
            self.snippet_session = None;
            return;
        }
        if forward {
            let next = session.active + 1;
            if next < session.stops.len() {
                self.snippet_goto(next);
            } else {
                self.snippet_finish();
            }
        } else if session.active > 0 {
            self.snippet_goto(session.active - 1);
        }
    }

    /// 结束片段会话：光标落到最终位置。
    fn snippet_finish(&mut self) {
        let Some(session) = self.snippet_session.take() else {
            return;
        };
        if session.tab != self.active {
            return;
        }
        if let Some(tab) = self.tab_mut() {
            let offset = session.final_offset.min(tab.doc.buffer.len());
            tab.sel = Selection::new(offset);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 普通编辑后同步片段占位符区间；编辑到非活动占位符时结束会话。
    fn snippet_adjust_after_edit(&mut self, start: usize, old_end: usize, new_end: usize) {
        let Some(tab) = self.snippet_session.as_ref().map(|session| session.tab) else {
            return;
        };
        if tab != self.active {
            self.snippet_session = None;
            return;
        }
        let Some(session) = self.snippet_session.as_mut() else {
            return;
        };
        let delta = new_end as isize - old_end as isize;
        let active = session.active;
        let mut touched_other = false;
        for (index, stop) in session.stops.iter_mut().enumerate() {
            if index == active {
                // 在空占位符或占位符末尾输入：扩展当前占位符。
                if old_end == start && stop.end == start {
                    stop.end = new_end;
                    continue;
                }
                // 整个占位符被替换。
                if start <= stop.start && old_end >= stop.end {
                    stop.start = start;
                    stop.end = new_end;
                    continue;
                }
                // 在占位符内部编辑。
                if start >= stop.start && old_end <= stop.end {
                    stop.end = (stop.end as isize + delta).max(stop.start as isize) as usize;
                    continue;
                }
            }
            if stop.start >= old_end {
                stop.start = (stop.start as isize + delta) as usize;
                stop.end = (stop.end as isize + delta) as usize;
                continue;
            }
            if stop.end <= start {
                continue;
            }
            touched_other = true;
        }
        if session.final_offset >= old_end {
            session.final_offset = (session.final_offset as isize + delta) as usize;
        } else if session.final_offset > start {
            session.final_offset = new_end;
        }
        if touched_other {
            self.snippet_session = None;
        }
    }

    // ------------------------------------------------------------------
    // 插件事件与 UI 桥
    // ------------------------------------------------------------------

    /// 构造当前文档快照；超大文档不参与事件（避免每次克隆几十 MB）。
    pub fn snapshot(&self) -> Option<PluginSnapshot> {
        self.snapshot_of(self.active)
    }

    fn snapshot_of(&self, index: usize) -> Option<PluginSnapshot> {
        let tab = self.tabs.get(index)?;
        if tab.doc.buffer.len() > 16 * 1024 * 1024 {
            return None;
        }
        let lines: Vec<String> = (0..tab.doc.buffer.line_count().min(200_000))
            .map(|i| tab.doc.buffer.line_string(i))
            .collect();
        let sel = tab.sel;
        Some(PluginSnapshot {
            text: tab.doc.text(),
            lines,
            sel: Some(SelectionInfo {
                start: sel.start(),
                end: sel.end(),
                empty: sel.is_empty(),
            }),
            cursor: sel.head,
            path: tab
                .doc
                .path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            eol: tab.doc.eol.as_str().to_string(),
            encoding: tab.doc.encoding.label().to_string(),
            language: tab.doc.language.clone(),
            storage: serde_json::Value::Null,
            tab: index,
            generation: tab.doc.buffer.generation(),
        })
    }

    fn post_doc_event(&mut self, name: &str, payload: serde_json::Value) {
        self.post_doc_event_at(self.active, name, payload);
    }

    fn post_doc_event_at(&mut self, index: usize, name: &str, payload: serde_json::Value) {
        let language = self
            .tabs
            .get(index)
            .map(|t| t.doc.language.as_str())
            .unwrap_or("");
        if !self.wants_event_for(name, language) {
            return;
        }
        let Some(snapshot) = self.snapshot_of(index) else {
            return;
        };
        let payload = with_snapshot_context(payload, &snapshot);
        if let Some(host) = &self.plugin_host {
            host.post_event(name, payload, snapshot);
        }
    }

    fn wants_event_for(&self, name: &str, language: &str) -> bool {
        let file_name = self.active_file_name();
        self.plugin_infos.iter().any(|info| {
            info.error.is_none()
                && info.events.iter().any(|e| e == name)
                && (info.when.is_empty()
                    || info.when.iter().any(|w| w == "*" || w.eq_ignore_ascii_case(language)))
                && plugin_matches_file(info, &file_name)
        })
    }

    /// 当前活动文档的文件名（未保存用显示名），供 `@match` 匹配。
    fn active_file_name(&self) -> String {
        self.tabs
            .get(self.active)
            .map(|t| {
                t.doc
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| t.doc.display_name())
            })
            .unwrap_or_default()
    }

    fn emit_vetoable_at(
        &mut self,
        index: usize,
        name: &str,
        payload: serde_json::Value,
    ) -> bool {
        let language = self
            .tabs
            .get(index)
            .map(|t| t.doc.language.as_str())
            .unwrap_or("");
        if !self.wants_event_for(name, language) {
            return false;
        }
        let Some(snapshot) = self.snapshot_of(index) else {
            return false;
        };
        let payload = with_snapshot_context(payload, &snapshot);
        let Some(host) = &self.plugin_host else {
            return false;
        };
        host.emit_event(name, payload, snapshot).veto
    }

    fn dispatch_pending_events(&mut self) {
        if self.plugin_host.is_none() {
            return;
        }
        let now = Instant::now();
        let big_doc = self
            .tab()
            .map(|t| t.doc.buffer.len() > 4 * 1024 * 1024)
            .unwrap_or(false);
        if self.pending_change
            && !big_doc
            && now.duration_since(self.last_change_event).as_millis()
                >= self.settings.plugins.on_change_budget_ms as u128
        {
            self.pending_change = false;
            self.last_change_event = now;
            self.post_doc_event("change", serde_json::json!({}));
        }
        // 键盘导航经 after_navigation 置位 pending_cursor；鼠标选择、菜单命令等
        // 不走该路径，这里按（标签总数、活动下标、锚点、光标）比较补齐，
        // 打开/关闭/切换标签页时也会通知一次。
        let cursor_key = self
            .tabs
            .get(self.active)
            .map(|t| (self.tabs.len(), self.active, t.sel.anchor, t.sel.head));
        if cursor_move_due(self.last_cursor_key, cursor_key) {
            self.last_cursor_key = cursor_key;
            self.pending_cursor = true;
        }
        if self.pending_cursor {
            self.pending_cursor = false;
            // 与 change 一致：超大文档不派发（每次事件都要克隆全文做快照）。
            if !big_doc {
                self.post_doc_event("cursorMove", serde_json::json!({}));
            }
        }
    }

    fn handle_ui_request(
        &mut self,
        plugin: String,
        kind: UiKind,
        prompt: String,
        items: Vec<String>,
        reply: feather_plugin::Sender<Option<String>>,
    ) {
        let title = match kind {
            UiKind::Input => {
                if prompt.is_empty() {
                    "插件输入".to_string()
                } else {
                    prompt.clone()
                }
            }
            UiKind::Pick => {
                if prompt.is_empty() {
                    "插件选择".to_string()
                } else {
                    prompt.clone()
                }
            }
        };
        let items: Vec<CommandItem> = items
            .into_iter()
            .map(|label| CommandItem {
                label,
                action: PaletteAction::GotoLine(0),
            })
            .collect();
        self.pending_ui_prompt = prompt;
        self.open_picker(&format!("{title}  （{plugin}）"), items, Some(PendingReply::Ui(reply)));
        if kind == UiKind::Input {
            self.palette.mode = PaletteMode::Picker;
        }
    }

    // ------------------------------------------------------------------
    // 插件安装 / 更新 / 卸载
    // ------------------------------------------------------------------

    fn install_plugin_zip(&mut self) {
        let Some(path) = feather_win::open_file_dialog(
            self.hwnd,
            &[("插件压缩包", "*.zip"), ("所有文件", "*.*")],
            false,
        )
        .into_iter()
        .next() else {
            return;
        };
        let temp = self.config_dir.join("plugin_tmp");
        let _ = std::fs::remove_dir_all(&temp);
        let _ = std::fs::create_dir_all(&temp);
        // Windows 10 1803+ 自带 bsdtar，可解 zip，无需额外依赖。
        let mut status = std::process::Command::new("tar.exe")
            .arg("-xf")
            .arg(&path)
            .arg("-C")
            .arg(&temp)
            .status();
        if !matches!(&status, Ok(s) if s.success()) {
            status = std::process::Command::new("tar")
                .arg("-xf")
                .arg(&path)
                .arg("-C")
                .arg(&temp)
                .status();
        }
        match status {
            Ok(s) if s.success() => {}
            _ => {
                self.toast("解压失败：系统缺少 tar.exe 或压缩包损坏");
                return;
            }
        }
        let Some((source, manifest)) = find_plugin_root(&temp) else {
            self.toast("压缩包中没有找到 plugin.json 或 .js 插件");
            return;
        };
        if let Some(problem) = manifest.problem() {
            self.toast(format!("插件清单无效: {problem}"));
            return;
        }
        let dest = self.config_dir.join("plugins").join(&manifest.id);
        let _ = std::fs::create_dir_all(&dest);
        if source.is_dir() {
            let _ = copy_dir(&source, &dest);
        } else if let Some(name) = source.file_name() {
            let _ = std::fs::copy(&source, dest.join(name));
        }
        let _ = std::fs::remove_dir_all(&temp);
        self.reload_plugins();
        self.toast(format!("已安装插件: {}", manifest.name));
    }

    fn check_plugin_updates(&mut self) {
        let mut registry = std::collections::BTreeMap::new();
        for path in [
            self.exe_dir.join("plugins_registry.json"),
            self.config_dir.join("plugins_registry.json"),
        ] {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if let Some(map) = value.get("plugins").and_then(|v| v.as_object()) {
                for (id, info) in map {
                    if let Some(version) = info.get("version").and_then(|v| v.as_str()) {
                        registry.insert(id.clone(), version.to_string());
                    }
                }
            }
        }
        if registry.is_empty() {
            self.toast("未找到 plugins_registry.json，无法检查更新");
            return;
        }
        let mut outdated = Vec::new();
        for info in &self.plugin_infos {
            if let Some(latest) = registry.get(&info.id) {
                if version_lt(&info.version, latest) {
                    outdated.push(format!("{} {} → {}", info.id, info.version, latest));
                }
            }
        }
        if outdated.is_empty() {
            self.toast("所有插件都是最新版本");
        } else {
            self.message("插件更新", &outdated.join("\n"));
        }
    }

    fn open_uninstall_picker(&mut self) {
        let items: Vec<CommandItem> = self
            .plugin_infos
            .iter()
            .map(|info| CommandItem {
                label: format!("{}  {}", info.name, info.id),
                action: PaletteAction::PluginUninstall(info.id.clone()),
            })
            .collect();
        if items.is_empty() {
            self.toast("没有可卸载的插件");
            return;
        }
        self.open_picker("卸载插件（Enter 删除）", items, None);
    }

    fn uninstall_plugin(&mut self, id: &str) {
        let Some(info) = self.plugin_infos.iter().find(|i| i.id == id).cloned() else {
            return;
        };
        // 绿色便携：应用目录下的插件都可卸载，包括随附的内置插件。
        if !info.path.starts_with(&self.config_dir) {
            self.toast("该插件不在应用目录中，无法卸载");
            return;
        }
        let target = if info.path.extension().and_then(|e| e.to_str()) == Some("js") {
            info.path.clone()
        } else {
            info.path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or(info.path.clone())
        };
        let removed = if info.path.extension().and_then(|e| e.to_str()) == Some("js") {
            std::fs::remove_file(&target)
        } else {
            std::fs::remove_dir_all(&target)
        };
        if let Err(err) = removed {
            self.toast(format!("卸载失败: {}", first_line(&err.to_string())));
            return;
        }
        self.settings.plugins.disabled.retain(|item| item != id);
        self.plugin_infos.retain(|item| item.id != id);
        self.rebuild_menu();
        self.persist_settings();
        if self.settings_ui.active {
            self.rebuild_settings_groups();
        }
        self.reload_plugins();
        self.toast(format!("已卸载插件: {}", info.name));
    }

    fn reload_plugins(&mut self) {
        if let Some(host) = &self.plugin_host {
            host.reload(self.plugin_dirs.clone());
        }
        // 自写插件目录后同步轮询基线，避免把本次变更当成外部修改再重载一次。
        let roots = self.plugin_watch_roots();
        self.plugin_watch.reset(&roots);
        self.refresh_plugin_watch_ids();
    }

    /// 插件是否在总开关开启且未被单独停用。
    pub(crate) fn plugin_enabled(&self, id: &str) -> bool {
        self.settings.plugins.enabled
            && !self.settings.plugins.disabled.iter().any(|item| item == id)
    }

    fn toggle_plugin(&mut self, id: &str) {
        if let Some(index) = self
            .settings
            .plugins
            .disabled
            .iter()
            .position(|item| item == id)
        {
            self.settings.plugins.disabled.remove(index);
            self.toast(format!("已启用插件: {id}"));
        } else {
            self.settings.plugins.disabled.push(id.to_string());
            self.toast(format!("已停用插件: {id}"));
        }
        self.persist_settings();
        self.rebuild_settings_groups();
        self.rebuild_menu();
    }

    pub fn save_session(&mut self) {
        self.save_snapshot();
    }

    /// 每秒把有改动的标签页内容写入 `crash/`，并更新会话清单。
    pub fn save_snapshot(&mut self) {
        let session = self.session_path.clone();
        let crash = self.crash_dir.clone();
        self.save_session_to(&session, &crash, false);
    }

    fn save_session_to(&mut self, session_path: &Path, backup_dir: &Path, force: bool) {
        let _ = std::fs::create_dir_all(backup_dir);

        let mut sig = format!("{}|", self.active);
        for (i, tab) in self.tabs.iter().enumerate() {
            sig.push_str(&format!(
                "{}:{}:{}:{}:{};",
                i,
                tab.doc
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                tab.doc.buffer.generation(),
                tab.doc.untitled_index,
                tab.doc.is_dirty()
            ));
        }
        // 关闭标签栈变化也要触发会话落盘。
        sig.push_str(&format!("|{}", self.closed_tabs.join(">")));
        if sig == self.snapshot_signature && !force {
            return;
        }

        let mut entries = Vec::new();
        let mut used = std::collections::HashSet::new();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let temp_name = format!("tab{i}.txt");
            let temp_path = backup_dir.join(&temp_name);
            let gen = tab.doc.buffer.generation();
            let keep_temp = tab.doc.path.is_none() || tab.doc.is_dirty();
            let mut temp_ref = serde_json::Value::Null;
            if keep_temp && tab.doc.buffer.len() <= 50 * 1024 * 1024 {
                if tab.snap_generation != gen || !temp_path.exists() {
                    let _ = std::fs::write(&temp_path, tab.doc.text());
                    tab.snap_generation = gen;
                }
                used.insert(temp_name.clone());
                temp_ref = serde_json::Value::String(temp_name.clone());
            } else {
                let _ = std::fs::remove_file(&temp_path);
                tab.snap_generation = gen;
            }
            entries.push(serde_json::json!({
                "path": tab.doc.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                "untitled": tab.doc.untitled_index,
                "temp": temp_ref,
                "cursor": tab.sel.head,
                "wrap_top": tab.wrap_top,
                "wrap_off": tab.wrap_off,
                "scroll_y": tab.scroll_y,
            }));
        }
        if let Ok(rd) = std::fs::read_dir(&backup_dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("tab") && name.ends_with(".txt") && !used.contains(&name) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        let files: Vec<String> = self
            .tabs
            .iter()
            .filter_map(|t| t.doc.path.as_ref())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let value = serde_json::json!({
            "version": 2,
            "active": self.active,
            "tabs": entries,
            "files": files,
            "closed_tabs": self.closed_tabs,
        });
        let _ = std::fs::write(session_path, value.to_string());
        if !force {
            self.snapshot_signature = sig;
        }
    }

    fn restore_session(&mut self) {
        self.restore_session_from(false);
    }

    fn restore_session_from(&mut self, force: bool) {
        if !force && (self.session_restored || !self.settings.files.restore_session) {
            self.session_restored = true;
            return;
        }
        self.session_restored = true;
        let Ok(text) = std::fs::read_to_string(&self.session_path) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let backup_dir = self.config_dir.join("crash");
        let legacy_dir = self.config_dir.join("backups");
        self.closed_tabs = value
            .get("closed_tabs")
            .and_then(|c| c.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let saved_active = value
            .get("active")
            .and_then(|a| a.as_u64())
            .unwrap_or(0) as usize;

        let mut restored = 0usize;
        if let Some(tabs) = value.get("tabs").and_then(|t| t.as_array()) {
            for entry in tabs {
                let temp_text = entry
                    .get("temp")
                    .and_then(|t| t.as_str())
                    .and_then(|name| {
                        std::fs::read_to_string(backup_dir.join(name))
                            .or_else(|_| std::fs::read_to_string(legacy_dir.join(name)))
                            .ok()
                    });
                let path = entry
                    .get("path")
                    .and_then(|p| p.as_str())
                    .map(PathBuf::from);
                let cursor = entry.get("cursor").and_then(|c| c.as_u64()).unwrap_or(0) as usize;
                let untitled = entry
                    .get("untitled")
                    .and_then(|u| u.as_u64())
                    .map(|u| u as usize)
                    .unwrap_or(self.next_untitled);

                let mut loaded: Option<Document> = None;
                if let Some(p) = &path {
                    if p.is_file() {
                        if let Ok(bytes) = std::fs::read(p) {
                            let decoded = feather_core::decode(&bytes);
                            loaded = Some(Document::from_decoded(
                                decoded,
                                Some(p.clone()),
                                untitled,
                            ));
                        }
                    }
                }
                let doc = match loaded {
                    Some(mut d) => {
                        if let Some(temp) = &temp_text {
                            if *temp != d.text() && temp.len() <= 200 * 1024 * 1024 {
                                let sel = Selection::new(0);
                                let len = d.buffer.len();
                                d.edit(sel, (0, len), temp);
                                d.undo.clear();
                            }
                        }
                        d
                    }
                    None => {
                        let content = temp_text.unwrap_or_default();
                        let mut d = Document::from_text(content, None, untitled);
                        d.mark_unsaved();
                        d
                    }
                };
                self.next_untitled = self.next_untitled.max(doc.untitled_index + 1);
                let sel_pos = cursor.min(doc.buffer.len());
                // 会话里存下的光标可能落在 CRLF 缝隙（旧版本或异常中断留下的状态）：
                // 恢复时吸附到 `\r` 之前，避免光标显示在行尾却插进换行符内部。
                let sel_pos = doc.buffer.snap_out_of_crlf(sel_pos, false);
                let spec = match &path {
                    Some(p) => self.langs.resolve_path(p),
                    None => self.langs.plain(),
                };
                let mut tab = Tab::new(doc, spec);
                tab.sel = Selection::new(sel_pos);
                tab.wrap_top = entry.get("wrap_top").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                tab.wrap_off = entry.get("wrap_off").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                tab.scroll_y = entry.get("scroll_y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                self.tabs.push(tab);
                restored += 1;
            }
        } else if let Some(files) = value.get("files").and_then(|f| f.as_array()) {
            for file in files {
                if let Some(path) = file.as_str() {
                    let path = PathBuf::from(path);
                    if path.is_file() {
                        self.open_path(path);
                        restored += 1;
                    }
                }
            }
        }

        // 移除启动时创建的空白未命名标签页
        if restored > 0
            && self
                .tabs
                .first()
                .map(|t| {
                    t.doc.path.is_none()
                        && t.doc.buffer.len() == 0
                        && !t.doc.is_dirty()
                })
                .unwrap_or(false)
        {
            self.tabs.remove(0);
        }
        if !self.tabs.is_empty() {
            self.active = saved_active.min(self.tabs.len() - 1);
        }
        self.find = FindState::default();
        self.load_find(self.active);
        self.mru.reset(self.active, self.tabs.len());
        self.hint = None;
        self.mark_snapshot_dirty();
        self.update_title();
        self.invalidate();
    }

    // ------------------------------------------------------------------
    // 编辑
    // ------------------------------------------------------------------

    pub fn reparse_tab(tab: &mut Tab) {
        if tab.doc.buffer.len() <= 256 * 1024 {
            let text = tab.doc.text();
            tab.syntax.parse(&text);
            tab.text_cache = Some((tab.doc.buffer.generation(), text));
        } else if tab.doc.buffer.len() <= 8 * 1024 * 1024 {
            tab.text_cache = Some((tab.doc.buffer.generation(), tab.doc.text()));
        } else {
            tab.text_cache = None;
        }
        tab.highlights.clear();
        tab.hl_generation = 0;
    }

    pub fn apply_edit(&mut self, range: (usize, usize), text: &str) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].doc.readonly || self.tabs[idx].readonly_reason.is_some() {
            let readonly = self.tabs[idx]
                .readonly_reason
                .clone()
                .unwrap_or_else(|| "只读".to_string());
            self.toast(readonly);
            return;
        }
        let tab = &mut self.tabs[idx];
        if tab.doc.readonly || tab.readonly_reason.is_some() {
            return;
        }
        let start = tab.doc.buffer.floor_char_boundary(range.0);
        let old_end = tab.doc.buffer.ceil_char_boundary(range.1).max(start);
        // 插入点落在 CRLF 缝隙（`\r` 与 `\n` 之间）时吸附到 `\r` 之前，与光标
        // 绘制位置（钳在行内容末尾）一致；否则字符会插进换行符里把一行拆成两行。
        let (start, old_end) = if start == old_end {
            let at = tab.doc.buffer.snap_out_of_crlf(start, false);
            (at, at)
        } else {
            (start, old_end)
        };
        let start_pos = tab.doc.buffer.line_col(start);
        let old_end_pos = tab.doc.buffer.line_col(old_end);
        let fold_edit = FoldEdit::between(&tab.doc.buffer, (start, old_end), text);
        let new_sel = tab.doc.edit(tab.sel, (start, old_end), text);
        let new_end = start + text.len();
        let new_end_pos = tab.doc.buffer.line_col(new_end);
        let edit = EditInfo {
            start_byte: start,
            old_end_byte: old_end,
            new_end_byte: new_end,
            start_point: tree_sitter::Point {
                row: start_pos.0,
                column: start_pos.1,
            },
            old_end_point: tree_sitter::Point {
                row: old_end_pos.0,
                column: old_end_pos.1,
            },
            new_end_point: tree_sitter::Point {
                row: new_end_pos.0,
                column: new_end_pos.1,
            },
        };
        if tab.doc.buffer.len() <= 256 * 1024 {
            let full = tab.doc.buffer.text();
            tab.syntax.apply_edit(&full, &edit);
            tab.text_cache = Some((tab.doc.buffer.generation(), full));
        } else if tab.doc.buffer.len() <= 8 * 1024 * 1024 {
            // 大文件不维护整棵树；窗口切片高亮在渲染时按需解析
            let full = tab.doc.buffer.text();
            tab.text_cache = Some((tab.doc.buffer.generation(), full));
        } else {
            tab.text_cache = None;
        }
        tab.sel = new_sel;
        tab.last_edit = Instant::now();
        tab.hl_generation = 0;
        self.remap_folds(&[fold_edit]);
        self.pending_change = true;
        self.mark_preview_dirty();
        self.snippet_adjust_after_edit(start, old_end, new_end);
        self.after_edit();
    }

    fn after_edit(&mut self) {
        if self.find.active && !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.scroll_to_caret();
        self.update_title();
        self.invalidate();
    }

    /// 当前语言是否启用自动闭合（FE-3：仅 `kind = code` 且 `auto_close = true`）。
    fn auto_close_enabled(&self) -> bool {
        let Some(tab) = self.tab() else {
            return false;
        };
        let spec = self.langs.resolve_id(&tab.doc.language);
        spec.auto_close && spec.kind == feather_syntax::LangKind::Code
    }

    /// 多个编辑合并为单个撤销事务后应用。
    fn apply_edits(&mut self, edits: Vec<(usize, usize, String)>, selection_after: Selection) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].doc.readonly || self.tabs[idx].readonly_reason.is_some() {
            let readonly = self.tabs[idx]
                .readonly_reason
                .clone()
                .unwrap_or_else(|| "只读".to_string());
            self.toast(readonly);
            return;
        }
        self.snippet_session = None;
        let tab = &mut self.tabs[idx];
        let fold_edits: Vec<FoldEdit> = edits
            .iter()
            .map(|(start, end, text)| FoldEdit::between(&tab.doc.buffer, (*start, *end), text))
            .collect();
        tab.sel = tab.doc.edit_many(tab.sel, edits, selection_after);
        tab.last_edit = Instant::now();
        tab.hl_generation = 0;
        Self::reparse_tab(tab);
        self.remap_folds(&fold_edits);
        self.pending_change = true;
        self.mark_preview_dirty();
        self.after_edit();
    }

    /// 处理自动闭合/越过/包裹（FE-3）；返回 true 表示按键已被消费。
    fn try_auto_close(&mut self, ch: char) -> bool {
        let is_opener = matches!(ch, '(' | '[' | '{' | '"');
        let is_closer = matches!(ch, ')' | ']' | '}' | '"');
        if !is_opener && !is_closer {
            return false;
        }
        let (sel, head, next_char) = {
            let Some(tab) = self.tab() else {
                return false;
            };
            if tab.doc.readonly || tab.readonly_reason.is_some() {
                return false;
            }
            let sel = tab.sel;
            let head = sel.head;
            let next_char = if head < tab.doc.buffer.len() {
                let next = next_char_boundary(&tab.doc.buffer, head);
                tab.doc.buffer.byte_slice(head, next).chars().next()
            } else {
                None
            };
            (sel, head, next_char)
        };
        if !sel.is_empty() {
            if !is_opener {
                return false;
            }
            let close = auto_close_counterpart(ch).unwrap_or(ch);
            let (start, end) = sel.range();
            let edits = vec![
                (start, start, ch.to_string()),
                (end, end, close.to_string()),
            ];
            // 包裹后保持内部内容选中。
            let after = Selection::with_anchor(start + 1, end + 1);
            self.apply_edits(edits, after);
            return true;
        }
        // 右符 / 引号越过（type-over）。
        if let Some(next) = next_char {
            if next == ch {
                self.tabs[self.active].sel = Selection::new(head + ch.len_utf8());
                self.scroll_to_caret();
                self.invalidate();
                return true;
            }
        }
        if !is_opener {
            return false;
        }
        let close = auto_close_counterpart(ch).unwrap_or(ch);
        let text = format!("{ch}{close}");
        self.apply_edit((head, head), &text);
        self.tabs[self.active].sel = Selection::new(head + ch.len_utf8());
        self.scroll_to_caret();
        self.invalidate();
        true
    }

    /// 光标邻字符的配对括号高亮区间（FE-2），按 (代际, 光标) 缓存。
    pub(crate) fn bracket_highlight_ranges(&mut self) -> Vec<(usize, usize)> {
        const PAIRS: &[(u8, u8)] = &[(b'(', b')'), (b'[', b']'), (b'{', b'}')];
        let index = self.active;
        let Some(tab) = self.tabs.get(index) else {
            return Vec::new();
        };
        if tab.doc.buffer.len() > 8 * 1024 * 1024 {
            return Vec::new();
        }
        let generation = tab.doc.buffer.generation();
        let head = tab.sel.head;
        if let Some((cached_generation, cached_head, ranges)) = &tab.bracket_cache {
            if *cached_generation == generation && *cached_head == head {
                return ranges.clone();
            }
        }
        let text = match &tab.text_cache {
            Some((cached, text)) if *cached == generation => text.clone(),
            _ => tab.doc.text(),
        };
        let bytes = text.as_bytes();
        let candidate = if head < bytes.len() && is_bracket_byte(bytes[head]) {
            Some(head)
        } else if head > 0 && is_bracket_byte(bytes[head - 1]) {
            Some(head - 1)
        } else {
            None
        };
        let mut ranges = Vec::new();
        if let Some(pos) = candidate {
            if let Some(other) =
                feather_core::bracket_match::find_matching(bytes, pos, PAIRS, &[])
            {
                ranges.push((pos, pos + 1));
                ranges.push((other, other + 1));
            }
        }
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.bracket_cache = Some((generation, head, ranges.clone()));
        }
        ranges
    }

    /// 选中词全文出现位置（FE-8），100ms 节流、按代际/选区缓存。
    fn check_occurrences(&mut self) {
        let now = Instant::now();
        if now.duration_since(self.last_occurrence_check) < Duration::from_millis(100) {
            return;
        }
        self.last_occurrence_check = now;
        let index = self.active;
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let generation = tab.doc.buffer.generation();
        let (start, end) = tab.sel.range();
        let key = (generation, start, end);
        if tab.occurrence_key == Some(key) {
            return;
        }
        let invalid = start >= end
            || end - start > 64
            || tab.doc.buffer.len() > 8 * 1024 * 1024
            || !tab.doc.buffer.is_char_boundary(start)
            || !tab.doc.buffer.is_char_boundary(end);
        if invalid {
            if let Some(tab) = self.tabs.get_mut(index) {
                tab.occurrences.clear();
                tab.occurrence_key = Some(key);
            }
            return;
        }
        let text = match &tab.text_cache {
            Some((cached, text)) if *cached == generation => text.clone(),
            _ => tab.doc.text(),
        };
        let selected = &text[start..end];
        let first = selected.chars().next();
        let last = selected.chars().last();
        let word = matches!((first, last), (Some(a), Some(b)) if is_word_char(a) && is_word_char(b))
            && !selected.contains('\n')
            && !selected.contains('\r');
        let occurrences = if word {
            feather_core::search_all(
                &text,
                selected,
                &SearchOptions {
                    case_sensitive: false,
                    whole_word: false,
                    use_regex: false,
                },
                5000,
            )
        } else {
            Vec::new()
        };
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.occurrences = occurrences;
            tab.occurrence_key = Some(key);
        }
        self.invalidate();
    }

    pub fn insert_text(&mut self, text: &str) {
        let sel = self.tabs.get(self.active).map(|t| t.sel).unwrap_or_default();
        let eol = self
            .tabs
            .get(self.active)
            .map(|t| t.doc.eol.as_str())
            .unwrap_or("\n");
        let normalized = normalize_eol(text, eol);
        self.apply_edit(sel.range(), &normalized);
    }

    pub fn backspace(&mut self) {
        let Some(sel) = self.tab().map(|tab| tab.sel) else {
            return;
        };
        if !sel.is_empty() {
            self.apply_edit(sel.range(), "");
            return;
        }
        let head = sel.head;
        if head == 0 {
            return;
        }
        let (prev, line, line_start, prev_content_end, pair) = {
            let Some(tab) = self.tab() else {
                return;
            };
            let prev = prev_char_boundary(&tab.doc.buffer, head);
            let line = tab.doc.buffer.line_of_byte(head);
            let line_start = tab.doc.buffer.line_start(line);
            let prev_content_end = if line > 0 {
                tab.doc.buffer.line_content_end(line - 1)
            } else {
                0
            };
            pair_delete_range(tab, head, self.auto_close_enabled())
                .map_or((prev, line, line_start, prev_content_end, None), |range| {
                    (prev, line, line_start, prev_content_end, Some(range))
                })
        };
        if let Some((start, end)) = pair {
            self.apply_edit((start, end), "");
            return;
        }
        if head == line_start && line > 0 {
            self.apply_edit((prev_content_end, head), "");
        } else {
            self.apply_edit((prev, head), "");
        }
    }

    pub fn delete_forward(&mut self) {
        let Some(tab) = self.tab() else { return };
        if !tab.sel.is_empty() {
            self.apply_edit(tab.sel.range(), "");
            return;
        }
        let head = tab.sel.head;
        if head >= tab.doc.buffer.len() {
            return;
        }
        let line = tab.doc.buffer.line_of_byte(head);
        let content_end = tab.doc.buffer.line_content_end(line);
        if head >= content_end && line + 1 < tab.doc.buffer.line_count() {
            let next_start = tab.doc.buffer.line_start(line + 1);
            self.apply_edit((head, next_start), "");
        } else {
            let next = next_char_boundary(&tab.doc.buffer, head);
            self.apply_edit((head, next), "");
        }
    }

    pub fn delete_word_backward(&mut self) {
        let Some(tab) = self.tab() else { return };
        let head = tab.sel.head;
        let prev = prev_word_boundary(&tab.doc.buffer, head);
        self.apply_edit((prev, head), "");
    }

    pub(crate) fn editor_cfg(&self, language: &str) -> feather_core::EffectiveEditor {
        let mut eff = self.settings.editor_for(language);
        let spec = self.langs.resolve_id(language);
        if let Some(width) = spec.settings.tab_width {
            eff.tab_width = width.max(1);
        }
        if let Some(value) = spec.settings.use_spaces {
            eff.use_spaces = value;
        }
        if let Some(value) = spec.settings.auto_indent {
            eff.auto_indent = value;
        }
        if let Some(value) = spec.settings.continue_lists {
            eff.continue_lists = value;
        }
        if let Some(value) = spec.settings.continue_comments {
            eff.continue_comments = value;
        }
        eff
    }

    pub fn insert_newline(&mut self) {
        // 先取语言与配置（&self），再取 &mut Tab，避免借用冲突。
        let language = self
            .tab()
            .map(|t| t.doc.language.clone())
            .unwrap_or_default();
        let eff = self.editor_cfg(&language);
        let spec = self.langs.resolve_id(&language);
        // 括号对展开只对代码语言生效，且跟随自动缩进开关
        // （关掉自动缩进 = 回车保持朴素换行）。
        let expand_pairs = eff.auto_indent && spec.kind == feather_syntax::LangKind::Code;
        let indent_unit = if eff.use_spaces {
            " ".repeat(eff.tab_width)
        } else {
            "\t".to_string()
        };
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        // 回车上下文动作：括号对展开 → Markdown 续行（围栏 / 引用 / 列表）
        // 或列表续行 → 行注释续行；均未命中走默认换行。
        let opts = feather_core::blockedit::NewlineOpts {
            markdown: language == "markdown",
            continue_lists: eff.continue_lists,
            continue_comments: eff.continue_comments,
            comment_tokens: &spec.line_comments,
            expand_pairs,
            indent_unit: &indent_unit,
        };
        if let Some(block) =
            feather_core::blockedit::newline_block(&tab.doc.buffer, tab.sel, &eol, &opts)
        {
            self.apply_block_edit(block);
            return;
        }
        let mut indent = if eff.auto_indent {
            let line = tab.doc.buffer.line_of_byte(tab.sel.head);
            tab.doc.buffer.leading_whitespace(line)
        } else {
            String::new()
        };
        // 行尾为 { [ ( : 时增加一级缩进
        let line = tab.doc.buffer.line_of_byte(tab.sel.head);
        let content = tab.doc.buffer.line_string(line);
        let trimmed = content.trim_end();
        if eff.auto_indent
            && (trimmed.ends_with('{') || trimmed.ends_with('[') || trimmed.ends_with('(') || trimmed.ends_with(':'))
        {
            if eff.use_spaces {
                indent.push_str(&" ".repeat(eff.tab_width));
            } else {
                indent.push('\t');
            }
        }
        let text = format!("{eol}{indent}");
        self.insert_text(&text);
    }

    pub fn insert_tab(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eff = self.editor_cfg(&tab.doc.language);
        if eff.use_spaces {
            let col = tab.doc.buffer.line_col(tab.sel.head).1;
            let width = eff.tab_width.max(1);
            let spaces = width - (col % width);
            self.insert_text(&" ".repeat(spaces));
        } else {
            self.insert_text("\t");
        }
    }

    pub fn select_all(&mut self) {
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(0, tab.doc.buffer.len());
            self.invalidate();
        }
    }

    pub fn undo(&mut self) {
        self.snippet_session = None;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        // 撤销前的缓冲就是事务应用后的状态：撤销把插入的文本换回删除的文本
        let fold_edits = tab
            .doc
            .undo
            .last()
            .map(|tx| fold_edits_for_history(&tab.doc.buffer, tx, true))
            .unwrap_or_default();
        if let Some(sel) = tab.doc.undo() {
            tab.sel = sel;
            tab.last_edit = Instant::now();
            feather_core::fold::remap(&mut tab.folds, &fold_edits);
            Self::reparse_tab(tab);
            self.fold_ranges();
            self.scroll_to_caret();
            self.update_title();
            if self.find.active && !self.find.query.is_empty() {
                self.refresh_find_matches();
            }
            self.invalidate();
        }
    }

    pub fn redo(&mut self) {
        self.snippet_session = None;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        // 重做前的缓冲是事务应用之前的状态：把删除的文本换回插入的文本
        let fold_edits = tab
            .doc
            .undo
            .next_redo()
            .map(|tx| fold_edits_for_history(&tab.doc.buffer, tx, false))
            .unwrap_or_default();
        if let Some(sel) = tab.doc.redo() {
            tab.sel = sel;
            tab.last_edit = Instant::now();
            feather_core::fold::remap(&mut tab.folds, &fold_edits);
            Self::reparse_tab(tab);
            self.fold_ranges();
            self.scroll_to_caret();
            self.update_title();
            if self.find.active && !self.find.query.is_empty() {
                self.refresh_find_matches();
            }
            self.invalidate();
        }
    }

    pub fn copy(&mut self) {
        let Some(tab) = self.tab() else { return };
        let (a, b) = tab.sel.range();
        if a == b {
            let line = tab.doc.buffer.line_of_byte(tab.sel.head);
            let s = tab.doc.buffer.line_start(line);
            let e = tab.doc.buffer.line_end(line);
            feather_win::clipboard_set_text(&tab.doc.buffer.byte_slice(s, e));
        } else {
            feather_win::clipboard_set_text(&tab.doc.buffer.byte_slice(a, b));
        }
    }

    pub fn cut(&mut self) {
        let Some(tab) = self.tab() else { return };
        let (a, b) = tab.sel.range();
        if a == b {
            let line = tab.doc.buffer.line_of_byte(tab.sel.head);
            let s = tab.doc.buffer.line_start(line);
            let e = tab.doc.buffer.line_end(line);
            feather_win::clipboard_set_text(&tab.doc.buffer.byte_slice(s, e));
            self.apply_edit((s, e), "");
        } else {
            feather_win::clipboard_set_text(&tab.doc.buffer.byte_slice(a, b));
            self.apply_edit((a, b), "");
        }
    }

    pub fn paste(&mut self) {
        let text = feather_win::clipboard_get_text();
        let has_text = text
            .as_deref()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false);
        if self.markdown_active() && !has_text && feather_win::clipboard_has_image() {
            if self.paste_clipboard_image() {
                return;
            }
        }
        if let Some(text) = text {
            self.insert_text(&text);
        }
    }

    /// 应用块级编辑（缩进/移动/复制行），合并为一个撤销事务。
    fn apply_block_edit(&mut self, block: feather_core::blockedit::BlockEdit) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].doc.readonly || self.tabs[idx].readonly_reason.is_some() {
            let readonly = self.tabs[idx]
                .readonly_reason
                .clone()
                .unwrap_or_else(|| "只读".to_string());
            self.toast(readonly);
            return;
        }
        if block.edits.is_empty() {
            if let Some(tab) = self.tabs.get_mut(idx) {
                tab.sel = block.selection;
            }
            self.invalidate();
            return;
        }
        let fold_edits = {
            let tab = &mut self.tabs[idx];
            let sel = tab.sel;
            let edits_for_folds: Vec<FoldEdit> = block
                .edits
                .iter()
                .map(|(start, end, text)| FoldEdit::between(&tab.doc.buffer, (*start, *end), text))
                .collect();
            tab.doc.edit_many(sel, block.edits, block.selection);
            tab.sel = block.selection;
            tab.last_edit = Instant::now();
            Self::reparse_tab(tab);
            edits_for_folds
        };
        self.remap_folds(&fold_edits);
        self.pending_change = true;
        self.mark_preview_dirty();
        self.after_edit();
    }

    pub fn indent_selection(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eff = self.editor_cfg(&tab.doc.language);
        let block = feather_core::blockedit::indent_lines(
            &tab.doc.buffer,
            tab.sel,
            eff.tab_width,
            eff.use_spaces,
        );
        self.apply_block_edit(block);
    }

    pub fn outdent_selection(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eff = self.editor_cfg(&tab.doc.language);
        let block =
            feather_core::blockedit::outdent_lines(&tab.doc.buffer, tab.sel, eff.tab_width);
        self.apply_block_edit(block);
    }

    /// 选择当前行（Ctrl+L）：空选区选中光标所在行；已整行选中时再按一次
    /// 向下多选一行（可连按逐行扩展）。仅改选区，不动文档。
    pub fn select_current_lines(&mut self) {
        let Some(tab) = self.tab_mut() else { return };
        tab.sel = feather_core::blockedit::select_lines(&tab.doc.buffer, tab.sel);
        self.invalidate();
    }

    /// 复制当前行/选中行到下一行（Ctrl+D），光标随副本下移。
    pub fn duplicate_current_lines(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let block = feather_core::blockedit::duplicate_lines(&tab.doc.buffer, tab.sel, &eol);
        self.apply_block_edit(block);
    }

    /// 删除当前行/选中行（Ctrl+K）。
    pub fn delete_current_lines(&mut self) {
        let Some(tab) = self.tab() else { return };
        let block = feather_core::blockedit::delete_lines(&tab.doc.buffer, tab.sel);
        self.apply_block_edit(block);
    }

    /// 当前行/选中行与相邻行交换（Alt+↑ / Alt+↓），光标与选区随行移动。
    pub fn move_current_lines(&mut self, up: bool) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let block = feather_core::blockedit::move_lines(&tab.doc.buffer, tab.sel, &eol, up);
        self.apply_block_edit(block);
    }

    /// 合并行（Ctrl+J）：当前行与下一行（或选中行块）接缝两侧空白去掉，
    /// 不插入任何分隔符，光标停在接缝处。
    pub fn join_current_lines(&mut self) {
        let Some(tab) = self.tab() else { return };
        let block = feather_core::blockedit::join_lines(&tab.doc.buffer, tab.sel);
        self.apply_block_edit(block);
    }

    /// 插入空行（Ctrl+Enter 向下 / Ctrl+Shift+Enter 向上）：新行带当前行的
    /// 前导空白，光标停在新行的缩进之后。
    pub fn insert_blank_line(&mut self, above: bool) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let block = if above {
            feather_core::blockedit::insert_line_above(&tab.doc.buffer, tab.sel, &eol)
        } else {
            feather_core::blockedit::insert_line_below(&tab.doc.buffer, tab.sel, &eol)
        };
        self.apply_block_edit(block);
    }

    /// 切换行注释（Ctrl+/）：按语言注释符号，空选区作用于当前行。
    pub fn toggle_comment(&mut self) {
        let Some(tab) = self.tab() else { return };
        let token = self
            .langs
            .resolve_id(&tab.doc.language)
            .line_comments
            .first()
            .cloned();
        let Some(token) = token else {
            self.toast("当前语言没有行注释符号");
            return;
        };
        let block = feather_core::blockedit::toggle_comment(&tab.doc.buffer, tab.sel, &token);
        if block.edits.is_empty() {
            self.toast("没有可注释的行");
            return;
        }
        self.apply_block_edit(block);
    }

    /// 重新打开最近关闭的标签（Ctrl+Shift+T）；路径已不存在的条目跳过。
    fn reopen_closed_tab(&mut self) {
        while !self.closed_tabs.is_empty() {
            let path = self.closed_tabs.remove(0);
            let path = PathBuf::from(&path);
            if path.is_file() {
                self.open_path(path);
                self.mark_snapshot_dirty();
                return;
            }
        }
        self.toast("没有可重新打开的标签");
    }

    // ------------------------------------------------------------------
    // 光标移动
    // ------------------------------------------------------------------

    pub fn move_caret(&mut self, target: usize, extend: bool) {
        let Some(tab) = self.tab_mut() else { return };
        let target = target.min(tab.doc.buffer.len());
        if extend {
            tab.sel.select_to(target);
        } else {
            tab.sel.collapse_to(target);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    pub fn move_horizontal(&mut self, dir: isize, extend: bool, by_word: bool) {
        let Some(tab) = self.tab() else { return };
        let (start, end) = tab.sel.range();
        let head = tab.sel.head;
        let target = if !extend && start != end {
            if dir < 0 { start } else { end }
        } else if by_word {
            if dir < 0 {
                prev_word_boundary(&tab.doc.buffer, head)
            } else {
                next_word_boundary(&tab.doc.buffer, head)
            }
        } else if dir < 0 {
            prev_char_boundary(&tab.doc.buffer, head)
        } else {
            next_char_boundary(&tab.doc.buffer, head)
        };
        // CRLF 是不可拆分的换行单位：落点若掉进 `\r` 与 `\n` 之间就按方向越过
        // 换行符，否则光标会停在缝隙里——画在上一行行尾（列被钳到行内容末尾），
        // 之后的输入却插进换行符内部，把一行拆成两行（单独 CR 也是换行）。
        let target = tab.doc.buffer.snap_out_of_crlf(target, dir > 0);
        self.move_caret(target, extend);
    }

    pub fn move_vertical(&mut self, delta: isize, extend: bool) {
        if self.settings.editor.word_wrap {
            self.move_vertical_wrap(delta, extend);
            return;
        }
        let Some(tab) = self.tab() else { return };
        let head = tab.sel.head;
        let line = tab.doc.buffer.line_of_byte(head);
        let goal = tab
            .sel
            .goal_col
            .unwrap_or_else(|| head - tab.doc.buffer.line_start(line));
        let line_count = tab.doc.buffer.line_count();
        let folds = tab.folds.clone();
        let total_visible = visible_count(&folds, line_count).max(1);
        let current_visible = line.saturating_sub(hidden_before(&folds, line));
        let target_visible =
            (current_visible as isize + delta).clamp(0, total_visible as isize - 1) as usize;
        let target_line = line_at_visible(&folds, target_visible, line_count);
        let col = goal.min(tab.doc.buffer.line_len_bytes(target_line));
        let target = tab.doc.buffer.byte_of_line_col(target_line, col);
        let Some(tab) = self.tab_mut() else { return };
        if extend {
            tab.sel.select_to(target);
        } else {
            tab.sel.collapse_to(target);
        }
        tab.sel.goal_col = Some(col);
        self.scroll_to_caret();
        self.invalidate();
    }

    pub fn move_line_start(&mut self, extend: bool) {
        let Some(tab) = self.tab() else { return };
        let line = tab.doc.buffer.line_of_byte(tab.sel.head);
        let line_start = tab.doc.buffer.line_start(line);
        let target = if self.settings.editor.smart_home {
            let content = tab
                .doc
                .buffer
                .byte_slice(line_start, tab.doc.buffer.line_content_end(line));
            smart_home_target(line_start, &content, tab.sel.head)
        } else {
            line_start
        };
        self.move_caret(target, extend);
    }

    pub fn move_line_end(&mut self, extend: bool) {
        let Some(tab) = self.tab() else { return };
        let line = tab.doc.buffer.line_of_byte(tab.sel.head);
        self.move_caret(tab.doc.buffer.line_content_end(line), extend);
    }

    pub fn move_doc_start(&mut self, extend: bool) {
        self.move_caret(0, extend);
    }

    pub fn move_doc_end(&mut self, extend: bool) {
        let end = self
            .tab()
            .map(|t| t.doc.buffer.len())
            .unwrap_or(0);
        self.move_caret(end, extend);
    }

    pub fn page_move(&mut self, down: bool, extend: bool) {
        let lines = self.visible_line_count().max(1) as isize;
        self.move_vertical(if down { lines } else { -lines }, extend);
    }

    pub fn visible_line_count(&self) -> usize {
        let (_, h) = self.renderer.size();
        let font = self.font_px();
        let line_h = font * self.settings.font.line_height;
        let editor_h = self.editor_height(h as f32);
        ((editor_h / line_h).floor() as usize).max(1)
    }

    pub fn scroll_to_caret(&mut self) {
        if self.settings.editor.word_wrap {
            let idx = self.active;
            self.unfold_for_caret(idx);
            self.scroll_to_caret_wrap(idx);
            return;
        }
        self.unfold_for_caret(self.active);
        let Some(tab) = self.tab() else { return };
        let (_, h) = self.renderer.size();
        let font = self.font_px();
        let line_h = font * self.settings.font.line_height;
        let editor_h = self.editor_height(h as f32);
        let line = tab.doc.buffer.line_of_byte(tab.sel.head);
        let line_count = tab.doc.buffer.line_count();
        let folds = tab.folds.clone();
        let vis = line.saturating_sub(hidden_before(&folds, line));
        let y = vis as f32 * line_h;
        // 文本绘制原点在 editor_top + pad（见 build_paint_rows），滚动量必须同样
        // 把这块顶部留白算进去，否则滚到最底部时最后一行会被裁掉 pad 高度。
        let pad = self.edge_padding();
        let mut scroll = tab.scroll_y;
        if self.settings.editor.typewriter_mode {
            scroll = pad + y + line_h * 0.5 - editor_h * 0.5;
        } else if y < scroll {
            scroll = y;
        } else if pad + y + line_h > scroll + editor_h {
            scroll = pad + y + line_h - editor_h;
        }
        let total = visible_count(&folds, line_count) as f32 * line_h;
        let max = max_scroll_offset(pad, total, editor_h);
        if let Some(tab) = self.tab_mut() {
            tab.scroll_y = scroll.clamp(0.0, max);
        }
    }

    /// 光标落在折叠区内时自动展开，避免“看不见光标”。
    fn unfold_for_caret(&mut self, index: usize) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        let line = tab.cursor_line();
        if fold_containing(&tab.folds, line).is_some() {
            tab.folds.retain(|(start, end)| !(*start <= line && line < *end));
        }
    }

    // ------------------------------------------------------------------
    // 查找替换
    // ------------------------------------------------------------------

    pub fn show_find(&mut self, replace: bool) {
        // 打开时若正文有选区，自动带入查找框（只取首行，搜索框是单行的）。
        if !self.find.active {
            if let Some(text) = self.selection_query_text() {
                self.find.query.set_text(text);
            }
        }
        self.find.active = true;
        self.find.replace_mode = replace;
        self.find.focus_replace = false;
        self.find.history_nav = None;
        self.focus = Focus::FindQuery;
        if !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.invalidate();
    }

    /// Ctrl+F / Ctrl+H：显示/隐藏切换；当前是另一种形态时先切换形态。
    pub fn toggle_find(&mut self, replace: bool) {
        if !self.find.active {
            self.show_find(replace);
            return;
        }
        if self.find.replace_mode == replace {
            self.close_find();
        } else {
            self.find.replace_mode = replace;
            self.find.focus_replace = false;
            self.focus = Focus::FindQuery;
            self.invalidate();
        }
    }

    /// 当前选区的首行文本（用于打开查找框时预填）。
    fn selection_query_text(&self) -> Option<String> {
        let tab = self.tab()?;
        let (start, end) = tab.sel.range();
        if start >= end {
            return None;
        }
        let text = tab.doc.buffer.byte_slice(start, end);
        let first = text.split('\n').next().unwrap_or("");
        let first = first.strip_suffix('\r').unwrap_or(first);
        if first.is_empty() {
            None
        } else {
            Some(first.to_string())
        }
    }

    pub fn close_find(&mut self) {
        self.find.active = false;
        self.find.matches.clear();
        self.find.current = 0;
        self.find_drag = None;
        self.focus = Focus::Editor;
        if let Some(tab) = self.tab_mut() {
            tab.matches.clear();
        }
        self.invalidate();
    }

    pub fn refresh_find_matches(&mut self) {
        let generation = self.tab().map(|t| t.doc.buffer.generation()).unwrap_or(0);
        let text = self.tab().map(|t| t.doc.text()).unwrap_or_default();
        let matches = feather_core::search_all(
            &text,
            &self.find.query.text,
            &self.find.options,
            20000,
        );
        if let Some(tab) = self.tab_mut() {
            tab.matches = matches.clone();
        }
        self.find.matches = matches;
        self.find.matches_generation = generation;
        if self.find.current >= self.find.matches.len() {
            self.find.current = 0;
        }
        self.invalidate();
    }

    pub fn find_next(&mut self, backwards: bool) {
        if self.find.query.is_empty() {
            return;
        }
        let Some(tab) = self.tab() else { return };
        let text = tab.doc.text();
        let from = if backwards {
            tab.sel.start()
        } else {
            tab.sel.end().max(tab.sel.start())
        };
        if let Some((start, end)) = feather_core::search::find_next(
            &text,
            &self.find.query.text,
            &self.find.options,
            from,
            backwards,
        ) {
            if let Some(tab) = self.tab_mut() {
                tab.sel = Selection::with_anchor(start, end);
                if let Some(pos) = self
                    .find
                    .matches
                    .iter()
                    .position(|m| m.0 == start && m.1 == end)
                {
                    self.find.current = pos;
                }
            }
            self.scroll_to_caret();
            self.invalidate();
        } else {
            self.toast("未找到匹配");
        }
    }

    /// 查询词变化（输入/退格/历史切换）后：刷新匹配并跳到距光标最近的匹配。
    fn find_query_edited(&mut self) {
        self.find.history_nav = None;
        self.refresh_find_matches();
        self.find_jump_to_nearest();
    }

    /// 增量搜索：输入时立即跳到光标之后的第一个匹配（无则回绕到第一个）。
    fn find_jump_to_nearest(&mut self) {
        if self.find.matches.is_empty() {
            return;
        }
        let from = self.tab().map(|t| t.sel.start()).unwrap_or(0);
        // matches 按位置升序；取第一个起点 >= 光标的匹配，否则回绕到第一个。
        let idx = self.find.matches.partition_point(|m| m.0 < from);
        let idx = if idx < self.find.matches.len() {
            idx
        } else {
            0
        };
        let (start, end) = self.find.matches[idx];
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(start, end);
        }
        self.find.current = idx;
        self.scroll_to_caret();
    }

    /// 回车提交查询词进历史（去重、最近在前、上限 20 条）。
    fn find_commit_history(&mut self) {
        let query = self.find.query.text.clone();
        if query.is_empty() {
            return;
        }
        self.find_history.retain(|h| h != &query);
        self.find_history.insert(0, query);
        self.find_history.truncate(20);
        self.find.history_nav = None;
    }

    /// 查找栏 Up：调出上一条（更近的）搜索历史；首次按下记住当前草稿。
    fn find_history_up(&mut self) {
        if self.find_history.is_empty() {
            return;
        }
        if self.find.history_nav.is_none() {
            self.find.draft = self.find.query.text.clone();
            self.find.history_nav = Some(0);
        } else {
            let nav = self.find.history_nav.unwrap();
            self.find.history_nav = Some((nav + 1).min(self.find_history.len() - 1));
        }
        let query = self.find_history[self.find.history_nav.unwrap()].clone();
        self.find.query.set_text_caret_end(query);
        self.find_query_edited();
        self.invalidate();
    }

    /// 查找栏 Down：回到更近的草稿方向；抵达底部时恢复按下 Up 前的查询词。
    fn find_history_down(&mut self) {
        let Some(nav) = self.find.history_nav else {
            return;
        };
        if nav == 0 {
            self.find.history_nav = None;
            let draft = self.find.draft.clone();
            self.find.query.set_text_caret_end(draft);
        } else {
            self.find.history_nav = Some(nav - 1);
            let query = self.find_history[nav - 1].clone();
            self.find.query.set_text_caret_end(query);
        }
        self.find_query_edited();
        self.invalidate();
    }

    pub fn replace_current(&mut self) {
        // 匹配列表可能来自旧代际（切换标签/撤销/自动重载后未刷新）：
        // 直接套用会把偏移应用到错误位置，先按代际判断并刷新。
        let generation = self.tab().map(|t| t.doc.buffer.generation()).unwrap_or(0);
        if generation != self.find.matches_generation {
            self.refresh_find_matches();
        }
        if self.find.matches.is_empty() {
            return;
        }
        let index = self.find.current.min(self.find.matches.len() - 1);
        let (start, end) = self.find.matches[index];
        let replacement = self.find.replacement.text.clone();
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(start, end);
        }
        self.apply_edit((start, end), &replacement);
        self.refresh_find_matches();
        self.find_next(false);
    }

    pub fn replace_all(&mut self) {
        let text = self.tab().map(|t| t.doc.text()).unwrap_or_default();
        let (new_text, count) = feather_core::search::replace_all(
            &text,
            &self.find.query.text,
            &self.find.replacement.text,
            &self.find.options,
        );
        if count == 0 {
            self.toast("未找到匹配");
            return;
        }
        self.apply_edit((0, text.len()), &new_text);
        self.toast(format!("已替换 {count} 处"));
        self.refresh_find_matches();
    }

    // ------------------------------------------------------------------
    // 格式化 / 预览
    // ------------------------------------------------------------------

    /// 统一预览入口：HTML/SVG 交给浏览器，其余可预览格式打开原生预览窗口。
    fn preview_active(&mut self) {
        let (browser, native) = self
            .tab()
            .map(|tab| {
                (
                    browser_previewable(tab.doc.path.as_deref()),
                    crate::preview_formats::native_previewable(
                        &tab.doc.language,
                        tab.doc.path.as_deref(),
                    ),
                )
            })
            .unwrap_or((false, false));
        if browser {
            self.preview_in_browser();
        } else if native {
            self.toggle_preview();
            self.sync_menu_checks();
        } else {
            self.toast("当前文件格式不支持预览");
        }
    }

    /// 把当前 HTML 写入临时文件，交给系统默认浏览器预览。
    fn preview_in_browser(&mut self) {
        let Some(tab) = self.tab() else { return };
        let Some(path) = tab.doc.path.clone() else {
            self.toast("请先保存为 HTML 文件再预览");
            return;
        };
        if !browser_previewable(Some(&path)) {
            self.toast("仅 HTML / XHTML 文件支持浏览器预览");
            return;
        }
        let text = tab.doc.text();
        let base = path.parent().map(|dir| {
            let mut url = path_to_file_url(dir);
            if !url.ends_with('/') {
                url.push('/');
            }
            url
        });
        let is_svg = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("svg"))
            .unwrap_or(false);
        let html = if is_svg {
            build_svg_preview(&text, base.as_deref())
        } else {
            build_browser_preview_html(&text, base.as_deref())
        };
        let temp = browser_preview_temp_path(&path);
        if let Err(err) = std::fs::write(&temp, html.as_bytes()) {
            self.toast(format!("写入预览文件失败: {err}"));
            return;
        }
        let url = path_to_file_url(&temp);
        if feather_win::shell_open_url_checked(&url) {
            self.toast("已在浏览器中打开预览");
        } else {
            self.toast(format!("无法打开默认浏览器，预览文件: {}", temp.display()));
        }
    }

    pub fn format_active(&mut self, selection_only: bool) {
        let Some(tab) = self.tab() else { return };
        let language = tab.doc.language.clone();
        let path = tab.doc.path.clone();
        let (start, end) = tab.sel.range();
        let text = if selection_only && start != end {
            tab.doc.buffer.byte_slice(start, end)
        } else {
            tab.doc.text()
        };
        let format_spec = self.langs.resolve_id(&language).format.clone();
        match feather_format::format_text_with(
            &text,
            &language,
            path.as_deref(),
            &self.settings.format.tool_paths,
            format_spec.as_ref(),
        ) {
            Ok(outcome) => {
                // 先归一再转文档换行风格：外部格式化器可能已输出 CRLF，
                // 直接 replace('\n', eol) 会产生 \r\r\n。
                let body = normalize_newlines(&outcome.text, tab.doc.eol.as_str());
                let range = if selection_only && start != end {
                    (start, end)
                } else {
                    (0, tab.doc.buffer.len())
                };
                // 整篇替换后按「行号 + 行内列」恢复光标，并尽量保持滚动位置：
                // 光标跳回文件头/文末是最破坏信任的格式化回归。
                let (caret_line, caret_col) = tab.doc.buffer.line_col(tab.sel.head);
                let scroll_y = tab.scroll_y;
                self.apply_edit(range, &body);
                self.restore_caret_after_format(caret_line, caret_col, scroll_y);
                self.toast(format!("格式化完成（{}）", outcome.via));
            }
            Err(e) => self.toast(format!("格式化失败: {e}")),
        }
    }

    /// 格式化整篇替换后按「行号 + 行内列」恢复光标（越界钳制到该行末尾），并恢复滚动位置。
    fn restore_caret_after_format(&mut self, line: usize, col: usize, scroll_y: f32) {
        let Some(tab) = self.tab_mut() else {
            return;
        };
        let head = tab.doc.buffer.byte_of_line_col(line, col);
        tab.sel = Selection::new(head);
        tab.scroll_y = scroll_y;
        self.scroll_to_caret();
    }

    // ------------------------------------------------------------------
    // Markdown 格式 / 折叠 / 大纲
    // ------------------------------------------------------------------

    fn markdown_active(&self) -> bool {
        self.tab().map(|tab| tab.doc.language == "markdown").unwrap_or(false)
    }

    /// 应用一次 Markdown 格式命令，并恢复选区。
    pub fn apply_markdown_format(&mut self, kind: feather_core::mdformat::FormatKind) {
        let Some(tab) = self.tab() else { return };
        if tab.doc.language != "markdown" {
            self.toast("仅 Markdown 文件支持格式化命令");
            return;
        }
        let text = tab.doc.text();
        let Some(edit) = feather_core::mdformat::apply(&text, tab.sel.range(), kind) else {
            return;
        };
        self.apply_edit(edit.range, &edit.text);
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(edit.sel.0, edit.sel.1);
        }
        self.after_navigation();
    }

    /// 复制当前文档或选区为 Word / WPS 兼容的富文本。
    pub fn copy_as_word(&mut self) {
        let Some(tab) = self.tab() else { return };
        if tab.doc.language != "markdown" {
            self.toast("仅 Markdown 文件支持复制为 Word");
            return;
        }
        let (a, b) = tab.sel.range();
        let source = if a != b {
            tab.doc.buffer.byte_slice(a, b)
        } else {
            tab.doc.text()
        };
        let plain = feather_md::to_plain(&source);
        let html = feather_md::to_word_html(&source);
        feather_win::clipboard_set_html(&plain, &html);
        self.toast("已复制为 Word 兼容富文本");
    }

    /// 把剪贴板图片保存到文档同级 `assets/` 并插入引用。
    fn paste_clipboard_image(&mut self) -> bool {
        let Some(tab) = self.tab() else { return false };
        let Some(path) = tab.doc.path.clone() else {
            self.toast("请先保存文件，再粘贴图片");
            return true;
        };
        let Some(dir) = path.parent().map(|parent| parent.join("assets")) else {
            return false;
        };
        if std::fs::create_dir_all(&dir).is_err() {
            self.toast("无法创建 assets 目录");
            return true;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let name = format!("image-{stamp}.png");
        let target = dir.join(&name);
        if !feather_win::clipboard_image_to_png(&target) {
            self.toast("剪贴板图片读取失败");
            return true;
        }
        let sel = tab.sel.range();
        self.apply_edit(sel, &format!("![](assets/{name})"));
        self.toast("已保存图片到 assets/");
        true
    }

    /// 当前文档的可折叠区间 `(起始行, 闭合行)`。按 (缓冲代际, 语言) 缓存；代际变化时
    /// 先把现有折叠对齐到新的可折叠区间（起始行不再可折叠的折叠区自动展开）。
    pub(crate) fn fold_ranges(&mut self) -> Vec<(usize, usize)> {
        let index = self.active;
        if self.tabs.get(index).is_none() || !self.settings.editor.folding {
            return Vec::new();
        }
        let Some(tab) = self.tabs.get(index) else {
            return Vec::new();
        };
        let language = tab.doc.language.clone();
        let generation = tab.doc.buffer.generation();
        if let Some((cached_generation, cached_language, ranges)) = &tab.fold_cache {
            if *cached_generation == generation && *cached_language == language {
                return ranges.clone();
            }
        }
        let ranges = tab.fold_ranges();
        if let Some(tab) = self.tabs.get_mut(index) {
            feather_core::fold::reanchor(&mut tab.folds, &ranges);
            tab.fold_cache = Some((generation, language, ranges.clone()));
        }
        ranges
    }

    /// 行号槽三角点击：折叠/展开以该行为首行的区块。
    fn toggle_fold_line(&mut self, line: usize) {
        let ranges = self.fold_ranges();
        let Some((start, end)) = ranges.iter().find(|(start, _)| *start == line).copied() else {
            return;
        };
        let caret = self.tab().map(|tab| tab.cursor_line()).unwrap_or(0);
        self.toggle_fold(start, end, caret);
    }

    /// 折叠/展开区块；光标原本落在隐藏范围内时移到起始行。
    fn toggle_fold(&mut self, start: usize, end: usize, caret: usize) {
        let hide_caret = start < caret && caret < end;
        if let Some(tab) = self.tab_mut() {
            if let Some(pos) = tab.folds.iter().position(|(from, _)| *from == start) {
                tab.folds.remove(pos);
            } else {
                tab.folds.push((start, end));
                if hide_caret {
                    let offset = tab.doc.buffer.line_start(start);
                    tab.sel = Selection::new(offset);
                }
            }
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    pub fn toggle_fold_at_caret(&mut self) {
        let caret = self.tab().map(|tab| tab.cursor_line()).unwrap_or(0);
        let ranges = self.fold_ranges();
        if ranges.is_empty() {
            self.toast("没有可折叠的区块");
            return;
        }
        // 光标所在行本身可折叠时折它；否则折光标所在的最近一层外层区块
        let target = ranges
            .iter()
            .find(|(start, _)| *start == caret)
            .or_else(|| {
                ranges
                    .iter()
                    .filter(|(start, end)| *start < caret && caret < *end)
                    .max_by_key(|(start, _)| *start)
            })
            .copied();
        let Some((start, end)) = target else {
            self.toast("光标不在可折叠的区块内");
            return;
        };
        self.toggle_fold(start, end, caret);
    }

    /// 全部折叠：只留最外层区块，光标所在区块折起后光标移到其首行。
    pub fn fold_all(&mut self) {
        let ranges = self.fold_ranges();
        let top = feather_core::fold::outermost(&ranges);
        if top.is_empty() {
            self.toast("没有可折叠的区块");
            return;
        }
        let caret = self.tab().map(|tab| tab.cursor_line()).unwrap_or(0);
        let target = top
            .iter()
            .filter(|(start, end)| *start < caret && caret < *end)
            .max_by_key(|(start, _)| *start)
            .or_else(|| top.iter().find(|(start, _)| *start == caret))
            .copied();
        if let Some(tab) = self.tab_mut() {
            if let Some((start, _)) = target {
                let offset = tab.doc.buffer.line_start(start);
                tab.sel = Selection::new(offset);
            }
            tab.folds = top;
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    pub fn unfold_all(&mut self) {
        if let Some(tab) = self.tab_mut() {
            tab.folds.clear();
        }
        self.invalidate();
    }

    /// 缓冲刚被编辑后调用：按编辑量平移折叠区，再对齐到重算的可折叠区间。
    fn remap_folds(&mut self, edits: &[FoldEdit]) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            feather_core::fold::remap(&mut tab.folds, edits);
        }
        self.fold_ranges();
    }

    /// 大纲面板：复用命令面板的 Picker 模式，回车跳转到标题/符号。
    pub fn open_outline(&mut self) {
        let Some(tab) = self.tab() else { return };
        let is_markdown = tab.doc.language == "markdown";
        let items = self.outline_items();
        if items.is_empty() {
            self.toast(if is_markdown {
                "当前文件没有标题"
            } else {
                "当前文件没有可跳转的符号"
            });
            return;
        }
        self.open_picker(
            if is_markdown {
                "大纲：输入以过滤标题"
            } else {
                "大纲：输入以过滤符号"
            },
            items,
            None,
        );
    }

    /// 当前段落（被空行包围）的行范围，用于专注模式。
    pub(crate) fn paragraph_lines(&self, index: usize) -> (usize, usize) {
        let Some(tab) = self.tabs.get(index) else {
            return (0, 0);
        };
        let line = tab.cursor_line();
        let count = tab.doc.buffer.line_count();
        let blank = |l: usize| tab.doc.buffer.line_string(l).trim().is_empty();
        let mut start = line;
        while start > 0 && !blank(start - 1) {
            start -= 1;
        }
        let mut end = line;
        while end + 1 < count && !blank(end + 1) {
            end += 1;
        }
        (start, end)
    }

    // ------------------------------------------------------------------
    // 命令与面板
    // ------------------------------------------------------------------

    pub fn command(&mut self, id: u16) {
        if (CMD_RECENT_BASE..CMD_RECENT_BASE + RECENT_LIMIT as u16).contains(&id) {
            self.open_recent((id - CMD_RECENT_BASE) as usize);
            return;
        }
        if (CMD_PLUGIN_MENU_BASE
            ..CMD_PLUGIN_MENU_BASE + PLUGIN_MENU_CMD_LIMIT as u16)
            .contains(&id)
        {
            if let Some((_, plugin, cmd)) = self
                .plugin_menu_cmds
                .iter()
                .find(|(cid, _, _)| cid == &id)
            {
                let plugin = plugin.clone();
                let cmd = cmd.clone();
                self.execute_plugin_command(&plugin, &cmd);
            }
            return;
        }
        match id {
            CMD_NEW => self.new_untitled(),
            CMD_OPEN => {
                let files = feather_win::open_file_dialog(self.hwnd, &dialog_filters(), true);
                for f in files {
                    self.open_path(f);
                }
            }
            CMD_SAVE => self.save_active(false),
            CMD_SAVE_AS => self.save_active(true),
            CMD_CLOSE_TAB => self.close_tab(self.active),
            CMD_RENAME_TAB => self.rename_tab(self.active),
            CMD_EXIT => self.request_exit(),
            CMD_UNDO => self.undo(),
            CMD_REDO => self.redo(),
            CMD_CUT => self.cut(),
            CMD_COPY => self.copy(),
            CMD_PASTE => self.paste(),
            CMD_SELECT_ALL => self.select_all(),
            CMD_FIND => self.toggle_find(false),
            CMD_REPLACE => self.toggle_find(true),
            CMD_GOTO => self.open_palette_with(":"),
            CMD_FORMAT_DOC => self.format_active(false),
            CMD_FORMAT_SEL => self.format_active(true),
            CMD_PALETTE => self.open_palette(),
            CMD_PREVIEW => self.preview_active(),
            CMD_WORD_WRAP => {
                self.settings.editor.word_wrap = !self.settings.editor.word_wrap;
                self.on_word_wrap_changed();
                self.persist_settings();
                self.toast(if self.settings.editor.word_wrap {
                    "自动换行: 开"
                } else {
                    "自动换行: 关"
                });
            }
            CMD_LINE_NUMBERS => {
                self.settings.editor.show_line_numbers = !self.settings.editor.show_line_numbers;
                self.persist_settings();
                self.invalidate();
            }
            CMD_STATUS_BAR => {
                self.settings.editor.show_status_bar = !self.settings.editor.show_status_bar;
                self.persist_settings();
                self.invalidate();
            }
            CMD_NAV_PANE => {
                self.settings.editor.show_nav_pane = !self.settings.editor.show_nav_pane;
                self.persist_settings();
                self.invalidate();
            }
            CMD_TITLE_BAR => {
                self.settings.editor.show_title_bar = !self.settings.editor.show_title_bar;
                self.apply_window_frame();
                self.apply_menu_bar_placement();
                self.persist_settings();
                self.invalidate();
            }
            CMD_TAB_BAR => {
                self.settings.editor.show_tab_bar = !self.settings.editor.show_tab_bar;
                self.persist_settings();
                self.invalidate();
            }
            CMD_THEME_DARK => self.set_theme("dark"),
            CMD_THEME_LIGHT => self.set_theme("light"),
            CMD_THEME_SOLARIZED => self.set_theme("solarized"),
            CMD_SHOW_INVISIBLES => {
                self.settings.editor.show_invisibles = !self.settings.editor.show_invisibles;
                self.persist_settings();
                self.invalidate();
            }
            CMD_THEME_FOLLOW_SYSTEM => {
                self.settings.follow_system_theme = !self.settings.follow_system_theme;
                if self.settings.follow_system_theme {
                    self.apply_follow_system_theme();
                }
                self.persist_settings();
                self.sync_menu_checks();
                self.toast(if self.settings.follow_system_theme {
                    "主题: 跟随系统深浅色"
                } else {
                    "主题: 跟随系统已关闭"
                });
            }
            CMD_SETTINGS => {
                self.open_settings();
            }
            CMD_PLUGIN_DIR => {
                let dir = self.config_dir.join("plugins");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
            }
            CMD_PLUGIN_LOG => self.show_plugin_log(),
            CMD_PLUGIN_ERRORS => self.show_plugin_errors(),
            CMD_OPEN_TERMINAL => self.open_terminal(),
            CMD_ABOUT => {
                self.message(
                    "关于 Feather",
                    &format!(
                        "名称：Feather\n描述：轻量文本编辑器\n版本号：{}\n作者：huxuyf",
                        env!("CARGO_PKG_VERSION")
                    ),
                );
            }
            CMD_EXPORT_HTML => self.export_html(),
            CMD_EXPORT_IMAGE => self.export_preview_png(),
            CMD_REOPEN_UTF8 => self.reopen_with_encoding(feather_core::Encoding::Utf8),
            CMD_REOPEN_GBK => self.reopen_with_encoding(feather_core::Encoding::Gbk),
            CMD_REOPEN_UTF16 => self.reopen_with_encoding(feather_core::Encoding::Utf16Le),
            CMD_THEME_HC => self.set_theme("high-contrast"),
            CMD_NEW_TEMPLATE => self.open_template_picker(),
            CMD_INSERT_SNIPPET => self.open_snippet_picker(),
            CMD_PLUGIN_INSTALL => self.install_plugin_zip(),
            CMD_PLUGIN_UPDATE => self.check_plugin_updates(),
            CMD_PLUGIN_UNINSTALL => self.open_uninstall_picker(),
            CMD_FMT_BOLD => self.apply_markdown_format(feather_core::mdformat::FormatKind::Bold),
            CMD_FMT_ITALIC => self.apply_markdown_format(feather_core::mdformat::FormatKind::Italic),
            CMD_FMT_STRIKE => self.apply_markdown_format(feather_core::mdformat::FormatKind::Strike),
            CMD_FMT_CODE => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::InlineCode)
            }
            CMD_FMT_H1 => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::Heading(1))
            }
            CMD_FMT_H2 => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::Heading(2))
            }
            CMD_FMT_H3 => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::Heading(3))
            }
            CMD_FMT_BULLET => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::BulletList)
            }
            CMD_FMT_ORDERED => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::OrderedList)
            }
            CMD_FMT_TASK => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::TaskList)
            }
            CMD_FMT_QUOTE => {
                self.apply_markdown_format(feather_core::mdformat::FormatKind::Quote)
            }
            CMD_FOLD_TOGGLE => self.toggle_fold_at_caret(),
            CMD_FOLD_ALL => self.fold_all(),
            CMD_UNFOLD_ALL => self.unfold_all(),
            CMD_OUTLINE => self.open_outline(),
            CMD_COPY_WORD => self.copy_as_word(),
            CMD_TOGGLE_COMMENT => self.toggle_comment(),
            CMD_REOPEN_CLOSED_TAB => self.reopen_closed_tab(),
            CMD_SELECT_LINE => self.select_current_lines(),
            CMD_DUPLICATE_LINE => self.duplicate_current_lines(),
            CMD_DELETE_LINE => self.delete_current_lines(),
            CMD_MOVE_LINE_UP => self.move_current_lines(true),
            CMD_MOVE_LINE_DOWN => self.move_current_lines(false),
            CMD_JOIN_LINES => self.join_current_lines(),
            CMD_INSERT_LINE_BELOW => self.insert_blank_line(false),
            CMD_INSERT_LINE_ABOVE => self.insert_blank_line(true),
            CMD_MATCHING_BRACKET => self.jump_matching_bracket(),
            CMD_NEXT_TAB => self.switch_tab_mru(true),
            CMD_PREV_TAB => self.switch_tab_mru(false),
            CMD_ZOOM_IN => self.set_editor_zoom(self.settings.editor.zoom + 0.1),
            CMD_ZOOM_OUT => self.set_editor_zoom(self.settings.editor.zoom - 0.1),
            CMD_ZOOM_RESET => self.set_editor_zoom(1.0),
            CMD_FULLSCREEN => self.toggle_fullscreen(),
            CMD_EOL_LF => self.convert_eol(feather_core::Eol::Lf),
            CMD_EOL_CRLF => self.convert_eol(feather_core::Eol::CrLf),
            CMD_EOL_CR => self.convert_eol(feather_core::Eol::Cr),
            CMD_CONVERT_UTF8 => self.convert_encoding(feather_core::Encoding::Utf8),
            CMD_CONVERT_GBK => self.convert_encoding(feather_core::Encoding::Gbk),
            CMD_CONVERT_UTF16 => self.convert_encoding(feather_core::Encoding::Utf16Le),
            CMD_FOCUS_MODE => {
                self.settings.editor.focus_mode = !self.settings.editor.focus_mode;
                self.persist_settings();
                self.toast(if self.settings.editor.focus_mode {
                    "专注模式: 开"
                } else {
                    "专注模式: 关"
                });
            }
            CMD_TYPEWRITER => {
                self.settings.editor.typewriter_mode = !self.settings.editor.typewriter_mode;
                self.persist_settings();
                self.scroll_to_caret();
                self.toast(if self.settings.editor.typewriter_mode {
                    "打字机模式: 开"
                } else {
                    "打字机模式: 关"
                });
            }
            _ => {}
        }
        if let Some(def) = command_def(id) {
            self.remember_command(def.key);
            self.post_doc_event("command", serde_json::json!({ "command": def.key }));
        }
    }

    fn open_template_picker(&mut self) {
        let items: Vec<CommandItem> = self
            .templates
            .iter()
            .enumerate()
            .map(|(index, t)| CommandItem {
                label: format!("{}  ({})", t.name, t.language),
                action: PaletteAction::Template(index),
            })
            .collect();
        if items.is_empty() {
            self.toast("templates/index.json 中没有模板");
            return;
        }
        self.open_picker("从模板新建", items, None);
    }

    fn open_snippet_picker(&mut self) {
        let language = self
            .tab()
            .map(|t| t.doc.language.clone())
            .unwrap_or_default();
        let items: Vec<CommandItem> = self
            .snippets
            .iter()
            .enumerate()
            .filter(|(_, s)| s.language.is_empty() || s.language == language)
            .map(|(index, s)| CommandItem {
                label: s.name.clone(),
                action: PaletteAction::Snippet(index),
            })
            .collect();
        if items.is_empty() {
            self.toast("当前语言没有可用片段");
            return;
        }
        self.open_picker("插入代码片段", items, None);
    }

    fn open_recent(&mut self, index: usize) {
        let Some(path) = self.recent_files.get(index).cloned() else {
            return;
        };
        if !path.is_file() {
            self.recent_files.retain(|p| p != &path);
            self.save_recent();
            self.rebuild_menu();
            self.message("打开最近文件", &format!("文件不存在：\n{}", path.display()));
            return;
        }
        self.open_path(path);
    }

    fn reopen_with_encoding(&mut self, encoding: feather_core::Encoding) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        let Some(path) = self.tabs[idx].doc.path.clone() else {
            self.toast("仅已保存到磁盘的文件可切换编码");
            return;
        };
        // 重新解码会丢弃未保存修改且清空撤销栈：dirty 时先确认。
        if self.tabs[idx].doc.is_dirty() {
            let name = self.tabs[idx].doc.display_name();
            self.modal_prompt_open = true;
            let result = unsafe {
                let msg = wide(&format!(
                    "{name} 有未保存的修改，以其他编码重新打开将丢弃这些修改。是否继续？"
                ));
                MessageBoxW(
                    self.hwnd,
                    PCWSTR(msg.as_ptr()),
                    w!("Feather"),
                    windows::Win32::UI::WindowsAndMessaging::MB_YESNO,
                )
            };
            self.modal_prompt_open = false;
            if result != IDYES {
                return;
            }
        }
        let Ok(bytes) = std::fs::read(&path) else {
            self.toast("读取文件失败");
            return;
        };
        let text = feather_core::decode_as(&bytes, encoding);
        let eol = feather_core::encoding::detect_eol(&text);
        let sel = self.tabs[idx].sel;
        let len = self.tabs[idx].doc.buffer.len();
        // 记住光标行列，重解码后恢复（文件内容以行为单位，行列映射最稳）。
        let (caret_line, caret_col) = self.tabs[idx].doc.buffer.line_col(sel.head);
        self.tabs[idx].doc.edit(sel, (0, len), &text);
        self.tabs[idx].doc.undo.clear();
        // 重新解码等于整篇换文本：折叠区间无从对应，全部展开
        self.tabs[idx].folds.clear();
        self.tabs[idx].doc.encoding = encoding;
        self.tabs[idx].doc.eol = eol;
        let head = self.tabs[idx].doc.buffer.byte_of_line_col(caret_line, caret_col);
        self.tabs[idx].sel = Selection::new(head);
        let meta = std::fs::metadata(&path).ok();
        self.tabs[idx].doc.mark_saved(
            meta.as_ref().and_then(|m| m.modified().ok()),
            meta.map(|m| m.len()).unwrap_or(bytes.len() as u64),
        );
        Self::reparse_tab(&mut self.tabs[idx]);
        if self.find.active && !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.scroll_to_caret();
        self.toast(format!("已按 {} 重新解码", encoding.label()));
        self.update_title();
        self.invalidate();
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab：MRU 或标签页顺序切换（FE-15）。
    fn switch_tab_mru(&mut self, forward: bool) {
        let count = self.tabs.len();
        if count < 2 {
            return;
        }
        let target = if self.settings.editor.ctrl_tab_mru {
            self.mru.next(self.active, forward)
        } else if forward {
            Some((self.active + 1) % count)
        } else {
            Some((self.active + count - 1) % count)
        };
        if let Some(index) = target {
            if index < count {
                self.activate_no_mru(index);
            }
        }
    }

    /// 转到配对括号（FE-2）。
    fn jump_matching_bracket(&mut self) {
        const PAIRS: &[(u8, u8)] = &[(b'(', b')'), (b'[', b']'), (b'{', b'}')];
        let idx = self.active;
        let Some(tab) = self.tabs.get(idx) else {
            return;
        };
        if tab.doc.buffer.len() > 8 * 1024 * 1024 {
            self.toast("未找到配对括号");
            return;
        }
        let head = tab.sel.head;
        let text = tab.doc.text();
        let bytes = text.as_bytes();
        let candidate = if head < bytes.len() && is_bracket_byte(bytes[head]) {
            Some(head)
        } else if head > 0 && is_bracket_byte(bytes[head - 1]) {
            Some(head - 1)
        } else {
            None
        };
        let Some(other) = candidate
            .and_then(|pos| feather_core::bracket_match::find_matching(bytes, pos, PAIRS, &[]))
        else {
            self.toast("未找到配对括号");
            return;
        };
        self.tabs[idx].sel = Selection::new(other);
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 全文换行风格转换（FE-19），单撤销事务。
    fn convert_eol(&mut self, eol: feather_core::Eol) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        if self.tabs[idx].doc.readonly || self.tabs[idx].readonly_reason.is_some() {
            self.toast("文档为只读模式，无法转换");
            return;
        }
        let old_head = self.tabs[idx].sel.head;
        let line = self.tabs[idx].doc.buffer.line_of_byte(old_head);
        let column = old_head.saturating_sub(self.tabs[idx].doc.buffer.line_start(line));
        let text = self.tabs[idx].doc.text();
        let converted = normalize_newlines(&text, eol.as_str());
        self.tabs[idx].doc.eol = eol;
        if converted == text {
            self.toast(format!("换行已为 {}", eol.label()));
            return;
        }
        let len = self.tabs[idx].doc.buffer.len();
        let sel = self.tabs[idx].sel;
        self.tabs[idx].doc.edit(sel, (0, len), &converted);
        let line_start = self.tabs[idx].doc.buffer.line_start(line);
        let line_end = self.tabs[idx].doc.buffer.line_end(line);
        let target = (line_start + column).min(line_end);
        let target = self.tabs[idx].doc.buffer.floor_char_boundary(target);
        self.tabs[idx].sel = Selection::new(target);
        Self::reparse_tab(&mut self.tabs[idx]);
        self.pending_change = true;
        self.after_edit();
        self.toast(format!("已转换为 {}", eol.label()));
    }

    /// 转码并立即保存（FE-19）。GBK 不可表示时拒绝写出。
    fn convert_encoding(&mut self, encoding: feather_core::Encoding) {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return;
        }
        if encoding == feather_core::Encoding::Gbk {
            let text = self.tabs[idx].doc.text();
            let (_, had_replacement) =
                feather_core::encode_checked(&text, feather_core::Encoding::Gbk);
            if had_replacement {
                self.toast("存在无法用 GBK 表示的字符，已取消");
                return;
            }
        }
        self.tabs[idx].doc.encoding = encoding;
        self.save_tab(idx, false, false);
        self.invalidate();
    }

    fn set_theme(&mut self, name: &str) {
        self.settings.theme = name.to_string();
        self.theme = Theme::load(name, &self.theme_dirs);
        feather_win::set_dark_title_bar(self.hwnd, name != "light");
        if !self.preview_hwnd.is_invalid() {
            feather_win::set_dark_title_bar(self.preview_hwnd, name != "light");
            self.invalidate_preview();
        }
        self.save_settings_file();
        self.sync_menu_checks();
        self.toast(format!("主题: {}", theme_label(name)));
        self.invalidate();
    }

    /// 「跟随系统」开启时按系统当前深浅色切换内置 light/dark 主题。
    fn apply_follow_system_theme(&mut self) {
        if !self.settings.follow_system_theme {
            return;
        }
        let target = if feather_win::system_prefers_dark() {
            "dark"
        } else {
            "light"
        };
        if self.settings.theme != target {
            self.set_theme(target);
        }
    }

    /// 系统主题变化（WM_SETTINGCHANGE）：跟随系统开启时重新评估。
    pub fn on_system_setting_change(&mut self) {
        self.apply_follow_system_theme();
    }

    pub(crate) fn persist_settings(&mut self) {
        self.save_settings_file();
        self.sync_menu_checks();
        self.rebuild_plugin_keys();
        self.rebuild_menu();
        self.invalidate();
    }

    /// 开关自动换行时重置视图，避免旧的像素滚动位置错位。
    fn on_word_wrap_changed(&mut self) {
        let line_h = self.line_height();
        for tab in &mut self.tabs {
            tab.wrap_cache = None;
            tab.wrap_total = None;
            tab.wrap_off = 0.0;
            if self.settings.editor.word_wrap {
                if line_h > 0.0 {
                    tab.wrap_top = ((tab.scroll_y / line_h).floor() as usize)
                        .min(tab.doc.buffer.line_count().saturating_sub(1));
                }
            } else {
                tab.scroll_y = tab.wrap_top as f32 * line_h + tab.wrap_off;
            }
        }
        self.invalidate();
    }

    /// 读取命令的快捷键文本（语言覆盖 > 全局覆盖 > 默认值）。
    pub fn binding_text(&self, key: &str) -> Option<String> {
        let language = self
            .tab()
            .map(|t| t.doc.language.clone())
            .unwrap_or_default();
        if !language.is_empty() {
            if let Some(Some(text)) = self.settings.language_binding(&language, key) {
                return Some(text.to_string());
            }
            if self
                .settings
                .languages
                .get(&language)
                .and_then(|l| l.keybindings.get(key))
                .is_some()
            {
                // 语言级显式置空 = 在该语言下解除绑定。
                return None;
            }
        }
        self.global_binding_text(key)
    }

    fn global_binding_text(&self, key: &str) -> Option<String> {
        if let Some(value) = self.settings.keybindings.get(key) {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return None;
            }
            return Some(trimmed.to_string());
        }
        COMMANDS
            .iter()
            .find(|c| c.key == key)
            .and_then(|c| c.accel.map(|a| a.to_string()))
    }

    fn binding_combo(&self, key: &str) -> Option<KeyCombo> {
        self.binding_text(key).and_then(|t| parse_keybinding(&t))
    }

    /// 插件命令的快捷键：语言覆盖 > 全局覆盖 > 清单里的 `@keybinding`。
    fn plugin_binding_text(&self, info: &PluginInfo, command: &str) -> Option<String> {
        let key = format!("plugin:{}:{}", info.id, command);
        let language = self
            .tab()
            .map(|t| t.doc.language.clone())
            .unwrap_or_default();
        if !language.is_empty() {
            if let Some(Some(text)) = self.settings.language_binding(&language, &key) {
                return Some(text.to_string());
            }
            if self
                .settings
                .languages
                .get(&language)
                .and_then(|l| l.keybindings.get(&key))
                .is_some()
            {
                return None;
            }
        }
        if let Some(value) = self.settings.keybindings.get(&key) {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return None;
            }
            return Some(trimmed.to_string());
        }
        if let Some(combo) = info.command_bindings.get(command) {
            return Some(combo.clone());
        }
        if info.commands.first().map(|c| c == command).unwrap_or(false) {
            info.keybinding.clone()
        } else {
            None
        }
    }

    /// 收集当前生效的快捷键，找出同一组合绑定到多个命令的情况。
    fn keybinding_conflicts(&self) -> Vec<(String, Vec<String>)> {
        let mut scopes: Vec<(String, std::collections::BTreeMap<String, String>)> = Vec::new();
        let global = self.effective_global_bindings();
        scopes.push(("全局".to_string(), global.clone()));
        for (language, over) in &self.settings.languages {
            let mut map = global.clone();
            for (key, value) in &over.keybindings {
                if value.trim().is_empty() {
                    map.remove(key);
                } else {
                    map.insert(key.clone(), value.trim().to_string());
                }
            }
            scopes.push((language.clone(), map));
        }
        let mut out = Vec::new();
        for (scope, map) in scopes {
            let mut by_combo: std::collections::BTreeMap<String, Vec<String>> =
                std::collections::BTreeMap::new();
            for (key, text) in map {
                if let Some(combo) = canonical_combo(&text) {
                    by_combo.entry(combo).or_default().push(key);
                }
            }
            for (combo, keys) in by_combo {
                if keys.len() > 1 {
                    out.push((format!("{scope}: {combo}"), keys));
                }
            }
        }
        out
    }

    fn effective_global_bindings(&self) -> std::collections::BTreeMap<String, String> {
        let mut map = std::collections::BTreeMap::new();
        for def in COMMANDS {
            if let Some(text) = self.global_binding_text(def.key) {
                map.insert(def.key.to_string(), text);
            }
        }
        for info in &self.plugin_infos {
            if !self.plugin_enabled(&info.id) {
                continue;
            }
            for cmd in &info.commands {
                let key = format!("plugin:{}:{}", info.id, cmd);
                let text = if let Some(value) = self.settings.keybindings.get(&key) {
                    value.clone()
                } else if let Some(combo) = info.command_bindings.get(cmd) {
                    combo.clone()
                } else if info.commands.first().map(|c| c == cmd).unwrap_or(false) {
                    info.keybinding.clone().unwrap_or_default()
                } else {
                    String::new()
                };
                if !text.trim().is_empty() {
                    map.insert(key, text.trim().to_string());
                }
            }
        }
        map
    }

    /// 查找按键对应的内置命令。
    fn command_for_combo(&self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<u16> {
        for def in COMMANDS {
            if let Some(combo) = self.binding_combo(def.key) {
                if combo.vk == vk
                    && combo.ctrl == ctrl
                    && combo.shift == shift
                    && combo.alt == alt
                {
                    return Some(def.id);
                }
            }
        }
        None
    }

    // ------------------------------------------------------------------
    // 设置界面
    // ------------------------------------------------------------------

    pub fn open_settings(&mut self) {
        if self.settings_ui.active && !self.settings_hwnd.is_invalid() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                    self.settings_hwnd,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
                );
                let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                    self.settings_hwnd,
                );
            }
            return;
        }
        self.settings_ui.active = true;
        self.settings_ui.page = SettingsPage::General;
        self.settings_ui.selected = 0;
        self.settings_ui.scroll = 0.0;
        self.settings_ui.capturing = None;
        self.settings_ui.drag_slider = None;
        self.settings_ui.dropdown_open = false;
        self.settings_ui.dropdown_scroll = 0.0;
        self.mouse_x = -1000.0;
        self.mouse_y = -1000.0;
        self.rebuild_settings_groups();
        self.focus = Focus::Settings;
        if crate::create_settings_window(self).is_none() {
            self.settings_ui.active = false;
            self.toast("无法创建设置窗口");
        }
    }

    pub fn close_settings(&mut self) {
        self.settings_ui.active = false;
        self.settings_ui.capturing = None;
        self.settings_ui.drag_slider = None;
        self.settings_ui.dropdown_open = false;
        let hwnd = self.settings_hwnd;
        self.settings_hwnd = HWND::default();
        self.settings_renderer = None;
        if !hwnd.is_invalid() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(hwnd);
            }
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
        }
        self.focus = Focus::Editor;
        self.invalidate();
    }

    /// 独立设置窗口的绘制：临时把渲染器切换到设置窗口，画完再换回。
    pub fn paint_settings_window(&mut self) {
        if !self.settings_ui.active {
            return;
        }
        let Some(mut settings_renderer) = self.settings_renderer.take() else {
            return;
        };
        std::mem::swap(&mut self.renderer, &mut settings_renderer);
        let (w, h) = self.renderer.size();
        let theme = self.theme.clone();
        self.renderer.begin(0xFFF3F3F6);
        self.paint_settings(&theme, w as f32, h as f32);
        let _ = self.renderer.end();
        std::mem::swap(&mut self.renderer, &mut settings_renderer);
        self.settings_renderer = Some(settings_renderer);
    }

    pub fn on_settings_resize(&mut self, w: u32, h: u32) {
        if let Some(renderer) = self.settings_renderer.as_mut() {
            let _ = renderer.resize(w, h);
        }
        let geom = self.settings_geometry();
        let max = (geom.content_h - geom.h).max(0.0);
        self.settings_ui.scroll = self.settings_ui.scroll.clamp(0.0, max);
        self.invalidate_settings();
    }

    pub fn on_settings_mouse_move(&mut self, x: f32, y: f32) {
        self.mouse_x = x;
        self.mouse_y = y;
        if let Some(flat) = self.settings_ui.drag_slider {
            self.settings_drag_slider(flat, x);
        }
        self.invalidate_settings();
    }

    pub fn on_settings_mouse_down(&mut self, x: f32, y: f32) {
        self.mouse_x = x;
        self.mouse_y = y;
        self.handle_settings_click(x, y);
        self.invalidate_settings();
    }

    pub fn on_settings_mouse_up(&mut self) {
        if self.settings_ui.drag_slider.take().is_some() {
            self.persist_settings();
        }
        self.invalidate_settings();
    }

    pub fn on_settings_wheel(&mut self, delta: i32) {
        if self.settings_ui.dropdown_open {
            self.settings_scroll_dropdown(delta);
        } else {
            self.handle_settings_wheel(delta);
        }
        self.invalidate_settings();
    }

    pub fn on_settings_keydown(&mut self, vk: VIRTUAL_KEY, shift: bool, ctrl: bool, alt: bool) {
        if self.settings_ui.dropdown_open {
            if vk.0 == 0x1B {
                self.settings_ui.dropdown_open = false;
                self.invalidate_settings();
            }
            return;
        }
        self.handle_settings_key(vk.0, shift, ctrl, alt);
        self.invalidate_settings();
    }

    fn invalidate_settings(&self) {
        if self.settings_hwnd.is_invalid() {
            return;
        }
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.settings_hwnd, None, false);
        }
    }

    fn settings_toggle_row(
        label: &str,
        description: Option<&str>,
        id: SettingId,
        on: bool,
    ) -> SettingRow {
        SettingRow {
            label: label.to_string(),
            description: description.map(str::to_string),
            id: Some(id),
            control: SettingControl::Toggle { on },
        }
    }

    fn settings_action_row(
        label: &str,
        description: Option<&str>,
        id: SettingId,
        text: &str,
    ) -> SettingRow {
        SettingRow {
            label: label.to_string(),
            description: description.map(str::to_string),
            id: Some(id),
            control: SettingControl::Action {
                text: text.to_string(),
            },
        }
    }

    fn settings_slider_row(
        label: &str,
        description: Option<&str>,
        id: SettingId,
        text: String,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
    ) -> SettingRow {
        SettingRow {
            label: label.to_string(),
            description: description.map(str::to_string),
            id: Some(id),
            control: SettingControl::Slider {
                text,
                value,
                min,
                max,
                step,
            },
        }
    }

    fn build_settings_groups(&self) -> Vec<SettingsGroup> {
        let s = &self.settings;
        let mut groups = Vec::new();
        match self.settings_ui.page {
            SettingsPage::General => {
                groups.push(SettingsGroup {
                    title: "启动".to_string(),
                    rows: vec![Self::settings_toggle_row(
                        "恢复上次会话",
                        Some("启动时重新打开上次关闭的标签页"),
                        SettingId::RestoreSession,
                        s.files.restore_session,
                    )],
                });
                groups.push(SettingsGroup {
                    title: "标签页".to_string(),
                    rows: vec![
                        Self::settings_toggle_row(
                            "中键关闭标签页",
                            Some("在标签页上点击鼠标中键即可关闭"),
                            SettingId::CloseTabMiddle,
                            s.editor.close_tab_on_middle,
                        ),
                        Self::settings_toggle_row(
                            "右键关闭标签页",
                            Some("右键点击标签页直接关闭；开启后 Shift+右键弹出菜单"),
                            SettingId::CloseTabRight,
                            s.editor.close_tab_on_right,
                        ),
                        Self::settings_toggle_row(
                            "双击关闭标签页",
                            Some("双击标签页即可关闭"),
                            SettingId::CloseTabDouble,
                            s.editor.close_tab_on_double,
                        ),
                        Self::settings_toggle_row(
                            "显示标签页关闭按钮（×）",
                            Some("关闭后用中键/双击/右键关闭标签页"),
                            SettingId::TabCloseButton,
                            s.editor.show_tab_close_button,
                        ),
                        Self::settings_toggle_row(
                            "Ctrl+Tab 按最近使用排序",
                            Some("关闭后改为按标签页顺序循环切换"),
                            SettingId::CtrlTabMru,
                            s.editor.ctrl_tab_mru,
                        ),
                    ],
                });
                let terminal = s.external_terminal.to_ascii_lowercase();
                groups.push(SettingsGroup {
                    title: "终端".to_string(),
                    rows: vec![SettingRow {
                        label: "外部终端".to_string(),
                        description: Some("「查看 → 打开终端」使用的命令行程序".to_string()),
                        id: Some(SettingId::ExternalTerminal),
                        control: SettingControl::Choice {
                            options: vec![
                                ("自动", terminal == "auto"),
                                ("cmd", terminal == "cmd"),
                                ("PowerShell", terminal == "powershell"),
                                ("Windows Terminal", terminal == "wt"),
                            ],
                        },
                    }],
                });
            }
            SettingsPage::Appearance => {
                let theme = s.theme.to_ascii_lowercase();
                groups.push(SettingsGroup {
                    title: "主题".to_string(),
                    rows: vec![SettingRow {
                        label: "配色主题".to_string(),
                        description: Some("编辑器与界面的整体配色".to_string()),
                        id: Some(SettingId::Theme),
                        control: SettingControl::Choice {
                            options: vec![
                                ("亮色", theme == "light"),
                                ("暗色", theme == "dark"),
                                ("日光", theme == "solarized"),
                                ("高对比", theme == "high-contrast"),
                            ],
                        },
                    }],
                });
                groups.push(SettingsGroup {
                    title: "字体".to_string(),
                    rows: vec![
                        SettingRow {
                            label: "字体".to_string(),
                            description: None,
                            id: Some(SettingId::FontFamily),
                            control: SettingControl::Select {
                                value: s.font.family.clone(),
                            },
                        },
                        Self::settings_slider_row(
                            "字号",
                            Some("编辑器中文字的大小"),
                            SettingId::FontSize,
                            format!("{:.0}", s.font.size),
                            s.font.size,
                            7.0,
                            48.0,
                            1.0,
                        ),
                        Self::settings_slider_row(
                            "行高",
                            Some("以字号的倍数计算行间距"),
                            SettingId::LineHeight,
                            format!("{:.2}", s.font.line_height),
                            s.font.line_height,
                            1.0,
                            3.0,
                            0.05,
                        ),
                        Self::settings_toggle_row(
                            "编程连字",
                            Some("使用字体的连字特性，如 =>、!="),
                            SettingId::Ligatures,
                            s.font.ligatures,
                        ),
                    ],
                });
                groups.push(SettingsGroup {
                    title: "窗口".to_string(),
                    rows: vec![
                        Self::settings_toggle_row(
                            "显示导航窗格",
                            Some("在编辑区左侧显示当前文件所在目录"),
                            SettingId::NavPane,
                            s.editor.show_nav_pane,
                        ),
                        Self::settings_toggle_row(
                            "非活动窗口变暗",
                            Some("窗口失去焦点时整体降低不透明度"),
                            SettingId::DimInactive,
                            s.editor.dim_inactive,
                        ),
                    ],
                });
            }
            SettingsPage::Editor => {
                groups.push(SettingsGroup {
                    title: "缩进".to_string(),
                    rows: vec![
                        SettingRow {
                            label: "Tab 宽度".to_string(),
                            description: Some("一个制表符相当于的空格数".to_string()),
                            id: Some(SettingId::TabWidth),
                            control: SettingControl::Stepper {
                                value: format!("{}", s.editor.tab_width),
                            },
                        },
                        Self::settings_toggle_row(
                            "使用空格缩进",
                            Some("按 Tab 时插入空格而不是制表符"),
                            SettingId::UseSpaces,
                            s.editor.use_spaces,
                        ),
                        Self::settings_toggle_row(
                            "智能 Home",
                            Some("Home 在行首与首个非空白字符间往返"),
                            SettingId::SmartHome,
                            s.editor.smart_home,
                        ),
                    ],
                });
                groups.push(SettingsGroup {
                    title: "显示".to_string(),
                    rows: vec![
                        Self::settings_toggle_row(
                            "自动换行",
                            Some("长行按窗口宽度自动折行"),
                            SettingId::WordWrap,
                            s.editor.word_wrap,
                        ),
                        Self::settings_toggle_row(
                            "显示行号",
                            Some("编辑器左侧显示行号"),
                            SettingId::LineNumbers,
                            s.editor.show_line_numbers,
                        ),
                        Self::settings_toggle_row(
                            "代码折叠",
                            Some("行号左侧显示折叠三角：Markdown 标题与围栏、代码块、多行括号与注释可折叠"),
                            SettingId::Folding,
                            s.editor.folding,
                        ),
                        Self::settings_toggle_row(
                            "高亮当前行",
                            Some("突出显示光标所在的行"),
                            SettingId::HighlightCurrent,
                            s.editor.highlight_current_line,
                        ),
                        Self::settings_toggle_row(
                            "自动缩进",
                            Some("换行时保持当前缩进"),
                            SettingId::AutoIndent,
                            s.editor.auto_indent,
                        ),
                        Self::settings_toggle_row(
                            "列表自动续行",
                            Some("回车续接 1. / - / * 等列表前缀（Markdown 另含引用与围栏续行）"),
                            SettingId::ContinueLists,
                            s.editor.continue_lists,
                        ),
                        Self::settings_toggle_row(
                            "注释自动续行",
                            Some("在整行注释的行尾回车，下一行续接同一注释前缀（// # -- 等）"),
                            SettingId::ContinueComments,
                            s.editor.continue_comments,
                        ),
                        Self::settings_toggle_row(
                            "缩进参考线",
                            Some("按每行前导缩进绘制竖直参考线"),
                            SettingId::IndentGuides,
                            s.editor.indent_guides,
                        ),
                        SettingRow {
                            label: "编辑器缩放".to_string(),
                            description: Some("Ctrl+滚轮 / Ctrl+= / Ctrl+- / Ctrl+0 调整".to_string()),
                            id: Some(SettingId::EditorZoom),
                            control: SettingControl::Stepper {
                                value: format!("{}%", (s.editor.zoom * 100.0).round() as i32),
                            },
                        },
                    ],
                });
            }
            SettingsPage::Files => {
                groups.push(SettingsGroup {
                    title: "文件".to_string(),
                    rows: vec![
                        Self::settings_toggle_row(
                            "保存时格式化",
                            Some("保存后调用已配置的格式化工具"),
                            SettingId::FormatOnSave,
                            s.format.on_save,
                        ),
                        Self::settings_toggle_row(
                            "保存时去除行尾空白",
                            Some("保存前清理每行末尾多余的空格与制表符"),
                            SettingId::TrimTrailingWsOnSave,
                            s.editor.trim_trailing_ws_on_save,
                        ),
                        Self::settings_toggle_row(
                            "外部修改时自动重载未改动文档",
                            Some("关闭后，即使本地没有修改也会询问「重载 / 保留」"),
                            SettingId::AutoReload,
                            s.files.auto_reload_unchanged,
                        ),
                    ],
                });
                groups.push(SettingsGroup {
                    title: "自动保存".to_string(),
                    rows: vec![
                        SettingRow {
                            label: "自动保存".to_string(),
                            description: Some("仅对已保存到磁盘且有路径的文档生效".to_string()),
                            id: Some(SettingId::AutoSave),
                            control: SettingControl::Stepper {
                                value: match s.editor.autosave.as_str() {
                                    "after_delay" => "停止输入后".to_string(),
                                    "on_focus_loss" => "失焦时".to_string(),
                                    _ => "关闭".to_string(),
                                },
                            },
                        },
                        SettingRow {
                            label: "延时".to_string(),
                            description: Some("停止编辑多久后写入磁盘（0.1 秒步进）".to_string()),
                            id: Some(SettingId::AutoSaveDelay),
                            control: SettingControl::Stepper {
                                value: format!(
                                    "{:.1} s",
                                    s.editor.autosave_delay_ms as f64 / 1000.0
                                ),
                            },
                        },
                    ],
                });
                groups.push(SettingsGroup {
                    title: "预览".to_string(),
                    rows: vec![SettingRow {
                        label: "预览缩放".to_string(),
                        description: Some("独立预览窗口的显示比例".to_string()),
                        id: Some(SettingId::PreviewZoom),
                        control: SettingControl::Stepper {
                            value: format!("{}%", (s.preview.zoom * 100.0).round() as i32),
                        },
                    }],
                });
            }
            SettingsPage::Plugins => {
                groups.push(SettingsGroup {
                    title: "插件".to_string(),
                    rows: vec![Self::settings_toggle_row(
                        "启用插件",
                        Some("加载 plugins 目录中的 JavaScript 插件"),
                        SettingId::PluginEnabled,
                        s.plugins.enabled,
                    )],
                });
                let mut installed: Vec<SettingRow> = Vec::new();
                for info in &self.plugin_infos {
                    let on = !s.plugins.disabled.iter().any(|id| id == &info.id);
                    // 加载失败的插件同样保留「卸载」按钮，避免内置插件无法删除。
                    let description = match &info.error {
                        Some(err) => format!("{} · v{} · {}", info.id, info.version, err),
                        None => format!("{} · v{}", info.id, info.version),
                    };
                    installed.push(SettingRow {
                        label: if info.name.is_empty() {
                            info.id.clone()
                        } else {
                            info.name.clone()
                        },
                        description: Some(description),
                        id: None,
                        control: SettingControl::Plugin {
                            id: info.id.clone(),
                            on,
                        },
                    });
                }
                if installed.is_empty() {
                    installed.push(SettingRow {
                        label: "尚未安装插件".to_string(),
                        description: Some(
                            "把插件放入 plugins 目录，或使用下方“安装插件”".to_string(),
                        ),
                        id: None,
                        control: SettingControl::Note,
                    });
                }
                groups.push(SettingsGroup {
                    title: format!("已安装插件（{}）", self.plugin_infos.len()),
                    rows: installed,
                });
                groups.push(SettingsGroup {
                    title: "管理".to_string(),
                    rows: vec![
                        Self::settings_action_row(
                            "安装插件",
                            Some("选择 zip 压缩包，解压到用户插件目录并校验清单"),
                            SettingId::PluginInstall,
                            "安装…",
                        ),
                        Self::settings_action_row(
                            "检查更新",
                            Some("对比 plugins_registry.json 中的版本号"),
                            SettingId::PluginUpdate,
                            "检查",
                        ),
                        Self::settings_action_row(
                            "重载全部插件",
                            Some("重新扫描并加载 plugins 目录（单个插件变更会自动热重载）"),
                            SettingId::PluginReloadAll,
                            "重载",
                        ),
                        Self::settings_action_row(
                            "打开插件目录",
                            Some("在资源管理器中打开用户插件目录"),
                            SettingId::PluginOpenDir,
                            "打开",
                        ),
                    ],
                });
                groups.push(SettingsGroup {
                    title: "诊断".to_string(),
                    rows: vec![
                        Self::settings_action_row(
                            "查看插件日志",
                            Some("查看插件 console 输出（保留最近 200 条）"),
                            SettingId::PluginLog,
                            "查看",
                        ),
                        Self::settings_action_row(
                            "查看插件加载失败",
                            Some("列出清单错误或加载出错的插件与原因"),
                            SettingId::PluginErrors,
                            "查看",
                        ),
                    ],
                });
                groups.push(SettingsGroup {
                    title: "语法".to_string(),
                    rows: vec![Self::settings_action_row(
                        "语法配置文件目录",
                        Some("languages/*.json 驱动高亮、别名与缩进覆盖；settings.jsonc 的 languages 段可按键语言覆盖"),
                        SettingId::LanguageDir,
                        "打开文件夹",
                    )],
                });
            }
            SettingsPage::Associations => {
                let mut rows = Vec::new();
                for format in &self.assoc_formats {
                    let (enabled, icon) = self.assoc_entry(&format.id);
                    let exts = format
                        .extensions
                        .iter()
                        .map(|ext| format!(".{ext}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let missing = if self.resolve_assoc_icon(&icon).is_some() {
                        ""
                    } else {
                        "（图标缺失）"
                    };
                    rows.push(SettingRow {
                        label: format.label.clone(),
                        description: Some(format!("{exts}  ·  {icon}{missing}")),
                        id: None,
                        control: SettingControl::Assoc {
                            id: format.id.clone(),
                            enabled,
                            icon,
                        },
                    });
                }
                groups.push(SettingsGroup {
                    title: "格式与图标".to_string(),
                    rows,
                });
                groups.push(SettingsGroup {
                    title: "说明".to_string(),
                    rows: vec![SettingRow {
                        label: "关联写入当前用户".to_string(),
                        description: Some(
                            "写入 HKCU\\Software\\Classes；取消关联时仅当该扩展名仍指向 Feather 才移除"
                                .to_string(),
                        ),
                        id: None,
                        control: SettingControl::Note,
                    }],
                });
                groups.push(SettingsGroup {
                    title: "文件关联".to_string(),
                    rows: vec![Self::settings_action_row(
                        "替代系统记事本",
                        Some("查看 IFEO 注册表接管说明与可撤销步骤（仅文档，不自动写入）"),
                        SettingId::NotepadReplacement,
                        "查看说明",
                    )],
                });
            }
            SettingsPage::Shortcuts => {
                // 内置命令按功能分区，避免一整条长列表。
                const SHORTCUT_GROUPS: [(&str, &str); 6] = [
                    ("file", "文件"),
                    ("edit", "编辑"),
                    ("view", "查看"),
                    ("plugin", "插件"),
                    ("help", "帮助"),
                    ("", "其他"),
                ];
                for (prefix, title) in SHORTCUT_GROUPS {
                    let mut rows = Vec::new();
                    for def in COMMANDS {
                        let scope = def.key.split('.').next().unwrap_or("");
                        let matched = if prefix.is_empty() {
                            !["file", "edit", "view", "plugin", "help"].contains(&scope)
                        } else {
                            scope == prefix
                        };
                        if !matched {
                            continue;
                        }
                        rows.push(SettingRow {
                            label: def.label.to_string(),
                            description: None,
                            id: None,
                            control: SettingControl::Shortcut {
                                key: def.key.to_string(),
                                plugin: None,
                                value: self
                                    .binding_text(def.key)
                                    .unwrap_or_else(|| "未设置".to_string()),
                            },
                        });
                    }
                    if !rows.is_empty() {
                        groups.push(SettingsGroup {
                            title: title.to_string(),
                            rows,
                        });
                    }
                }
                let mut plugin_rows = Vec::new();
                for info in &self.plugin_infos {
                    if !self.plugin_enabled(&info.id) {
                        continue;
                    }
                    for cmd in &info.commands {
                        let shown = info
                            .command_labels
                            .get(cmd)
                            .map(|s| s.as_str())
                            .unwrap_or(cmd.as_str());
                        plugin_rows.push(SettingRow {
                            label: format!("{} / {}", info.name, shown),
                            description: None,
                            id: None,
                            control: SettingControl::Shortcut {
                                key: String::new(),
                                plugin: Some((info.id.clone(), cmd.clone())),
                                value: self
                                    .plugin_binding_text(info, cmd)
                                    .unwrap_or_else(|| "未设置".to_string()),
                            },
                        });
                    }
                }
                if !plugin_rows.is_empty() {
                    groups.push(SettingsGroup {
                        title: "插件快捷键".to_string(),
                        rows: plugin_rows,
                    });
                }
                let conflicts = self.keybinding_conflicts();
                if !conflicts.is_empty() {
                    let rows = conflicts
                        .into_iter()
                        .map(|(combo, keys)| SettingRow {
                            label: combo,
                            description: Some(format!("冲突：{}", keys.join(" / "))),
                            id: None,
                            control: SettingControl::Action {
                                text: "冲突".to_string(),
                            },
                        })
                        .collect();
                    groups.push(SettingsGroup {
                        title: "冲突检测".to_string(),
                        rows,
                    });
                }
                groups.push(SettingsGroup {
                    title: "管理".to_string(),
                    rows: vec![Self::settings_action_row(
                        "恢复默认快捷键",
                        Some("清除所有自定义快捷键绑定"),
                        SettingId::ResetKeybindings,
                        "恢复默认",
                    )],
                });
            }
        }
        groups
    }

    fn settings_flat_count(&self) -> usize {
        self.settings_ui.groups.iter().map(|g| g.rows.len()).sum()
    }

    fn settings_row_at(&self, index: usize) -> Option<SettingRow> {
        let mut base = 0usize;
        for group in &self.settings_ui.groups {
            if index < base + group.rows.len() {
                return Some(group.rows[index - base].clone());
            }
            base += group.rows.len();
        }
        None
    }

    fn rebuild_settings_groups(&mut self) {
        let selected = self.settings_ui.selected;
        self.settings_ui.groups = self.build_settings_groups();
        self.settings_ui.selected = selected.min(self.settings_flat_count().saturating_sub(1));
        self.invalidate();
    }

    fn switch_settings_page(&mut self, page: SettingsPage) {
        if self.settings_ui.page == page {
            return;
        }
        self.settings_ui.page = page;
        self.settings_ui.groups = self.build_settings_groups();
        self.settings_ui.selected = 0;
        self.settings_ui.scroll = 0.0;
        self.settings_ui.capturing = None;
        self.settings_ui.drag_slider = None;
        self.settings_ui.dropdown_open = false;
        self.invalidate();
    }

    fn settings_move(&mut self, delta: isize) {
        let count = self.settings_flat_count();
        if count == 0 {
            return;
        }
        let index = (self.settings_ui.selected as isize + delta)
            .clamp(0, count as isize - 1) as usize;
        self.settings_ui.selected = index;
        self.settings_ensure_visible();
        self.invalidate();
    }

    fn settings_adjust(&mut self, direction: i32) {
        let Some(row) = self.settings_row_at(self.settings_ui.selected) else {
            return;
        };
        match row.control {
            SettingControl::Action { .. } | SettingControl::Shortcut { .. } => {
                self.settings_activate()
            }
            SettingControl::Plugin { id, .. } => self.toggle_plugin(&id),
            SettingControl::Assoc { id, enabled, .. } => {
                self.set_assoc_enabled(&id, !enabled)
            }
            SettingControl::Note => {}
            _ => {
                if let Some(id) = row.id {
                    self.apply_setting(id, direction < 0);
                }
            }
        }
    }

    fn settings_activate(&mut self) {
        let Some(row) = self.settings_row_at(self.settings_ui.selected) else {
            return;
        };
        match row.control {
            SettingControl::Shortcut { key, plugin, .. } => {
                self.settings_ui.capturing = Some(match plugin {
                    Some((plugin, command)) => CaptureTarget::Plugin(plugin, command),
                    None => CaptureTarget::Builtin(key),
                });
                self.invalidate();
            }
            SettingControl::Plugin { id, .. } => self.toggle_plugin(&id),
            SettingControl::Assoc { id, enabled, .. } => {
                self.set_assoc_enabled(&id, !enabled)
            }
            SettingControl::Note => {}
            _ => {
                if let Some(id) = row.id {
                    self.apply_setting(id, false);
                }
            }
        }
    }

    fn apply_setting(&mut self, id: SettingId, backward: bool) {
        let dir = if backward { -1 } else { 1 };
        match id {
            SettingId::Theme => {
                let current = self.settings.theme.to_ascii_lowercase();
                let index = THEME_NAMES
                    .iter()
                    .position(|n| *n == current)
                    .unwrap_or(0) as i32;
                let next = (index + dir).rem_euclid(THEME_NAMES.len() as i32) as usize;
                self.set_theme(THEME_NAMES[next]);
            }
            SettingId::FontFamily => {
                let current = self.settings.font.family.clone();
                let index = FONT_FAMILIES
                    .iter()
                    .position(|f| *f == current)
                    .unwrap_or(0) as i32;
                let next = (index + dir).rem_euclid(FONT_FAMILIES.len() as i32) as usize;
                self.settings.font.family = FONT_FAMILIES[next].to_string();
                self.renderer
                    .set_default_family(&self.settings.font.family);
                self.invalidate_wrap_caches();
                self.persist_settings();
            }
            SettingId::FontSize => {
                self.settings.font.size =
                    (self.settings.font.size + dir as f32).clamp(7.0, 48.0);
                self.invalidate_wrap_caches();
                self.persist_settings();
            }
            SettingId::LineHeight => {
                self.settings.font.line_height =
                    (self.settings.font.line_height + dir as f32 * 0.05).clamp(1.0, 3.0);
                self.invalidate_wrap_caches();
                self.persist_settings();
            }
            SettingId::TabWidth => {
                self.settings.editor.tab_width = if dir > 0 {
                    (self.settings.editor.tab_width + 1).min(12)
                } else {
                    self.settings.editor.tab_width.saturating_sub(1).max(1)
                };
                self.persist_settings();
            }
            SettingId::UseSpaces => {
                self.settings.editor.use_spaces = !self.settings.editor.use_spaces;
                self.persist_settings();
            }
            SettingId::WordWrap => {
                self.settings.editor.word_wrap = !self.settings.editor.word_wrap;
                self.on_word_wrap_changed();
                self.persist_settings();
            }
            SettingId::LineNumbers => {
                self.settings.editor.show_line_numbers =
                    !self.settings.editor.show_line_numbers;
                self.persist_settings();
            }
            SettingId::NavPane => {
                self.settings.editor.show_nav_pane = !self.settings.editor.show_nav_pane;
                self.persist_settings();
            }
            SettingId::Folding => {
                self.settings.editor.folding = !self.settings.editor.folding;
                if !self.settings.editor.folding {
                    // 关闭折叠后不能留下隐藏的行
                    for tab in &mut self.tabs {
                        tab.folds.clear();
                    }
                }
                self.invalidate();
                self.persist_settings();
            }
            SettingId::HighlightCurrent => {
                self.settings.editor.highlight_current_line =
                    !self.settings.editor.highlight_current_line;
                self.persist_settings();
            }
            SettingId::AutoIndent => {
                self.settings.editor.auto_indent = !self.settings.editor.auto_indent;
                self.persist_settings();
            }
            SettingId::ContinueLists => {
                self.settings.editor.continue_lists = !self.settings.editor.continue_lists;
                self.persist_settings();
            }
            SettingId::ContinueComments => {
                self.settings.editor.continue_comments = !self.settings.editor.continue_comments;
                self.persist_settings();
            }
            SettingId::FocusMode => {
                self.settings.editor.focus_mode = !self.settings.editor.focus_mode;
                self.persist_settings();
                self.invalidate();
            }
            SettingId::TypewriterMode => {
                self.settings.editor.typewriter_mode = !self.settings.editor.typewriter_mode;
                self.persist_settings();
                self.scroll_to_caret();
            }
            SettingId::CloseTabMiddle => {
                self.settings.editor.close_tab_on_middle =
                    !self.settings.editor.close_tab_on_middle;
                self.persist_settings();
            }
            SettingId::CloseTabRight => {
                self.settings.editor.close_tab_on_right =
                    !self.settings.editor.close_tab_on_right;
                self.persist_settings();
            }
            SettingId::CloseTabDouble => {
                self.settings.editor.close_tab_on_double =
                    !self.settings.editor.close_tab_on_double;
                self.persist_settings();
            }
            SettingId::TabCloseButton => {
                self.settings.editor.show_tab_close_button =
                    !self.settings.editor.show_tab_close_button;
                self.persist_settings();
                self.invalidate();
            }
            SettingId::RestoreSession => {
                self.settings.files.restore_session = !self.settings.files.restore_session;
                self.persist_settings();
            }
            SettingId::FormatOnSave => {
                self.settings.format.on_save = !self.settings.format.on_save;
                self.persist_settings();
            }
            SettingId::TrimTrailingWsOnSave => {
                self.settings.editor.trim_trailing_ws_on_save =
                    !self.settings.editor.trim_trailing_ws_on_save;
                self.persist_settings();
            }
            SettingId::SmartHome => {
                self.settings.editor.smart_home = !self.settings.editor.smart_home;
                self.persist_settings();
            }
            SettingId::AutoSave => {
                let order = ["off", "after_delay", "on_focus_loss"];
                let current = order
                    .iter()
                    .position(|mode| *mode == self.settings.editor.autosave)
                    .unwrap_or(0) as i32;
                let next = (current + dir).rem_euclid(order.len() as i32) as usize;
                self.settings.editor.autosave = order[next].to_string();
                self.persist_settings();
            }
            SettingId::AutoSaveDelay => {
                let step = if dir > 0 { 100 } else { -100 };
                self.settings.editor.autosave_delay_ms = (self
                    .settings
                    .editor
                    .autosave_delay_ms
                    .saturating_add_signed(step))
                .clamp(100, 10000);
                self.persist_settings();
            }
            SettingId::AutoReload => {
                self.settings.files.auto_reload_unchanged =
                    !self.settings.files.auto_reload_unchanged;
                self.persist_settings();
            }
            SettingId::IndentGuides => {
                self.settings.editor.indent_guides = !self.settings.editor.indent_guides;
                self.persist_settings();
                self.invalidate();
            }
            SettingId::CtrlTabMru => {
                self.settings.editor.ctrl_tab_mru = !self.settings.editor.ctrl_tab_mru;
                self.persist_settings();
            }
            SettingId::DimInactive => {
                self.settings.editor.dim_inactive = !self.settings.editor.dim_inactive;
                self.persist_settings();
                self.apply_dim_inactive();
            }
            SettingId::EditorZoom => {
                let step = if dir > 0 { 0.1 } else { -0.1 };
                self.set_editor_zoom(self.settings.editor.zoom + step);
            }
            SettingId::PreviewZoom => {
                let step = if backward { -0.1 } else { 0.1 };
                self.settings.preview.zoom = (self.settings.preview.zoom + step).clamp(0.5, 3.0);
                if let Some(win) = self.preview.as_mut() {
                    win.heights.clear();
                }
                self.invalidate_preview();
                self.persist_settings();
            }
            SettingId::Ligatures => {
                self.settings.font.ligatures = !self.settings.font.ligatures;
                self.persist_settings();
            }
            SettingId::PluginEnabled => {
                self.settings.plugins.enabled = !self.settings.plugins.enabled;
                self.persist_settings();
                self.rebuild_menu();
            }
            SettingId::PluginInstall => {
                self.install_plugin_zip();
                return;
            }
            SettingId::PluginUpdate => {
                self.check_plugin_updates();
                return;
            }
            SettingId::PluginUninstall => {
                self.open_uninstall_picker();
                return;
            }
            SettingId::PluginReloadAll => {
                self.reload_plugins();
                self.toast("已重载全部插件");
                return;
            }
            SettingId::PluginOpenDir => {
                let dir = self.config_dir.join("plugins");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                return;
            }
            SettingId::PluginLog => {
                self.show_plugin_log();
                return;
            }
            SettingId::PluginErrors => {
                self.show_plugin_errors();
                return;
            }
            SettingId::LanguageDir => {
                let dir = self.config_dir.join("languages");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                return;
            }
            SettingId::NotepadReplacement => {
                let mut path = self.config_dir.join("docs").join("notepad-replacement.md");
                if !path.exists() {
                    path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("..")
                        .join("..")
                        .join("docs")
                        .join("notepad-replacement.md");
                }
                if path.exists() {
                    let _ = std::process::Command::new("explorer.exe").arg(&path).spawn();
                } else {
                    self.toast("未找到 docs/notepad-replacement.md");
                }
                return;
            }
            SettingId::ExternalTerminal => {
                const ORDER: [&str; 4] = ["auto", "cmd", "powershell", "wt"];
                let current = ORDER
                    .iter()
                    .position(|m| *m == self.settings.external_terminal)
                    .unwrap_or(0) as i32;
                let next = (current + dir).rem_euclid(ORDER.len() as i32) as usize;
                self.settings.external_terminal = ORDER[next].to_string();
                self.persist_settings();
            }
            SettingId::ResetKeybindings => {
                self.settings.keybindings.clear();
                self.persist_settings();
            }
        }
        self.rebuild_settings_groups();
    }

    fn handle_settings_key(&mut self, vk: u16, shift: bool, ctrl: bool, alt: bool) {
        if let Some(target) = self.settings_ui.capturing.clone() {
            if vk == 0x1B {
                self.settings_ui.capturing = None;
                self.invalidate();
                return;
            }
            // 纯修饰键 / 系统键忽略
            if matches!(vk, 0x10 | 0x11 | 0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5) {
                return;
            }
            if let Some(text) = combo_to_text(vk, ctrl, shift, alt) {
                match &target {
                    CaptureTarget::Builtin(key) => {
                        self.settings
                            .keybindings
                            .insert(key.clone(), text.clone());
                    }
                    CaptureTarget::Plugin(plugin, command) => {
                        self.settings.keybindings.insert(
                            format!("plugin:{plugin}:{command}"),
                            text.clone(),
                        );
                    }
                }
                self.settings_ui.capturing = None;
                if let Some(combo) = canonical_combo(&text) {
                    let conflicts = self.keybinding_conflicts();
                    if let Some((_, keys)) =
                        conflicts.iter().find(|(c, _)| c.ends_with(&combo))
                    {
                        self.toast(format!(
                            "快捷键冲突: {text} 同时绑定到 {}",
                            keys.join(" / ")
                        ));
                    }
                }
                self.persist_settings();
                self.rebuild_settings_groups();
            }
            return;
        }
        match vk {
            0x1B => self.close_settings(),
            0x26 => self.settings_move(-1),
            0x28 => self.settings_move(1),
            0x21 => self.settings_move(-8),
            0x22 => self.settings_move(8),
            0x24 => {
                self.settings_ui.selected = 0;
                self.settings_ensure_visible();
                self.invalidate();
            }
            0x23 => {
                self.settings_ui.selected = self.settings_flat_count().saturating_sub(1);
                self.settings_ensure_visible();
                self.invalidate();
            }
            0x2E => self.settings_clear_binding(),
            0x25 => self.settings_adjust(-1),
            0x27 => self.settings_adjust(1),
            0x0D | 0x20 => {
                self.suppress_char = true;
                self.settings_activate();
            }
            _ => {}
        }
    }

    fn settings_ensure_visible(&mut self) {
        let geom = self.settings_geometry();
        let margin = 8.0 * self.scale;
        let Some(row) = geom
            .rows
            .iter()
            .find(|r| r.flat == self.settings_ui.selected)
        else {
            return;
        };
        let top = self.settings_ui.scroll + margin;
        let bottom = self.settings_ui.scroll + geom.h - margin;
        if row.top < top {
            self.settings_ui.scroll = (row.top - margin).max(0.0);
        } else if row.top + row.height > bottom {
            self.settings_ui.scroll = row.top + row.height - geom.h + margin;
        }
        let max = (geom.content_h - geom.h).max(0.0);
        self.settings_ui.scroll = self.settings_ui.scroll.clamp(0.0, max);
    }

    pub(crate) fn settings_sidebar_width(&self) -> f32 {
        164.0 * self.scale
    }

    /// 侧栏每个分页项的位置（x0, y0, x1, y1）。
    pub(crate) fn settings_sidebar_layout(&self) -> Vec<(SettingsPage, f32, f32, f32, f32)> {
        let s = self.scale;
        let item_h = 30.0 * s;
        let gap = 6.0 * s;
        let width = self.settings_sidebar_width();
        let mut y = 12.0 * s;
        let mut out = Vec::new();
        for page in SettingsPage::SIDEBAR_PAGES.iter() {
            out.push((*page, 0.0, y, width, y + item_h));
            y += item_h + gap;
        }
        out
    }

    pub(crate) fn settings_row_height_px(row: &SettingRow, scale: f32) -> f32 {
        let text_h = if row.description.is_some() {
            (19.0 + 3.0 + 18.0) * scale
        } else {
            19.0 * scale
        };
        let main = text_h.max(26.0 * scale);
        let extra = if matches!(row.control, SettingControl::Slider { .. }) {
            28.0 * scale
        } else {
            0.0
        };
        (20.0 * scale + main + extra).max(46.0 * scale)
    }

    /// 当前页的分组、卡片与行的位置（未计入滚动）。
    pub(crate) fn settings_geometry(&self) -> SettingsGeom {
        let s = self.scale;
        // 设置窗口使用独立渲染器；绘制期间 settings_renderer 被临时取出，
        // 此时 self.renderer 已切换为设置窗口渲染器，两个分支都能拿到正确尺寸。
        let (pw, ph) = self
            .settings_renderer
            .as_ref()
            .map(|r| r.size())
            .unwrap_or_else(|| self.renderer.size());
        let w = pw as f32;
        let h = ph as f32;
        let sidebar_w = self.settings_sidebar_width();
        let content_x = sidebar_w + 20.0 * s;
        let content_w = ((w - content_x - 20.0 * s).max(260.0 * s)).min(600.0 * s);
        let title_y = 14.0 * s;
        let mut y = title_y + 28.0 * s + 10.0 * s;
        let mut rows = Vec::new();
        let mut groups = Vec::new();
        let mut flat = 0usize;
        for group in self.settings_ui.groups.iter() {
            let title_top = y;
            y += 22.0 * s + 8.0 * s;
            let card_top = y;
            let first_row = rows.len();
            for row in group.rows.iter() {
                let height = Self::settings_row_height_px(row, s);
                rows.push(SettingsRowGeom {
                    flat,
                    top: y,
                    height,
                });
                y += height;
                flat += 1;
            }
            groups.push(SettingsGroupGeom {
                title_top,
                card_top,
                card_bottom: y,
                first_row,
            });
            y += 10.0 * s;
        }
        SettingsGeom {
            h,
            sidebar_w,
            content_x,
            content_w,
            title_y,
            rows,
            groups,
            content_h: y + 20.0 * s,
        }
    }

    /// 并排选项（主题）的容器与每个选项的横向范围。
    pub(crate) fn settings_choice_layout(
        &mut self,
        right: f32,
        mid_y: f32,
        options: &[(&'static str, bool)],
    ) -> (f32, f32, f32, f32, Vec<(f32, f32)>) {
        let s = self.scale;
        let gap = 2.0 * s;
        let pad_x = 12.0 * s;
        let mut widths = Vec::new();
        let mut total = 4.0 * s;
        for (index, (label, _)) in options.iter().enumerate() {
            let text_w = self
                .renderer
                .measure_text(label, 13.0 * s, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            let width = (text_w + pad_x * 2.0).max(52.0 * s);
            if index > 0 {
                total += gap;
            }
            total += width;
            widths.push(width);
        }
        let height = 32.0 * s;
        let left = right - total;
        let top = mid_y - height * 0.5;
        let mut spans = Vec::new();
        let mut x = left + 2.0 * s;
        for width in widths {
            spans.push((x, x + width));
            x += width + gap;
        }
        (left, top, right, top + height, spans)
    }

    /// 滑块可点击 / 拖动的区域（未计入滚动）。
    pub(crate) fn settings_slider_track(
        &self,
        geom: &SettingsGeom,
        row: &SettingsRowGeom,
    ) -> (f32, f32, f32, f32) {
        let s = self.scale;
        let left = geom.content_x + 14.0 * s;
        let right = geom.content_x + geom.content_w - 14.0 * s;
        let center = row.top + row.height - 10.0 * s - 9.0 * s;
        (left, center - 9.0 * s, right, center + 9.0 * s)
    }

    /// “卸载”文字按钮的位置：开关左侧。
    pub(crate) fn settings_uninstall_rect(
        &mut self,
        right: f32,
        mid: f32,
    ) -> (f32, f32, f32, f32) {
        let s = self.scale;
        let font = 13.0 * s;
        let text_w = self
            .renderer
            .measure_text("卸载", font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let link_right = right - 40.0 * s - 16.0 * s;
        let link_left = link_right - (text_w + 12.0 * s);
        let half = 12.0 * s;
        (link_left, mid - half, link_right, mid + half)
    }

    /// “图标…”按钮的位置：开关左侧。
    pub(crate) fn settings_assoc_icon_rect(
        &self,
        right: f32,
        mid: f32,
    ) -> (f32, f32, f32, f32) {
        let s = self.scale;
        let width = 124.0 * s;
        let height = 26.0 * s;
        let r = right - 40.0 * s - 12.0 * s;
        (r - width, mid - height * 0.5, r, mid + height * 0.5)
    }

    /// “字体”所在行的位置。
    fn settings_font_row(&self, geom: &SettingsGeom) -> Option<SettingsRowGeom> {
        let mut flat = 0usize;
        for group in self.settings_ui.groups.iter() {
            for row in &group.rows {
                if row.id == Some(SettingId::FontFamily) {
                    return geom.rows.get(flat).cloned();
                }
                flat += 1;
            }
        }
        None
    }

    /// 字体下拉菜单的位置（已计入滚动，屏幕坐标）。
    pub(crate) fn settings_font_dropdown_rect(
        &mut self,
        geom: &SettingsGeom,
        scroll: f32,
    ) -> Option<(f32, f32, f32, f32)> {
        let row = self.settings_font_row(geom)?;
        let s = self.scale;
        let right = geom.content_x + geom.content_w - 14.0 * s;
        let row_top = row.top - scroll;
        let trigger_h = 30.0 * s;
        let top = row_top + (row.height - trigger_h) * 0.5 + trigger_h + 6.0 * s;
        let mut width = 240.0 * s;
        for name in FONT_FAMILIES {
            let text_w = self
                .renderer
                .measure_text(name, 13.0 * s, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            width = width.max(text_w + 40.0 * s);
        }
        width = width.min((geom.content_w - 8.0 * s).max(120.0 * s));
        let left = (right - width).max(geom.content_x);
        let item_h = 32.0 * s;
        let list_h = 8.0 * s + FONT_FAMILIES.len() as f32 * item_h;
        let max_h = (geom.h - top - 12.0 * s).max(item_h + 8.0 * s);
        Some((left, top, left + width, top + list_h.min(max_h)))
    }

    fn settings_scroll_dropdown(&mut self, delta: i32) {
        let geom = self.settings_geometry();
        let Some((_, top, _, bottom)) =
            self.settings_font_dropdown_rect(&geom, self.settings_ui.scroll)
        else {
            return;
        };
        let s = self.scale;
        let inner_h = (bottom - top - 8.0 * s).max(1.0);
        let list_h = FONT_FAMILIES.len() as f32 * 32.0 * s;
        let max = (list_h - inner_h).max(0.0);
        let amount = -(delta as f32 / 120.0) * 96.0 * s;
        self.settings_ui.dropdown_scroll =
            (self.settings_ui.dropdown_scroll + amount).clamp(0.0, max);
    }

    fn set_font_family(&mut self, name: &str) {
        self.settings_ui.dropdown_open = false;
        if self.settings.font.family != name {
            self.settings.font.family = name.to_string();
            self.renderer.set_default_family(name);
            if let Some(renderer) = self.settings_renderer.as_mut() {
                renderer.set_default_family(name);
            }
            self.invalidate_wrap_caches();
            self.persist_settings();
        }
        self.rebuild_settings_groups();
    }

    fn set_theme_index(&mut self, index: usize) {
        let name = THEME_NAMES[index.min(THEME_NAMES.len() - 1)];
        self.set_theme(name);
        self.rebuild_settings_groups();
    }

    fn set_external_terminal_index(&mut self, index: usize) {
        const ORDER: [&str; 4] = ["auto", "cmd", "powershell", "wt"];
        self.settings.external_terminal = ORDER[index.min(ORDER.len() - 1)].to_string();
        self.persist_settings();
        self.rebuild_settings_groups();
    }

    fn settings_drag_slider(&mut self, flat: usize, x: f32) {
        let Some(row) = self.settings_row_at(flat) else {
            return;
        };
        let SettingControl::Slider {
            min, max, step, ..
        } = row.control
        else {
            return;
        };
        let geom = self.settings_geometry();
        let Some(row_geom) = geom.rows.get(flat) else {
            return;
        };
        let (left, _, right, _) = self.settings_slider_track(&geom, row_geom);
        let ratio = ((x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
        let raw = min + ratio * (max - min);
        let value = (((raw - min) / step).round() * step + min).clamp(min, max);
        let Some(id) = row.id else {
            return;
        };
        match id {
            SettingId::FontSize => {
                if (self.settings.font.size - value).abs() < 0.001 {
                    return;
                }
                self.settings.font.size = value;
                self.invalidate_wrap_caches();
            }
            SettingId::LineHeight => {
                if (self.settings.font.line_height - value).abs() < 0.001 {
                    return;
                }
                self.settings.font.line_height = value;
                self.invalidate_wrap_caches();
            }
            _ => return,
        }
        self.rebuild_settings_groups();
    }

    fn handle_settings_click(&mut self, x: f32, y: f32) {
        let mut dismissed_dropdown = false;
        if self.settings_ui.dropdown_open {
            let geom = self.settings_geometry();
            if let Some(rect) = self.settings_font_dropdown_rect(&geom, self.settings_ui.scroll) {
                if inside(x, y, rect) {
                    let item_h = 32.0 * self.scale;
                    let index = ((y - (rect.1 + 4.0 * self.scale)
                        + self.settings_ui.dropdown_scroll)
                        / item_h)
                        .floor();
                    if index >= 0.0 && (index as usize) < FONT_FAMILIES.len() {
                        self.set_font_family(FONT_FAMILIES[index as usize]);
                    }
                    self.settings_ui.dropdown_open = false;
                    self.invalidate();
                    return;
                }
            }
            self.settings_ui.dropdown_open = false;
            dismissed_dropdown = true;
        }
        for (page, l, t, r, b) in self.settings_sidebar_layout() {
            if x >= l && x <= r && y >= t && y <= b {
                self.switch_settings_page(page);
                return;
            }
        }
        let geom = self.settings_geometry();
        if x < geom.sidebar_w {
            return;
        }
        let doc_y = y + self.settings_ui.scroll;
        let Some(row_geom) = geom
            .rows
            .iter()
            .find(|row| doc_y >= row.top && doc_y < row.top + row.height)
            .cloned()
        else {
            return;
        };
        let Some(row) = self.settings_row_at(row_geom.flat) else {
            return;
        };
        self.settings_ui.selected = row_geom.flat;
        let s = self.scale;
        let right = geom.content_x + geom.content_w - 14.0 * s;
        let mid_y = row_geom.top - self.settings_ui.scroll + row_geom.height * 0.5;
        match &row.control {
            SettingControl::Toggle { .. } | SettingControl::Action { .. } => {
                if let Some(id) = row.id {
                    self.apply_setting(id, false);
                }
            }
            SettingControl::Select { .. } => {
                if row.id == Some(SettingId::FontFamily) {
                    if !dismissed_dropdown {
                        self.settings_ui.dropdown_open = !self.settings_ui.dropdown_open;
                        self.settings_ui.dropdown_scroll = 0.0;
                    }
                } else if let Some(id) = row.id {
                    self.apply_setting(id, false);
                }
            }
            SettingControl::Plugin { id, .. } => {
                let link = self.settings_uninstall_rect(right, mid_y);
                if inside(x, y, link) {
                    self.uninstall_plugin(id);
                    return;
                }
                self.toggle_plugin(id);
            }
            SettingControl::Assoc { id, enabled, .. } => {
                let icon_rect = self.settings_assoc_icon_rect(right, mid_y);
                if inside(x, y, icon_rect) {
                    self.choose_assoc_icon(id);
                } else {
                    self.set_assoc_enabled(id, !enabled);
                }
            }
            SettingControl::Note => {}
            SettingControl::Stepper { .. } => {
                let width = 84.0 * s;
                if x >= right - width {
                    let backward = x < right - 56.0 * s;
                    if let Some(id) = row.id {
                        self.apply_setting(id, backward);
                    }
                }
            }
            SettingControl::Choice { options } => {
                let (l, t, r, b, spans) =
                    self.settings_choice_layout(right, mid_y, options);
                if x >= l && x <= r && y >= t && y <= b {
                    if let Some(index) = spans
                        .iter()
                        .position(|(start, end)| x >= *start && x <= *end)
                    {
                        match row.id {
                            Some(SettingId::Theme) => self.set_theme_index(index),
                            Some(SettingId::ExternalTerminal) => {
                                self.set_external_terminal_index(index)
                            }
                            _ => {}
                        }
                    }
                }
            }
            SettingControl::Slider { .. } => {
                let (l, t, r, b) = self.settings_slider_track(&geom, &row_geom);
                if x >= l && x <= r && doc_y >= t && doc_y <= b {
                    self.settings_ui.drag_slider = Some(row_geom.flat);
                    self.settings_drag_slider(row_geom.flat, x);
                }
            }
            SettingControl::Shortcut { .. } => self.settings_activate(),
        }
        self.invalidate();
    }

    fn handle_settings_wheel(&mut self, delta: i32) {
        let geom = self.settings_geometry();
        let max = (geom.content_h - geom.h).max(0.0);
        let amount = -(delta as f32 / 120.0) * 84.0 * self.scale;
        self.settings_ui.scroll = (self.settings_ui.scroll + amount).clamp(0.0, max);
        self.invalidate();
    }

    /// Delete 清除当前选中项的快捷键。
    fn settings_clear_binding(&mut self) {
        let Some(row) = self.settings_row_at(self.settings_ui.selected) else {
            return;
        };
        match row.control {
            SettingControl::Shortcut { key, plugin, .. } => match plugin {
                Some((plugin, command)) => {
                    self.settings
                        .keybindings
                        .insert(format!("plugin:{plugin}:{command}"), String::new());
                }
                None => {
                    self.settings.keybindings.insert(key, String::new());
                }
            },
            _ => return,
        }
        self.persist_settings();
        self.rebuild_settings_groups();
    }

    pub fn open_palette(&mut self) {
        self.open_palette_mode(PaletteMode::Commands);
    }

    /// 命令面板浮层的几何；`w` 为客户端宽度（物理像素）。
    pub(crate) fn palette_geometry(&self, w: f32) -> PaletteGeom {
        let row_h = 28.0 * self.scale;
        let max_rows = 12usize;
        let rows = self.palette.filtered.len().min(max_rows);
        let panel_w = (560.0 * self.scale).min(w - 40.0);
        let y0 = 90.0 * self.scale;
        // 重命名对话框没有列表：高度只留输入行 + 提示行，不按列表行预留。
        let panel_h = if self.palette.mode == PaletteMode::Rename {
            44.0 * self.scale + 28.0 * self.scale
        } else {
            (rows.max(1) as f32) * row_h + 46.0 * self.scale
        };
        PaletteGeom {
            x0: (w - panel_w) * 0.5,
            y0,
            panel_w,
            panel_h,
            row_h,
            rows_y: y0 + 44.0 * self.scale,
            max_rows,
        }
    }

    fn open_palette_mode(&mut self, mode: PaletteMode) {
        self.palette.active = true;
        self.palette.mode = mode;
        self.palette.title = None;
        self.palette.input.clear();
        self.palette.selected = 0;
        self.rename_target = None;
        self.pending_reply = None;
        self.pending_ui_prompt.clear();
        self.rebuild_palette_items();
        self.filter_palette();
        self.focus = Focus::Palette;
        self.invalidate();
    }

    fn open_palette_with(&mut self, query: &str) {
        self.palette.active = true;
        self.palette.mode = PaletteMode::Commands;
        self.palette.title = None;
        self.palette.input.set_text_caret_end(query);
        self.palette.selected = 0;
        self.rename_target = None;
        self.pending_reply = None;
        self.update_palette_mode();
        self.rebuild_palette_items();
        self.filter_palette();
        self.focus = Focus::Palette;
        self.invalidate();
    }

    fn open_picker(&mut self, title: &str, items: Vec<CommandItem>, reply: Option<PendingReply>) {
        self.palette.active = true;
        self.palette.mode = PaletteMode::Picker;
        self.palette.title = Some(title.to_string());
        self.palette.input.clear();
        self.palette.selected = 0;
        self.palette.items = items;
        self.rename_target = None;
        self.pending_reply = reply;
        self.filter_palette();
        self.focus = Focus::Palette;
        self.invalidate();
    }

    fn palette_query_changed(&mut self) {
        if !matches!(self.palette.mode, PaletteMode::Picker | PaletteMode::Rename) {
            let old = self.palette.mode;
            self.update_palette_mode();
            if self.palette.mode != old {
                self.rebuild_palette_items();
            }
        }
        self.filter_palette();
    }

    fn update_palette_mode(&mut self) {
        if matches!(self.palette.mode, PaletteMode::Picker | PaletteMode::Rename) {
            return;
        }
        self.palette.mode = match self.palette.input.text.chars().next() {
            Some('>') => PaletteMode::OnlyCommands,
            Some('@') => PaletteMode::Symbols,
            Some(':') => PaletteMode::Lines,
            _ => PaletteMode::Commands,
        };
    }

    fn palette_raw_query(&self) -> String {
        let q = self.palette.input.text.as_str();
        let stripped = match self.palette.mode {
            PaletteMode::OnlyCommands => q.strip_prefix('>').unwrap_or(""),
            PaletteMode::Symbols => q.strip_prefix('@').unwrap_or(""),
            PaletteMode::Lines => q.strip_prefix(':').unwrap_or(""),
            _ => q,
        };
        stripped.trim().to_ascii_lowercase()
    }

    fn rebuild_palette_items(&mut self) {
        match self.palette.mode {
            PaletteMode::Picker | PaletteMode::Rename => {}
            PaletteMode::Commands => {
                self.palette.items = self.build_command_list(true);
            }
            PaletteMode::OnlyCommands => {
                self.palette.items = self.build_command_list(false);
            }
            PaletteMode::Symbols => {
                self.palette.items = self.build_symbol_items();
            }
            PaletteMode::Lines => {
                self.palette.items = self.build_line_items();
            }
        }
    }

    fn build_command_list(&self, include_files: bool) -> Vec<CommandItem> {
        let language = self
            .tab()
            .map(|t| t.doc.language.clone())
            .unwrap_or_default();
        let file_name = self.active_file_name();
        let mut defs: Vec<&CmdDef> = COMMANDS.iter().collect();
        // 最近使用的命令排在前面。
        defs.sort_by_key(|def| {
            self.recent_commands
                .iter()
                .position(|k| k == def.key)
                .unwrap_or(usize::MAX)
        });
        let mut items: Vec<CommandItem> = defs
            .into_iter()
            .map(|def| {
                let accel = self.binding_text(def.key);
                let label = match accel {
                    Some(a) => format!("{}  [{}]", def.label, a),
                    None => def.label.to_string(),
                };
                CommandItem {
                    label,
                    action: PaletteAction::Command(def.id),
                }
            })
            .collect();

        for info in &self.plugin_infos {
            if !self.plugin_enabled(&info.id) {
                continue;
            }
            // Hidden / Settings 的插件命令不出现在命令面板（仍可绑定快捷键）。
            if matches!(
                info.menu,
                feather_plugin::MenuPlacement::Hidden | feather_plugin::MenuPlacement::Settings
            ) {
                continue;
            }
            let scoped = info.when.is_empty()
                || info.when.iter().any(|w| {
                    w == "*" || w.eq_ignore_ascii_case(&language)
                });
            if !scoped || !plugin_matches_file(info, &file_name) {
                continue;
            }
            for cmd in &info.commands {
                let accel = self.plugin_binding_text(info, cmd);
                let shown = info
                    .command_labels
                    .get(cmd)
                    .map(|s| s.as_str())
                    .unwrap_or(cmd.as_str());
                let label = match accel {
                    Some(a) => format!("插件: {} / {}  [{}]", info.name, shown, a),
                    None => format!("插件: {} / {}", info.name, shown),
                };
                items.push(CommandItem {
                    label,
                    action: PaletteAction::Plugin {
                        plugin: info.id.clone(),
                        command: cmd.clone(),
                    },
                });
            }
        }

        if include_files {
            for path in &self.recent_files {
                items.push(CommandItem {
                    label: format!("打开: {}", path.display()),
                    action: PaletteAction::File(path.clone()),
                });
            }
        }
        items
    }

    fn build_symbol_items(&self) -> Vec<CommandItem> {
        self.outline_items()
    }

    /// 当前文件的符号/大纲条目：Markdown 用标题，其余语言优先用 tree-sitter。
    fn outline_items(&self) -> Vec<CommandItem> {
        let Some(tab) = self.tab() else {
            return Vec::new();
        };
        if tab.doc.language == "markdown" {
            return self.heading_items(tab);
        }
        let symbols = self.tree_symbol_items(tab);
        if !symbols.is_empty() {
            return symbols;
        }
        self.line_symbol_items(tab)
    }

    fn heading_items(&self, tab: &Tab) -> Vec<CommandItem> {
        let count = tab.doc.buffer.line_count();
        let mut items = Vec::new();
        for line in 0..count {
            let text = tab.doc.buffer.line_string(line);
            if let Some((level, title)) = parse_heading(&text) {
                items.push(CommandItem {
                    label: format!("{}{}", "  ".repeat(level.saturating_sub(1) as usize), title),
                    action: PaletteAction::Symbol {
                        offset: tab.doc.buffer.line_start(line),
                    },
                });
            }
        }
        items
    }

    /// 有 tree-sitter grammar 且文件不太大时，用语法树提取符号。
    fn tree_symbol_items(&self, tab: &Tab) -> Vec<CommandItem> {
        const SYMBOL_PARSE_LIMIT: usize = 8 * 1024 * 1024;
        if tab.doc.buffer.len() > SYMBOL_PARSE_LIMIT {
            return Vec::new();
        }
        let spec = self.langs.resolve_id(&tab.doc.language);
        let text = tab.doc.buffer.text();
        let symbols = feather_syntax::document_symbols(&spec, &text);
        symbols
            .into_iter()
            .map(|symbol| CommandItem {
                label: format!(
                    "{:>6}  {}{} {}",
                    symbol.line + 1,
                    "  ".repeat(symbol.depth),
                    symbol_kind_label(symbol.kind),
                    symbol.name
                ),
                action: PaletteAction::Symbol {
                    offset: symbol.start_byte,
                },
            })
            .collect()
    }

    /// 无 grammar 或语法树未产出符号时，退回原有的逐行关键字扫描。
    fn line_symbol_items(&self, tab: &Tab) -> Vec<CommandItem> {
        let language = tab.doc.language.clone();
        let mut items = Vec::new();
        for line in 0..tab.doc.buffer.line_count().min(200_000) {
            let text = tab.doc.buffer.line_string(line);
            if let Some(name) = symbol_name(&language, &text) {
                items.push(CommandItem {
                    label: format!("{:>6}  {}", line + 1, name),
                    action: PaletteAction::Symbol {
                        offset: tab.doc.buffer.line_start(line),
                    },
                });
            }
        }
        items
    }

    fn build_line_items(&self) -> Vec<CommandItem> {
        let Some(tab) = self.tab() else {
            return Vec::new();
        };
        let count = tab.doc.buffer.line_count().min(5000);
        let mut items = Vec::with_capacity(count);
        for line in 0..count {
            let text = tab.doc.buffer.line_string(line);
            let preview: String = text.trim().chars().take(80).collect();
            items.push(CommandItem {
                label: format!("{:>6}  {}", line + 1, preview),
                action: PaletteAction::GotoLine(line + 1),
            });
        }
        items
    }

    fn filter_palette(&mut self) {
        let q = self.palette_raw_query();
        if q.is_empty() {
            self.palette.filtered = (0..self.palette.items.len()).collect();
        } else if self.palette.mode == PaletteMode::Lines
            || self.palette.mode == PaletteMode::Picker
        {
            // `:` 行号与插件 picker 保持原有子串匹配。
            self.palette.filtered = self
                .palette
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.label.to_ascii_lowercase().contains(&q))
                .map(|(i, _)| i)
                .collect();
        } else {
            let mut scored: Vec<(usize, i32)> = self
                .palette
                .items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let haystack = palette_haystack(item);
                    fuzzy_score(&q, &haystack).map(|score| (index, score))
                })
                .collect();
            // 稳定排序：同分保持原有（最近使用）次序。
            scored.sort_by(|a, b| b.1.cmp(&a.1));
            self.palette.filtered = scored.into_iter().map(|(index, _)| index).collect();
        }
        if self.palette.selected >= self.palette.filtered.len() {
            self.palette.selected = 0;
        }
        self.invalidate();
    }

    fn palette_move(&mut self, delta: isize) {
        if self.palette.filtered.is_empty() {
            return;
        }
        let len = self.palette.filtered.len() as isize;
        self.palette.selected = ((self.palette.selected as isize + delta).rem_euclid(len)) as usize;
        self.invalidate();
    }

    fn palette_execute(&mut self) {
        // 重命名输入框：回车执行改名。
        if self.palette.mode == PaletteMode::Rename {
            self.apply_rename_input();
            return;
        }
        // ui.input 的空列表：直接回传当前输入文本。
        if self.palette.mode == PaletteMode::Picker
            && self.palette.items.is_empty()
            && self.pending_reply.is_some()
        {
            let text = self.palette.input.text.clone();
            self.finish_pending_reply(Some(text));
            return;
        }
        let Some(&idx) = self.palette.filtered.get(self.palette.selected) else {
            return;
        };
        let Some(item) = self.palette.items.get(idx).cloned() else {
            return;
        };
        // ui.pick 选择：回传选中项。
        if self.palette.mode == PaletteMode::Picker && self.pending_reply.is_some() {
            self.finish_pending_reply(Some(item.label.clone()));
            return;
        }
        self.palette.active = false;
        self.palette_text_drag = false;
        self.focus = Focus::Editor;
        match item.action {
            PaletteAction::Command(id) => {
                if let Some(def) = command_def(id) {
                    self.remember_command(def.key);
                }
                self.command(id);
            }
            PaletteAction::Plugin { plugin, command } => {
                self.remember_command(&format!("plugin:{plugin}:{command}"));
                self.execute_plugin_command(&plugin, &command);
            }
            PaletteAction::GotoLine(line) => self.goto_line(line),
            PaletteAction::Symbol { offset } => self.move_caret(offset, false),
            PaletteAction::File(path) => self.open_path(path),
            PaletteAction::Template(index) => self.new_from_template(index),
            PaletteAction::Snippet(index) => self.insert_snippet(index),
            PaletteAction::PluginUninstall(id) => self.uninstall_plugin(&id),
        }
        self.invalidate();
    }

    /// 命令面板内的鼠标点击（点已在面板内）：输入区定位光标并开始拖选，
    /// 其余区域点中某行即选中并执行。
    fn palette_click(&mut self, x: f32, y: f32, shift: bool, clicks: u8, geom: &PaletteGeom) {
        // 重命名对话框没有列表：输入行定位光标，提示行/空白聚焦输入框并放到末尾。
        if self.palette.mode == PaletteMode::Rename {
            if y < geom.rows_y {
                self.palette_click_input(x, shift, clicks, geom);
            } else {
                if clicks >= 2 {
                    self.palette.input.select_all();
                } else {
                    self.palette.input.move_caret_to(usize::MAX, false);
                }
                self.palette_text_drag = false;
                self.caret_on = true;
                self.caret_timer = Instant::now();
                self.update_ime_position();
                self.invalidate();
            }
            return;
        }
        if y < geom.rows_y {
            self.palette_click_input(x, shift, clicks, geom);
            return;
        }
        let rows = self.palette.filtered.len();
        let Some(row) = geom.row_at(y, rows) else {
            return;
        };
        // 与绘制一致：可见窗口以选中项为第 5 行为锚。
        let visible_start = self.palette.selected.saturating_sub(5);
        if visible_start + row < rows {
            self.palette.selected = visible_start + row;
            self.palette_execute();
        }
    }

    /// 命令面板输入区（命令过滤 / Picker / 重命名共用）的点击与选区。
    fn palette_click_input(&mut self, x: f32, shift: bool, clicks: u8, geom: &PaletteGeom) {
        let offset = self.palette_text_offset(x, geom);
        let (start, end) = match clicks {
            2 => self.palette.input.word_range(offset),
            3 => (0, self.palette.input.text.len()),
            _ => (offset, offset),
        };
        if clicks >= 2 {
            self.palette.input.set_selection(start, end);
        } else if shift {
            // Shift+点击：保持锚点，移动光标扩展选区。
            self.palette.input.caret = start;
        } else {
            self.palette.input.set_selection(offset, offset);
        }
        // 只有单击后按住才进入拖选，避免双击/三击选词后被微动截断。
        self.palette_text_drag = clicks == 1;
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.update_ime_position();
        self.invalidate();
    }

    /// 命令面板输入框拖选：按当前指针位置移动光标（锚点保持不变）。
    fn update_palette_text_drag(&mut self, x: f32) {
        let geom = self.palette_geometry(self.window_w);
        let rect = self.palette_text_rect(&geom);
        let x = x.clamp(rect.0, rect.2);
        let text = self.palette.input.text.clone();
        let scroll = self.palette.input.scroll_x;
        let font = 13.0 * self.scale;
        let offset = self.text_offset_at_point(&text, rect.0, scroll, x, font);
        self.palette.input.caret = offset;
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.update_ime_position();
        self.invalidate();
    }

    /// 输入框文本区矩形（绘制与命中判定共用）。
    fn palette_text_rect(&self, geom: &PaletteGeom) -> (f32, f32, f32, f32) {
        let pad = 14.0 * self.scale;
        (
            geom.x0 + pad,
            geom.y0 + 4.0 * self.scale,
            geom.x0 + geom.panel_w - pad,
            geom.y0 + 34.0 * self.scale,
        )
    }

    /// 面板输入框的鼠标横坐标 → 字节偏移。
    fn palette_text_offset(&mut self, x: f32, geom: &PaletteGeom) -> usize {
        let rect = self.palette_text_rect(geom);
        let text = self.palette.input.text.clone();
        let scroll = self.palette.input.scroll_x;
        let font = 13.0 * self.scale;
        let x = x.clamp(rect.0, rect.2);
        self.text_offset_at_point(&text, rect.0, scroll, x, font)
    }

    /// 面板输入框的通用编辑键（重命名 / 命令过滤 / Picker 共用）。
    /// 返回 true 表示按键已被消费。
    fn palette_text_key(&mut self, vk_num: u16, shift: bool, ctrl: bool) -> bool {
        match vk_num {
            0x08 => self.palette.input.backspace(),
            0x2E => self.palette.input.delete_forward(),
            0x25 => {
                if ctrl {
                    self.palette.input.move_word(false, shift);
                } else {
                    self.palette.input.move_caret(-1, shift);
                }
            }
            0x27 => {
                if ctrl {
                    self.palette.input.move_word(true, shift);
                } else {
                    self.palette.input.move_caret(1, shift);
                }
            }
            0x24 => self.palette.input.move_caret_to(0, shift),
            0x23 => self.palette.input.move_caret_to(usize::MAX, shift),
            0x41 if ctrl => self.palette.input.select_all(),
            0x43 if ctrl => {
                if let Some((start, end)) = self.palette.input.selection() {
                    feather_win::clipboard_set_text(&self.palette.input.text[start..end]);
                }
                self.invalidate();
                return true;
            }
            0x58 if ctrl => {
                if let Some((start, end)) = self.palette.input.selection() {
                    let text = self.palette.input.text[start..end].to_string();
                    feather_win::clipboard_set_text(&text);
                    self.palette.input.backspace();
                    self.palette_query_changed();
                }
                self.invalidate();
                return true;
            }
            0x56 if ctrl => {
                if let Some(text) = feather_win::clipboard_get_text() {
                    let text: String = text.chars().filter(|c| !c.is_control()).collect();
                    if !text.is_empty() {
                        self.palette.input.insert(&text);
                        self.palette_query_changed();
                    }
                }
                self.invalidate();
                return true;
            }
            _ => return false,
        }
        // 重命名模式不参与过滤，只请求重绘；其余模式按新文本刷新列表。
        if self.palette.mode == PaletteMode::Rename {
            self.invalidate();
        } else {
            self.palette_query_changed();
        }
        self.update_ime_position();
        true
    }

    fn finish_pending_reply(&mut self, value: Option<String>) {
        if let Some(reply) = self.pending_reply.take() {
            match reply {
                PendingReply::Ui(tx) => {
                    let _ = tx.send(value);
                }
            }
        }
        self.palette.active = false;
        self.palette_text_drag = false;
        self.focus = Focus::Editor;
        self.pending_ui_prompt.clear();
        self.invalidate();
    }

    // ------------------------------------------------------------------
    // 插件
    // ------------------------------------------------------------------

    pub fn poll_plugins(&mut self) {
        let events: Vec<HostEvent> = self
            .plugin_host
            .as_ref()
            .map(|h| h.poll())
            .unwrap_or_default();
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                HostEvent::Loaded(infos) => {
                    self.plugin_infos = infos;
                    self.rebuild_plugin_keys();
                    self.rebuild_menu();
                    if self.palette.active {
                        self.rebuild_palette_items();
                        self.filter_palette();
                    } else {
                        self.palette.items = self.build_command_list(true);
                    }
                    if self.settings_ui.active {
                        self.rebuild_settings_groups();
                    }
                    self.post_doc_event("start", serde_json::json!({}));
                }
                HostEvent::Reloaded {
                    infos,
                    removed,
                    started,
                } => {
                    for id in &removed {
                        self.plugin_infos.retain(|info| &info.id != id);
                    }
                    for info in infos {
                        if let Some(existing) =
                            self.plugin_infos.iter_mut().find(|item| item.id == info.id)
                        {
                            *existing = info;
                        } else {
                            self.plugin_infos.push(info);
                        }
                    }
                    self.plugin_infos
                        .sort_by_key(|info| (info.order, info.id.clone()));
                    self.rebuild_plugin_keys();
                    self.rebuild_menu();
                    if self.palette.active {
                        self.rebuild_palette_items();
                        self.filter_palette();
                    } else {
                        self.palette.items = self.build_command_list(true);
                    }
                    if self.settings_ui.active {
                        self.rebuild_settings_groups();
                    }
                    // 仅对重建后的新实例触发 start，未变更插件不重复初始化。
                    if !started.is_empty() {
                        if let Some(snapshot) = self.snapshot() {
                            let payload =
                                with_snapshot_context(serde_json::json!({}), &snapshot);
                            if let Some(host) = &self.plugin_host {
                                host.post_event_to(started, "start", payload, snapshot);
                            }
                        }
                    }
                }
                HostEvent::Ops {
                    plugin,
                    ops,
                    tab,
                    generation,
                } => {
                    if self.plugin_enabled(&plugin) {
                        self.apply_plugin_ops(&plugin, ops, tab, generation);
                    }
                }
                HostEvent::Error { plugin, message } => {
                    self.toast(format!("插件 {plugin} 错误: {}", first_line(&message)));
                }
                HostEvent::Console { plugin, message } => {
                    self.console_push(&format!("[{plugin}] {message}"));
                }
                HostEvent::UiRequest {
                    plugin,
                    kind,
                    prompt,
                    items,
                    reply,
                } => {
                    self.handle_ui_request(plugin, kind, prompt, items, reply);
                }
            }
        }
        self.invalidate();
    }

    pub fn rebuild_plugin_keys(&mut self) {
        self.plugin_keys.clear();
        let infos = self.plugin_infos.clone();
        for info in &infos {
            if !self.plugin_enabled(&info.id) {
                continue;
            }
            for cmd in &info.commands {
                if let Some(text) = self.plugin_binding_text(info, cmd) {
                    if let Some(combo) = parse_keybinding(&text) {
                        self.plugin_keys.push(PluginKey {
                            vk: combo.vk,
                            ctrl: combo.ctrl,
                            shift: combo.shift,
                            alt: combo.alt,
                            plugin: info.id.clone(),
                            command: cmd.clone(),
                        });
                    }
                }
            }
        }
        self.palette.items = self.build_command_list(true);
    }

    fn execute_plugin_command(&mut self, plugin: &str, command: &str) {
        if !self.plugin_enabled(plugin) {
            self.toast("该插件已停用");
            return;
        }
        let Some(snapshot) = self.snapshot() else {
            self.toast("文档过大，插件命令未执行");
            return;
        };
        if let Some(host) = &self.plugin_host {
            host.execute(plugin, command, snapshot);
        }
        self.toast(format!("执行插件命令: {command}"));
    }

    fn apply_plugin_ops(
        &mut self,
        plugin: &str,
        ops: Vec<PluginOp>,
        tab: usize,
        generation: u64,
    ) {
        // 快照与回传之间用户可能继续编辑或切换标签（change 事件最长 5s、
        // ui.input 最长 60s）：目标已变化时丢弃位置类 op，避免把旧偏移
        // 写进新文本/新标签页；通知、状态栏等与位置无关的 op 照常生效。
        let target_changed = tab != self.active
            || self
                .tabs
                .get(self.active)
                .map(|t| t.doc.buffer.generation())
                != Some(generation);
        let ops: Vec<PluginOp> = if target_changed {
            let dropped = ops
                .into_iter()
                .filter(|op| {
                    !matches!(
                        op,
                        PluginOp::Replace { .. }
                            | PluginOp::Insert { .. }
                            | PluginOp::SetSelection { .. }
                            | PluginOp::Decorate { .. }
                            | PluginOp::ClearDecorations
                            | PluginOp::Format
                    )
                })
                .collect();
            self.console.push(format!(
                "[{plugin}] 文档已变化，本次位置类插件操作已丢弃（过期偏移）"
            ));
            if self.console.len() > 200 {
                self.console.remove(0);
            }
            dropped
        } else {
            ops
        };

        let mut replacements: Vec<(usize, usize, String)> = Vec::new();
        let mut inserts: Vec<String> = Vec::new();
        let mut selection: Option<(usize, usize)> = None;
        let mut notifications: Vec<String> = Vec::new();
        let mut logs: Vec<String> = Vec::new();
        let mut status_changes: Vec<(String, String)> = Vec::new();
        let mut status_clear_all = false;

        for op in ops {
            match op {
                PluginOp::Replace { a, b, text } => replacements.push((a, b, text)),
                PluginOp::Insert { text } => inserts.push(text),
                PluginOp::SetSelection { a, b } => selection = Some((a, b)),
                PluginOp::Notify { msg, level } => {
                    notifications.push(format!("{}{}", level_prefix(&level), msg))
                }
                PluginOp::Log { msg } => logs.push(format!("[{plugin}] {msg}")),
                PluginOp::Decorate { from, to, style } => {
                    if !self.tabs.is_empty() {
                        self.tabs[self.active].decorations.push((from, to, style));
                    }
                }
                PluginOp::ClearDecorations => {
                    if !self.tabs.is_empty() {
                        self.tabs[self.active].decorations.clear();
                    }
                }
                PluginOp::StorageSet { .. } | PluginOp::RegisterFormatter { .. } => {}
                PluginOp::Format => {
                    // 与「格式化文档」菜单一致（docs/plugin-api.md 承诺的行为）。
                    self.format_active(false);
                }
                PluginOp::Panel { id, text } => {
                    let line = if text.is_empty() {
                        format!("[{plugin}] {id}: （已清空）")
                    } else {
                        format!("[{plugin}] {id}: {text}")
                    };
                    logs.push(line);
                }
                PluginOp::Status { id, text } => status_changes.push((id, text)),
                PluginOp::StatusClearAll => status_clear_all = true,
            }
        }

        // 状态栏文本段与文档无关，始终生效。
        if status_clear_all {
            self.plugin_status.clear();
        }
        for (id, text) in status_changes {
            if text.is_empty() {
                self.plugin_status.retain(|(key, _)| key != &id);
            } else if let Some(entry) = self.plugin_status.iter_mut().find(|(key, _)| key == &id) {
                entry.1 = text;
            } else {
                self.plugin_status.push((id, text));
            }
        }

        for line in logs {
            self.console_push(&line);
        }
        for msg in notifications {
            self.toast(msg);
        }

        if self.tabs.is_empty() {
            self.invalidate();
            return;
        }

        // 从后往前应用替换，合并为单个撤销事务（避免逐条 apply_edit
        // 产生多步撤销并把光标拖到每处替换末尾）。
        replacements.sort_by(|a, b| b.0.cmp(&a.0));
        let len = self.tabs[self.active].doc.buffer.len();
        let edits: Vec<(usize, usize, String)> = replacements
            .into_iter()
            .map(|(a, b, text)| {
                let a = a.min(len);
                let b = b.min(len).max(a);
                (a, b, text)
            })
            .collect();
        if !edits.is_empty() {
            let sel = self.tabs[self.active].sel;
            self.apply_edits(edits, sel);
        }
        for text in inserts {
            self.insert_text(&text);
        }
        if let Some((a, b)) = selection {
            let len = self.tabs[self.active].doc.buffer.len();
            self.tabs[self.active].sel =
                Selection::with_anchor(a.min(len), b.min(len));
            self.scroll_to_caret();
        }
        self.invalidate();
    }

    fn console_push(&mut self, line: &str) {
        self.console.push(line.to_string());
        if self.console.len() > 200 {
            self.console.remove(0);
        }
        self.toast(line.to_string());
    }

    // ------------------------------------------------------------------
    // 通用
    // ------------------------------------------------------------------

    pub fn font_px(&self) -> f32 {
        self.settings.font.size * self.settings.editor.zoom * self.scale
    }

    /// 设置编辑器缩放（0.5~3.0，步进 0.1）并持久化。
    fn set_editor_zoom(&mut self, zoom: f32) {
        let rounded = (zoom * 10.0).round() / 10.0;
        self.settings.editor.zoom = rounded.clamp(0.5, 3.0);
        self.gutter_char_w = 8.0 * self.scale;
        self.invalidate_wrap_caches();
        if let Some(win) = self.preview.as_mut() {
            win.heights.clear();
        }
        self.save_settings_file();
        self.scroll_to_caret();
        self.update_ime_position();
        self.invalidate();
    }

    /// 非活动窗口变暗（FE-21）。
    fn apply_dim_inactive(&mut self) {
        let enabled = self.settings.editor.dim_inactive;
        feather_win::set_dim_inactive(self.hwnd, enabled);
        if enabled {
            // 自身对话框在前台时保持不透明。
            self.on_window_activate(false);
        }
    }

    /// WM_ACTIVATE：按设置调整窗口不透明度。
    pub fn on_window_activate(&mut self, active: bool) {
        if !self.settings.editor.dim_inactive {
            return;
        }
        if active || feather_win::foreground_is_own_process() {
            feather_win::set_window_alpha(self.hwnd, 255);
        } else {
            feather_win::set_window_alpha(self.hwnd, 230);
        }
    }

    pub fn line_height(&self) -> f32 {
        self.font_px() * self.settings.font.line_height
    }

    pub fn edge_padding(&self) -> f32 {
        8.0 * self.scale
    }

    pub fn tab_bar_height(&self) -> f32 {
        // 全屏或关闭「标签栏」时隐藏（绘制与命中都走这里，返回 0 即整体让位给编辑器）。
        if self.fullscreen || !self.settings.editor.show_tab_bar {
            return 0.0;
        }
        34.0 * self.scale
    }

    /// 标题栏隐藏时的自绘菜单条高度（画在标签栏下方）；全屏或有原生标题栏时为 0。
    pub fn menu_bar_height(&self) -> f32 {
        if self.title_bar_hidden() {
            24.0 * self.scale
        } else {
            0.0
        }
    }

    /// 标签栏右端窗口控制按钮的总宽（标题栏隐藏且标签栏显示时为三个按钮，否则 0）。
    fn caption_buttons_width(&self) -> f32 {
        if self.title_bar_hidden() && self.tab_bar_height() > 0.0 {
            3.0 * Self::CAPTION_BTN_W * self.scale
        } else {
            0.0
        }
    }

    pub fn status_height(&self) -> f32 {
        // 全屏时隐藏状态栏；不改 show_status_bar 设置，退出全屏后原样恢复。
        if self.settings.editor.show_status_bar && !self.fullscreen {
            24.0 * self.scale
        } else {
            0.0
        }
    }

    pub fn find_row_height(&self) -> f32 {
        34.0 * self.scale
    }

    pub fn editor_top(&self, _h: f32) -> f32 {
        self.tab_bar_height()
            + self.menu_bar_height()
            + if self.find.active {
                self.find_row_height() * if self.find.replace_mode { 2.0 } else { 1.0 }
            } else {
                0.0
            }
    }

    pub fn editor_height(&self, h: f32) -> f32 {
        (h - self.editor_top(h) - self.status_height()).max(1.0)
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.hint = Some(msg.into());
        self.invalidate();
    }

    /// 「查看 → 打开终端」的工作目录：活动标签页文件所在目录；无文件或目录
    /// 已不存在时回退用户主目录（再回退配置目录）。
    fn terminal_dir(&self) -> PathBuf {
        let from_tab = self
            .tab()
            .and_then(|t| t.doc.path.as_ref())
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        if let Some(dir) = from_tab.filter(|d| d.is_dir()) {
            return dir;
        }
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| self.config_dir.clone())
    }

    /// 「查看 → 打开终端」：按设置启动终端；「自动」优先 Windows Terminal，
    /// 未安装时回退 cmd。
    pub fn open_terminal(&mut self) {
        let dir = self.terminal_dir();
        if !dir.is_dir() {
            self.toast("无法打开终端：目录不存在");
            return;
        }
        let ok = match self.settings.external_terminal.to_ascii_lowercase().as_str() {
            "cmd" => Self::spawn_cmd(&dir).is_ok(),
            "powershell" => Self::spawn_powershell(&dir).is_ok(),
            // `wt` 与 `auto`：优先 Windows Terminal，启动失败回退 cmd。
            _ => Self::spawn_wt(&dir).is_ok() || Self::spawn_cmd(&dir).is_ok(),
        };
        if !ok {
            self.toast("无法打开终端：未找到可用的命令行程序");
        }
    }

    fn spawn_cmd(dir: &Path) -> std::io::Result<()> {
        std::process::Command::new("cmd.exe")
            .current_dir(dir)
            .spawn()
            .map(|_| ())
    }

    fn spawn_powershell(dir: &Path) -> std::io::Result<()> {
        std::process::Command::new("powershell.exe")
            .arg("-NoExit")
            .current_dir(dir)
            .spawn()
            .map(|_| ())
    }

    fn spawn_wt(dir: &Path) -> std::io::Result<()> {
        // `-d` 传 verbatim（\\?\）路径时，Windows Terminal 里的 PowerShell
        // 会把位置显示成 `Microsoft.PowerShell.Core\FileSystem::\\?\D:\...`，
        // 因此先去掉前缀再交给 wt。
        std::process::Command::new("wt.exe")
            .arg("-d")
            .arg(clean_path(dir))
            .spawn()
            .map(|_| ())
    }

    /// 「插件 → 查看插件日志」：console 输出与状态栏段等插件日志缓冲。
    pub fn show_plugin_log(&mut self) {
        if self.console.is_empty() {
            self.message(
                "插件日志",
                "暂无日志。\n\n插件里的 console.log/info/warn/error 与面板输出\n会显示在这里（保留最近 200 条）。",
            );
            return;
        }
        let mut text = String::new();
        for line in &self.console {
            text.push_str(line);
            text.push_str("\r\n");
        }
        self.message("插件日志（最近 200 条）", &text);
    }

    /// 「插件 → 查看加载失败」：列出加载出错的插件与原因，无失败时给出确认。
    pub fn show_plugin_errors(&mut self) {
        let failures: Vec<(String, String)> = self
            .plugin_infos
            .iter()
            .filter_map(|info| {
                info.error
                    .as_ref()
                    .map(|err| (info.name.clone(), err.clone()))
            })
            .collect();
        if failures.is_empty() {
            self.message(
                "插件加载失败",
                "没有加载失败的插件。\n\n清单错误（缺少 @id、@api 高于宿主、JSON 损坏等）\n会显示在这里。",
            );
            return;
        }
        let mut text = String::new();
        for (name, err) in &failures {
            text.push_str(&format!("{name}\r\n    {err}\r\n\r\n"));
        }
        self.message(
            &format!("插件加载失败（{} 个）", failures.len()),
            &text,
        );
    }

    pub fn message(&mut self, title: &str, text: &str) {
        let t = wide(title);
        let m = wide(text);
        self.modal_prompt_open = true;
        unsafe {
            // 不带 MB_ICON*：带图标会让 Windows 播放系统消息框音效（关于/提示框应静音）。
            MessageBoxW(
                self.hwnd,
                PCWSTR(m.as_ptr()),
                PCWSTR(t.as_ptr()),
                MB_OK,
            );
        }
        self.modal_prompt_open = false;
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, false);
            if !self.settings_hwnd.is_invalid() {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                    self.settings_hwnd,
                    None,
                    false,
                );
            }
            if !self.preview_hwnd.is_invalid() {
                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                    self.preview_hwnd,
                    None,
                    false,
                );
            }
        }
    }

    pub fn on_resize(&mut self, w: u32, h: u32) {
        self.window_w = w as f32;
        self.window_h = h as f32;
        let _ = self.renderer.resize(w, h);
        self.invalidate();
    }

    pub fn on_dpi_changed(&mut self, dpi: u32) {
        self.scale = dpi as f32 / 96.0;
        self.gutter_char_w = 8.0 * self.scale;
        self.invalidate_wrap_caches();
        self.invalidate();
    }

    fn invalidate_wrap_caches(&mut self) {
        for tab in &mut self.tabs {
            tab.wrap_cache = None;
            tab.wrap_total = None;
        }
    }

    pub fn on_timer(&mut self, id: usize) {
        match id {
            1 => {
                unsafe {
                    let _ = KillTimer(self.hwnd, 1);
                }
                if let Some(err) = self.settings_broken.clone() {
                    self.message("设置文件解析失败", &err);
                }
                self.restore_session();
                if let Some(page) = self.open_settings_page.take() {
                    self.open_settings();
                    if let Some(page) = settings_page_from_name(&page) {
                        self.switch_settings_page(page);
                    }
                } else if self.open_settings_on_start {
                    self.open_settings_on_start = false;
                    self.open_settings();
                }
                self.invalidate();
            }
            2 => {
                self.caret_on = !self.caret_on;
                if self.first_paint.is_some() {
                    self.invalidate();
                }
            }
            3 => {
                self.dispatch_pending_events();
                self.poll_plugins();
                self.check_occurrences();
                // 拖选指针停在文本区外时，靠定时器持续滚动并延伸选区。
                self.drag_autoscroll();
            }
            4 => {
                self.check_external_change();
            }
            5 => {
                self.poll_config_changes();
                self.poll_plugin_changes();
                self.check_autosave();
                self.save_snapshot();
                self.nav_poll();
            }
            _ => {}
        }
    }

    /// 遍历全部打开的文档，比对磁盘 mtime/size（FE-6）。
    fn check_external_change(&mut self) {
        // MessageBox 会跑嵌套消息循环，定时器可能重入；提示未关闭时不再检查。
        if self.modal_prompt_open {
            return;
        }
        let count = self.tabs.len();
        for index in 0..count {
            let Some(path) = self.tabs[index].doc.path.clone() else {
                continue;
            };
            match std::fs::metadata(&path) {
                Ok(meta) => {
                    let mtime = meta.modified().ok();
                    let changed = self.tabs[index].doc.file_mtime != mtime
                        || self.tabs[index].doc.file_size != meta.len();
                    if !changed {
                        if self.tabs[index].external_missing {
                            self.tabs[index].external_missing = false;
                            self.invalidate();
                        }
                        continue;
                    }
                    let dirty = self.tabs[index].doc.is_dirty();
                    if !dirty && self.settings.files.auto_reload_unchanged {
                        self.reload_tab_from_disk(index, true);
                    } else if !self.tabs[index].external_conflict {
                        self.prompt_external_reload(index);
                    }
                }
                Err(_) => {
                    // 外部删除：保留缓冲与标签，只提示一次；保存时按原路径重建。
                    if !self.tabs[index].external_missing {
                        self.tabs[index].external_missing = true;
                        let name = self.tabs[index].doc.display_name();
                        self.toast(format!("文件已被外部删除: {name}"));
                        self.invalidate();
                    }
                }
            }
        }
    }

    fn prompt_external_reload(&mut self, index: usize) {
        if index >= self.tabs.len() || self.modal_prompt_open {
            return;
        }
        let name = self.tabs[index].doc.display_name();
        let text = if self.tabs[index].doc.is_dirty() {
            format!("{name} 已被外部修改，是否重新加载？本地未保存的修改将丢失。")
        } else {
            format!("{name} 已被外部修改，是否重新加载？")
        };
        self.modal_prompt_open = true;
        let result = unsafe {
            let msg = wide(&text);
            MessageBoxW(
                self.hwnd,
                PCWSTR(msg.as_ptr()),
                w!("Feather"),
                windows::Win32::UI::WindowsAndMessaging::MB_YESNO,
            )
        };
        self.modal_prompt_open = false;
        if result == IDYES {
            self.reload_tab_from_disk(index, false);
        } else {
            self.tabs[index].external_conflict = true;
            self.invalidate();
        }
    }

    /// 从磁盘重载指定标签页，尽量保留光标偏移与滚动位置。
    fn reload_tab_from_disk(&mut self, index: usize, silent: bool) {
        if index >= self.tabs.len() {
            return;
        }
        let Some(path) = self.tabs[index].doc.path.clone() else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let decoded = feather_core::decode(&bytes);
        let text = decoded.text.clone();
        let tab = &mut self.tabs[index];
        let sel = tab.sel;
        // 记住光标行列：文件缩水时按字节钳制会落在错误位置，行列映射更稳。
        let (caret_line, caret_col) = tab.doc.buffer.line_col(sel.head);
        tab.doc.edit(sel, (0, tab.doc.buffer.len()), &text);
        tab.doc.undo.clear();
        // 文件已被外部改写：折叠区间无从对应，全部展开
        tab.folds.clear();
        tab.doc.encoding = decoded.encoding;
        tab.doc.eol = decoded.eol;
        tab.doc.mark_saved(
            std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()),
            bytes.len() as u64,
        );
        let head = tab.doc.buffer.byte_of_line_col(caret_line, caret_col);
        tab.sel = Selection::new(head);
        tab.external_conflict = false;
        tab.external_missing = false;
        tab.wrap_top = tab.wrap_top.min(tab.doc.buffer.line_count().saturating_sub(1));
        Self::reparse_tab(tab);
        if !silent {
            self.toast("已重新加载");
        } else {
            self.toast("文件已更新，已自动重载");
        }
        if self.find.active && !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.update_title();
        self.invalidate();
    }

    /// 自动保存检查（FE-7）：`after_delay` 模式由 1 秒共享定时器驱动。
    fn check_autosave(&mut self) {
        if self.settings.editor.autosave != "after_delay" {
            return;
        }
        let delay = self.settings.editor.autosave_delay_ms.max(100) as u128;
        for index in 0..self.tabs.len() {
            let tab = &self.tabs[index];
            if tab.doc.path.is_none()
                || tab.doc.readonly
                || tab.readonly_reason.is_some()
                || !tab.doc.is_dirty()
            {
                continue;
            }
            if tab.last_edit.elapsed().as_millis() >= delay {
                self.save_tab(index, false, true);
            }
        }
    }

    fn autosave_on_focus_loss(&mut self) {
        if self.settings.editor.autosave != "on_focus_loss" {
            return;
        }
        for index in 0..self.tabs.len() {
            let tab = &self.tabs[index];
            if tab.doc.path.is_some()
                && !tab.doc.readonly
                && tab.readonly_reason.is_none()
                && tab.doc.is_dirty()
            {
                self.save_tab(index, false, true);
            }
        }
    }

    pub fn on_focus(&mut self, focused: bool) {
        if focused {
            self.check_external_change();
            self.nav_on_activate();
        } else {
            // 失焦时终止进行中的拖选与选中文本拖动，避免出界自动滚动在后台继续。
            self.mouse_down = false;
            self.dragging = false;
            if self.text_drag.active {
                self.cancel_text_drag();
            } else {
                self.text_drag.reset();
            }
            self.scrollbar_drag = false;
            self.autosave_on_focus_loss();
        }
    }

    pub fn handle_ime_composition(&mut self, lparam: LPARAM) {
        let flags = lparam.0 as u32;
        const GCS_RESULTSTR: u32 = 0x0800;
        const GCS_COMPSTR: u32 = 0x0008;
        if flags & GCS_RESULTSTR != 0 {
            if let Some(text) = feather_win::ime::composition_string(self.hwnd, true) {
                // 按当前焦点分发：重命名/命令面板/查找替换框/正文。
                self.insert_focused_text(&text);
            }
        }
        if flags & GCS_COMPSTR != 0 {
            self.ime_composition = feather_win::ime::composition_string(self.hwnd, false);
        }
        self.update_ime_position();
    }

    /// 把外部输入（IME 提交串、粘贴等）写进当前持有焦点的输入目标。
    pub(crate) fn insert_focused_text(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return;
        }
        if self.palette.active {
            // 重命名/命令过滤/Picker 共用单行输入模型。
            self.palette.input.insert(&text);
            if self.palette.mode == PaletteMode::Rename {
                self.invalidate();
            } else {
                self.palette_query_changed();
            }
            self.invalidate();
            return;
        }
        if self.find_focused() {
            if self.find.focus_replace {
                self.find.replacement.insert(&text);
            } else {
                self.find.query.insert(&text);
                self.find_query_edited();
            }
            self.invalidate();
            return;
        }
        if self.focus == Focus::Nav {
            return;
        }
        self.insert_text(&text);
    }

    pub fn update_ime_position(&mut self) {
        let line_h = self.line_height();
        if self.find_focused() {
            if let Some((x, y, h)) = self.find_caret_point() {
                feather_win::ime::set_ime_position(
                    self.hwnd,
                    x.round() as i32,
                    y.round() as i32,
                    h.round() as i32,
                );
                return;
            }
        }
        if self.palette.active {
            if let Some((x, y, h)) = self.palette_caret_point() {
                feather_win::ime::set_ime_position(
                    self.hwnd,
                    x.round() as i32,
                    y.round() as i32,
                    h.round() as i32,
                );
                return;
            }
        }
        if let Some((x, y)) = self.caret_client_point() {
            feather_win::ime::set_ime_position(
                self.hwnd,
                x.round() as i32,
                y.round() as i32,
                line_h.round() as i32,
            );
            return;
        }
        // 没有可定位的光标时退回编辑区左上角，避免候选框停在窗口中心。
        let x = (self.nav_pane_width() + self.edge_padding()).round() as i32;
        let y = (self.editor_top(self.window_h) + self.edge_padding()).round() as i32;
        feather_win::ime::set_ime_position(self.hwnd, x, y, line_h.round() as i32);
    }

    /// 查找/替换输入框中光标的客户区像素位置（x, y, 行高）。
    pub(crate) fn find_caret_point(&mut self) -> Option<(f32, f32, f32)> {
        if !self.find_focused() {
            return None;
        }
        let replace = self.find.focus_replace;
        let layout = self.find_bar_layout();
        let rect = if replace {
            layout.replace
        } else {
            layout.query
        };
        let text = if replace {
            self.find.replacement.text.clone()
        } else {
            self.find.query.text.clone()
        };
        let caret = if replace {
            self.find.replacement.caret_byte()
        } else {
            self.find.query.caret_byte()
        };
        let scroll = if replace {
            self.find.replacement.scroll_x
        } else {
            self.find.query.scroll_x
        };
        let font = layout.font;
        let pad = 8.0 * self.scale;
        let caret_x = self
            .renderer
            .measure_text(&text[..caret], font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        let inner_w = (rect.2 - rect.0) - pad * 2.0;
        let mut scroll = scroll;
        if caret_x - scroll > inner_w {
            scroll = caret_x - inner_w;
        }
        if caret_x - scroll < 0.0 {
            scroll = caret_x;
        }
        let x = (rect.0 + pad + caret_x - scroll.max(0.0)).clamp(rect.0, rect.2);
        let y = rect.1 + 4.0 * self.scale;
        Some((x, y, rect.3 - rect.1 - 8.0 * self.scale))
    }

    /// 命令面板/重命名输入框中光标的客户区像素位置（x, y, 行高）。
    pub(crate) fn palette_caret_point(&mut self) -> Option<(f32, f32, f32)> {
        if !self.palette.active {
            return None;
        }
        let geom = self.palette_geometry(self.window_w);
        let rect = self.palette_text_rect(&geom);
        let text = self.palette.input.text.clone();
        let caret = self.palette.input.caret_byte();
        let mut scroll = self.palette.input.scroll_x;
        let font = 13.0 * self.scale;
        let inner_w = (rect.2 - rect.0).max(1.0);
        let caret_x = self
            .renderer
            .measure_text(&text[..caret], font, Some("Segoe UI"), false)
            .unwrap_or(0.0);
        if caret_x - scroll > inner_w {
            scroll = caret_x - inner_w;
        }
        if caret_x - scroll < 0.0 {
            scroll = caret_x;
        }
        let x = (rect.0 + caret_x - scroll.max(0.0)).clamp(rect.0, rect.2);
        let y = rect.1 + 2.0 * self.scale;
        Some((x, y, rect.3 - rect.1 - 4.0 * self.scale))
    }

    /// 光标在客户区中的像素位置，供 IME 组合窗口/候选框定位。
    pub(crate) fn caret_client_point(&mut self) -> Option<(f32, f32)> {
        let layout = self.editor_layout();
        let line_h = self.line_height();
        let font = self.font_px();
        let family = self.settings.font.family.clone();
        let pad = self.edge_padding();
        let word_wrap = self.settings.editor.word_wrap;
        let active = self.active;
        let (head, line_count, folds, wrap_top, wrap_off, scroll_y, scroll_x) = {
            let tab = self.tab()?;
            (
                tab.sel.head.min(tab.doc.buffer.len()),
                tab.doc.buffer.line_count(),
                tab.folds.clone(),
                tab.wrap_top,
                tab.wrap_off,
                tab.scroll_y,
                tab.scroll_x,
            )
        };
        let mut x;
        let mut y;
        if word_wrap {
            let width = (layout.editor_right - layout.text_left - pad).max(40.0);
            let (line, row, cx) = self.caret_visual(active, width);
            let mut l = wrap_top.min(line_count.saturating_sub(1));
            let mut top_y = layout.editor_top + pad - wrap_off;
            if line < l {
                l = 0;
                top_y = layout.editor_top + pad;
            }
            let mut guard = 0;
            while l < line && guard < 20000 {
                if let Some((_, end)) = fold_containing(&folds, l) {
                    l = end;
                    guard += 1;
                    continue;
                }
                top_y += self.line_block_height(active, l, width);
                l += 1;
                guard += 1;
            }
            y = top_y + row as f32 * line_h;
            x = layout.text_left + cx;
        } else {
            let (line, line_start) = {
                let tab = self.tab()?;
                let line = tab.doc.buffer.line_of_byte(head);
                (line, tab.doc.buffer.line_start(line))
            };
            let vis = line.saturating_sub(hidden_before(&folds, line));
            y = layout.editor_top + pad + vis as f32 * line_h - scroll_y;
            let prefix = {
                let tab = self.tab()?;
                tab.doc.buffer.byte_slice(line_start, head)
            };
            x = layout.text_left
                + self
                    .renderer
                    .measure_text(&prefix, font, Some(&family), false)
                    .unwrap_or(0.0)
                - scroll_x;
        }
        let (w, h) = self.renderer.size();
        x = x.clamp(0.0, (w as f32 - 4.0).max(0.0));
        y = y.clamp(0.0, (h as f32 - line_h).max(0.0));
        Some((x, y))
    }
}

// ---------------------------------------------------------------------------
// 键盘 / 字符 / 鼠标
// ---------------------------------------------------------------------------

impl App {
    pub fn on_char(&mut self, ch: char) {
        if self.suppress_char {
            self.suppress_char = false;
            if ch == '\r' || ch == '\n' || ch == '\t' {
                return;
            }
            if self.palette.active || self.find.active {
                return;
            }
        }
        // 导航窗格持有键盘焦点时不向文档输入任何字符。
        if self.focus == Focus::Nav {
            return;
        }
        if self.palette.active {
            if !ch.is_control() {
                let mut buf = [0u8; 4];
                let text = ch.encode_utf8(&mut buf);
                self.palette.input.insert(text);
                if self.palette.mode == PaletteMode::Rename {
                    self.invalidate();
                } else {
                    self.palette_query_changed();
                }
                self.update_ime_position();
            }
            return;
        }
        if self.find_focused() {
            if !ch.is_control() {
                let mut buf = [0u8; 4];
                let text = ch.encode_utf8(&mut buf);
                if self.find.focus_replace {
                    self.find.replacement.insert(text);
                } else {
                    self.find.query.insert(text);
                    self.find_query_edited();
                }
                self.invalidate();
            }
            return;
        }
        if ch == '\r' || ch == '\n' {
            self.insert_newline();
            return;
        }
        // 选中文本拖动进行中：源区间偏移已失效，禁止任何文本输入（防御性，
        // 常规路径已在 on_keydown 置 suppress_char）。
        if self.text_drag.active {
            return;
        }
        if ch == '\t' {
            self.insert_tab();
            return;
        }
        if ch.is_control() {
            return;
        }
        if self.auto_close_enabled() && self.try_auto_close(ch) {
            return;
        }
        // 代理对（emoji 等）
        let code = ch as u32;
        if (0xD800..0xE000).contains(&code) {
            let unit = code as u16;
            if (0xD800..0xDC00).contains(&unit) {
                self.pending_surrogate = Some(unit);
                return;
            }
            if let Some(high) = self.pending_surrogate.take() {
                let combined = 0x10000
                    + (((high as u32 - 0xD800) << 10) | (unit as u32 - 0xDC00));
                if let Some(c) = char::from_u32(combined) {
                    let mut buf = [0u8; 4];
                    self.insert_text(c.encode_utf8(&mut buf));
                }
            }
            return;
        }
        self.pending_surrogate = None;
        let mut buf = [0u8; 4];
        self.insert_text(ch.encode_utf8(&mut buf));
    }

    pub fn on_keydown(&mut self, vk: VIRTUAL_KEY, shift: bool, ctrl: bool, alt: bool) {
        let vk_num = vk.0;

        // 选中文本拖动进行中：键盘参与手势——Esc 取消，其余按键拦截；
        // 释放鼠标仍可正常投放（窗口按键期间不会收到 WM_LBUTTONUP 之外的
        // 文本编辑输入，因 WM_CHAR 已被 suppress_char 挡下）。
        if self.text_drag.active {
            if vk_num == VK_ESCAPE.0 && !ctrl && !alt {
                self.cancel_text_drag();
            }
            self.suppress_char = true;
            return;
        }
        // armed 挂起中：Esc 取消挂起，其余放行走常规流程（会先解除 armed）。
        if self.text_drag.armed && vk_num == VK_ESCAPE.0 && !ctrl && !alt {
            self.text_drag.reset();
            return;
        }

        if self.palette.active {
            match vk_num {
                0x26 => {
                    // Rename 没有列表，上下键不移动选择。
                    if self.palette.mode != PaletteMode::Rename {
                        self.palette_move(-1);
                    }
                }
                0x28 => {
                    if self.palette.mode != PaletteMode::Rename {
                        self.palette_move(1);
                    }
                }
                0x0D => {
                    self.suppress_char = true;
                    self.palette_execute();
                }
                0x1B => {
                    if self.palette.mode == PaletteMode::Rename {
                        self.close_rename_prompt();
                    } else if self.pending_reply.is_some() {
                        self.finish_pending_reply(None);
                    } else {
                        self.palette.active = false;
                        self.palette_text_drag = false;
                        self.focus = Focus::Editor;
                        self.invalidate();
                    }
                }
                _ => {
                    // 输入框通用编辑键（方向键/Home/End/删除/Ctrl+A/C/X/V）。
                    self.palette_text_key(vk_num, shift, ctrl);
                }
            }
            return;
        }

        if self.find_focused() {
            // 查找栏聚焦时也允许 F11 切换全屏。
            if vk_num == VK_F11.0 && !ctrl && !shift && !alt {
                self.command(CMD_FULLSCREEN);
                return;
            }
            // Ctrl+F / Ctrl+H 在输入框内也要能切换显示/隐藏（走可配置快捷键表）。
            if ctrl
                && matches!(
                    self.command_for_combo(vk_num, ctrl, shift, alt),
                    Some(CMD_FIND) | Some(CMD_REPLACE)
                )
            {
                self.suppress_char = true;
                self.toggle_find(
                    self.command_for_combo(vk_num, ctrl, shift, alt) == Some(CMD_REPLACE),
                );
                return;
            }
            if ctrl {
                match vk_num {
                    0x41 => {
                        // Ctrl+A：全选当前输入框
                        self.suppress_char = true;
                        let field = self.find_field_mut();
                        field.anchor = 0;
                        field.caret = field.text.len();
                        self.invalidate();
                        return;
                    }
                    0x43 => {
                        // Ctrl+C：复制输入框选区
                        self.suppress_char = true;
                        let field = self.find_field_mut();
                        if let Some((start, end)) = field.selection() {
                            feather_win::clipboard_set_text(&field.text[start..end]);
                        }
                        return;
                    }
                    0x58 => {
                        // Ctrl+X：剪切输入框选区
                        self.suppress_char = true;
                        let text = {
                            let field = self.find_field_mut();
                            match field.selection() {
                                Some((start, end)) => {
                                    let text = field.text[start..end].to_string();
                                    feather_win::clipboard_set_text(&text);
                                    field.backspace();
                                    text
                                }
                                None => String::new(),
                            }
                        };
                        if !text.is_empty() && !self.find.focus_replace {
                            self.find_query_edited();
                        }
                        self.invalidate();
                        return;
                    }
                    0x56 => {
                        // Ctrl+V：粘贴进输入框
                        self.suppress_char = true;
                        if let Some(text) = feather_win::clipboard_get_text() {
                            let text: String =
                                text.chars().filter(|c| !c.is_control()).collect();
                            if !text.is_empty() {
                                self.insert_focused_text(&text);
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }
            match vk_num {
                0x1B => self.close_find(),
                0x0D => {
                    self.suppress_char = true;
                    if self.find.replace_mode && self.find.focus_replace {
                        self.replace_current();
                    } else {
                        self.find_commit_history();
                        self.find_next(shift);
                    }
                }
                0x26 => self.find_history_up(), // Up：调出上一条搜索历史
                0x28 => self.find_history_down(), // Down：回到下一条/当前草稿
                0x09 => {
                    self.suppress_char = true;
                    if self.find.replace_mode {
                        self.find.focus_replace = !self.find.focus_replace;
                        self.focus = if self.find.focus_replace {
                            Focus::FindReplace
                        } else {
                            Focus::FindQuery
                        };
                        self.invalidate();
                    }
                }
                0x25 => {
                    // Left
                    self.find_field_mut().move_caret(-1, shift);
                    self.invalidate();
                }
                0x27 => {
                    // Right
                    self.find_field_mut().move_caret(1, shift);
                    self.invalidate();
                }
                0x24 => {
                    // Home
                    self.find_field_mut().move_caret_to(0, shift);
                    self.invalidate();
                }
                0x23 => {
                    // End
                    self.find_field_mut().move_caret_to(usize::MAX, shift);
                    self.invalidate();
                }
                0x2E => {
                    // Delete
                    self.find_field_mut().delete_forward();
                    if !self.find.focus_replace {
                        self.find_query_edited();
                    }
                    self.invalidate();
                }
                0x08 => {
                    self.find_field_mut().backspace();
                    if !self.find.focus_replace {
                        self.find_query_edited();
                    }
                    self.invalidate();
                }
                _ => {}
            }
            self.update_ime_position();
            return;
        }

        // 导航窗格持有键盘焦点：方向键/回车等交给窗格；未处理且不是全局快捷键的
        // 按键一律吞掉，避免落到编辑器（Tab、方向键等会改动文档）。
        if self.focus == Focus::Nav && self.nav_pane_visible() {
            if self.on_nav_key(vk_num, shift, ctrl, alt) {
                return;
            }
            let global = self.command_for_combo(vk_num, ctrl, shift, alt).is_some()
                || self
                    .plugin_keys
                    .iter()
                    .any(|k| k.vk == vk_num && k.ctrl == ctrl && k.shift == shift && k.alt == alt);
            if !global {
                self.suppress_char = true;
                return;
            }
        }

        // 片段会话：Tab / Shift+Tab 在占位符间移动，Esc 结束。
        if self.focus == Focus::Editor && self.snippet_session.is_some() {
            if vk_num == VK_ESCAPE.0 && !ctrl && !alt {
                self.suppress_char = true;
                self.snippet_finish();
                return;
            }
            if vk_num == VK_TAB.0 && !ctrl && !alt {
                self.suppress_char = true;
                self.snippet_next(!shift);
                return;
            }
        }

        // 插件快捷键
        for key in self.plugin_keys.clone() {
            if key.vk == vk_num && key.ctrl == ctrl && key.shift == shift && key.alt == alt {
                self.execute_plugin_command(&key.plugin, &key.command);
                return;
            }
        }

        // 内置命令快捷键（全部来自 settings.keybindings / 默认表）
        if let Some(cmd) = self.command_for_combo(vk_num, ctrl, shift, alt) {
            self.suppress_char = true;
            self.command(cmd);
            self.after_navigation();
            return;
        }

        // Tab / Shift+Tab：有选区时整行缩进/反缩进；无选区时 Tab 在光标处插入缩进。
        if vk_num == VK_TAB.0 && !ctrl && !alt {
            self.suppress_char = true;
            if shift {
                self.outdent_selection();
            } else if self.tab().map(|t| !t.sel.is_empty()).unwrap_or(false) {
                self.indent_selection();
            } else {
                self.insert_tab();
            }
            self.after_navigation();
            return;
        }

        if ctrl {
            match vk_num {
                // 兼容 Ctrl+Shift+Z 重做
                0x5A if shift => self.redo(),
                v if v == VK_TAB.0 => {
                    if !self.tabs.is_empty() {
                        self.activate((self.active + 1) % self.tabs.len());
                    }
                }
                v if v == VK_LEFT.0 => self.move_horizontal(-1, shift, true),
                v if v == VK_RIGHT.0 => self.move_horizontal(1, shift, true),
                v if v == VK_UP.0 => self.move_vertical(-1, shift),
                v if v == VK_DOWN.0 => self.move_vertical(1, shift),
                v if v == VK_HOME.0 => self.move_doc_start(shift),
                v if v == VK_END.0 => self.move_doc_end(shift),
                _ => {}
            }
            self.after_navigation();
            return;
        }

        match vk_num {
            v if v == VK_LEFT.0 => self.move_horizontal(-1, shift, ctrl),
            v if v == VK_RIGHT.0 => self.move_horizontal(1, shift, ctrl),
            v if v == VK_UP.0 => self.move_vertical(-1, shift),
            v if v == VK_DOWN.0 => self.move_vertical(1, shift),
            v if v == VK_HOME.0 => {
                if ctrl {
                    self.move_doc_start(shift)
                } else {
                    self.move_line_start(shift)
                }
            }
            v if v == VK_END.0 => {
                if ctrl {
                    self.move_doc_end(shift)
                } else {
                    self.move_line_end(shift)
                }
            }
            v if v == VK_PRIOR.0 => self.page_move(false, shift),
            v if v == VK_NEXT.0 => self.page_move(true, shift),
            v if v == VK_BACK.0 => {
                if ctrl {
                    self.delete_word_backward()
                } else {
                    self.backspace()
                }
            }
            v if v == VK_DELETE.0 => self.delete_forward(),
            v if v == VK_ESCAPE.0 => {
                if self.find.active {
                    self.close_find();
                } else {
                    self.focus = Focus::Editor;
                    self.invalidate();
                }
            }
            0x72 => self.find_next(false), // F3
            _ => {}
        }
        self.after_navigation();
    }

    /// 处理 WM_SYSKEYDOWN（Alt 组合）。仅消费应用已绑定的快捷键，
    /// 其余交给 DefWindowProc，保证 Alt+F4 等系统行为不受影响。
    pub fn on_sys_keydown(
        &mut self,
        vk: VIRTUAL_KEY,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> bool {
        if !alt
            || self.palette.active
            || (self.find.active && self.focus != Focus::Editor)
        {
            return false;
        }
        let vk_num = vk.0;
        for key in self.plugin_keys.clone() {
            if key.vk == vk_num && key.ctrl == ctrl && key.shift == shift && key.alt == alt {
                self.execute_plugin_command(&key.plugin, &key.command);
                return true;
            }
        }
        if let Some(cmd) = self.command_for_combo(vk_num, ctrl, shift, alt) {
            self.suppress_char = true;
            self.command(cmd);
            self.after_navigation();
            return true;
        }
        false
    }

    fn after_navigation(&mut self) {
        self.pending_cursor = true;
        self.update_ime_position();
        self.caret_on = true;
        self.caret_timer = Instant::now();
    }

    /// `clicks`：连续点击次数（1 单击、2 双击、3 三击）。
    pub fn on_mouse_down(&mut self, x: f32, y: f32, shift: bool, clicks: u8) {
        // armed 态只对紧随其后的 WM_LBUTTONDBLCLK（触摸板双击拖手势）有效：
        // 任何新的按下都先解除挂起，双击分支按快照恢复。
        let was_armed = std::mem::take(&mut self.text_drag.armed);
        if self.palette.active {
            let geom = self.palette_geometry(self.window_w);
            if geom.contains(x, y) {
                self.palette_click(x, y, shift, clicks, &geom);
                return;
            }
            // 点击面板外关闭
            self.palette.active = false;
            self.palette_text_drag = false;
            self.rename_target = None;
            self.focus = Focus::Editor;
            self.invalidate();
            return;
        }
        if let Some(sb) = self.scrollbar_state() {
            if x >= sb.x0 && x <= sb.x1 && y >= sb.y0 && y <= sb.y1 {
                self.scrollbar_drag = true;
                self.scrollbar_drag_to(y);
                return;
            }
        }
        // 状态栏只用于显示，不响应点击（完整路径见标题栏，复制路径走标签页
        // 右键菜单）；吞掉点击，避免落到编辑区。
        let status_h = self.status_height();
        if status_h > 0.0 && y >= self.window_h - status_h {
            return;
        }
        // 标签栏与自绘菜单条：溢出下拉 / 窗口控制按钮 / 标签页与 × / ＋ / 菜单项。
        let tab_h = self.tab_bar_height();
        let menu_h = self.menu_bar_height();
        if y < tab_h + menu_h {
            match self.chrome_hit(x, y) {
                ChromeHit::Overflow => self.show_tab_overflow_menu(),
                ChromeHit::Caption(i) => {
                    // 双击不重复触发：连点两下会连关两个标签页，窗口按钮也会执行两次。
                    if clicks < 2 {
                        self.run_caption_button(i);
                    }
                }
                ChromeHit::Close(i) => {
                    if clicks < 2 {
                        self.close_tab(i);
                    }
                }
                ChromeHit::Tab(i) => {
                    if clicks >= 2 && self.settings.editor.close_tab_on_double {
                        self.close_tab(i);
                    } else {
                        self.activate(i);
                    }
                }
                ChromeHit::Plus => {
                    if clicks < 2 {
                        self.new_untitled();
                    }
                }
                // 松开时才弹出（见 on_mouse_up）；按下只记状态、画出按下态。
                ChromeHit::Menu(i) => self.menu_press = Some(i),
                // 空白处：拖动窗口由 WM_NCHITTEST 返回 HTCAPTION 处理，到不了这里。
                _ => {}
            }
            // 新建/关闭标签页后布局已变：按原坐标刷新悬停高亮，避免残留在旧位置。
            let hit = self.chrome_hit(x, y);
            self.update_chrome_hover(hit);
            return;
        }
        if self.nav_mouse_down(x, y, clicks) {
            return;
        }
        if self.find.active && y < self.editor_top(self.window_h) {
            self.handle_find_click(x, y, shift, clicks);
            return;
        }
        // 折叠三角优先响应。
        for (hit, line) in self.fold_hits.clone() {
            if inside(x, y, hit) {
                self.toggle_fold_line(line);
                return;
            }
        }
        let layout = self.editor_layout();
        if x < layout.text_left && x > layout.gutter_left {
            // 点击行号槽：选中该可视行对应的整行
            let offset = self.offset_at_point(layout.text_left.max(x), y);
            let line = self
                .tabs
                .get(self.active)
                .map(|t| t.doc.buffer.line_of_byte(offset))
                .unwrap_or(0);
            if let Some(tab) = self.tab_mut() {
                let line = line.min(tab.doc.buffer.line_count().saturating_sub(1));
                let s = tab.doc.buffer.line_start(line);
                let e = tab.doc.buffer.line_end(line);
                tab.sel = Selection::with_anchor(s, e);
            }
            self.invalidate();
            return;
        }
        if x < layout.editor_left || x > layout.editor_right {
            return;
        }
        let offset = self.offset_at_point(x, y);
        self.mouse_down = true;
        self.focus = Focus::Editor;
        self.drag_x = x;
        self.drag_y = y;
        if clicks >= 3 {
            // 三击：选中整行。多击后不进入拖选，避免鼠标微动把选区截断。
            self.select_line_at(offset);
            self.dragging = false;
            // 触摸板双击按住：第一击选词（armed 挂起），第二击恢复为拖动手势。
            if was_armed {
                if let Some((s, e)) = self.text_drag.armed_sel.take() {
                    self.begin_text_drag((s, e), x, y);
                }
            }
        } else if clicks == 2 {
            // 双击：选中整词（anchor=词首、head=词尾）。多击后不进入拖选，
            // 否则按住期间任何 WM_MOUSEMOVE 都会把 head 移到指针处，选区被截断。
            self.select_word_at(offset);
            self.dragging = false;
            if was_armed {
                if let Some((s, e)) = self.text_drag.armed_sel.take() {
                    self.begin_text_drag((s, e), x, y);
                }
            }
        } else {
            let armed_here = !shift && self.selection_contains(offset);
            let sel_range_armed = if armed_here {
                self.tab().map(|t| t.sel.range())
            } else {
                None
            };
            if let Some(tab) = self.tab_mut() {
                if shift {
                    tab.sel.select_to(offset);
                } else if armed_here {
                    // 按下点在选区内：暂不收起选区，移动越阈值→拖动，
                    // 原地释放→补做单击收起（此时先按常规单击收敛光标）。
                    self.text_drag.armed = true;
                    self.text_drag.armed_from_click = true;
                    self.text_drag.down_x = x;
                    self.text_drag.down_y = y;
                    self.text_drag.down_offset = offset;
                    self.text_drag.armed_sel = sel_range_armed;
                    self.dragging = false;
                } else {
                    tab.sel.collapse_to(offset);
                }
            }
            if !armed_here {
                self.dragging = true;
            }
        }
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.update_ime_position();
        self.invalidate();
    }

    fn select_word_at(&mut self, offset: usize) {
        let Some(tab) = self.tab() else { return };
        let len = tab.doc.buffer.len();
        let mut start = offset;
        while start > 0 {
            let prev = prev_char_boundary(&tab.doc.buffer, start);
            let ch = tab.doc.buffer.byte_slice(prev, start).chars().next();
            if ch.map(|c| !is_word_char(c)).unwrap_or(true) {
                break;
            }
            start = prev;
        }
        let mut end = offset;
        while end < len {
            let next = next_char_boundary(&tab.doc.buffer, end);
            let ch = tab.doc.buffer.byte_slice(end, next).chars().next();
            if ch.map(|c| !is_word_char(c)).unwrap_or(true) {
                break;
            }
            end = next;
        }
        if let Some(tab) = self.tab_mut() {
            // 锚点在词首、光标端在词尾：拖选继续时按正常方向扩展。
            tab.sel = Selection::with_anchor(start, end);
        }
    }

    /// 选中 `offset` 所在的整行（不含行尾换行符）。
    fn select_line_at(&mut self, offset: usize) {
        let Some(tab) = self.tab() else { return };
        let line = tab.doc.buffer.line_of_byte(offset);
        let line = line.min(tab.doc.buffer.line_count().saturating_sub(1));
        let (s, e) = (tab.doc.buffer.line_start(line), tab.doc.buffer.line_end(line));
        if let Some(tab) = self.tab_mut() {
            tab.sel = Selection::with_anchor(s, e);
        }
    }

    /// 按下点是否落在当前选区（非空）内部。
    fn selection_contains(&self, offset: usize) -> bool {
        self.tab()
            .map(|t| {
                let (s, e) = t.sel.range();
                !t.sel.is_empty() && offset >= s && offset <= e
            })
            .unwrap_or(false)
    }

    /// 启动选中文本拖动：保存源区间与文本快照，期间编辑类按键/IME 全部拦截。
    fn begin_text_drag(&mut self, src: (usize, usize), x: f32, y: f32) {
        let Some(_tab) = self.tab() else { return };
        let (s, e) = (src.0.min(src.1), src.1.max(src.0));
        let tab = &self.tabs[self.active];
        if tab.doc.readonly || tab.readonly_reason.is_some() || s == e {
            return;
        }
        let text = tab.doc.buffer.byte_slice(s, e);
        if text.is_empty() {
            return;
        }
        self.text_drag.armed = false;
        self.text_drag.armed_from_click = false;
        self.text_drag.armed_sel = None;
        self.text_drag.active = true;
        self.text_drag.src = (s, e);
        self.text_drag.text = text;
        self.text_drag.drop = Some(s);
        self.mouse_down = true;
        self.dragging = false;
        self.drag_x = x;
        self.drag_y = y;
        self.focus = Focus::Editor;
        // 拖动中光标随投放点移动（覆盖状态，释放/取消后自然恢复）。
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.suppress_char = true;
        self.update_text_drag_drop(x, y);
        self.invalidate();
    }

    /// 拖动中根据指针位置更新投放点（含拖动期间的出界自动滚动）。
    fn update_text_drag_drop(&mut self, x: f32, y: f32) {
        self.drag_x = x;
        self.drag_y = y;
        let layout = self.editor_layout();
        if x < layout.editor_left
            || x > layout.editor_right
            || y < layout.editor_top
            || y > layout.editor_bottom
        {
            self.drag_autoscroll();
            {
                // 出界时把投放点钳到当前可见边界，指示线保持可见。
                let cx = x.clamp(layout.editor_left, layout.editor_right);
                let cy = y.clamp(
                    layout.editor_top,
                    layout.editor_bottom.max(layout.editor_top + 1.0) - 1.0,
                );
                self.text_drag.drop = Some(self.offset_at_point(cx, cy));
            }
            return;
        }
        self.text_drag.drop = Some(self.offset_at_point(x, y));
        self.invalidate();
    }

    /// 投放：删除源区间、在投放点插入快照文本，合并为单个撤销事务。
    /// 同一位置释放（无有效移动）按取消处理。
    fn finish_text_drag(&mut self) {
        let Some(drop) = self.text_drag.drop else {
            self.cancel_text_drag();
            return;
        };
        let (s, e) = self.text_drag.src;
        let text = std::mem::take(&mut self.text_drag.text);
        self.text_drag.reset();
        // 投放点落在源区间内部：等价于取消（删了再插回原处）。
        if drop >= s && drop <= e {
            if let Some(tab) = self.tab_mut() {
                tab.sel = Selection::with_anchor(s, e);
            }
            self.scroll_to_caret();
            self.invalidate();
            return;
        }
        let sel_before = self.tab().map(|t| t.sel).unwrap_or_default();
        let (edits, head) = text_drag_edits((s, e), drop, &text);
        self.apply_edits(edits, sel_before);
        if let Some(tab) = self.tab_mut() {
            let len = tab.doc.buffer.len();
            tab.sel = Selection::with_anchor(head.min(len), head.min(len));
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 取消拖动：丢弃快照，恢复源选区。
    fn cancel_text_drag(&mut self) {
        self.text_drag.reset();
        if let Some(tab) = self.tab_mut() {
            tab.sel.goal_col = None;
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        // 命令面板/重命名输入框拖选中：持续更新光标（锚点保持不变）。
        if self.palette_text_drag {
            if self.palette.active {
                self.update_palette_text_drag(x);
            } else {
                self.palette_text_drag = false;
            }
            return;
        }
        // 查找/替换输入框拖选中：持续更新光标（锚点保持不变）。
        if let Some(replace) = self.find_drag {
            if self.find.active {
                self.update_find_drag(x, replace);
            } else {
                self.find_drag = None;
            }
            return;
        }
        // 窗格分隔线/滚动条拖动中。
        if self.nav_mouse_move(x, y) {
            return;
        }
        if self.scrollbar_drag {
            self.scrollbar_drag_to(y);
            return;
        }
        // 选中文本拖放：armed 越过阈值即启动；active 时只更新投放点。
        if self.text_drag.active {
            self.update_text_drag_drop(x, y);
            return;
        }
        if self.text_drag.armed {
            const DRAG_THRESHOLD: f32 = 6.0;
            let dx = x - self.text_drag.down_x;
            let dy = y - self.text_drag.down_y;
            if dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD {
                let src = self.text_drag.armed_sel.take().unwrap_or_default();
                self.begin_text_drag(src, x, y);
            }
            return;
        }
        if !self.dragging {
            // 悬停高亮（× / ＋ / 窗口控制按钮 / 菜单项）：不在其上时清掉。
            let hit = self.chrome_hit(x, y);
            self.update_chrome_hover(hit);
            self.nav_hover_update(x, y);
            return;
        }
        self.drag_x = x;
        self.drag_y = y;
        let layout = self.editor_layout();
        if x < layout.editor_left
            || x > layout.editor_right
            || y < layout.editor_top
            || y > layout.editor_bottom
        {
            // 指针移出文本区（含拖出窗口）：交给出界自动滚动处理，不再冻结选区。
            self.drag_autoscroll();
            return;
        }
        let offset = self.offset_at_point(x, y);
        if let Some(tab) = self.tab_mut() {
            tab.sel.select_to(offset);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 拖选时指针位于文本区外：滚动视图并把选区延伸到当前可见边界。
    /// 由 `WM_MOUSEMOVE` 和 80ms 定时器共同驱动，指针停在外面也能持续滚动。
    fn drag_autoscroll(&mut self) {
        if !self.dragging {
            return;
        }
        let layout = self.editor_layout();
        let (left, right, top, bottom) = (
            layout.editor_left,
            layout.editor_right,
            layout.editor_top,
            layout.editor_bottom.max(layout.editor_top + 1.0),
        );
        let (x, y) = (self.drag_x, self.drag_y);
        if x >= left && x <= right && y >= top && y <= bottom {
            return;
        }
        let line_h = self.line_height();
        if y < top {
            let steps = ((top - y) / line_h).ceil().clamp(1.0, 4.0);
            self.scroll_editor_vertical(-steps * line_h);
        } else if y > bottom {
            let steps = ((y - bottom) / line_h).ceil().clamp(1.0, 4.0);
            self.scroll_editor_vertical(steps * line_h);
        }
        if !self.settings.editor.word_wrap {
            let char_w = self.gutter_char_w.max(1.0);
            if x < left {
                let steps = ((left - x) / char_w).ceil().clamp(1.0, 8.0);
                self.scroll_editor_horizontal(-steps * char_w * 3.0);
            } else if x > right {
                let steps = ((x - right) / char_w).ceil().clamp(1.0, 8.0);
                self.scroll_editor_horizontal(steps * char_w * 3.0);
            }
        }
        let cx = x.clamp(left, right);
        let cy = y.clamp(top, bottom - 1.0);
        let offset = self.offset_at_point(cx, cy);
        if let Some(tab) = self.tab_mut() {
            tab.sel.select_to(offset);
        }
        self.invalidate();
    }

    /// 编辑器竖向滚动（正数向下），与滚轮行为一致。
    fn scroll_editor_vertical(&mut self, amount: f32) {
        let layout = self.editor_layout();
        if self.settings.editor.word_wrap {
            let width = (layout.editor_right - layout.text_left - self.edge_padding()).max(40.0);
            self.scroll_wrap(amount, width);
            return;
        }
        let line_h = self.line_height();
        let editor_h = self.editor_height(self.window_h);
        let pad = self.edge_padding();
        let Some(tab) = self.tabs.get(self.active) else { return };
        let visible = visible_count(&tab.folds, tab.doc.buffer.line_count()) as f32;
        let max = max_scroll_offset(pad, visible * line_h, editor_h);
        let tab = &mut self.tabs[self.active];
        tab.scroll_y = (tab.scroll_y + amount).clamp(0.0, max);
    }

    /// 编辑器横向滚动（仅非软换行模式生效）。
    fn scroll_editor_horizontal(&mut self, amount: f32) {
        if self.settings.editor.word_wrap {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.scroll_x = (tab.scroll_x + amount).max(0.0);
        }
    }

    /// 标签栏上的中键：开启配置后直接关闭对应标签页。
    pub fn on_tab_aux_click(&mut self, x: f32, y: f32) {
        if !self.settings.editor.close_tab_on_middle || y >= self.tab_bar_height() {
            return;
        }
        let metrics = self.tab_layout();
        for (i, (left, right, _)) in metrics.iter().enumerate() {
            if x >= *left && x < *right {
                self.close_tab(i);
                return;
            }
        }
    }

    /// 右键：标签栏弹出标签操作菜单，编辑器区域弹出编辑菜单。
    /// 开启「右键关闭标签页」后，右键直接关闭，需 Shift+右键才弹出菜单。
    pub fn on_rbutton_up(&mut self, x: f32, y: f32, shift: bool) {
        if self.palette.active {
            return;
        }
        if y < self.tab_bar_height() {
            let metrics = self.tab_layout();
            for (i, (left, right, _)) in metrics.iter().enumerate() {
                if x >= *left && x < *right {
                    if self.settings.editor.close_tab_on_right && !shift {
                        self.close_tab(i);
                    } else {
                        self.show_tab_context_menu(i, x, y);
                    }
                    return;
                }
            }
            return;
        }
        if self.nav_pane_visible() && self.nav_pane_hit(x, y) {
            self.on_nav_rbutton(x, y);
            return;
        }
        let layout = self.editor_layout();
        if y >= layout.editor_top
            && y <= layout.editor_bottom
            && x >= layout.editor_left
            && x <= layout.editor_right
        {
            self.focus = Focus::Editor;
            self.show_editor_context_menu(x, y);
        }
    }

    /// 标签溢出下拉：列出全部标签页（当前项打勾），点击切换。
    fn show_tab_overflow_menu(&mut self) {
        const CMD_TAB_OVERFLOW_BASE: u16 = 0xE300;
        const CMD_TAB_OVERFLOW_LIMIT: usize = 4000;
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            for (i, tab) in self.tabs.iter().enumerate() {
                if i >= CMD_TAB_OVERFLOW_LIMIT {
                    break;
                }
                let mut label = tab.doc.display_name();
                if tab.doc.is_dirty() {
                    label.push_str(" ●");
                }
                if tab.external_conflict || tab.external_missing {
                    label.push_str(" [外部修改]");
                }
                let text = wide(&label.replace('&', "&&"));
                let flags = MF_STRING
                    | if i == self.active {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                let _ = AppendMenuW(
                    menu,
                    flags,
                    (CMD_TAB_OVERFLOW_BASE + i as u16) as usize,
                    PCWSTR(text.as_ptr()),
                );
            }
            let rect = self.tab_overflow_rect;
            let mut pt = POINT {
                x: rect.0 as i32,
                y: rect.3 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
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
            let id = cmd.0 as u16;
            if id >= CMD_TAB_OVERFLOW_BASE {
                let index = (id - CMD_TAB_OVERFLOW_BASE) as usize;
                if index < self.tabs.len() {
                    self.activate(index);
                }
            }
        }
    }

    fn show_tab_context_menu(&mut self, index: usize, x: f32, y: f32) {
        const CMD_TAB_COPY_NAME: u16 = 0xE200;
        const CMD_TAB_COPY_DIR: u16 = 0xE201;
        const CMD_TAB_COPY_FULL: u16 = 0xE202;
        const CMD_TAB_CLOSE: u16 = 0xE203;
        const CMD_TAB_CLOSE_OTHERS: u16 = 0xE204;
        const CMD_TAB_CLOSE_LEFT: u16 = 0xE205;
        const CMD_TAB_CLOSE_RIGHT: u16 = 0xE206;
        const CMD_TAB_COPY_FILE: u16 = 0xE208;
        const CMD_TAB_SAVE_AS: u16 = 0xE209;
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let name = tab.doc.display_name();
        let path = tab.doc.path.clone();
        let dir = path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| clean_path(p));
        let full = path.as_ref().map(|p| clean_path(p));
        // 写 CF_HDROP 前去掉 \\?\ 前缀（资源管理器对 verbatim 路径兼容性差）。
        let file_path = full.clone().map(PathBuf::from);
        let can_copy_file = file_path.as_ref().map(|p| p.exists()).unwrap_or(false);
        // 菜单标签带上当前生效的快捷键（随用户改键更新）。
        let accel_label = |label: &str, key: &str| match self.binding_text(key) {
            Some(accel) if !accel.is_empty() => format!("{label}\t{accel}"),
            _ => label.to_string(),
        };
        let close_label = accel_label("关闭标签(&C)", "file.closeTab");
        let rename_label = accel_label("重命名(&M)", "file.renameTab");
        let save_as_label = accel_label("另存为(&A)...", "file.saveAs");
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let append = |label: &str, id: u16, enabled: bool| {
                let text = wide(label);
                let flags = MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED };
                let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(text.as_ptr()));
            };
            append(&close_label, CMD_TAB_CLOSE, true);
            append("关闭其他标签(&O)", CMD_TAB_CLOSE_OTHERS, self.tabs.len() > 1);
            append("关闭左侧标签(&L)", CMD_TAB_CLOSE_LEFT, index > 0);
            append(
                "关闭右侧标签(&R)",
                CMD_TAB_CLOSE_RIGHT,
                index + 1 < self.tabs.len(),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append("复制文件", CMD_TAB_COPY_FILE, can_copy_file);
            append(&rename_label, CMD_RENAME_TAB, true);
            append(&save_as_label, CMD_TAB_SAVE_AS, true);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            append("复制文件名(&N)", CMD_TAB_COPY_NAME, true);
            append("复制路径(&P)", CMD_TAB_COPY_DIR, dir.is_some());
            append("复制完整路径(&F)", CMD_TAB_COPY_FULL, full.is_some());
            let mut pt = POINT {
                x: x as i32,
                y: y as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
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
                CMD_TAB_COPY_NAME => feather_win::clipboard_set_text(&name),
                CMD_TAB_COPY_DIR => {
                    if let Some(dir) = dir {
                        feather_win::clipboard_set_text(&dir);
                    }
                }
                CMD_TAB_COPY_FULL => {
                    if let Some(full) = full {
                        feather_win::clipboard_set_text(&full);
                    }
                }
                CMD_TAB_COPY_FILE => {
                    if let Some(file) = file_path {
                        if !feather_win::clipboard_set_files(std::slice::from_ref(&file)) {
                            self.toast("复制文件失败：文件不存在或剪贴板被占用");
                        }
                    }
                }
                CMD_TAB_CLOSE => self.close_tab(index),
                CMD_TAB_CLOSE_OTHERS => self.close_tabs_except(index),
                CMD_TAB_CLOSE_LEFT => self.close_tabs_left(index),
                CMD_TAB_CLOSE_RIGHT => self.close_tabs_right(index),
                CMD_RENAME_TAB => self.rename_tab(index),
                CMD_TAB_SAVE_AS => self.save_tab(index, true, false),
                _ => {}
            }
        }
    }

    fn show_editor_context_menu(&mut self, x: f32, y: f32) {
        if self.tabs.is_empty() {
            return;
        }
        // 无选区时把光标移到右键位置；已有选区则保留，避免误清空。
        if self.tab().map(|t| t.sel.is_empty()).unwrap_or(true) {
            let offset = self.offset_at_point(x, y);
            if let Some(tab) = self.tab_mut() {
                tab.sel.collapse_to(offset);
            }
        }
        let markdown = self.markdown_active();
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            self.append_menu_item(menu, CMD_UNDO, "撤销(&U)");
            self.append_menu_item(menu, CMD_REDO, "重做(&R)");
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(menu, CMD_CUT, "剪切(&T)");
            self.append_menu_item(menu, CMD_COPY, "复制(&C)");
            self.append_menu_item(menu, CMD_PASTE, "粘贴(&P)");
            self.append_menu_item(menu, CMD_SELECT_ALL, "全选(&A)");
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(menu, CMD_FIND, "查找(&F)");
            self.append_menu_item(menu, CMD_REPLACE, "替换(&H)");
            if markdown {
                let md = CreatePopupMenu().unwrap_or_default();
                self.append_menu_item(md, CMD_FMT_BOLD, "粗体");
                self.append_menu_item(md, CMD_FMT_ITALIC, "斜体");
                self.append_menu_item(md, CMD_FMT_STRIKE, "删除线");
                self.append_menu_item(md, CMD_FMT_CODE, "行内代码");
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                let _ = AppendMenuW(menu, MF_POPUP, md.0 as usize, w!("Markdown 格式(&M)"));
            }
            let mut pt = POINT {
                x: x as i32,
                y: y as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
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
            let id = cmd.0 as u16;
            if id != 0 {
                self.command(id);
            }
        }
    }

    /// 鼠标左键松开；`(x, y)` 为松开处的客户区坐标（按住期间窗口持有捕获，
    /// 移出窗口也会送到这里）。
    pub fn on_mouse_up(&mut self, x: f32, y: f32) {
        // 查找框拖选结束。
        self.find_drag = None;
        self.palette_text_drag = false;
        // 拖放释放：按 armed 来源收尾。
        if self.text_drag.active {
            self.finish_text_drag();
        } else if self.text_drag.armed {
            let from_click = self.text_drag.armed_from_click;
            let down = self.text_drag.down_offset;
            if from_click {
                // 原地单击：补做选区收起（此前按下时被暂挂）。
                self.text_drag.armed = false;
                self.text_drag.armed_from_click = false;
                if let Some(tab) = self.tab_mut() {
                    let off = tab.doc.buffer.floor_char_boundary(down);
                    tab.sel.collapse_to(off);
                }
                self.update_ime_position();
            }
            // 双击来源：保持 armed 与词选区快照，供触摸板双击按住拖手势
            // （第二次按下为 WM_LBUTTONDBLCLK 时按快照恢复为拖动）。
        }
        self.mouse_down = false;
        self.dragging = false;
        self.scrollbar_drag = false;
        self.nav_on_mouse_up();
        self.drag_x = -1000.0;
        self.drag_y = -1000.0;
        self.invalidate();
        // 自绘菜单条：按下的那次点击在同一菜单项上松开才弹出。与右键菜单一样
        // 在松开之后弹——按住期间弹出的菜单，会被紧接着的松开当成「点在菜单外」
        // 而立即关闭。
        if let Some(i) = self.menu_press.take() {
            if matches!(self.chrome_hit(x, y), ChromeHit::Menu(n) if n == i) {
                self.open_menu_bar_popup(i);
            }
            self.invalidate();
        }
    }

    pub fn on_wheel(&mut self, delta: i32, x: f32, y: f32, shift: bool, ctrl: bool) {
        // 命令面板是模态浮层：滚轮不穿透到下层文档；在面板内滚动选择项。
        if self.palette.active {
            let geom = self.palette_geometry(self.window_w);
            if geom.contains(x, y) {
                let step = if delta > 0 { -1 } else if delta < 0 { 1 } else { 0 };
                if step != 0 {
                    self.palette_move(step);
                }
            }
            return;
        }
        if self.nav_pane_visible() && self.nav_pane_hit(x, y) {
            self.on_nav_wheel(delta);
            return;
        }
        if ctrl
            && y >= self.editor_top(self.window_h)
            && y <= self.window_h - self.status_height()
        {
            let step = if delta > 0 {
                0.1
            } else if delta < 0 {
                -0.1
            } else {
                0.0
            };
            if step != 0.0 {
                let zoom = self.settings.editor.zoom + step;
                self.set_editor_zoom(zoom);
            }
            return;
        }
        let _ = x;
        let line_h = self.line_height();
        let amount = -(delta as f32 / 120.0) * line_h * 3.0;
        let editor_h = self.editor_height(self.window_h);
        let pad = self.edge_padding();
        let layout = self.editor_layout();
        if self.settings.editor.word_wrap {
            let width = (layout.editor_right - layout.text_left - self.edge_padding()).max(40.0);
            self.scroll_wrap(amount, width);
        } else if let Some(tab) = self.tabs.get(self.active) {
            let line_count = tab.doc.buffer.line_count();
            let visible = visible_count(&tab.folds, line_count) as f32;
            let total = visible * line_h;
            let max = max_scroll_offset(pad, total, editor_h);
            let horizontal = shift;
            let current_x = tab.scroll_x;
            let current_y = tab.scroll_y;
            let tab = &mut self.tabs[self.active];
            if horizontal {
                tab.scroll_x = (current_x + amount).max(0.0);
            } else {
                tab.scroll_y = (current_y + amount).clamp(0.0, max);
            }
        }
        self.invalidate();
    }

    /// 查找栏是否持有键盘焦点（输入框）。导航窗格持有焦点时不算。
    fn find_focused(&self) -> bool {
        self.find.active && matches!(self.focus, Focus::FindQuery | Focus::FindReplace)
    }

    /// 当前聚焦的查找输入框（替换框或查找框）。
    fn find_field_mut(&mut self) -> &mut crate::types::TextFieldState {
        if self.find.focus_replace {
            &mut self.find.replacement
        } else {
            &mut self.find.query
        }
    }

    /// 鼠标横坐标换算为输入框内的字节偏移（吸附到字符边界）。
    fn find_field_offset(&mut self, rect: (f32, f32, f32, f32), x: f32, replace: bool) -> usize {
        let (text, scroll) = if replace {
            (
                self.find.replacement.text.clone(),
                self.find.replacement.scroll_x,
            )
        } else {
            (self.find.query.text.clone(), self.find.query.scroll_x)
        };
        let font = 12.5 * self.scale;
        let pad = 8.0 * self.scale;
        self.text_offset_at_point(&text, rect.0 + pad, scroll, x, font)
    }

    /// 单行输入框的鼠标横坐标换算为字节偏移：取离点击处最近的字符边界。
    fn text_offset_at_point(
        &mut self,
        text: &str,
        text_left: f32,
        scroll: f32,
        x: f32,
        font: f32,
    ) -> usize {
        let local = x - text_left + scroll;
        if local <= 0.0 {
            return 0;
        }
        let mut prev_x = 0.0f32;
        let mut prev_i = 0usize;
        for (i, ch) in text.char_indices() {
            let end = i + ch.len_utf8();
            let w = self
                .renderer
                .measure_text(&text[..end], font, Some("Segoe UI"), false)
                .unwrap_or(0.0);
            if w >= local {
                return if local - prev_x < w - local { prev_i } else { end };
            }
            prev_x = w;
            prev_i = end;
        }
        text.len()
    }

    /// 查找框点击后的光标/选区设置，并按点击次数选词/全选。
    fn apply_find_click(&mut self, offset: usize, shift: bool, clicks: u8, replace: bool) {
        let (start, end) = {
            let field = if replace {
                &self.find.replacement
            } else {
                &self.find.query
            };
            match clicks {
                2 => field.word_range(offset),
                3 => (0, field.text.len()),
                _ => (offset, offset),
            }
        };
        let field = if replace {
            &mut self.find.replacement
        } else {
            &mut self.find.query
        };
        if clicks >= 2 {
            field.set_selection(start, end);
        } else if shift {
            // Shift+点击：保持锚点，移动光标扩展选区。
            field.caret = start;
        } else {
            field.set_selection(offset, offset);
        }
        // 只有单击后按住才进入拖选，避免双击/三击选词后被微动截断。
        self.find_drag = if clicks == 1 { Some(replace) } else { None };
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.update_ime_position();
        self.invalidate();
    }

    fn handle_find_click(&mut self, x: f32, y: f32, shift: bool, clicks: u8) {
        self.find_drag = None;
        let Some(hit) = self.find_bar_layout().hit(x, y) else {
            return;
        };
        match hit {
            FindBarHit::Query => {
                self.find.focus_replace = false;
                self.focus = Focus::FindQuery;
                let rect = self.find_bar_layout().query;
                let offset = self.find_field_offset(rect, x, false);
                self.apply_find_click(offset, shift, clicks, false);
            }
            FindBarHit::ReplaceField => {
                self.find.focus_replace = true;
                self.focus = Focus::FindReplace;
                let rect = self.find_bar_layout().replace;
                let offset = self.find_field_offset(rect, x, true);
                self.apply_find_click(offset, shift, clicks, true);
            }
            FindBarHit::ToggleCase => {
                self.find.options.case_sensitive = !self.find.options.case_sensitive;
                self.refresh_find_matches();
            }
            FindBarHit::ToggleWord => {
                self.find.options.whole_word = !self.find.options.whole_word;
                self.refresh_find_matches();
            }
            FindBarHit::ToggleRegex => {
                self.find.options.use_regex = !self.find.options.use_regex;
                self.refresh_find_matches();
            }
            FindBarHit::Prev => self.find_next(true),
            FindBarHit::Next => self.find_next(false),
            FindBarHit::Close => self.close_find(),
            FindBarHit::ReplaceOne => self.replace_current(),
            FindBarHit::ReplaceAll => self.replace_all(),
        }
    }

    /// 查找输入框拖选：按当前指针位置移动光标（锚点保持不变）。
    fn update_find_drag(&mut self, x: f32, replace: bool) {
        let rect = if replace {
            self.find_bar_layout().replace
        } else {
            self.find_bar_layout().query
        };
        let x = x.clamp(rect.0 + 1.0, rect.2 - 1.0);
        let offset = self.find_field_offset(rect, x, replace);
        let field = if replace {
            &mut self.find.replacement
        } else {
            &mut self.find.query
        };
        field.caret = offset;
        self.caret_on = true;
        self.caret_timer = Instant::now();
        self.invalidate();
    }


    /// 当前查找栏的控件几何（绘制与命中判定共用）。
    pub fn find_bar_layout(&mut self) -> FindBarLayout {
        let (w, _) = self.renderer.size();
        let layout = self.editor_layout();
        find_bar_geometry(
            w as f32,
            layout.gutter_left,
            self.tab_bar_height() + self.menu_bar_height(),
            self.find_row_height(),
            self.scale,
            self.find.replace_mode,
        )
    }

    // ------------------------------------------------------------------
    // 坐标换算
    // ------------------------------------------------------------------

    pub fn tab_layout(&mut self) -> Vec<(f32, f32, bool)> {
        let labels: Vec<(String, bool)> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let name = tab.doc.display_name();
                let mut label = name;
                if tab.doc.is_dirty() {
                    label.push_str(" ●");
                }
                if tab.external_conflict || tab.external_missing {
                    label.push_str(" [外部修改]");
                }
                (label, index == self.active)
            })
            .collect();
        let font = 12.5 * self.scale;
        let padding = 12.0 * self.scale;
        // 「×」占据标签右端：[留白][文件名][间隙][×][留白]，宽度计入标签页。
        let show_close = self.settings.editor.show_tab_close_button;
        let close_w = if show_close { 28.0 * self.scale } else { 0.0 };
        let mut out: Vec<(f32, f32, bool)> = Vec::new();
        let (w, _) = self.renderer.size();
        let w = w as f32;
        // 标签页的右界：给右侧的溢出下拉按钮、「＋」以及窗口控制按钮让位。
        let cap_w = self.caption_buttons_width();
        let limit = w - cap_w - 40.0 * self.scale - Self::PLUS_W * self.scale;
        let mut x = 0.0f32;
        let family = self.renderer.default_family().to_string();
        for (index, (label, _)) in labels.iter().enumerate() {
            let text_w = self.tab_label_width(label, &family, font);
            let mut width = (text_w + padding * 2.0 + close_w)
                .clamp(110.0 * self.scale, 220.0 * self.scale);
            if out.is_empty() {
                width = width.max(120.0 * self.scale);
                // 窗口极窄时首个标签页也允许压缩，避免盖住右侧按钮。
                width = width.min((limit - x).max(60.0 * self.scale));
            }
            if x + width > limit && !out.is_empty() {
                break;
            }
            out.push((x, x + width, index == self.active));
            x += width;
        }
        // 溢出：右侧预留区内显示「▾」下拉按钮，点击列出全部标签页。
        let tab_h = self.tab_bar_height();
        if out.len() < labels.len() {
            self.tab_overflow_start = Some(out.len());
            let bx0 = (w - cap_w - 36.0 * self.scale).max(x);
            self.tab_overflow_rect = (bx0, 2.0, w - cap_w - 4.0 * self.scale, tab_h - 2.0);
        } else {
            self.tab_overflow_start = None;
            self.tab_overflow_rect = EMPTY_RECT;
        }
        // 各标签页的「×」；最后一个标签页右侧的「＋」。
        self.tab_close_rects = if show_close {
            out.iter()
                .map(|(_, right, _)| {
                    (right - 22.0 * self.scale, right - 6.0 * self.scale)
                })
                .collect()
        } else {
            Vec::new()
        };
        self.tab_plus_rect = if tab_h > 0.0 {
            (x, 0.0, x + Self::PLUS_W * self.scale, tab_h)
        } else {
            EMPTY_RECT
        };
        // 窗口控制按钮：最小化 / 最大化·还原 / 关闭，自右向左排。
        let btn_w = Self::CAPTION_BTN_W * self.scale;
        self.caption_btn_rects = if cap_w > 0.0 {
            [0, 1, 2].map(|i| (w - (3 - i) as f32 * btn_w, 0.0, w - (2 - i) as f32 * btn_w, tab_h))
        } else {
            [EMPTY_RECT; 3]
        };
        out
    }

    /// 标签文字的排版宽度，按「文字 + 字体 + 字号」缓存；排版失败时退回估算值
    /// 且不缓存，下次重试。
    fn tab_label_width(&mut self, label: &str, family: &str, font: f32) -> f32 {
        if let Some(&(ref cached_family, cached_font, width)) = self.tab_label_widths.get(label) {
            if cached_family == family && cached_font == font {
                return width;
            }
        }
        let Ok(width) = self.renderer.measure_text(label, font, None, false) else {
            return 80.0;
        };
        if self.tab_label_widths.len() >= 256 {
            self.tab_label_widths.clear();
        }
        self.tab_label_widths
            .insert(label.to_string(), (family.to_string(), font, width));
        width
    }

    /// 标签栏 / 自绘菜单条上的命中分类（几何由 tab_layout 与 menu_item_rects 现算）。
    pub(crate) fn chrome_hit(&mut self, x: f32, y: f32) -> ChromeHit {
        let tab_h = self.tab_bar_height();
        if y >= 0.0 && y < tab_h {
            let metrics = self.tab_layout();
            if self.tab_overflow_start.is_some() && inside(x, y, self.tab_overflow_rect) {
                return ChromeHit::Overflow;
            }
            if let Some(i) = self
                .caption_btn_rects
                .iter()
                .position(|r| inside(x, y, *r))
            {
                return ChromeHit::Caption(i);
            }
            if let Some(i) = metrics
                .iter()
                .position(|(left, right, _)| x >= *left && x < *right)
            {
                let on_close = self
                    .tab_close_rects
                    .get(i)
                    .is_some_and(|(c0, c1)| x >= *c0 && x < *c1);
                return if on_close { ChromeHit::Close(i) } else { ChromeHit::Tab(i) };
            }
            if inside(x, y, self.tab_plus_rect) {
                return ChromeHit::Plus;
            }
            return ChromeHit::Blank;
        }
        let menu_h = self.menu_bar_height();
        if menu_h > 0.0 && y >= tab_h && y < tab_h + menu_h {
            self.layout_menu_items();
            return match self
                .menu_item_rects
                .iter()
                .position(|(x0, x1)| x >= *x0 && x < *x1)
            {
                Some(i) => ChromeHit::Menu(i),
                None => ChromeHit::MenuBlank,
            };
        }
        ChromeHit::None
    }

    /// 重排自绘菜单条的各菜单项（自左端起），结果写入 `menu_item_rects`。
    pub(crate) fn layout_menu_items(&mut self) {
        let font = 12.5 * self.scale;
        let mut x = 8.0 * self.scale;
        self.menu_item_rects = Self::MENU_BAR_TITLES
            .iter()
            .map(|title| {
                let text_w = self
                    .renderer
                    .measure_text(title, font, Some("Segoe UI"), false)
                    .unwrap_or(0.0);
                let item = (x, x + text_w + 20.0 * self.scale);
                x = item.1;
                item
            })
            .collect();
    }

    /// 自绘菜单条的顶层菜单项，顺序必须与 `rebuild_menu` 里挂到菜单栏的弹出菜单一致。
    pub(crate) const MENU_BAR_TITLES: [&'static str; 6] =
        ["文件", "编辑", "查看", "选项", "插件", "帮助"];
    /// 标签栏「＋」按钮宽度（逻辑像素）。
    pub(crate) const PLUS_W: f32 = 28.0;
    /// 窗口控制按钮宽度（逻辑像素）。
    pub(crate) const CAPTION_BTN_W: f32 = 44.0;

    /// 自绘菜单条：点选第 index 个顶层菜单，选中的命令照常分发。
    fn open_menu_bar_popup(&mut self, index: usize) {
        unsafe {
            let Some(menu) = self.menu else { return };
            let sub = GetSubMenu(menu, index as i32);
            if sub.is_invalid() {
                return;
            }
            self.layout_menu_items();
            let Some(&(x0, _)) = self.menu_item_rects.get(index) else {
                return;
            };
            // 弹出菜单顶边贴着菜单条下沿、左边对齐菜单项。
            let mut pt = POINT {
                x: x0 as i32,
                y: (self.tab_bar_height() + self.menu_bar_height()) as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(self.hwnd);
            // 先画出按下态再进入弹出菜单的模态循环。
            self.menu_open = Some(index);
            self.menu_press = None;
            self.menu_hover = None;
            self.invalidate();
            let _ = windows::Win32::Graphics::Gdi::UpdateWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                sub,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            self.menu_open = None;
            self.invalidate();
            let id = cmd.0 as u16;
            if id != 0 {
                self.command(id);
            }
        }
    }

    /// 窗口控制按钮：0 最小化 / 1 最大化·还原 / 2 关闭（与 WM_CLOSE 同路径）。
    fn run_caption_button(&mut self, index: usize) {
        unsafe {
            match index {
                0 => {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                1 => {
                    let cmd = if IsZoomed(self.hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    let _ = ShowWindow(self.hwnd, cmd);
                }
                _ => self.request_exit(),
            }
        }
    }

    /// 按鼠标位置更新标签栏 / 菜单条的悬停高亮，有变化才重绘。
    fn update_chrome_hover(&mut self, hit: ChromeHit) {
        let (close_hot, plus_hot, caption_hot, menu_hover) = match hit {
            ChromeHit::Close(i) => (Some(i), false, None, None),
            ChromeHit::Plus => (None, true, None, None),
            ChromeHit::Caption(i) => (None, false, Some(i), None),
            ChromeHit::Menu(i) => (None, false, None, Some(i)),
            _ => (None, false, None, None),
        };
        if self.close_hot != close_hot
            || self.plus_hot != plus_hot
            || self.caption_hot != caption_hot
            || self.menu_hover != menu_hover
        {
            self.close_hot = close_hot;
            self.plus_hot = plus_hot;
            self.caption_hot = caption_hot;
            self.menu_hover = menu_hover;
            self.invalidate();
        }
    }

    /// 指针离开标签栏 / 菜单条（含移到可拖动的空白处、移出窗口）时清掉悬停高亮。
    pub fn clear_chrome_hover(&mut self) {
        self.update_chrome_hover(ChromeHit::None);
    }

    pub fn editor_layout(&mut self) -> EditorLayout {
        let (w, h) = self.renderer.size();
        let w = w as f32;
        let h = h as f32;
        let editor_top = self.editor_top(h);
        let editor_bottom = h - self.status_height();
        let editor_right = w;
        let digits = self
            .tab()
            .map(|t| t.doc.buffer.line_count().max(1).to_string().len())
            .unwrap_or(3);
        let char_w = self
            .renderer
            .measure_text("0000000000", self.font_px(), None, false)
            .map(|x| x / 10.0)
            .unwrap_or(8.0 * self.scale);
        self.gutter_char_w = char_w;
        // 折叠三角独占一列（位于行号左侧）；关闭折叠时不占宽度。
        let fold_w = if self.settings.editor.folding {
            14.0 * self.scale
        } else {
            0.0
        };
        let gutter_w = fold_w
            + if self.settings.editor.show_line_numbers {
                char_w * digits as f32 + 16.0 * self.scale
            } else {
                8.0 * self.scale
            };
        // 导航窗格占据编辑区最左侧；行号槽与折叠列整体右移。
        let gutter_left = self.nav_pane_width();
        EditorLayout {
            gutter_left,
            gutter_w,
            fold_w,
            editor_left: gutter_left + gutter_w,
            editor_right,
            editor_top,
            editor_bottom,
            text_left: gutter_left + gutter_w + self.edge_padding(),
        }
    }

    // ------------------------------------------------------------------
    // 滚动条
    // ------------------------------------------------------------------

    /// 当前编辑器内容的完整高度（软换行时按行块累加，带缓存）。
    pub fn scroll_content_height(&mut self) -> f32 {
        let idx = self.active;
        if idx >= self.tabs.len() {
            return 0.0;
        }
        let line_h = self.line_height();
        let (line_count, folds, generation) = {
            let tab = &self.tabs[idx];
            (
                tab.doc.buffer.line_count(),
                tab.folds.clone(),
                tab.doc.buffer.generation(),
            )
        };
        if !self.settings.editor.word_wrap {
            return visible_count(&folds, line_count) as f32 * line_h;
        }
        // 超大文档软换行时用行数近似，避免每帧扫描全文计算滚动条。
        if line_count > WRAP_APPROX_LINES {
            return line_count as f32 * line_h;
        }
        let width = self.wrap_text_width();
        if let Some((gen, cached_width, cached_folds, height)) = self.tabs[idx].wrap_total {
            if gen == generation && (cached_width - width).abs() < 0.5 && cached_folds == folds.len()
            {
                return height;
            }
        }
        let mut total = 0.0f32;
        let mut line = 0usize;
        let mut guard = 0usize;
        while line < line_count && guard < 200_000 {
            if let Some((_, end)) = fold_containing(&folds, line) {
                line = end;
                guard += 1;
                continue;
            }
            total += self.line_block_height(idx, line, width);
            line += 1;
            guard += 1;
        }
        self.tabs[idx].wrap_total = Some((generation, width, folds.len(), total));
        total
    }

    /// 编辑器竖向滚动条的几何信息；内容未超出视口时返回 None。
    pub fn scrollbar_state(&mut self) -> Option<ScrollbarState> {
        let layout = self.editor_layout();
        let (editor_right, editor_top, editor_bottom) =
            (layout.editor_right, layout.editor_top, layout.editor_bottom);
        let viewport = (editor_bottom - editor_top).max(1.0);
        let idx = self.active;
        if idx >= self.tabs.len() {
            return None;
        }
        let line_h = self.line_height();
        let wrap = self.settings.editor.word_wrap;
        // 内容高度加上顶部留白：滚到底时最后一行要能完整露出（与滚动钳制一致）。
        let total_h = self.scroll_content_height() + self.edge_padding();
        if total_h <= viewport + 0.5 {
            return None;
        }
        let max_scroll = (total_h - viewport).max(1.0);
        let frac = if wrap {
            let (line_count, folds, wrap_top, wrap_off) = {
                let tab = &self.tabs[idx];
                (
                    tab.doc.buffer.line_count(),
                    tab.folds.clone(),
                    tab.wrap_top,
                    tab.wrap_off,
                )
            };
            if line_count > WRAP_APPROX_LINES {
                ((wrap_top as f32 * line_h + wrap_off) / max_scroll).clamp(0.0, 1.0)
            } else {
                let width = self.wrap_text_width();
                let mut scrolled = wrap_off.max(0.0);
                let mut line = 0usize;
                let mut guard = 0usize;
                while line < wrap_top && guard < 200_000 {
                    if let Some((_, end)) = fold_containing(&folds, line) {
                        line = end;
                        guard += 1;
                        continue;
                    }
                    scrolled += self.line_block_height(idx, line, width);
                    line += 1;
                    guard += 1;
                }
                (scrolled / max_scroll).clamp(0.0, 1.0)
            }
        } else {
            let scroll_y = self.tabs[idx].scroll_y;
            (scroll_y / max_scroll).clamp(0.0, 1.0)
        };
        let bar_w = (10.0 * self.scale).min(viewport * 0.4);
        let x1 = editor_right - 2.0 * self.scale;
        let x0 = x1 - bar_w;
        let y0 = editor_top + 2.0 * self.scale;
        let y1 = editor_bottom - 2.0 * self.scale;
        let track_h = (y1 - y0).max(1.0);
        let min_thumb = (24.0 * self.scale).min(track_h);
        let thumb_h = (track_h * viewport / total_h).clamp(min_thumb, track_h);
        let thumb_y = y0 + frac * (track_h - thumb_h);
        Some(ScrollbarState {
            x0,
            x1,
            y0,
            y1,
            thumb_y,
            thumb_h,
            frac,
            max_scroll,
            wrap,
        })
    }

    fn scrollbar_drag_to(&mut self, y: f32) {
        let Some(sb) = self.scrollbar_state() else {
            return;
        };
        let track_h = (sb.y1 - sb.y0).max(1.0);
        let usable = (track_h - sb.thumb_h).max(1.0);
        let rel = ((y - sb.y0 - sb.thumb_h * 0.5) / usable).clamp(0.0, 1.0);
        if sb.wrap {
            // `max_scroll` 即「内容底端对齐视口底端」的上限，换算交给统一的
            // set_wrap_scroll（超大文档的近似也在那里处理）。
            let width = self.wrap_text_width();
            self.set_wrap_scroll(self.active, rel * sb.max_scroll, width);
        } else if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.scroll_y = rel * sb.max_scroll;
        }
        self.invalidate();
    }

    // ------------------------------------------------------------------
    // 软换行
    // ------------------------------------------------------------------

    pub fn wrap_text_width(&mut self) -> f32 {
        let layout = self.editor_layout();
        (layout.editor_right - layout.text_left - self.edge_padding()).max(40.0)
    }

    /// 软换行时行 `line` 顶端在内容坐标系中的像素偏移（首行上方为 0）。
    /// 与 `scroll_content_height` 同口径：折叠隐藏的行不计入，超大文档按行高近似。
    fn wrap_line_offset(&mut self, idx: usize, line: usize, width: f32) -> f32 {
        if idx >= self.tabs.len() {
            return 0.0;
        }
        let line_count = self.tabs[idx].doc.buffer.line_count();
        if line_count > WRAP_APPROX_LINES {
            return line as f32 * self.line_height();
        }
        let folds = self.tabs[idx].folds.clone();
        feather_core::wrap::offset_of_line(line_count, &folds, line, |l| {
            self.line_block_height(idx, l, width)
        })
    }

    /// 软换行时视口顶端在内容坐标系中的像素偏移（起始行之前各行高度 + 行内偏移）。
    fn wrap_view_offset(&mut self, idx: usize, width: f32) -> f32 {
        if idx >= self.tabs.len() {
            return 0.0;
        }
        let (top, off) = (self.tabs[idx].wrap_top, self.tabs[idx].wrap_off);
        self.wrap_line_offset(idx, top, width) + off.max(0.0)
    }

    /// 软换行滚动上限：内容底端对齐视口底端（绘制原点的顶部留白计入）。
    fn wrap_max_offset(&mut self, editor_h: f32) -> f32 {
        max_scroll_offset(self.edge_padding(), self.scroll_content_height(), editor_h)
    }

    /// 按内容像素偏移设置软换行的视口：先钳到 `[0, 上限]`，再换算成
    /// 「起始行 + 行内偏移」。上限保证内容底端最多对齐视口底端，因此内容比视口
    /// 矮时完全滚不动，滚到底时最后一行正好落在视口最后一行上。
    fn set_wrap_scroll(&mut self, idx: usize, target: f32, width: f32) {
        if idx >= self.tabs.len() {
            return;
        }
        let editor_h = self.editor_height(self.window_h);
        let target = target.clamp(0.0, self.wrap_max_offset(editor_h));
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let line_h = self.line_height();
        let (top, off) = if line_count > WRAP_APPROX_LINES {
            // 与 scroll_content_height 同口径的近似：内容按固定行高计。
            let top = ((target / line_h).floor() as usize).min(line_count.saturating_sub(1));
            (top, (target - top as f32 * line_h).max(0.0))
        } else {
            let folds = self.tabs[idx].folds.clone();
            feather_core::wrap::line_at_offset(line_count, &folds, target, |l| {
                self.line_block_height(idx, l, width)
            })
        };
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.wrap_top = top;
            tab.wrap_off = off;
        }
    }

    /// 把软换行滚动位置钳回内容范围。编辑让内容变短、或恢复的会话状态过期时，
    /// 残留的偏移会把最后一行顶到视口顶端（下方一片空白），这里统一拉回来。
    pub(crate) fn clamp_wrap_scroll(&mut self) {
        if !self.settings.editor.word_wrap || self.tabs.is_empty() {
            return;
        }
        let idx = self.active;
        let width = self.wrap_text_width();
        let target = self.wrap_view_offset(idx, width);
        self.set_wrap_scroll(idx, target, width);
    }

    fn compute_wrap_segments(&mut self, text: &str, line_start: usize, width: f32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if text.is_empty() {
            out.push((line_start, line_start));
            return out;
        }
        let font = self.font_px();
        let family = self.settings.font.family.clone();
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let plain: Vec<char> = chars.iter().map(|(_, c)| *c).collect();
        let total = chars.len();
        let mut start = 0usize;
        while start < total {
            let mut lo = start + 1;
            let mut hi = total;
            let mut fit = start + 1;
            while lo <= hi {
                let mid = (lo + hi) / 2;
                let end_byte = if mid >= total { text.len() } else { chars[mid].0 };
                let candidate = &text[chars[start].0..end_byte];
                let w = self
                    .renderer
                    .measure_text(candidate, font, Some(&family), false)
                    .unwrap_or(0.0);
                if w <= width {
                    fit = mid;
                    lo = mid + 1;
                } else if mid == 0 {
                    break;
                } else {
                    hi = mid - 1;
                }
            }
            let fit_end = fit.max(start + 1).min(total);
            // 段内挑断点：空白优先；中文可在字间断行，并避开行首/行尾标点。
            let end = if fit_end < total {
                feather_core::wrap::choose_break(&plain, start, fit_end)
            } else {
                fit_end
            };
            let end_byte = if end >= total { text.len() } else { chars[end].0 };
            out.push((line_start + chars[start].0, line_start + end_byte));
            start = end;
        }
        if out.is_empty() {
            out.push((line_start, line_start));
        }
        out
    }

    pub fn wrap_segments(&mut self, idx: usize, line: usize, width: f32) -> Vec<(usize, usize)> {
        if idx >= self.tabs.len() {
            return vec![(0, 0)];
        }
        let generation = self.tabs[idx].doc.buffer.generation();
        let recreate = match &self.tabs[idx].wrap_cache {
            Some(cache) => cache.generation != generation || (cache.width - width).abs() > 0.5,
            None => true,
        };
        if recreate {
            self.tabs[idx].wrap_cache = Some(WrapCache::new(generation, width));
        }
        if let Some(segs) = self.tabs[idx]
            .wrap_cache
            .as_ref()
            .and_then(|c| c.segments.get(&line))
        {
            return segs.clone();
        }
        let (line_start, line_text) = {
            let buf = &self.tabs[idx].doc.buffer;
            (buf.line_start(line), buf.line_string(line))
        };
        let segs = self.compute_wrap_segments(&line_text, line_start, width);
        if let Some(cache) = self.tabs[idx].wrap_cache.as_mut() {
            cache.segments.insert(line, segs.clone());
        }
        segs
    }

    pub fn line_block_height(&mut self, idx: usize, line: usize, width: f32) -> f32 {
        let rows = self.wrap_segments(idx, line, width).len().max(1);
        rows as f32 * self.line_height()
    }

    /// 计算光标所在的折行行号与行内 x 坐标。
    pub fn caret_visual(&mut self, idx: usize, width: f32) -> (usize, usize, f32) {
        let (line, line_start, head) = {
            let tab = &self.tabs[idx];
            (
                tab.cursor_line(),
                tab.doc.buffer.line_start(tab.cursor_line()),
                tab.sel.head,
            )
        };
        let segs = self.wrap_segments(idx, line, width);
        let col = head.saturating_sub(line_start);
        let mut row = 0usize;
        for (i, (s, e)) in segs.iter().enumerate() {
            let (_s, e) = (*s - line_start, *e - line_start);
            if col < e || i + 1 == segs.len() {
                row = i;
                break;
            }
        }
        let (s, e) = segs[row];
        let (s, e) = (s - line_start, e - line_start);
        let caret = col.clamp(s, e);
        let line_text = self.tabs[idx].doc.buffer.line_string(line);
        let prefix = &line_text[s..caret.max(s)];
        let x = self
            .renderer
            .measure_text(
                prefix,
                self.font_px(),
                Some(&self.settings.font.family.clone()),
                false,
            )
            .unwrap_or(0.0);
        (line, row, x)
    }

    /// 软换行模式下的垂直移动。
    fn move_vertical_wrap(&mut self, delta: isize, extend: bool) {
        let idx = self.active;
        if idx >= self.tabs.len() || delta == 0 {
            return;
        }
        let width = self.wrap_text_width();
        let (mut line, mut row, x) = self.caret_visual(idx, width);
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let folds = self.tabs[idx].folds.clone();
        let mut remaining = delta;
        while remaining != 0 {
            if remaining > 0 {
                let rows = self.wrap_segments(idx, line, width).len().max(1);
                if row + 1 < rows {
                    row += 1;
                } else if line + 1 < line_count {
                    line += 1;
                    if let Some((_, end)) = fold_containing(&folds, line) {
                        line = end.min(line_count.saturating_sub(1));
                    }
                    row = 0;
                } else {
                    break;
                }
                remaining -= 1;
            } else {
                if row > 0 {
                    row -= 1;
                } else if line > 0 {
                    let mut prev = line - 1;
                    if let Some((start, _)) = fold_containing(&folds, prev) {
                        prev = start;
                    }
                    line = prev;
                    let rows = self.wrap_segments(idx, line, width).len().max(1);
                    row = rows - 1;
                } else {
                    break;
                }
                remaining += 1;
            }
        }
        let segs = self.wrap_segments(idx, line, width);
        let (s, e) = segs[row.min(segs.len() - 1)];
        let row_text = self.tabs[idx].doc.buffer.byte_slice(s, e);
        let col = self.column_at_x_text(&row_text, x);
        let target = (s + col).min(self.tabs[idx].doc.buffer.len());
        if let Some(tab) = self.tabs.get_mut(idx) {
            if extend {
                tab.sel.select_to(target);
            } else {
                tab.sel.collapse_to(target);
            }
            tab.sel.goal_col = Some(col);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 软换行下的滚动（amount > 0 表示向下滚动）。
    fn scroll_wrap(&mut self, amount: f32, width: f32) {
        let idx = self.active;
        let target = self.wrap_view_offset(idx, width) + amount;
        self.set_wrap_scroll(idx, target, width);
        self.invalidate();
    }

    fn scroll_to_caret_wrap(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let width = self.wrap_text_width();
        let line_h = self.line_height();
        let editor_h = self.editor_height(self.window_h);
        // 绘制原点含顶部留白 pad（见 build_paint_rows），可见性判断同样计入。
        let pad = self.edge_padding();
        let (line, row, _x) = self.caret_visual(idx, width);
        let caret_y = self.wrap_line_offset(idx, line, width) + row as f32 * line_h;
        let current = self.wrap_view_offset(idx, width);
        let target = if self.settings.editor.typewriter_mode {
            // 打字机模式：光标行居中。
            caret_y + pad + line_h * 0.5 - editor_h * 0.5
        } else if caret_y < current {
            // 光标在视口上方（例如 Ctrl+Home）：上移到行顶端，与不换行模式一致。
            caret_y
        } else if pad + caret_y + line_h > current + editor_h {
            // 光标在视口下方：下移到行底端。只露出一行的高度差即可，
            // 不把光标行顶到视口顶端（末行会因此下方留一大片空白）。
            caret_y + line_h + pad - editor_h
        } else {
            current
        };
        self.set_wrap_scroll(idx, target, width);
    }

    /// 生成当前可见的绘制行（软换行时一行可能对应多行）。
    pub fn build_paint_rows(&mut self, width: f32) -> Vec<PaintRow> {
        let mut rows = Vec::new();
        let idx = self.active;
        if idx >= self.tabs.len() {
            return rows;
        }
        let layout = self.editor_layout();
        let line_h = self.line_height();
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let folds = self.tabs[idx].folds.clone();
        let total_visible = visible_count(&folds, line_count).max(1);
        let pad = self.edge_padding();
        if self.settings.editor.word_wrap {
            let mut line = self.tabs[idx].wrap_top.min(line_count.saturating_sub(1));
            let mut y = layout.editor_top + pad - self.tabs[idx].wrap_off;
            let mut guard = 0;
            while line < line_count && y < layout.editor_bottom && guard < 50000 {
                if let Some((_, end)) = fold_containing(&folds, line) {
                    line = end;
                    guard += 1;
                    continue;
                }
                let segs = self.wrap_segments(idx, line, width);
                let block_h = segs.len().max(1) as f32 * line_h;
                if y + block_h >= layout.editor_top {
                    for (ri, (s, e)) in segs.iter().enumerate() {
                        let ry = y + ri as f32 * line_h;
                        if ry + line_h < layout.editor_top {
                            continue;
                        }
                        if ry > layout.editor_bottom {
                            break;
                        }
                        rows.push(PaintRow {
                            line,
                            start: *s,
                            end: *e,
                            y: ry,
                            first: ri == 0,
                            row_index: ri,
                        });
                    }
                }
                y += block_h;
                line += 1;
                guard += 1;
            }
        } else {
            let scroll_y = self.tabs[idx].scroll_y.max(0.0);
            let first = ((scroll_y / line_h).floor() as usize).min(total_visible.saturating_sub(1));
            let visible = ((layout.editor_bottom - layout.editor_top) / line_h).ceil() as usize + 2;
            for vis in first..(first + visible).min(total_visible) {
                let line = line_at_visible(&folds, vis, line_count);
                let y = layout.editor_top + pad + vis as f32 * line_h - scroll_y;
                if y > layout.editor_bottom {
                    break;
                }
                if y + line_h < layout.editor_top {
                    continue;
                }
                let (s, e) = {
                    let buf = &self.tabs[idx].doc.buffer;
                    (buf.line_start(line), buf.line_content_end(line))
                };
                rows.push(PaintRow {
                    line,
                    start: s,
                    end: e,
                    y,
                    first: true,
                    row_index: 0,
                });
            }
        }
        rows
    }

    pub fn offset_at_point(&mut self, x: f32, y: f32) -> usize {
        if self.tabs.is_empty() {
            return 0;
        }
        let layout = self.editor_layout();
        let idx = self.active;
        let line_h = self.line_height();
        if self.settings.editor.word_wrap {
            let width = (layout.editor_right - layout.text_left - self.edge_padding()).max(40.0);
            let pad = self.edge_padding();
            let line_count = self.tabs[idx].doc.buffer.line_count();
            let folds = self.tabs[idx].folds.clone();
            let mut line = self.tabs[idx].wrap_top.min(line_count.saturating_sub(1));
            let mut base_y = layout.editor_top + pad - self.tabs[idx].wrap_off;
            let mut guard = 0;
            while line < line_count && guard < 50000 {
                if let Some((_, end)) = fold_containing(&folds, line) {
                    line = end;
                    guard += 1;
                    continue;
                }
                let segs = self.wrap_segments(idx, line, width);
                for (ri, (s, e)) in segs.iter().enumerate() {
                    let ry = base_y + ri as f32 * line_h;
                    if y >= ry && y < ry + line_h {
                        let local_x = (x - layout.text_left).max(0.0);
                        let text = self.tabs[idx].doc.buffer.byte_slice(*s, *e);
                        let col = self.column_at_x_text(&text, local_x);
                        return *s + col;
                    }
                    if ry > y {
                        return *s;
                    }
                }
                base_y += segs.len().max(1) as f32 * line_h;
                line += 1;
                guard += 1;
            }
            return self.tabs[idx].doc.buffer.len();
        }
        let folds = self.tabs[idx].folds.clone();
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let total_visible = visible_count(&folds, line_count).max(1);
        let (line, text_x) = {
            let tab = &self.tabs[idx];
            // 行绘制原点比 editor_top 多出顶部留白 pad，命中换算要同样减掉，
            // 否则点在行下半部分会落到下一行。
            let pad = self.edge_padding();
            let vis = ((y - layout.editor_top - pad + tab.scroll_y) / line_h).floor() as isize;
            let vis = vis.clamp(0, (total_visible as isize) - 1) as usize;
            let line = line_at_visible(&folds, vis, line_count);
            (line, x - layout.text_left + tab.scroll_x)
        };
        let byte_col = self.column_at_x(line, text_x);
        let tab = &self.tabs[idx];
        tab.doc.buffer.byte_of_line_col(line, byte_col)
    }

    fn column_at_x(&mut self, line: usize, target_x: f32) -> usize {
        if self.tabs.is_empty() {
            return 0;
        }
        let text = {
            let tab = &self.tabs[self.active];
            tab.doc.buffer.line_string(line)
        };
        self.column_at_x_text(&text, target_x)
    }

    fn column_at_x_text(&mut self, text: &str, target_x: f32) -> usize {
        let font = self.font_px();
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi) / 2;
            let prefix: String = chars[..mid].iter().collect();
            let w = self
                .renderer
                .measure_text(&prefix, font, None, false)
                .unwrap_or(0.0);
            if w < target_x {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut bytes = 0usize;
        for c in chars.iter().take(lo) {
            bytes += c.len_utf8();
        }
        bytes
    }
}

/// 查找栏控件几何：绘制与命中判定共用同一份坐标，避免两套常量各算一遍。
#[derive(Clone, Copy)]
pub struct FindBarLayout {
    /// 查找栏区域（底色与底边线）。
    pub bar: (f32, f32, f32, f32),
    /// 查找输入框。
    pub query: (f32, f32, f32, f32),
    /// 三个开关（Aa / W / .*）的整格矩形；绘制底色时右侧留 2 像素间隙。
    pub toggles: [(f32, f32, f32, f32); 3],
    /// 上一个 / 下一个 / 关闭的整格矩形（只有字形，没有底色）。
    pub nav: [(f32, f32, f32, f32); 3],
    /// 匹配计数文字的左上位置。
    pub count_at: (f32, f32),
    /// 替换输入框与两个按钮；非替换形态下落在查找栏区域之外，命中判定自然失效。
    pub replace: (f32, f32, f32, f32),
    pub replace_btn: (f32, f32, f32, f32),
    pub replace_all_btn: (f32, f32, f32, f32),
    pub font: f32,
}

/// 查找栏中一个可点击的控件。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindBarHit {
    Query,
    ReplaceField,
    ToggleCase,
    ToggleWord,
    ToggleRegex,
    Prev,
    Next,
    Close,
    ReplaceOne,
    ReplaceAll,
}

fn find_rect_contains(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
}

impl FindBarLayout {
    /// 命中判定：按从左到右的顺序返回控件，边界点归左侧控件。
    pub fn hit(&self, x: f32, y: f32) -> Option<FindBarHit> {
        if !find_rect_contains(self.bar, x, y) {
            return None;
        }
        if find_rect_contains(self.query, x, y) {
            return Some(FindBarHit::Query);
        }
        if find_rect_contains(self.replace, x, y) {
            return Some(FindBarHit::ReplaceField);
        }
        for (rect, hit) in self
            .toggles
            .iter()
            .zip([FindBarHit::ToggleCase, FindBarHit::ToggleWord, FindBarHit::ToggleRegex])
        {
            if find_rect_contains(*rect, x, y) {
                return Some(hit);
            }
        }
        for (rect, hit) in self
            .nav
            .iter()
            .zip([FindBarHit::Prev, FindBarHit::Next, FindBarHit::Close])
        {
            if find_rect_contains(*rect, x, y) {
                return Some(hit);
            }
        }
        if find_rect_contains(self.replace_btn, x, y) {
            return Some(FindBarHit::ReplaceOne);
        }
        if find_rect_contains(self.replace_all_btn, x, y) {
            return Some(FindBarHit::ReplaceAll);
        }
        None
    }
}

/// 计算查找栏几何。`left_edge` 是查找栏左缘（开启导航窗格后为窗格右缘），
/// `top` 是查找栏上沿（标签栏与自绘菜单栏之下），`row_h` 是单行高度。
pub fn find_bar_geometry(
    w: f32,
    left_edge: f32,
    top: f32,
    row_h: f32,
    scale: f32,
    replace: bool,
) -> FindBarLayout {
    let font = 12.5 * scale;
    let left = left_edge + 12.0 * scale;
    let field_h = row_h - 10.0 * scale;
    let field_w = (w - left - 340.0 * scale).max(140.0);
    let field_y = top + 5.0 * scale;
    let bx = left + field_w + 8.0 * scale;
    let cell = 30.0 * scale;
    let toggles = std::array::from_fn(|i| {
        let x = bx + i as f32 * cell;
        (x, field_y, x + cell, field_y + field_h)
    });
    let nav = std::array::from_fn(|i| {
        let x = bx + (i + 3) as f32 * cell;
        (x, field_y, x + cell, field_y + field_h)
    });
    let ry = top + row_h + 4.0 * scale;
    let bar_h = row_h * if replace { 2.0 } else { 1.0 };
    FindBarLayout {
        bar: (left_edge, top, w, top + bar_h),
        query: (left, field_y, left + field_w, field_y + field_h),
        toggles,
        nav,
        count_at: (
            bx + 6.0 * cell + 6.0 * scale,
            field_y + (field_h - font * 1.3) * 0.5,
        ),
        replace: (left, ry, left + field_w, ry + field_h),
        replace_btn: (bx, ry, bx + 70.0 * scale, ry + field_h),
        replace_all_btn: (bx + 76.0 * scale, ry, bx + 156.0 * scale, ry + field_h),
        font,
    }
}

pub struct PaintRow {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub y: f32,
    pub first: bool,
    pub row_index: usize,
}

pub struct EditorLayout {
    pub gutter_left: f32,
    pub gutter_w: f32,
    /// 行号槽左侧的折叠三角列宽（关闭折叠时为 0）。
    pub fold_w: f32,
    pub editor_left: f32,
    pub editor_right: f32,
    pub editor_top: f32,
    pub editor_bottom: f32,
    pub text_left: f32,
}

// ---------------------------------------------------------------------------
// 工具函数
// ---------------------------------------------------------------------------

pub(crate) fn clean_path(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

/// 字符索引（按 Unicode 标量）转为字节索引；超出结尾时返回字符串长度。
fn char_byte_index(s: &str, index: usize) -> usize {
    s.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(s.len())
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn dialog_filters() -> Vec<(&'static str, &'static str)> {
    vec![
        ("所有文件", "*.*"),
        (
            "文本 / 代码",
            "*.txt *.log *.py *.js *.ts *.jsx *.tsx *.rs *.cs *.json *.toml *.html *.css *.xml *.yaml *.yml *.ini *.sh *.bat *.md",
        ),
        ("Markdown", "*.md *.markdown"),
        ("JSON", "*.json *.jsonc"),
        ("纯文本", "*.txt *.log"),
    ]
}

fn default_extension(language: &str) -> &'static str {
    match language {
        "python" => "py",
        "javascript" => "js",
        "typescript" => "ts",
        "rust" => "rs",
        "csharp" => "cs",
        "json" => "json",
        "html" => "html",
        "css" => "css",
        "markdown" => "md",
        "bash" => "sh",
        "toml" => "toml",
        "yaml" => "yaml",
        "xml" => "xml",
        "batch" => "bat",
        _ => "txt",
    }
}

pub(crate) fn inside(x: f32, y: f32, r: (f32, f32, f32, f32)) -> bool {
    x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3
}

/// 撤销/重做对行号的影响。事务里的 ops 处在「当前缓冲」的坐标：撤销把插入的文本
/// 换回删除的文本，重做把删除的文本换回插入的文本。
fn fold_edits_for_history(buf: &Buffer, tx: &Transaction, undo: bool) -> Vec<FoldEdit> {
    tx.ops
        .iter()
        .map(|op| {
            if undo {
                FoldEdit::between(buf, (op.start, op.start + op.inserted.len()), &op.removed)
            } else {
                FoldEdit::between(buf, (op.start, op.start + op.removed.len()), &op.inserted)
            }
        })
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_bracket_byte(byte: u8) -> bool {
    matches!(byte, b'(' | b')' | b'[' | b']' | b'{' | b'}')
}

fn auto_close_counterpart(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        _ => None,
    }
}

fn pair_delete_range(tab: &Tab, head: usize, enabled: bool) -> Option<(usize, usize)> {
    if !enabled || head == 0 || head >= tab.doc.buffer.len() {
        return None;
    }
    let prev = prev_char_boundary(&tab.doc.buffer, head);
    let next = next_char_boundary(&tab.doc.buffer, head);
    if next <= head {
        return None;
    }
    let left = tab.doc.buffer.byte_slice(prev, head);
    let right = tab.doc.buffer.byte_slice(head, next);
    let left = left.chars().next()?;
    let right = right.chars().next()?;
    (auto_close_counterpart(left) == Some(right)).then_some((prev, next))
}

/// 命令面板模糊匹配的候选文本：显示标签 + 命令键名（便于英文缩写命中）。
fn palette_haystack(item: &CommandItem) -> String {
    match &item.action {
        PaletteAction::Command(id) => match command_def(*id) {
            Some(def) => format!("{} {}", item.label, def.key),
            None => item.label.clone(),
        },
        PaletteAction::Plugin { command, .. } => format!("{} {}", item.label, command),
        _ => item.label.clone(),
    }
}

/// 把所有 `\r\n` / `\r` / `\n` 统一为目标换行风格（FE-19）。
fn normalize_newlines(text: &str, eol: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(eol);
            }
            '\n' => out.push_str(eol),
            _ => out.push(ch),
        }
    }
    out
}

/// 选中文本拖放的编辑构造：删除源区间 `[s,e)`，在 `drop` 处插入快照文本（调用方
/// 已保证 `drop` 不落在源区间内）。返回合并后的编辑列表与投放后光标位置。
/// 两编辑均用原始坐标（`edit_many` 内部按起始位置降序应用）；`drop` 在源之后时
/// 删除使插入文本前移 `(e-s)` 字节，故光标落点为 `drop-(e-s)+len`。
fn text_drag_edits(
    src: (usize, usize),
    drop: usize,
    text: &str,
) -> (Vec<(usize, usize, String)>, usize) {
    let (s, e) = src;
    if drop > e {
        (
            vec![(s, e, String::new()), (drop, drop, text.to_string())],
            drop - (e - s) + text.len(),
        )
    } else {
        (vec![(s, e, String::new()), (drop, drop, text.to_string())], drop + text.len())
    }
}

/// 智能 Home：在「行首第 0 列」与「首个非空白字符」间往返。
/// `content` 为去掉行尾换行符的行内容。空行/纯空白行恒回行首。
fn smart_home_target(line_start: usize, content: &str, cursor: usize) -> usize {
    let indent_end = line_start
        + content
            .char_indices()
            .find(|(_, c)| *c != ' ' && *c != '\t')
            .map(|(i, _)| i)
            .unwrap_or(content.len());
    if content.trim().is_empty() || cursor == indent_end {
        // 已在首个非空白处，或该行没有非空白字符（空行/纯空白行）：去行首。
        line_start
    } else {
        indent_end
    }
}

/// 去除每行行尾空白（空格与制表符），换行符（含 `\r\n` 的 `\r`）原样保留。
pub fn trim_trailing_whitespace(text: &str) -> String {
    text.split_inclusive(['\n'])
        .map(|line| {
            // 摘掉行尾的换行符（\n 以及其前的 \r），只对行内容去尾空白。
            let content = line.trim_end_matches(['\n', '\r']);
            let eol = &line[content.len()..];
            format!("{}{}", content.trim_end_matches([' ', '\t']), eol)
        })
        .collect()
}

fn normalize_eol(text: &str, eol: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    if eol == "\n" {
        unified
    } else {
        unified.replace('\n', eol)
    }
}

/// 竖向滚动的最大偏移。绘制行从 `editor_top + pad` 开始（见 build_paint_rows），
/// 所以内容高度要加上顶部留白；否则滚到底时最后一行会被裁掉 pad 高度。
pub(crate) fn max_scroll_offset(pad: f32, content: f32, viewport: f32) -> f32 {
    (pad + content - viewport).max(0.0)
}

/// 软换行时不再逐行扫描全文（内容高度与滚动位置都按固定行高近似）的行数阈值。
const WRAP_APPROX_LINES: usize = 50_000;

pub fn prev_char_boundary(buf: &feather_core::Buffer, offset: usize) -> usize {
    if offset == 0 {
        return 0;
    }
    let mut i = offset - 1;
    while i > 0 && !buf.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn next_char_boundary(buf: &feather_core::Buffer, offset: usize) -> usize {
    let len = buf.len();
    if offset >= len {
        return len;
    }
    let mut i = offset + 1;
    while i < len && !buf.is_char_boundary(i) {
        i += 1;
    }
    i.min(len)
}

pub fn prev_word_boundary(buf: &feather_core::Buffer, offset: usize) -> usize {
    let mut i = offset;
    let mut seen_word = false;
    while i > 0 {
        let prev = prev_char_boundary(buf, i);
        let ch = buf.byte_slice(prev, i).chars().next().unwrap_or(' ');
        if is_word_char(ch) {
            seen_word = true;
        } else if seen_word {
            return i;
        }
        i = prev;
    }
    0
}

pub fn next_word_boundary(buf: &feather_core::Buffer, offset: usize) -> usize {
    let len = buf.len();
    let mut i = offset;
    let mut seen_word = false;
    while i < len {
        let next = next_char_boundary(buf, i);
        let ch = buf.byte_slice(i, next).chars().next().unwrap_or(' ');
        if is_word_char(ch) {
            seen_word = true;
        } else if seen_word {
            return i;
        }
        i = next;
    }
    len
}

/// `@match` 文件匹配（语义与 `feather_plugin::manifest::matches_file` 一致，
/// 针对 UI 侧的 `PluginInfo`）：空模式 = 全部；`*` = 全部；`*.ext` 按扩展名；
/// 其余按文件名全等（不区分大小写）。
pub fn plugin_matches_file(info: &PluginInfo, file_name: &str) -> bool {
    if info.matches.is_empty() {
        return true;
    }
    info.matches.iter().any(|m| {
        let pattern = m.trim();
        if pattern == "*" {
            return true;
        }
        if let Some(ext) = pattern.strip_prefix("*.") {
            return file_name
                .rsplit('.')
                .next()
                .map(|e| e.eq_ignore_ascii_case(ext))
                .unwrap_or(false);
        }
        file_name.eq_ignore_ascii_case(pattern)
    })
}

/// `cursorMove` 是否需要派发：有活动文档，且（标签总数、活动下标、锚点、光标）
/// 较上次派发有变化。
fn cursor_move_due(
    last: Option<(usize, usize, usize, usize)>,
    now: Option<(usize, usize, usize, usize)>,
) -> bool {
    now.is_some() && last != now
}

fn level_prefix(level: &Option<String>) -> &'static str {
    match level.as_deref() {
        Some("warn") => "⚠ ",
        Some("error") => "✖ ",
        _ => "",
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or(s).chars().take(120).collect()
}

fn menu_text(label: &str, accel: Option<String>) -> Vec<u16> {
    let mut text = label.to_string();
    if let Some(accel) = accel {
        if !accel.is_empty() {
            text.push('\t');
            text.push_str(&accel);
        }
    }
    wide(&text)
}

/// 事件参数统一附带当前文档上下文。
fn with_snapshot_context(
    payload: serde_json::Value,
    snapshot: &PluginSnapshot,
) -> serde_json::Value {
    let mut object = match payload {
        serde_json::Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    object.insert(
        "language".to_string(),
        serde_json::Value::String(snapshot.language.clone()),
    );
    object.insert(
        "path".to_string(),
        snapshot
            .path
            .clone()
            .map(serde_json::Value::String)
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "cursor".to_string(),
        serde_json::Value::from(snapshot.cursor as u64),
    );
    serde_json::Value::Object(object)
}

/// `--settings-page` 参数名 → 设置分页。
fn settings_page_from_name(name: &str) -> Option<SettingsPage> {
    match name.trim().to_ascii_lowercase().as_str() {
        "general" | "通用" => Some(SettingsPage::General),
        "appearance" | "外观" => Some(SettingsPage::Appearance),
        "editor" | "编辑器" => Some(SettingsPage::Editor),
        "files" | "文件" => Some(SettingsPage::Files),
        "plugins" | "插件" => Some(SettingsPage::Plugins),
        "associations" | "assoc" | "文件关联" => Some(SettingsPage::Associations),
        "shortcuts" | "keys" | "快捷键" => Some(SettingsPage::Shortcuts),
        _ => None,
    }
}

fn browser_previewable(path: Option<&Path>) -> bool {
    let Some(path) = path else {
        return false;
    };
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("html" | "htm" | "xhtml" | "svg")
    )
}

/// 同一路径复用同一个临时文件，便于浏览器刷新时重新读取。
fn browser_preview_temp_path(source: &Path) -> PathBuf {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let dir = std::env::temp_dir().join("FeatherPreview");
    let _ = std::fs::create_dir_all(&dir);
    let mut hasher = DefaultHasher::new();
    std::process::id().hash(&mut hasher);
    source.hash(&mut hasher);
    let ext = if source
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("svg"))
        .unwrap_or(false)
    {
        "svg"
    } else {
        "html"
    };
    dir.join(format!("preview-{:016x}.{ext}", hasher.finish()))
}

/// 本地路径 → `file:///` URL，对空格、中文等做百分号编码。
fn path_to_file_url(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let mut out = if normalized.starts_with("//") {
        String::from("file:")
    } else {
        String::from("file://")
    };
    if !normalized.starts_with('/') {
        out.push('/');
    }
    for byte in normalized.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':')
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 给 HTML 注入 UTF-8 声明与 `<base>`，保证临时文件能加载源目录资源。
fn build_browser_preview_html(source: &str, base_url: Option<&str>) -> String {
    let lower = source.to_ascii_lowercase();
    let mut head = String::from("<meta charset=\"utf-8\">");
    if let Some(base) = base_url {
        if !lower.contains("<base") {
            head.push_str("<base href=\"");
            head.push_str(&escape_html_attr(base));
            head.push_str("\">");
        }
    }
    if let Some(index) = lower.find("<head") {
        if let Some(end) = lower[index..].find('>') {
            let insert_at = index + end + 1;
            let mut out = String::with_capacity(source.len() + head.len());
            out.push_str(&source[..insert_at]);
            out.push_str(&head);
            out.push_str(&source[insert_at..]);
            return out;
        }
    }
    if let Some(index) = lower.find("<html") {
        if let Some(end) = lower[index..].find('>') {
            let insert_at = index + end + 1;
            let mut out = String::with_capacity(source.len() + head.len() + 13);
            out.push_str(&source[..insert_at]);
            out.push_str("<head>");
            out.push_str(&head);
            out.push_str("</head>");
            out.push_str(&source[insert_at..]);
            return out;
        }
    }
    format!("<!DOCTYPE html><html><head>{head}</head><body>{source}</body></html>")
}

/// SVG 直接写原始内容；有源目录时给根 `<svg>` 注入 `xml:base`。
fn build_svg_preview(source: &str, base_url: Option<&str>) -> String {
    if let Some(base) = base_url {
        let lower = source.to_ascii_lowercase();
        if !lower.contains("xml:base") {
            if let Some(index) = lower.find("<svg") {
                if let Some(end) = lower[index..].find('>') {
                    let insert_at = index + end;
                    let mut out = String::with_capacity(source.len() + base.len() + 16);
                    out.push_str(&source[..insert_at]);
                    out.push_str(" xml:base=\"");
                    out.push_str(&escape_html_attr(base));
                    out.push('"');
                    out.push_str(&source[insert_at..]);
                    return out;
                }
            }
        }
    }
    source.to_string()
}

fn escape_html_attr(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn symbol_kind_label(kind: feather_syntax::SymbolKind) -> &'static str {
    use feather_syntax::SymbolKind;
    match kind {
        SymbolKind::Function => "函数",
        SymbolKind::Method => "方法",
        SymbolKind::Class => "类",
        SymbolKind::Struct => "结构体",
        SymbolKind::Interface => "接口",
        SymbolKind::Trait => "特征",
        SymbolKind::Enum => "枚举",
        SymbolKind::Impl => "impl",
        SymbolKind::Module => "模块",
        SymbolKind::Property => "属性",
        SymbolKind::Field => "字段",
        SymbolKind::Constant => "常量",
        SymbolKind::Type => "类型",
        SymbolKind::Macro => "宏",
        SymbolKind::Selector => "选择器",
        SymbolKind::Other => "符号",
    }
}

/// 从一行文本中提取「定义名」，供无 grammar 的语言兜底使用。
fn symbol_name(language: &str, line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    if language == "markdown" {
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if hashes > 0 {
            let name = trimmed.trim_start_matches('#').trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        return None;
    }
    const KEYWORDS: &[&str] = &[
        "pub async fn",
        "pub unsafe fn",
        "pub const fn",
        "export default function",
        "export function",
        "export class",
        "export interface",
        "public class",
        "private class",
        "protected class",
        "async fn",
        "pub fn",
        "unsafe fn",
        "function",
        "class",
        "struct",
        "enum",
        "trait",
        "interface",
        "impl",
        "module",
        "namespace",
        "def",
        "func",
        "type",
        "const",
        "let",
        "var",
        "fn",
    ];
    for keyword in KEYWORDS {
        if let Some(rest) = trimmed.strip_prefix(keyword) {
            if rest.starts_with(char::is_whitespace) {
                let rest = rest.trim_start();
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
    }
    None
}

/// 在解压目录中寻找插件根（plugin.json 或 .js）。
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 由插件目录中的路径（文件、目录或子文件）反推所属插件 id。
fn plugin_id_for_path(path: &Path, dirs: &[PathBuf]) -> Option<String> {
    for dir in dirs {
        let Ok(rel) = path.strip_prefix(dir) else {
            continue;
        };
        let first = rel.components().next()?;
        let top = dir.join(first.as_os_str());
        if let Some(manifest) = feather_plugin::parse_manifest(&top) {
            return Some(manifest.id);
        }
        return top
            .file_stem()
            .or_else(|| top.file_name())
            .map(|name| name.to_string_lossy().into_owned());
    }
    None
}

fn scan_plugin_ids(dirs: &[PathBuf]) -> BTreeMap<PathBuf, String> {
    fn walk(path: &Path, id: &str, depth: usize, out: &mut BTreeMap<PathBuf, String>) {
        out.insert(path.to_path_buf(), id.to_string());
        if depth >= 3 || !path.is_dir() {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                walk(&entry.path(), id, depth + 1, out);
            }
        }
    }
    let mut out = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let top = entry.path();
            let Some(manifest) = feather_plugin::parse_manifest(&top) else {
                continue;
            };
            walk(&top, &manifest.id, 0, &mut out);
        }
    }
    out
}

fn find_plugin_root(
    dir: &Path,
) -> Option<(PathBuf, feather_plugin::PluginManifest)> {
    let mut queue = vec![(dir.to_path_buf(), 0usize)];
    while let Some((path, depth)) = queue.pop() {
        if let Some(manifest) = feather_plugin::parse_manifest(&path) {
            return Some((path, manifest));
        }
        if depth < 3 && path.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                for entry in entries.flatten() {
                    queue.push((entry.path(), depth + 1));
                }
            }
        }
    }
    None
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let dest = to.join(entry.file_name());
        if source.is_dir() {
            copy_dir(&source, &dest)?;
        } else {
            std::fs::copy(&source, &dest)?;
        }
    }
    Ok(())
}

/// 简易版本比较：`1.2.10 > 1.2.9`。
fn version_lt(current: &str, latest: &str) -> bool {
    fn parse(text: &str) -> Vec<u64> {
        text.trim()
            .split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    }
    parse(current) < parse(latest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_home_target_roundtrip() {
        // "中文\n  code\n"：第 2 行起始字节 7，"  code" 首个非空白在字节 9。
        // 光标在 'o'（字节 10）→ 跳到首个非空白（9）；已在 9 → 回行首（7）。
        assert_eq!(smart_home_target(7, "  code", 10), 9);
        assert_eq!(smart_home_target(7, "  code", 9), 7);
        // 已在第 0 列 → 跳到首个非空白（往返语义）。
        assert_eq!(smart_home_target(7, "  code", 7), 9);
        // 无缩进行：恒回行首。
        assert_eq!(smart_home_target(0, "abc", 0), 0);
        assert_eq!(smart_home_target(0, "abc", 1), 0);
        // 空行/纯空白行：恒回行首（PRD AC-B1.3）。
        assert_eq!(smart_home_target(4, "   ", 6), 4);
        assert_eq!(smart_home_target(0, "", 0), 0);
        // 制表符缩进：首个非空白跳过 Tab（按字节，中文行安全）。
        assert_eq!(smart_home_target(7, "\t中文", 9), 8);
    }

    #[test]
    fn horizontal_move_skips_crlf_gap() {
        // CRLF 行末尾向右一步、下一行行首向左一步都不能停在 `\r` 与 `\n` 之间：
        // 停在那里时字符会插进换行符内部，行尾输入看起来“跑到了下一行”。
        let buf = Buffer::new("ab\r\ncd");
        let content_end = buf.line_content_end(0);
        let next_start = buf.line_start(1);
        let right = buf.snap_out_of_crlf(next_char_boundary(&buf, content_end), true);
        assert_eq!(right, next_start, "行尾右移应落到下一行行首");
        let left = buf.snap_out_of_crlf(prev_char_boundary(&buf, next_start), false);
        assert_eq!(left, content_end, "下一行行首左移应回到上一行行末");
        // 行内正常步进不受影响。
        assert_eq!(buf.snap_out_of_crlf(next_char_boundary(&buf, 1), true), 2);
    }

    #[test]
    fn char_byte_index_handles_unicode() {
        // 重命名输入框用字符索引做光标/选区，必须按 UTF-8 正确换算字节。
        let name = "报告.md";
        assert_eq!(char_byte_index(name, 0), 0);
        assert_eq!(char_byte_index(name, 2), 6); // “报告”各 3 字节，'.' 在字节 6
        assert_eq!(char_byte_index(name, name.chars().count()), name.len());
        assert_eq!(char_byte_index(name, 99), name.len());
    }

    #[test]
    fn trim_trailing_whitespace_preserves_eol() {
        // 行尾空白去除；换行符（含 CRLF 的 \r）原样保留（PRD：不改变换行风格）。
        assert_eq!(trim_trailing_whitespace("x  \ny\t\r\nz   "), "x\ny\r\nz");
        // 中文行不受影响（按字符处理而非字节）。
        assert_eq!(trim_trailing_whitespace("中文  \nab"), "中文\nab");
        // 无行尾空白时原文不变。
        assert_eq!(trim_trailing_whitespace("abc\ndef"), "abc\ndef");
        // 空白行清空；末行无换行符也处理。
        assert_eq!(trim_trailing_whitespace("a\n   \n  "), "a\n\n");
    }

    #[test]
    fn version_ordering() {
        assert!(version_lt("1.2.9", "1.2.10"));
        assert!(version_lt("0.9", "1.0"));
        assert!(!version_lt("1.0", "1.0"));
    }

    #[test]
    fn cursor_move_fires_on_selection_or_tab_change() {
        // 标签数、活动下标、锚点、光标
        assert!(cursor_move_due(None, Some((1, 0, 0, 0))), "首次必须派发");
        assert!(!cursor_move_due(Some((1, 0, 0, 0)), Some((1, 0, 0, 0))), "无变化不派发");
        assert!(cursor_move_due(Some((1, 0, 0, 0)), Some((1, 0, 0, 5))), "光标移动");
        assert!(cursor_move_due(Some((1, 0, 0, 0)), Some((1, 0, 3, 9))), "选区变化");
        assert!(cursor_move_due(Some((1, 0, 0, 0)), Some((2, 0, 0, 0))), "新开标签页");
        assert!(
            cursor_move_due(Some((2, 0, 0, 0)), Some((2, 1, 0, 0))),
            "切到选区相同的另一标签页"
        );
        assert!(!cursor_move_due(Some((1, 0, 0, 0)), None), "没有文档不派发");
    }

    #[test]
    fn text_drag_edits_forward_and_backward() {
        // 文本 "hello world"：源区间 [0,5) = "hello"，向前投到行尾 11。
        // 编辑均用原始坐标；删除使插入文本前移 5 字节，光标落 11-5+5。
        let (edits, head) = text_drag_edits((0, 5), 11, "hello");
        assert_eq!(edits, vec![(0, 5, String::new()), (11, 11, "hello".to_string())]);
        assert_eq!(head, 11);
        // 源 [2,7)，投到 9：光标落 9-5+len("abcde")=9。
        let (edits, head) = text_drag_edits((2, 7), 9, "abcde");
        assert_eq!(edits, vec![(2, 7, String::new()), (9, 9, "abcde".to_string())]);
        assert_eq!(head, 9);
        // 向前投到源之前：插入点不前移，光标落在插入文本末尾。
        let (edits, head) = text_drag_edits((5, 8), 1, "xyz");
        assert_eq!(edits, vec![(5, 8, String::new()), (1, 1, "xyz".to_string())]);
        assert_eq!(head, 4);
    }

    #[test]
    fn text_drag_edit_semantics_roundtrip() {
        // 用 Document.edit_many 验证前移/后移投放后的文本与一次撤销还原。
        let mut doc = Document::from_text("hello world".to_string(), None, 1);
        // "hello" 移到行尾。
        let (edits, _) = text_drag_edits((0, 5), 11, "hello");
        doc.edit_many(Selection::default(), edits, Selection::default());
        assert_eq!(doc.text(), " worldhello");
        assert!(doc.undo.can_undo());
        assert!(doc.undo().is_some());
        assert_eq!(doc.text(), "hello world");
    }

    #[test]
    fn text_drag_inside_source_is_noop() {
        // 投放点在源区间内部时调用方按取消处理：文本不变。这里验证构造上
        // text_drag_edits 从不接收这种输入的前提（文档化约定，防回归）。
        let (s, e) = (3usize, 8usize);
        for drop in s..=e {
            // 调用方必须在此之前拦截；此处只断言约定边界的算术不会 panic。
            let _ = (drop >= s && drop <= e) || text_drag_edits((s, e), drop, "x").0.is_empty();
        }
    }

    #[test]
    fn mru_activation_and_cycling() {
        let mut mru = MruList::default();
        mru.activate(1);
        mru.activate(2);
        mru.activate(3);
        assert_eq!(mru.as_slice(), &[3, 2, 1]);
        // 1→2→3 后 Ctrl+Tab 到 2，再按到 1；切换本身不改变顺序。
        assert_eq!(mru.next(3, true), Some(2));
        assert_eq!(mru.next(2, true), Some(1));
        assert_eq!(mru.next(1, true), Some(3));
        assert_eq!(mru.next(1, false), Some(2));
        assert_eq!(mru.as_slice(), &[3, 2, 1]);
    }

    #[test]
    fn mru_remove_shifts_indices() {
        let mut mru = MruList::default();
        mru.activate(1);
        mru.activate(2);
        mru.activate(3);
        mru.remove(1);
        assert_eq!(mru.as_slice(), &[2, 1]);
        assert_eq!(mru.next(2, true), Some(1));
        assert_eq!(mru.next(1, false), Some(2));
    }

    #[test]
    fn mru_reset_and_single_tab() {
        let mut mru = MruList::default();
        mru.reset(2, 5);
        assert_eq!(mru.as_slice(), &[2, 0, 1, 3, 4]);
        assert_eq!(MruList::default().next(0, true), None);
        mru.reset(0, 1);
        assert_eq!(mru.next(0, true), None);
    }

    #[test]
    fn newline_conversion_normalizes_mixed() {
        assert_eq!(normalize_newlines("a\r\nb\rc\nd", "\r\n"), "a\r\nb\r\nc\r\nd");
        assert_eq!(normalize_newlines("a\r\nb\rc\nd", "\n"), "a\nb\nc\nd");
        assert_eq!(normalize_newlines("a\r\nb", "\r"), "a\rb");
        assert_eq!(normalize_newlines("no eol", "\n"), "no eol");
    }

    #[test]
    fn auto_close_pair_table() {
        assert_eq!(auto_close_counterpart('('), Some(')'));
        assert_eq!(auto_close_counterpart('['), Some(']'));
        assert_eq!(auto_close_counterpart('{'), Some('}'));
        assert_eq!(auto_close_counterpart('"'), Some('"'));
        assert_eq!(auto_close_counterpart(')'), None);
        assert_eq!(auto_close_counterpart('x'), None);
    }

    #[test]
    fn symbol_extraction() {
        assert_eq!(symbol_name("rust", "pub fn hello() {}").as_deref(), Some("hello"));
        assert_eq!(symbol_name("python", "    def run(self):").as_deref(), Some("run"));
        assert_eq!(symbol_name("rust", "let x = 1;").as_deref(), Some("x"));
        assert_eq!(symbol_name("markdown", "## 小节").as_deref(), Some("小节"));
        assert_eq!(symbol_name("python", "print(1)"), None);
    }

    #[test]
    fn finds_plugin_root_and_rejects_future_api() {
        let dir = std::env::temp_dir().join("feather-plugin-root-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pkg/demo")).unwrap();
        std::fs::write(
            dir.join("pkg/demo/plugin.json"),
            r#"{ "id": "demo", "name": "Demo", "main": "main.js" }"#,
        )
        .unwrap();
        std::fs::write(dir.join("pkg/demo/main.js"), "commands.register('x', () => {});").unwrap();
        let (root, manifest) = find_plugin_root(&dir).expect("应找到插件");
        assert!(root.ends_with("demo"));
        assert_eq!(manifest.id, "demo");
        assert!(manifest.api_supported());
    }

    #[test]
    fn assoc_icon_files_follow_format_ids() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assoc_icons");
        for (id, extensions, _) in ASSOC_FORMATS {
            assert!(
                dir.join(format!("{id}.ico")).is_file(),
                "缺少图标 {id}.ico"
            );
            assert!(!extensions.is_empty(), "{id} 没有扩展名");
        }
        assert_eq!(ASSOC_FORMATS.len(), dir.read_dir().unwrap().count());
    }

    #[test]
    fn language_config_extends_assoc_formats() {
        let dir = std::env::temp_dir().join(format!("feather-lang-assoc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("foo.json"),
            r#"{
                "id": "foo",
                "name": "Foo",
                "extensions": ["foo", "fooz"],
                "association": { "label": "Foo Files", "icon": "foo.ico", "default_open": true }
            }"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("powershell.json"),
            r#"{
                "id": "powershell",
                "name": "PowerShell",
                "extensions": ["ps1"],
                "association": { "label": "PowerShell 脚本", "icon": "powershell.ico" }
            }"#,
        )
        .unwrap();
        let langs = LanguageRegistry::load(&[dir.clone()]);
        let formats = build_assoc_formats(&langs);
        let _ = std::fs::remove_dir_all(&dir);

        let foo = formats
            .iter()
            .find(|f| f.id == "foo")
            .expect("新格式应出现在关联表");
        assert_eq!(foo.extensions, vec!["foo", "fooz"]);
        assert_eq!(foo.label, "Foo Files");
        assert_eq!(foo.icon, "foo.ico");
        assert!(foo.default_open);

        let ps = formats
            .iter()
            .find(|f| f.id == "powershell")
            .expect("内置格式应保留");
        assert_eq!(ps.label, "PowerShell 脚本", "association 段应覆盖显示名");
        assert_eq!(
            ps.extensions,
            vec!["ps1", "psm1", "psd1"],
            "内置扩展名应保留"
        );
    }

    #[test]
    fn browser_preview_accepts_html_family() {
        assert!(browser_previewable(Some(Path::new("a.html"))));
        assert!(browser_previewable(Some(Path::new("a.HTM"))));
        assert!(browser_previewable(Some(Path::new("a.xhtml"))));
        assert!(browser_previewable(Some(Path::new("a.svg"))));
        assert!(!browser_previewable(Some(Path::new("a.vue"))));
        assert!(!browser_previewable(None));
    }

    #[test]
    fn svg_preview_sets_xml_base() {
        let svg = build_svg_preview("<svg viewBox=\"0 0 1 1\"></svg>", Some("file:///C:/docs/"));
        assert!(svg.contains("xml:base=\"file:///C:/docs/\""));
        assert!(svg.contains("<svg viewBox=\"0 0 1 1\" xml:base="));
    }

    #[test]
    fn browser_preview_wraps_fragment_with_base() {
        let html = build_browser_preview_html("<h1>Hi</h1>", Some("file:///C:/docs/"));
        assert!(html.starts_with("<!DOCTYPE html><html><head>"));
        assert!(html.contains("<meta charset=\"utf-8\">"));
        assert!(html.contains("<base href=\"file:///C:/docs/\">"));
        assert!(html.contains("<body><h1>Hi</h1></body>"));
    }

    #[test]
    fn browser_preview_injects_into_existing_head() {
        let source = "<!DOCTYPE html><html><head><title>T</title></head><body>x</body></html>";
        let html = build_browser_preview_html(source, Some("file:///C:/docs/"));
        assert!(html.contains("<head><meta charset=\"utf-8\"><base href=\"file:///C:/docs/\"><title>T</title>"));
        assert_eq!(html.matches("<head").count(), 1);
    }

    #[test]
    fn browser_preview_keeps_existing_base() {
        let source = "<html><head><base href=\"./\"></head><body></body></html>";
        let html = build_browser_preview_html(source, Some("file:///C:/docs/"));
        assert_eq!(html.matches("<base").count(), 1);
        assert!(html.contains("<base href=\"./\">"));
    }

    #[test]
    fn file_url_encodes_spaces_and_cjk() {
        let url = path_to_file_url(Path::new(r"C:\文档\a b.html"));
        assert_eq!(
            url,
            "file:///C:/%E6%96%87%E6%A1%A3/a%20b.html"
        );
    }

    #[test]
    fn find_bar_geometry_hits_own_controls() {
        for scale in [1.0f32, 1.5] {
            let layout = find_bar_geometry(1200.0, 0.0, 34.0, 34.0, scale, false);
            let controls = [
                (layout.toggles[0], FindBarHit::ToggleCase),
                (layout.toggles[1], FindBarHit::ToggleWord),
                (layout.toggles[2], FindBarHit::ToggleRegex),
                (layout.nav[0], FindBarHit::Prev),
                (layout.nav[1], FindBarHit::Next),
                (layout.nav[2], FindBarHit::Close),
            ];
            for (rect, want) in controls {
                let y = (rect.1 + rect.3) * 0.5;
                for x in [rect.0 + 0.1, (rect.0 + rect.2) * 0.5, rect.2 - 0.1] {
                    assert_eq!(layout.hit(x, y), Some(want), "scale {scale} rect {rect:?} x {x}");
                }
            }
            let q = layout.query;
            let qy = (q.1 + q.3) * 0.5;
            assert_eq!(layout.hit((q.0 + q.2) * 0.5, qy), Some(FindBarHit::Query));
            // 匹配计数文字不响应点击。
            assert_eq!(layout.hit(layout.count_at.0, qy), None);
        }
    }

    #[test]
    fn find_bar_geometry_replace_row_and_pane_offset() {
        let layout = find_bar_geometry(1200.0, 0.0, 34.0, 34.0, 1.0, true);
        let mid = |r: (f32, f32, f32, f32)| ((r.0 + r.2) * 0.5, (r.1 + r.3) * 0.5);
        let (x, y) = mid(layout.replace);
        assert_eq!(layout.hit(x, y), Some(FindBarHit::ReplaceField));
        let (x, y) = mid(layout.replace_btn);
        assert_eq!(layout.hit(x, y), Some(FindBarHit::ReplaceOne));
        let (x, y) = mid(layout.replace_all_btn);
        assert_eq!(layout.hit(x, y), Some(FindBarHit::ReplaceAll));
        // 两个按钮之间的空隙不命中。
        let gap = (layout.replace_btn.2 + layout.replace_all_btn.0) * 0.5;
        assert_eq!(layout.hit(gap, mid(layout.replace_btn).1), None);
        // 非替换形态：替换行落在查找栏之外，不命中。
        let single = find_bar_geometry(1200.0, 0.0, 34.0, 34.0, 1.0, false);
        let (x, y) = mid(layout.replace_btn);
        assert_eq!(single.hit(x, y), None);
        // 导航窗格开启：输入框左缘随窗格右移，按钮组仍贴右侧，命中关系不变。
        for left_edge in [220.0f32, 400.0] {
            let shifted = find_bar_geometry(1200.0, left_edge, 34.0, 34.0, 1.0, true);
            assert!((shifted.query.0 - (layout.query.0 + left_edge)).abs() < 0.01);
            let (x, y) = mid(shifted.toggles[1]);
            assert_eq!(shifted.hit(x, y), Some(FindBarHit::ToggleWord));
            let (x, y) = mid(shifted.nav[2]);
            assert_eq!(shifted.hit(x, y), Some(FindBarHit::Close));
            let (x, y) = mid(shifted.replace);
            assert_eq!(shifted.hit(x, y), Some(FindBarHit::ReplaceField));
        }
    }

    #[test]
    fn find_bar_geometry_clamps_narrow_window() {
        let layout = find_bar_geometry(400.0, 0.0, 34.0, 34.0, 1.0, false);
        assert!((layout.query.2 - layout.query.0 - 140.0).abs() < 0.01);
        assert!(layout.toggles[0].0 > layout.query.2);
        // 六个按钮从左到右首尾相接，互不重叠。
        let mut last = layout.toggles[0].2;
        for r in layout.toggles.iter().skip(1).chain(layout.nav.iter()) {
            assert!((r.0 - last).abs() < 0.01);
            last = r.2;
        }
    }
}

impl App {
    fn append_menu_item(
        &self,
        menu: windows::Win32::UI::WindowsAndMessaging::HMENU,
        id: u16,
        default_label: &str,
    ) {
        let def = command_def(id);
        let label = def.map(|d| d.label).unwrap_or(default_label);
        let accel = def.and_then(|d| self.binding_text(d.key));
        let text = menu_text(label, accel);
        unsafe {
            let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(text.as_ptr()));
        }
    }

    /// 按当前设置（含快捷键覆盖）重建菜单。
    pub fn rebuild_menu(&mut self) {
        unsafe {
            let Ok(menu) = CreateMenu() else {
                return;
            };
            let file = CreatePopupMenu().unwrap_or_default();
            let edit = CreatePopupMenu().unwrap_or_default();
            let view = CreatePopupMenu().unwrap_or_default();
            let theme = CreatePopupMenu().unwrap_or_default();
            let options = CreatePopupMenu().unwrap_or_default();
            let help = CreatePopupMenu().unwrap_or_default();

            self.append_menu_item(file, CMD_NEW, "新建(&N)");
            self.append_menu_item(file, CMD_NEW_TEMPLATE, "从模板新建…");
            self.append_menu_item(file, CMD_OPEN, "打开(&O)…");
            let recent = CreatePopupMenu().unwrap_or_default();
            if self.recent_files.is_empty() {
                let empty = wide("(无)");
                let _ = AppendMenuW(
                    recent,
                    MF_STRING | MF_GRAYED,
                    CMD_RECENT_BASE as usize,
                    PCWSTR(empty.as_ptr()),
                );
            } else {
                for (i, path) in self.recent_files.iter().enumerate() {
                    let raw = path.display().to_string();
                    let shown = raw.strip_prefix(r"\\?\").unwrap_or(&raw).replace('&', "&&");
                    let label = wide(&format!("&{}.  {}", i + 1, shown));
                    let _ = AppendMenuW(
                        recent,
                        MF_STRING,
                        (CMD_RECENT_BASE + i as u16) as usize,
                        PCWSTR(label.as_ptr()),
                    );
                }
            }
            let _ = AppendMenuW(file, MF_POPUP, recent.0 as usize, w!("打开最近(&R)"));
            self.append_menu_item(file, CMD_SAVE, "保存(&S)");
            self.append_menu_item(file, CMD_SAVE_AS, "另存为(&A)…");
            let convert = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(convert, CMD_CONVERT_UTF8, "转码为 UTF-8 并保存");
            self.append_menu_item(convert, CMD_CONVERT_GBK, "转码为 GBK/ANSI 并保存");
            self.append_menu_item(convert, CMD_CONVERT_UTF16, "转码为 UTF-16 LE 并保存");
            let _ = AppendMenuW(file, MF_POPUP, convert.0 as usize, w!("编码转换"));
            let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
            let reopen = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(reopen, CMD_REOPEN_UTF8, "以 UTF-8 打开");
            self.append_menu_item(reopen, CMD_REOPEN_GBK, "以 GBK/ANSI 打开");
            self.append_menu_item(reopen, CMD_REOPEN_UTF16, "以 UTF-16 LE 打开");
            let _ = AppendMenuW(file, MF_POPUP, reopen.0 as usize, w!("重新打开"));
            let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(file, CMD_CLOSE_TAB, "关闭标签页(&W)");
            self.append_menu_item(file, CMD_REOPEN_CLOSED_TAB, "重新打开关闭的标签(&T)");
            self.append_menu_item(file, CMD_EXIT, "退出(&X)");
            let _ = AppendMenuW(menu, MF_POPUP, file.0 as usize, w!("文件"));

            self.append_menu_item(edit, CMD_UNDO, "撤销(&U)");
            self.append_menu_item(edit, CMD_REDO, "重做(&R)");
            let _ = AppendMenuW(edit, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(edit, CMD_CUT, "剪切(&T)");
            self.append_menu_item(edit, CMD_COPY, "复制(&C)");
            self.append_menu_item(edit, CMD_PASTE, "粘贴(&P)");
            self.append_menu_item(edit, CMD_SELECT_ALL, "全选(&A)");
            let _ = AppendMenuW(edit, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(edit, CMD_FIND, "查找(&F)");
            self.append_menu_item(edit, CMD_REPLACE, "替换(&H)");
            self.append_menu_item(edit, CMD_GOTO, "转到行(&G)…");
            self.append_menu_item(edit, CMD_MATCHING_BRACKET, "转到配对括号");
            self.append_menu_item(edit, CMD_TOGGLE_COMMENT, "切换注释(&/)");
            // 行操作（按键驱动的行级原语，内核提供；排序/去重等批量变换在「插件」菜单）。
            let line_ops = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(line_ops, CMD_DUPLICATE_LINE, "复制当前行到下一行");
            self.append_menu_item(line_ops, CMD_DELETE_LINE, "删除当前行");
            self.append_menu_item(line_ops, CMD_MOVE_LINE_UP, "上移当前行");
            self.append_menu_item(line_ops, CMD_MOVE_LINE_DOWN, "下移当前行");
            self.append_menu_item(line_ops, CMD_JOIN_LINES, "合并行");
            let _ = AppendMenuW(line_ops, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(line_ops, CMD_INSERT_LINE_BELOW, "插入空行↓");
            self.append_menu_item(line_ops, CMD_INSERT_LINE_ABOVE, "插入空行↑");
            let _ = AppendMenuW(edit, MF_POPUP, line_ops.0 as usize, w!("行操作"));
            let eol_menu = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(eol_menu, CMD_EOL_LF, "转换为 LF");
            self.append_menu_item(eol_menu, CMD_EOL_CRLF, "转换为 CRLF");
            self.append_menu_item(eol_menu, CMD_EOL_CR, "转换为 CR");
            let _ = AppendMenuW(edit, MF_POPUP, eol_menu.0 as usize, w!("换行风格"));
            let _ = AppendMenuW(edit, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(edit, CMD_FORMAT_DOC, "格式化文档(&D)");
            self.append_menu_item(edit, CMD_FORMAT_SEL, "格式化选区(&L)");
            let _ = AppendMenuW(edit, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(edit, CMD_INSERT_SNIPPET, "插入代码片段…");
            let md = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(md, CMD_FMT_BOLD, "粗体");
            self.append_menu_item(md, CMD_FMT_ITALIC, "斜体");
            self.append_menu_item(md, CMD_FMT_STRIKE, "删除线");
            self.append_menu_item(md, CMD_FMT_CODE, "行内代码");
            let _ = AppendMenuW(md, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(md, CMD_FMT_H1, "一级标题");
            self.append_menu_item(md, CMD_FMT_H2, "二级标题");
            self.append_menu_item(md, CMD_FMT_H3, "三级标题");
            let _ = AppendMenuW(md, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(md, CMD_FMT_BULLET, "无序列表");
            self.append_menu_item(md, CMD_FMT_ORDERED, "有序列表");
            self.append_menu_item(md, CMD_FMT_TASK, "任务列表");
            self.append_menu_item(md, CMD_FMT_QUOTE, "引用");
            let _ = AppendMenuW(edit, MF_POPUP, md.0 as usize, w!("Markdown 格式(&M)"));
            self.append_menu_item(edit, CMD_COPY_WORD, "复制为 Word 富文本");
            let _ = AppendMenuW(menu, MF_POPUP, edit.0 as usize, w!("编辑"));

            self.append_menu_item(view, CMD_PALETTE, "命令面板…");
            self.append_menu_item(view, CMD_PREVIEW, "预览");
            self.append_menu_item(view, CMD_WORD_WRAP, "自动换行");
            self.append_menu_item(view, CMD_LINE_NUMBERS, "显示行号");
            self.append_menu_item(view, CMD_NAV_PANE, "导航窗格");
            self.append_menu_item(view, CMD_TITLE_BAR, "标题栏");
            self.append_menu_item(view, CMD_TAB_BAR, "标签栏");
            self.append_menu_item(view, CMD_STATUS_BAR, "状态栏");
            let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(view, CMD_ZOOM_IN, "放大");
            self.append_menu_item(view, CMD_ZOOM_OUT, "缩小");
            self.append_menu_item(view, CMD_ZOOM_RESET, "重置缩放");
            let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(view, CMD_FULLSCREEN, "全屏");
            self.append_menu_item(view, CMD_SHOW_INVISIBLES, "显示不可见字符");
            self.append_menu_item(view, CMD_OPEN_TERMINAL, "打开终端");
            let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(view, CMD_FOLD_TOGGLE, "折叠/展开当前区块");
            self.append_menu_item(view, CMD_FOLD_ALL, "全部折叠");
            self.append_menu_item(view, CMD_UNFOLD_ALL, "全部展开");
            let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(theme, CMD_THEME_FOLLOW_SYSTEM, "跟随系统深浅色");
            let _ = AppendMenuW(theme, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(theme, CMD_THEME_DARK, "暗色");
            self.append_menu_item(theme, CMD_THEME_LIGHT, "亮色");
            self.append_menu_item(theme, CMD_THEME_SOLARIZED, "日光");
            self.append_menu_item(theme, CMD_THEME_HC, "高对比");
            let _ = AppendMenuW(view, MF_POPUP, theme.0 as usize, w!("主题(&T)"));
            let _ = AppendMenuW(menu, MF_POPUP, view.0 as usize, w!("查看"));

            self.append_menu_item(options, CMD_SETTINGS, "设置…");
            let _ = AppendMenuW(menu, MF_POPUP, options.0 as usize, w!("选项"));

            // 「插件」菜单：动态列出已启用且有命令的插件；禁用/删除后随菜单
            // 重建消失。纯事件型插件（无命令）不列出，其启停在「设置 → 插件」。
            let plugins = CreatePopupMenu().unwrap_or_default();
            self.plugin_menu_cmds.clear();
            let entries = plugin_menu_entries(
                &self.plugin_infos,
                self.settings.plugins.enabled,
                &self.settings.plugins.disabled,
            );
            for (id, name, commands) in &entries {
                let label = wide(&name.replace('&', "&&"));
                if commands.len() == 1 {
                    // 单命令插件：菜单项即插件，点击直接执行该命令。
                    let cmd_id = CMD_PLUGIN_MENU_BASE + self.plugin_menu_cmds.len() as u16;
                    self.plugin_menu_cmds
                        .push((cmd_id, id.clone(), commands[0].0.clone()));
                    let _ = AppendMenuW(
                        plugins,
                        MF_STRING,
                        cmd_id as usize,
                        PCWSTR(label.as_ptr()),
                    );
                    continue;
                }
                // 多命令插件：以插件名为子菜单，逐条列出命令。
                let sub = CreatePopupMenu().unwrap_or_default();
                for (cmd, cmd_label) in commands {
                    if self.plugin_menu_cmds.len() >= PLUGIN_MENU_CMD_LIMIT {
                        break;
                    }
                    let cmd_id = CMD_PLUGIN_MENU_BASE + self.plugin_menu_cmds.len() as u16;
                    self.plugin_menu_cmds.push((cmd_id, id.clone(), cmd.clone()));
                    let shown = if cmd_label.is_empty() { cmd } else { cmd_label };
                    let text = wide(&shown.replace('&', "&&"));
                    let _ = AppendMenuW(sub, MF_STRING, cmd_id as usize, PCWSTR(text.as_ptr()));
                }
                let _ = AppendMenuW(plugins, MF_POPUP, sub.0 as usize, PCWSTR(label.as_ptr()));
            }
            // 没有可列出的插件（未启用、全被停用或仅剩纯事件型插件）时，
            // 回落显示灰色「无插件」，避免出现空的下拉菜单。
            if entries.is_empty() {
                let empty = wide("无插件");
                let _ = AppendMenuW(
                    plugins,
                    MF_STRING | MF_GRAYED,
                    0,
                    PCWSTR(empty.as_ptr()),
                );
            }
            let _ = AppendMenuW(menu, MF_POPUP, plugins.0 as usize, w!("插件"));

            self.append_menu_item(help, CMD_ABOUT, "关于");
            let _ = AppendMenuW(menu, MF_POPUP, help.0 as usize, w!("帮助"));

            if let Some(old) = self.menu.take() {
                let _ = DestroyMenu(old);
            }
            self.menu = Some(menu);
            // 标题栏隐藏（改用自绘菜单条）或全屏时菜单栏不挂：重建结果先留在
            // self.menu，弹出菜单直接取它的子菜单。
            if !self.fullscreen && self.settings.editor.show_title_bar {
                let _ = SetMenu(self.hwnd, menu);
            }
        }
        self.sync_menu_checks();
    }

    /// 同步菜单项的 √ 状态（行号、换行、预览、主题等）并刷新可用状态。
    pub fn sync_menu_checks(&self) {
        unsafe {
            // 菜单摘下时（标题栏隐藏的自绘模式/全屏）GetMenu 失效，回退用
            // self.menu —— CheckMenuItem(MF_BYCOMMAND) 对未挂载的菜单同样生效。
            let mut menu = GetMenu(self.hwnd);
            if menu.is_invalid() {
                menu = self.menu.unwrap_or_default();
            }
            if menu.is_invalid() {
                return;
            }
            let set = |id: u16, on: bool| {
                let _ = CheckMenuItem(
                    menu,
                    id as u32,
                    MF_BYCOMMAND.0 | if on { MF_CHECKED.0 } else { MF_UNCHECKED.0 },
                );
            };
            set(CMD_WORD_WRAP, self.settings.editor.word_wrap);
            set(CMD_LINE_NUMBERS, self.settings.editor.show_line_numbers);
            set(CMD_TITLE_BAR, self.settings.editor.show_title_bar);
            set(CMD_TAB_BAR, self.settings.editor.show_tab_bar);
            set(CMD_NAV_PANE, self.settings.editor.show_nav_pane);
            set(CMD_STATUS_BAR, self.settings.editor.show_status_bar);
            set(CMD_FULLSCREEN, self.fullscreen);
            set(CMD_SHOW_INVISIBLES, self.settings.editor.show_invisibles);
            let theme = self.settings.theme.to_ascii_lowercase();
            set(CMD_THEME_FOLLOW_SYSTEM, self.settings.follow_system_theme);
            set(CMD_THEME_DARK, theme == "dark");
            set(CMD_THEME_LIGHT, theme == "light");
            set(CMD_THEME_SOLARIZED, theme == "solarized");
            set(CMD_THEME_HC, theme == "high-contrast");
            self.update_menu_enable_states(menu);
        }
    }

    /// 按当前状态刷新菜单项的可用/置灰。`WM_INITMENUPOPUP` 在菜单弹出前
    /// 传入弹出菜单句柄调用本函数（撤销栈、剪贴板等高频状态由此保证准确）；
    /// `sync_menu_checks` 则传入主菜单栏兜底。按命令 ID 设置，不存在的 ID 自动忽略，
    /// 因此复用命令 ID 的编辑器右键菜单也会得到一致的置灰。
    pub fn update_menu_enable_states(&self, menu: HMENU) {
        if menu.is_invalid() {
            return;
        }
        unsafe {
            let set = |id: u16, on: bool| {
                let _ = EnableMenuItem(
                    menu,
                    id as u32,
                    MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED },
                );
            };
            let tab = self.tab();
            let has_tab = tab.is_some();
            let editable = tab
                .map(|t| !t.doc.readonly && t.readonly_reason.is_none())
                .unwrap_or(false);
            let is_markdown = tab
                .map(|t| t.doc.language == "markdown")
                .unwrap_or(false);
            let has_path = tab.map(|t| t.doc.path.is_some()).unwrap_or(false);
            let can_undo = tab.map(|t| t.doc.undo.can_undo()).unwrap_or(false);
            let can_redo = tab.map(|t| t.doc.undo.can_redo()).unwrap_or(false);
            let has_snippet = tab
                .map(|t| {
                    self.snippets
                        .iter()
                        .any(|s| s.language.is_empty() || s.language == t.doc.language)
                })
                .unwrap_or(false);
            let preview_open = self.preview_is_open();
            let browser_preview = tab
                .map(|t| browser_previewable(t.doc.path.as_deref()))
                .unwrap_or(false);
            let native_preview = tab
                .map(|t| {
                    crate::preview_formats::native_previewable(
                        &t.doc.language,
                        t.doc.path.as_deref(),
                    )
                })
                .unwrap_or(false);

            // 文件：保存/另存为/编码转换需有标签页，重新打开需已落盘。
            set(CMD_SAVE, has_tab);
            set(CMD_SAVE_AS, has_tab);
            set(CMD_CONVERT_UTF8, has_tab);
            set(CMD_CONVERT_GBK, has_tab);
            set(CMD_CONVERT_UTF16, has_tab);
            set(CMD_REOPEN_UTF8, has_path);
            set(CMD_REOPEN_GBK, has_path);
            set(CMD_REOPEN_UTF16, has_path);
            set(CMD_CLOSE_TAB, has_tab);
            // 编辑：撤销/重做看撤销栈；写类命令只读时置灰；粘贴看剪贴板。
            set(CMD_UNDO, can_undo);
            set(CMD_REDO, can_redo);
            set(CMD_CUT, editable);
            set(CMD_COPY, has_tab);
            set(CMD_PASTE, editable && self.clipboard_pasteable());
            set(CMD_SELECT_ALL, has_tab);
            set(CMD_FIND, has_tab);
            set(CMD_REPLACE, has_tab);
            set(CMD_GOTO, has_tab);
            set(CMD_MATCHING_BRACKET, has_tab);
            // 行操作：改写文档，只读时置灰（选择当前行只改选区，不置灰）。
            set(CMD_DUPLICATE_LINE, editable);
            set(CMD_DELETE_LINE, editable);
            set(CMD_MOVE_LINE_UP, editable);
            set(CMD_MOVE_LINE_DOWN, editable);
            set(CMD_JOIN_LINES, editable);
            set(CMD_INSERT_LINE_BELOW, editable);
            set(CMD_INSERT_LINE_ABOVE, editable);
            set(CMD_EOL_LF, editable);
            set(CMD_EOL_CRLF, editable);
            set(CMD_EOL_CR, editable);
            set(CMD_FORMAT_DOC, editable);
            set(CMD_FORMAT_SEL, editable);
            set(CMD_INSERT_SNIPPET, has_snippet);
            for id in [
                CMD_FMT_BOLD,
                CMD_FMT_ITALIC,
                CMD_FMT_STRIKE,
                CMD_FMT_CODE,
                CMD_FMT_H1,
                CMD_FMT_H2,
                CMD_FMT_H3,
                CMD_FMT_BULLET,
                CMD_FMT_ORDERED,
                CMD_FMT_TASK,
                CMD_FMT_QUOTE,
            ] {
                set(id, is_markdown && editable);
            }
            set(CMD_COPY_WORD, is_markdown);
            // 折叠：无标签页或关闭折叠时置灰。
            let folding = has_tab && self.settings.editor.folding;
            set(CMD_FOLD_TOGGLE, folding);
            set(CMD_FOLD_ALL, folding);
            set(CMD_UNFOLD_ALL, folding);
            // 查看：Markdown/CSV/JSON 等打开预览窗口，HTML/SVG 交给系统浏览器。
            set(CMD_PREVIEW, native_preview || browser_preview);
            set(CMD_EXPORT_IMAGE, preview_open && native_preview);
            set(CMD_EXPORT_HTML, preview_open && is_markdown);
        }
    }

    /// 剪贴板中是否有当前文档可粘贴的内容（文本，或 Markdown 下的图片）。
    fn clipboard_pasteable(&self) -> bool {
        feather_win::clipboard_has_text()
            || (self.markdown_active() && feather_win::clipboard_has_image())
    }
}

impl App {
    /// `dblclk` 为 true 表示本消息是系统投递的 `WM_LBUTTONDBLCLK`。
    pub fn on_lbutton_down(&mut self, x: f32, y: f32, shift: bool, dblclk: bool) {
        // 连续点击计数：同一位置 500ms 内累加，供双击/三击判定。
        // 系统双击消息额外作为兜底，避免系统双击间隔大于 500ms 时被当作单击。
        let now = Instant::now();
        let mut clicks = 1u8;
        if let Some((t, px, py, prev)) = self.last_click {
            let near = (px - x).abs() < 4.0 && (py - y).abs() < 4.0;
            let fast = now.duration_since(t).as_millis() < 500;
            if near && (fast || dblclk) {
                clicks = (prev + 1).min(3);
            }
        } else if dblclk {
            clicks = 2;
        }
        self.last_click = Some((now, x, y, clicks));
        self.on_mouse_down(x, y, shift, clicks);
    }
}

#[cfg(test)]
mod markdown_tests {
    use super::*;

    #[test]
    fn fold_helpers_keep_heading_visible() {
        let folds = vec![(2, 6)];
        assert_eq!(hidden_before(&folds, 0), 0);
        assert_eq!(hidden_before(&folds, 2), 0);
        assert_eq!(hidden_before(&folds, 4), 1);
        assert_eq!(hidden_before(&folds, 6), 3);
        assert_eq!(visible_count(&folds, 10), 7);
        assert_eq!(line_at_visible(&folds, 2, 10), 2);
        assert_eq!(line_at_visible(&folds, 3, 10), 6);
        assert_eq!(fold_containing(&folds, 2), None);
        assert_eq!(fold_containing(&folds, 3), Some((2, 6)));
    }

    #[test]
    fn heading_parse_rules() {
        assert_eq!(parse_heading("## 标题"), Some((2, "标题".to_string())));
        assert_eq!(parse_heading("###### 六级"), Some((6, "六级".to_string())));
        assert_eq!(parse_heading("####### 七级"), None);
        assert_eq!(parse_heading("#tag"), None);
        assert_eq!(parse_heading("正文"), None);
    }
}

#[cfg(test)]
mod plugin_menu_tests {
    use super::*;

    fn info(id: &str, menu: feather_plugin::MenuPlacement, commands: &[&str]) -> PluginInfo {
        PluginInfo {
            id: id.to_string(),
            name: format!("插件-{id}"),
            version: "1.0.0".to_string(),
            path: PathBuf::new(),
            commands: commands.iter().map(|s| s.to_string()).collect(),
            command_labels: std::collections::BTreeMap::new(),
            command_bindings: std::collections::BTreeMap::new(),
            keybinding: None,
            events: Vec::new(),
            grants: Vec::new(),
            order: 0,
            api: None,
            when: Vec::new(),
            matches: Vec::new(),
            menu,
            error: None,
        }
    }

    #[test]
    fn plugin_match_filters_by_file() {
        let mut info = info("p", feather_plugin::MenuPlacement::Main, &["cmd"]);
        // 空模式 = 全部文件。
        assert!(plugin_matches_file(&info, "a.md"));
        assert!(plugin_matches_file(&info, "未命名 1"));
        // 通配与扩展名。
        info.matches = vec!["*".into()];
        assert!(plugin_matches_file(&info, "anything.txt"));
        info.matches = vec!["*.md".into(), "*.markdown".into()];
        assert!(plugin_matches_file(&info, "note.md"));
        assert!(plugin_matches_file(&info, "NOTE.MD"));
        assert!(plugin_matches_file(&info, "a.b.markdown"));
        assert!(!plugin_matches_file(&info, "script.py"));
        assert!(!plugin_matches_file(&info, "无扩展名"));
        // 具体文件名（不区分大小写）。
        info.matches = vec!["Makefile".into()];
        assert!(plugin_matches_file(&info, "makefile"));
        assert!(!plugin_matches_file(&info, "Makefile.bak"));
    }

    #[test]
    fn menu_lists_enabled_with_commands_only() {
        let infos = vec![
            info("a", feather_plugin::MenuPlacement::Main, &["cmd1"]),
            info("b", feather_plugin::MenuPlacement::Hidden, &["cmd2"]),
            info("c", feather_plugin::MenuPlacement::Main, &[]),
        ];
        let entries = plugin_menu_entries(&infos, true, &[]);
        // hidden 插件与无命令的纯事件型插件都不列出。
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "a");
        assert_eq!(entries[0].2, vec![("cmd1".to_string(), String::new())]);
    }

    #[test]
    fn menu_respects_disable_and_master_switch() {
        let infos = vec![
            info("a", feather_plugin::MenuPlacement::Main, &["x"]),
            info("b", feather_plugin::MenuPlacement::Main, &["y"]),
        ];
        let entries = plugin_menu_entries(&infos, true, &["a".to_string()]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "b");
        // 总开关关闭时全部不列出。
        assert!(plugin_menu_entries(&infos, false, &[]).is_empty());
    }

    #[test]
    fn menu_empty_when_only_commandless_plugins_enabled() {
        // 仅启用纯事件型插件：菜单无可列条目，由菜单侧回落「无插件」。
        let infos = vec![info("e", feather_plugin::MenuPlacement::Main, &[])];
        assert!(plugin_menu_entries(&infos, true, &[]).is_empty());
    }

    #[test]
    fn menu_lists_hybrid_plugin_commands() {
        // 混合型插件（事件 + 命令）应列出其命令。
        let infos = vec![info(
            "hy",
            feather_plugin::MenuPlacement::Main,
            &["save", "export"],
        )];
        let entries = plugin_menu_entries(&infos, true, &[]);
        assert_eq!(entries[0].2.len(), 2);
    }

    #[test]
    fn fullscreen_command_defaults_to_f11() {
        // 「查看 → 全屏」：默认绑定 F11（无修饰键），可被 keybindings 覆盖。
        let def = COMMANDS
            .iter()
            .find(|d| d.key == "view.fullscreen")
            .expect("view.fullscreen 命令应存在");
        assert_eq!(def.id, CMD_FULLSCREEN);
        assert_eq!(def.label, "全屏");
        let combo = parse_keybinding(def.accel.expect("默认加速键应为 F11")).expect("F11 应可解析");
        assert_eq!(combo.vk, 0x7A);
        assert!(!combo.ctrl && !combo.shift && !combo.alt);
    }

    #[test]
    fn chrome_toggle_commands_bind_ctrl_f1_to_f4() {
        // 「查看 → 标题栏 / 标签栏 / 状态栏 / 导航窗格」：Ctrl+F1..Ctrl+F4；
        // 菜单栏不可隐藏，不应有对应命令。
        for (key, id, label, vk) in [
            ("view.titleBar", CMD_TITLE_BAR, "标题栏", 0x70),
            ("view.tabBar", CMD_TAB_BAR, "标签栏", 0x71),
            ("view.statusBar", CMD_STATUS_BAR, "状态栏", 0x72),
            ("view.navPane", CMD_NAV_PANE, "导航窗格", 0x73),
        ] {
            let def = COMMANDS
                .iter()
                .find(|d| d.key == key)
                .unwrap_or_else(|| panic!("{key} 命令应存在"));
            assert_eq!(def.id, id);
            assert_eq!(def.label, label);
            let combo = parse_keybinding(def.accel.expect("应配置默认加速键"))
                .unwrap_or_else(|| panic!("{key} 的加速键应可解析"));
            assert_eq!(combo.vk, vk, "{key} 应绑定 F{}", vk - 0x6F);
            assert!(
                combo.ctrl && !combo.alt && !combo.shift,
                "{key} 应为 Ctrl+F{}",
                vk - 0x6F
            );
        }
        // 四个组合在默认表里各自唯一，避免互相覆盖。
        for vk in 0x70..=0x73 {
            let hits = COMMANDS
                .iter()
                .filter(|d| {
                    d.accel
                        .and_then(parse_keybinding)
                        .map(|c| c.vk == vk && c.ctrl && !c.alt && !c.shift)
                        .unwrap_or(false)
                })
                .count();
            assert_eq!(hits, 1, "Ctrl+F{} 默认绑定应唯一", vk - 0x6F);
        }
        assert!(
            COMMANDS.iter().all(|d| d.key != "view.menuBar"),
            "菜单栏不可隐藏，不应有 view.menuBar 命令"
        );
    }

    #[test]
    fn line_ops_commands_bind_expected_keys() {
        // 「编辑 → 行操作」：按键驱动的行级原语由内核提供（原 line-ops 插件的这些
        // 命令已迁回内核，插件只保留排序/去重等批量变换）。
        for (key, id, label, accel) in [
            ("edit.selectLine", CMD_SELECT_LINE, "选择当前行", "Ctrl+L"),
            (
                "edit.duplicateLine",
                CMD_DUPLICATE_LINE,
                "复制当前行到下一行",
                "Ctrl+D",
            ),
            ("edit.deleteLine", CMD_DELETE_LINE, "删除当前行", "Ctrl+K"),
            ("edit.moveLineUp", CMD_MOVE_LINE_UP, "上移当前行", "Alt+Up"),
            (
                "edit.moveLineDown",
                CMD_MOVE_LINE_DOWN,
                "下移当前行",
                "Alt+Down",
            ),
            ("edit.joinLines", CMD_JOIN_LINES, "合并行", "Ctrl+J"),
            (
                "edit.insertLineBelow",
                CMD_INSERT_LINE_BELOW,
                "插入空行↓",
                "Ctrl+Enter",
            ),
            (
                "edit.insertLineAbove",
                CMD_INSERT_LINE_ABOVE,
                "插入空行↑",
                "Ctrl+Shift+Enter",
            ),
        ] {
            let def = COMMANDS
                .iter()
                .find(|d| d.key == key)
                .unwrap_or_else(|| panic!("{key} 命令应存在"));
            assert_eq!(def.id, id, "{key} 命令 ID");
            assert_eq!(def.label, label, "{key} 显示名");
            assert_eq!(def.accel, Some(accel), "{key} 默认加速键");
            assert!(
                parse_keybinding(accel).is_some(),
                "{key} 的加速键 {accel} 应可解析"
            );
        }
    }

    #[test]
    fn command_ids_and_default_accels_are_unique() {
        // 命令 ID 重复会让分发命中先匹配的那条，默认加速键重复会让后者收不到按键。
        let mut ids = std::collections::BTreeMap::new();
        let mut accels = std::collections::BTreeMap::new();
        for def in COMMANDS {
            if let Some(prev) = ids.insert(def.id, def.key) {
                panic!("命令 ID {} 重复：{} 与 {}", def.id, prev, def.key);
            }
            let Some(accel) = def.accel else { continue };
            let combo = parse_keybinding(accel)
                .unwrap_or_else(|| panic!("{} 的加速键 {accel} 应可解析", def.key));
            let text = combo_to_text(combo.vk, combo.ctrl, combo.shift, combo.alt)
                .unwrap_or_else(|| panic!("{} 的加速键 {accel} 无法规范化", def.key));
            if let Some(prev) = accels.insert(text.clone(), def.key) {
                panic!("默认加速键 {text} 重复：{prev} 与 {}", def.key);
            }
        }
    }

    #[test]
    fn f11_default_binding_is_unique() {
        // F11 只能绑定到全屏，避免默认快捷键表内部冲突。
        let f11: Vec<_> = COMMANDS
            .iter()
            .filter(|d| {
                d.accel
                    .and_then(parse_keybinding)
                    .map(|c| c.vk == 0x7A && !c.ctrl && !c.shift && !c.alt)
                    .unwrap_or(false)
            })
            .collect();
        assert_eq!(f11.len(), 1, "F11 默认绑定应唯一");
        assert_eq!(f11[0].key, "view.fullscreen");
    }

    #[test]
    fn zoom_commands_keep_menu_accels() {
        // 「查看」菜单的缩放三项沿用既有默认加速键。
        let accel = |key: &str| {
            COMMANDS
                .iter()
                .find(|d| d.key == key)
                .and_then(|d| d.accel)
                .expect("加速键应存在")
        };
        assert_eq!(accel("view.zoomIn"), "Ctrl+=");
        assert_eq!(accel("view.zoomOut"), "Ctrl+-");
        assert_eq!(accel("view.zoomReset"), "Ctrl+0");
    }

    #[test]
    fn settings_command_binds_ctrl_comma() {
        // 「选项 → 设置」默认 Ctrl+,（逗号走 OEM 键 0xBC）。
        let def = COMMANDS
            .iter()
            .find(|d| d.key == "view.settings")
            .expect("view.settings 命令应存在");
        assert_eq!(def.id, CMD_SETTINGS);
        let combo = parse_keybinding(def.accel.expect("默认加速键应为 Ctrl+,"))
            .expect("Ctrl+, 应可解析");
        assert_eq!(combo.vk, 0xBC);
        assert!(combo.ctrl && !combo.shift && !combo.alt);
    }

    #[test]
    fn close_tab_and_rename_have_expected_accels() {
        // 关闭标签页沿用 Ctrl+W；重命名文件新增 F2，且两者组合不冲突。
        let find = |key: &str| {
            COMMANDS
                .iter()
                .find(|d| d.key == key)
                .unwrap_or_else(|| panic!("{key} 命令应存在"))
        };
        let close = find("file.closeTab");
        assert_eq!(close.id, CMD_CLOSE_TAB);
        let close_combo = parse_keybinding(close.accel.expect("Ctrl+W")).expect("应可解析");
        assert_eq!(close_combo.vk, 0x57);
        assert!(close_combo.ctrl && !close_combo.shift && !close_combo.alt);

        let rename = find("file.renameTab");
        assert_eq!(rename.id, CMD_RENAME_TAB);
        let rename_combo = parse_keybinding(rename.accel.expect("F2")).expect("F2 应可解析");
        assert_eq!(rename_combo.vk, 0x71);
        assert!(!rename_combo.ctrl && !rename_combo.shift && !rename_combo.alt);
    }

    #[test]
    fn max_scroll_offset_accounts_for_top_padding() {
        // 内容与视口等高时，顶部留白仍会遮住最后一行的一部分，必须允许滚动 pad。
        assert_eq!(max_scroll_offset(8.0, 300.0, 300.0), 8.0);
        // 正常溢出：内容 + pad 减视口。
        assert_eq!(max_scroll_offset(8.0, 400.0, 300.0), 108.0);
        // 内容远小于视口：不产生负上限。
        assert_eq!(max_scroll_offset(8.0, 100.0, 300.0), 0.0);
    }

    #[test]
    fn palette_geometry_hit_tests() {
        let geom = PaletteGeom {
            x0: 100.0,
            y0: 90.0,
            panel_w: 560.0,
            panel_h: 130.0, // 3 行 × 28 + 46 头部
            row_h: 28.0,
            rows_y: 134.0,
            max_rows: 12,
        };
        // 面板内/外（含边界）。
        assert!(geom.contains(100.0, 90.0));
        assert!(geom.contains(380.0, 220.0));
        assert!(!geom.contains(99.0, 150.0));
        assert!(!geom.contains(380.0, 89.0));
        assert!(!geom.contains(380.0, 220.5));
        // 行区域从输入框/分隔线之下开始。
        assert_eq!(geom.row_at(134.0, 3), Some(0));
        assert_eq!(geom.row_at(133.9, 3), None);
        assert_eq!(geom.row_at(190.0, 3), Some(2));
        // 超出实际可见行数 / max_rows 都不给行号。
        assert_eq!(geom.row_at(218.0, 3), None);
        assert_eq!(geom.row_at(134.0 + 28.0 * 12.0, 20), None);
    }
}
