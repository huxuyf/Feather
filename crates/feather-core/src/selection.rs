/// 选择区：`anchor` 为固定端，`head` 为光标端（字节偏移）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
    /// 上下移动时保留的目标列（以字节列近似），保证「列意图」。
    pub goal_col: Option<usize>,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            anchor: 0,
            head: 0,
            goal_col: None,
        }
    }
}

impl Selection {
    pub fn new(head: usize) -> Self {
        Self {
            anchor: head,
            head,
            goal_col: None,
        }
    }

    pub fn with_anchor(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            goal_col: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn range(&self) -> (usize, usize) {
        (self.start(), self.end())
    }

    pub fn collapse_to(&mut self, offset: usize) {
        self.anchor = offset;
        self.head = offset;
        self.goal_col = None;
    }

    pub fn select_to(&mut self, offset: usize) {
        self.head = offset;
        self.goal_col = None;
    }
}

/// 判断是否为单词字符（字母/数字/下划线，Unicode 感知）。
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
