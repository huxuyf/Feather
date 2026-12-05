//! 代码片段展开：`${1:默认值}` 占位符、`$SELECTION` 等变量与 `\$` 转义。
//!
//! 展开结果是纯文本 + 占位符区间；编辑器据此把首个占位符设为选区，
//! 并用 Tab / Shift+Tab 在占位符之间移动。

/// 展开时可用的上下文变量。
pub struct VariableContext<'a> {
    /// 当前选区文本，对应 `$SELECTION`。
    pub selection: &'a str,
    /// 当前文件名，对应 `$TM_FILENAME`。
    pub file_name: &'a str,
    /// 当前文件完整路径，对应 `$TM_FILEPATH`。
    pub file_path: &'a str,
    /// 当前行号（1-based），对应 `$TM_LINE_NUMBER`。
    pub line_number: usize,
}

/// 一个占位符在展开文本中的字节区间。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnippetStop {
    /// 占位符序号（1、2、3…，0 表示最终光标，不进入此列表）。
    pub index: usize,
    pub start: usize,
    pub end: usize,
}

/// 展开后的片段：文本、占位符区间与最终光标位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetExpansion {
    pub text: String,
    /// 按「序号 → 出现位置」排序，便于 Tab 顺序跳转。
    pub stops: Vec<SnippetStop>,
    /// 没有占位符时的落点；有 `${cursor}` / `$0` 时以其位置为准。
    pub final_offset: usize,
}

/// 展开片段。未识别的 `$xxx` 与 `${xxx}` 原样保留。
pub fn expand(body: &str, ctx: &VariableContext<'_>) -> SnippetExpansion {
    let mut text = String::with_capacity(body.len());
    let mut stops = Vec::new();
    let mut final_offset = None;
    expand_into(
        body,
        ctx,
        &mut text,
        &mut stops,
        &mut final_offset,
        true,
    );
    stops.sort_by_key(|stop| (stop.index, stop.start));
    let final_offset = final_offset.unwrap_or(text.len());
    SnippetExpansion {
        text,
        stops,
        final_offset,
    }
}

fn expand_into(
    input: &str,
    ctx: &VariableContext<'_>,
    out: &mut String,
    stops: &mut Vec<SnippetStop>,
    final_offset: &mut Option<usize>,
    allow_placeholders: bool,
) {
    let mut i = 0usize;
    while i < input.len() {
        let rest = &input[i..];
        let ch = rest.chars().next().unwrap_or('\0');
        if ch == '\\' {
            let mut chars = rest.chars();
            chars.next();
            if let Some(next) = chars.next() {
                if next == '$' || next == '\\' {
                    out.push(next);
                    i += 1 + next.len_utf8();
                    continue;
                }
            }
            out.push('\\');
            i += 1;
            continue;
        }
        if ch == '$' {
            if rest.starts_with("$$") {
                out.push('$');
                i += 2;
                continue;
            }
            if rest.starts_with("${") {
                if let Some((content, end)) = braced(rest) {
                    let consumed = end + 1;
                    if handle_braced(
                        content,
                        ctx,
                        out,
                        stops,
                        final_offset,
                        allow_placeholders,
                    ) {
                        i += consumed;
                        continue;
                    }
                    // 未识别：原样保留 `${...}`，避免误删用户文本。
                    out.push_str(&rest[..consumed]);
                    i += consumed;
                    continue;
                }
            } else {
                let name_len: usize = rest[1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .map(char::len_utf8)
                    .sum();
                if name_len > 0 {
                    let name = &rest[1..1 + name_len];
                    if let Some(value) = variable_value(name, ctx) {
                        out.push_str(&value);
                        i += 1 + name_len;
                        continue;
                    }
                    if name.chars().all(|c| c.is_ascii_digit()) {
                        if allow_placeholders {
                            push_stop(name, out, stops, final_offset);
                        } else {
                            out.push('$');
                            out.push_str(name);
                        }
                        i += 1 + name_len;
                        continue;
                    }
                }
            }
            out.push('$');
            i += 1;
            continue;
        }
        out.push(ch);
        i += ch.len_utf8();
    }
}

/// 解析 `${...}`，返回括号内文本与结束 `}` 在 `rest` 中的下标。
fn braced(rest: &str) -> Option<(&str, usize)> {
    if !rest.starts_with("${") {
        return None;
    }
    let mut depth = 0usize;
    for (index, ch) in rest.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((&rest[2..index], index));
                }
            }
            _ => {}
        }
    }
    None
}

fn handle_braced(
    content: &str,
    ctx: &VariableContext<'_>,
    out: &mut String,
    stops: &mut Vec<SnippetStop>,
    final_offset: &mut Option<usize>,
    allow_placeholders: bool,
) -> bool {
    if content.eq_ignore_ascii_case("cursor") {
        *final_offset = Some(out.len());
        return true;
    }
    if let Some(value) = variable_value(content, ctx) {
        out.push_str(&value);
        return true;
    }
    if let Some((index, default)) = content.split_once(':') {
        if !index.is_empty() && index.chars().all(|c| c.is_ascii_digit()) {
            if !allow_placeholders {
                return false;
            }
            let index: usize = index.parse().unwrap_or(usize::MAX);
            let start = out.len();
            // 默认值里只展开变量与转义，嵌套占位符保持字面量。
            expand_into(default, ctx, out, stops, final_offset, false);
            let end = out.len();
            if index == 0 {
                *final_offset = Some(end);
            } else {
                stops.push(SnippetStop { index, start, end });
            }
            return true;
        }
    }
    if !content.is_empty() && content.chars().all(|c| c.is_ascii_digit()) {
        if !allow_placeholders {
            return false;
        }
        push_stop(content, out, stops, final_offset);
        return true;
    }
    false
}

fn push_stop(
    digits: &str,
    out: &String,
    stops: &mut Vec<SnippetStop>,
    final_offset: &mut Option<usize>,
) {
    let index: usize = digits.parse().unwrap_or(usize::MAX);
    if index == 0 {
        *final_offset = Some(out.len());
    } else {
        stops.push(SnippetStop {
            index,
            start: out.len(),
            end: out.len(),
        });
    }
}

fn variable_value(name: &str, ctx: &VariableContext<'_>) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    match upper.as_str() {
        "SELECTION" => Some(ctx.selection.to_string()),
        "TM_FILENAME" | "FILENAME" => Some(ctx.file_name.to_string()),
        "TM_FILEPATH" | "FILEPATH" => Some(ctx.file_path.to_string()),
        "TM_LINE_NUMBER" | "LINE_NUMBER" => Some(ctx.line_number.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(selection: &'a str, file: &'a str) -> VariableContext<'a> {
        VariableContext {
            selection,
            file_name: file,
            file_path: "C:/work/demo.py",
            line_number: 7,
        }
    }

    #[test]
    fn placeholder_offsets_and_cursor() {
        let out = expand("def ${1:name}(): ${cursor}", &ctx("", "demo.py"));
        assert_eq!(out.text, "def name(): ");
        assert_eq!(out.stops.len(), 1);
        let stop = &out.stops[0];
        assert_eq!((stop.index, stop.start, stop.end), (1, 4, 8));
        assert_eq!(out.final_offset, out.text.len());
    }

    #[test]
    fn empty_placeholder_is_caret() {
        let out = expand("foo($1, $2)", &ctx("", "demo.py"));
        assert_eq!(out.text, "foo(, )");
        assert_eq!(out.stops.len(), 2);
        assert_eq!(out.stops[0].start, out.stops[0].end);
        assert_eq!(out.stops[0].start, 4);
        assert_eq!(out.stops[1].start, 6);
    }

    #[test]
    fn variables_and_selection() {
        let out = expand(
            "$TM_FILENAME:${TM_LINE_NUMBER}:$SELECTION",
            &ctx("sel", "demo.py"),
        );
        assert_eq!(out.text, "demo.py:7:sel");
    }

    #[test]
    fn escaped_dollar_stays_literal() {
        let out = expand("\\$1 ${1:x}", &ctx("", "demo.py"));
        assert_eq!(out.text, "$1 x");
        assert_eq!(out.stops.len(), 1);
    }

    #[test]
    fn unknown_braced_stays_literal() {
        let out = expand("${unknown} ${1:默认}", &ctx("", "demo.py"));
        assert_eq!(out.text, "${unknown} 默认");
        assert_eq!(out.stops[0].start, "${unknown} ".len());
    }

    #[test]
    fn multibyte_offsets_are_bytes() {
        let out = expand("前${1:名}后${cursor}", &ctx("", "demo.py"));
        assert_eq!(out.text, "前名后");
        let stop = &out.stops[0];
        assert_eq!((stop.start, stop.end), ("前".len(), "前名".len()));
        assert_eq!(out.final_offset, out.text.len());
    }
}
