//! 块级行编辑：整行缩进/反缩进、复制行、上下移动行、选中整行。
//!
//! 函数只计算编辑操作（按位置升序）和编辑后的选区，不直接修改缓冲，
//! 由 `Document::edit_many` 合并为一个撤销事务后统一应用。

use crate::buffer::Buffer;
use crate::selection::Selection;

/// 一次块级编辑的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockEdit {
    /// 升序排列的编辑操作：(start, end, inserted)。
    pub edits: Vec<(usize, usize, String)>,
    /// 编辑后的选区。
    pub selection: Selection,
}

impl BlockEdit {
    fn empty(selection: Selection) -> Self {
        Self {
            edits: Vec::new(),
            selection,
        }
    }
}

/// 选中行范围。空选区取当前行；非空选区取覆盖的行，
/// 若选区终点正好落在下一行行首，则不包含该行。
pub fn selected_line_span(buf: &Buffer, sel: Selection) -> (usize, usize) {
    let count = buf.line_count().max(1);
    let start = buf.line_of_byte(sel.start()).min(count - 1);
    let mut end = buf.line_of_byte(sel.end()).min(count - 1);
    if sel.end() > sel.start()
        && end > start
        && sel.end() == buf.line_start(end)
    {
        end -= 1;
    }
    (start, end)
}

fn indent_unit(tab_width: usize, use_spaces: bool) -> String {
    if use_spaces {
        " ".repeat(tab_width.max(1))
    } else {
        "\t".to_string()
    }
}

fn map_offset_after_inserts(offset: usize, edits: &[(usize, usize, String)]) -> usize {
    let mut delta = 0usize;
    for (start, _, text) in edits {
        // 插入点位于光标之前或正好在光标处时，光标随缩进后移。
        if *start <= offset {
            delta += text.len();
        }
    }
    offset + delta
}

fn map_offset_after_deletions(offset: usize, edits: &[(usize, usize, String)]) -> usize {
    let mut removed_before = 0usize;
    for (start, end, _) in edits {
        if offset >= *end {
            removed_before += end - start;
        } else if offset > *start {
            // 光标落在被删除的前导空白内，收拢到行首。
            return start.saturating_sub(removed_before);
        } else {
            break;
        }
    }
    offset.saturating_sub(removed_before)
}

fn map_selection(
    sel: Selection,
    map: impl Fn(usize) -> usize,
) -> Selection {
    Selection::with_anchor(map(sel.anchor), map(sel.head))
}

/// 对当前行或选中行整体增加一级缩进。
pub fn indent_lines(
    buf: &Buffer,
    sel: Selection,
    tab_width: usize,
    use_spaces: bool,
) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let unit = indent_unit(tab_width, use_spaces);
    let mut edits = Vec::with_capacity(last - first + 1);
    for line in first..=last {
        let start = buf.line_start(line);
        edits.push((start, start, unit.clone()));
    }
    let selection = map_selection(sel, |offset| {
        map_offset_after_inserts(offset, &edits)
    });
    BlockEdit { edits, selection }
}

/// 对当前行或选中行去掉一级缩进（优先一个 Tab，其次最多 tab_width 个空格）。
pub fn outdent_lines(buf: &Buffer, sel: Selection, tab_width: usize) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let mut edits = Vec::new();
    for line in first..=last {
        let start = buf.line_start(line);
        let text = buf.line_string(line);
        let remove = if text.starts_with('\t') {
            1
        } else {
            let mut n = 0usize;
            for ch in text.chars() {
                if ch == ' ' && n < tab_width.max(1) {
                    n += 1;
                } else {
                    break;
                }
            }
            n
        };
        if remove > 0 {
            let end = start + remove;
            edits.push((start, end, String::new()));
        }
    }
    let selection = map_selection(sel, |offset| {
        map_offset_after_deletions(offset, &edits)
    });
    BlockEdit { edits, selection }
}

fn ends_with_eol(text: &str) -> bool {
    text.ends_with('\n') || text.ends_with('\r')
}

fn strip_trailing_eol(text: &str) -> &str {
    let mut s = text;
    if let Some(rest) = s.strip_suffix("\r\n") {
        s = rest;
    } else if let Some(rest) = s.strip_suffix('\n') {
        s = rest;
    } else if let Some(rest) = s.strip_suffix('\r') {
        s = rest;
    }
    s
}

fn top_len_after_join(top: &str, eol: &str) -> usize {
    if ends_with_eol(top) {
        top.len()
    } else {
        top.len() + eol.len()
    }
}

/// 上下两块交换位置；上方块缺少换行符时补一个，并从下方块末尾去掉一个。
fn join_swapped(top: &str, bottom: &str, eol: &str) -> String {
    if ends_with_eol(top) {
        format!("{top}{bottom}")
    } else {
        format!("{top}{eol}{}", strip_trailing_eol(bottom))
    }
}

/// 把当前行或选中行复制到下方，光标/选区落在副本内。
pub fn duplicate_lines(buf: &Buffer, sel: Selection, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let start = buf.line_start(first);
    let end = buf.line_end(last);
    let block = buf.byte_slice(start, end);
    // 行块已含行尾换行时直接插在下方；最后一行没有换行时先补一个换行，
    // 否则会变成 "a\nbb\n" 而不是 "a\nb\nb"。
    let inserted = if ends_with_eol(&block) {
        block
    } else {
        format!("{eol}{block}")
    };
    let shift = inserted.len();
    let edits = vec![(end, end, inserted)];
    BlockEdit {
        edits,
        selection: Selection::with_anchor(sel.anchor + shift, sel.head + shift),
    }
}

/// 把当前行或选中行向上/向下移动一行（或一个块）。
pub fn move_lines(buf: &Buffer, sel: Selection, up: bool, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let count = buf.line_count();
    if up {
        if first == 0 {
            return BlockEdit::empty(sel);
        }
        let prev = first - 1;
        let prev_start = buf.line_start(prev);
        let first_start = buf.line_start(first);
        let last_end = buf.line_end(last);
        let prev_text = buf.byte_slice(prev_start, first_start);
        let cur_text = buf.byte_slice(first_start, last_end);
        let replacement = join_swapped(&cur_text, &prev_text, eol);
        let shift = prev_text.len();
        BlockEdit {
            edits: vec![(prev_start, last_end, replacement)],
            selection: Selection::with_anchor(
                sel.anchor.saturating_sub(shift),
                sel.head.saturating_sub(shift),
            ),
        }
    } else {
        if last + 1 >= count {
            return BlockEdit::empty(sel);
        }
        let next = last + 1;
        let first_start = buf.line_start(first);
        let last_end = buf.line_end(last);
        let next_end = buf.line_end(next);
        let cur_text = buf.byte_slice(first_start, last_end);
        let next_text = buf.byte_slice(last_end, next_end);
        let replacement = join_swapped(&next_text, &cur_text, eol);
        let shift = top_len_after_join(&next_text, eol);
        BlockEdit {
            edits: vec![(first_start, next_end, replacement)],
            selection: Selection::with_anchor(sel.anchor + shift, sel.head + shift),
        }
    }
}

/// 选中当前行或把已有选区扩展到覆盖的完整行。
pub fn select_lines(buf: &Buffer, sel: Selection) -> Selection {
    let (first, last) = selected_line_span(buf, sel);
    Selection::with_anchor(buf.line_start(first), buf.line_end(last))
}

/// 把偏移按升序、互不重叠的编辑集映射到编辑后的位置；
/// 落在某个编辑区间内的偏移收拢到该编辑结束处。
fn map_offset_through_edits(offset: usize, edits: &[(usize, usize, String)]) -> usize {
    let mut delta: isize = 0;
    for (start, end, text) in edits {
        if offset >= *end {
            delta += text.len() as isize - (end - start) as isize;
        } else if offset > *start {
            return (*start as isize + delta).max(0) as usize + text.len();
        } else {
            break;
        }
    }
    (offset as isize + delta).max(0) as usize
}

/// 行注释切换：选区（空选区取当前行）内所有非空行都已带注释符则整体取消，
/// 否则整体添加。注释符插在首个非空白字符前，并补一个空格；
/// 取消时移除注释符及其后紧跟的一个空格。空行保持不动。
pub fn toggle_comment(buf: &Buffer, sel: Selection, token: &str) -> BlockEdit {
    if token.is_empty() {
        return BlockEdit::empty(sel);
    }
    let (first, last) = selected_line_span(buf, sel);
    let mut any_uncommented = false;
    let mut infos: Vec<(usize, usize, bool, bool)> = Vec::with_capacity(last - first + 1);
    for line in first..=last {
        let text = buf.line_string(line);
        let blank = text.trim().is_empty();
        let indent = text.len() - text.trim_start().len();
        let commented = text[indent..].starts_with(token);
        if !blank && !commented {
            any_uncommented = true;
        }
        infos.push((line, indent, commented, blank));
    }
    let uncomment = !any_uncommented;
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (line, indent, commented, blank) in infos {
        if blank {
            continue;
        }
        let start = buf.line_start(line);
        let text = buf.line_string(line);
        if uncomment {
            if commented {
                let after = indent + token.len();
                let extra = usize::from(text[after..].starts_with(' '));
                edits.push((start + indent, start + after + extra, String::new()));
            }
        } else {
            edits.push((start + indent, start + indent, format!("{token} ")));
        }
    }
    let selection = map_selection(sel, |offset| map_offset_through_edits(offset, &edits));
    BlockEdit { edits, selection }
}

/// 把选区覆盖的行块整体替换为 `lines` 按行重组后的文本，
/// 选区重设为覆盖新行块；行块末尾原有的换行符保持不变。
fn replace_line_block(
    buf: &Buffer,
    sel: Selection,
    eol: &str,
    lines: Vec<String>,
) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let start = buf.line_start(first);
    let end = buf.line_end(last);
    let block = buf.byte_slice(start, end);
    let trailing = if ends_with_eol(&block) { eol } else { "" };
    let text = format!("{}{}", lines.join(eol), trailing);
    BlockEdit {
        edits: vec![(start, end, text.clone())],
        selection: Selection::with_anchor(start, start + text.len()),
    }
}

fn span_line_texts(buf: &Buffer, first: usize, last: usize) -> Vec<String> {
    (first..=last).map(|line| buf.line_string(line)).collect()
}

/// 反转选区行的顺序。
pub fn reverse_lines(buf: &Buffer, sel: Selection, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let mut lines = span_line_texts(buf, first, last);
    lines.reverse();
    replace_line_block(buf, sel, eol, lines)
}

/// 去除选区内的重复行（保留首次出现，大小写敏感）。
pub fn unique_lines(buf: &Buffer, sel: Selection, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let texts = span_line_texts(buf, first, last);
    let mut seen = std::collections::HashSet::with_capacity(texts.len());
    let mut out = Vec::with_capacity(texts.len());
    for line in texts {
        if seen.insert(line.clone()) {
            out.push(line);
        }
    }
    replace_line_block(buf, sel, eol, out)
}

/// 删除选区内的空行（含只有空白的行）。
pub fn delete_blank_lines(buf: &Buffer, sel: Selection, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let lines: Vec<String> = span_line_texts(buf, first, last)
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    replace_line_block(buf, sel, eol, lines)
}

/// 提取行内首个数字（允许正负号与一个小数点），无数字返回 None。
fn first_number(line: &str) -> Option<f64> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut start = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1.is_ascii_digit() {
            // 数字前允许一个紧贴的正负号
            let mut s = i;
            if i > 0 && matches!(chars[i - 1].1, '-' | '+') {
                s = i - 1;
            }
            start = Some(s);
            break;
        }
        i += 1;
    }
    let start = start?;
    let mut end = start + chars[start].1.len_utf8();
    let mut seen_dot = false;
    while let Some(&(idx, ch)) = chars.get(i) {
        if ch.is_ascii_digit() {
            end = idx + ch.len_utf8();
        } else if ch == '.' && !seen_dot {
            // 小数点后必须还有数字才算小数
            match chars.get(i + 1) {
                Some(&(_, next)) if next.is_ascii_digit() => {
                    seen_dot = true;
                    end = idx + 1;
                }
                _ => break,
            }
        } else {
            break;
        }
        i += 1;
    }
    line[start..end].parse().ok()
}

/// 按行内首个数字升序排序（稳定）；无数字的行排在最后。
pub fn sort_lines_numeric(buf: &Buffer, sel: Selection, eol: &str) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    let mut lines = span_line_texts(buf, first, last);
    lines.sort_by(|a, b| match (first_number(a), first_number(b)) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    replace_line_block(buf, sel, eol, lines)
}

/// 合并行：单行选区与下一行合并；多行选区把覆盖的行合并为一行。
/// 连接处折叠为单个空格（vim `J` 风格），后续行的首尾空白去除。
pub fn join_lines(buf: &Buffer, sel: Selection) -> BlockEdit {
    let (first, last) = selected_line_span(buf, sel);
    // 单行选区：把下一行并入合并范围（没有下一行则无事可做）。
    let last = if last == first {
        if first + 1 >= buf.line_count() {
            return BlockEdit::empty(sel);
        }
        first + 1
    } else {
        last
    };
    let texts = span_line_texts(buf, first, last);
    let start = buf.line_start(first);
    // 替换到末行内容结束：合并后的行保留末行之后的换行符。
    let end = buf.line_content_end(last);
    let mut joined = String::new();
    for (i, text) in texts.iter().enumerate() {
        if i == 0 {
            joined.push_str(text.trim_end());
        } else {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if !joined.is_empty() {
                    joined.push(' ');
                }
                joined.push_str(trimmed);
            }
        }
    }
    let mut caret = start + texts[0].trim_end().len();
    if joined.len() > caret - start {
        caret += 1; // 光标落在第一个连接空格之后
    }
    BlockEdit {
        edits: vec![(start, end, joined)],
        selection: Selection::new(caret.min(end)),
    }
}

/// 行首围栏标记（``` 或 ~~~，3 个及以上），无则返回 None。
fn fence_marker(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let run: String = trimmed.chars().take_while(|&c| c == marker).collect();
    if run.chars().count() >= 3 {
        Some(trimmed.get(..run.len()).unwrap_or(""))
    } else {
        None
    }
}

/// 有序列表前缀：返回 (缩进, 序号文本, 序号后分隔空白)。
fn ordered_prefix(line: &str) -> Option<(&str, u64, &str)> {
    let indent_len = line.len() - line.trim_start().len();
    let rest = &line[indent_len..];
    let digits: usize = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let num = rest.get(..digits)?.parse::<u64>().ok()?;
    let after = rest.get(digits..)?;
    let after = after.strip_prefix('.')?;
    let sep_len = after.len() - after.trim_start().len();
    if sep_len == 0 {
        return None;
    }
    Some((line.get(..indent_len)?, num, after.get(..sep_len)?))
}

/// 无序列表前缀：返回 (缩进, 项目符号, 符号后分隔空白)。
fn unordered_prefix(line: &str) -> Option<(&str, char, &str)> {
    let indent_len = line.len() - line.trim_start().len();
    let rest = &line[indent_len..];
    let bullet = rest.chars().next()?;
    if !matches!(bullet, '-' | '*' | '+') {
        return None;
    }
    let after = rest.get(bullet.len_utf8()..)?;
    let sep_len = after.len() - after.trim_start().len();
    if sep_len == 0 {
        return None;
    }
    Some((line.get(..indent_len)?, bullet, after.get(..sep_len)?))
}

/// Markdown 列表/代码围栏自动续行（借自 CudaText Markdown Auto Continue）。
///
/// 仅当光标为空选区且位于行尾时触发；返回 `None` 表示走默认换行：
/// - 代码围栏内空行且上一行是开启围栏、下一行不是围栏 → 自动补围栏收尾
/// - 开启围栏行尾 → 插入空行并自动补闭合围栏，光标停在空行
/// - 列表项尾 → 续一行同前缀（有序列表序号 +1）
/// - 空列表项尾 → 清除前缀退出列表
///
/// 列表部分与语言无关，委托 [`list_continue`]；围栏语义仅 Markdown 有。
pub fn markdown_continue(buf: &Buffer, sel: Selection, eol: &str) -> Option<BlockEdit> {
    if !sel.is_empty() {
        return None;
    }
    let head = sel.head;
    let line = buf.line_of_byte(head);
    let content_end = buf.line_content_end(line);
    if head != content_end {
        return None;
    }
    let text = buf.line_string(line);
    let fence_before = (0..line)
        .filter(|i| fence_marker(&buf.line_string(*i)).is_some())
        .count();
    let in_code = fence_before % 2 == 1;

    if in_code {
        // 空行且上一行是开启围栏：自动补闭合围栏（下一行已是围栏则不动）。
        if text.trim().is_empty() && line > 0 {
            let prev = buf.line_string(line - 1);
            if fence_marker(&prev).is_some() && fence_before % 2 == 1 {
                // 下一行已是围栏说明闭合存在，不再补；没有下一行则照常补。
                let next_is_fence = line + 1 < buf.line_count()
                    && fence_marker(&buf.line_string(line + 1)).is_some();
                if !next_is_fence {
                    let mark = fence_marker(&prev).unwrap_or("```");
                    return Some(BlockEdit {
                        edits: vec![(content_end, content_end, format!("{eol}{mark}"))],
                        selection: Selection::new(content_end),
                    });
                }
            }
        }
        return None;
    }

    // 开启围栏行尾：插入空行并自动补闭合围栏。
    if let Some(mark) = fence_marker(&text) {
        if fence_before % 2 == 0 {
            let inserted = format!("{eol}{eol}{mark}");
            return Some(BlockEdit {
                edits: vec![(content_end, content_end, inserted)],
                selection: Selection::new(content_end + eol.len()),
            });
        }
        return None;
    }

    // 列表续行与语言无关，委托 list_continue。
    list_continue(buf, sel, eol)
}

/// 列表自动续行（与语言无关）：有序列表序号 +1、无序列表同前缀；
/// 空列表项（前缀后无内容）清除前缀退出列表。
/// 内核对启用 `continue_lists` 的语言在回车时调用，Markdown 恒启用。
pub fn list_continue(buf: &Buffer, sel: Selection, eol: &str) -> Option<BlockEdit> {
    if !sel.is_empty() {
        return None;
    }
    let head = sel.head;
    let line = buf.line_of_byte(head);
    let content_end = buf.line_content_end(line);
    if head != content_end {
        return None;
    }
    let text = buf.line_string(line);

    if let Some((indent, num, sep)) = ordered_prefix(&text) {
        let Some(next) = num.checked_add(1) else {
            return None;
        };
        let indent_len = text.len() - text.trim_start().len();
        let rest = &text[indent_len..];
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        let body = &rest[digits + 1 + sep.len()..];
        if body.trim().is_empty() {
            // 空列表项：清除前缀退出列表。
            return Some(BlockEdit {
                edits: vec![(buf.line_start(line), content_end, String::new())],
                selection: Selection::new(buf.line_start(line)),
            });
        }
        let prefix = format!("{indent}{next}.{sep}");
        let inserted = format!("{eol}{prefix}");
        let at = content_end;
        let head = at + inserted.len();
        return Some(BlockEdit {
            edits: vec![(at, at, inserted)],
            selection: Selection::new(head),
        });
    }

    if let Some((indent, bullet, sep)) = unordered_prefix(&text) {
        let indent_len = text.len() - text.trim_start().len();
        let rest = &text[indent_len..];
        let body = &rest[bullet.len_utf8() + sep.len()..];
        if body.trim().is_empty() {
            return Some(BlockEdit {
                edits: vec![(buf.line_start(line), content_end, String::new())],
                selection: Selection::new(buf.line_start(line)),
            });
        }
        let prefix = format!("{indent}{bullet}{sep}");
        let inserted = format!("{eol}{prefix}");
        let at = content_end;
        let head = at + inserted.len();
        return Some(BlockEdit {
            edits: vec![(at, at, inserted)],
            selection: Selection::new(head),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caret(buf: &Buffer, line: usize, col: usize) -> Selection {
        Selection::new(buf.byte_of_line_col(line, col))
    }

    #[test]
    fn indent_single_line_with_spaces() {
        let buf = Buffer::new("a\nb\nc");
        let sel = caret(&buf, 1, 0);
        let edit = indent_lines(&buf, sel, 4, true);
        assert_eq!(edit.edits, vec![(2, 2, "    ".to_string())]);
        assert_eq!(edit.selection.head, 6);
    }

    #[test]
    fn indent_selected_lines() {
        let buf = Buffer::new("a\nb\nc\n");
        let sel = Selection::with_anchor(2, 5);
        let edit = indent_lines(&buf, sel, 2, true);
        assert_eq!(
            edit.edits,
            vec![(2, 2, "  ".to_string()), (4, 4, "  ".to_string())]
        );
        assert_eq!(edit.selection.start(), 4);
        assert_eq!(edit.selection.end(), 9);
    }

    #[test]
    fn outdent_tab_and_partial_spaces() {
        let buf = Buffer::new("\tfoo\n  bar\nbaz");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = outdent_lines(&buf, sel, 4);
        assert_eq!(edit.edits.len(), 2);
        assert_eq!(edit.edits[0], (0, 1, String::new()));
        assert_eq!(edit.edits[1], (5, 7, String::new()));
        assert_eq!(edit.selection.start(), 0);
    }

    #[test]
    fn duplicate_last_line_without_newline() {
        let buf = Buffer::new("a\nb");
        let sel = caret(&buf, 1, 0);
        let edit = duplicate_lines(&buf, sel, "\n");
        assert_eq!(edit.edits, vec![(3, 3, "\nb".to_string())]);
        assert_eq!(edit.selection.head, 4);
    }

    #[test]
    fn move_last_line_up_without_trailing_newline() {
        let buf = Buffer::new("a\nb");
        let sel = caret(&buf, 1, 0);
        let edit = move_lines(&buf, sel, true, "\n");
        assert_eq!(edit.edits, vec![(0, 3, "b\na".to_string())]);
        assert_eq!(edit.selection.head, 0);
    }

    #[test]
    fn move_first_line_down_without_trailing_newline() {
        let buf = Buffer::new("a\nb");
        let sel = caret(&buf, 0, 0);
        let edit = move_lines(&buf, sel, false, "\n");
        assert_eq!(edit.edits, vec![(0, 3, "b\na".to_string())]);
        assert_eq!(edit.selection.head, 2);
    }

    #[test]
    fn select_line_includes_eol() {
        let buf = Buffer::new("a\nb\nc");
        let sel = caret(&buf, 1, 1);
        let expanded = select_lines(&buf, sel);
        assert_eq!(expanded.range(), (2, 4));
    }

    /// 把 BlockEdit 应用到初始文本上，返回编辑后的文本（便于断言）。
    fn apply_text(initial: &str, edit: &BlockEdit) -> String {
        let mut text = initial.to_string();
        for (start, end, inserted) in edit.edits.iter().rev() {
            text.replace_range(start..end, inserted);
        }
        text
    }

    #[test]
    fn toggle_comment_adds_and_removes() {
        let buf = Buffer::new("a\n  b\n\n c");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = toggle_comment(&buf, sel, "//");
        assert_eq!(
            apply_text("a\n  b\n\n c", &edit),
            "// a\n  // b\n\n // c"
        );
        // 再切换一次应还原（不含空行）。
        let buf2 = Buffer::new("// a\n  // b\n\n // c");
        let edit2 = toggle_comment(&buf2, Selection::with_anchor(0, buf2.len()), "//");
        assert_eq!(apply_text("// a\n  // b\n\n // c", &edit2), "a\n  b\n\n c");
    }

    #[test]
    fn toggle_comment_single_line() {
        let buf = Buffer::new("let x = 1;");
        let sel = caret(&buf, 0, 4);
        let edit = toggle_comment(&buf, sel, "//");
        assert_eq!(apply_text("let x = 1;", &edit), "// let x = 1;");
        // 光标在注释符插入点之后，随之前移 3 字节。
        assert_eq!(edit.selection.head, 7);
    }

    #[test]
    fn toggle_comment_empty_token_is_noop() {
        let buf = Buffer::new("a\nb");
        let edit = toggle_comment(&buf, caret(&buf, 0, 0), "");
        assert!(edit.edits.is_empty());
    }

    #[test]
    fn reverse_lines_keeps_trailing_eol() {
        let buf = Buffer::new("a\nb\nc\n");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = reverse_lines(&buf, sel, "\n");
        assert_eq!(apply_text("a\nb\nc\n", &edit), "c\nb\na\n");
    }

    #[test]
    fn reverse_lines_without_trailing_eol() {
        let buf = Buffer::new("a\nb\nc");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = reverse_lines(&buf, sel, "\n");
        assert_eq!(apply_text("a\nb\nc", &edit), "c\nb\na");
    }

    #[test]
    fn unique_lines_keeps_first_occurrence() {
        let buf = Buffer::new("b\na\nb\na\nc");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = unique_lines(&buf, sel, "\n");
        assert_eq!(apply_text("b\na\nb\na\nc", &edit), "b\na\nc");
    }

    #[test]
    fn delete_blank_lines_removes_whitespace_only() {
        let buf = Buffer::new("a\n \nb\n\t\nc");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = delete_blank_lines(&buf, sel, "\n");
        assert_eq!(apply_text("a\n \nb\n\t\nc", &edit), "a\nb\nc");
    }

    #[test]
    fn sort_lines_numeric_orders_by_first_number() {
        let buf = Buffer::new("item 12\nno digits\nitem 3\nitem -1\nitem 1.5");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = sort_lines_numeric(&buf, sel, "\n");
        assert_eq!(
            apply_text("item 12\nno digits\nitem 3\nitem -1\nitem 1.5", &edit),
            "item -1\nitem 1.5\nitem 3\nitem 12\nno digits"
        );
    }

    #[test]
    fn sort_lines_numeric_ignores_embedded_sign() {
        let buf = Buffer::new("a-1\nb2\nc10");
        let sel = Selection::with_anchor(0, buf.len());
        let edit = sort_lines_numeric(&buf, sel, "\n");
        assert_eq!(apply_text("a-1\nb2\nc10", &edit), "a-1\nb2\nc10");
    }

    #[test]
    fn join_single_line_with_next() {
        let buf = Buffer::new("abc\ndef\nghi");
        let sel = caret(&buf, 0, 1);
        let edit = join_lines(&buf, sel);
        assert_eq!(apply_text("abc\ndef\nghi", &edit), "abc def\nghi");
        assert_eq!(edit.selection.head, 4);
    }

    #[test]
    fn join_selected_lines_into_one() {
        // 选区终点落在第 3 行行首 → 只覆盖前两行。
        let buf = Buffer::new("aa\nbb\ncc\ndd");
        let sel = Selection::with_anchor(0, buf.line_start(2));
        let edit = join_lines(&buf, sel);
        assert_eq!(apply_text("aa\nbb\ncc\ndd", &edit), "aa bb\ncc\ndd");
    }

    #[test]
    fn join_last_line_is_noop() {
        let buf = Buffer::new("a\nb");
        let edit = join_lines(&buf, caret(&buf, 1, 0));
        assert!(edit.edits.is_empty());
    }

    #[test]
    fn markdown_continues_unordered_list() {
        let buf = Buffer::new("- item");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应续行");
        assert_eq!(apply_text("- item", &edit), "- item\n- ");
        assert_eq!(edit.selection.head, buf.len() + 3);
    }

    #[test]
    fn markdown_continues_ordered_list_with_increment() {
        let buf = Buffer::new("3. 第三项");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应续行");
        assert_eq!(apply_text("3. 第三项", &edit), "3. 第三项\n4. ");
    }

    #[test]
    fn markdown_empty_list_item_exits() {
        let buf = Buffer::new("- ");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应退出列表");
        assert_eq!(apply_text("- ", &edit), "");
        assert_eq!(edit.selection.head, 0);
    }

    #[test]
    fn markdown_cjk_content_continues_list() {
        let buf = Buffer::new("* 中文内容");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应续行");
        assert_eq!(apply_text("* 中文内容", &edit), "* 中文内容\n* ");
    }

    #[test]
    fn list_continue_is_language_agnostic() {
        // 任意语言（非 markdown）都可用：有序 +1、无序同前缀、带缩进保留。
        let buf = Buffer::new("1. 第一项");
        let edit = list_continue(&buf, Selection::new(buf.len()), "\n").expect("应续行");
        assert_eq!(apply_text("1. 第一项", &edit), "1. 第一项\n2. ");

        let buf = Buffer::new("- 待办");
        let edit = list_continue(&buf, Selection::new(buf.len()), "\n").expect("应续行");
        assert_eq!(apply_text("- 待办", &edit), "- 待办\n- ");

        let buf = Buffer::new("    + 缩进项");
        let edit = list_continue(&buf, Selection::new(buf.len()), "\n").expect("应续行");
        assert_eq!(apply_text("    + 缩进项", &edit), "    + 缩进项\n    + ");

        // 非列表行不动。
        let buf = Buffer::new("x = 1");
        assert!(list_continue(&buf, Selection::new(buf.len()), "\n").is_none());
        // 光标不在行尾不动。
        let buf = Buffer::new("1. abc");
        let mid = buf.byte_of_line_col(0, 3);
        assert!(list_continue(&buf, Selection::new(mid), "\n").is_none());
    }

    #[test]
    fn markdown_opens_and_closes_fence() {
        let buf = Buffer::new("```rust");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应补闭合围栏");
        assert_eq!(apply_text("```rust", &edit), "```rust\n\n```");
        assert_eq!(edit.selection.head, "```rust\n".len());
    }

    #[test]
    fn markdown_blank_line_in_code_gets_closing_fence() {
        // 空行紧跟着开启围栏：再按 Enter 自动补闭合围栏。
        let buf = Buffer::new("```rust\n");
        let sel = Selection::new(buf.len());
        let edit = markdown_continue(&buf, sel, "\n").expect("应补围栏");
        assert_eq!(apply_text("```rust\n", &edit), "```rust\n\n```");
    }

    #[test]
    fn markdown_plain_line_returns_none() {
        let buf = Buffer::new("普通段落");
        let sel = Selection::new(buf.len());
        assert!(markdown_continue(&buf, sel, "\n").is_none());
    }

    #[test]
    fn markdown_cursor_not_at_line_end_returns_none() {
        let buf = Buffer::new("- item");
        let sel = Selection::new(2);
        assert!(markdown_continue(&buf, sel, "\n").is_none());
    }

    #[test]
    fn markdown_closed_fence_line_returns_none() {
        // 围栏已配对（前面 1 个围栏 + 当前行是第 2 个）：当前行是闭合围栏，
        // fence_before 为奇数（在代码块内）→ 不做任何续行处理。
        let buf = Buffer::new("```rust\nx\n```");
        let sel = Selection::new(buf.len());
        assert!(markdown_continue(&buf, sel, "\n").is_none());
    }
}
