use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use std::ops::Range;

#[derive(Debug, Clone)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    Code(String),
    ListItem { level: usize, marker: String },
    Quote,
    Rule,
    Table,
    Image { src: String, title: String, alt: String },
}

/// 行内样式标记。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    pub dim: bool,
}

/// 一段同风格的行内文本。
#[derive(Debug, Clone)]
pub struct InlineRun {
    pub text: String,
    pub style: InlineStyle,
    /// 链接目标（`style.link` 为 true 时存在，供预览点击跳转）。
    pub link_target: Option<String>,
}

/// 表格列对齐方式（由分隔行的 `:---:` 标记决定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// 表格：表头与数据行，单元格由行内片段组成。
#[derive(Debug, Clone, Default)]
pub struct TableData {
    pub header: Vec<Vec<InlineRun>>,
    pub rows: Vec<Vec<Vec<InlineRun>>>,
    /// 各列对齐方式（长度可与实际列数不一致，缺省为 `Align::None`）。
    pub aligns: Vec<Align>,
}

/// 任务列表项：勾选状态与源码区间（用于点击回写）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskMarker {
    pub checked: bool,
    pub source: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct MdBlock {
    pub kind: BlockKind,
    /// 行内文本拼接结果（保留给高度估算与导出）。
    pub text: String,
    pub runs: Vec<InlineRun>,
    pub source: Range<usize>,
    /// 表格结构（`BlockKind::Table` 时存在）。
    pub table: Option<TableData>,
    /// 任务列表标记（列表项时可能存在）。
    pub task: Option<TaskMarker>,
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_GFM
}

#[derive(Default)]
struct InlineState {
    bold: usize,
    italic: usize,
    strike: usize,
    /// 链接目标栈（Markdown 链接不可嵌套，长度为 0 或 1）。
    link: Vec<String>,
}

impl InlineState {
    fn style(&self) -> InlineStyle {
        InlineStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            link: !self.link.is_empty(),
            ..Default::default()
        }
    }

    fn link_target(&self) -> Option<String> {
        self.link.last().cloned()
    }
}

struct ListCtx {
    ordered: bool,
    next: u64,
}

struct PendingImage {
    src: String,
    title: String,
    alt: String,
    replace_paragraph: bool,
    source: Range<usize>,
}

type Current = Option<(BlockKind, Vec<InlineRun>, Range<usize>)>;

#[derive(Default)]
struct TableBuild {
    header: Vec<Vec<InlineRun>>,
    rows: Vec<Vec<Vec<InlineRun>>>,
    aligns: Vec<Align>,
    row: Vec<Vec<InlineRun>>,
    cell: Vec<InlineRun>,
    in_header: bool,
    cell_open: bool,
}

impl TableBuild {
    fn finish(mut self) -> TableData {
        if !self.row.is_empty() {
            self.rows.push(self.row);
        }
        TableData {
            header: self.header,
            rows: self.rows,
            aligns: self.aligns,
        }
    }
}

/// 把 pulldown-cmark 的列对齐转成自有枚举（避免渲染层依赖解析库）。
fn align_from(a: &Alignment) -> Align {
    match a {
        Alignment::None => Align::None,
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
    }
}

fn cell_push(cell: &mut Vec<InlineRun>, text: &str, style: InlineStyle, link_target: Option<String>) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = cell.last_mut() {
        if last.style == style && last.link_target == link_target {
            last.text.push_str(text);
            return;
        }
    }
    cell.push(InlineRun {
        text: text.to_string(),
        style,
        link_target,
    });
}

fn push_run(
    current: &mut Current,
    text: &str,
    style: InlineStyle,
    link_target: Option<String>,
) {
    let Some((kind, runs, range)) = current.as_mut() else {
        return;
    };
    let _ = kind;
    if let Some(last) = runs.last_mut() {
        if last.style == style && last.link_target == link_target {
            last.text.push_str(text);
            return;
        }
    }
    runs.push(InlineRun {
        text: text.to_string(),
        style,
        link_target,
    });
    let _ = range;
}

fn finish(
    current: &mut Current,
    blocks: &mut Vec<MdBlock>,
    quote_depth: usize,
    trim: bool,
) {
    let Some((kind, mut runs, source)) = current.take() else {
        return;
    };
    if runs.is_empty() {
        return;
    }
    let mut text: String = runs.iter().map(|run| run.text.as_str()).collect();
    if trim {
        let trimmed = text.trim_end().to_string();
        if trimmed.len() != text.len() {
            // 回写裁剪后的文本，避免表格/列表尾部空白影响布局。
            let mut remaining = trimmed.len();
            for run in runs.iter_mut() {
                if remaining >= run.text.len() {
                    remaining -= run.text.len();
                } else {
                    run.text.truncate(remaining);
                    remaining = 0;
                }
            }
            runs.retain(|run| !run.text.is_empty());
            text = trimmed;
        }
    }
    let kind = if matches!(kind, BlockKind::Paragraph) && quote_depth > 0 {
        BlockKind::Quote
    } else {
        kind
    };
    blocks.push(MdBlock {
        kind,
        text,
        runs,
        source,
        table: None,
        task: None,
    });
}

/// 解析成块（带源码字节区间，用于滚动同步）。
pub fn parse_blocks(text: &str) -> Vec<MdBlock> {
    let parser = Parser::new_ext(text, options()).into_offset_iter();
    let mut blocks: Vec<MdBlock> = Vec::new();
    let mut current: Current = None;
    let mut lists: Vec<ListCtx> = Vec::new();
    let mut quote_depth = 0usize;
    let mut inline = InlineState::default();
    let mut image: Option<PendingImage> = None;
    let mut table: Option<TableBuild> = None;
    let mut task: Option<TaskMarker> = None;

    macro_rules! emit {
        ($t:expr, $s:expr) => {{
            let piece: &str = $t;
            let style: InlineStyle = $s;
            let link_target = inline.link_target();
            push_run(&mut current, piece, style, link_target.clone());
            if let Some(tb) = table.as_mut() {
                if tb.cell_open {
                    cell_push(&mut tb.cell, piece, style, link_target);
                }
            }
        }};
    }

    for (event, range) in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    if current.is_none() {
                        current = Some((BlockKind::Paragraph, Vec::new(), range));
                    }
                }
                Tag::Heading { level, .. } => {
                    inline = InlineState::default();
                    current = Some((BlockKind::Heading(heading_to_u8(level)), Vec::new(), range));
                }
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    current = Some((BlockKind::Code(lang), Vec::new(), range));
                }
                Tag::List(start) => {
                    lists.push(ListCtx {
                        ordered: start.is_some(),
                        next: start.unwrap_or(1),
                    });
                }
                Tag::Item => {
                    let level = lists.len().saturating_sub(1);
                    let indent = "  ".repeat(level);
                    let marker = match lists.last_mut() {
                        Some(ctx) if ctx.ordered => {
                            let marker = format!("{indent}{}. ", ctx.next);
                            ctx.next += 1;
                            marker
                        }
                        Some(_) => format!("{indent}• "),
                        None => format!("{indent}• "),
                    };
                    current = Some((BlockKind::ListItem { level, marker }, Vec::new(), range));
                }
                Tag::BlockQuote(_) => {
                    quote_depth += 1;
                }
                Tag::Strong => inline.bold += 1,
                Tag::Emphasis => inline.italic += 1,
                Tag::Strikethrough => inline.strike += 1,
                Tag::Link { dest_url, .. } => inline.link.push(dest_url.to_string()),
                Tag::Image {
                    dest_url, title, ..
                } => {
                    let replace_paragraph = current
                        .as_ref()
                        .map(|(kind, runs, _)| {
                            matches!(kind, BlockKind::Paragraph) && runs.is_empty()
                        })
                        .unwrap_or(true)
                        && image.is_none();
                    image = Some(PendingImage {
                        src: dest_url.to_string(),
                        title: title.to_string(),
                        alt: String::new(),
                        replace_paragraph,
                        source: range,
                    });
                }
                Tag::Table(alignments) => {
                    current = Some((BlockKind::Table, Vec::new(), range));
                    table = Some(TableBuild {
                        aligns: alignments.iter().map(align_from).collect(),
                        ..TableBuild::default()
                    });
                }
                Tag::TableHead => {
                    if let Some(tb) = table.as_mut() {
                        tb.in_header = true;
                        tb.row.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(tb) = table.as_mut() {
                        tb.row.clear();
                        tb.cell.clear();
                        tb.cell_open = false;
                    }
                }
                Tag::TableCell => {
                    if let Some(tb) = table.as_mut() {
                        tb.cell.clear();
                        tb.cell_open = true;
                    }
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    finish(&mut current, &mut blocks, quote_depth, false);
                }
                TagEnd::Heading(_) => {
                    finish(&mut current, &mut blocks, quote_depth, false);
                }
                TagEnd::CodeBlock => {
                    finish(&mut current, &mut blocks, quote_depth, false);
                }
                TagEnd::Item => {
                    finish(&mut current, &mut blocks, quote_depth, true);
                    if let Some(mut marker) = task.take() {
                        if let Some(last) = blocks.last_mut() {
                            if matches!(last.kind, BlockKind::ListItem { .. }) {
                                // 用整个列表项的源码区间，便于在预览里定位 `[ ]`。
                                marker.source = last.source.clone();
                                last.task = Some(marker);
                            }
                        }
                    }
                }
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::BlockQuote(_) => {
                    quote_depth = quote_depth.saturating_sub(1);
                }
                TagEnd::Strong => inline.bold = inline.bold.saturating_sub(1),
                TagEnd::Emphasis => inline.italic = inline.italic.saturating_sub(1),
                TagEnd::Strikethrough => inline.strike = inline.strike.saturating_sub(1),
                TagEnd::Link => {
                    inline.link.pop();
                }
                TagEnd::Image => {
                    if let Some(pending) = image.take() {
                        if pending.replace_paragraph {
                            blocks.push(MdBlock {
                                kind: BlockKind::Image {
                                    src: pending.src,
                                    title: pending.title,
                                    alt: pending.alt.clone(),
                                },
                                text: pending.alt,
                                runs: Vec::new(),
                                source: pending.source,
                                table: None,
                                task: None,
                            });
                            // 允许图片后继续书写同一段落的剩余文本。
                            current = Some((BlockKind::Paragraph, Vec::new(), range));
                        } else {
                            push_run(
                                &mut current,
                                &format!("[图片: {}]", pending.alt),
                                InlineStyle {
                                    italic: true,
                                    dim: true,
                                    ..Default::default()
                                },
                                None,
                            );
                        }
                    }
                }
                TagEnd::Table => {
                    finish(&mut current, &mut blocks, quote_depth, true);
                    if let Some(tb) = table.take() {
                        let data = tb.finish();
                        if let Some(last) = blocks.last_mut() {
                            last.table = Some(data);
                        }
                    }
                }
                TagEnd::TableCell => {
                    push_run(&mut current, "  ", inline.style(), None);
                    if let Some(tb) = table.as_mut() {
                        tb.cell_open = false;
                        tb.row.push(std::mem::take(&mut tb.cell));
                    }
                }
                TagEnd::TableHead => {
                    push_run(&mut current, "\n", inline.style(), None);
                    if let Some(tb) = table.as_mut() {
                        if !tb.row.is_empty() {
                            tb.header = std::mem::take(&mut tb.row);
                        }
                        tb.in_header = false;
                    }
                }
                TagEnd::TableRow => {
                    push_run(&mut current, "\n", inline.style(), None);
                    if let Some(tb) = table.as_mut() {
                        if !tb.row.is_empty() {
                            if tb.in_header && tb.header.is_empty() {
                                tb.header = std::mem::take(&mut tb.row);
                            } else {
                                tb.rows.push(std::mem::take(&mut tb.row));
                            }
                        }
                        tb.in_header = false;
                        tb.cell_open = false;
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if let Some(pending) = image.as_mut() {
                    pending.alt.push_str(&text);
                } else {
                    emit!(&text, inline.style());
                }
            }
            Event::Code(code) => {
                emit!(
                    &code,
                    InlineStyle {
                        code: true,
                        ..inline.style()
                    }
                );
            }
            Event::SoftBreak => {
                emit!(" ", inline.style());
            }
            Event::HardBreak => {
                emit!("\n", inline.style());
            }
            Event::Rule => blocks.push(MdBlock {
                kind: BlockKind::Rule,
                text: String::new(),
                runs: Vec::new(),
                source: range,
                table: None,
                task: None,
            }),
            Event::TaskListMarker(checked) => {
                if current.is_none() {
                    current = Some((BlockKind::Paragraph, Vec::new(), range.clone()));
                }
                task = Some(TaskMarker {
                    checked,
                    source: range.clone(),
                });
                push_run(
                    &mut current,
                    if checked { "☑ " } else { "☐ " },
                    InlineStyle {
                        bold: true,
                        ..Default::default()
                    },
                    None,
                );
            }
            Event::InlineHtml(_) | Event::Html(_) => {
                // 原生渲染不执行 HTML：直接丢弃标签，保留其间的文本。
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                push_run(
                    &mut current,
                    &format!("${text}$"),
                    InlineStyle {
                        italic: true,
                        ..Default::default()
                    },
                    inline.link_target(),
                );
            }
            _ => {}
        }
    }

    finish(&mut current, &mut blocks, quote_depth, true);
    blocks
}

fn heading_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// 导出 HTML（可选增强视图 / 导出功能）。
pub fn to_html(markdown: &str) -> String {
    let parser = Parser::new_ext(markdown, options());
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, parser);
    html
}

/// 纯文本导出：去掉 Markdown 标记，保留列表符号与图片替代文字。
pub fn to_plain(markdown: &str) -> String {
    blocks_to_plain(&parse_blocks(markdown))
}

pub fn blocks_to_plain(blocks: &[MdBlock]) -> String {
    let mut out = String::new();
    for block in blocks {
        let piece = match &block.kind {
            BlockKind::Rule => String::new(),
            BlockKind::Image { alt, .. } => format!("[图片: {alt}]"),
            BlockKind::ListItem { marker, .. } => format!("{marker}{}", block.text),
            BlockKind::Table => block.text.clone(),
            _ => block.text.clone(),
        };
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&piece);
    }
    out
}

/// 复制到 Word / WPS 时更可靠的 HTML：表格带内联边框、代码块用 `<br>` 换行、
/// 任务列表使用字符符号，避免依赖外部样式表。
pub fn to_word_html(markdown: &str) -> String {
    blocks_to_word_html(&parse_blocks(markdown))
}

pub fn blocks_to_word_html(blocks: &[MdBlock]) -> String {
    let mut out = String::new();
    for block in blocks {
        out.push_str(&block_word_html(block));
    }
    out
}

fn block_word_html(block: &MdBlock) -> String {
    match &block.kind {
        BlockKind::Heading(level) => {
            let level = (*level).clamp(1, 6);
            let size = match level {
                1 => "20pt",
                2 => "16pt",
                3 => "14pt",
                _ => "12pt",
            };
            format!(
                "<h{level} style=\"font-family:Calibri,'Microsoft YaHei',sans-serif;font-size:{size};margin:12pt 0 6pt 0\">{}</h{level}>",
                inline_word_html(&block.runs)
            )
        }
        BlockKind::Paragraph => format!(
            "<p style=\"font-family:Calibri,'Microsoft YaHei',sans-serif;font-size:11pt;line-height:1.5;margin:0 0 8pt 0\">{}</p>",
            inline_word_html(&block.runs)
        ),
        BlockKind::Quote => format!(
            "<blockquote style=\"margin:0 0 8pt 18pt;padding-left:10pt;border-left:3pt solid #ccc;color:#555;font-size:11pt\">{}</blockquote>",
            inline_word_html(&block.runs)
        ),
        BlockKind::ListItem { marker, .. } => {
            let glyph = match &block.task {
                Some(task) if task.checked => "&#9745; ",
                Some(_) => "&#9744; ",
                None => "",
            };
            let prefix = if block.task.is_some() {
                glyph.to_string()
            } else {
                escape_html(marker)
            };
            let body_runs = if block.task.is_some() && !block.runs.is_empty() {
                &block.runs[1..]
            } else {
                &block.runs[..]
            };
            format!(
                "<p style=\"font-family:Calibri,'Microsoft YaHei',sans-serif;font-size:11pt;margin:0 0 4pt 0\">{prefix}{}</p>",
                inline_word_html(body_runs)
            )
        }
        BlockKind::Code(_) => {
            let body = escape_html(&block.text).replace('\n', "<br>");
            format!(
                "<pre style=\"font-family:Consolas,'Courier New',monospace;font-size:10pt;background:#f6f8fa;border:1pt solid #ddd;padding:8pt;white-space:pre-wrap;margin:0 0 8pt 0\"><code>{body}</code></pre>"
            )
        }
        BlockKind::Rule => "<hr style=\"border:none;border-top:1pt solid #ccc;margin:12pt 0\">".to_string(),
        BlockKind::Image { src, alt, .. } => {
            if src.is_empty() {
                format!("<p><em>[图片: {}]</em></p>", escape_html(alt))
            } else {
                format!(
                    "<p><img src=\"{}\" alt=\"{}\" style=\"max-width:100%\"></p>",
                    escape_html(src),
                    escape_html(alt)
                )
            }
        }
        BlockKind::Table => table_word_html(block),
    }
}

fn table_word_html(block: &MdBlock) -> String {
    let Some(table) = block.table.as_ref() else {
        return format!(
            "<p style=\"font-family:Calibri,'Microsoft YaHei',sans-serif;font-size:11pt\">{}</p>",
            inline_word_html(&block.runs)
        );
    };
    let mut out = String::from(
        "<table border=\"1\" cellspacing=\"0\" cellpadding=\"6\" style=\"border-collapse:collapse;border:1pt solid #999;font-family:Calibri,'Microsoft YaHei',sans-serif;font-size:10.5pt\">",
    );
    let align_of = |col: usize| -> &'static str {
        match table.aligns.get(col) {
            Some(Align::Center) => "center",
            Some(Align::Right) => "right",
            _ => "left",
        }
    };
    if !table.header.is_empty() {
        out.push_str("<tr>");
        for (col, cell) in table.header.iter().enumerate() {
            out.push_str(&format!(
                "<th style=\"background:#f2f2f2;border:1pt solid #999;padding:6pt;text-align:{}\">",
                align_of(col)
            ));
            out.push_str(&inline_word_html(cell));
            out.push_str("</th>");
        }
        out.push_str("</tr>");
    }
    for row in &table.rows {
        out.push_str("<tr>");
        for (col, cell) in row.iter().enumerate() {
            out.push_str(&format!(
                "<td style=\"border:1pt solid #999;padding:6pt;text-align:{}\">",
                align_of(col)
            ));
            out.push_str(&inline_word_html(cell));
            out.push_str("</td>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out
}

fn inline_word_html(runs: &[InlineRun]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut fragment = escape_html(&run.text);
        if run.style.code {
            fragment = format!(
                "<code style=\"font-family:Consolas,'Courier New',monospace;background:#f2f2f2\">{fragment}</code>"
            );
        }
        if run.style.bold {
            fragment = format!("<strong>{fragment}</strong>");
        }
        if run.style.italic {
            fragment = format!("<em>{fragment}</em>");
        }
        if run.style.strike {
            fragment = format!("<s>{fragment}</s>");
        }
        if run.style.link {
            if let Some(target) = run.link_target.as_deref() {
                fragment = format!("<a href=\"{}\">{fragment}</a>", escape_html(target));
            }
        }
        out.push_str(&fragment);
    }
    out
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_styles_are_parsed() {
        let blocks = parse_blocks("行内 `code` 与 **粗体** *斜体* ~~删除~~ [链接](https://example.com)");
        let block = blocks.first().expect("paragraph");
        assert_eq!(block.text, "行内 code 与 粗体 斜体 删除 链接");
        assert!(block.runs.iter().any(|run| run.style.code && run.text == "code"));
        assert!(block.runs.iter().any(|run| run.style.bold && run.text == "粗体"));
        assert!(block.runs.iter().any(|run| run.style.italic && run.text == "斜体"));
        assert!(block.runs.iter().any(|run| run.style.strike && run.text == "删除"));
        assert!(block.runs.iter().any(|run| run.style.link && run.text == "链接"));
        assert!(!block.text.contains('`'));
    }

    #[test]
    fn list_markers_and_images() {
        let blocks = parse_blocks("1. 第一\n2. 第二\n\n- 无序\n\n![图](pic.png)\n");
        let markers: Vec<_> = blocks
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::ListItem { marker, .. } => Some(marker.as_str()),
                _ => None,
            })
            .collect();
        assert!(markers.contains(&"1. "));
        assert!(markers.contains(&"2. "));
        assert!(markers.contains(&"• "));
        assert!(blocks
            .iter()
            .any(|block| matches!(&block.kind, BlockKind::Image { src, .. } if src == "pic.png")));
    }

    #[test]
    fn table_structure_is_parsed() {
        let blocks = parse_blocks("| 名称 | 数值 |\n|---|---|\n| a | 1 |\n| b | 2 |\n");
        let table = blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .expect("table");
        assert_eq!(table.header.len(), 2);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.header[0][0].text, "名称");
        assert_eq!(table.rows[1][1][0].text, "2");
    }

    #[test]
    fn table_column_alignments_are_parsed() {
        let blocks =
            parse_blocks("| 左 | 中 | 右 | 默认 |\n|:--|:-:|--:|---|\n| 1 | 2 | 3 | 4 |\n");
        let table = blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .expect("table");
        assert_eq!(
            table.aligns,
            vec![
                Align::Left,
                Align::Center,
                Align::Right,
                Align::None
            ]
        );
    }

    #[test]
    fn link_target_is_captured() {
        let blocks = parse_blocks("看 [Feather 首页](https://example.com/a?b=1) 与 [本地](local.md)");
        let block = blocks.first().expect("paragraph");
        let web = block
            .runs
            .iter()
            .find(|run| run.style.link)
            .expect("应有链接 run");
        assert_eq!(web.text, "Feather 首页");
        assert_eq!(web.link_target.as_deref(), Some("https://example.com/a?b=1"));
        // 链接外的文本不应携带目标。
        assert!(block.runs[0].link_target.is_none());
    }

    #[test]
    fn link_target_works_in_table_cell() {
        let blocks = parse_blocks("| 名称 |\n|---|\n| [文档](https://example.com) |\n");
        let table = blocks
            .iter()
            .find_map(|block| block.table.as_ref())
            .expect("table");
        let cell = &table.rows[0][0];
        assert!(cell.iter().all(|run| run.style.link));
        assert_eq!(
            cell[0].link_target.as_deref(),
            Some("https://example.com")
        );
    }

    #[test]
    fn task_marker_is_attached() {
        let src = "- [x] 完成\n- [ ] 未完成\n";
        let blocks = parse_blocks(src);
        let tasks: Vec<bool> = blocks
            .iter()
            .filter_map(|block| block.task.as_ref().map(|task| task.checked))
            .collect();
        assert_eq!(tasks, vec![true, false]);
        let marker = blocks
            .iter()
            .find_map(|block| block.task.as_ref())
            .expect("task");
        assert!(src[marker.source.clone()].contains('['));
    }

    #[test]
    fn word_html_has_inline_table_borders_and_code_breaks() {
        let html = to_word_html("| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n");
        assert!(html.contains("<table border=\"1\""));
        assert!(html.contains("<th style=\"background:#f2f2f2"));
        assert!(html.contains("<br>"));
        assert!(!html.contains("<table border=\"1\"><tr><th"));
    }

    #[test]
    fn word_html_keeps_alignment_and_links() {
        let html = to_word_html(
            "| a | b |\n|:-:|--:|\n| 1 | 2 |\n\n[文档](https://example.com)\n",
        );
        assert!(html.contains("text-align:center"));
        assert!(html.contains("text-align:right"));
        assert!(html.contains("<a href=\"https://example.com\">"));
    }

    #[test]
    fn plain_export_drops_markup() {
        let text = to_plain("# 标题\n\n- 项目\n\n**粗体**\n");
        assert!(text.contains("标题"));
        assert!(text.contains("• 项目") || text.contains("项目"));
        assert!(!text.contains("**"));
    }
}
