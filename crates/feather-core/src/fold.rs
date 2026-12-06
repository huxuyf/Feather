//! 代码折叠的纯逻辑：可折叠区间的识别、区间运算与编辑后的行号重映射。
//!
//! 约定：区间 `(start, end)` 中 `start`（区块首行）与 `end`（闭合行）保持可见，
//! 隐藏的是 `start+1 .. end-1`，所以只有 `end > start + 1` 的区间才会产生。

use crate::buffer::Buffer;

/// 提供折叠的最大文件体积：超过后不再扫描可折叠区间。
pub const FOLD_LIMIT: usize = 2 * 1024 * 1024;

/// ATX 标题行，返回 `(层级, 标题文本)`。
pub fn parse_heading(line: &str) -> Option<(u8, String)> {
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

// ---------------------------------------------------------------------------
// 区间运算
// ---------------------------------------------------------------------------

/// `[0, limit)` 内被折叠隐藏的行数。每个折叠区隐藏 `(start+1, end)`，
/// 嵌套或交叠的区间先合并再计数，避免重复扣行。
fn hidden_measure(folds: &[(usize, usize)], limit: usize) -> usize {
    let mut spans: Vec<(usize, usize)> = folds
        .iter()
        .filter_map(|(start, end)| {
            let from = start.saturating_add(1);
            (*end > from).then_some((from, *end))
        })
        .collect();
    spans.sort_unstable();
    let mut hidden = 0;
    let mut covered_to = 0;
    for (from, to) in spans {
        let from = from.max(covered_to);
        let to = to.min(limit);
        if to > from {
            hidden += to - from;
            covered_to = to;
        }
    }
    hidden
}

/// 折叠区之前被隐藏的行数（首行本身不计入隐藏）。
pub fn hidden_before(folds: &[(usize, usize)], line: usize) -> usize {
    hidden_measure(folds, line)
}

/// 可见行数。
pub fn visible_count(folds: &[(usize, usize)], line_count: usize) -> usize {
    line_count.saturating_sub(hidden_measure(folds, line_count))
}

/// 该行是否属于被折叠隐藏的正文（折叠区首行与闭合行返回 `None`）。
pub fn fold_containing(folds: &[(usize, usize)], line: usize) -> Option<(usize, usize)> {
    folds
        .iter()
        .find(|(start, end)| *start < line && line < *end)
        .copied()
}

/// 第 `visible` 个可见行对应的真实行号。
pub fn line_at_visible(folds: &[(usize, usize)], visible: usize, line_count: usize) -> usize {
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

/// 规范化可折叠区间：丢掉不足两行的区间，按起始行排序，同一行只保留最长的一个
/// （每行至多一个三角）。
pub fn normalize(ranges: &mut Vec<(usize, usize)>) {
    ranges.retain(|(start, end)| end.saturating_sub(*start) > 1);
    ranges.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    ranges.dedup_by_key(|(start, _)| *start);
}

/// 只留最外层区间（被别的区间完整包住的去掉），供「全部折叠」用。输入须已规范化。
pub fn outermost(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut max_end = 0;
    for &(start, end) in ranges {
        if end > max_end {
            max_end = end;
            out.push((start, end));
        }
    }
    out
}

/// 可折叠区间重算后，把现有折叠对齐过去：起始行不再可折叠的折叠区展开，
/// 闭合行跟随新区间。`ranges` 须已规范化。
pub fn reanchor(folds: &mut Vec<(usize, usize)>, ranges: &[(usize, usize)]) {
    folds.retain_mut(|fold| match ranges.binary_search_by_key(&fold.0, |r| r.0) {
        Ok(index) => {
            fold.1 = ranges[index].1;
            true
        }
        Err(_) => false,
    });
}

// ---------------------------------------------------------------------------
// 编辑后的行号重映射
// ---------------------------------------------------------------------------

/// 一次编辑对行号的影响：旧行 `first ..= last` 的内容被改动，其后的行整体平移
/// `delta` 行。行首插入不触及任何行时 `last` 小于 `first`（首行行首插入时是 -1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldEdit {
    pub first: usize,
    pub last: isize,
    pub delta: isize,
}

impl FoldEdit {
    /// 在编辑**前**的缓冲上计算：把 `range` 替换为 `new_text`。
    pub fn between(buf: &Buffer, range: (usize, usize), new_text: &str) -> Self {
        let (first, col) = buf.line_col(range.0);
        let (end_line, end_col) = buf.line_col(range.1);
        let last = if range.1 > range.0 {
            // 编辑恰好结束在行首时，那一行只是整体下移，不算触及
            if end_col == 0 {
                end_line as isize - 1
            } else {
                end_line as isize
            }
        } else if col == 0 {
            first as isize - 1
        } else {
            first as isize
        };
        Self {
            first,
            last,
            delta: line_breaks(new_text) - (end_line - first) as isize,
        }
    }
}

/// 与 `Buffer` 行索引口径一致的换行符计数（`\n`、`\r\n`、单独的 `\r` 各算一个）。
fn line_breaks(text: &str) -> isize {
    let bytes = text.as_bytes();
    let mut count = 0isize;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' || (byte == b'\r' && bytes.get(index + 1) != Some(&b'\n')) {
            count += 1;
        }
    }
    count
}

/// 按编辑量平移折叠区；被编辑压扁（不足两行）的折叠区丢弃，即回到展开状态。
/// 调用方随后应调用 [`reanchor`] 对齐重算的可折叠区间。
pub fn remap(folds: &mut Vec<(usize, usize)>, edits: &[FoldEdit]) {
    if edits.is_empty() {
        return;
    }
    folds.retain_mut(|fold| {
        let mut start = fold.0 as isize;
        let mut end = fold.1 as isize;
        for edit in edits {
            if start > edit.last {
                // 整个折叠区在编辑之下
                start += edit.delta;
                end += edit.delta;
            } else if end > edit.last {
                // 编辑落在首行或折叠区内，只动闭合行
                end += edit.delta;
            }
            // 编辑触及闭合行及以后：行号都不变，交给 reanchor 对齐
        }
        if start < 0 || end < start + 2 {
            return false;
        }
        fold.0 = start as usize;
        fold.1 = end as usize;
        true
    });
}

// ---------------------------------------------------------------------------
// 词法识别
// ---------------------------------------------------------------------------

/// Markdown 的可折叠区间：标题（到下一个同级或更高级标题为止，围栏代码块里的 `#`
/// 不算标题）、围栏代码块，以及文件开头的 YAML 文件头。
pub fn markdown_ranges(buf: &Buffer) -> Vec<(usize, usize)> {
    let count = buf.line_count();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let emit = |ranges: &mut Vec<(usize, usize)>, start: usize, end: usize| {
        if end > start + 1 {
            ranges.push((start, end));
        }
    };

    // 文件头：首行为 `---`，到下一个 `---` / `...` 为止
    let mut front_end = None;
    if count > 2 && is_marker_line(&buf.line_string(0), &["---"]) {
        for line in 1..count {
            let text = buf.line_string(line);
            if is_marker_line(&text, &["---", "..."]) {
                front_end = Some(line);
                break;
            }
        }
    }
    if let Some(end) = front_end {
        emit(&mut ranges, 0, end);
    }

    // 标题按层级压栈：遇到同级或更高级标题时，栈顶的标题到此为止。
    let mut open: Vec<(u8, usize)> = Vec::new();
    let mut fence: Option<(u8, usize, usize)> = None;
    for line in 0..count {
        let text = buf.line_string(line);
        if let Some((marker, len, from)) = fence {
            let closed = fence_marker(&text).is_some_and(|(m, n)| m == marker && n >= len)
                && trailing_of(&text, marker).trim().is_empty();
            if closed {
                emit(&mut ranges, from, line);
                fence = None;
            }
            continue;
        }
        if let Some((marker, len)) = fence_marker(&text) {
            // 反引号围栏的 info string 里不能再出现反引号
            if marker == b'~' || !trailing_of(&text, marker).contains('`') {
                fence = Some((marker, len, line));
                continue;
            }
        }
        if front_end.is_some_and(|close| line <= close) {
            continue;
        }
        if let Some((level, _)) = parse_heading(&text) {
            while let Some((open_level, open_line)) = open.last().copied() {
                if open_level < level {
                    break;
                }
                open.pop();
                emit(&mut ranges, open_line, line);
            }
            open.push((level, line));
        }
    }
    // 未闭合的围栏折到文末
    if let Some((_, _, from)) = fence {
        emit(&mut ranges, from, count);
    }
    for (_, line) in open {
        emit(&mut ranges, line, count);
    }
    normalize(&mut ranges);
    ranges
}

fn is_marker_line(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.trim() == *marker)
}

/// 围栏代码块：行首缩进不超过 3 个空格、连续 3 个以上的反引号或波浪线，
/// 返回 `(字符, 长度)`。
fn fence_marker(line: &str) -> Option<(u8, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = *trimmed.as_bytes().first()?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let len = trimmed.bytes().take_while(|&byte| byte == marker).count();
    (len >= 3).then_some((marker, len))
}

/// 围栏之后的部分（info string，或闭合围栏后面的内容）。
fn trailing_of(line: &str, marker: u8) -> &str {
    let trimmed = line.trim_start_matches(' ');
    let end = trimmed
        .bytes()
        .position(|byte| byte != marker)
        .unwrap_or(trimmed.len());
    &trimmed[end..]
}

/// 词法可折叠区间：跨行的括号块（`skip` 里的字符串/注释不算括号），以及
/// `skip` 里跨行的注释块。`skip` 须按起点排序。
pub fn bracket_ranges(
    buf: &Buffer,
    text: &str,
    skip: &[(usize, usize)],
    pairs: &[(u8, u8)],
) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    // (期望的闭合括号, 起始行)
    let mut stack: Vec<(u8, usize)> = Vec::new();
    let mut next_skip = 0;
    let mut index = 0;
    while index < bytes.len() {
        if let Some((from, to)) = skip.get(next_skip) {
            if *to <= index {
                next_skip += 1;
                continue;
            }
            if *from <= index {
                ranges.push((buf.line_of_byte(*from), buf.line_of_byte(to.saturating_sub(1))));
                index = *to;
                continue;
            }
        }
        let byte = bytes[index];
        if let Some((_, close)) = pairs.iter().find(|(open, _)| *open == byte) {
            stack.push((*close, buf.line_of_byte(index)));
        } else if pairs.iter().any(|(_, close)| *close == byte) {
            let end = buf.line_of_byte(index);
            // 弹到与之配对的开括号；中间失配的开括号丢弃
            while let Some((expected, start)) = stack.pop() {
                if expected == byte {
                    ranges.push((start, end));
                    break;
                }
            }
        }
        index += 1;
    }
    normalize(&mut ranges);
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIRS: &[(u8, u8)] = &[(b'(', b')'), (b'[', b']'), (b'{', b'}')];

    // 嵌套与交叠的折叠区不能重复扣行。
    #[test]
    fn hidden_lines_merge_nested_folds() {
        // 106 行、两层嵌套：真实可见 102 行
        let folds = vec![(0, 5), (2, 5)];
        assert_eq!(hidden_before(&folds, 10), 4);
        assert_eq!(visible_count(&folds, 106), 102);
        // 部分交叠
        assert_eq!(visible_count(&[(0, 10), (8, 20)], 30), 11);
        // 单个折叠区与原行为一致
        let folds = vec![(2, 6)];
        assert_eq!(hidden_before(&folds, 0), 0);
        assert_eq!(hidden_before(&folds, 2), 0);
        assert_eq!(hidden_before(&folds, 4), 1);
        assert_eq!(hidden_before(&folds, 6), 3);
        assert_eq!(visible_count(&folds, 10), 7);
        assert_eq!(fold_containing(&folds, 2), None);
        assert_eq!(fold_containing(&folds, 3), Some((2, 6)));
        assert_eq!(line_at_visible(&folds, 2, 10), 2);
        assert_eq!(line_at_visible(&folds, 3, 10), 6);
    }

    #[test]
    fn normalize_drops_collapsed_and_keeps_longest_per_line() {
        let mut ranges = vec![(9, 10), (0, 3), (0, 10), (2, 5), (0, 10)];
        normalize(&mut ranges);
        assert_eq!(ranges, vec![(0, 10), (2, 5)]);
    }

    #[test]
    fn outermost_skips_contained_ranges() {
        let ranges = vec![(0, 10), (2, 5), (10, 12), (11, 20)];
        // (10, 12) 与 (11, 20) 交叠但不包含，都算最外层
        assert_eq!(outermost(&ranges), vec![(0, 10), (10, 12), (11, 20)]);
    }

    #[test]
    fn reanchor_follows_new_ranges() {
        let mut folds = vec![(0, 9), (3, 9), (8, 12)];
        reanchor(&mut folds, &[(0, 10), (3, 7)]);
        // 起始行仍可折叠的跟随新闭合行；(8, 12) 的起始行不再可折叠，展开
        assert_eq!(folds, vec![(0, 10), (3, 7)]);
    }

    #[test]
    fn remap_shifts_folds_below_the_edit() {
        let edit = |first: usize, last: isize, delta: isize| FoldEdit { first, last, delta };
        // 折叠区上方多了一行
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(1, 1, 1)]);
        assert_eq!(folds, vec![(4, 9)]);
        // 首行行首插入两行：首行整体下移
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(3, 2, 2)]);
        assert_eq!(folds, vec![(5, 10)]);
        // 首行行尾回车：新行落在折叠区内，闭合行下移
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(3, 3, 1)]);
        assert_eq!(folds, vec![(3, 9)]);
        // 闭合行行首回车：闭合行下移
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(8, 7, 1)]);
        assert_eq!(folds, vec![(3, 9)]);
        // 删掉首行整行：行号不变，起始行是否还可折叠交给 reanchor
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(3, 3, -1)]);
        assert_eq!(folds, vec![(3, 7)]);
        // 被编辑压扁的折叠区丢弃
        let mut folds = vec![(3, 5)];
        remap(&mut folds, &[edit(3, 3, -1)]);
        assert!(folds.is_empty());
        // 文首插入
        let mut folds = vec![(3, 8)];
        remap(&mut folds, &[edit(0, -1, 2)]);
        assert_eq!(folds, vec![(5, 10)]);
    }

    #[test]
    fn fold_edit_measures_lines_like_the_buffer() {
        let buf = Buffer::new("a\n# h\nx\r\ny\n");
        // 行尾回车：触及该行，其后下移一行
        assert_eq!(
            FoldEdit::between(&buf, (1, 1), "\n"),
            FoldEdit { first: 0, last: 0, delta: 1 }
        );
        // 行首插入：不触及该行
        assert_eq!(
            FoldEdit::between(&buf, (2, 2), "q\n"),
            FoldEdit { first: 1, last: 0, delta: 1 }
        );
        assert_eq!(
            FoldEdit::between(&buf, (0, 0), "\n"),
            FoldEdit { first: 0, last: -1, delta: 1 }
        );
        // 删除整行（含 CRLF）：编辑结束在下一行行首，不触及下一行
        assert_eq!(
            FoldEdit::between(&buf, (2, 6), ""),
            FoldEdit { first: 1, last: 1, delta: -1 }
        );
        // 同一行的替换不改变行数
        assert_eq!(
            FoldEdit::between(&buf, (4, 5), "zz"),
            FoldEdit { first: 1, last: 1, delta: 0 }
        );
        assert_eq!(line_breaks("a\r\nb\rc\nd"), 3);
    }

    #[test]
    fn markdown_headings_fold_to_next_same_or_higher_level() {
        let buf = Buffer::new("# A\na\n## B\nb\n## C\nc\n");
        // 文末换行会多出一个空行，标题区间到文末为止（与原实现一致）
        assert_eq!(markdown_ranges(&buf), vec![(0, 7), (2, 4), (4, 7)]);
    }

    #[test]
    fn markdown_fences_fold_and_hide_headings_inside() {
        let buf = Buffer::new("# T\n```sh\n# not heading\nls\n```\ntext\n");
        assert_eq!(markdown_ranges(&buf), vec![(0, 7), (1, 4)]);
        // 未闭合的围栏折到文末；`~~~` 不能闭合 ``` 围栏
        let buf = Buffer::new("a\n```\n~~~\nb\nc\n");
        assert_eq!(markdown_ranges(&buf), vec![(1, 6)]);
    }

    #[test]
    fn markdown_front_matter_folds() {
        let buf = Buffer::new("---\ntitle: x\n# not heading\n---\n# H\nbody\n");
        assert_eq!(markdown_ranges(&buf), vec![(0, 3), (4, 7)]);
        // 只有首行 `---`、没有闭合：不是文件头
        let buf = Buffer::new("---\n# a\nb\n");
        assert_eq!(markdown_ranges(&buf), vec![(1, 4)]);
    }

    #[test]
    fn bracket_ranges_skip_strings_and_keep_closing_line() {
        let text = concat!(
            "fn a() {\n",
            "  let s = \"}\";\n",
            "  if x { // }\n",
            "    y();\n",
            "  }\n",
            "}\n",
            "/* doc\n",
            "   block */\n",
            "let z = [\n",
            "  1,\n",
            "];\n",
            "fn b() { x() }\n",
        );
        let span = |needle: &str, len: usize| {
            let at = text.find(needle).unwrap();
            (at, at + len)
        };
        let skip = vec![span("\"}\"", 3), span("// }", 4), span("/*", text.find("*/").unwrap() + 2 - text.find("/*").unwrap())];
        let buf = Buffer::new(text);
        assert_eq!(bracket_ranges(&buf, text, &skip, PAIRS), vec![(0, 5), (2, 4), (8, 10)]);
        // 不跳过字符串与注释：`"}"` 提前闭合外层块，`// }` 提前闭合内层块
        assert_eq!(bracket_ranges(&buf, text, &[], PAIRS), vec![(8, 10)]);
    }

    #[test]
    fn bracket_ranges_tolerate_mismatched_brackets() {
        // 没有配对的括号不产生区间
        let text = "x = (\n  1,\n]\n";
        let buf = Buffer::new(text);
        assert_eq!(bracket_ranges(&buf, text, &[], PAIRS), Vec::<(usize, usize)>::new());
        // 闭合括号弹掉中间失配的开括号
        let text = "{\n(\n}\n";
        let buf = Buffer::new(text);
        assert_eq!(bracket_ranges(&buf, text, &[], PAIRS), vec![(0, 2)]);
    }
}
