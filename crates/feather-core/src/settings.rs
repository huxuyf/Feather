use std::collections::BTreeMap;
use std::path::Path;

/// 应用设置。字段与文档 §13.2 `settings.jsonc` 对齐。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    /// 主题是否跟随系统深浅色（开启后启动与系统主题变化时自动切换 light/dark）。
    pub follow_system_theme: bool,
    /// 「查看 → 打开终端」使用的终端：`auto` / `cmd` / `powershell` / `wt`。
    pub external_terminal: String,
    pub font: FontSettings,
    pub editor: EditorSettings,
    pub files: FilesSettings,
    pub format: FormatSettings,
    pub preview: PreviewSettings,
    pub plugins: PluginSettings,
    /// 查找栏记忆：开关状态与搜索历史（退出时写入，下次启动恢复）。
    pub find: FindSettings,
    /// 主窗口位置/大小/最大化记忆。
    pub window: WindowSettings,
    /// 快捷键覆盖：键为命令标识（如 `file.save`、`plugin:<id>:<cmd>`），值为 `Ctrl+Shift+P` 形式。
    pub keybindings: BTreeMap<String, String>,
    /// 按语言覆盖：`languages.python.tab_width` / `languages.python.keybindings`。
    pub languages: BTreeMap<String, LanguageOverride>,
    /// 文件关联：键为格式 id（与 `assoc_icons/<id>.ico` 对应）。
    pub associations: BTreeMap<String, Association>,
}

/// 单个格式的文件关联配置。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Association {
    /// 是否默认由 Feather 打开该格式。
    pub enabled: bool,
    /// 图标：`assoc_icons` 下的文件名，或绝对路径；空 = 使用 `<格式 id>.ico`。
    pub icon: String,
}

/// 语言级覆盖（配置层级：默认 → 全局 → 语言）。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LanguageOverride {
    pub tab_width: Option<usize>,
    pub use_spaces: Option<bool>,
    pub auto_indent: Option<bool>,
    /// 回车时列表自动续行（`1. ` → `2. `、`- ` → `- `）；缺省跟随全局。
    pub continue_lists: Option<bool>,
    /// 回车时行注释自动续行（`// ` → `// `）；缺省跟随全局。
    pub continue_comments: Option<bool>,
    /// 键为命令标识；空字符串表示在该语言下解除绑定。
    pub keybindings: BTreeMap<String, String>,
}

/// 合并语言覆盖后的编辑器行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveEditor {
    pub tab_width: usize,
    pub use_spaces: bool,
    pub auto_indent: bool,
    /// 回车时列表自动续行。
    pub continue_lists: bool,
    /// 回车时行注释自动续行。
    pub continue_comments: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FontSettings {
    pub family: String,
    pub cjk_family: String,
    pub size: f32,
    pub line_height: f32,
    pub ligatures: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    pub tab_width: usize,
    pub use_spaces: bool,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    /// 是否显示窗口底部状态栏。
    pub show_status_bar: bool,
    /// 是否显示编辑区左侧的导航窗格（目录树，默认关闭）。
    pub show_nav_pane: bool,
    /// 导航窗格宽度（逻辑像素，拖动分隔线调整，使用时钳制到 150–480）。
    pub nav_pane_width: f32,
    /// 是否显示窗口标题栏（OS 原生）；隐藏后菜单栏自绘在标签栏下方，
    /// 最小化/最大化/关闭按钮移至标签栏最右。
    pub show_title_bar: bool,
    /// 是否显示顶部标签栏；隐藏后编辑区顶到菜单栏/窗口顶部。
    pub show_tab_bar: bool,
    /// 标签页右侧是否显示关闭按钮 ×（关闭后用中键/双击/右键关闭）。
    pub show_tab_close_button: bool,
    pub highlight_current_line: bool,
    pub auto_indent: bool,
    /// 回车时列表自动续行：`1. ` → `2. `、`- `/`* `/`+ ` → 同前缀；空列表项退出。
    pub continue_lists: bool,
    /// 回车时行注释自动续行：整行为注释时下一行续接同一注释前缀；空注释行退出。
    pub continue_comments: bool,
    /// 在标签页上点击鼠标中键直接关闭标签页（默认关闭）。
    pub close_tab_on_middle: bool,
    /// 在标签页上点击鼠标右键直接关闭标签页；开启后 Shift+右键弹出菜单（默认关闭）。
    pub close_tab_on_right: bool,
    /// 双击标签页直接关闭（默认关闭）。
    pub close_tab_on_double: bool,
    /// 专注模式：淡化当前段落以外的内容。
    pub focus_mode: bool,
    /// 打字机模式：光标行固定在视口垂直居中。
    pub typewriter_mode: bool,
    /// 自动保存模式：`off` / `after_delay` / `on_focus_loss`。
    pub autosave: String,
    /// `after_delay` 模式下，停止编辑多久后保存（毫秒）。
    pub autosave_delay_ms: u64,
    /// 显示缩进参考线。
    pub indent_guides: bool,
    /// 显示不可见字符（空格点、Tab 箭头、行尾标记）。
    pub show_invisibles: bool,
    /// Ctrl+Tab 是否按最近使用（MRU）顺序切换；false 时按标签页顺序。
    pub ctrl_tab_mru: bool,
    /// 编辑器缩放（1.0 = 100%，范围 0.5~3.0）。
    pub zoom: f32,
    /// 窗口失活时是否降低不透明度。
    pub dim_inactive: bool,
    /// 智能 Home：Home 在「行首第 0 列」与「首个非空白字符」间往返（默认关闭，保持内置行为）。
    pub smart_home: bool,
    /// 保存时自动去除每行行尾空白（默认关闭）。
    pub trim_trailing_ws_on_save: bool,
    /// 折叠：行号左侧的独立一列显示折叠三角，标题、代码块、多行括号与注释可折叠（默认开启）。
    pub folding: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FilesSettings {
    pub encoding: String,
    pub eol: String,
    pub large_file_highlight_limit_mb: usize,
    pub restore_session: bool,
    /// 外部修改且本地无改动时自动重载（false 时走「重载 / 保留」询问）。
    pub auto_reload_unchanged: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FormatSettings {
    pub on_save: bool,
    pub tool_paths: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PreviewSettings {
    /// 预览缩放（1.0 = 100%，范围 0.5~3.0）。
    pub zoom: f32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    pub enabled: bool,
    /// 被单独停用的插件 id（即使总开关开启也不加载其命令）。
    pub disabled: Vec<String>,
    pub sandbox_memory_mb: u32,
    pub on_change_budget_ms: u64,
    pub command_timeout_ms: u64,
}

/// 查找栏记忆。开关状态与历史在退出时写入，启动时恢复（Notepad++ 行为）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FindSettings {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    /// 搜索历史，最近使用在前，最多保留 20 条。
    pub history: Vec<String>,
}

impl Default for FindSettings {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
            history: Vec::new(),
        }
    }
}

/// 主窗口位置记忆。`width`/`height` 为 0 表示尚无记录（首次关闭后写入）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    /// 退出时记住窗口位置/大小/最大化状态，下次启动恢复。
    pub remember: bool,
    /// 上次关闭时的窗口位置（屏幕坐标，含边框）。
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    /// 上次关闭时是否处于最大化。
    pub maximized: bool,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            remember: true,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            maximized: false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            follow_system_theme: false,
            external_terminal: "auto".to_string(),
            font: FontSettings::default(),
            editor: EditorSettings::default(),
            files: FilesSettings::default(),
            format: FormatSettings::default(),
            preview: PreviewSettings::default(),
            plugins: PluginSettings::default(),
            keybindings: std::collections::BTreeMap::new(),
            languages: BTreeMap::new(),
            associations: BTreeMap::new(),
            find: FindSettings::default(),
            window: WindowSettings::default(),
        }
    }
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            family: "Consolas".to_string(),
            cjk_family: "Microsoft YaHei UI".to_string(),
            size: 11.0,
            line_height: 1.35,
            ligatures: true,
        }
    }
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            tab_width: 4,
            use_spaces: true,
            word_wrap: false,
            show_line_numbers: true,
            show_status_bar: true,
            show_nav_pane: false,
            nav_pane_width: 220.0,
            show_title_bar: true,
            show_tab_bar: true,
            show_tab_close_button: true,
            highlight_current_line: true,
            auto_indent: true,
            continue_lists: true,
            continue_comments: true,
            close_tab_on_middle: false,
            close_tab_on_right: false,
            close_tab_on_double: false,
            focus_mode: false,
            typewriter_mode: false,
            autosave: "off".to_string(),
            autosave_delay_ms: 1000,
            indent_guides: false,
            show_invisibles: false,
            ctrl_tab_mru: true,
            zoom: 1.0,
            dim_inactive: false,
            smart_home: false,
            trim_trailing_ws_on_save: false,
            folding: true,
        }
    }
}

impl Default for FilesSettings {
    fn default() -> Self {
        Self {
            encoding: "auto".to_string(),
            eol: "preserve".to_string(),
            large_file_highlight_limit_mb: 8,
            restore_session: true,
            auto_reload_unchanged: true,
        }
    }
}

impl Default for FormatSettings {
    fn default() -> Self {
        let mut tool_paths = std::collections::BTreeMap::new();
        for name in [
            "biome",
            "prettier",
            "clang-format",
            "black",
            "rustfmt",
            "dotnet",
            "gofmt",
            "google-java-format",
            "csharpier",
            "shfmt",
            "sqlfluff",
            "pwsh",
        ] {
            tool_paths.insert(name.to_string(), String::new());
        }
        Self {
            on_save: false,
            tool_paths,
        }
    }
}

impl Default for PreviewSettings {
    fn default() -> Self {
        Self { zoom: 1.0 }
    }
}

impl Default for PluginSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            disabled: Vec::new(),
            sandbox_memory_mb: 32,
            on_change_budget_ms: 100,
            command_timeout_ms: 5000,
        }
    }
}

impl Settings {
    /// 从 JSONC 文本解析（容错：注释剥离失败时退回默认值）。
    pub fn from_str(text: &str) -> Self {
        Self::try_from_str(text).unwrap_or_default()
    }

    /// 严格解析：用于配置热重载，解析失败时保留旧配置。
    pub fn try_from_str(text: &str) -> Result<Self, serde_json::Error> {
        let cleaned = strip_jsonc(text);
        let mut value: serde_json::Value = serde_json::from_str(&cleaned)?;
        Self::migrate_legacy(&mut value);
        serde_json::from_value(value)
    }

    /// 旧版设置迁移：单一「中键/右键关闭标签页」开关拆分为中键、右键两个独立开关。
    fn migrate_legacy(value: &mut serde_json::Value) {
        let Some(editor) = value.get_mut("editor").and_then(|e| e.as_object_mut()) else {
            return;
        };
        let legacy = editor.remove("close_tab_on_middle_or_right");
        if legacy.and_then(|v| v.as_bool()).unwrap_or(false) {
            editor.insert("close_tab_on_middle".into(), serde_json::Value::Bool(true));
            editor.insert("close_tab_on_right".into(), serde_json::Value::Bool(true));
        }
    }

    /// 合并语言覆盖后的编辑器行为（缩进相关）。
    pub fn editor_for(&self, language: &str) -> EffectiveEditor {
        let over = self.languages.get(language);
        EffectiveEditor {
            tab_width: over
                .and_then(|o| o.tab_width)
                .unwrap_or(self.editor.tab_width)
                .max(1),
            use_spaces: over
                .and_then(|o| o.use_spaces)
                .unwrap_or(self.editor.use_spaces),
            auto_indent: over
                .and_then(|o| o.auto_indent)
                .unwrap_or(self.editor.auto_indent),
            continue_lists: over
                .and_then(|o| o.continue_lists)
                .unwrap_or(self.editor.continue_lists),
            continue_comments: over
                .and_then(|o| o.continue_comments)
                .unwrap_or(self.editor.continue_comments),
        }
    }

    /// 读取某语言下某命令的键位覆盖（空字符串视为解除绑定）。
    pub fn language_binding(&self, language: &str, key: &str) -> Option<Option<&str>> {
        let value = self.languages.get(language)?.keybindings.get(key)?;
        Some(if value.trim().is_empty() {
            None
        } else {
            Some(value.trim())
        })
    }

    pub fn from_file(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|s| Self::from_str(&s))
            .unwrap_or_default()
    }

    pub fn to_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, self.to_pretty())
    }
}

/// 把快捷键文本规范化，便于判断「Ctrl+Shift+X」与「shift+ctrl+x」是否冲突。
pub fn canonical_combo(text: &str) -> Option<String> {
    let mut parts: Vec<String> = text
        .split('+')
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    let key = parts.pop()?;
    let mut mods: Vec<String> = parts
        .into_iter()
        .map(|m| match m.as_str() {
            "control" => "ctrl".to_string(),
            "option" => "alt".to_string(),
            other => other.to_string(),
        })
        .collect();
    mods.sort();
    mods.dedup();
    let mut out = String::new();
    for m in mods {
        out.push_str(&m);
        out.push('+');
    }
    out.push_str(&key);
    Some(out)
}

/// 剥离 JSONC 的 `//`、`/* */` 注释（字符串内的不处理）。
pub fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
        } else if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonc_comments() {
        let src = r#"{
  // 字体
  "theme": "dark", /* 主题 */
  "font": { "family": "Consolas", "size": 12.0 }
}"#;
        let s = Settings::from_str(src);
        assert_eq!(s.theme, "dark");
        assert_eq!(s.font.family, "Consolas");
        assert_eq!(s.font.size, 12.0);
        assert_eq!(s.editor.tab_width, 4);
    }

    #[test]
    fn string_with_slashes() {
        let src = r#"{"theme":"a//b"}"#;
        let s: Settings = serde_json::from_str(&strip_jsonc(src)).unwrap();
        assert_eq!(s.theme, "a//b");
    }

    #[test]
    fn language_overrides_merge() {
        let src = r#"{
          "editor": { "tab_width": 4, "use_spaces": true, "auto_indent": true },
          "languages": {
            "python": { "tab_width": 8, "use_spaces": false },
            "yaml": { "keybindings": { "edit.formatDoc": "" } }
          }
        }"#;
        let s = Settings::from_str(src);
        let py = s.editor_for("python");
        assert_eq!(py.tab_width, 8);
        assert!(!py.use_spaces);
        assert!(py.auto_indent);
        let other = s.editor_for("rust");
        assert_eq!(other.tab_width, 4);
        assert!(other.use_spaces);
        assert_eq!(s.language_binding("yaml", "edit.formatDoc"), Some(None));
        assert_eq!(s.language_binding("python", "edit.formatDoc"), None);
    }

    #[test]
    fn continue_lists_default_on_and_overridable() {
        // 旧配置缺 continue_lists 字段：serde 默认补 true。
        let src = r#"{ "editor": { "tab_width": 4 } }"#;
        let s = Settings::from_str(src);
        assert!(s.editor.continue_lists);
        assert!(s.editor_for("python").continue_lists);

        // 全局关闭；语言覆盖可单独打开。
        let src = r#"{
          "editor": { "continue_lists": false },
          "languages": { "markdown": { "continue_lists": true } }
        }"#;
        let s = Settings::from_str(src);
        assert!(!s.editor.continue_lists);
        assert!(!s.editor_for("python").continue_lists);
        assert!(s.editor_for("markdown").continue_lists);
    }

    #[test]
    fn continue_comments_default_on_and_overridable() {
        // 旧配置缺 continue_comments 字段：serde 默认补 true。
        let src = r#"{ "editor": { "tab_width": 4 } }"#;
        let s = Settings::from_str(src);
        assert!(s.editor.continue_comments);
        assert!(s.editor_for("rust").continue_comments);

        // 全局开启；语言覆盖可单独关闭。
        let src = r#"{
          "languages": { "python": { "continue_comments": false } }
        }"#;
        let s = Settings::from_str(src);
        assert!(!s.editor_for("python").continue_comments);
        assert!(s.editor_for("rust").continue_comments);
    }

    #[test]
    fn folding_default_on_and_switchable() {
        // 旧配置缺 folding 字段：serde 默认补 true。
        let src = r#"{ "editor": { "tab_width": 4 } }"#;
        assert!(Settings::from_str(src).editor.folding);
        let src = r#"{ "editor": { "folding": false } }"#;
        assert!(!Settings::from_str(src).editor.folding);
    }

    #[test]
    fn combo_canonicalization() {
        assert_eq!(
            canonical_combo("Shift+Ctrl+X").as_deref(),
            Some("ctrl+shift+x")
        );
        assert_eq!(canonical_combo("ctrl+shift+x"), canonical_combo("Shift + Control + X"));
        assert!(canonical_combo("").is_none());
    }

    #[test]
    fn legacy_close_tab_toggle_migrates() {
        let on = Settings::try_from_str(
            r#"{"editor":{"close_tab_on_middle_or_right":true}}"#,
        )
        .unwrap();
        assert!(on.editor.close_tab_on_middle);
        assert!(on.editor.close_tab_on_right);
        assert!(!on.editor.close_tab_on_double);

        let off = Settings::try_from_str(
            r#"{"editor":{"close_tab_on_middle_or_right":false}}"#,
        )
        .unwrap();
        assert!(!off.editor.close_tab_on_middle);
        assert!(!off.editor.close_tab_on_right);

        let fresh = Settings::try_from_str(r#"{"theme":"light"}"#).unwrap();
        assert!(!fresh.editor.close_tab_on_middle);
        assert!(!fresh.editor.close_tab_on_right);
        assert!(!fresh.editor.close_tab_on_double);
    }
}
