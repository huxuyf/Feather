//! Feather 编辑内核：文本缓冲、行索引、撤销事务、编码、设置与查找。
//!
//! 该 crate 不依赖任何 Windows API，可在 Linux CI 上直接跑单测。

pub mod blockedit;
pub mod bracket_match;
pub mod buffer;
pub mod document;
pub mod encoding;
pub mod fold;
pub mod format;
pub mod fuzzy;
pub mod mdformat;
pub mod nav;
pub mod search;
pub mod selection;
pub mod settings;
pub mod snippet;
pub mod stats;
pub mod undo;
pub mod wrap;

pub use buffer::Buffer;
pub use document::Document;
pub use encoding::{decode, decode_as, encode, encode_checked, DecodedFile, Encoding, Eol};
pub use format::FormatSpec;
pub use fuzzy::fuzzy_score;
pub use mdformat::{FormatEdit, FormatKind};
pub use search::{search_all, SearchOptions};
pub use selection::Selection;
pub use settings::{canonical_combo, Association, EffectiveEditor, LanguageOverride, Settings};
pub use snippet::{SnippetExpansion, SnippetStop, VariableContext};
pub use stats::{text_stats, TextStats};
pub use undo::{EditOp, Transaction, UndoStack};
