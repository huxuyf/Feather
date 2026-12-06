//! 软换行的断点选择：CJK 字间断行机会与避头尾（纯函数，便于单测）。
//!
//! 编辑器里的折行分两步：先按宽度贪心求出本段最多能容纳多少字符（`fit`），
//! 再由本模块在这段可容纳区间里挑一个更合适的断点——有空白优先断在空白处，
//! 没有空白时中文允许逐字断行，但行首/行尾不能是句读等标点。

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
}
