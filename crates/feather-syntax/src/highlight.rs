use std::sync::Arc;

use crate::language::{grammar_for, LangKind, LangSpec};
use tree_sitter::{InputEdit, Node, Parser, Point, Tree};

/// 语义样式。渲染层把它映射成主题颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Style {
    Plain = 0,
    Keyword = 1,
    StringLit = 2,
    Comment = 3,
    Number = 4,
    Type = 5,
    Function = 6,
    Property = 7,
    Constant = 8,
    Tag = 9,
    Attribute = 10,
    Operator = 11,
    Heading = 12,
    Link = 13,
    Emphasis = 14,
    CodeBlock = 15,
    Escape = 16,
}

impl Style {
    /// 语言配置 / 正则规则中的样式名 → 语义样式。
    pub fn from_name(name: &str) -> Style {
        match name.trim().to_ascii_lowercase().as_str() {
            "keyword" => Style::Keyword,
            "string" | "stringlit" | "string_lit" => Style::StringLit,
            "comment" => Style::Comment,
            "number" | "numeric" => Style::Number,
            "type" => Style::Type,
            "function" | "func" => Style::Function,
            "property" | "field" => Style::Property,
            "constant" | "const" => Style::Constant,
            "tag" => Style::Tag,
            "attribute" | "attr" => Style::Attribute,
            "operator" => Style::Operator,
            "heading" | "title" => Style::Heading,
            "link" => Style::Link,
            "emphasis" | "italic" => Style::Emphasis,
            "codeblock" | "code" => Style::CodeBlock,
            "escape" => Style::Escape,
            _ => Style::Plain,
        }
    }
}

/// 高亮区间（字节偏移）。
#[derive(Debug, Clone, Copy)]
pub struct HighlightSpan {
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

#[derive(Debug, Clone, Copy)]
pub struct EditInfo {
    pub start_byte: usize,
    pub old_end_byte: usize,
    pub new_end_byte: usize,
    pub start_point: Point,
    pub old_end_point: Point,
    pub new_end_point: Point,
}

/// 语法分析器与缓存树。一个标签页一个实例。
pub struct Syntax {
    pub spec: Arc<LangSpec>,
    parser: Option<Parser>,
    tree: Option<Tree>,
    pub last_parse_us: u128,
}

impl Syntax {
    pub fn new(spec: Arc<LangSpec>) -> Self {
        let mut parser = Parser::new();
        let mut ok = false;
        if let Some(name) = spec.grammar.as_deref() {
            if let Some(lang) = grammar_for(name) {
                ok = parser.set_language(&lang).is_ok();
            }
        }
        Self {
            spec,
            parser: if ok { Some(parser) } else { None },
            tree: None,
            last_parse_us: 0,
        }
    }

    pub fn set_spec(&mut self, spec: Arc<LangSpec>) {
        if self.spec.id == spec.id {
            self.spec = spec;
            return;
        }
        *self = Syntax::new(spec);
    }

    pub fn parse(&mut self, text: &str) {
        let Some(parser) = self.parser.as_mut() else {
            self.tree = None;
            return;
        };
        let t0 = std::time::Instant::now();
        self.tree = parser.parse(text, None);
        self.last_parse_us = t0.elapsed().as_micros();
    }

    /// 增量重解析：调用方必须传入编辑前后的行/列位置。
    pub fn apply_edit(&mut self, text: &str, edit: &EditInfo) {
        let Some(parser) = self.parser.as_mut() else {
            return;
        };
        let t0 = std::time::Instant::now();
        if let Some(mut old) = self.tree.take() {
            old.edit(&InputEdit {
                start_byte: edit.start_byte,
                old_end_byte: edit.old_end_byte,
                new_end_byte: edit.new_end_byte,
                start_position: edit.start_point,
                old_end_position: edit.old_end_point,
                new_end_position: edit.new_end_point,
            });
            self.tree = parser.parse(text, Some(&old));
        } else {
            self.tree = parser.parse(text, None);
        }
        self.last_parse_us = t0.elapsed().as_micros();
    }

    pub fn has_tree(&self) -> bool {
        self.tree.is_some()
    }

    /// 语法树给出的可折叠区块（行区间，未规范化）；没有整棵树时返回空。
    pub fn fold_ranges(&self, text: &str) -> Vec<(usize, usize)> {
        self.tree
            .as_ref()
            .map(|tree| {
                crate::fold::tree_fold_ranges(
                    tree.root_node(),
                    text.as_bytes(),
                    self.spec.grammar.as_deref(),
                )
            })
            .unwrap_or_default()
    }

    /// 全文的字符串与注释区间（字节偏移，按起点排序），供没有语法树的文件做词法折叠：
    /// 字符串和注释里的括号不算括号，块注释本身可折叠。只走词法扫描，不跑正则规则。
    pub fn string_comment_spans(&self, text: &str) -> Vec<(usize, usize)> {
        let mut spans = Vec::new();
        match self.spec.kind {
            LangKind::Code => generic_spans(text, 0, text.len(), &self.spec, &mut spans),
            LangKind::Markup => markup_spans(text, 0, text.len(), &self.spec, &mut spans),
            _ => {}
        }
        spans.retain(|span| matches!(span.style, Style::StringLit | Style::Comment));
        spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
        spans
            .iter()
            .map(|span| (span.start as usize, span.end as usize))
            .collect()
    }

    /// 请求 [start, end) 区间的高亮；区间通常扩展为「可见行 ±3 屏」。
    ///
    /// 大文件只解析「可见窗口 ±96KB」的切片，避免整棵语法树占用几十 MB。
    pub fn spans(&self, text: &str, start: usize, end: usize) -> Vec<HighlightSpan> {
        self.spans_with(text, start, end, None)
    }

    /// 与 `spans` 相同；`resolver` 用于 Markdown 围栏语言 → 语言配置（FE-13）。
    pub fn spans_with(
        &self,
        text: &str,
        start: usize,
        end: usize,
        resolver: Option<&dyn Fn(&str) -> Option<Arc<LangSpec>>>,
    ) -> Vec<HighlightSpan> {
        let start = start.min(text.len());
        let end = end.clamp(start, text.len());
        let mut out = Vec::new();
        if start == end {
            return out;
        }
        if text.len() > WINDOW_THRESHOLD {
            if let Some(name) = self.spec.grammar.as_deref() {
                if let Some(lang) = grammar_for(name) {
                    return window_spans(text, start, end, lang, &self.spec);
                }
            }
        }
        match (&self.tree, &self.parser) {
            (Some(tree), Some(_)) => collect_tree_spans(
                tree.root_node(),
                text.as_bytes(),
                start,
                end,
                &self.spec,
                &mut out,
            ),
            _ => fallback_spans(text, start, end, &self.spec, resolver, &mut out),
        }
        out
    }
}

/// 超过该大小的文件不再保留整棵树，改为窗口切片解析。
pub const WINDOW_THRESHOLD: usize = 256 * 1024;

fn floor_char_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn ceil_char_boundary(text: &str, mut offset: usize) -> usize {
    offset = offset.min(text.len());
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    offset
}

fn window_spans(
    text: &str,
    start: usize,
    end: usize,
    lang: tree_sitter::Language,
    spec: &LangSpec,
) -> Vec<HighlightSpan> {
    let base = floor_char_boundary(text, start.saturating_sub(96 * 1024));
    let stop = ceil_char_boundary(text, (end + 96 * 1024).min(text.len()));
    if stop <= base {
        return Vec::new();
    }
    let sub = &text[base..stop];
    let mut parser = Parser::new();
    if parser.set_language(&lang).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(sub, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_window(sub, &tree, base, start, end, spec, &mut out);
    for span in &mut out {
        span.start += base as u32;
        span.end += base as u32;
    }
    out
}

fn collect_window(
    sub: &str,
    tree: &Tree,
    base: usize,
    start: usize,
    end: usize,
    spec: &LangSpec,
    out: &mut Vec<HighlightSpan>,
) {
    let rel_start = start.saturating_sub(base);
    let rel_end = end.saturating_sub(base);
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let ns = node.start_byte();
        let ne = node.end_byte();
        if ne <= rel_start || ns >= rel_end {
            continue;
        }
        if let Some(style) = classify_node(spec, node, sub.as_bytes()) {
            out.push(HighlightSpan {
                start: ns as u32,
                end: ne as u32,
                style,
            });
            if style == Style::StringLit || style == Style::Comment {
                continue;
            }
        }
        let count = node.child_count();
        for i in (0..count).rev() {
            if let Some(child) = node.child(i) {
                if child.end_byte() > rel_start && child.start_byte() < rel_end {
                    stack.push(child);
                }
            }
        }
    }
    out.sort_by_key(|s| (s.start, s.end));
}

fn collect_tree_spans(
    root: Node<'_>,
    src: &[u8],
    start: usize,
    end: usize,
    spec: &LangSpec,
    out: &mut Vec<HighlightSpan>,
) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let ns = node.start_byte();
        let ne = node.end_byte();
        if ne <= start || ns >= end {
            continue;
        }
        if let Some(style) = classify_node(spec, node, src) {
            out.push(HighlightSpan {
                start: ns.max(0) as u32,
                end: ne as u32,
                style,
            });
            if style == Style::StringLit || style == Style::Comment {
                continue; // 字符串/注释整体着色，不再下钻
            }
        }
        let count = node.child_count();
        // 逆序压栈，保证子节点按源码顺序出栈
        for i in (0..count).rev() {
            if let Some(child) = node.child(i) {
                if child.end_byte() > start && child.start_byte() < end {
                    stack.push(child);
                }
            }
        }
    }
    out.sort_by_key(|s| (s.start, s.end));
}

fn classify_node(spec: &LangSpec, node: Node<'_>, src: &[u8]) -> Option<Style> {
    let kind = node.kind();
    if kind.contains("comment") {
        return Some(Style::Comment);
    }
    if kind.contains("escape") {
        return Some(Style::Escape);
    }
    if kind.contains("string") || kind.contains("char_literal") || kind == "character" {
        return Some(Style::StringLit);
    }
    if kind.contains("integer") || kind.contains("float") || kind == "number" {
        return Some(Style::Number);
    }
    // CSS 的 `#RGB` / `#RRGGBB(AA)` 颜色值（tree-sitter-css 的 color_value 只覆盖 hex）。
    if kind == "color_value" {
        return Some(Style::Number);
    }
    if kind.contains("type_identifier")
        || kind.contains("primitive_type")
        || kind.contains("builtin_type")
    {
        return Some(Style::Type);
    }
    if kind == "tag_name" || kind == "start_tag_name" || kind == "end_tag_name" {
        return Some(Style::Tag);
    }
    if kind == "attribute_name" {
        return Some(Style::Attribute);
    }
    if kind == "property_identifier" || kind == "field_identifier" || kind == "shorthand_property_identifier" {
        return Some(Style::Property);
    }
    if kind == "identifier" || kind == "type_identifier" {
        if let Some(parent) = node.parent() {
            let pk = parent.kind();
            let is_call = pk.contains("call") || pk.contains("invocation") || pk.contains("macro");
            let is_def = pk.contains("function")
                || pk.contains("method")
                || pk.contains("constructor")
                || pk.contains("definition");
            if is_call || is_def {
                return Some(Style::Function);
            }
        }
        return None;
    }
    if matches!(kind, "true" | "false" | "null" | "none" | "nil" | "undefined" | "this" | "self") {
        return Some(Style::Constant);
    }
    if node.child_count() == 0 {
        if let Ok(text) = node.utf8_text(src) {
            if spec.is_type_word(text) {
                return Some(Style::Type);
            }
            if spec.is_keyword(text) {
                return Some(Style::Keyword);
            }
            if spec.is_constant(text)
                || matches!(text, "true" | "false" | "null" | "None" | "nil" | "undefined")
            {
                return Some(Style::Constant);
            }
            if spec.is_operator(text) {
                return Some(Style::Operator);
            }
        }
    }
    None
}

/// 无 grammar 时的保底着色（由配置文件驱动）。
fn fallback_spans(
    text: &str,
    start: usize,
    end: usize,
    spec: &LangSpec,
    resolver: Option<&dyn Fn(&str) -> Option<Arc<LangSpec>>>,
    out: &mut Vec<HighlightSpan>,
) {
    match spec.kind {
        LangKind::Markdown => markdown_spans(text, start, end, resolver, out),
        LangKind::Markup => markup_spans(text, start, end, spec, out),
        LangKind::Ini => ini_spans(text, start, end, spec, out),
        LangKind::Regex => regex_spans(text, start, end, spec, out),
        LangKind::Log | LangKind::Plain => {}
        LangKind::Code => {
            generic_spans(text, start, end, spec, out);
            rule_overlay(text, start, end, spec, out);
            // 先按注释保护整条指令，防止数字规则匹配 $DEFINE 中的 $DEF。
            // 只在显示时改用关键字色，词法折叠仍会跳过指令中的括号。
            if uses_pascal_comments(spec) {
                for span in out.iter_mut().filter(|s| s.style == Style::Comment) {
                    let token = &text.as_bytes()[span.start as usize..span.end as usize];
                    if matches!(
                        token,
                        [b'{', b'$', first, .., b'}'] | [b'(', b'*', b'$', first, .., b'*', b')']
                        if first.is_ascii_alphabetic()
                    ) {
                        span.style = Style::Keyword;
                    }
                }
            }
            out.sort_by_key(|s| (s.start, s.end));
        }
    }
}

/// `kind = "code"` 时的规则叠加：只填补基础词法未覆盖的区间，
/// 关键字/字符串/注释等已有着色优先。
fn rule_overlay(text: &str, start: usize, end: usize, spec: &LangSpec, out: &mut Vec<HighlightSpan>) {
    if spec.compiled_rules.is_empty() || start >= end {
        return;
    }
    let slice = &text[start..end];
    let mut candidates: Vec<(usize, usize, usize, Style)> = Vec::new();
    for (index, (re, style_name)) in spec.compiled_rules.iter().enumerate() {
        let style = Style::from_name(style_name);
        if style == Style::Plain {
            continue;
        }
        for m in re.find_iter(slice) {
            if m.end() > m.start() {
                candidates.push((start + m.start(), start + m.end(), index, style));
            }
        }
    }
    candidates.sort_by_key(|(s, e, index, _)| (*s, *index, *e));
    // 字符串与注释保持基础着色，其余区间允许规则覆盖（如 `Object` 是类型但属于 cmdlet 名）。
    let protected: Vec<(usize, usize)> = out
        .iter()
        .filter(|h| matches!(h.style, Style::StringLit | Style::Comment))
        .map(|h| (h.start as usize, h.end as usize))
        .collect();
    let mut accepted: Vec<(usize, usize)> = Vec::new();
    for (s, e, _, style) in candidates {
        if protected.iter().any(|&(bs, be)| s < be && bs < e) {
            continue;
        }
        if accepted.iter().any(|&(as_, ae)| s < ae && as_ < e) {
            continue;
        }
        // 规则命中的区间优先于同范围的关键字/类型/常量/数字着色。
        out.retain(|h| {
            !(matches!(
                h.style,
                Style::Keyword | Style::Type | Style::Constant | Style::Number
            ) && (h.start as usize) < e
                && s < h.end as usize)
        });
        out.push(HighlightSpan {
            start: s as u32,
            end: e as u32,
            style,
        });
        accepted.push((s, e));
    }
}

/// 轻量正则着色：规则按配置顺序优先，先命中者生效。
fn regex_spans(text: &str, start: usize, end: usize, spec: &LangSpec, out: &mut Vec<HighlightSpan>) {
    if spec.compiled_rules.is_empty() || start >= end {
        return;
    }
    let slice = &text[start..end];
    let mut raw: Vec<(usize, usize, usize, Style)> = Vec::new();
    for (index, (re, style_name)) in spec.compiled_rules.iter().enumerate() {
        let style = Style::from_name(style_name);
        if style == Style::Plain {
            continue;
        }
        for m in re.find_iter(slice) {
            if m.end() > m.start() {
                raw.push((m.start(), m.end(), index, style));
            }
        }
    }
    raw.sort_by_key(|(s, e, index, _)| (*s, *index, *e));
    let mut taken_until = 0usize;
    for (s, e, _, style) in raw {
        if s < taken_until {
            continue;
        }
        push(out, start + s, start + e, style);
        taken_until = e;
    }
}

fn push(out: &mut Vec<HighlightSpan>, start: usize, end: usize, style: Style) {
    if end > start {
        out.push(HighlightSpan {
            start: start as u32,
            end: end as u32,
            style,
        });
    }
}

fn line_end_from(bytes: &[u8], from: usize, end: usize) -> usize {
    let mut i = from;
    while i < end {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            return i;
        }
        i += 1;
    }
    end
}

/// 匹配行注释标记，返回标记长度。
fn match_line_comment(bytes: &[u8], i: usize, end: usize, spec: &LangSpec) -> Option<usize> {
    let mut best: Option<usize> = None;
    for marker in &spec.line_comments {
        if marker.is_empty() || i + marker.len() > end {
            continue;
        }
        let hay = &bytes[i..i + marker.len()];
        let hit = if spec.ignore_case {
            hay.eq_ignore_ascii_case(marker.as_bytes())
        } else {
            hay == marker.as_bytes()
        };
        if !hit {
            continue;
        }
        let first = marker.as_bytes()[0];
        let last = *marker.as_bytes().last().unwrap_or(&first);
        // `rem` 这类字母标记需要单词边界；符号标记（#、//、--）直接生效。
        if first.is_ascii_alphanumeric() {
            if i > 0 && is_word_byte(bytes[i - 1]) {
                continue;
            }
        }
        if last.is_ascii_alphanumeric() {
            let after = i + marker.len();
            if after < end && is_word_byte(bytes[after]) {
                continue;
            }
        }
        best = Some(best.map_or(marker.len(), |b: usize| b.max(marker.len())));
    }
    best
}

// 沿用现有 Pascal 配置。用户改写或禁用块注释时尊重其设置。
fn uses_pascal_comments(spec: &LangSpec) -> bool {
    spec.id == "pascal"
        && matches!(spec.block_comment.as_deref(), Some([open, close]) if open == "{" && close == "}")
}

fn generic_spans(text: &str, start: usize, end: usize, spec: &LangSpec, out: &mut Vec<HighlightSpan>) {
    let bytes = text.as_bytes();
    let mut i = start;
    let pascal = uses_pascal_comments(spec);
    let block = spec
        .block_comment
        .as_ref()
        .filter(|b| b.len() == 2 && !b[0].is_empty() && !b[1].is_empty());
    while i < end {
        // 块注释
        if let Some(pair) = block {
            let (open, close) = if pascal && bytes[i] == b'(' && i + 1 < end {
                ("(*", "*)")
            } else {
                (pair[0].as_str(), pair[1].as_str())
            };
            if starts_with(bytes, i, open.as_bytes()) {
                let close_at = find_sub(bytes, i + open.len(), end, close.as_bytes());
                let stop = close_at.map(|p| p + close.len()).unwrap_or(end);
                push(out, i, stop, Style::Comment);
                i = stop;
                continue;
            }
        }
        // 行注释
        if let Some(len) = match_line_comment(bytes, i, end, spec) {
            let le = line_end_from(bytes, i, end);
            push(out, i, le, Style::Comment);
            i = le.max(i + len);
            continue;
        }
        let c = bytes[i];
        // 字符串
        if spec.strings.iter().any(|q| q.len() == 1 && q.as_bytes()[0] == c) {
            let mut j = i + 1;
            while j < end {
                if spec.backslash_escape && bytes[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if bytes[j] == c {
                    j += 1;
                    break;
                }
                if bytes[j] == b'\n' || bytes[j] == b'\r' {
                    break;
                }
                j += 1;
            }
            let stop = j.min(end);
            push(out, i, stop, Style::StringLit);
            i = stop;
            continue;
        }
        // 数字
        if spec.numbers && c.is_ascii_digit() {
            // 0x/0b/0o 前缀不参与十进制指数判断（`0xE-1` 是减法，不是指数）。
            let prefixed = i + 1 < end && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O');
            let mut j = i;
            while j < end {
                let b = bytes[j];
                if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_') {
                    j += 1;
                    continue;
                }
                // 支持带符号的十进制指数：1e-9 / 2E+10。
                if !prefixed
                    && matches!(b, b'+' | b'-')
                    && matches!(bytes[j - 1], b'e' | b'E')
                    && j + 1 < end
                    && bytes[j + 1].is_ascii_digit()
                {
                    j += 1;
                    continue;
                }
                break;
            }
            push(out, i, j, Style::Number);
            i = j;
            continue;
        }
        // 标识符/关键字
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let mut j = i;
            while j < end && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_' || bytes[j] == b'$') {
                j += 1;
            }
            let word = &text[i..j];
            if spec.is_keyword(word) {
                push(out, i, j, Style::Keyword);
            } else if spec.is_type_word(word) {
                push(out, i, j, Style::Type);
            } else if spec.is_constant(word) {
                push(out, i, j, Style::Constant);
            }
            i = j;
            continue;
        }
        i += char_len(bytes, i);
    }
}

fn markup_spans(text: &str, start: usize, end: usize, spec: &LangSpec, out: &mut Vec<HighlightSpan>) {
    let bytes = text.as_bytes();
    let mut i = start;
    let comment = spec
        .block_comment
        .as_ref()
        .filter(|b| b.len() == 2 && !b[0].is_empty() && !b[1].is_empty());
    while i < end {
        if let Some(pair) = comment {
            if starts_with(bytes, i, pair[0].as_bytes()) {
                let close = find_sub(bytes, i + pair[0].len(), end, pair[1].as_bytes());
                let stop = close.map(|p| p + pair[1].len()).unwrap_or(end);
                push(out, i, stop, Style::Comment);
                i = stop;
                continue;
            }
        }
        if bytes[i] == b'<' {
            let tag_end = find_byte(bytes, i, end, b'>').map(|p| p + 1).unwrap_or(end);
            let mut j = i + 1;
            // 标签名
            if j < tag_end && (bytes[j] == b'/' || bytes[j] == b'!' || bytes[j] == b'?') {
                j += 1;
            }
            let name_start = j;
            while j < tag_end && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b':') {
                j += 1;
            }
            push(out, i, tag_end, Style::Tag);
            if name_start < j {
                push(out, name_start, j, Style::Function);
            }
            // 属性名与属性值
            while j < tag_end {
                while j < tag_end && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= tag_end {
                    break;
                }
                if bytes[j] == b'"' || bytes[j] == b'\'' {
                    let q = bytes[j];
                    let mut k = j + 1;
                    while k < tag_end && bytes[k] != q {
                        k += 1;
                    }
                    push(out, j, (k + 1).min(tag_end), Style::StringLit);
                    j = (k + 1).min(tag_end);
                    continue;
                }
                let attr_start = j;
                while j < tag_end
                    && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'-' | b':' | b'@' | b'.'))
                {
                    j += 1;
                }
                if j > attr_start {
                    push(out, attr_start, j, Style::Attribute);
                } else {
                    j += 1;
                }
            }
            i = tag_end;
            continue;
        }
        i += char_len(bytes, i);
    }
}

struct FenceBlock {
    lang: Option<String>,
    open_start: usize,
    open_end: usize,
    content_start: usize,
    content_end: usize,
    close_start: Option<usize>,
    close_end: usize,
}

/// 扫描全文围栏块（``` / ~~~）；块级隔离，已闭合块内容不引用块外上下文。
fn scan_fence_blocks(text: &str) -> Vec<FenceBlock> {
    let mut blocks = Vec::new();
    let mut open: Option<(String, Option<String>, usize, usize, usize)> = None;
    let mut line_start = 0usize;
    while line_start <= text.len() {
        let line_stop = text[line_start..]
            .find('\n')
            .map(|offset| line_start + offset)
            .unwrap_or(text.len());
        let line = &text[line_start..line_stop];
        let trimmed = line.trim();
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if let Some((marker, lang, open_start, open_end, content_start)) = open.take() {
            if is_fence && trimmed.starts_with(&marker) {
                blocks.push(FenceBlock {
                    lang,
                    open_start,
                    open_end,
                    content_start,
                    content_end: line_start,
                    close_start: Some(line_start),
                    close_end: line_stop,
                });
            } else {
                open = Some((marker, lang, open_start, open_end, content_start));
            }
        } else if is_fence {
            let marker = if trimmed.starts_with("```") { "```" } else { "~~~" };
            let lang = trimmed[marker.len()..]
                .trim()
                .split_whitespace()
                .next()
                .map(|token| token.to_string())
                .filter(|token| !token.is_empty());
            open = Some((
                marker.to_string(),
                lang,
                line_start,
                line_stop,
                skip_eol(text.as_bytes(), line_stop, text.len()),
            ));
        }
        if line_stop >= text.len() {
            break;
        }
        line_start = line_stop + 1;
    }
    if let Some((_, lang, open_start, open_end, content_start)) = open {
        blocks.push(FenceBlock {
            lang,
            open_start,
            open_end,
            content_start,
            content_end: text.len(),
            close_start: None,
            close_end: text.len(),
        });
    }
    blocks
}

fn markdown_spans(
    text: &str,
    start: usize,
    end: usize,
    resolver: Option<&dyn Fn(&str) -> Option<Arc<LangSpec>>>,
    out: &mut Vec<HighlightSpan>,
) {
    let bytes = text.as_bytes();
    let blocks = scan_fence_blocks(text);
    let line_start_of = |offset: usize| {
        let mut line = offset;
        while line > 0 && bytes[line - 1] != b'\n' {
            line -= 1;
        }
        line
    };
    // 围栏行本身沿用现状样式。
    for block in &blocks {
        if block.open_start < end && block.open_end > start {
            push(out, block.open_start, block.open_end, Style::CodeBlock);
        }
        if let Some(close_start) = block.close_start {
            if close_start < end && block.close_end > start {
                push(out, close_start, block.close_end, Style::CodeBlock);
            }
        }
    }

    let mut line_start = line_start_of(start.max(0));
    while line_start < end {
        let line_stop = line_end_from(bytes, line_start, end);
        let in_fence_line = blocks.iter().any(|block| {
            block.open_start == line_start || block.close_start == Some(line_start)
        });
        if in_fence_line {
            line_start = skip_eol(bytes, line_stop, end);
            continue;
        }
        if let Some(block) = blocks
            .iter()
            .find(|block| line_start >= block.content_start && line_start < block.content_end)
        {
            // 已注册语言的围栏内容交给对应语言高亮（下方统一处理）。
            let delegated = block
                .lang
                .as_deref()
                .and_then(|marker| resolver.map(|resolve| resolve(marker)))
                .flatten()
                .is_some();
            if !delegated {
                push(out, line_start, line_stop, Style::CodeBlock);
            }
            line_start = skip_eol(bytes, line_stop, end);
            continue;
        }
        let line = &text[line_start..line_stop];
        let trimmed_start = line.len() - line.trim_start().len();
        let trimmed = line[trimmed_start..].trim_end();
        let abs = line_start + trimmed_start;
        if trimmed.starts_with('#') {
            push(out, abs, abs + trimmed.len(), Style::Heading);
        } else if trimmed.starts_with('>') {
            push(out, abs, abs + trimmed.len(), Style::Comment);
        } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
            push(out, abs, abs + 1, Style::Keyword);
        }
        // 行内代码
        let mut k = 0usize;
        let tb = trimmed.as_bytes();
        while k < tb.len() {
            if tb[k] == b'`' {
                if let Some(close) = find_byte_rel(tb, k + 1, b'`') {
                    push(out, abs + k, abs + close + 1, Style::CodeBlock);
                    k = close + 1;
                    continue;
                }
            }
            if (tb[k] == b'*' || tb[k] == b'_') && k + 1 < tb.len() && tb[k + 1] == tb[k] {
                let marker = tb[k];
                if let Some(close) = find_double(tb, k + 2, marker) {
                    push(out, abs + k, abs + close + 2, Style::Emphasis);
                    k = close + 2;
                    continue;
                }
            }
            if tb[k] == b'[' {
                if let Some(close_bracket) = find_byte_rel(tb, k + 1, b']') {
                    if close_bracket + 1 < tb.len() && tb[close_bracket + 1] == b'(' {
                        if let Some(close_paren) = find_byte_rel(tb, close_bracket + 2, b')') {
                            push(out, abs + k, abs + close_paren + 1, Style::Link);
                            k = close_paren + 1;
                            continue;
                        }
                    }
                }
            }
            k += 1;
        }
        line_start = skip_eol(bytes, line_stop, end);
    }

    // 围栏内容交给对应语言的高亮实现（与直接打开该语言文件同一路径）。
    if let Some(resolve) = resolver {
        for block in &blocks {
            let Some(marker) = block.lang.as_deref() else {
                continue;
            };
            let Some(spec) = resolve(marker) else {
                continue;
            };
            if spec.kind == LangKind::Markdown {
                continue;
            }
            if block.content_start >= block.content_end {
                continue;
            }
            let seg_start = start.max(block.content_start);
            let seg_end = end.min(block.content_end);
            if seg_start >= seg_end {
                continue;
            }
            let sub = &text[block.content_start..block.content_end];
            let mut syntax = Syntax::new(spec);
            syntax.parse(sub);
            let spans = syntax.spans(sub, seg_start - block.content_start, seg_end - block.content_start);
            for span in spans {
                out.push(HighlightSpan {
                    start: span.start + block.content_start as u32,
                    end: span.end + block.content_start as u32,
                    style: span.style,
                });
            }
        }
    }
    out.sort_by_key(|span| (span.start, span.end));
}

fn ini_spans(text: &str, start: usize, end: usize, spec: &LangSpec, out: &mut Vec<HighlightSpan>) {
    let bytes = text.as_bytes();
    let mut line_start = start;
    while line_start < end {
        let line_stop = line_end_from(bytes, line_start, end);
        let line = &text[line_start..line_stop];
        let trimmed_start = line.len() - line.trim_start().len();
        let abs = line_start + trimmed_start;
        let trimmed = line[trimmed_start..].trim_end();
        let is_comment = spec
            .line_comments
            .iter()
            .any(|c| !c.is_empty() && trimmed.starts_with(c.as_str()));
        if is_comment {
            push(out, abs, abs + trimmed.len(), Style::Comment);
        } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
            push(out, abs, abs + trimmed.len(), Style::Heading);
        } else if let Some(eq) = trimmed.find('=') {
            push(out, abs, abs + eq, Style::Property);
            let value = trimmed[eq + 1..].trim_start();
            let vstart = abs + eq + 1 + (trimmed[eq + 1..].len() - value.len());
            if !value.is_empty() {
                push(out, vstart, vstart + value.len(), Style::StringLit);
            }
        }
        line_start = skip_eol(bytes, line_stop, end);
    }
}

fn skip_eol(bytes: &[u8], from: usize, end: usize) -> usize {
    let mut i = from;
    if i < end && bytes[i] == b'\r' {
        i += 1;
    }
    if i < end && bytes[i] == b'\n' {
        i += 1;
    }
    i
}

fn char_len(bytes: &[u8], i: usize) -> usize {
    if i >= bytes.len() {
        return 1;
    }
    let b = bytes[i];
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn starts_with(bytes: &[u8], at: usize, needle: &[u8]) -> bool {
    at + needle.len() <= bytes.len() && &bytes[at..at + needle.len()] == needle
}

fn find_sub(bytes: &[u8], from: usize, end: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= end {
        return None;
    }
    let limit = end.saturating_sub(needle.len());
    let mut i = from;
    while i <= limit {
        if bytes[i..i + needle.len()] == *needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_byte(bytes: &[u8], from: usize, end: usize, needle: u8) -> Option<usize> {
    (from..end).find(|&i| bytes[i] == needle)
}

fn find_byte_rel(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    (from..bytes.len()).find(|&i| bytes[i] == needle)
}

fn find_double(bytes: &[u8], from: usize, marker: u8) -> Option<usize> {
    let mut i = from;
    while i + 1 < bytes.len() {
        if bytes[i] == marker && bytes[i + 1] == marker {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::LanguageRegistry;

    fn syntax_for(ext: &str) -> Syntax {
        let reg = LanguageRegistry::builtin();
        Syntax::new(reg.resolve_extension(ext))
    }

    #[test]
    fn python_keyword_spans() {
        let text = "def hello():\n    return \"hi\"  # note\n";
        let mut syn = syntax_for("py");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        assert!(spans
            .iter()
            .any(|s| s.style == Style::Keyword && &text[s.start as usize..s.end as usize] == "def"));
        assert!(spans.iter().any(|s| s.style == Style::Comment));
        assert!(spans.iter().any(|s| s.style == Style::StringLit));
    }

    #[test]
    fn markdown_fence_embedded_language() {
        use crate::language::LanguageRegistry;
        let reg = LanguageRegistry::builtin();
        let text = "# T\n\n```rust\nfn main() { let x = 1; }\n```\n\n```foo\nnot highlighted\n```\n";
        let mut syn = Syntax::new(reg.resolve_id("markdown"));
        syn.parse(text);
        let spans = syn.spans_with(text, 0, text.len(), Some(&|marker| reg.resolve_fence(marker)));
        assert!(spans
            .iter()
            .any(|s| s.style == Style::Keyword && &text[s.start as usize..s.end as usize] == "fn"));
        // 未注册标记的围栏内容保持统一 CodeBlock 样式。
        let plain_start = text.find("not highlighted").unwrap();
        assert!(spans.iter().any(|s| {
            s.style == Style::CodeBlock
                && s.start as usize <= plain_start
                && s.end as usize >= plain_start + "not highlighted".len()
        }));
        // 围栏行本身仍是 CodeBlock。
        assert!(spans
            .iter()
            .any(|s| s.style == Style::CodeBlock
                && text[s.start as usize..s.end as usize].contains("```rust")));
    }

    #[test]
    fn fence_blocks_are_isolated() {
        let text = "```rust\nlet x = 1;\n```\ntext\n~~~python\ndef f():\n    pass\n~~~\n";
        let blocks = scan_fence_blocks(text);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].lang.as_deref(), Some("rust"));
        assert_eq!(&text[blocks[0].content_start..blocks[0].content_end], "let x = 1;\n");
        assert_eq!(blocks[1].lang.as_deref(), Some("python"));
        assert_eq!(
            &text[blocks[1].content_start..blocks[1].content_end],
            "def f():\n    pass\n"
        );
    }

    #[test]
    fn markdown_fallback() {
        let text = "# Title\n\n- item `code`\n";
        let mut syn = syntax_for("md");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        assert!(spans.iter().any(|s| s.style == Style::Heading));
        assert!(spans.iter().any(|s| s.style == Style::CodeBlock));
    }

    #[test]
    fn css_hex_color_value() {
        let text = ".a { color: #FF0000; background: #fff; }\n#nav { color: blue; }\n";
        let mut syn = syntax_for("css");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        let has = |style: Style, needle: &str| {
            spans
                .iter()
                .any(|s| s.style == style && &text[s.start as usize..s.end as usize] == needle)
        };
        assert!(has(Style::Number, "#FF0000"), "十六进制颜色值应着色");
        assert!(has(Style::Number, "#fff"), "短写十六进制颜色值应着色");
        // 选择器里的 `#nav` 是 id，不是颜色值。
        assert!(
            !has(Style::Number, "#nav"),
            "选择器 id 不应被当成颜色值"
        );
    }

    #[test]
    fn exponent_numbers_with_sign() {
        let text = "double a = 1e-9; double b = 2E+10; int h = 0xE-1;\n";
        let mut syn = syntax_for("cpp");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        let has = |style: Style, needle: &str| {
            spans
                .iter()
                .any(|s| s.style == style && &text[s.start as usize..s.end as usize] == needle)
        };
        assert!(has(Style::Number, "1e-9"), "负指数应整体着色");
        assert!(has(Style::Number, "2E+10"), "正指数（大写 E）应整体着色");
        // 0x 前缀下 `-1` 是减法，不能被吞进数字。
        assert!(has(Style::Number, "0xE"));
        assert!(!has(Style::Number, "0xE-1"));
    }

    #[test]
    fn json_tree() {
        let text = r#"{"a": 1, "b": true, "c": "x"}"#;
        let mut syn = syntax_for("json");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        assert!(spans.iter().any(|s| s.style == Style::Number));
        assert!(spans.iter().any(|s| s.style == Style::StringLit));
    }

    #[test]
    fn config_only_language() {
        let text = "select * from t where x = 1; -- note\n";
        let mut syn = syntax_for("sql");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        assert!(spans.iter().any(|s| s.style == Style::Keyword));
        assert!(spans.iter().any(|s| s.style == Style::Comment));
    }

    #[test]
    fn pascal_string_has_no_backslash_escape() {
        let text = "unit Demo;\nconst Mask = $FF; Ch = #13;\n{ 块注释 }\n// line note\nx: Integer;\nWriteln('C:\\Temp\\');\nend.\n";
        let mut syn = syntax_for("pas");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        let has = |style: Style, needle: &str| {
            spans
                .iter()
                .any(|s| s.style == style && &text[s.start as usize..s.end as usize] == needle)
        };
        assert!(has(Style::Keyword, "unit"));
        assert!(has(Style::Type, "Integer"));
        assert!(has(Style::Number, "$FF"), "十六进制字面量应着色");
        assert!(has(Style::Number, "#13"), "字符码应着色");
        assert!(has(Style::Comment, "{ 块注释 }"));
        assert!(has(Style::Comment, "// line note"));
        // `\` 不是转义符：结尾反斜杠后面的引号必须收尾，不能吞到行尾。
        let lit = "'C:\\Temp\\'";
        let span = spans
            .iter()
            .find(|s| s.style == Style::StringLit)
            .expect("应有字符串着色");
        assert_eq!(
            &text[span.start as usize..span.end as usize],
            lit,
            "Pascal 字符串应以闭合引号收尾"
        );
    }

    #[test]
    fn pascal_directives_keep_their_whole_span_and_fold_like_comments() {
        let text = "{$IFDEF DEBUG}(*$R+*){$define 版本}{$IF Mask = $FF}{$ENDIF} $FF #13 %1010";
        let syn = syntax_for("dpr");
        let spans = syn.spans(text, 0, text.len());
        let tokens: Vec<_> = spans
            .iter()
            .map(|s| (s.style, &text[s.start as usize..s.end as usize]))
            .collect();
        assert_eq!(
            tokens,
            [
                (Style::Keyword, "{$IFDEF DEBUG}"),
                (Style::Keyword, "(*$R+*)"),
                (Style::Keyword, "{$define 版本}"),
                (Style::Keyword, "{$IF Mask = $FF}"),
                (Style::Keyword, "{$ENDIF}"),
                (Style::Number, "$FF"),
                (Style::Number, "#13"),
                (Style::Number, "%1010"),
            ]
        );
        let skip = syn.string_comment_spans(text);
        assert_eq!(skip.len(), 5);
        assert_eq!(&text[skip[1].0..skip[1].1], "(*$R+*)");
    }

    #[test]
    fn pascal_directives_exclude_literals_comments_and_incomplete_markers() {
        let syn = syntax_for("pas");
        let text = "'{$B+} (*$R+*)' // $IFDEF X\n{ $R+ } (* {$IFDEF X} *) {$} {$9} (*$ A+*) {$IF";
        let spans = syn.spans(text, 0, text.len());
        assert_eq!(spans[0].style, Style::StringLit);
        assert!(spans[1..].iter().all(|s| s.style == Style::Comment));
        assert_eq!(spans.len(), 8);
    }

    #[test]
    fn pascal_directives_do_not_read_past_the_visible_range() {
        let syn = syntax_for("pas");
        let text = "中文 (*$R+*)";
        let start = "中文 ".len();
        assert!(syn.spans(text, start, start + 1).is_empty());
        let spans = syn.spans(text, start, text.len() - 1);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, Style::Comment);
        assert_eq!(spans[0].end as usize, text.len() - 1);
    }

    #[test]
    fn other_brace_comment_languages_do_not_enable_pascal_directives() {
        let mut syn = syntax_for("pas");
        Arc::make_mut(&mut syn.spec).id = "demo".into();
        let text = "{$IFDEF X}";
        let spans = syn.spans(text, 0, text.len());
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, Style::Comment);
    }

    #[test]
    fn custom_pascal_block_comments_override_the_builtin_syntax() {
        let mut syn = syntax_for("pas");
        Arc::make_mut(&mut syn.spec).block_comment = Some(vec!["/*".into(), "*/".into()]);
        let text = "/* comment */ {$R+} (*$R+*)";
        let spans = syn.spans(text, 0, text.len());
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, Style::Comment);
        assert_eq!(spans[0].end as usize, "/* comment */".len());
    }

    #[test]
    fn sql_rule_overlay() {
        let text = "SELECT @user_id::int FROM t WHERE a >= 1; -- note\n";
        let mut syn = syntax_for("sql");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        let has = |style: Style, needle: &str| {
            spans
                .iter()
                .any(|s| s.style == style && &text[s.start as usize..s.end as usize] == needle)
        };
        assert!(has(Style::Keyword, "SELECT"), "关键字应保留");
        assert!(has(Style::Property, "@user_id"), "变量应着色");
        assert!(has(Style::Operator, ">="), "运算符应着色");
        assert!(has(Style::Comment, "-- note"), "注释不应被规则覆盖");
    }

    #[test]
    fn powershell_rule_overlay() {
        let text = "Get-ChildItem -Path $root | Where-Object { $_.Length -gt 0 } # note\n";
        let mut syn = syntax_for("ps1");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        let has = |style: Style, needle: &str| {
            spans
                .iter()
                .any(|s| s.style == style && &text[s.start as usize..s.end as usize] == needle)
        };
        assert!(has(Style::Function, "Get-ChildItem"), "cmdlet 应着色");
        assert!(has(Style::Function, "Where-Object"), "管道后的 cmdlet 应着色");
        assert!(has(Style::Attribute, "-Path"), "参数应着色");
        assert!(has(Style::Property, "$root"), "变量应着色");
        assert!(has(Style::Property, ".Length"), "成员访问应着色");
        assert!(has(Style::Operator, "|"), "管道符应着色");
        assert!(has(Style::Comment, "# note"), "注释不应被规则覆盖");
    }

    #[test]
    fn regex_rules_highlight_log() {
        let text = "2024-01-01 10:00:00 INFO build success\n2024-01-01 10:00:02 ERROR connection failed\n";
        let mut syn = syntax_for("log");
        syn.parse(text);
        let spans = syn.spans(text, 0, text.len());
        assert!(spans.iter().any(|s| s.style == Style::Constant));
        assert!(spans.iter().any(|s| s.style == Style::Keyword));
        assert!(spans.iter().any(|s| s.style == Style::Comment));
    }
}
