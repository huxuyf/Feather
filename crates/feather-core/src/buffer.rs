use ropey::Rope;

use crate::stats::{text_stats, TextStats};

/// 小于该阈值时使用 `String` 直编，避免 Rope 的 chunk 头开销。
pub const SMALL_THRESHOLD: usize = 64 * 1024;

enum Storage {
    Small(String),
    Large(Rope),
}

/// 文本缓冲：≥64KB 走 Rope，<64KB 走 String。
///
/// 内部统一使用 **UTF-8 字节偏移** 作为位置单位。
/// 行索引按 `\n`、`\r\n`、`\r` 三种换行符切分（换行符原样保留在行尾）。
pub struct Buffer {
    storage: Storage,
    line_starts: Vec<u32>,
    /// 全文字符数（含换行符），编辑时增量维护，状态栏 O(1) 读取。
    chars: usize,
    /// 全文 `\n` 个数；行数 = newlines + 1（与 `text_stats` 语义一致）。
    newlines: usize,
    generation: u64,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let storage = if text.len() < SMALL_THRESHOLD {
            Storage::Small(text.to_owned())
        } else {
            Storage::Large(Rope::from_str(text))
        };
        let line_starts = compute_line_starts(text);
        let stats = text_stats(text);
        Self {
            storage,
            line_starts,
            chars: stats.chars,
            newlines: stats.lines - 1,
            generation: 1,
        }
    }

    /// 全文统计（O(1)，随 insert/remove 增量维护）。
    pub fn stats(&self) -> TextStats {
        TextStats {
            chars: self.chars,
            lines: self.newlines + 1,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn len(&self) -> usize {
        match &self.storage {
            Storage::Small(s) => s.len(),
            Storage::Large(r) => r.len_bytes(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_rope(&self) -> bool {
        matches!(self.storage, Storage::Large(_))
    }

    /// 完整文本快照（供后台解析/插件读取）。
    pub fn text(&self) -> String {
        match &self.storage {
            Storage::Small(s) => s.clone(),
            Storage::Large(r) => r.to_string(),
        }
    }

    /// 零拷贝借用：仅小文件路径可用。
    pub fn as_str(&self) -> Option<&str> {
        match &self.storage {
            Storage::Small(s) => Some(s),
            Storage::Large(_) => None,
        }
    }

    fn rebuild_index(&mut self) {
        let text = match &self.storage {
            Storage::Small(s) => compute_line_starts(s),
            Storage::Large(r) => compute_rope_line_starts(r),
        };
        self.line_starts = text;
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len().max(1)
    }

    pub fn line_start(&self, line: usize) -> usize {
        let line = line.min(self.line_starts.len().saturating_sub(1));
        self.line_starts.get(line).copied().unwrap_or(0) as usize
    }

    /// 行尾（含换行符）的字节偏移。
    pub fn line_end(&self, line: usize) -> usize {
        if line + 1 < self.line_starts.len() {
            self.line_starts[line + 1] as usize
        } else {
            self.len()
        }
    }

    /// 行内容的结束位置（不含换行符）。
    pub fn line_content_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let end = self.line_end(line);
        if end <= start {
            return start;
        }
        let bytes = self.byte_slice(start, end);
        let b = bytes.as_bytes();
        let mut e = b.len();
        if e > 0 && b[e - 1] == b'\n' {
            e -= 1;
            if e > 0 && b[e - 1] == b'\r' {
                e -= 1;
            }
        } else if e > 0 && b[e - 1] == b'\r' {
            e -= 1;
        }
        start + e
    }

    pub fn line_len_bytes(&self, line: usize) -> usize {
        self.line_content_end(line).saturating_sub(self.line_start(line))
    }

    pub fn line_string(&self, line: usize) -> String {
        let s = self.line_start(line);
        let e = self.line_content_end(line);
        self.byte_slice(s, e)
    }

    /// 字节区间切片（自动按 char 边界对齐）。
    pub fn byte_slice(&self, start: usize, end: usize) -> String {
        let start = self.floor_char_boundary(start);
        let end = self.floor_char_boundary(end).max(start);
        match &self.storage {
            Storage::Small(s) => s.get(start..end).unwrap_or("").to_string(),
            Storage::Large(r) => {
                let a = r.byte_to_char(start.min(r.len_bytes()));
                let b = r.byte_to_char(end.min(r.len_bytes()));
                r.slice(a..b.max(a)).to_string()
            }
        }
    }

    pub fn floor_char_boundary(&self, mut offset: usize) -> usize {
        offset = offset.min(self.len());
        while offset > 0 && !self.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    pub fn ceil_char_boundary(&self, mut offset: usize) -> usize {
        offset = offset.min(self.len());
        while offset < self.len() && !self.is_char_boundary(offset) {
            offset += 1;
        }
        offset
    }

    pub fn is_char_boundary(&self, offset: usize) -> bool {
        if offset == 0 || offset >= self.len() {
            return true;
        }
        match &self.storage {
            Storage::Small(s) => s.is_char_boundary(offset),
            Storage::Large(r) => {
                let c = r.byte_to_char(offset);
                r.try_byte_to_char(offset).map(|x| x == c).unwrap_or(false)
                    && r.char_to_byte(c) == offset
            }
        }
    }

    /// 字节偏移 → 行号。
    pub fn line_of_byte(&self, offset: usize) -> usize {
        let offset = offset.min(self.len()) as u32;
        match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        }
    }

    /// 字节偏移 → (行号, 行内字节列)。
    pub fn line_col(&self, offset: usize) -> (usize, usize) {
        let line = self.line_of_byte(offset);
        (line, offset.saturating_sub(self.line_start(line)))
    }

    /// (行号, 行内字节列) → 字节偏移。
    pub fn byte_of_line_col(&self, line: usize, col: usize) -> usize {
        let line = line.min(self.line_count().saturating_sub(1));
        let start = self.line_start(line);
        let max = self.line_content_end(line);
        self.floor_char_boundary((start + col).min(max))
    }

    /// 行内字节列 → UTF-16 码元列（DirectWrite 单位）。
    pub fn utf16_col(&self, line: usize, byte_col: usize) -> u32 {
        let start = self.line_start(line);
        let end = self.line_content_end(line);
        let target = (start + byte_col).min(end);
        let s = self.byte_slice(start, target);
        s.encode_utf16().count() as u32
    }

    /// UTF-16 码元列 → 行内字节列。
    pub fn byte_col_from_utf16(&self, line: usize, utf16_col: u32) -> usize {
        let start = self.line_start(line);
        let end = self.line_content_end(line);
        let s = self.byte_slice(start, end);
        let mut units = 0u32;
        let mut bytes = 0usize;
        for ch in s.chars() {
            if units >= utf16_col {
                break;
            }
            units += ch.len_utf16() as u32;
            bytes += ch.len_utf8();
        }
        bytes.min(end - start)
    }

    /// 行内 UTF-16 列 → 全局字节偏移。
    pub fn byte_of_utf16_col(&self, line: usize, utf16_col: u32) -> usize {
        let bc = self.byte_col_from_utf16(line, utf16_col);
        self.line_start(line) + bc
    }

    /// 偏移是否落在 CRLF 的 `\r` 与 `\n` 之间——换行符内部的“缝隙”，既不是
    /// 上一行行尾也不是下一行行首，不能作为光标位置或插入点。
    pub fn inside_crlf(&self, offset: usize) -> bool {
        offset > 0 && offset < self.len() && self.byte_slice(offset - 1, offset + 1) == "\r\n"
    }

    /// 把换行符缝隙里的偏移吸附到换行符两侧：`forward` 取 `\n` 之后（下一行
    /// 行首），否则取 `\r` 之前（上一行行内容末尾）。其余偏移原样返回。
    pub fn snap_out_of_crlf(&self, offset: usize, forward: bool) -> usize {
        if self.inside_crlf(offset) {
            if forward {
                offset + 1
            } else {
                offset - 1
            }
        } else {
            offset
        }
    }

    pub fn insert(&mut self, at: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        let at = self.floor_char_boundary(at);
        self.chars += text.chars().count();
        self.newlines += text.bytes().filter(|&b| b == b'\n').count();
        match &mut self.storage {
            Storage::Small(s) => s.insert_str(at, text),
            Storage::Large(r) => {
                let idx = r.byte_to_char(at);
                r.insert(idx, text);
            }
        }
        self.generation = self.generation.wrapping_add(1);
        if matches!(self.storage, Storage::Small(_)) && self.len() >= SMALL_THRESHOLD {
            let text = self.text();
            self.storage = Storage::Large(Rope::from_str(&text));
        }
        self.rebuild_index();
    }

    pub fn remove(&mut self, range: std::ops::Range<usize>) -> String {
        let start = self.floor_char_boundary(range.start.min(self.len()));
        let end = self.ceil_char_boundary(range.end.min(self.len())).max(start);
        if start == end {
            return String::new();
        }
        let removed = self.byte_slice(start, end);
        self.chars -= removed.chars().count();
        self.newlines -= removed.bytes().filter(|&b| b == b'\n').count();
        match &mut self.storage {
            Storage::Small(s) => {
                s.replace_range(start..end, "");
            }
            Storage::Large(r) => {
                let a = r.byte_to_char(start);
                let b = r.byte_to_char(end);
                r.remove(a..b);
            }
        }
        self.generation = self.generation.wrapping_add(1);
        self.rebuild_index();
        removed
    }

    /// 在给定偏移处按行尾拆出缩进与行首空白信息，供自动缩进使用。
    pub fn leading_whitespace(&self, line: usize) -> String {
        let s = self.line_string(line);
        let ws: String = s
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        ws
    }
}

/// 扫描文本中的所有行起点（支持 CRLF/LF/CR）。
pub fn compute_line_starts(text: &str) -> Vec<u32> {
    let b = text.as_bytes();
    let mut starts = Vec::with_capacity(b.len() / 40 + 1);
    starts.push(0u32);
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                i += 1;
                starts.push(i as u32);
            }
            b'\r' => {
                if i + 1 < b.len() && b[i + 1] == b'\n' {
                    i += 2;
                } else {
                    i += 1;
                }
                starts.push(i as u32);
            }
            _ => i += 1,
        }
    }
    starts
}

fn compute_rope_line_starts(rope: &Rope) -> Vec<u32> {
    // ropey 只认 `\n`；CR-only 文件走小文件/扫描路径兜底。
    let mut starts = Vec::with_capacity(rope.len_lines());
    let mut acc = 0usize;
    for chunk in rope.chunks() {
        let bytes = chunk.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                starts.push((acc + i + 1) as u32);
            }
            i += 1;
        }
        acc += bytes.len();
    }
    if starts.is_empty() || *starts.last().unwrap() != 0 {
        starts.insert(0, 0);
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_index_crlf_lf_cr() {
        for text in ["a\nb\nc", "a\r\nb\r\nc", "a\rb\rc"] {
            let buf = Buffer::new(text);
            assert_eq!(buf.line_count(), 3, "{text:?}");
            assert_eq!(buf.line_string(0), "a");
            assert_eq!(buf.line_string(1), "b");
            assert_eq!(buf.line_string(2), "c");
        }
    }

    #[test]
    fn trailing_newline_creates_empty_line() {
        let buf = Buffer::new("a\n");
        assert_eq!(buf.line_count(), 2);
        assert_eq!(buf.line_string(1), "");
    }

    #[test]
    fn crlf_gap_is_not_a_caret_position() {
        // "ab\r\ncd"：偏移 3 落在 \r 与 \n 之间，按方向吸附到两侧。
        let buf = Buffer::new("ab\r\ncd");
        assert!(buf.inside_crlf(3));
        assert!(!buf.inside_crlf(2), "\\r 之前是行内容末尾");
        assert!(!buf.inside_crlf(4), "\\n 之后是下一行行首");
        assert_eq!(buf.snap_out_of_crlf(3, false), 2, "向前吸附到 \\r 之前");
        assert_eq!(buf.snap_out_of_crlf(3, true), 4, "向后吸附到 \\n 之后");
        assert_eq!(buf.snap_out_of_crlf(2, true), 2, "其余偏移原样返回");
        // LF / 单独 CR 换行没有缝隙位置。
        for text in ["ab\ncd", "ab\rcd"] {
            let buf = Buffer::new(text);
            for offset in 0..=buf.len() {
                assert!(!buf.inside_crlf(offset), "{text:?} @{offset}");
                assert_eq!(buf.snap_out_of_crlf(offset, true), offset);
            }
        }
        // 缓冲区首尾不会越界读取。
        let buf = Buffer::new("\r\n");
        assert!(!buf.inside_crlf(0));
        assert!(!buf.inside_crlf(buf.len()));
        assert!(buf.inside_crlf(1));
    }

    #[test]
    fn insert_and_remove_keep_index() {
        let mut buf = Buffer::new("hello\nworld");
        buf.insert(5, "\nnew");
        assert_eq!(buf.line_count(), 3);
        assert_eq!(buf.line_string(1), "new");
        let removed = buf.remove(5..9);
        assert_eq!(removed, "\nnew");
        assert_eq!(buf.line_count(), 2);
        assert_eq!(buf.text(), "hello\nworld");
    }

    #[test]
    fn utf16_columns() {
        let buf = Buffer::new("a中b😀c");
        assert_eq!(buf.utf16_col(0, 0), 0);
        assert_eq!(buf.utf16_col(0, 1), 1);
        assert_eq!(buf.utf16_col(0, 4), 2);
        assert_eq!(buf.utf16_col(0, 5), 3);
        assert_eq!(buf.utf16_col(0, 9), 5);
    }

    #[test]
    fn large_buffer_rope_path() {
        let text = "x".repeat(SMALL_THRESHOLD + 10);
        let mut buf = Buffer::new(&text);
        assert!(buf.is_rope());
        assert_eq!(buf.line_count(), 1);
        // 增量统计在 Rope 路径上同样成立。
        buf.insert(3, "中\n文");
        buf.remove(0..5);
        assert_eq!(buf.stats(), text_stats(&buf.text()));
    }

    #[test]
    fn incremental_stats_match_full_scan() {
        let mut buf = Buffer::new("alpha\nbeta\r\ngamma\n");
        assert_eq!(buf.stats(), text_stats(&buf.text()));
        // 插入、删除、再插回（模拟撤销/重做路径），每步都与全量扫描对账。
        buf.insert(5, "\n新行😀");
        assert_eq!(buf.stats(), text_stats(&buf.text()));
        buf.remove(6..14);
        assert_eq!(buf.stats(), text_stats(&buf.text()));
        buf.insert(6, "\r\nbeta2\r\n");
        assert_eq!(buf.stats(), text_stats(&buf.text()));
        buf.remove(0..buf.len());
        assert_eq!(buf.stats(), text_stats(""));
        buf.insert(0, "好");
        assert_eq!(buf.stats(), TextStats { chars: 1, lines: 1 });
    }
}
