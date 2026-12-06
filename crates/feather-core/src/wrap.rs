//! 软换行的断点选择与滚动位置换算（纯函数，便于单测）。
//!
//! 编辑器里的折行分两步：先按宽度贪心求出本段最多能容纳多少字符（`fit`），
//! 再由本模块在这段可容纳区间里挑一个更合适的断点——有空白优先断在空白处，
//! 没有空白时中文允许逐字断行，但行首/行尾不能是句读等标点。
//!
//! 折行后一行可能占多个绘制行，视口位置因此不能只按行号计：`line_at_offset`
//! 与 `offset_of_line` 在「内容像素偏移」与「起始行 + 行内偏移」之间换算，
//! 折叠隐藏的行按绘制口径跳过。

use crate::fold::fold_containing;

/// 是否 CJK/东亚宽字符（含假名、全角形式）：这些字符之间允许断行。
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x303F      // CJK 部首扩展、表意文字描述符、CJK 符号与标点
        | 0x3040..=0x30FF    // 平假名、片假名
        | 0x3100..=0x312F    // 注音符号
        | 0x3190..=0x31FF    // 汉字结构、片假名扩展
        | 0x3400..=0x4DBF    // CJK 扩展 A
        | 0x4E00..=0x9FFF    // CJK 统一表意文字
        | 0xF900..=0xFAFF    // CJK 兼容表意文字
        | 0xFE30..=0xFE4F    // CJK 兼容形式
        | 0xFF00..=0xFFEF    // 全角 ASCII、全角标点
        | 0x20000..=0x2FFFF  // CJK 扩展 B 及以后
    )
}

/// 行首禁则：句读、收尾括号、收尾引号等不能出现在行首（避头）。
const NO_LINE_START: &str =
    "。，、；：？！）〕〉》」』】｝］．：；！？·…‥—～／％＃＆＊＋－＝＼｜＠”’";

/// 行尾禁则：开括号、开引号等不能留在行尾（避尾）。
const NO_LINE_END: &str = "（〔〈《「『【｛［“‘";

fn forbidden_at_line_start(c: char) -> bool {
    NO_LINE_START.contains(c)
}

fn forbidden_at_line_end(c: char) -> bool {
    NO_LINE_END.contains(c)
}

/// 能否在 `prev` 与 `next` 之间断行（`next` 为下一行首字符）。
pub fn can_break_between(prev: char, next: char) -> bool {
    let prev_ws = prev == ' ' || prev == '\t';
    if prev_ws {
        // 断在空白之后、非空白之前：行尾保留空格，下一行不以空白开头。
        return !(next == ' ' || next == '\t') && !forbidden_at_line_start(next);
    }
    let next_ws = next == ' ' || next == '\t';
    if next_ws || !(is_cjk(prev) || is_cjk(next)) {
        return false;
    }
    !forbidden_at_line_start(next) && !forbidden_at_line_end(prev)
}

/// 在 `start..fit` 内为一段选断点，返回下一段的起始字符下标（`start < ret <= fit`）。
///
/// 从 `fit` 往左找最近的断行机会；找不到时退回 `fit`，即在字符之间硬断
/// （超长英文单词、URL 等仍然整体保留，不会为了凑满宽度拆开）。
pub fn choose_break(chars: &[char], start: usize, fit: usize) -> usize {
    if fit >= chars.len() || start >= fit {
        return fit;
    }
    for i in (start + 1..=fit).rev() {
        if can_break_between(chars[i - 1], chars[i]) {
            return i;
        }
    }
    fit
}

// ---------------------------------------------------------------------------
// 滚动位置换算（内容像素偏移 ⇄ 起始行 + 行内偏移）
// ---------------------------------------------------------------------------

/// 起始行与其顶端在内容坐标系中的像素偏移 `(line, off)`，使视口顶端落在
/// `target` 像素处。`height_of(line)` 给出该行折行后的块高（多行高度）；折叠
/// 隐藏的行与绘制、内容高度同口径地跳过。
///
/// `target` 必须已钳制到 `[0, 内容总高 + 顶部留白 - 视口高]`：越界时退回最后
/// 一个可见行（调用方钳制后只可能出现在空文档上）。
pub fn line_at_offset(
    line_count: usize,
    folds: &[(usize, usize)],
    target: f32,
    mut height_of: impl FnMut(usize) -> f32,
) -> (usize, f32) {
    let mut acc = 0.0f32;
    let mut last_visible = 0usize;
    let mut line = 0usize;
    while line < line_count {
        if let Some((_, end)) = fold_containing(folds, line) {
            line = end;
            continue;
        }
        last_visible = line;
        let block = height_of(line);
        if acc + block > target {
            return (line, (target - acc).max(0.0));
        }
        acc += block;
        line += 1;
    }
    (last_visible, 0.0)
}

/// 第 `line` 行顶端在内容坐标系中的像素偏移（其之前所有可见行的块高之和）。
pub fn offset_of_line(
    line_count: usize,
    folds: &[(usize, usize)],
    line: usize,
    mut height_of: impl FnMut(usize) -> f32,
) -> f32 {
    let mut acc = 0.0f32;
    let mut cursor = 0usize;
    while cursor < line && cursor < line_count {
        if let Some((_, end)) = fold_containing(folds, cursor) {
            cursor = end;
            continue;
        }
        acc += height_of(cursor);
        cursor += 1;
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn cjk_ranges() {
        for c in ['中', 'あ', 'ア', '，', '（', 'Ａ'] {
            assert!(is_cjk(c), "{c} 应视为 CJK");
        }
        for c in ['a', 'Z', '0', '.', ')', ' ', 'é'] {
            assert!(!is_cjk(c), "{c} 不应视为 CJK");
        }
    }

    #[test]
    fn breaks_after_whitespace() {
        let c = chars("hello world foo");
        // fit 落在 "foo" 中间：断在 "world" 之后，而不是拆开 foo。
        assert_eq!(choose_break(&c, 0, 14), 12);
    }

    #[test]
    fn does_not_split_ascii_word() {
        let c = chars("abcdefghij");
        // 没有断行机会：硬断在 fit。
        assert_eq!(choose_break(&c, 0, 4), 4);
    }

    #[test]
    fn long_cjk_run_breaks_at_margin_not_at_far_space() {
        // 回归：这句里 "Shift + " 之后是一整段无空格中文，旧逻辑会把断点
        // 一路回退到该空格（约半行），导致右侧大半空白。
        let c = chars(
            "入空行：Ctrl + Enter（在下方插入空行，菜单项：插入空行↓） / Ctrl + Shift + \
             Enter（在上方插入，菜单项：插入空行↑）。注意，光标可以在当前行的任意位置",
        );
        let fit = 89;
        assert_eq!(choose_break(&c, 0, fit), 89);
    }

    #[test]
    fn punctuation_never_starts_a_line() {
        let c = chars("中文中文，中文");
        // fit = 4 时本可断在 "，" 之前，但 "，" 不能作行首，所以再往前退一个字。
        assert_eq!(choose_break(&c, 0, 4), 3);
    }

    #[test]
    fn opening_bracket_never_ends_a_line() {
        let c = chars("中文（中文");
        // fit = 3 时开括号会留在行尾（行尾禁则），因此退到 "（" 之前断，
        // 让 "（中文" 整体落到下一行开头。
        assert_eq!(choose_break(&c, 0, 3), 2);
    }

    #[test]
    fn empty_and_single_char_segments() {
        let c = chars("中文");
        assert_eq!(choose_break(&c, 0, 2), 2);
        assert_eq!(choose_break(&c, 1, 1), 1);
    }

    #[test]
    fn scroll_offset_roundtrips_with_uniform_blocks() {
        // 12 行、每行块高 20px → 内容高 240px。
        let h = |_line: usize| 20.0;
        // 内容比视口矮：上限为 0，起始行必须是首行（末行不能被顶到视口顶端）。
        assert_eq!(line_at_offset(12, &[], 0.0, h), (0, 0.0));
        assert_eq!(offset_of_line(12, &[], 0, h), 0.0);
        // 视口顶端落在第 6 行块中部（内容偏移 110 = 5 × 20 + 10）。
        assert_eq!(line_at_offset(12, &[], 110.0, h), (5, 10.0));
        assert_eq!(offset_of_line(12, &[], 5, h), 100.0);
        // 滚到底：上限 = 8 + 240 - 200 = 48，内容底端正好对齐视口底端。
        assert_eq!(line_at_offset(12, &[], 48.0, h), (2, 8.0));
        // 起点落在行首时行内偏移为 0。
        assert_eq!(line_at_offset(12, &[], 40.0, h), (2, 0.0));
    }

    #[test]
    fn scroll_offset_skips_folded_hidden_lines() {
        // 折叠 (2, 6) 隐藏 3、4、5 行；可见行为 0,1,2,6,7,...，每行 20px。
        let folds = vec![(2, 6)];
        let h = |_line: usize| 20.0;
        // 偏移 60 正好是第 2 行块末尾：落到下一个可见行（折叠区之后的第 6 行）行首。
        assert_eq!(line_at_offset(10, &folds, 60.0, h), (6, 0.0));
        assert_eq!(offset_of_line(10, &folds, 6, h), 60.0);
        // 折叠区内的偏移同样按可见行累加，不会把隐藏行算进高度。
        assert_eq!(line_at_offset(10, &folds, 45.0, h), (2, 5.0));
        assert_eq!(line_at_offset(10, &folds, 0.0, h), (0, 0.0));
        // 隐藏行作为起始行没有意义：换算结果永远是可见行。
        let top = line_at_offset(10, &folds, 80.0, h).0;
        assert_eq!(fold_containing(&folds, top), None);
    }

    #[test]
    fn scroll_offset_handles_empty_and_short_documents() {
        // 空文档：块高为 0，只有首行。
        let h = |_line: usize| 0.0;
        assert_eq!(line_at_offset(1, &[], 0.0, h), (0, 0.0));
        assert_eq!(offset_of_line(1, &[], 0, h), 0.0);
        // 单行折成 3 个绘制行：行内偏移可以落在中间那个绘制行上。
        let h = |_line: usize| 60.0;
        let (line, off) = line_at_offset(1, &[], 40.0, h);
        assert_eq!(line, 0);
        assert_eq!(off, 40.0);
    }
}
