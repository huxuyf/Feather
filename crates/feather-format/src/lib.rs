use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use feather_core::FormatSpec;
use feather_win::process::run_with_input;
use toml_edit::DocumentMut;

#[derive(Debug)]
pub struct FormatOutcome {
    pub text: String,
    /// 展示给状态栏的来源说明。
    pub via: String,
}

/// 按语言格式化整篇文本。失败时返回原因，调用方保留原文。
pub fn format_text(
    text: &str,
    language: &str,
    file_path: Option<&Path>,
    tool_paths: &BTreeMap<String, String>,
) -> Result<FormatOutcome, String> {
    format_text_with(text, language, file_path, tool_paths, None)
}

/// 与 [`format_text`] 相同，但可传入语言配置里的 `format` 段。
///
/// 配置了 `format.command` 时优先使用外部命令（内容走 stdin、结果读 stdout），
/// 否则回退到内置格式化分支。
pub fn format_text_with(
    text: &str,
    language: &str,
    file_path: Option<&Path>,
    tool_paths: &BTreeMap<String, String>,
    custom: Option<&FormatSpec>,
) -> Result<FormatOutcome, String> {
    let had_trailing_newline = text.ends_with('\n') || text.ends_with('\r');
    let result = match custom.filter(|spec| spec.is_configured()) {
        Some(spec) => format_custom(text, spec, file_path, tool_paths),
        None if language == "json" && is_jsonc(file_path) => format_jsonc(text),
        None => match language {
            "json" => format_json(text),
            "toml" => format_toml(text),
            "html" | "xml" | "svg" => Ok((reindent_markup(text), "内置 HTML/XML".to_string())),
            "css" | "scss" | "less" => Ok((reindent_braces(text), "内置 CSS".to_string())),
            "javascript" | "typescript" | "markdown" | "yaml" => {
                format_external_prettier_like(text, language, file_path, tool_paths)
            }
            "python" => format_external(
                "black",
                &["-q".to_string(), "-".to_string()],
                text,
                file_path,
                tool_paths,
            ),
            "rust" => format_external(
                "rustfmt",
                &[
                    "--emit".to_string(),
                    "stdout".to_string(),
                    "--edition".to_string(),
                    "2021".to_string(),
                ],
                text,
                file_path,
                tool_paths,
            ),
            _ => Err(format!("该语言暂不支持格式化: {language}")),
        },
    };

    result.map(|(mut body, via)| {
        if had_trailing_newline && !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        FormatOutcome { text: body, via }
    })
}

fn format_json(text: &str) -> Result<(String, String), String> {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(v) => {
            let out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
            Ok((out, "内置 JSON".to_string()))
        }
        Err(e) => Err(format!("JSON 解析失败: {e}")),
    }
}

fn format_toml(text: &str) -> Result<(String, String), String> {
    let doc: DocumentMut = text.parse().map_err(|e| format!("TOML 解析失败: {e}"))?;
    Ok((doc.to_string(), "内置 TOML (toml_edit)".to_string()))
}

/// 是否为 `.jsonc` 文件（大小写不敏感）。
fn is_jsonc(file_path: Option<&Path>) -> bool {
    file_path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("jsonc"))
        .unwrap_or(false)
}

/// JSONC 词法单元：标点、字符串、标量、行注释、块注释。
enum JsoncToken<'a> {
    Punct(char),
    Str(&'a str),
    Scalar(&'a str),
    LineComment(&'a str),
    BlockComment(&'a str),
}

fn tokenize_jsonc(text: &str) -> Vec<JsoncToken<'_>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match c {
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                tokens.push(JsoncToken::Punct(c as char));
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 1;
                        if i < bytes.len() {
                            i += text[i..]
                                .chars()
                                .next()
                                .map(|ch| ch.len_utf8())
                                .unwrap_or(1);
                        }
                        continue;
                    }
                    if bytes[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                tokens.push(JsoncToken::Str(&text[start..i.min(bytes.len())]));
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                let start = i;
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
                tokens.push(JsoncToken::LineComment(&text[start..i]));
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                let start = i;
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = if i + 1 < bytes.len() { i + 2 } else { bytes.len() };
                tokens.push(JsoncToken::BlockComment(&text[start..i]));
            }
            _ => {
                let start = i;
                while i < bytes.len() {
                    let b = bytes[i];
                    if b.is_ascii_whitespace()
                        || matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',' | b'"')
                    {
                        break;
                    }
                    if b == b'/'
                        && i + 1 < bytes.len()
                        && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*')
                    {
                        break;
                    }
                    i += 1;
                }
                if i == start {
                    i += 1;
                }
                tokens.push(JsoncToken::Scalar(&text[start..i]));
            }
        }
    }
    tokens
}

/// 去掉注释与尾随逗号，得到可用于严格 JSON 校验的文本（换行保留，利于报错定位）。
fn strip_jsonc_for_validation(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut no_comments = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            no_comments.push(c);
            if c == '\\' {
                if i + 1 < chars.len() {
                    no_comments.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            no_comments.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                no_comments.push(' ');
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            no_comments.push(' ');
            no_comments.push(' ');
            i += 2;
            while i < chars.len() {
                if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    no_comments.push(' ');
                    no_comments.push(' ');
                    i += 2;
                    break;
                }
                no_comments.push(if chars[i] == '\n' || chars[i] == '\r' {
                    chars[i]
                } else {
                    ' '
                });
                i += 1;
            }
            continue;
        }
        no_comments.push(c);
        i += 1;
    }

    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut i = 0usize;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' {
                if i + 1 < chars.len() {
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                out.push(' ');
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 内置 JSONC 格式化：允许 `//`、`/* */` 与尾随逗号，输出时保留注释。
fn format_jsonc(text: &str) -> Result<(String, String), String> {
    let stripped = strip_jsonc_for_validation(text);
    serde_json::from_str::<serde_json::Value>(&stripped)
        .map_err(|e| format!("JSONC 解析失败: {e}"))?;

    let tokens = tokenize_jsonc(text);
    let mut out = String::with_capacity(text.len() + 64);
    let mut indent = 0usize;
    let mut line_start = true;
    let mut i = 0usize;

    fn write_indent(out: &mut String, indent: usize) {
        for _ in 0..indent {
            out.push_str("  ");
        }
    }

    while i < tokens.len() {
        match &tokens[i] {
            JsoncToken::Punct(c @ ('{' | '[')) => {
                let open = *c;
                let close = if open == '{' { '}' } else { ']' };
                if line_start {
                    write_indent(&mut out, indent);
                    line_start = false;
                }
                out.push(open);
                if matches!(tokens.get(i + 1), Some(JsoncToken::Punct(n)) if *n == close) {
                    out.push(close);
                    i += 2;
                    continue;
                }
                out.push('\n');
                indent += 1;
                line_start = true;
                i += 1;
            }
            JsoncToken::Punct(c @ ('}' | ']')) => {
                if !line_start {
                    out.push('\n');
                }
                indent = indent.saturating_sub(1);
                write_indent(&mut out, indent);
                out.push(*c);
                line_start = false;
                i += 1;
            }
            JsoncToken::Punct(',') => {
                let next = tokens[i + 1..].iter().find(|t| {
                    !matches!(t, JsoncToken::LineComment(_) | JsoncToken::BlockComment(_))
                });
                if matches!(
                    next,
                    Some(JsoncToken::Punct('}')) | Some(JsoncToken::Punct(']')) | None
                ) {
                    i += 1;
                    continue;
                }
                out.push(',');
                if matches!(tokens.get(i + 1), Some(JsoncToken::LineComment(_))) {
                    out.push(' ');
                } else {
                    out.push('\n');
                    line_start = true;
                }
                i += 1;
            }
            JsoncToken::Punct(':') => {
                out.push_str(": ");
                i += 1;
            }
            JsoncToken::Str(s) | JsoncToken::Scalar(s) => {
                if line_start {
                    write_indent(&mut out, indent);
                    line_start = false;
                }
                out.push_str(s);
                i += 1;
            }
            JsoncToken::LineComment(c) => {
                if line_start {
                    write_indent(&mut out, indent);
                } else {
                    out.push(' ');
                }
                out.push_str(c);
                out.push('\n');
                line_start = true;
                i += 1;
            }
            JsoncToken::BlockComment(c) => {
                if line_start {
                    write_indent(&mut out, indent);
                } else {
                    out.push(' ');
                }
                out.push_str(c);
                if c.contains('\n') {
                    out.push('\n');
                    line_start = true;
                } else {
                    out.push(' ');
                    line_start = false;
                }
                i += 1;
            }
            JsoncToken::Punct(_) => i += 1,
        }
    }
    Ok((out.trim_end().to_string(), "内置 JSONC".to_string()))
}

fn format_external_prettier_like(
    text: &str,
    language: &str,
    file_path: Option<&Path>,
    tool_paths: &BTreeMap<String, String>,
) -> Result<(String, String), String> {
    let file = file_path
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("untitled.{}", ext_for(language)));
    let biome = tool_path("biome", tool_paths);
    let biome_args = vec!["format".to_string(), "--stdin-file-path".to_string(), file.clone()];
    if let Ok(out) = format_external(&biome, &biome_args, text, file_path, tool_paths) {
        return Ok((out.0, "外部 biome".to_string()));
    }
    let prettier = tool_path("prettier", tool_paths);
    let prettier_args = vec!["--stdin-filepath".to_string(), file];
    match format_external(&prettier, &prettier_args, text, file_path, tool_paths) {
        Ok((out, _)) => Ok((out, "外部 prettier".to_string())),
        Err(e) => Err(e),
    }
}

fn format_external(
    program: &str,
    args: &[String],
    text: &str,
    file_path: Option<&Path>,
    tool_paths: &BTreeMap<String, String>,
) -> Result<(String, String), String> {
    let resolved = tool_path(program, tool_paths);
    let cwd = file_path.and_then(|p| p.parent());
    let output = run_with_input(&resolved, args, text.as_bytes(), Duration::from_secs(10), cwd)
        .map_err(|_| format!("未检测到 {program}"))?;
    if output.timed_out {
        return Err(format!("{program} 执行超时"));
    }
    if !output.success {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("{program} 执行失败")
        } else {
            err
        });
    }
    let out = String::from_utf8(output.stdout).map_err(|_| "格式化输出不是 UTF-8".to_string())?;
    Ok((out, program.to_string()))
}

/// 语言配置中的自定义格式化器：参数原样传给命令，stdin/stdout 交换文本。
fn format_custom(
    text: &str,
    spec: &FormatSpec,
    file_path: Option<&Path>,
    tool_paths: &BTreeMap<String, String>,
) -> Result<(String, String), String> {
    let program = tool_path(spec.command.trim(), tool_paths);
    let (body, _) = format_external(&program, &spec.args, text, file_path, tool_paths)?;
    Ok((body, spec.display_name().to_string()))
}

fn tool_path(name: &str, tool_paths: &BTreeMap<String, String>) -> String {
    tool_paths
        .get(name)
        .filter(|p| !p.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| name.to_string())
}

fn ext_for(language: &str) -> &'static str {
    match language {
        "javascript" => "js",
        "typescript" => "ts",
        "markdown" => "md",
        "yaml" => "yaml",
        "css" => "css",
        "scss" => "scss",
        _ => "txt",
    }
}

/// 针对 HTML/XML 的轻量缩进重排（保留文档结构，不重排属性）。
fn reindent_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut indent = 0usize;
    let mut i = 0usize;
    let bytes = text.as_bytes();
    let mut pending_text = String::new();

    let flush_text = |pending: &mut String, out: &mut String, indent: usize| {
        let t = pending.trim();
        if !t.is_empty() {
            for _ in 0..indent {
                out.push_str("  ");
            }
            out.push_str(t);
            out.push('\n');
        }
        pending.clear();
    };

    while i < bytes.len() {
        if bytes[i] == b'<' {
            flush_text(&mut pending_text, &mut out, indent);
            let Some(end) = find_byte(bytes, i, b'>') else {
                pending_text.push_str(&text[i..]);
                break;
            };
            let tag = &text[i..=end];
            let is_close = tag.starts_with("</");
            let is_self = tag.ends_with("/>")
                || matches!(
                    tag_name(tag).to_ascii_lowercase().as_str(),
                    "br" | "hr" | "img" | "meta" | "link" | "input" | "!doctype"
                );
            let is_decl = tag.starts_with("<!") || tag.starts_with("<?");
            if is_close {
                indent = indent.saturating_sub(1);
            }
            for _ in 0..indent {
                out.push_str("  ");
            }
            out.push_str(tag);
            out.push('\n');
            if !is_close && !is_self && !is_decl && !tag.starts_with("<!--") {
                indent += 1;
            }
            i = end + 1;
            // 处理注释块
            if tag.starts_with("<!--") && !tag.contains("-->") {
                if let Some(close) = text[i..].find("-->") {
                    let stop = i + close + 3;
                    for _ in 0..indent {
                        out.push_str("  ");
                    }
                    out.push_str(text[i..stop].trim());
                    out.push('\n');
                    i = stop;
                }
            }
        } else {
            pending_text.push(bytes[i] as char);
            i += 1;
        }
    }
    flush_text(&mut pending_text, &mut out, indent);
    out.trim_end().to_string()
}

fn tag_name(tag: &str) -> &str {
    let t = tag.trim_start_matches('<').trim_start_matches('/');
    t.split(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .next()
        .unwrap_or("")
}

fn find_byte(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    (from..bytes.len()).find(|&i| bytes[i] == needle)
}

/// 大括号缩进重排（CSS/SCSS/LESS 等）。
fn reindent_braces(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut indent = 0usize;
    let mut line = String::new();
    let mut in_string: Option<char> = None;
    let mut escape = false;

    let flush = |line: &mut String, out: &mut String, indent: usize| {
        let t = line.trim();
        if !t.is_empty() {
            for _ in 0..indent {
                out.push_str("  ");
            }
            out.push_str(t);
            out.push('\n');
            line.clear();
        }
    };

    for ch in text.chars() {
        if let Some(q) = in_string {
            line.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                in_string = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                in_string = Some(ch);
                line.push(ch);
            }
            '{' => {
                flush(&mut line, &mut out, indent);
                for _ in 0..indent {
                    out.push_str("  ");
                }
                out.push_str("{\n");
                indent += 1;
            }
            '}' => {
                flush(&mut line, &mut out, indent);
                indent = indent.saturating_sub(1);
                for _ in 0..indent {
                    out.push_str("  ");
                }
                out.push_str("}\n");
            }
            ';' => {
                line.push(';');
                flush(&mut line, &mut out, indent);
            }
            '\r' | '\n' => flush(&mut line, &mut out, indent),
            _ => line.push(ch),
        }
    }
    flush(&mut line, &mut out, indent);
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_formatter_takes_precedence() {
        let spec = FormatSpec {
            command: "feather-no-such-formatter".to_string(),
            args: Vec::new(),
            label: "自定义".to_string(),
        };
        let err = format_text_with("x", "plain", None, &BTreeMap::new(), Some(&spec))
            .expect_err("命令不存在时应失败");
        assert!(err.contains("feather-no-such-formatter"), "实际错误: {err}");
    }

    #[test]
    fn empty_custom_format_falls_back_to_builtin() {
        let spec = FormatSpec::default();
        let out = format_text_with(
            "{\"a\":1}",
            "json",
            None,
            &BTreeMap::new(),
            Some(&spec),
        )
        .expect("应回退到内置 JSON 格式化");
        assert_eq!(out.text, "{\n  \"a\": 1\n}");
    }

    #[test]
    fn jsonc_keeps_comments_and_drops_trailing_comma() {
        let src = "{\n  // 头部注释\n  \"a\": 1, /* 行尾 */\n  \"b\": [1, 2,],\n  \"url\": \"http://x/y\"\n}\n";
        let out = format_text(
            src,
            "json",
            Some(Path::new("settings.jsonc")),
            &BTreeMap::new(),
        )
        .expect("JSONC 应可格式化");
        assert!(out.text.contains("// 头部注释"), "行注释应保留：{}", out.text);
        assert!(out.text.contains("/* 行尾 */"), "块注释应保留：{}", out.text);
        assert!(out.text.contains("\"a\": 1"), "键值格式应规范：{}", out.text);
        assert!(
            out.text.contains("\"url\": \"http://x/y\""),
            "字符串中的 // 不应被当作注释：{}",
            out.text
        );
        assert!(!out.text.contains("2,"), "尾随逗号应被移除：{}", out.text);
        assert_eq!(out.via, "内置 JSONC");
    }

    #[test]
    fn json_still_requires_strict_syntax() {
        let err = format_text(
            "{\n // 注释\n \"a\": 1\n}",
            "json",
            Some(Path::new("x.json")),
            &BTreeMap::new(),
        )
        .expect_err(".json 带注释应失败");
        assert!(err.contains("JSON 解析失败"), "实际错误: {err}");
    }

    #[test]
    fn jsonc_reports_syntax_error() {
        let err = format_text(
            "{\n // 注释\n \"a\":\n}",
            "json",
            Some(Path::new("x.jsonc")),
            &BTreeMap::new(),
        )
        .expect_err("非法 JSONC 应失败");
        assert!(err.contains("JSONC 解析失败"), "实际错误: {err}");
    }
}
