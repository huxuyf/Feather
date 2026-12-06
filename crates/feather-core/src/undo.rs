use crate::buffer::Buffer;

/// 单个编辑操作：在 `start` 处把 `removed` 替换成 `inserted`。
#[derive(Debug, Clone)]
pub struct EditOp {
    pub start: usize,
    pub removed: String,
    pub inserted: String,
}

/// 一次可撤销事务（一次按键、一次格式化等）。
#[derive(Debug, Clone)]
pub struct Transaction {
    pub ops: Vec<EditOp>,
    /// 事务前的选择区（anchor, head）
    pub selection_before: (usize, usize),
    /// 事务后的光标位置
    pub selection_after: (usize, usize),
    pub bytes: usize,
}

impl Transaction {
    pub fn new(selection_before: (usize, usize), selection_after: (usize, usize)) -> Self {
        Self {
            ops: Vec::new(),
            selection_before,
            selection_after,
            bytes: 0,
        }
    }

    /// 记录一次「旧文本 → 新文本」替换，必须在真正修改缓冲前调用。
    pub fn record(&mut self, start: usize, removed: String, inserted: String) {
        self.bytes += removed.len() + inserted.len() + 32;
        self.ops.push(EditOp {
            start,
            removed,
            inserted,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// 撤销栈：按字节预算 + 事务数量双限流。
pub struct UndoStack {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    byte_limit: usize,
    max_entries: usize,
    bytes: usize,
}

impl UndoStack {
    pub fn new(byte_limit: usize, max_entries: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            byte_limit,
            max_entries,
            bytes: 0,
        }
    }

    pub fn push(&mut self, tx: Transaction) {
        if tx.is_empty() {
            return;
        }
        self.redo.clear();
        self.bytes += tx.bytes;
        self.undo.push(tx);
        while (self.bytes > self.byte_limit || self.undo.len() > self.max_entries)
            && self.undo.len() > 1
        {
            let dropped = self.undo.remove(0);
            self.bytes = self.bytes.saturating_sub(dropped.bytes);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 最近一次尚未撤销的事务（即刚应用的编辑），供折叠等按编辑量重映射行号。
    pub fn last(&self) -> Option<&Transaction> {
        self.undo.last()
    }

    /// 下一步将被重做的事务。
    pub fn next_redo(&self) -> Option<&Transaction> {
        self.redo.last()
    }

    /// 撤销一步，返回应恢复的选择区。
    pub fn undo(&mut self, buf: &mut Buffer) -> Option<(usize, usize)> {
        let tx = self.undo.pop()?;
        for op in tx.ops.iter().rev() {
            if !op.inserted.is_empty() {
                let end = op.start + op.inserted.len();
                buf.remove(op.start..end);
            }
            if !op.removed.is_empty() {
                buf.insert(op.start, &op.removed);
            }
        }
        self.bytes = self.bytes.saturating_sub(tx.bytes);
        let sel = tx.selection_before;
        self.redo.push(tx);
        Some(sel)
    }

    /// 重做一步，返回应恢复的选择区。
    pub fn redo(&mut self, buf: &mut Buffer) -> Option<(usize, usize)> {
        let tx = self.redo.pop()?;
        for op in tx.ops.iter() {
            if !op.removed.is_empty() {
                let end = op.start + op.removed.len();
                buf.remove(op.start..end);
            }
            if !op.inserted.is_empty() {
                buf.insert(op.start, &op.inserted);
            }
        }
        self.bytes += tx.bytes;
        let sel = tx.selection_after;
        self.undo.push(tx);
        Some(sel)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.bytes = 0;
    }

    /// 大文件降级时缩小预算（§4.3）。
    pub fn set_byte_limit(&mut self, limit: usize) {
        self.byte_limit = limit;
        while self.bytes > self.byte_limit && self.undo.len() > 1 {
            let dropped = self.undo.remove(0);
            self.bytes = self.bytes.saturating_sub(dropped.bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_roundtrip() {
        let mut buf = Buffer::new("hello");
        let mut stack = UndoStack::new(8 * 1024 * 1024, 200);

        let mut tx = Transaction::new((5, 5), (6, 6));
        tx.record(5, String::new(), " world".to_string());
        buf.insert(5, " world");
        stack.push(tx);

        let mut tx = Transaction::new((6, 6), (0, 6));
        tx.record(0, "hello ".to_string(), String::new());
        buf.remove(0..6);
        stack.push(tx);

        assert_eq!(buf.text(), "world");
        let sel = stack.undo(&mut buf).unwrap();
        assert_eq!(sel, (6, 6));
        assert_eq!(buf.text(), "hello world");

        stack.undo(&mut buf);
        assert_eq!(buf.text(), "hello");

        stack.redo(&mut buf);
        assert_eq!(buf.text(), "hello world");
    }
}
