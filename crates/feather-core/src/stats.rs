//! 文本统计：字符数与行数。
//!
//! `Buffer` 在每次 `insert`/`remove` 时增量维护统计（`Buffer::stats`，O(1) 读取）；
//! 本文件的 `text_stats` 作为全量扫描的参考实现，用于交叉校验与初始化。
//!
//! 词数与选区统计由插件实现（`plugins/word-count.js`），内核只保留
//! 状态栏右侧的字符数与行数。

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStats {
    pub chars: usize,
    pub lines: usize,
}

pub fn text_stats(text: &str) -> TextStats {
    let mut chars = 0usize;
    let mut lines = 1usize;
    for ch in text.chars() {
        chars += 1;
        if ch == '\n' {
            lines += 1;
        }
    }
    TextStats { chars, lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_chars_and_lines() {
        let s = text_stats("Hello world, it's 2026.\n");
        assert_eq!(s.chars, 24);
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn counts_cjk_by_char() {
        // 每个汉字算一个字符（不是 UTF-8 字节数）。
        let s = text_stats("这是中文。\n第二行");
        assert_eq!(s.chars, 9);
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn empty_text_is_one_line() {
        let s = text_stats("");
        assert_eq!(s, TextStats { chars: 0, lines: 1 });
    }
}
