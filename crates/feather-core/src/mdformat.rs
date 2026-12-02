//! Markdown 格式命令：把选区或整行转换为粗体、标题、列表、引用等。
//!
//! 纯文本变换，不依赖 UI。应用层负责把返回的 [`FormatEdit`] 应用到缓冲区，
//! 并把光标恢复到 `sel` 指定的位置。

/// 可执行的 Markdown 格式动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatKind {
    Bold,
    Italic,
    Strike,
    InlineCode,
    /// 标题层级 1~6；0 表示清除标题。
    Heading(u8),
    BulletList,
    OrderedList,
    TaskList,
    Quote,
}

/// 一次原子替换：把 `range` 替换为 `text`，并把选区放到 `sel`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatEdit {
    pub range: (usize, usize),
    pub text: String,
    pub sel: (usize, usize),
}

/// 计算格式动作。没有可做的变更时返回 `None`。
pub fn apply(text: &str, sel: (usize, usize), kind: FormatKind) -> Option<FormatEdit> {
    let (mut a, mut b) = sel;
    if a > b {
        std::mem::swap(&mut a, &mut b);
    }
    a = floor_boundary(text, a);
    b = ceil_boundary(text, b);
    // 行级/行内命令都不应把选区末尾的换行卷进来。
    if b > a {
        let bytes = text.as_bytes();
        if bytes.get(b - 1) == Some(&b'\n') {
            b -= 1;
            if b > a && bytes.get(b - 1) == Some(&b'\r') {
                b -= 1;
            }
        }
    }

    match kind {
        FormatKind::Bold => inline(text, a, b, "**"),
        FormatKind::Italic => inline(text, a, b, "*"),
        FormatKind::Strike => inline(text, a, b, "~~"),
        FormatKind::InlineCode => inline(text, a, b, "`"),
        FormatKind::Heading(level) => heading(text, a, b, level.min(6)),
        FormatKind::BulletList => line_prefix(text, a, b, LineKind::Bullet),
        FormatKind::OrderedList => line_prefix(text, a, b, LineKind::Ordered),
        FormatKind::TaskList => line_prefix(text, a, b, LineKind::Task),
        FormatKind::Quote => line_prefix(text, a, b, LineKind::Quote),
    }
}

fn floor_boundary(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while i < text.len() && !text.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// 行内包裹/解除包裹。
fn inline(text: &str, a: usize, b: usize, marker: &str) -> Option<FormatEdit> {
    if a == b {
        let caret = a + marker.len();
        return Some(FormatEdit {
            range: (a, a),
            text: format!("{marker}{marker}"),
            sel: (caret, caret),
        });
    }
    let before = &text[..a];
    let after = &text[b..];
    let wrapped = before.ends_with(marker)
        && after.starts_with(marker)
        && !same_char_before(before, marker);
    if wrapped {
        return Some(FormatEdit {
            range: (a - marker.len(), b + marker.len()),
            text: text[a..b].to_string(),
            sel: (a - marker.len(), b - marker.len()),
        });
    }
    Some(FormatEdit {
        range: (a, b),
        text: format!("{marker}{}{marker}", &text[a..b]),
        sel: (a + marker.len(), b + marker.len()),
    })
}

/// 单字符标记（`*`、`` ` ``）避免把 `**粗体**` 误判成已包裹的斜体。
fn same_char_before(before: &str, marker: &str) -> bool {
    if marker.len() > 1 {
        return false;
    }
    let Some(ch) = marker.chars().next() else {
        return false;
    };
    let cut = before.len().saturating_sub(marker.len());
    before[..cut].ends_with(ch)
}

/// 选中区域覆盖的每一行内容区间（不含行尾换行）。
fn selected_lines(text: &str, a: usize, b: usize) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = line_start(text, a);
    loop {
        let end = line_content_end(text, start);
        lines.push((start, end));
        if end >= b || end >= text.len() {
            break;
        }
        let next = end + if text.as_bytes().get(end) == Some(&b'\r') { 2 } else { 1 };
        if next > text.len() {
            break;
        }
        start = next;
    }
    lines
}

fn line_start(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    text[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0)
}

fn line_content_end(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    match rest.find('\n') {
        Some(i) => {
            let mut end = start + i;
            if end > start && text.as_bytes()[end - 1] == b'\r' {
                end -= 1;
            }
            end
        }
        None => text.len(),
    }
}

struct PrefixPlan {
    line_start: usize,
    old_len: usize,
    new_prefix: String,
}

fn rewrite(
    text: &str,
    first: usize,
    last_end: usize,
    a: usize,
    b: usize,
    plans: &[PrefixPlan],
) -> Option<FormatEdit> {
    if plans.is_empty() {
        return None;
    }
    if first > a || last_end < b {
        return None;
    }
    let mut out = String::new();
    let mut cursor = first;
    let mut maps: Vec<(usize, usize, usize, isize)> = Vec::new();
    let mut cum: isize = 0;
    for plan in plans {
        if plan.line_start < cursor {
            continue;
        }
        out.push_str(&text[cursor..plan.line_start]);
        maps.push((plan.line_start, plan.old_len, plan.new_prefix.len(), cum));
        out.push_str(&plan.new_prefix);
        let body_start = plan.line_start + plan.old_len;
        let body_end = line_content_end(text, plan.line_start);
        if body_start <= body_end {
            out.push_str(&text[body_start..body_end]);
        }
        cum += plan.new_prefix.len() as isize - plan.old_len as isize;
        cursor = body_end;
    }
    out.push_str(&text[cursor..last_end]);
    let total_delta = cum;
    let new_a = map_pos(a, &maps, total_delta, first, first + out.len());
    let new_b = map_pos(b, &maps, total_delta, first, first + out.len());
    Some(FormatEdit {
        range: (first, last_end),
        text: out,
        sel: (new_a, new_b),
    })
}

fn map_pos(
    pos: usize,
    maps: &[(usize, usize, usize, isize)],
    total_delta: isize,
    first: usize,
    last: usize,
) -> usize {
    if maps.is_empty() {
        return pos;
    }
    let mut chosen: Option<(usize, usize, usize, isize)> = None;
    for entry in maps {
        if entry.0 <= pos {
            chosen = Some(*entry);
        } else {
            break;
        }
    }
    let mapped = match chosen {
        Some((ls, old_len, new_len, cum)) => {
            let local = pos - ls;
            if local <= old_len {
                (ls as isize + cum + new_len as isize) as usize
            } else {
                (pos as isize + cum + (new_len as isize - old_len as isize)) as usize
            }
        }
        None => (pos as isize + total_delta) as usize,
    };
    mapped.clamp(first, last)
}

fn heading(text: &str, a: usize, b: usize, level: u8) -> Option<FormatEdit> {
    let lines = selected_lines(text, a, b);
    if lines.is_empty() {
        return None;
    }
    let infos: Vec<(usize, usize, u8)> = lines
        .iter()
        .map(|(s, e)| {
            let (cur, plen) = heading_prefix(&text[*s..*e]);
            (*s, plen, cur)
        })
        .collect();
    let all_target = level != 0 && infos.iter().all(|(_, _, cur)| *cur == level);
    let target = if all_target { 0 } else { level };
    let plans: Vec<PrefixPlan> = infos
        .iter()
        .map(|(ls, plen, _)| PrefixPlan {
            line_start: *ls,
            old_len: *plen,
            new_prefix: if target == 0 {
                String::new()
            } else {
                format!("{} ", "#".repeat(target as usize))
            },
        })
        .collect();
    rewrite(text, lines[0].0, lines[lines.len() - 1].1, a, b, &plans)
}

fn heading_prefix(line: &str) -> (u8, usize) {
    let bytes = line.as_bytes();
    let mut n = 0usize;
    while n < bytes.len() && n < 6 && bytes[n] == b'#' {
        n += 1;
    }
    if n == 0 {
        return (0, 0);
    }
    let mut p = n;
    if p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b'\t') {
        while p < bytes.len() && (bytes[p] == b' ' || bytes[p] == b'\t') {
            p += 1;
        }
        (n as u8, p)
    } else if p == bytes.len() {
        (n as u8, p)
    } else {
        (0, 0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Bullet,
    Ordered,
    Task,
    Quote,
}

fn line_prefix(text: &str, a: usize, b: usize, kind: LineKind) -> Option<FormatEdit> {
    let lines = selected_lines(text, a, b);
    if lines.is_empty() {
        return None;
    }
    // 先判断是否所有非空行都已经是目标样式（用于切换为移除）。
    let mut non_empty = 0usize;
    let mut matching = 0usize;
    for (s, e) in &lines {
        let line = &text[*s..*e];
        if line.trim().is_empty() {
            continue;
        }
        non_empty += 1;
        if has_kind(line, kind) {
            matching += 1;
        }
    }
    if non_empty == 0 {
        return None;
    }
    let remove = matching == non_empty;

    let mut plans = Vec::with_capacity(lines.len());
    let mut ordered_index = 1usize;
    for (s, e) in &lines {
        let line = &text[*s..*e];
        if line.trim().is_empty() {
            continue;
        }
        let ws = leading_whitespace_len(line);
        let indent = &line[..ws];
        let rest = &line[ws..];
        let quote_len = quote_prefix_len(rest);
        let list_len = list_marker_len(rest);

        let (old_len, new_prefix) = match kind {
            LineKind::Quote => {
                if quote_len > 0 {
                    let existing = ws + quote_len;
                    if remove {
                        (existing, indent.to_string())
                    } else {
                        (existing, format!("> {indent}"))
                    }
                } else if remove {
                    (0, String::new())
                } else {
                    (0, "> ".to_string())
                }
            }
            LineKind::Bullet => {
                if remove {
                    (ws + list_len, indent.to_string())
                } else {
                    (ws + list_len, format!("{indent}- "))
                }
            }
            LineKind::Task => {
                if remove {
                    (ws + list_len, indent.to_string())
                } else {
                    (ws + list_len, format!("{indent}- [ ] "))
                }
            }
            LineKind::Ordered => {
                if remove {
                    (ws + list_len, indent.to_string())
                } else {
                    let prefix = format!("{indent}{ordered_index}. ");
                    ordered_index += 1;
                    (ws + list_len, prefix)
                }
            }
        };
        plans.push(PrefixPlan {
            line_start: *s,
            old_len,
            new_prefix,
        });
    }
    if plans.is_empty() {
        return None;
    }
    rewrite(text, lines[0].0, lines[lines.len() - 1].1, a, b, &plans)
}

fn leading_whitespace_len(line: &str) -> usize {
    line.len() - line.trim_start_matches(|c| c == ' ' || c == '\t').len()
}

fn quote_prefix_len(rest: &str) -> usize {
    if rest.starts_with("> ") {
        2
    } else if rest == ">" || rest.starts_with(">\t") {
        1
    } else {
        0
    }
}

/// 列表标记长度（无序 / 有序 / 任务），不包含前导缩进。
fn list_marker_len(rest: &str) -> usize {
    let bytes = rest.as_bytes();
    if bytes.is_empty() {
        return 0;
    }
    // 任务：- [ ] / * [x]
    if matches!(bytes[0], b'-' | b'*' | b'+') {
        if bytes.len() >= 5
            && bytes[1] == b' '
            && bytes[2] == b'['
            && (bytes[3] == b' ' || bytes[3] == b'x' || bytes[3] == b'X')
            && bytes[4] == b']'
        {
            let mut p = 5;
            if p < bytes.len() && bytes[p] == b' ' {
                p += 1;
            }
            return p;
        }
        if bytes.len() >= 2 && bytes[1] == b' ' {
            return 2;
        }
        if bytes.len() >= 2 && bytes[1] == b'\t' {
            return 2;
        }
        return 0;
    }
    // 有序：1. / 1)
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < bytes.len() && (bytes[i] == b'.' || bytes[i] == b')') {
        if bytes[i + 1] == b' ' || bytes[i + 1] == b'\t' {
            return i + 2;
        }
    }
    0
}

fn has_kind(line: &str, kind: LineKind) -> bool {
    let ws = leading_whitespace_len(line);
    let rest = &line[ws..];
    match kind {
        LineKind::Quote => quote_prefix_len(rest) > 0,
        LineKind::Bullet => {
            let len = list_marker_len(rest);
            len > 0 && !is_task_marker(rest) && !rest.as_bytes()[0].is_ascii_digit()
        }
        LineKind::Task => is_task_marker(rest),
        LineKind::Ordered => {
            let len = list_marker_len(rest);
            len > 0 && rest.as_bytes()[0].is_ascii_digit()
        }
    }
}

fn is_task_marker(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    bytes.len() >= 5
        && matches!(bytes[0], b'-' | b'*' | b'+')
        && bytes[1] == b' '
        && bytes[2] == b'['
        && (bytes[3] == b' ' || bytes[3] == b'x' || bytes[3] == b'X')
        && bytes[4] == b']'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(text: &str, sel: (usize, usize), kind: FormatKind) -> FormatEdit {
        apply(text, sel, kind).expect("应有变更")
    }

    #[test]
    fn bold_wraps_and_unwraps() {
        let e = edit("hello", (0, 5), FormatKind::Bold);
        assert_eq!(e.text, "**hello**");
        assert_eq!(e.sel, (2, 7));

        let e = edit("**hello**", (2, 7), FormatKind::Bold);
        assert_eq!(e.text, "hello");
        assert_eq!(e.range, (0, 9));
    }

    #[test]
    fn italic_inside_bold_keeps_both() {
        let e = edit("**bold**", (2, 6), FormatKind::Italic);
        assert_eq!(e.text, "*bold*");
        assert_eq!(e.range, (2, 6));
        assert_eq!(e.sel, (3, 7));
    }

    #[test]
    fn empty_selection_inserts_pair() {
        let e = edit("abc", (1, 1), FormatKind::Bold);
        assert_eq!(e.text, "****");
        assert_eq!(e.range, (1, 1));
        assert_eq!(e.sel, (3, 3));
    }

    #[test]
    fn heading_toggle_and_cycle() {
        let e = edit("# 标题\n正文", (0, 0), FormatKind::Heading(1));
        assert_eq!(e.text, "标题");
        assert_eq!(e.range, (0, 8));

        let e = edit("标题\n", (0, 0), FormatKind::Heading(2));
        assert_eq!(e.text, "## 标题");
        assert_eq!(e.sel.0, 3);
    }

    #[test]
    fn bullet_and_task_toggle() {
        let src = "- a\n- b\n";
        let e = edit(src, (0, src.len()), FormatKind::BulletList);
        assert_eq!(e.text, "a\nb");

        let src = "a\nb\n";
        let e = edit(src, (0, src.len()), FormatKind::TaskList);
        assert_eq!(e.text, "- [ ] a\n- [ ] b");
    }

    #[test]
    fn ordered_renumbers() {
        let src = "x\ny\n";
        let e = edit(src, (0, src.len()), FormatKind::OrderedList);
        assert_eq!(e.text, "1. x\n2. y");
    }

    #[test]
    fn quote_toggle_keeps_indent() {
        let e = edit("  a\n", (0, 0), FormatKind::Quote);
        assert_eq!(e.text, ">   a");
        let e = edit(">   a\n", (0, 0), FormatKind::Quote);
        assert_eq!(e.text, "  a");
    }

    #[test]
    fn crlf_lines_are_preserved() {
        let src = "a\r\nb\r\n";
        let e = edit(src, (0, src.len()), FormatKind::BulletList);
        assert_eq!(e.text, "- a\r\n- b");
    }
}
