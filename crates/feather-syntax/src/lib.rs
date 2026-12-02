//! 语法高亮：tree-sitter 增量解析 + 配置驱动的保底着色。

pub mod highlight;
pub mod language;

pub use highlight::{EditInfo, HighlightSpan, Style, Syntax};
pub use language::{
    LangAssociation, LangKind, LangSettings, LangSpec, LanguageRegistry, RegexRule,
};
