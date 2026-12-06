use std::path::PathBuf;
use std::time::SystemTime;

use crate::buffer::Buffer;
use crate::encoding::{encode, DecodedFile, Encoding, Eol};
use crate::selection::Selection;
use crate::undo::{Transaction, UndoStack};

/// 一个打开中的文档（对应一个标签页）。
pub struct Document {
    pub buffer: Buffer,
    pub undo: UndoStack,
    pub path: Option<PathBuf>,
    pub encoding: Encoding,
    pub eol: Eol,
    /// tree-sitter 语言名（由 feather-syntax 按扩展名判定）。
    pub language: String,
    pub readonly: bool,
    pub uncertain_encoding: bool,
    pub file_mtime: Option<SystemTime>,
    pub file_size: u64,
    saved_generation: u64,
    /// 命名序号，未命名标签页使用（无标题-1 …）
    pub untitled_index: usize,
}

impl Document {
    pub fn new_untitled(index: usize) -> Self {
        let buffer = Buffer::new("");
        let saved_generation = buffer.generation();
        Self {
            buffer,
            undo: UndoStack::new(8 * 1024 * 1024, 200),
            path: None,
            encoding: Encoding::Utf8,
            eol: Eol::CrLf,
            language: "plain".to_string(),
            readonly: false,
            uncertain_encoding: false,
            file_mtime: None,
            file_size: 0,
            saved_generation,
            untitled_index: index,
        }
    }

    pub fn from_decoded(decoded: DecodedFile, path: Option<PathBuf>, index: usize) -> Self {
        let buffer = Buffer::new(&decoded.text);
        let saved_generation = buffer.generation();
        let budget = match buffer.len() {
            n if n > 8 * 1024 * 1024 => 2 * 1024 * 1024,
            _ => 8 * 1024 * 1024,
        };
        let mtime = path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        let file_size = path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        Self {
            buffer,
            undo: UndoStack::new(budget, 200),
            path,
            encoding: decoded.encoding,
            eol: decoded.eol,
            language: "plain".to_string(),
            readonly: false,
            uncertain_encoding: decoded.uncertain,
            file_mtime: mtime,
            file_size,
            saved_generation,
            untitled_index: index,
        }
    }

    pub fn from_text(text: String, path: Option<PathBuf>, index: usize) -> Self {
        let buffer = Buffer::new(&text);
        let saved_generation = buffer.generation();
        Self {
            buffer,
            undo: UndoStack::new(8 * 1024 * 1024, 200),
            path,
            encoding: Encoding::Utf8,
            eol: crate::encoding::detect_eol(&text),
            language: "plain".to_string(),
            readonly: false,
            uncertain_encoding: false,
            file_mtime: None,
            file_size: 0,
            saved_generation,
            untitled_index: index,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.generation() != self.saved_generation
    }

    pub fn mark_saved(&mut self, mtime: Option<SystemTime>, size: u64) {
        self.saved_generation = self.buffer.generation();
        self.file_mtime = mtime;
        self.file_size = size;
    }

    /// 标记为未保存状态（用于恢复临时快照）。
    pub fn mark_unsaved(&mut self) {
        self.saved_generation = self.buffer.generation().wrapping_sub(1);
    }

    pub fn text(&self) -> String {
        self.buffer.text()
    }

    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("无标题-{}", self.untitled_index))
    }

    pub fn encoded_bytes(&self) -> Vec<u8> {
        encode(&self.buffer.text(), self.encoding)
    }

    /// 用一次事务替换 `range` 为 `new_text`。返回新光标位置。
    pub fn edit(&mut self, selection_before: Selection, range: (usize, usize), new_text: &str) -> Selection {
        let (start, end) = range;
        let start = self.buffer.floor_char_boundary(start);
        let end = self.buffer.ceil_char_boundary(end).max(start);
        // 插入点落在 CRLF 缝隙（`\r` 与 `\n` 之间）时吸附到 `\r` 之前：光标显示
        // 在上一行行尾，直接插进换行符内部会把一行拆成两行（单独 CR 也算换行）。
        let (start, end) = if start == end {
            let at = self.buffer.snap_out_of_crlf(start, false);
            (at, at)
        } else {
            (start, end)
        };
        let removed = self.buffer.byte_slice(start, end);
        if removed == new_text {
            return selection_before;
        }
        let mut tx = Transaction::new(
            (selection_before.anchor, selection_before.head),
            (start + new_text.len(), start + new_text.len()),
        );
        tx.record(start, removed, new_text.to_string());
        if end > start {
            self.buffer.remove(start..end);
        }
        if !new_text.is_empty() {
            self.buffer.insert(start, new_text);
        }
        self.undo.push(tx);
        Selection::new(start + new_text.len())
    }

    /// 把多个编辑操作合并为一个撤销事务后应用。
    ///
    /// `edits` 使用原始坐标（升序或降序均可），内部按起始位置降序应用：
    /// 先改右侧，再改左侧，左侧编辑不会影响右侧坐标；撤销时反向按升序回滚。
    pub fn edit_many(
        &mut self,
        selection_before: Selection,
        mut edits: Vec<(usize, usize, String)>,
        selection_after: Selection,
    ) -> Selection {
        edits.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
        let mut tx = Transaction::new(
            (selection_before.anchor, selection_before.head),
            (selection_after.anchor, selection_after.head),
        );
        for (start, end, inserted) in edits {
            let start = self.buffer.floor_char_boundary(start);
            let end = self
                .buffer
                .ceil_char_boundary(end)
                .max(start)
                .min(self.buffer.len());
            let removed = self.buffer.byte_slice(start, end);
            if removed == inserted {
                continue;
            }
            tx.record(start, removed, inserted.clone());
            if end > start {
                self.buffer.remove(start..end);
            }
            if !inserted.is_empty() {
                self.buffer.insert(start, &inserted);
            }
        }
        if !tx.is_empty() {
            self.undo.push(tx);
        }
        selection_after
    }

    /// 以选区为输入插入文本（替换选区）。
    pub fn insert_text(&mut self, sel: Selection, text: &str) -> Selection {
        self.edit(sel, sel.range(), text)
    }

    /// 整篇替换（格式化、重载）。
    pub fn replace_all_text(&mut self, sel: Selection, text: &str) -> Selection {
        self.edit(sel, (0, self.buffer.len()), text)
    }

    pub fn undo(&mut self) -> Option<Selection> {
        let pos = self.undo.undo(&mut self.buffer)?;
        Some(Selection::with_anchor(pos.0, pos.1))
    }

    pub fn redo(&mut self) -> Option<Selection> {
        let pos = self.undo.redo(&mut self.buffer)?;
        Some(Selection::with_anchor(pos.0, pos.1))
    }

    /// 根据文件大小应用降级策略（§4.3），返回是否启用高亮。
    pub fn highlight_enabled(&self, limit_mb: usize) -> bool {
        self.buffer.len() <= limit_mb * 1024 * 1024
    }

    pub fn is_large(&self) -> bool {
        self.buffer.len() >= 8 * 1024 * 1024
    }

    pub fn is_huge(&self) -> bool {
        self.buffer.len() > 200 * 1024 * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_inside_crlf_keeps_line_count() {
        // 光标若停在 CRLF 缝隙（偏移 3），输入应落到 `\r` 之前——即回车键之前的
        // 行尾，而不是插进换行符里把一行拆成两行（单独 CR 会被当作换行）。
        let mut doc = Document::from_text("ab\r\ncd".to_string(), None, 1);
        assert!(doc.buffer.inside_crlf(3));
        let sel = doc.edit(Selection::new(3), (3, 3), "。");
        assert_eq!(doc.text(), "ab。\r\ncd");
        assert_eq!(doc.buffer.line_count(), 2);
        assert_eq!(doc.buffer.line_string(0), "ab。");
        assert_eq!(sel.head, 5, "光标落在插入文本之后");
        // 撤销后回到原文本与插入前光标。
        assert_eq!(doc.undo(), Some(Selection::with_anchor(3, 3)));
        assert_eq!(doc.text(), "ab\r\ncd");
    }

    #[test]
    fn edit_many_merges_into_one_undo_step() {
        let mut doc = Document::from_text("a\nb\nc".to_string(), None, 1);
        let sel = Selection::with_anchor(2, 5);
        let block = crate::blockedit::indent_lines(&doc.buffer, sel, 2, true);
        assert_eq!(block.edits.len(), 2);
        doc.edit_many(sel, block.edits, block.selection);
        assert_eq!(doc.text(), "a\n  b\n  c");
        assert!(doc.undo.can_undo());
        let _ = doc.undo();
        assert_eq!(doc.text(), "a\nb\nc");
        assert!(!doc.undo.can_undo());
    }
}
