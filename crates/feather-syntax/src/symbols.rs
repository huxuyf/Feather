//! 基于 tree-sitter 的文档符号提取。
//!
//! 只覆盖已内置 grammar 的常见声明节点；未命中时由调用方回退到行扫描。

use crate::language::{grammar_for, LangSpec};
use tree_sitter::{Node, Parser};

/// 符号类型，供 UI 显示与排序使用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Class,
    Struct,
    Interface,
    Trait,
    Enum,
    Impl,
    Module,
    Property,
    Field,
    Constant,
    Type,
    Macro,
    Selector,
    Other,
}

/// 一个可跳转的文档符号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    /// UTF-8 字节偏移。
    pub start_byte: usize,
    /// 0-based 行号。
    pub line: usize,
    /// 符号嵌套深度（0 = 顶层）。
    pub depth: usize,
}

/// 提取文档符号。语言未配置 grammar 或解析失败时返回空列表。
pub fn document_symbols(spec: &LangSpec, text: &str) -> Vec<Symbol> {
    let Some(grammar) = spec.grammar.as_deref() else {
        return Vec::new();
    };
    let Some(language) = grammar_for(grammar) else {
        return Vec::new();
    };
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    visit(tree.root_node(), text, 0, &mut out);
    out
}

fn visit(node: Node<'_>, src: &str, depth: usize, out: &mut Vec<Symbol>) {
    let symbol = symbol_for(node, src);
    let child_depth = if let Some((name, kind)) = symbol {
        out.push(Symbol {
            name,
            kind,
            start_byte: node.start_byte(),
            line: node.start_position().row,
            depth,
        });
        depth + 1
    } else {
        depth
    };
    for index in 0..node.named_child_count() as u32 {
        if let Some(child) = node.named_child(index) {
            visit(child, src, child_depth, out);
        }
    }
}

fn symbol_for(node: Node<'_>, src: &str) -> Option<(String, SymbolKind)> {
    let kind = symbol_kind(node)?;
    let name = node_name(node, src)?;
    Some((name, kind))
}

fn symbol_kind(node: Node<'_>) -> Option<SymbolKind> {
    let kind = node.kind();
    if kind == "variable_declarator" {
        if !top_level_binding(node) {
            return None;
        }
        let value = node.child_by_field_name("value")?;
        return Some(match value.kind() {
            "arrow_function" | "function_expression" | "function" => SymbolKind::Function,
            "class" | "class_expression" => SymbolKind::Class,
            _ => SymbolKind::Constant,
        });
    }
    let kind = match kind {
        "function_definition" | "function_declaration" | "function_item" => {
            if is_method(node) {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        }
        "method_definition" | "method_declaration" | "constructor_declaration"
        | "destructor_declaration" => SymbolKind::Method,
        "class_definition" | "class_declaration" | "record_declaration"
        | "record_struct_declaration" => SymbolKind::Class,
        "struct_item" | "struct_declaration" | "union_item" => SymbolKind::Struct,
        "interface_declaration" => SymbolKind::Interface,
        "trait_item" => SymbolKind::Trait,
        "enum_item" | "enum_declaration" => SymbolKind::Enum,
        "impl_item" => SymbolKind::Impl,
        "mod_item" | "module" | "namespace_declaration" | "namespace_definition" => {
            SymbolKind::Module
        }
        "property_declaration" | "property_definition" | "public_field_definition"
        | "event_declaration" | "event_field_declaration" => SymbolKind::Property,
        "field_declaration" => SymbolKind::Field,
        "const_item" | "static_item" => SymbolKind::Constant,
        "type_item" | "type_alias_declaration" | "type_definition" => SymbolKind::Type,
        "macro_definition" => SymbolKind::Macro,
        "rule_set" => SymbolKind::Selector,
        "delegate_declaration" => SymbolKind::Function,
        _ => return None,
    };
    Some(kind)
}

/// 函数是否位于类/结构体/impl/trait 等容器内。
fn is_method(node: Node<'_>) -> bool {
    let mut parent = node.parent();
    while let Some(current) = parent {
        let kind = current.kind();
        if kind.contains("class")
            || kind.contains("struct")
            || kind.contains("impl")
            || kind.contains("trait")
            || kind.contains("interface")
            || kind.contains("record")
        {
            return true;
        }
        parent = current.parent();
    }
    false
}

/// 只收录顶层（program/module）下的变量声明，避免局部变量污染符号列表。
fn top_level_binding(node: Node<'_>) -> bool {
    let mut parent = node.parent();
    while let Some(current) = parent {
        let kind = current.kind();
        if matches!(kind, "program" | "module" | "source_file" | "document") {
            return true;
        }
        if kind.contains("function")
            || matches!(kind, "statement_block" | "block" | "class_body" | "impl_item")
        {
            return false;
        }
        parent = current.parent();
    }
    false
}

fn node_name(node: Node<'_>, src: &str) -> Option<String> {
    for field in ["name", "declarator", "type", "property", "key", "alias"] {
        if let Some(child) = node.child_by_field_name(field) {
            if let Some(name) = text_of(child, src) {
                return Some(name);
            }
        }
    }
    if node.kind() == "rule_set" {
        let text = node.utf8_text(src.as_bytes()).ok()?;
        let head = text.split('{').next().unwrap_or("").trim();
        if !head.is_empty() {
            return Some(compact(head));
        }
    }
    for index in 0..node.named_child_count() as u32 {
        let Some(child) = node.named_child(index) else {
            continue;
        };
        if matches!(
            child.kind(),
            "identifier"
                | "type_identifier"
                | "property_identifier"
                | "field_identifier"
                | "constant_identifier"
        ) {
            if let Some(name) = text_of(child, src) {
                return Some(name);
            }
        }
    }
    None
}

fn text_of(node: Node<'_>, src: &str) -> Option<String> {
    let text = node.utf8_text(src.as_bytes()).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    let name: String = text.chars().take(80).collect();
    Some(compact(&name))
}

fn compact(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(grammar: &str) -> LangSpec {
        LangSpec {
            grammar: Some(grammar.to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn python_class_and_methods() {
        let src = "class Greeter:\n    def hello(self):\n        pass\n\ndef main():\n    pass\n";
        let symbols = document_symbols(&spec("python"), src);
        let greeter = symbols
            .iter()
            .find(|symbol| symbol.name == "Greeter")
            .expect("缺少类 Greeter");
        assert_eq!(greeter.kind, SymbolKind::Class);
        assert_eq!(greeter.depth, 0);
        let hello = symbols
            .iter()
            .find(|symbol| symbol.name == "hello")
            .expect("缺少方法 hello");
        assert_eq!(hello.kind, SymbolKind::Method);
        assert_eq!(hello.depth, 1);
        let main = symbols
            .iter()
            .find(|symbol| symbol.name == "main")
            .expect("缺少函数 main");
        assert_eq!(main.kind, SymbolKind::Function);
        assert_eq!(main.start_byte, src.find("def main").unwrap());
    }

    #[test]
    fn rust_struct_impl_method() {
        let src = "struct Foo;\nimpl Foo {\n    fn bar(&self) {}\n}\nfn main() {}\n";
        let symbols = document_symbols(&spec("rust"), src);
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "Foo" && symbol.kind == SymbolKind::Struct));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "Foo" && symbol.kind == SymbolKind::Impl));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "bar" && symbol.kind == SymbolKind::Method));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "main" && symbol.kind == SymbolKind::Function));
    }

    #[test]
    fn javascript_class_function_and_arrow_const() {
        let src = "class A { m() {} }\nfunction f() {}\nconst g = () => {};\n";
        let symbols = document_symbols(&spec("javascript"), src);
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "A" && symbol.kind == SymbolKind::Class));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "m" && symbol.kind == SymbolKind::Method));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "f" && symbol.kind == SymbolKind::Function));
        assert!(symbols
            .iter()
            .any(|symbol| symbol.name == "g" && symbol.kind == SymbolKind::Function));
    }

    #[test]
    fn no_grammar_returns_empty() {
        assert!(document_symbols(&LangSpec::default(), "fn main() {}").is_empty());
    }
}
