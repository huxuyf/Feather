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
}
