use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 当前宿主实现的插件 API 版本。插件用 `@api` 声明最低要求。
/// 1.3：新增 `feather.byteLength` / `feather.byteIndexOf`（UTF-8 字节宽换算）。
pub const API_VERSION: &str = "1.3";

/// 插件命令在界面中的去处。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuPlacement {
    /// 命令面板 + 快捷键（默认）。
    #[default]
    Main,
    /// 只出现在「设置 → 插件」区域。
    Settings,
    /// 只出现在命令面板。
    Palette,
    /// 静默：只能通过 `commands.execute` 或快捷键触发。
    Hidden,
}

impl MenuPlacement {
    fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "settings" | "options" | "o" => MenuPlacement::Settings,
            "palette" => MenuPlacement::Palette,
            "hidden" | "none" => MenuPlacement::Hidden,
            _ => MenuPlacement::Main,
        }
    }
}

/// 插件头部清单（`==FeatherPlugin==` 注释块或 plugin.json）。
#[derive(Debug, Clone)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub matches: Vec<String>,
    pub events: Vec<String>,
    pub grants: Vec<String>,
    pub keybinding: Option<String>,
    /// 命令 id → 默认快捷键（`@keybinding 命令id=组合键`），优先于
    /// 只作用于第一条命令的 `@keybinding 组合键`。
    pub command_bindings: BTreeMap<String, String>,
    pub order: i32,
    pub main: PathBuf,
    /// 最低宿主 API 版本，如 `1.2`。
    pub api: Option<String>,
    /// 加载/执行排序（越大越靠后，与 `@order` 语义一致）。
    pub priority: i32,
    /// 语言作用域：`python`、`markdown` 或 `*`（空 = 全部）。
    pub when: Vec<String>,
    /// 命令在界面中的去处。
    pub menu: MenuPlacement,
    /// 事件名 → 优先级（越大越先收到事件）。
    pub event_priority: BTreeMap<String, i32>,
}

impl PluginManifest {
    /// 插件是否适用于当前语言。
    pub fn applies_to(&self, language: &str) -> bool {
        if self.when.is_empty() {
            return true;
        }
        self.when
            .iter()
            .any(|w| w == "*" || w.eq_ignore_ascii_case(language))
    }

    /// 校验 `@api` 是否被当前宿主支持。
    pub fn api_supported(&self) -> bool {
        match self.api.as_deref() {
            None => true,
            Some(required) => api_supported(required),
        }
    }

    /// 清单错误（为空表示可用）。
    pub fn problem(&self) -> Option<String> {
        if self.id.trim().is_empty() {
            return Some("缺少 @id".to_string());
        }
        if !valid_plugin_id(&self.id) {
            return Some(format!(
                "非法 @id: {id}（只允许字母、数字、点、下划线、连字符）",
                id = self.id
            ));
        }
        if !self.api_supported() {
            return Some(format!(
                "需要 Feather API {}，当前为 {}",
                self.api.clone().unwrap_or_default(),
                API_VERSION
            ));
        }
        None
    }
}

/// 插件 id 用于拼存储文件名（`plugin-data/<id>.json`）与安装目录
/// （`plugins/<id>`），必须禁止路径分隔符，防止越出这两个目录。
pub fn valid_plugin_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id != "."
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// 判断插件要求的版本是否不高于当前 API。
pub fn api_supported(required: &str) -> bool {
    let Some(req) = parse_version(required) else {
        return false;
    };
    let cur = parse_version(API_VERSION).unwrap_or((0, 0, 0));
    req <= cur
}

fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let mut out = [0u32; 3];
    let mut seen = false;
    for (i, part) in text.trim().split('.').take(3).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return if seen { Some((out[0], out[1], out[2])) } else { None };
        }
        out[i] = digits.parse().ok()?;
        seen = true;
    }
    seen.then_some((out[0], out[1], out[2]))
}

pub fn parse_manifest(dir_or_file: &Path) -> Option<PluginManifest> {
    if dir_or_file.is_dir() {
        let json_path = dir_or_file.join("plugin.json");
        if json_path.is_file() {
            return parse_plugin_json(dir_or_file, &json_path);
        }
        // 目录里取第一个 .js
        let entry = std::fs::read_dir(dir_or_file)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("js"))?;
        return parse_js(&entry);
    }
    if dir_or_file.extension().and_then(|s| s.to_str()) == Some("js") {
        return parse_js(dir_or_file);
    }
    None
}

fn parse_plugin_json(dir: &Path, path: &Path) -> Option<PluginManifest> {
    let text = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let main = v
        .get("main")
        .and_then(|m| m.as_str())
        .unwrap_or("main.js");
    let mut manifest = parse_js(&dir.join(main))?;
    if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
        manifest.id = id.to_string();
    }
    if let Some(name) = v.get("name").and_then(|x| x.as_str()) {
        manifest.name = name.to_string();
    }
    if let Some(grants) = v.get("grant").and_then(|x| x.as_array()) {
        manifest.grants = grants
            .iter()
            .filter_map(|g| g.as_str().map(|s| s.to_string()))
            .collect();
    }
    if let Some(api) = v.get("api").and_then(|x| x.as_str()) {
        manifest.api = Some(api.to_string());
    }
    if let Some(priority) = v.get("priority").and_then(|x| x.as_i64()) {
        manifest.priority = priority as i32;
    }
    if let Some(when) = v.get("when").and_then(|x| x.as_array()) {
        manifest.when = when
            .iter()
            .filter_map(|w| w.as_str().map(|s| s.to_string()))
            .collect();
    }
    if let Some(menu) = v.get("menu").and_then(|x| x.as_str()) {
        manifest.menu = MenuPlacement::parse(menu);
    }
    if let Some(events) = v.get("events").and_then(|x| x.as_array()) {
        manifest.events.clear();
        manifest.event_priority.clear();
        for event in events.iter().filter_map(|e| e.as_str()) {
            add_event(&mut manifest, event);
        }
    }
    Some(manifest)
}

fn add_event(manifest: &mut PluginManifest, spec: &str) {
    let (name, priority) = match spec.split_once(':') {
        Some((name, p)) => (name.trim(), p.trim().parse::<i32>().unwrap_or(0)),
        None => (spec.trim(), 0),
    };
    if name.is_empty() {
        return;
    }
    if !manifest.events.iter().any(|e| e == name) {
        manifest.events.push(name.to_string());
    }
    manifest.event_priority.insert(name.to_string(), priority);
}

fn parse_js(path: &Path) -> Option<PluginManifest> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut manifest = PluginManifest {
        id: path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "plugin".to_string()),
        name: path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "plugin".to_string()),
        version: "0.0.0".to_string(),
        matches: Vec::new(),
        events: Vec::new(),
        grants: Vec::new(),
        keybinding: None,
        command_bindings: BTreeMap::new(),
        order: 100,
        main: path.to_path_buf(),
        api: None,
        priority: 0,
        when: Vec::new(),
        menu: MenuPlacement::Main,
        event_priority: BTreeMap::new(),
    };
    let mut in_header = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("// ==FeatherPlugin==") {
            in_header = true;
            continue;
        }
        if trimmed.starts_with("// ==/FeatherPlugin==") {
            break;
        }
        if !in_header {
            continue;
        }
        let body = trimmed.trim_start_matches("//").trim();
        if !body.starts_with('@') {
            continue;
        }
        let mut parts = body[1..].splitn(2, char::is_whitespace);
        let key = parts.next().unwrap_or("").trim();
        let value = parts.next().unwrap_or("").trim();
        match key {
            "id" => manifest.id = value.to_string(),
            "name" => manifest.name = value.to_string(),
            "version" => manifest.version = value.to_string(),
            "match" => {
                manifest.matches = value
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            "events" => {
                for spec in value.split_whitespace() {
                    add_event(&mut manifest, spec);
                }
            }
            "grant" => {
                // @grant editor.read editor.write
                manifest.grants = value
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect();
            }
            "keybinding" => {
                // `命令id=组合键` 绑定指定命令；否则沿用「第一条命令」的简写。
                if let Some((command, combo)) = value.split_once('=') {
                    let command = command.trim();
                    let combo = combo.trim();
                    if !command.is_empty() && !combo.is_empty() {
                        manifest
                            .command_bindings
                            .insert(command.to_string(), combo.to_string());
                    }
                } else {
                    manifest.keybinding = Some(value.to_string());
                }
            }
            "order" => {
                if let Ok(n) = value.parse::<i32>() {
                    manifest.order = n;
                }
            }
            "api" => manifest.api = Some(value.to_string()),
            "priority" => {
                if let Ok(n) = value.parse::<i32>() {
                    manifest.priority = n;
                }
            }
            "when" => {
                manifest.when = value
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "menu" => manifest.menu = MenuPlacement::parse(value),
            _ => {}
        }
    }
    Some(manifest)
}

/// 判断插件是否匹配某个文件（`*`, `*.md`, 具体扩展名）。
pub fn matches_file(manifest: &PluginManifest, file_name: &str) -> bool {
    if manifest.matches.is_empty() {
        return true;
    }
    manifest.matches.iter().any(|m| {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn write_plugin(dir: &Path, header: &str) -> PathBuf {
        let path = dir.join("p.js");
        std::fs::write(&path, format!("// ==FeatherPlugin==\n{header}// ==/FeatherPlugin==\n"))
            .unwrap();
        path
    }

    #[test]
    fn parses_extended_header() {
        let dir = std::env::temp_dir().join("feather-manifest-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_plugin(
            &dir,
            "// @id demo\n// @name 演示\n// @api 1.0\n// @priority 7\n// @when python markdown\n// @menu palette\n// @events change:5 beforeSave open\n// @keybinding Ctrl+Alt+D\n// @keybinding demo-cmd=Ctrl+J\n",
        );
        let m = parse_manifest(&path).unwrap();
        assert_eq!(m.id, "demo");
        assert_eq!(m.priority, 7);
        assert_eq!(m.keybinding.as_deref(), Some("Ctrl+Alt+D"));
        assert_eq!(m.command_bindings["demo-cmd"], "Ctrl+J");
        assert_eq!(m.when, vec!["python", "markdown"]);
        assert_eq!(m.menu, MenuPlacement::Palette);
        assert_eq!(m.event_priority["change"], 5);
        assert!(m.events.contains(&"beforeSave".to_string()));
        assert!(m.applies_to("python"));
        assert!(!m.applies_to("rust"));
        assert!(m.api_supported());
        assert!(m.problem().is_none());
    }

    #[test]
    fn rejects_future_api() {
        let dir = std::env::temp_dir().join("feather-manifest-test2");
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_plugin(&dir, "// @id future\n// @api 9.9\n");
        let m = parse_manifest(&path).unwrap();
        assert!(!m.api_supported());
        assert!(m.problem().unwrap().contains("Feather API"));
    }

    #[test]
    fn version_compare() {
        assert!(api_supported("1.0"));
        assert!(api_supported("1.1"));
        assert!(api_supported("1.0.448"));
        assert!(!api_supported("2.0"));
        assert!(!api_supported("bad"));
    }

    #[test]
    fn plugin_id_must_not_escape_directories() {
        assert!(valid_plugin_id("sort-lines"));
        assert!(valid_plugin_id("com.example.plugin_1"));
        assert!(!valid_plugin_id(""));
        assert!(!valid_plugin_id(".."));
        assert!(!valid_plugin_id("."));
        assert!(!valid_plugin_id("../evil"));
        assert!(!valid_plugin_id("..\\evil"));
        assert!(!valid_plugin_id("a/b"));
        assert!(!valid_plugin_id("a\\b"));
        assert!(!valid_plugin_id("a:b"));
        assert!(!valid_plugin_id("中文"));
        let dir = std::env::temp_dir().join("feather-manifest-test3");
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_plugin(&dir, "// @id ../evil\n");
        let m = parse_manifest(&path).unwrap();
        assert!(m.problem().is_some());
    }
}
