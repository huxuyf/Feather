use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use feather_core::FormatSpec;

/// 高亮算法种类。由语言配置文件中的 `kind` 字段决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LangKind {
    #[default]
    Code,
    Markup,
    Markdown,
    Ini,
    Log,
    Plain,
    /// 纯正则规则着色（无需 tree-sitter，见 `rules` 字段）。
    Regex,
}

/// 一条轻量正则着色规则：命中 `pattern` 的文本使用 `style` 语义色。
#[derive(Debug, Clone, serde::Deserialize)]
pub struct RegexRule {
    pub pattern: String,
    pub style: String,
}

/// 语言在「设置 → 文件关联」中的展示信息（对应 `languages/<id>.json` 的 `association` 段）。
///
/// 声明该段即可把新格式纳入关联列表；不声明则沿用内置格式表。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct LangAssociation {
    /// 关联列表中的显示名；留空时使用语言 `name`。
    pub label: String,
    /// 图标：`assoc_icons` 下的文件名或绝对路径；留空时使用 `<id>.ico`。
    pub icon: String,
    /// `settings.jsonc` 中尚无该格式配置时，启动后是否直接启用默认打开。
    pub default_open: bool,
}

/// 按语言覆盖的编辑器行为（对应 `languages/<id>.json` 的 `settings` 段）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct LangSettings {
    pub tab_width: Option<usize>,
    pub use_spaces: Option<bool>,
    pub auto_indent: Option<bool>,
    /// 回车时列表自动续行；缺省跟随全局设置（Markdown 另含围栏与引用续行，不受此开关影响）。
    pub continue_lists: Option<bool>,
    /// 回车时行注释自动续行；缺省跟随全局设置。Markdown 无行注释语义，不受影响。
    pub continue_comments: Option<bool>,
}

/// 一种语言的高亮配置。对应 `languages/<id>.json`。
///
/// 增加新格式只需放入一个新的 JSON 配置文件，无需改代码。
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default)]
pub struct LangSpec {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    /// 额外别名（如 Markdown 围栏里的 `python3`、`sh`）。
    pub aliases: Vec<String>,
    pub kind: LangKind,
    /// 是否启用自动闭合括号/引号（仅 `kind = code` 且显式为 true 时生效）。
    pub auto_close: bool,
    /// tree-sitter grammar 名（python/javascript/typescript/rust/csharp/json/html/css/bash）。
    pub grammar: Option<String>,
    pub keywords: Vec<String>,
    pub constants: Vec<String>,
    pub type_keywords: Vec<String>,
    pub line_comments: Vec<String>,
    /// 块注释起止标记，如 `["/*", "*/"]`。
    pub block_comment: Option<Vec<String>>,
    pub strings: Vec<String>,
    /// 字符串里的 `\` 是否按转义处理（跳过下一个字节）。Pascal 这类语言没有
    /// `\` 转义，置 false 才能正确结束 `'C:\Temp\'` 这样的字面量。
    pub backslash_escape: bool,
    pub numbers: bool,
    pub operators: Vec<String>,
    pub ignore_case: bool,
    /// `kind = "regex"` 时作为唯一着色来源；`kind = "code"` 时作为叠加规则
    /// （只填充关键字/字符串/注释等基础着色未覆盖的区间）。先匹配者生效。
    pub rules: Vec<RegexRule>,
    /// 语言自测样例，便于校验配置是否生效。
    pub sample: Option<String>,
    /// 按语言覆盖的缩进等行为。
    pub settings: LangSettings,
    /// 外部格式化器定义；缺省时使用内置格式化分支。
    pub format: Option<FormatSpec>,
    /// 文件关联展示信息；缺省时使用内置格式表。
    pub association: Option<LangAssociation>,
    #[serde(skip)]
    pub keyword_set: HashSet<String>,
    #[serde(skip)]
    pub constant_set: HashSet<String>,
    #[serde(skip)]
    pub type_set: HashSet<String>,
    #[serde(skip)]
    pub operator_set: HashSet<String>,
    #[serde(skip)]
    pub compiled_rules: Vec<(regex::Regex, String)>,
}

impl Default for LangSpec {
    fn default() -> Self {
        Self {
            id: "plain".to_string(),
            name: "Plain Text".to_string(),
            extensions: Vec::new(),
            aliases: Vec::new(),
            kind: LangKind::Plain,
            auto_close: false,
            grammar: None,
            keywords: Vec::new(),
            constants: Vec::new(),
            type_keywords: Vec::new(),
            line_comments: Vec::new(),
            block_comment: None,
            strings: Vec::new(),
            backslash_escape: true,
            numbers: true,
            operators: Vec::new(),
            ignore_case: false,
            rules: Vec::new(),
            sample: None,
            settings: LangSettings::default(),
            format: None,
            association: None,
            keyword_set: HashSet::new(),
            constant_set: HashSet::new(),
            type_set: HashSet::new(),
            operator_set: HashSet::new(),
            compiled_rules: Vec::new(),
        }
    }
}

fn build_set(list: &[String], ignore_case: bool) -> HashSet<String> {
    list.iter()
        .map(|s| {
            if ignore_case {
                s.to_ascii_lowercase()
            } else {
                s.clone()
            }
        })
        .collect()
}

impl LangSpec {
    fn compiled(mut self) -> Self {
        self.keyword_set = build_set(&self.keywords, self.ignore_case);
        self.constant_set = build_set(&self.constants, self.ignore_case);
        self.type_set = build_set(&self.type_keywords, self.ignore_case);
        self.operator_set = build_set(&self.operators, false);
        self.compiled_rules = self
            .rules
            .iter()
            .filter_map(|rule| {
                regex::RegexBuilder::new(&rule.pattern)
                    .case_insensitive(self.ignore_case)
                    .multi_line(true)
                    .build()
                    .ok()
                    .map(|re| (re, rule.style.to_ascii_lowercase()))
            })
            .collect();
        self
    }

    fn norm(&self, word: &str) -> String {
        if self.ignore_case {
            word.to_ascii_lowercase()
        } else {
            word.to_string()
        }
    }

    pub fn is_keyword(&self, word: &str) -> bool {
        self.keyword_set.contains(&self.norm(word))
    }

    pub fn is_constant(&self, word: &str) -> bool {
        self.constant_set.contains(&self.norm(word))
    }

    pub fn is_type_word(&self, word: &str) -> bool {
        self.type_set.contains(&self.norm(word))
    }

    pub fn is_operator(&self, word: &str) -> bool {
        if self.operator_set.is_empty() {
            return default_operator(word);
        }
        self.operator_set.contains(word)
    }

    /// 文件扩展名是否匹配该语言（不含 `.`）。
    pub fn matches_extension(&self, ext: &str) -> bool {
        self.extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
    }
}

fn default_operator(s: &str) -> bool {
    matches!(
        s,
        "+" | "-" | "*" | "/" | "%" | "=" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||"
            | "!" | "&" | "|" | "^" | "~" | "?" | ":" | "=>" | "->" | "::" | "+=" | "-=" | "*="
            | "/=" | "??" | "?." | ".."
    )
}

/// tree-sitter grammar 名 → 编译期内置的语法。
pub fn grammar_for(name: &str) -> Option<tree_sitter::Language> {
    match name.to_ascii_lowercase().as_str() {
        "python" => Some(tree_sitter_python::LANGUAGE.into()),
        "javascript" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "typescript" => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "rust" => Some(tree_sitter_rust::LANGUAGE.into()),
        "csharp" | "c-sharp" => Some(tree_sitter_c_sharp::LANGUAGE.into()),
        "json" => Some(tree_sitter_json::LANGUAGE.into()),
        "html" => Some(tree_sitter_html::LANGUAGE.into()),
        "css" => Some(tree_sitter_css::LANGUAGE.into()),
        "bash" | "shell" => Some(tree_sitter_bash::LANGUAGE.into()),
        _ => None,
    }
}

/// 内置默认配置（同时用于首次运行时落盘到用户目录）。
pub const EMBEDDED_CONFIGS: &[(&str, &str)] = &[
    ("plain.json", include_str!("../../../languages/plain.json")),
    ("log.json", include_str!("../../../languages/log.json")),
    ("python.json", include_str!("../../../languages/python.json")),
    ("javascript.json", include_str!("../../../languages/javascript.json")),
    ("typescript.json", include_str!("../../../languages/typescript.json")),
    ("rust.json", include_str!("../../../languages/rust.json")),
    ("csharp.json", include_str!("../../../languages/csharp.json")),
    ("json.json", include_str!("../../../languages/json.json")),
    ("html.json", include_str!("../../../languages/html.json")),
    ("css.json", include_str!("../../../languages/css.json")),
    ("xml.json", include_str!("../../../languages/xml.json")),
    ("markdown.json", include_str!("../../../languages/markdown.json")),
    ("bash.json", include_str!("../../../languages/bash.json")),
    ("toml.json", include_str!("../../../languages/toml.json")),
    ("yaml.json", include_str!("../../../languages/yaml.json")),
    ("ini.json", include_str!("../../../languages/ini.json")),
    ("batch.json", include_str!("../../../languages/batch.json")),
    ("powershell.json", include_str!("../../../languages/powershell.json")),
    ("java.json", include_str!("../../../languages/java.json")),
    ("go.json", include_str!("../../../languages/go.json")),
    ("cpp.json", include_str!("../../../languages/cpp.json")),
    ("sql.json", include_str!("../../../languages/sql.json")),
    ("pascal.json", include_str!("../../../languages/pascal.json")),
    ("lua.json", include_str!("../../../languages/lua.json")),
];

/// 语言配置注册表：按扩展名解析语言，驱动高亮。
#[derive(Debug, Clone)]
pub struct LanguageRegistry {
    specs: Vec<Arc<LangSpec>>,
    by_ext: HashMap<String, Arc<LangSpec>>,
    by_alias: HashMap<String, Arc<LangSpec>>,
    by_id: HashMap<String, Arc<LangSpec>>,
    plain: Arc<LangSpec>,
}

impl LanguageRegistry {
    /// 仅加载内置配置。
    pub fn builtin() -> Self {
        Self::from_specs(EMBEDDED_CONFIGS.iter().map(|(_, text)| *text))
    }

    /// 先加载内置配置，再依次加载目录中的 `*.json`（后者覆盖同 id 配置）。
    pub fn load(dirs: &[PathBuf]) -> Self {
        let mut map: HashMap<String, LangSpec> = HashMap::new();
        for (name, text) in EMBEDDED_CONFIGS {
            if let Ok(spec) = serde_json::from_str::<LangSpec>(text) {
                let mut spec = spec;
                if spec.id.is_empty() {
                    spec.id = name.trim_end_matches(".json").to_string();
                }
                map.insert(spec.id.clone(), spec);
            }
        }
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if let Ok(mut spec) = serde_json::from_str::<LangSpec>(&text) {
                    if spec.id.is_empty() {
                        spec.id = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                    }
                    if spec.id.is_empty() {
                        continue;
                    }
                    map.insert(spec.id.clone(), spec);
                }
            }
        }
        let mut specs: Vec<LangSpec> = map.into_values().collect();
        specs.sort_by(|a, b| a.id.cmp(&b.id));
        Self::from_owned(specs)
    }

    fn from_specs<'a>(texts: impl Iterator<Item = &'a str>) -> Self {
        let specs = texts
            .filter_map(|text| serde_json::from_str::<LangSpec>(text).ok())
            .collect::<Vec<_>>();
        Self::from_owned(specs)
    }

    fn from_owned(specs: Vec<LangSpec>) -> Self {
        let specs: Vec<Arc<LangSpec>> = specs
            .into_iter()
            .map(|s| Arc::new(s.compiled()))
            .collect();
        let mut by_ext = HashMap::new();
        let mut by_alias = HashMap::new();
        let mut by_id = HashMap::new();
        for spec in &specs {
            by_id.insert(spec.id.clone(), spec.clone());
            for ext in &spec.extensions {
                by_ext.insert(ext.to_ascii_lowercase(), spec.clone());
            }
            for alias in &spec.aliases {
                by_alias.insert(alias.to_ascii_lowercase(), spec.clone());
            }
        }
        let plain = by_id
            .get("plain")
            .cloned()
            .unwrap_or_else(|| Arc::new(LangSpec::default()));
        Self {
            specs,
            by_ext,
            by_alias,
            by_id,
            plain,
        }
    }

    pub fn all(&self) -> &[Arc<LangSpec>] {
        &self.specs
    }

    pub fn plain(&self) -> Arc<LangSpec> {
        self.plain.clone()
    }

    pub fn resolve_extension(&self, ext: &str) -> Arc<LangSpec> {
        let key = ext.trim_start_matches('.').to_ascii_lowercase();
        self.by_ext
            .get(&key)
            .or_else(|| self.by_alias.get(&key))
            .cloned()
            .unwrap_or_else(|| self.plain.clone())
    }

    /// 按别名解析（含 Markdown 围栏语言名，如 `python3`、`sh`）。
    pub fn resolve_alias(&self, alias: &str) -> Option<Arc<LangSpec>> {
        let key = alias.trim().to_ascii_lowercase();
        self.by_alias
            .get(&key)
            .or_else(|| self.by_ext.get(&key))
            .or_else(|| self.by_id.get(&key))
            .cloned()
    }

    /// 按 Markdown 围栏语言标记解析（`rust`/`py`/`mkd` 等），排除 Markdown 自身。
    pub fn resolve_fence(&self, marker: &str) -> Option<Arc<LangSpec>> {
        let spec = self.resolve_alias(marker)?;
        if spec.kind == LangKind::Markdown {
            None
        } else {
            Some(spec)
        }
    }

    pub fn resolve_path(&self, path: &Path) -> Arc<LangSpec> {
        match path.extension().and_then(|e| e.to_str()) {
            Some(ext) => self.resolve_extension(ext),
            None => self.plain.clone(),
        }
    }

    pub fn resolve_id(&self, id: &str) -> Arc<LangSpec> {
        self.by_id
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.plain.clone())
    }

    /// 把内置配置写入目录，方便用户查看与修改。已存在的文件不覆盖。
    pub fn write_defaults(dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        for (name, text) in EMBEDDED_CONFIGS {
            let path = dir.join(name);
            if !path.exists() {
                std::fs::write(path, text)?;
            }
        }
        Ok(())
    }

    /// 提供给设置界面的语言列表（id, 显示名, 扩展名）。
    pub fn summaries(&self) -> Vec<(String, String, Vec<String>)> {
        self.specs
            .iter()
            .map(|s| {
                (
                    s.id.clone(),
                    if s.name.is_empty() {
                        s.id.clone()
                    } else {
                        s.name.clone()
                    },
                    s.extensions.clone(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_resolves_python() {
        let reg = LanguageRegistry::builtin();
        let spec = reg.resolve_path(Path::new("a.py"));
        assert_eq!(spec.id, "python");
        assert!(spec.is_keyword("def"));
    }

    #[test]
    fn builtin_resolves_pascal() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(reg.resolve_path(Path::new("a.pas")).id, "pascal");
        assert_eq!(reg.resolve_path(Path::new("a.dpr")).id, "pascal");
        assert_eq!(reg.resolve_path(Path::new("a.inc")).id, "pascal");
        assert_eq!(reg.resolve_alias("delphi").unwrap().id, "pascal");
        let spec = reg.resolve_path(Path::new("a.pas"));
        assert!(spec.is_keyword("BEGIN"), "Pascal 关键字应忽略大小写");
        assert!(spec.is_type_word("Integer"));
        assert!(!spec.backslash_escape, "Pascal 字符串不应走反斜杠转义");
    }

    #[test]
    fn builtin_resolves_powershell() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(reg.resolve_path(Path::new("a.ps1")).id, "powershell");
        assert_eq!(reg.resolve_path(Path::new("a.psm1")).id, "powershell");
        assert_eq!(reg.resolve_path(Path::new("a.psd1")).id, "powershell");
        assert_eq!(reg.resolve_alias("pwsh").unwrap().id, "powershell");
        let spec = reg.resolve_path(Path::new("a.ps1"));
        assert!(spec.is_keyword("param"));
        assert!(spec.is_keyword("PARAM"), "PowerShell 关键字应忽略大小写");
    }

    #[test]
    fn builtin_resolves_lua() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(reg.resolve_path(Path::new("a.lua")).id, "lua");
        assert_eq!(reg.resolve_alias("luajit").unwrap().id, "lua");
        assert_eq!(reg.resolve_fence("lua").unwrap().id, "lua");
        let spec = reg.resolve_path(Path::new("a.lua"));
        assert!(spec.is_keyword("function"));
        assert!(spec.is_constant("nil"));
        assert!(!spec.is_keyword("Function"), "Lua 关键字区分大小写");
    }

    #[test]
    fn language_dir_loading_picks_up_powershell() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("languages");
        let reg = LanguageRegistry::load(&[dir]);
        assert_eq!(reg.resolve_path(Path::new("a.ps1")).id, "powershell");
        assert_eq!(reg.resolve_extension("psm1").id, "powershell");
    }

    #[test]
    fn extension_mapping_is_config_driven() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(reg.resolve_path(Path::new("x.sql")).id, "sql");
        assert_eq!(reg.resolve_path(Path::new("x.unknown")).id, "plain");
    }

    #[test]
    fn alias_resolution() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(reg.resolve_extension("py3").id, "python");
        assert_eq!(reg.resolve_extension(".PY3").id, "python");
        assert_eq!(reg.resolve_alias("c#").unwrap().id, "csharp");
        assert_eq!(reg.resolve_alias("shell").unwrap().id, "bash");
        assert_eq!(reg.resolve_alias("python3").unwrap().id, "python");
    }

    #[test]
    fn config_accepts_optional_format_and_association() {
        let text = r#"{
            "id": "foo",
            "name": "Foo",
            "extensions": ["foo"],
            "format": { "command": "myfmt", "args": ["--stdin"], "label": "MyFmt" },
            "association": { "label": "Foo Files", "icon": "foo.ico", "default_open": true }
        }"#;
        let spec: LangSpec = serde_json::from_str(text).unwrap();
        let format = spec.format.expect("应解析 format 段");
        assert_eq!(format.command, "myfmt");
        assert_eq!(format.args, vec!["--stdin"]);
        assert_eq!(format.display_name(), "MyFmt");
        let association = spec.association.expect("应解析 association 段");
        assert_eq!(association.label, "Foo Files");
        assert!(association.default_open);
    }

    #[test]
    fn format_and_association_are_optional() {
        let spec: LangSpec = serde_json::from_str(
            r#"{ "id": "bar", "name": "Bar", "extensions": ["bar"] }"#,
        )
        .unwrap();
        assert!(spec.format.is_none());
        assert!(spec.association.is_none());
    }

    #[test]
    fn fence_alias_and_auto_close_config() {
        let reg = LanguageRegistry::builtin();
        assert_eq!(
            reg.resolve_fence("py").map(|spec| spec.id.clone()).as_deref(),
            Some("python")
        );
        assert_eq!(
            reg.resolve_fence("rs").map(|spec| spec.id.clone()).as_deref(),
            Some("rust")
        );
        assert!(reg.resolve_fence("markdown").is_none());
        assert!(reg.resolve_fence("foo").is_none());

        let spec: LangSpec = serde_json::from_str(
            r#"{"id":"demo","name":"Demo","extensions":["demo"],"kind":"code","auto_close":true}"#,
        )
        .unwrap();
        assert!(spec.auto_close);
        let plain: LangSpec =
            serde_json::from_str(r#"{"id":"demo2","name":"Demo2","kind":"code"}"#).unwrap();
        assert!(!plain.auto_close);
    }

    #[test]
    fn embedded_samples_highlight_without_panic() {
        let reg = LanguageRegistry::builtin();
        for spec in reg.all() {
            let Some(sample) = spec.sample.as_deref() else {
                continue;
            };
            let mut syn = crate::highlight::Syntax::new(spec.clone());
            syn.parse(sample);
            let spans = syn.spans(sample, 0, sample.len());
            assert!(
                !spans.is_empty(),
                "语言 {} 的示例未产生任何高亮",
                spec.id
            );
        }
    }
}
