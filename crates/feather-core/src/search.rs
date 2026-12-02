use regex::{Regex, RegexBuilder};

#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            whole_word: false,
            use_regex: false,
        }
    }
}

fn build(pattern: &str, opts: &SearchOptions) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    let body = if opts.use_regex {
        pattern.to_string()
    } else {
        regex::escape(pattern)
    };
    let body = if opts.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    RegexBuilder::new(&body)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()
        .ok()
}

/// 查找全部匹配，返回 (字节起点, 字节终点)。
pub fn search_all(
    haystack: &str,
    pattern: &str,
    opts: &SearchOptions,
    limit: usize,
) -> Vec<(usize, usize)> {
    let Some(re) = build(pattern, opts) else {
        return Vec::new();
    };
    re.find_iter(haystack)
        .take(limit)
        .map(|m| (m.start(), m.end()))
        .collect()
}

/// 从某个偏移向后（或向前）找下一个匹配，支持环绕。
pub fn find_next(
    haystack: &str,
    pattern: &str,
    opts: &SearchOptions,
    from: usize,
    backwards: bool,
) -> Option<(usize, usize)> {
    let matches = search_all(haystack, pattern, opts, usize::MAX / 2);
    if matches.is_empty() {
        return None;
    }
    if backwards {
        matches
            .iter()
            .rev()
            .find(|(s, _)| *s < from)
            .or_else(|| matches.last())
            .copied()
    } else {
        matches
            .iter()
            .find(|(s, _)| *s >= from)
            .or_else(|| matches.first())
            .copied()
    }
}

/// 全部替换，返回 (新全文, 替换次数)。
pub fn replace_all(
    haystack: &str,
    pattern: &str,
    replacement: &str,
    opts: &SearchOptions,
) -> (String, usize) {
    let Some(re) = build(pattern, opts) else {
        return (haystack.to_string(), 0);
    };
    let mut count = 0usize;
    let out = re.replace_all(haystack, |caps: &regex::Captures<'_>| {
        count += 1;
        // 字面替换时不解释 `$1` 之类的分组引用
        if opts.use_regex {
            let mut dst = String::new();
            caps.expand(replacement, &mut dst);
            dst
        } else {
            replacement.to_string()
        }
    });
    (out.into_owned(), count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_and_regex() {
        let hay = "Alpha beta alpha";
        let opts = SearchOptions::default();
        assert_eq!(search_all(hay, "alpha", &opts, 10).len(), 2);

        let opts = SearchOptions {
            use_regex: true,
            ..Default::default()
        };
        assert_eq!(search_all(hay, r"a\w+", &opts, 10).len(), 2);

        let opts = SearchOptions {
            whole_word: true,
            ..Default::default()
        };
        assert_eq!(search_all(hay, "alpha", &opts, 10).len(), 2);
    }

    #[test]
    fn replacement_dollar_safe() {
        let opts = SearchOptions::default();
        let (out, n) = replace_all("a.b.c", ".", "$", &opts);
        assert_eq!(out, "a$b$c");
        assert_eq!(n, 2);
    }
}
