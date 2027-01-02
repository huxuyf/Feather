//! 非 Markdown 格式的预览内容生成。
//!
//! 统一输出 `feather_md::MdBlock`，复用现有预览窗口的表格、代码块与富文本渲染。

use std::path::Path;

use feather_md::{BlockKind, InlineRun, InlineStyle, MdBlock, TableData};

/// 可由内置预览窗口渲染的格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewFormat {
    Markdown,
    Csv,
    Tsv,
    Json,
    Notebook,
}

const MAX_CSV_ROWS: usize = 1000;
const MAX_CSV_COLS: usize = 20;
const MAX_NOTEBOOK_CELLS: usize = 500;
const MAX_NOTEBOOK_OUTPUTS: usize = 20;

/// 按扩展名优先、语言 id 兜底判断预览格式。
pub fn preview_format(language: &str, path: Option<&Path>) -> Option<PreviewFormat> {
    if let Some(path) = path {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase());
        if let Some(format) = ext.as_deref().and_then(format_for_extension) {
            return Some(format);
        }
        // HTML/SVG 由浏览器渲染，不能再按语言 id 回退到 XML 预览。
        if matches!(ext.as_deref(), Some("html" | "htm" | "xhtml" | "svg")) {
            return None;
        }
    }
    match language.to_ascii_lowercase().as_str() {
        "markdown" => Some(PreviewFormat::Markdown),
        "json" => Some(PreviewFormat::Json),
        // 纯文本（.txt、无扩展名文件、未保存的新文档等）复用 Markdown 解析：
        // 没有标记时按普通段落显示，有标记时按标题/列表/表格等块渲染。
        "plain" => Some(PreviewFormat::Markdown),
        _ => None,
    }
}

fn format_for_extension(ext: &str) -> Option<PreviewFormat> {
    match ext {
        "md" | "markdown" | "mdx" => Some(PreviewFormat::Markdown),
        "csv" => Some(PreviewFormat::Csv),
        "tsv" => Some(PreviewFormat::Tsv),
        "ipynb" => Some(PreviewFormat::Notebook),
        "json" | "jsonc" | "json5" | "geojson" => Some(PreviewFormat::Json),
        _ => None,
    }
}

/// 是否由内置预览窗口显示（HTML/SVG 走浏览器，不在此列）。
pub fn native_previewable(language: &str, path: Option<&Path>) -> bool {
    preview_format(language, path).is_some()
}

/// 生成内置预览窗口使用的块列表。
pub fn build_preview_blocks(
    text: &str,
    language: &str,
    path: Option<&Path>,
) -> Vec<MdBlock> {
    match preview_format(language, path) {
        Some(PreviewFormat::Markdown) => feather_md::parse_blocks(text),
        Some(PreviewFormat::Csv) => csv_blocks(text, ','),
        Some(PreviewFormat::Tsv) => csv_blocks(text, '\t'),
        Some(PreviewFormat::Json) => json_blocks(text, path),
        Some(PreviewFormat::Notebook) => notebook_blocks(text),
        None => Vec::new(),
    }
}

fn empty_block(text: &str) -> MdBlock {
    paragraph(text)
}

fn block(kind: BlockKind, text: String) -> MdBlock {
    let runs = if text.is_empty() {
        Vec::new()
    } else {
        vec![InlineRun {
            text: text.clone(),
            style: InlineStyle::default(),
            link_target: None,
        }]
    };
    MdBlock {
        kind,
        text,
        runs,
        source: 0..0,
        table: None,
        task: None,
    }
}

fn paragraph(text: impl Into<String>) -> MdBlock {
    let text = text.into();
    block(BlockKind::Paragraph, text)
}

fn code_block(lang: &str, text: &str) -> MdBlock {
    MdBlock {
        kind: BlockKind::Code(lang.to_string()),
        text: text.to_string(),
        runs: Vec::new(),
        source: 0..0,
        table: None,
        task: None,
    }
}

fn rule_block() -> MdBlock {
    MdBlock {
        kind: BlockKind::Rule,
        text: String::new(),
        runs: Vec::new(),
        source: 0..0,
        table: None,
        task: None,
    }
}

fn csv_blocks(text: &str, delimiter: char) -> Vec<MdBlock> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rows = parse_delimited(text, delimiter);
    if rows.is_empty() {
        return vec![empty_block("空文件")];
    }
    let mut truncated = rows.len() > MAX_CSV_ROWS;
    let width = rows
        .iter()
        .map(|row| row.len())
        .max()
        .unwrap_or(0)
        .min(MAX_CSV_COLS);
    if rows.iter().any(|row| row.len() > MAX_CSV_COLS) {
        truncated = true;
    }
    let take = rows.len().min(MAX_CSV_ROWS);
    let mut out_rows = rows.into_iter().take(take);
    let mut header: Vec<Vec<InlineRun>> = out_rows
        .next()
        .unwrap_or_default()
        .into_iter()
        .take(width)
        .map(|cell| vec![inline_run(cell)])
        .collect();
    while header.len() < width {
        header.push(vec![inline_run(String::new())]);
    }
    let mut body = Vec::new();
    for row in out_rows {
        let mut cells: Vec<Vec<InlineRun>> = row
            .into_iter()
            .take(width)
            .map(|cell| vec![inline_run(cell)])
            .collect();
        while cells.len() < width {
            cells.push(vec![InlineRun {
                text: String::new(),
                style: InlineStyle::default(),
                link_target: None,
            }]);
        }
        body.push(cells);
    }
    let mut blocks = vec![MdBlock {
        kind: BlockKind::Table,
        text: String::new(),
        runs: Vec::new(),
        source: 0..0,
        table: Some(TableData {
            header,
            rows: body,
            aligns: Vec::new(),
        }),
        task: None,
    }];
    if truncated {
        blocks.push(paragraph(format!(
            "表格较大，仅显示前 {MAX_CSV_ROWS} 行 / {MAX_CSV_COLS} 列"
        )));
    }
    blocks
}

fn inline_run(text: String) -> InlineRun {
    InlineRun {
        text,
        style: InlineStyle::default(),
        link_target: None,
    }
}

/// 基础 RFC 4180 解析：支持引号、双写引号与引号内换行。
fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => quoted = true,
            c if c == delimiter => {
                row.push(std::mem::take(&mut field));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                if rows.len() > MAX_CSV_ROWS {
                    break;
                }
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                if rows.len() > MAX_CSV_ROWS {
                    break;
                }
            }
            _ => field.push(ch),
        }
    }
    if rows.len() <= MAX_CSV_ROWS && (!field.is_empty() || !row.is_empty()) {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn json_blocks(text: &str, path: Option<&Path>) -> Vec<MdBlock> {
    const MAX_PRETTY_BYTES: usize = 2 * 1024 * 1024;
    if text.len() > MAX_PRETTY_BYTES {
        return vec![code_block("json", text)];
    }
    let ext = path
        .and_then(|path| path.extension())
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // JSONC / JSON5 允许注释，直接按源码高亮，避免误报解析错误。
    if ext == "jsonc" || ext == "json5" {
        return vec![code_block("json", text)];
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) => match serde_json::to_string_pretty(&value) {
            Ok(pretty) => vec![code_block("json", &pretty)],
            Err(_) => vec![code_block("json", text)],
        },
        Err(err) => vec![
            paragraph(format!("JSON 解析失败：{err}")),
            code_block("json", text),
        ],
    }
}

fn notebook_blocks(text: &str) -> Vec<MdBlock> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(text) else {
        return vec![
            paragraph("Notebook 解析失败：不是有效的 JSON"),
            code_block("json", text),
        ];
    };
    let Some(cells) = root.get("cells").and_then(|cells| cells.as_array()) else {
        return vec![paragraph("Notebook 中没有 cells 数组")];
    };
    if cells.is_empty() {
        return vec![paragraph("空 Notebook")];
    }
    let mut blocks = Vec::new();
    for cell in cells.iter().take(MAX_NOTEBOOK_CELLS) {
        let kind = cell
            .get("cell_type")
            .and_then(|kind| kind.as_str())
            .unwrap_or("");
        let source = notebook_text(cell.get("source"));
        match kind {
            "markdown" => {
                let mut parsed = feather_md::parse_blocks(&source);
                for block in &mut parsed {
                    block.source = 0..0;
                    block.task = None;
                }
                blocks.extend(parsed);
            }
            "code" => {
                let language = cell
                    .get("metadata")
                    .and_then(|meta| meta.get("kernelspec"))
                    .and_then(|spec| spec.get("language"))
                    .and_then(|lang| lang.as_str())
                    .unwrap_or("python");
                blocks.push(code_block(language, &source));
                if let Some(outputs) = cell.get("outputs").and_then(|out| out.as_array()) {
                    for output in outputs.iter().take(MAX_NOTEBOOK_OUTPUTS) {
                        if let Some(text) = notebook_output_text(output) {
                            if !text.trim().is_empty() {
                                blocks.push(code_block("", &text));
                            }
                        }
                    }
                }
            }
            "raw" => blocks.push(code_block("", &source)),
            _ => {}
        }
        blocks.push(rule_block());
    }
    if blocks.is_empty() {
        blocks.push(paragraph("Notebook 中没有可显示的内容"));
    }
    blocks
}

fn notebook_text(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Array(lines)) => lines
            .iter()
            .filter_map(|line| line.as_str())
            .collect::<String>(),
        _ => String::new(),
    }
}

fn notebook_output_text(output: &serde_json::Value) -> Option<String> {
    if let Some(text) = output.get("text") {
        let text = notebook_text(Some(text));
        if !text.is_empty() {
            return Some(text);
        }
    }
    if let Some(data) = output.get("data") {
        let text = notebook_text(data.get("text/plain"));
        if !text.is_empty() {
            return Some(text);
        }
    }
    let error = output.get("ename").and_then(|name| name.as_str()).unwrap_or("");
    let value = output.get("evalue").and_then(|value| value.as_str()).unwrap_or("");
    if !error.is_empty() || !value.is_empty() {
        return Some(format!("{error}: {value}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn path(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    #[test]
    fn detects_preview_formats() {
        assert_eq!(
            preview_format("plain", Some(&path("a.csv"))),
            Some(PreviewFormat::Csv)
        );
        assert_eq!(
            preview_format("plain", Some(&path("a.ipynb"))),
            Some(PreviewFormat::Notebook)
        );
        assert!(preview_format("plain", Some(&path("a.svg"))).is_none());
        assert!(
            preview_format("xml", Some(&path("a.svg"))).is_none(),
            "SVG 不能按 XML 语言回退到内置预览"
        );
        assert!(preview_format("html", Some(&path("a.html"))).is_none());
        // 纯文本统一按 Markdown 预览：.txt、无扩展名、未保存的新文档。
        assert_eq!(
            preview_format("plain", Some(&path("a.txt"))),
            Some(PreviewFormat::Markdown)
        );
        assert_eq!(
            preview_format("plain", Some(&path("README"))),
            Some(PreviewFormat::Markdown)
        );
        assert_eq!(preview_format("plain", None), Some(PreviewFormat::Markdown));
    }

    #[test]
    fn plain_text_uses_markdown_blocks() {
        // 无标记的纯文本按段落显示（Markdown 语义：单个换行折叠为空格）。
        let blocks = build_preview_blocks("第一行\n第二行", "plain", None);
        assert_eq!(blocks.len(), 1);
        assert!(matches!(blocks[0].kind, BlockKind::Paragraph));
        assert_eq!(blocks[0].text, "第一行 第二行");

        // 带 Markdown 标记的 .txt 同样按块渲染。
        let blocks = build_preview_blocks("# 标题\n- 项目", "plain", Some(&path("a.txt")));
        assert!(blocks
            .iter()
            .any(|block| matches!(block.kind, BlockKind::Heading(1))));
        assert!(blocks
            .iter()
            .any(|block| matches!(block.kind, BlockKind::ListItem { .. })));
    }

    #[test]
    fn config_formats_are_not_previewed() {
        for (language, name) in [
            ("xml", "a.xml"),
            ("yaml", "a.yaml"),
            ("toml", "a.toml"),
            ("ini", "a.ini"),
        ] {
            assert!(
                preview_format(language, Some(&path(name))).is_none(),
                "{name} 不应再提供源码式预览"
            );
        }
    }

    #[test]
    fn csv_handles_quotes_and_newlines() {
        let rows = parse_delimited("a,b\n\"x,y\",\"line1\nline2\"\n", ',');
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][0], "x,y");
        assert_eq!(rows[1][1], "line1\nline2");
    }

    #[test]
    fn csv_builds_table_block() {
        let blocks = build_preview_blocks("a,b\n1,2\n", "plain", Some(&path("a.csv")));
        assert_eq!(blocks.len(), 1);
        let table = blocks[0].table.as_ref().expect("应生成表格");
        assert_eq!(table.header.len(), 2);
        assert_eq!(table.rows.len(), 1);
        assert_eq!(table.rows[0][1][0].text, "2");
    }

    #[test]
    fn json_is_pretty_printed() {
        let blocks = build_preview_blocks(r#"{"a":1}"#, "json", Some(&path("a.json")));
        assert!(matches!(blocks[0].kind, BlockKind::Code(_)));
        assert!(blocks[0].text.contains("\n  \"a\": 1"));
    }

    #[test]
    fn notebook_splits_markdown_and_code() {
        let text = r##"{
          "cells": [
            {"cell_type":"markdown","source":["# Title\n","text"]},
            {"cell_type":"code","source":["print(1)"],"outputs":[{"output_type":"stream","text":["1\n"]}]}
          ]
        }"##;
        let blocks = build_preview_blocks(text, "plain", Some(&path("a.ipynb")));
        assert!(blocks.iter().any(|block| matches!(block.kind, BlockKind::Heading(1))));
        assert!(blocks
            .iter()
            .any(|block| matches!(&block.kind, BlockKind::Code(lang) if lang == "python")));
        assert!(blocks.iter().any(|block| block.text == "1\n"));
    }

}
