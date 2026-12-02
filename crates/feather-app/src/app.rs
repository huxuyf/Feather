use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use feather_core::{canonical_combo, Document, Selection, Settings};
use feather_plugin::{
    HostEvent, PluginHost, PluginInfo, PluginOp, PluginSnapshot, SelectionInfo, UiKind,
};
use feather_render::{Renderer, Theme};
use feather_syntax::{EditInfo, LanguageRegistry};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
    VK_NEXT, VK_PRIOR, VK_RIGHT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CreateMenu, CreatePopupMenu, DestroyMenu, DestroyWindow,
    GetClientRect, GetMenu, GWLP_USERDATA, KillTimer, MessageBoxW, SetMenu, SetWindowLongPtrW,
    SetWindowTextW, TrackPopupMenu, HMENU, IDCANCEL, IDYES, MB_ICONINFORMATION, MB_YESNOCANCEL,
    MF_BYCOMMAND, MF_CHECKED, MF_ENABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

use crate::types::{
    CaptureTarget, CommandItem, FindState, Focus, PaletteAction, PaletteMode,
    PaletteState, SettingControl, SettingId, SettingRow, SettingsGroup, SettingsPage,
    SettingsState, SnippetEntry, SnippetPack, Tab, TemplateEntry, TemplatePack, WrapCache,
};

pub const CMD_NEW: u16 = 1001;
pub const CMD_OPEN: u16 = 1002;
pub const CMD_SAVE: u16 = 1003;
pub const CMD_SAVE_AS: u16 = 1004;
pub const CMD_CLOSE_TAB: u16 = 1005;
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
/// 行操作命令。
pub const CMD_DUPLICATE_LINE: u16 = 1082;
pub const CMD_MOVE_LINE_UP: u16 = 1083;
pub const CMD_MOVE_LINE_DOWN: u16 = 1084;
pub const CMD_SELECT_LINE: u16 = 1085;
/// 「打开最近」菜单项命令基址（依次 +0..+9，最多保留 10 条）。
pub const CMD_RECENT_BASE: u16 = 1100;
pub const RECENT_LIMIT: usize = 10;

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
    CmdDef { id: CMD_STATUS_BAR, key: "view.statusBar", label: "状态栏", accel: None },
    CmdDef { id: CMD_THEME_DARK, key: "view.themeDark", label: "暗色", accel: None },
    CmdDef { id: CMD_THEME_LIGHT, key: "view.themeLight", label: "亮色", accel: None },
    CmdDef { id: CMD_THEME_SOLARIZED, key: "view.themeSolarized", label: "日光", accel: None },
    CmdDef { id: CMD_THEME_HC, key: "view.themeHighContrast", label: "高对比", accel: None },
    CmdDef { id: CMD_NEW_TEMPLATE, key: "file.newFromTemplate", label: "从模板新建…", accel: None },
    CmdDef { id: CMD_INSERT_SNIPPET, key: "edit.insertSnippet", label: "插入代码片段…", accel: None },
    CmdDef { id: CMD_PLUGIN_INSTALL, key: "plugin.install", label: "安装插件（zip）…", accel: None },
    CmdDef { id: CMD_PLUGIN_UPDATE, key: "plugin.checkUpdates", label: "检查插件更新", accel: None },
    CmdDef { id: CMD_PLUGIN_UNINSTALL, key: "plugin.uninstall", label: "卸载插件…", accel: None },
    CmdDef { id: CMD_SETTINGS, key: "view.settings", label: "设置…", accel: None },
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
    CmdDef { id: CMD_COPY_WORD, key: "edit.copyWord", label: "复制为 Word 富文本", accel: None },
    CmdDef { id: CMD_DUPLICATE_LINE, key: "edit.duplicateLine", label: "复制当前行", accel: Some("Ctrl+D") },
    CmdDef { id: CMD_MOVE_LINE_UP, key: "edit.moveLineUp", label: "上移当前行", accel: Some("Alt+Up") },
    CmdDef { id: CMD_MOVE_LINE_DOWN, key: "edit.moveLineDown", label: "下移当前行", accel: Some("Alt+Down") },
    CmdDef { id: CMD_SELECT_LINE, key: "edit.selectLine", label: "选择当前行", accel: Some("Ctrl+L") },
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

pub struct App {
    pub hwnd: HWND,
    pub renderer: Renderer,
    pub theme: Theme,
    pub settings: Settings,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub next_untitled: usize,
    pub window_w: f32,
    pub window_h: f32,
    pub scale: f32,
    pub focus: Focus,
    pub find: FindState,
    pub palette: PaletteState,
    pub settings_ui: SettingsState,
    pub langs: Arc<LanguageRegistry>,
    /// 文件关联项（内置格式 + 语言配置扩展），启动时构建。
    pub assoc_formats: Vec<AssocFormat>,
    pub status: Option<(String, Instant)>,
    pub caret_on: bool,
    pub caret_timer: Instant,
    pub config_dir: PathBuf,
    pub settings_path: PathBuf,
    pub session_path: PathBuf,
    /// 最近打开的文件（最新的在前）。
    pub recent_files: Vec<PathBuf>,
    pub recent_path: PathBuf,
    pub plugin_host: Option<PluginHost>,
    pub plugin_infos: Vec<PluginInfo>,
    pub plugin_keys: Vec<PluginKey>,
    pub console: Vec<String>,
    /// 插件写入状态栏的文本段（按写入顺序显示）。
    pub plugin_status: Vec<(String, String)>,
    pub ime_composition: Option<String>,
    /// 面板/查找栏处理 Enter 后，抑制随之而来的 WM_CHAR（避免插入换行）。
    pub suppress_char: bool,
    pub mouse_down: bool,
    pub dragging: bool,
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
    pub recent_commands: Vec<String>,
    pub mru_path: PathBuf,
    /// 命令面板当前承担的外部输入（插件 ui.input/pick）。
    pub pending_reply: Option<PendingReply>,
    pub pending_ui_prompt: String,
    pub pending_change: bool,
    pub pending_cursor: bool,
    pub last_change_event: Instant,
    /// `--settings` 启动参数：首帧后自动打开设置窗口。
    pub open_settings_on_start: bool,
    /// `--settings-page=xxx`：打开设置时跳转到指定分页。
    pub open_settings_page: Option<String>,
    /// 选区浮动工具条的按钮命中区（每次绘制时重建）。
    pub bubble_hits: Vec<(u16, (f32, f32, f32, f32))>,
    /// 行号槽折叠三角的命中区（矩形 + 起始行）。
    pub fold_hits: Vec<((f32, f32, f32, f32), usize)>,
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
        let settings = Settings::from_file(&settings_path);
        // 主题数据驱动：首次运行把内置主题写入用户目录，之后优先读用户主题。
        let theme_dirs = vec![config_dir.join("themes")];
        let _ = Theme::write_defaults(&config_dir.join("themes"));
        let theme = Theme::load(&settings.theme, &theme_dirs);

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
            tabs: Vec::new(),
            active: 0,
            next_untitled: 1,
            window_w: width as f32,
            window_h: height as f32,
            scale: feather_win::dpi_scale(hwnd),
            focus: Focus::Editor,
            find: FindState::default(),
            palette: PaletteState::default(),
            settings_ui: SettingsState::default(),
            langs,
            assoc_formats,
            status: None,
            caret_on: true,
            caret_timer: Instant::now(),
            config_dir,
            settings_path,
            session_path: PathBuf::new(),
            recent_files: Vec::new(),
            recent_path: PathBuf::new(),
            plugin_host,
            plugin_infos: Vec::new(),
            plugin_keys: Vec::new(),
            console: Vec::new(),
            plugin_status: Vec::new(),
            ime_composition: None,
            suppress_char: false,
            mouse_down: false,
            dragging: false,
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
            recent_commands: Vec::new(),
            mru_path: PathBuf::new(),
            pending_reply: None,
            pending_ui_prompt: String::new(),
            pending_change: false,
            pending_cursor: false,
            last_change_event: Instant::now(),
            open_settings_on_start: open_settings,
            open_settings_page: settings_page,
            bubble_hits: Vec::new(),
            fold_hits: Vec::new(),
        };
        app.session_path = app.config_dir.join("session.json");
        app.recent_path = app.config_dir.join("recent.json");
        app.crash_dir = app.config_dir.join("crash");
        app.mru_path = app.config_dir.join("recent_commands.json");
        let _ = std::fs::create_dir_all(&app.crash_dir);
        app.load_recent();
        app.load_mru();
        app.load_templates();
        app.load_snippets();
        app.apply_saved_associations();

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
        self.tabs.push(Tab::new(doc, spec));
        self.active = self.tabs.len() - 1;
        self.focus = Focus::Editor;
        self.sync_preview_target();
        self.rebuild_plugin_keys();
        self.mark_snapshot_dirty();
        self.update_title();
        self.invalidate();
    }

    pub fn activate(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.active = index;
            self.focus = Focus::Editor;
            self.sync_preview_target();
            self.update_title();
            self.rebuild_plugin_keys();
            self.rebuild_menu();
            self.sync_menu_checks();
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
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                self.toast(format!("打开失败: {e}"));
                return;
            }
        };
        if meta.len() > 200 * 1024 * 1024 {
            self.message(
                "无法打开",
                "文件超过 200MB。请使用日志查看工具或外部程序。",
            );
            return;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.toast(format!("读取失败: {e}"));
                return;
            }
        };
        let decoded = feather_core::decode(&bytes);
        let uncertain = decoded.uncertain;
        let doc = Document::from_decoded(decoded, Some(path.clone()), self.next_untitled);
        let spec = self.langs.resolve_path(&path);
        let mut tab = Tab::new(doc, spec);
        if meta.len() > 50 * 1024 * 1024 {
            tab.readonly_reason = Some("大文件只读模式（>50MB）".to_string());
            tab.doc.readonly = true;
        }
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.focus = Focus::Editor;
        self.sync_preview_target();
        if uncertain {
            self.toast("编码不确定，请确认文件编码（状态栏）");
        }
        self.remember_recent(&path);
        self.update_title();
        self.rebuild_plugin_keys();
        self.rebuild_menu();
        self.save_session();
        self.post_doc_event("open", serde_json::json!({}));
        self.mark_snapshot_dirty();
        self.invalidate();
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
        let idx = self.active;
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
                if outcome.text != text {
                    let sel = self.tabs[idx].sel;
                    let len = self.tabs[idx].doc.buffer.len();
                    self.tabs[idx].doc.edit(sel, (0, len), &outcome.text);
                    self.tabs[idx].sel = Selection::new(0);
                    Self::reparse_tab(&mut self.tabs[idx]);
                }
            }
        }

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
        if self.emit_vetoable(
            "beforeSave",
            serde_json::json!({ "path": path.display().to_string() }),
        ) {
            self.toast("保存被插件取消");
            return;
        }
        let bytes = self.tabs[idx].doc.encoded_bytes();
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
                    let spec = self.langs.resolve_path(&path);
                    tab.doc.language = spec.id.clone();
                    tab.syntax.set_spec(spec);
                }
                self.toast(format!("已保存: {}", path.display()));
                self.update_title();
                self.save_session();
                self.mark_snapshot_dirty();
                self.post_doc_event(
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
        self.settings = Settings::from_file(&self.settings_path);
        self.theme = Theme::load(&self.settings.theme, &self.theme_dirs);
        self.renderer
            .set_default_family(&self.settings.font.family);
        self.invalidate_wrap_caches();
        feather_win::set_dark_title_bar(self.hwnd, self.theme.name != "light");
        self.rebuild_menu();
        self.rebuild_plugin_keys();
        self.invalidate();
    }

    pub fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].doc.is_dirty() {
            let name = self.tabs[index].doc.display_name();
            let result = unsafe {
                MessageBoxW(
                    self.hwnd,
                    windows::core::PCWSTR(
                        wide(&format!("{name} 有未保存的修改，是否保存？")).as_ptr(),
                    ),
                    w!("Feather"),
                    MB_YESNOCANCEL,
                )
            };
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
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.new_untitled();
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if self.active > index {
            self.active -= 1;
        }
        self.update_title();
        self.mark_snapshot_dirty();
        self.rebind_preview();
        self.sync_menu_checks();
        self.invalidate();
    }

    /// 关闭软件：不再询问是否保存，直接写入临时快照后退出。
    pub fn request_exit(&mut self) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.save_snapshot();
        let _ = self.settings.save(&self.settings_path);
        self.destroy_preview();
        self.close_settings();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    pub fn mark_snapshot_dirty(&mut self) {
        self.snapshot_signature.clear();
    }

    pub fn update_title(&mut self) {
        let title = if let Some(tab) = self.tab() {
            tab.doc.display_name()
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

    fn resolve_assoc_icon(&self, icon: &str) -> Option<PathBuf> {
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
        let body = snippet.body;
        if let Some(pos) = body.find("${cursor}") {
            let start = self.tabs.get(self.active).map(|t| t.sel.start()).unwrap_or(0);
            let mut text = body.clone();
            text.replace_range(pos..pos + "${cursor}".len(), "");
            self.apply_edit((start, start), &text);
            self.move_caret(start + pos, false);
        } else {
            self.insert_text(&body);
        }
        self.toast(format!("已插入片段: {}", snippet.name));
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
        })
    }

    fn post_doc_event(&mut self, name: &str, payload: serde_json::Value) {
        if !self.wants_event(name) {
            return;
        }
        let Some(snapshot) = self.snapshot() else { return };
        let payload = with_snapshot_context(payload, &snapshot);
        if let Some(host) = &self.plugin_host {
            host.post_event(name, payload, snapshot);
        }
    }

    /// 是否有插件订阅了该事件（且语言作用域匹配）。
    fn wants_event(&self, name: &str) -> bool {
        let language = self
            .tab()
            .map(|t| t.doc.language.as_str())
            .unwrap_or("");
        self.plugin_infos.iter().any(|info| {
            info.error.is_none()
                && info.events.iter().any(|e| e == name)
                && (info.when.is_empty()
                    || info.when.iter().any(|w| w == "*" || w.eq_ignore_ascii_case(language)))
        })
    }

    /// 同步事件（保存前可被插件否决）。
    fn emit_vetoable(&mut self, name: &str, payload: serde_json::Value) -> bool {
        if !self.wants_event(name) {
            return false;
        }
        let Some(snapshot) = self.snapshot() else {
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
        if self.pending_cursor {
            self.pending_cursor = false;
            self.post_doc_event("cursorMove", serde_json::json!({}));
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
        let start_pos = tab.doc.buffer.line_col(start);
        let old_end_pos = tab.doc.buffer.line_col(old_end);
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
        tab.hl_generation = 0;
        self.pending_change = true;
        self.mark_preview_dirty();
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
        let Some(tab) = self.tab() else { return };
        if !tab.sel.is_empty() {
            self.apply_edit(tab.sel.range(), "");
            return;
        }
        let head = tab.sel.head;
        if head == 0 {
            return;
        }
        let prev = prev_char_boundary(&tab.doc.buffer, head);
        let line = tab.doc.buffer.line_of_byte(head);
        let line_start = tab.doc.buffer.line_start(line);
        if head == line_start && line > 0 {
            let prev_content_end = tab.doc.buffer.line_content_end(line - 1);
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

    fn editor_cfg(&self, language: &str) -> feather_core::EffectiveEditor {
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
        eff
    }

    pub fn insert_newline(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let eff = self.editor_cfg(&tab.doc.language);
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
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(sel) = tab.doc.undo() {
            tab.sel = sel;
            tab.folds.clear();
            Self::reparse_tab(tab);
            self.scroll_to_caret();
            self.update_title();
            self.invalidate();
        }
    }

    pub fn redo(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(sel) = tab.doc.redo() {
            tab.sel = sel;
            tab.folds.clear();
            Self::reparse_tab(tab);
            self.scroll_to_caret();
            self.update_title();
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
        {
            let tab = &mut self.tabs[idx];
            let sel = tab.sel;
            tab.doc.edit_many(sel, block.edits, block.selection);
            tab.sel = block.selection;
            tab.folds.clear();
            Self::reparse_tab(tab);
        }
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

    pub fn duplicate_selection_lines(&mut self) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let block = feather_core::blockedit::duplicate_lines(&tab.doc.buffer, tab.sel, &eol);
        self.apply_block_edit(block);
    }

    pub fn move_selection_lines(&mut self, up: bool) {
        let Some(tab) = self.tab() else { return };
        let eol = tab.doc.eol.as_str().to_string();
        let block = feather_core::blockedit::move_lines(&tab.doc.buffer, tab.sel, up, &eol);
        self.apply_block_edit(block);
    }

    pub fn select_current_lines(&mut self) {
        let Some(tab) = self.tab_mut() else { return };
        tab.sel = feather_core::blockedit::select_lines(&tab.doc.buffer, tab.sel);
        self.invalidate();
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
        self.move_caret(tab.doc.buffer.line_start(line), extend);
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
        let mut scroll = tab.scroll_y;
        if self.settings.editor.typewriter_mode {
            scroll = y + line_h * 0.5 - editor_h * 0.5;
        } else if y < scroll {
            scroll = y;
        } else if y + line_h > scroll + editor_h {
            scroll = y + line_h - editor_h;
        }
        let total = visible_count(&folds, line_count) as f32 * line_h;
        let max = (total - editor_h).max(0.0);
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
        self.find.active = true;
        self.find.replace_mode = replace;
        self.find.focus_replace = false;
        self.focus = Focus::FindQuery;
        if !self.find.query.is_empty() {
            self.refresh_find_matches();
        }
        self.invalidate();
    }

    pub fn close_find(&mut self) {
        self.find.active = false;
        self.focus = Focus::Editor;
        if let Some(tab) = self.tab_mut() {
            tab.matches.clear();
        }
        self.invalidate();
    }

    pub fn refresh_find_matches(&mut self) {
        let text = self.tab().map(|t| t.doc.text()).unwrap_or_default();
        let matches = feather_core::search_all(
            &text,
            &self.find.query,
            &self.find.options,
            20000,
        );
        if let Some(tab) = self.tab_mut() {
            tab.matches = matches.clone();
        }
        self.find.matches = matches;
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
            &self.find.query,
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

    pub fn replace_current(&mut self) {
        if self.find.matches.is_empty() {
            return;
        }
        let index = self.find.current.min(self.find.matches.len() - 1);
        let (start, end) = self.find.matches[index];
        let replacement = self.find.replacement.clone();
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
            &self.find.query,
            &self.find.replacement,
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
                let eol = tab.doc.eol.as_str();
                let body = if eol != "\n" {
                    outcome.text.replace('\n', eol)
                } else {
                    outcome.text.clone()
                };
                let range = if selection_only && start != end {
                    (start, end)
                } else {
                    (0, tab.doc.buffer.len())
                };
                self.apply_edit(range, &body);
                self.toast(format!("格式化完成（{}）", outcome.via));
            }
            Err(e) => self.toast(format!("格式化失败: {e}")),
        }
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

    /// 每个标题行：`(行号, 层级, 标题文本)`。
    fn heading_lines(&self) -> Vec<(usize, u8, String)> {
        let Some(tab) = self.tab() else {
            return Vec::new();
        };
        let count = tab.doc.buffer.line_count();
        let mut out = Vec::new();
        for line in 0..count {
            let text = tab.doc.buffer.line_string(line);
            if let Some((level, title)) = parse_heading(&text) {
                out.push((line, level, title));
            }
        }
        out
    }

    /// 每个可折叠标题的 `(起始行, 结束行)`。按缓冲代际缓存。
    pub(crate) fn fold_ranges(&mut self) -> Vec<(usize, usize)> {
        let index = self.active;
        let Some(tab) = self.tabs.get(index) else {
            return Vec::new();
        };
        let generation = tab.doc.buffer.generation();
        if let Some((cached_generation, ranges)) = &tab.fold_cache {
            if *cached_generation == generation {
                return ranges.clone();
            }
        }
        let headings = self.heading_lines();
        let count = tab.doc.buffer.line_count();
        let mut ranges = Vec::new();
        for (position, (line, level, _)) in headings.iter().enumerate() {
            let end = headings[position + 1..]
                .iter()
                .find(|(_, next_level, _)| next_level <= level)
                .map(|(next_line, _, _)| *next_line)
                .unwrap_or(count);
            if end > line + 1 {
                ranges.push((*line, end));
            }
        }
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.fold_cache = Some((generation, ranges.clone()));
        }
        ranges
    }

    fn toggle_fold_line(&mut self, line: usize) {
        let ranges = self.fold_ranges();
        let Some((start, end)) = ranges.iter().find(|(s, _)| *s == line).copied() else {
            return;
        };
        let caret = self.tab().map(|tab| tab.cursor_line()).unwrap_or(0);
        let hide_caret = start < caret && caret < end;
        if let Some(tab) = self.tab_mut() {
            if let Some(pos) = tab.folds.iter().position(|(s, _)| *s == start) {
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
        if !self.markdown_active() {
            self.toast("仅 Markdown 文件支持标题折叠");
            return;
        }
        let caret = self.tab().map(|tab| tab.cursor_line()).unwrap_or(0);
        let ranges = self.fold_ranges();
        if ranges.is_empty() {
            self.toast("没有可折叠的标题");
            return;
        }
        let target = ranges
            .iter()
            .find(|(s, e)| *s <= caret && caret < *e)
            .or_else(|| ranges.iter().find(|(s, _)| *s == caret));
        let Some((start, end)) = target.copied() else {
            self.toast("光标不在可折叠的标题范围内");
            return;
        };
        let hide_caret = start < caret && caret < end;
        if let Some(tab) = self.tab_mut() {
            if let Some(pos) = tab.folds.iter().position(|(s, _)| *s == start) {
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

    pub fn fold_all_headings(&mut self) {
        if !self.markdown_active() {
            return;
        }
        let ranges = self.fold_ranges();
        if ranges.is_empty() {
            self.toast("没有可折叠的标题");
            return;
        }
        if let Some(tab) = self.tab_mut() {
            tab.folds = ranges;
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

    /// 大纲面板：复用命令面板的 Picker 模式，回车跳转到标题行。
    pub fn open_outline(&mut self) {
        if !self.markdown_active() {
            self.toast("仅 Markdown 文件支持大纲");
            return;
        }
        let Some(tab) = self.tab() else { return };
        let headings = self.heading_lines();
        if headings.is_empty() {
            self.toast("当前文件没有标题");
            return;
        }
        let items: Vec<CommandItem> = headings
            .into_iter()
            .map(|(line, level, title)| CommandItem {
                label: format!("{}{}", "  ".repeat(level.saturating_sub(1) as usize), title),
                action: PaletteAction::Symbol {
                    offset: tab.doc.buffer.line_start(line),
                },
            })
            .collect();
        self.open_picker("大纲：输入以过滤标题", items, None);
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
            CMD_EXIT => self.request_exit(),
            CMD_UNDO => self.undo(),
            CMD_REDO => self.redo(),
            CMD_CUT => self.cut(),
            CMD_COPY => self.copy(),
            CMD_PASTE => self.paste(),
            CMD_SELECT_ALL => self.select_all(),
            CMD_FIND => self.show_find(false),
            CMD_REPLACE => self.show_find(true),
            CMD_GOTO => self.open_palette_with(":"),
            CMD_FORMAT_DOC => self.format_active(false),
            CMD_FORMAT_SEL => self.format_active(true),
            CMD_PALETTE => self.open_palette(),
            CMD_PREVIEW => {
                self.toggle_preview();
                self.sync_menu_checks();
            }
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
            CMD_THEME_DARK => self.set_theme("dark"),
            CMD_THEME_LIGHT => self.set_theme("light"),
            CMD_THEME_SOLARIZED => self.set_theme("solarized"),
            CMD_SETTINGS => {
                self.open_settings();
            }
            CMD_PLUGIN_DIR => {
                let dir = self.config_dir.join("plugins");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
            }
            CMD_ABOUT => {
                self.message(
                    "关于 Feather",
                    "Feather 轻量文本编辑器 0.1.0\nRust + Direct2D 1.1 + DirectWrite\n插件：QuickJS（油猴式 JS）\n\n零遥测 · 单进程 · 无自动更新",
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
            CMD_FOLD_ALL => self.fold_all_headings(),
            CMD_UNFOLD_ALL => self.unfold_all(),
            CMD_OUTLINE => self.open_outline(),
            CMD_COPY_WORD => self.copy_as_word(),
            CMD_DUPLICATE_LINE => self.duplicate_selection_lines(),
            CMD_MOVE_LINE_UP => self.move_selection_lines(true),
            CMD_MOVE_LINE_DOWN => self.move_selection_lines(false),
            CMD_SELECT_LINE => self.select_current_lines(),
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
        let Ok(bytes) = std::fs::read(&path) else {
            self.toast("读取文件失败");
            return;
        };
        let text = feather_core::decode_as(&bytes, encoding);
        let eol = feather_core::encoding::detect_eol(&text);
        let sel = self.tabs[idx].sel;
        let len = self.tabs[idx].doc.buffer.len();
        self.tabs[idx].doc.edit(sel, (0, len), &text);
        self.tabs[idx].doc.undo.clear();
        self.tabs[idx].doc.encoding = encoding;
        self.tabs[idx].doc.eol = eol;
        self.tabs[idx].sel = Selection::new(0);
        let meta = std::fs::metadata(&path).ok();
        self.tabs[idx].doc.mark_saved(
            meta.as_ref().and_then(|m| m.modified().ok()),
            meta.map(|m| m.len()).unwrap_or(bytes.len() as u64),
        );
        Self::reparse_tab(&mut self.tabs[idx]);
        self.toast(format!("已按 {} 重新解码", encoding.label()));
        self.update_title();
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
        let _ = self.settings.save(&self.settings_path);
        self.sync_menu_checks();
        self.toast(format!("主题: {}", theme_label(name)));
        self.invalidate();
    }

    fn persist_settings(&mut self) {
        let _ = self.settings.save(&self.settings_path);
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
                    rows: vec![Self::settings_toggle_row(
                        "中键/右键关闭标签页",
                        Some("在标签页上点击鼠标中键或右键即可关闭"),
                        SettingId::CloseTabClick,
                        s.editor.close_tab_on_middle_or_right,
                    )],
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
                    ],
                });
            }
            SettingsPage::Files => {
                groups.push(SettingsGroup {
                    title: "文件".to_string(),
                    rows: vec![Self::settings_toggle_row(
                        "保存时格式化",
                        Some("保存后调用已配置的格式化工具"),
                        SettingId::FormatOnSave,
                        s.format.on_save,
                    )],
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
                            "打开插件目录",
                            Some("在资源管理器中打开用户插件目录"),
                            SettingId::PluginOpenDir,
                            "打开",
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
                        plugin_rows.push(SettingRow {
                            label: format!("{} / {}", info.name, cmd),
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
            SettingId::HighlightCurrent => {
                self.settings.editor.highlight_current_line =
                    !self.settings.editor.highlight_current_line;
                self.persist_settings();
            }
            SettingId::AutoIndent => {
                self.settings.editor.auto_indent = !self.settings.editor.auto_indent;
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
            SettingId::CloseTabClick => {
                self.settings.editor.close_tab_on_middle_or_right =
                    !self.settings.editor.close_tab_on_middle_or_right;
                self.persist_settings();
            }
            SettingId::RestoreSession => {
                self.settings.files.restore_session = !self.settings.files.restore_session;
                self.persist_settings();
            }
            SettingId::FormatOnSave => {
                self.settings.format.on_save = !self.settings.format.on_save;
                self.persist_settings();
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
            SettingId::PluginOpenDir => {
                let dir = self.config_dir.join("plugins");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                return;
            }
            SettingId::LanguageDir => {
                let dir = self.config_dir.join("languages");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                return;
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
        let gap = 1.0 * s;
        let group_gap = 10.0 * s;
        let width = self.settings_sidebar_width();
        let mut y = 12.0 * s;
        let mut out = Vec::new();
        for (index, group) in SettingsPage::SIDEBAR_GROUPS.iter().enumerate() {
            if index > 0 {
                y += group_gap;
            }
            for page in group.iter() {
                out.push((*page, 0.0, y, width, y + item_h));
                y += item_h + gap;
            }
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
                        self.set_theme_index(index);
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

    fn open_palette_mode(&mut self, mode: PaletteMode) {
        self.palette.active = true;
        self.palette.mode = mode;
        self.palette.title = None;
        self.palette.query.clear();
        self.palette.selected = 0;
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
        self.palette.query = query.to_string();
        self.palette.selected = 0;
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
        self.palette.query.clear();
        self.palette.selected = 0;
        self.palette.items = items;
        self.pending_reply = reply;
        self.filter_palette();
        self.focus = Focus::Palette;
        self.invalidate();
    }

    fn palette_query_changed(&mut self) {
        if self.palette.mode != PaletteMode::Picker {
            let old = self.palette.mode;
            self.update_palette_mode();
            if self.palette.mode != old {
                self.rebuild_palette_items();
            }
        }
        self.filter_palette();
    }

    fn update_palette_mode(&mut self) {
        if self.palette.mode == PaletteMode::Picker {
            return;
        }
        self.palette.mode = match self.palette.query.chars().next() {
            Some('>') => PaletteMode::OnlyCommands,
            Some('@') => PaletteMode::Symbols,
            Some(':') => PaletteMode::Lines,
            _ => PaletteMode::Commands,
        };
    }

    fn palette_raw_query(&self) -> String {
        let q = self.palette.query.as_str();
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
            PaletteMode::Picker => {}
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
            if !scoped {
                continue;
            }
            for cmd in &info.commands {
                let accel = self.plugin_binding_text(info, cmd);
                let label = match accel {
                    Some(a) => format!("插件: {} / {}  [{}]", info.name, cmd, a),
                    None => format!("插件: {} / {}", info.name, cmd),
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
        let Some(tab) = self.tab() else {
            return Vec::new();
        };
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
        self.palette.filtered = self
            .palette
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| q.is_empty() || item.label.to_ascii_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect();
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
        // ui.input 的空列表：直接回传当前输入文本。
        if self.palette.mode == PaletteMode::Picker
            && self.palette.items.is_empty()
            && self.pending_reply.is_some()
        {
            let text = self.palette.query.clone();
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

    fn finish_pending_reply(&mut self, value: Option<String>) {
        if let Some(reply) = self.pending_reply.take() {
            match reply {
                PendingReply::Ui(tx) => {
                    let _ = tx.send(value);
                }
            }
        }
        self.palette.active = false;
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
                HostEvent::Ops { plugin, ops } => {
                    if self.plugin_enabled(&plugin) {
                        self.apply_plugin_ops(&plugin, ops);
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

    fn apply_plugin_ops(&mut self, plugin: &str, ops: Vec<PluginOp>) {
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

        // 从后往前应用替换，避免偏移失效
        replacements.sort_by(|a, b| b.0.cmp(&a.0));
        for (a, b, text) in replacements {
            let len = self.tabs[self.active].doc.buffer.len();
            let a = a.min(len);
            let b = b.min(len).max(a);
            self.apply_edit((a, b), &text);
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
        self.settings.font.size * self.scale
    }

    pub fn line_height(&self) -> f32 {
        self.font_px() * self.settings.font.line_height
    }

    pub fn edge_padding(&self) -> f32 {
        8.0 * self.scale
    }

    pub fn tab_bar_height(&self) -> f32 {
        34.0 * self.scale
    }

    pub fn status_height(&self) -> f32 {
        if self.settings.editor.show_status_bar {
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
        self.status = Some((msg.into(), Instant::now()));
        self.invalidate();
    }

    pub fn message(&mut self, title: &str, text: &str) {
        let t = wide(title);
        let m = wide(text);
        unsafe {
            MessageBoxW(
                self.hwnd,
                PCWSTR(m.as_ptr()),
                PCWSTR(t.as_ptr()),
                MB_ICONINFORMATION,
            );
        }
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
            }
            4 => {
                self.check_external_change();
            }
            5 => {
                self.save_snapshot();
            }
            _ => {}
        }
    }

    fn check_external_change(&mut self) {
        let Some(tab) = self.tab() else { return };
        let Some(path) = tab.doc.path.clone() else { return };
        let Ok(meta) = std::fs::metadata(&path) else { return };
        let mtime = meta.modified().ok();
        if tab.doc.file_mtime == mtime && tab.doc.file_size == meta.len() {
            return;
        }
        if !tab.doc.is_dirty() {
            self.reload_from_disk(&path, true);
            return;
        }
        if tab.external_conflict {
            return;
        }
        let result = unsafe {
            MessageBoxW(
                self.hwnd,
                w!("文件已被外部修改，是否重新加载？本地未保存的修改将丢失。"),
                w!("Feather"),
                windows::Win32::UI::WindowsAndMessaging::MB_YESNO,
            )
        };
        if result == IDYES {
            self.reload_from_disk(&path, false);
        } else {
            if let Some(tab) = self.tab_mut() {
                tab.external_conflict = true;
            }
        }
    }

    fn reload_from_disk(&mut self, path: &Path, silent: bool) {
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let decoded = feather_core::decode(&bytes);
        let text = decoded.text.clone();
        let Some(tab) = self.tab_mut() else { return };
        let sel = tab.sel;
        tab.doc.edit(sel, (0, tab.doc.buffer.len()), &text);
        tab.doc.undo.clear();
        tab.doc.mark_saved(
            std::fs::metadata(path).ok().and_then(|m| m.modified().ok()),
            bytes.len() as u64,
        );
        tab.sel = Selection::new(0);
        tab.external_conflict = false;
        tab.scroll_y = 0.0;
        Self::reparse_tab(tab);
        if !silent {
            self.toast("已重新加载");
        } else {
            self.toast("文件已更新，已自动重载");
        }
        self.invalidate();
    }

    pub fn on_focus(&mut self, focused: bool) {
        if focused {
            self.check_external_change();
        }
    }

    pub fn handle_ime_composition(&mut self, lparam: LPARAM) {
        let flags = lparam.0 as u32;
        const GCS_RESULTSTR: u32 = 0x0800;
        const GCS_COMPSTR: u32 = 0x0008;
        if flags & GCS_RESULTSTR != 0 {
            if let Some(text) = feather_win::ime::composition_string(self.hwnd, true) {
                self.insert_text(&text);
            }
        }
        if flags & GCS_COMPSTR != 0 {
            self.ime_composition = feather_win::ime::composition_string(self.hwnd, false);
        }
        self.update_ime_position();
    }

    pub fn update_ime_position(&mut self) {
        let line_h = self.line_height();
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
        let x = self.edge_padding().round() as i32;
        let y = (self.editor_top(self.window_h) + self.edge_padding()).round() as i32;
        feather_win::ime::set_ime_position(self.hwnd, x, y, line_h.round() as i32);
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
        if self.palette.active {
            if !ch.is_control() {
                if self.palette.mode == PaletteMode::Picker {
                    self.palette.query.push(ch);
                    self.filter_palette();
                } else {
                    self.palette.query.push(ch);
                    self.palette_query_changed();
                }
            }
            return;
        }
        if self.find.active && self.focus != Focus::Editor {
            if !ch.is_control() {
                if self.find.focus_replace {
                    self.find.replacement.push(ch);
                } else {
                    self.find.query.push(ch);
                    self.refresh_find_matches();
                }
                self.invalidate();
            }
            return;
        }
        if ch == '\r' || ch == '\n' {
            self.insert_newline();
            return;
        }
        if ch == '\t' {
            self.insert_tab();
            return;
        }
        if ch.is_control() {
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

        if self.palette.active {
            match vk_num {
                0x26 => self.palette_move(-1), // Up
                0x28 => self.palette_move(1),  // Down
                0x0D => {
                    self.suppress_char = true;
                    self.palette_execute();
                }
                0x1B => {
                    if self.pending_reply.is_some() {
                        self.finish_pending_reply(None);
                    } else {
                        self.palette.active = false;
                        self.focus = Focus::Editor;
                        self.invalidate();
                    }
                }
                0x08 => {
                    self.palette.query.pop();
                    self.palette_query_changed();
                }
                _ => {}
            }
            return;
        }

        if self.find.active && self.focus != Focus::Editor {
            match vk_num {
                0x1B => self.close_find(),
                0x0D => {
                    self.suppress_char = true;
                    if self.find.replace_mode && self.find.focus_replace {
                        self.replace_current();
                    } else {
                        self.find_next(shift);
                    }
                }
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
                0x08 => {
                    if self.find.focus_replace {
                        self.find.replacement.pop();
                    } else {
                        self.find.query.pop();
                        self.refresh_find_matches();
                    }
                    self.invalidate();
                }
                _ => {}
            }
            return;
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
                0xBB | 0x6B => {
                    self.settings.font.size = (self.settings.font.size + 1.0).min(40.0);
                    self.invalidate_wrap_caches();
                    let _ = self.settings.save(&self.settings_path);
                    self.invalidate();
                }
                0xBD | 0x6D => {
                    self.settings.font.size = (self.settings.font.size - 1.0).max(7.0);
                    self.invalidate_wrap_caches();
                    let _ = self.settings.save(&self.settings_path);
                    self.invalidate();
                }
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
                self.focus = Focus::Editor;
                self.invalidate();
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

    pub fn on_mouse_down(&mut self, x: f32, y: f32, shift: bool, double: bool) {
        if self.palette.active {
            // 点击面板外关闭
            self.palette.active = false;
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
        let tab_h = self.tab_bar_height();
        if y < tab_h {
            let metrics = self.tab_layout();
            let close_w = 22.0 * self.scale;
            for (i, (left, right, _active)) in metrics.iter().enumerate() {
                if x >= *left && x < *right {
                    if x > right - close_w {
                        self.close_tab(i);
                    } else {
                        self.activate(i);
                    }
                    return;
                }
            }
            // 加号按钮
            if let Some((plus_left, _)) = self.plus_button_pos() {
                if x >= plus_left {
                    self.new_untitled();
                }
            }
            return;
        }
        if self.find.active && y < self.editor_top(self.window_h) {
            self.handle_find_click(x, y);
            return;
        }
        // 选区浮动工具条 / 折叠三角优先响应。
        for (cmd, hit) in self.bubble_hits.clone() {
            if inside(x, y, hit) {
                self.command(cmd);
                return;
            }
        }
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
        if let Some(tab) = self.tab_mut() {
            if shift {
                tab.sel.select_to(offset);
            } else {
                tab.sel.collapse_to(offset);
            }
        }
        self.mouse_down = true;
        self.dragging = true;
        self.focus = Focus::Editor;

        if double {
            self.select_word_at(offset);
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
            tab.sel = Selection::with_anchor(end, start);
        }
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        if self.scrollbar_drag {
            self.scrollbar_drag_to(y);
            return;
        }
        if !self.dragging {
            return;
        }
        let layout = self.editor_layout();
        if x < layout.editor_left || y < layout.editor_top {
            return;
        }
        let offset = self.offset_at_point(x, y);
        if let Some(tab) = self.tab_mut() {
            tab.sel.select_to(offset);
        }
        self.scroll_to_caret();
        self.invalidate();
    }

    /// 标签栏上的中键/右键：开启配置后直接关闭对应标签页。
    pub fn on_tab_aux_click(&mut self, x: f32, y: f32) {
        if !self.settings.editor.close_tab_on_middle_or_right || y >= self.tab_bar_height() {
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
    pub fn on_rbutton_up(&mut self, x: f32, y: f32, shift: bool) {
        if self.palette.active {
            return;
        }
        if y < self.tab_bar_height() {
            let metrics = self.tab_layout();
            for (i, (left, right, _)) in metrics.iter().enumerate() {
                if x >= *left && x < *right {
                    if self.settings.editor.close_tab_on_middle_or_right && !shift {
                        self.close_tab(i);
                    } else {
                        self.show_tab_context_menu(i, x, y);
                    }
                    return;
                }
            }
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

    fn show_tab_context_menu(&mut self, index: usize, x: f32, y: f32) {
        const CMD_TAB_COPY_NAME: u16 = 0xE200;
        const CMD_TAB_COPY_DIR: u16 = 0xE201;
        const CMD_TAB_COPY_FULL: u16 = 0xE202;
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
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let name_label = wide("复制文件名(&N)");
            let _ = AppendMenuW(menu, MF_STRING, CMD_TAB_COPY_NAME as usize, PCWSTR(name_label.as_ptr()));
            let dir_label = wide("复制路径(&P)");
            let dir_flags = MF_STRING
                | if dir.is_some() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                };
            let _ = AppendMenuW(menu, dir_flags, CMD_TAB_COPY_DIR as usize, PCWSTR(dir_label.as_ptr()));
            let full_label = wide("复制完整路径(&F)");
            let full_flags = MF_STRING
                | if full.is_some() {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                };
            let _ = AppendMenuW(
                menu,
                full_flags,
                CMD_TAB_COPY_FULL as usize,
                PCWSTR(full_label.as_ptr()),
            );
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

    pub fn on_mouse_up(&mut self) {
        self.mouse_down = false;
        self.dragging = false;
        self.scrollbar_drag = false;
        self.invalidate();
    }

    pub fn on_wheel(&mut self, delta: i32, x: f32, y: f32, shift: bool, ctrl: bool) {
        if ctrl
            && y >= self.editor_top(self.window_h)
            && y <= self.window_h - self.status_height()
        {
            let step = if delta > 0 { 1.0 } else if delta < 0 { -1.0 } else { 0.0 };
            if step != 0.0 {
                self.settings.font.size =
                    (self.settings.font.size + step).clamp(7.0, 48.0);
                self.invalidate_wrap_caches();
                let _ = self.settings.save(&self.settings_path);
                if let Some(win) = self.preview.as_mut() {
                    win.heights.clear();
                }
                self.invalidate();
                self.update_ime_position();
            }
            return;
        }
        let _ = x;
        let line_h = self.line_height();
        let amount = -(delta as f32 / 120.0) * line_h * 3.0;
        let editor_h = self.editor_height(self.window_h);
        let layout = self.editor_layout();
        if self.settings.editor.word_wrap {
            let width = (layout.editor_right - layout.text_left - self.edge_padding()).max(40.0);
            self.scroll_wrap(amount, width);
        } else if let Some(tab) = self.tabs.get(self.active) {
            let line_count = tab.doc.buffer.line_count();
            let visible = visible_count(&tab.folds, line_count) as f32;
            let total = visible * line_h;
            let max = (total - editor_h).max(0.0);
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

    fn handle_find_click(&mut self, x: f32, y: f32) {
        let row_h = self.find_row_height();
        let top = self.tab_bar_height();
        let bar = self.editor_layout();
        let left = bar.gutter_left + 12.0;
        let field_w = (bar.editor_right - bar.editor_left - 320.0 * self.scale).max(120.0);
        let query_rect = (left, top + 4.0, left + field_w, top + row_h - 4.0);
        let replace_rect = (
            left,
            top + row_h + 2.0,
            left + field_w,
            top + row_h * 2.0 - 4.0,
        );
        if inside(x, y, query_rect) {
            self.find.focus_replace = false;
            self.focus = Focus::FindQuery;
            self.invalidate();
            return;
        }
        if self.find.replace_mode && inside(x, y, replace_rect) {
            self.find.focus_replace = true;
            self.focus = Focus::FindReplace;
            self.invalidate();
            return;
        }
        // 按钮区域
        let bx = query_rect.2 + 8.0;
        let btn = |i: f32| (bx + i * 34.0 * self.scale, top + 4.0, bx + (i + 1.0) * 34.0 * self.scale, top + row_h - 4.0);
        if inside(x, y, btn(0.0)) {
            self.find.options.case_sensitive = !self.find.options.case_sensitive;
            self.refresh_find_matches();
        } else if inside(x, y, btn(1.0)) {
            self.find.options.whole_word = !self.find.options.whole_word;
            self.refresh_find_matches();
        } else if inside(x, y, btn(2.0)) {
            self.find.options.use_regex = !self.find.options.use_regex;
            self.refresh_find_matches();
        } else if inside(x, y, btn(3.0)) {
            self.find_next(true);
        } else if inside(x, y, btn(4.0)) {
            self.find_next(false);
        } else if inside(x, y, btn(5.0)) {
            self.close_find();
        } else if self.find.replace_mode {
            let ry = top + row_h + 2.0;
            let ra = (bx, ry, bx + 74.0 * self.scale, ry + row_h - 6.0);
            let rb = (bx + 78.0 * self.scale, ry, bx + 164.0 * self.scale, ry + row_h - 6.0);
            if inside(x, y, ra) {
                self.replace_current();
            } else if inside(x, y, rb) {
                self.replace_all();
            }
        }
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
                let label = if tab.doc.is_dirty() {
                    format!("{name} ●")
                } else {
                    name
                };
                (label, index == self.active)
            })
            .collect();
        let font = 12.5 * self.scale;
        let padding = 12.0 * self.scale;
        let close_w = 20.0 * self.scale;
        let mut out: Vec<(f32, f32, bool)> = Vec::new();
        let (w, _) = self.renderer.size();
        let w = w as f32;
        let mut x = 0.0f32;
        for (index, (label, _)) in labels.iter().enumerate() {
            let text_w = self
                .renderer
                .measure_text(label, font, None, false)
                .unwrap_or(80.0);
            let mut width =
                (text_w + padding * 2.0 + close_w).clamp(110.0 * self.scale, 220.0 * self.scale);
            if out.is_empty() {
                width = width.max(120.0 * self.scale);
            }
            if x + width > w - 40.0 * self.scale && !out.is_empty() {
                break;
            }
            out.push((x, x + width, index == self.active));
            x += width;
        }
        out
    }

    pub fn plus_button_pos(&mut self) -> Option<(f32, f32)> {
        let layout = self.tab_layout();
        let x = layout.last().map(|(_, r, _)| *r).unwrap_or(0.0) + 8.0 * self.scale;
        Some((x, x + 28.0 * self.scale))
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
        let gutter_w = if self.settings.editor.show_line_numbers {
            char_w * digits as f32 + 16.0 * self.scale
        } else {
            8.0 * self.scale
        };
        EditorLayout {
            gutter_left: 0.0,
            gutter_w,
            editor_left: gutter_w,
            editor_right,
            editor_top,
            editor_bottom,
            text_left: gutter_w + self.edge_padding(),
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
        if line_count > 50_000 {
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
        let total_h = self.scroll_content_height();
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
            if line_count > 50_000 {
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
            let idx = self.active;
            if idx >= self.tabs.len() {
                return;
            }
            let (line_count, folds) = {
                let tab = &self.tabs[idx];
                (tab.doc.buffer.line_count(), tab.folds.clone())
            };
            if line_count > 50_000 {
                let target = (rel * line_count as f32).round() as usize;
                if let Some(tab) = self.tabs.get_mut(idx) {
                    tab.wrap_top = target.min(line_count.saturating_sub(1));
                    tab.wrap_off = 0.0;
                }
                self.invalidate();
                return;
            }
            let width = self.wrap_text_width();
            let viewport = self.editor_height(self.window_h);
            let target = rel * sb.max_scroll;
            let mut acc = 0.0f32;
            let mut line = 0usize;
            let mut guard = 0usize;
            while line < line_count && guard < 200_000 {
                if let Some((_, end)) = fold_containing(&folds, line) {
                    line = end;
                    guard += 1;
                    continue;
                }
                let block = self.line_block_height(idx, line, width);
                if acc + block > target || line + 1 >= line_count {
                    break;
                }
                acc += block;
                line += 1;
                guard += 1;
            }
            let block = self.line_block_height(idx, line.min(line_count.saturating_sub(1)), width);
            let max_off = (block - viewport).max(0.0);
            let off = (target - acc).clamp(0.0, max_off);
            if let Some(tab) = self.tabs.get_mut(idx) {
                tab.wrap_top = line.min(line_count.saturating_sub(1));
                tab.wrap_off = off;
            }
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

    fn compute_wrap_segments(&mut self, text: &str, line_start: usize, width: f32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if text.is_empty() {
            out.push((line_start, line_start));
            return out;
        }
        let font = self.font_px();
        let family = self.settings.font.family.clone();
        let chars: Vec<(usize, char)> = text.char_indices().collect();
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
            let mut end = fit.max(start + 1).min(total);
            // 优先在空白处折行
            if end < total {
                let slice = &text[chars[start].0..chars[end].0];
                if let Some(pos) = slice.rfind(|c: char| c == ' ' || c == '\t') {
                    let cut = chars[start].0 + pos + 1;
                    if let Ok(next) = chars.binary_search_by_key(&cut, |(b, _)| *b) {
                        if next > start {
                            end = next;
                        }
                    }
                }
            }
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
        if idx >= self.tabs.len() {
            return;
        }
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let editor_h = self.editor_height(self.window_h);
        let top_limit = line_count.saturating_sub(1);
        let folds = self.tabs[idx].folds.clone();
        let mut top = self.tabs[idx].wrap_top.min(top_limit);
        let mut off = self.tabs[idx].wrap_off + amount;
        let mut guard = 0;
        while off < 0.0 && top > 0 && guard < 10000 {
            top -= 1;
            if let Some((start, _)) = fold_containing(&folds, top) {
                top = start;
            }
            off += self.line_block_height(idx, top, width);
            guard += 1;
        }
        while top < top_limit && off >= self.line_block_height(idx, top, width) && guard < 20000 {
            off -= self.line_block_height(idx, top, width);
            top += 1;
            if let Some((_, end)) = fold_containing(&folds, top) {
                top = end;
            }
            guard += 1;
        }
        if off < 0.0 {
            off = 0.0;
        }
        if top == top_limit {
            let block = self.line_block_height(idx, top, width);
            off = off.min((block - editor_h).max(0.0));
        }
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.wrap_top = top;
            tab.wrap_off = off.max(0.0);
        }
        self.invalidate();
    }

    fn scroll_to_caret_wrap(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let width = self.wrap_text_width();
        let line_h = self.line_height();
        let editor_h = self.editor_height(self.window_h);
        let line_count = self.tabs[idx].doc.buffer.line_count();
        let folds = self.tabs[idx].folds.clone();
        let (line, row, _x) = self.caret_visual(idx, width);
        let mut top = self.tabs[idx].wrap_top.min(line_count.saturating_sub(1));
        let mut off = self.tabs[idx].wrap_off;
        let mut y = -off;
        let mut l = top;
        let mut guard = 0;
        while l < line && guard < 20000 {
            if let Some((_, end)) = fold_containing(&folds, l) {
                l = end;
                guard += 1;
                continue;
            }
            y += self.line_block_height(idx, l, width);
            if y > editor_h {
                break;
            }
            l += 1;
            guard += 1;
        }
        let row_y = row as f32 * line_h;
        if line < top {
            // 光标位于当前视口上方（例如 Ctrl+Home）：必须同时重置起始行，
            // 只把偏移归零会让视口停在此前的行上，看不到第一行。
            top = line;
            off = 0.0;
        } else if l < line {
            top = line;
            off = if self.settings.editor.typewriter_mode {
                (row_y - (editor_h * 0.5 - line_h * 0.5)).max(0.0)
            } else {
                row_y
            };
        } else {
            let caret_top = y + row_y;
            if self.settings.editor.typewriter_mode {
                off += caret_top + line_h * 0.5 - editor_h * 0.5;
                if off < 0.0 {
                    off = 0.0;
                }
            } else if caret_top < 0.0 {
                off += caret_top;
            } else if caret_top + line_h > editor_h {
                off += caret_top + line_h - editor_h;
            }
            if off < 0.0 {
                top = line;
                off = row_y;
            }
            let block = self.line_block_height(idx, top, width);
            let max_off = (block - editor_h).max(0.0);
            off = off.min(max_off).max(0.0);
        }
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.wrap_top = top;
            tab.wrap_off = off.max(0.0);
        }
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
            let vis = ((y - layout.editor_top + tab.scroll_y) / line_h).floor() as isize;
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
    pub editor_left: f32,
    pub editor_right: f32,
    pub editor_top: f32,
    pub editor_bottom: f32,
    pub text_left: f32,
}

// ---------------------------------------------------------------------------
// 工具函数
// ---------------------------------------------------------------------------

fn clean_path(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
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

/// 解析 ATX 标题行，返回 `(层级, 标题文本)`。
fn parse_heading(line: &str) -> Option<(u8, String)> {
    let trimmed = line.trim_start();
    let mut level = 0usize;
    for ch in trimmed.chars() {
        if ch == '#' && level < 6 {
            level += 1;
        } else {
            break;
        }
    }
    if level == 0 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    Some((level as u8, rest.trim().to_string()))
}

/// 折叠区之前被隐藏的行数（标题行本身不计入隐藏）。
fn hidden_before(folds: &[(usize, usize)], line: usize) -> usize {
    let mut hidden = 0usize;
    for (start, end) in folds {
        let body_start = start + 1;
        if *end <= line {
            hidden += end.saturating_sub(body_start);
        } else if body_start < line {
            hidden += line - body_start;
        }
    }
    hidden
}

/// 该行是否属于被折叠隐藏的正文（标题行返回 `None`）。
fn fold_containing(folds: &[(usize, usize)], line: usize) -> Option<(usize, usize)> {
    folds
        .iter()
        .find(|(start, end)| *start < line && line < *end)
        .copied()
}

pub(crate) fn visible_count(folds: &[(usize, usize)], line_count: usize) -> usize {
    let hidden: usize = folds
        .iter()
        .map(|(start, end)| end.saturating_sub(start + 1))
        .sum();
    line_count.saturating_sub(hidden)
}

/// 第 `visible` 个可见行对应的真实行号。
fn line_at_visible(folds: &[(usize, usize)], visible: usize, line_count: usize) -> usize {
    let mut line = 0usize;
    let mut remaining = visible;
    while line < line_count {
        if let Some((start, end)) = fold_containing(folds, line) {
            debug_assert!(start <= line);
            line = end;
            continue;
        }
        if remaining == 0 {
            return line;
        }
        remaining -= 1;
        line += 1;
    }
    line_count.saturating_sub(1)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn normalize_eol(text: &str, eol: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    if eol == "\n" {
        unified
    } else {
        unified.replace('\n', eol)
    }
}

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

/// 从一行文本中提取「定义名」，供命令面板 `@` 模式使用。
fn symbol_name(language: &str, line: &str) -> Option<String> {    let trimmed = line.trim_start();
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
    fn version_ordering() {
        assert!(version_lt("1.2.9", "1.2.10"));
        assert!(version_lt("0.9", "1.0"));
        assert!(!version_lt("1.0", "1.0"));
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
            let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
            let reopen = CreatePopupMenu().unwrap_or_default();
            self.append_menu_item(reopen, CMD_REOPEN_UTF8, "以 UTF-8 打开");
            self.append_menu_item(reopen, CMD_REOPEN_GBK, "以 GBK/ANSI 打开");
            self.append_menu_item(reopen, CMD_REOPEN_UTF16, "以 UTF-16 LE 打开");
            let _ = AppendMenuW(file, MF_POPUP, reopen.0 as usize, w!("重新打开"));
            let _ = AppendMenuW(file, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(file, CMD_CLOSE_TAB, "关闭标签页(&W)");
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
            self.append_menu_item(view, CMD_WORD_WRAP, "自动换行");
            self.append_menu_item(view, CMD_LINE_NUMBERS, "显示行号");
            self.append_menu_item(view, CMD_STATUS_BAR, "状态栏");
            let _ = AppendMenuW(view, MF_SEPARATOR, 0, PCWSTR::null());
            self.append_menu_item(theme, CMD_THEME_DARK, "暗色");
            self.append_menu_item(theme, CMD_THEME_LIGHT, "亮色");
            self.append_menu_item(theme, CMD_THEME_SOLARIZED, "日光");
            self.append_menu_item(theme, CMD_THEME_HC, "高对比");
            let _ = AppendMenuW(view, MF_POPUP, theme.0 as usize, w!("主题(&T)"));
            let _ = AppendMenuW(menu, MF_POPUP, view.0 as usize, w!("查看"));

            self.append_menu_item(options, CMD_SETTINGS, "设置…");
            let _ = AppendMenuW(menu, MF_POPUP, options.0 as usize, w!("选项"));

            self.append_menu_item(help, CMD_ABOUT, "关于");
            let _ = AppendMenuW(menu, MF_POPUP, help.0 as usize, w!("帮助"));

            if let Some(old) = self.menu.take() {
                let _ = DestroyMenu(old);
            }
            self.menu = Some(menu);
            let _ = SetMenu(self.hwnd, menu);
        }
        self.sync_menu_checks();
    }

    /// 同步菜单项的 √ 状态（行号、换行、预览、主题等）。
    pub fn sync_menu_checks(&self) {
        unsafe {
            let menu = GetMenu(self.hwnd);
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
            set(CMD_STATUS_BAR, self.settings.editor.show_status_bar);
            let theme = self.settings.theme.to_ascii_lowercase();
            set(CMD_THEME_DARK, theme == "dark");
            set(CMD_THEME_LIGHT, theme == "light");
            set(CMD_THEME_SOLARIZED, theme == "solarized");
            set(CMD_THEME_HC, theme == "high-contrast");
        }
    }
}

impl App {
    pub fn on_lbutton_down(&mut self, x: f32, y: f32, shift: bool) {
        // 双击检测：同一位置 500ms 内两次
        let now = Instant::now();
        let mut double = false;
        if let Some((t, px, py)) = self
            .tab()
            .and_then(|t| t.last_click)
        {
            if now.duration_since(t).as_millis() < 500
                && (px as f32 - x).abs() < 4.0
                && (py as f32 - y).abs() < 4.0
            {
                double = true;
            }
        }
        if let Some(tab) = self.tab_mut() {
            tab.last_click = Some((now, x as usize, y as usize));
        }
        self.on_mouse_down(x, y, shift, double);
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
