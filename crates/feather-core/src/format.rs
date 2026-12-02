//! 语言配置中的外部格式化器定义（`languages/<id>.json` 的 `format` 段）。

/// 自定义外部格式化器：待格式化文本从 stdin 传入，结果从 stdout 读取。
///
/// 新增格式无需改代码，只需在语言 JSON 中声明该段，例如：
///
/// ```json
/// "format": { "command": "myfmt", "args": ["--stdin"], "label": "MyFmt" }
/// ```
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct FormatSpec {
    /// 可执行文件名或绝对路径；可用 `settings.format.tool_paths` 中的同名键覆盖。
    pub command: String,
    /// 追加的命令行参数。
    pub args: Vec<String>,
    /// 状态栏 / 提示中展示的名称；留空时使用 `command`。
    pub label: String,
}

impl FormatSpec {
    /// 是否配置了可执行命令（空的 `format` 段等价于未配置）。
    pub fn is_configured(&self) -> bool {
        !self.command.trim().is_empty()
    }

    /// 展示名：优先 `label`，否则 `command`。
    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            self.command.as_str()
        } else {
            self.label.as_str()
        }
    }
}
