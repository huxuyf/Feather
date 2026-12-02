//! 括号配对扫描（FE-2）：纯字节扫描，`skip` 预留字符串/注释区间。

/// 查找 `bytes[pos]` 的配对括号字节偏移。
///
/// * `pos` 必须是开/闭括号之一，否则返回 `None`。
/// * 开括号向右、闭括号向左扫描；同一对内按嵌套计数。
/// * `skip` 中的区间视为不存在（本期调用方恒传空）。
pub fn find_matching(
    bytes: &[u8],
    pos: usize,
    pairs: &[(u8, u8)],
    skip: &[(usize, usize)],
) -> Option<usize> {
    let current = *bytes.get(pos)?;
    let (open, close, _) = pairs
        .iter()
        .find_map(|(open, close)| {
            if *open == current {
                Some((*open, *close, true))
            } else if *close == current {
                Some((*open, *close, false))
            } else {
                None
            }
        })?;

    let forward = current == open;
    let mut depth = 1usize;
    let mut i = pos;
    loop {
        if forward {
            i += 1;
            if i >= bytes.len() {
                return None;
            }
        } else {
            if i == 0 {
                return None;
            }
            i -= 1;
        }
        if in_skip(skip, i) {
            // 跳到区间之外，避免逐字节判断。
            i = if forward {
                skip_end(skip, i)
            } else {
                skip_start(skip, i)
            };
            if forward && i >= bytes.len() {
                return None;
            }
            if !forward && i == 0 {
                // 继续检查字节 0 本身。
                if in_skip(skip, 0) {
                    return None;
                }
            }
        }
        let byte = bytes[i];
        if forward {
            if byte == open {
                depth += 1;
            } else if byte == close {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        } else if byte == close {
            depth += 1;
        } else if byte == open {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
}

fn in_skip(skip: &[(usize, usize)], index: usize) -> bool {
    skip.iter()
        .any(|(start, end)| index >= *start && index < *end)
}

fn skip_end(skip: &[(usize, usize)], index: usize) -> usize {
    skip.iter()
        .find(|(start, end)| index >= *start && index < *end)
        .map(|(_, end)| *end)
        .unwrap_or(index)
}

/// 反向扫描时跳过区间应回到区间起点之前。
fn skip_start(skip: &[(usize, usize)], index: usize) -> usize {
    skip.iter()
        .find(|(start, end)| index >= *start && index < *end)
        .map(|(start, _)| start.saturating_sub(1))
        .unwrap_or(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIRS: &[(u8, u8)] = &[(b'(', b')'), (b'[', b']'), (b'{', b'}')];

    #[test]
    fn matches_nested() {
        let text = b"((()))";
        assert_eq!(find_matching(text, 0, PAIRS, &[]), Some(5));
        assert_eq!(find_matching(text, 1, PAIRS, &[]), Some(4));
        assert_eq!(find_matching(text, 2, PAIRS, &[]), Some(3));
        assert_eq!(find_matching(text, 3, PAIRS, &[]), Some(2));
        assert_eq!(find_matching(text, 5, PAIRS, &[]), Some(0));
    }

    #[test]
    fn ignores_other_pairs() {
        let text = b"( [ { } ] )";
        assert_eq!(find_matching(text, 0, PAIRS, &[]), Some(10));
        assert_eq!(find_matching(text, 2, PAIRS, &[]), Some(8));
    }

    #[test]
    fn unmatched_returns_none() {
        assert_eq!(find_matching(b"(((", 0, PAIRS, &[]), None);
        assert_eq!(find_matching(b")))", 0, PAIRS, &[]), None);
        assert_eq!(find_matching(b")", 0, PAIRS, &[]), None);
        assert_eq!(find_matching(b"a", 0, PAIRS, &[]), None);
        assert_eq!(find_matching(b"", 0, PAIRS, &[]), None);
    }

    #[test]
    fn skip_regions_are_ignored() {
        let text = b"( \")\" )";
        // 若跳过字符串区间，引号内的 `)` 不参与计数。
        assert_eq!(find_matching(text, 0, PAIRS, &[(2, 5)]), Some(6));
        // 不跳过时会误配到引号内。
        assert_eq!(find_matching(text, 0, PAIRS, &[]), Some(3));
    }
}
