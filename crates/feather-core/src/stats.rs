//! 文本统计：字符数、词数与行数。
//!
//! 中文字符按「一个字计一个词」处理，与常见写作统计一致；
//! 英文/数字按连续串计词。

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStats {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
}

pub fn text_stats(text: &str) -> TextStats {
    let mut chars = 0usize;
    let mut words = 0usize;
    let mut lines = 1usize;
    let mut in_word = false;
    for ch in text.chars() {
        chars += 1;
        if ch == '\n' {
            lines += 1;
        }
        if ch.is_whitespace() {
            in_word = false;
        } else if is_cjk(ch) {
            words += 1;
            in_word = false;
        } else if ch.is_alphanumeric() || ch == '_' {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    TextStats { chars, words, lines }
}

/// 仅统计字符数（状态栏选区信息使用）。
pub fn char_count(text: &str) -> usize {
    text.chars().count()
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32,
        0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xF900..=0xFAFF
        | 0x3040..=0x30FF
        | 0xAC00..=0xD7AF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_latin_words() {
        let s = text_stats("Hello world, it's 2026.\n");
        assert_eq!(s.chars, 24);
        assert_eq!(s.words, 5);
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn counts_cjk_by_character() {
        let s = text_stats("这是中文。\n第二行");
        assert_eq!(s.words, 7);
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn empty_text_is_one_line() {
        let s = text_stats("");
        assert_eq!(s, TextStats { chars: 0, words: 0, lines: 1 });
    }
}
