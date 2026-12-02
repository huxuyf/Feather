//! 命令面板模糊匹配评分（FE-1）。
//!
//! 规则：查询与候选均小写化后按序子序列匹配；三档基础分（完全前缀 >
//! 词首命中 > 普通子序列），再叠加连续命中段/词首字符加分与间隔惩罚。
//! 调用方对同分项保持原顺序即可实现「同分沿用最近使用次序」。

/// 计算模糊匹配得分；`None` 表示查询字符无法按序全部命中。
///
/// 分值只用于同一次查询内排序，不保证跨版本稳定。
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let query: Vec<char> = query.chars().flat_map(|c| c.to_lowercase()).collect();
    if query.is_empty() {
        return Some(0);
    }
    let candidate: Vec<char> = candidate
        .chars()
        .flat_map(|c| c.to_lowercase())
        .collect();
    if candidate.is_empty() {
        return None;
    }

    let mut positions = Vec::with_capacity(query.len());
    let mut cursor = 0usize;
    for &needle in &query {
        while cursor < candidate.len() && candidate[cursor] != needle {
            cursor += 1;
        }
        if cursor >= candidate.len() {
            return None;
        }
        positions.push(cursor);
        cursor += 1;
    }

    let prefix = positions.len() <= candidate.len()
        && positions
            .iter()
            .enumerate()
            .all(|(index, pos)| *pos == index);

    // 三档基础分，确保档位之间不会被加分项跨越。
    let mut score = if prefix {
        10_000
    } else if is_word_start(&candidate, positions[0]) {
        6_000
    } else {
        1_000
    };

    // 查询首字符命中候选首字符。
    if positions[0] == 0 {
        score += 400;
    }
    // 连续命中段。
    let mut runs = 0;
    for pair in positions.windows(2) {
        if pair[1] == pair[0] + 1 {
            runs += 1;
        }
    }
    score += runs * 30;
    // 命中位置处于词首。
    for (index, &pos) in positions.iter().enumerate() {
        if is_word_start(&candidate, pos) {
            score += if index == 0 { 160 } else { 80 };
        }
    }
    // 命中区间越紧凑越好。
    let span = positions.last().copied().unwrap_or(0) - positions[0] + 1;
    score -= (span.saturating_sub(positions.len())) as i32;
    Some(score)
}

fn is_word_start(chars: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    matches!(chars[index - 1], '-' | '_' | '.' | '/' | ' ' | '\\' | ':')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_beats_word_start_beats_subsequence() {
        let prefix = fuzzy_score("sor", "sort-lines").unwrap();
        let word_start = fuzzy_score("lin", "sort-lines").unwrap();
        let plain = fuzzy_score("rtl", "sort-lines").unwrap();
        assert!(prefix > word_start, "{prefix} <= {word_start}");
        assert!(word_start > plain, "{word_start} <= {plain}");
    }

    #[test]
    fn case_insensitive_subsequence() {
        assert!(fuzzy_score("STX", "选中行排序").is_none());
        assert!(fuzzy_score("sor", "Sort Lines").is_some());
        assert!(fuzzy_score("zzz", "sort-lines").is_none());
    }

    #[test]
    fn contiguous_beats_scattered() {
        let contiguous = fuzzy_score("line", "sort-lines").unwrap();
        let scattered = fuzzy_score("ln", "sort-lines").unwrap();
        assert!(contiguous > scattered);
    }

    #[test]
    fn empty_query_matches() {
        assert_eq!(fuzzy_score("", "anything"), Some(0));
        assert!(fuzzy_score("a", "").is_none());
    }

    #[test]
    fn word_start_detection() {
        let chars: Vec<char> = "a-b_c.d/e f".chars().collect();
        for (index, ch) in chars.iter().enumerate() {
            if matches!(ch, 'b' | 'c' | 'd' | 'e' | 'f') {
                assert!(is_word_start(&chars, index), "{ch} @ {index}");
            }
        }
        assert!(!is_word_start(&chars, 1));
    }
}
