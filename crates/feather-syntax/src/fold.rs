//! 基于 tree-sitter 的可折叠区块：函数/类/控制流等带主体的节点、多行字面量与注释。
//!
//! 节点类型按通用规则匹配（与 `symbols.rs` 一样不逐语言定制），所以只覆盖类型名
//! 落入下表的节点；没有语法树或类型未命中的语言，由调用方退回词法折叠。

use tree_sitter::Node;

/// 带花括号或缩进主体的节点。主体独占一行时（Allman 风格的 `{`、Python 的缩进体），
/// 折叠起点提到上方的声明行。
const BODY_KINDS: &[&str] = &[
    "block",
    "statement_block",
    "declaration_list",
    "field_declaration_list",
    "enum_variant_list",
    "enum_member_declaration_list",
    "use_list",
    "match_block",
    "class_body",
    "switch_body",
    "interface_body",
    "enum_body",
    "accessor_list",
    "compound_statement",
    "do_group",
    "subshell",
];

/// 本身就是区块的节点：起点是节点首行，闭合行是节点末行。
const CONTAINER_KINDS: &[&str] = &[
    "object",
    "array",
    "dictionary",
    "template_string",
    "object_type",
    "initializer_expression",
    "element",
    "script_element",
    "style_element",
    "jsx_element",
    "case_item",
    "case_statement",
    "token_tree",
    "ordered_field_declaration_list",
];

/// Python 独有的多行字面量；`list` 在 bash 里是命令序列，不能进通用表。
const PYTHON_LITERALS: &[&str] = &["list", "set", "tuple"];

/// 主体的父节点名里含有这些片段才算「声明头」。主体节点自身、`expression_statement`
/// 这类并列容器都不算：它们上方那行可能是兄弟语句，不是声明头。
const HEADER_PARTS: &[&str] = &[
    "definition",
    "declaration",
    "statement",
    "clause",
    "item",
    "expression",
    "function",
    "arm",
    "rule",
    "lambda",
];

const NOT_HEADERS: &[&str] = &[
    "expression_statement",
    "sequence_expression",
    "parenthesized_expression",
    "variable_declarator",
    "pair",
];

/// 语法树给出的可折叠区块 `(起始行, 闭合行)`，未排序。
/// `grammar` 是语言配置里的语法名，用于少数语言专属的类型。
pub fn tree_fold_ranges(root: Node<'_>, src: &[u8], grammar: Option<&str>) -> Vec<(usize, usize)> {
    let python_literals = grammar == Some("python");
    let mut ranges = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kind = node.kind();
        let body = BODY_KINDS.contains(&kind);
        let container =
            CONTAINER_KINDS.contains(&kind) || (python_literals && PYTHON_LITERALS.contains(&kind));
        let literal = kind.contains("comment")
            || (kind.contains("string") && !kind.ends_with("_content") && !kind.ends_with("_fragment"));
        // HTML 元素：只有带闭合标签的才是容器，空元素与自闭合标签不折叠
        let element = kind == "element" && has_end_tag(node);
        if body || container || literal || element {
            if let Some(range) = fold_range(node, src, body) {
                ranges.push(range);
            }
        }
        for index in (0..node.named_child_count()).rev() {
            if let Some(child) = node.named_child(index as u32) {
                stack.push(child);
            }
        }    }
    ranges
}

fn has_end_tag(node: Node<'_>) -> bool {
    let count = node.named_child_count();
    count > 0
        && node
            .named_child(count as u32 - 1)
            .is_some_and(|child| child.kind() == "end_tag")
}
fn fold_range(node: Node<'_>, src: &[u8], body: bool) -> Option<(usize, usize)> {
    let mut start = node.start_position().row;
    let mut end = node.end_position().row;
    // 节点连带行尾换行符、恰好结束在下一行行首时，末行回退一行
    if node.end_position().column == 0 && end > start {
        end -= 1;
    }
    // 只有一行的节点没有可折叠的内容；一行主体也不把上方的注释/空行卷进来
    if end <= start {
        return None;
    }
    if body && starts_line(node, src) {
        if let Some(parent) = node.parent() {
            let floor = parent.start_position().row;
            if floor < start && is_header(parent.kind()) {
                start = header_row(src, node.start_byte(), start, parent);
            }
        }
    }
    // 起点提到声明行后至少还要有一行可隐藏
    (end >= start + 2).then_some((start, end))
}

fn is_header(kind: &str) -> bool {
    !BODY_KINDS.contains(&kind)
        && !NOT_HEADERS.contains(&kind)
        && HEADER_PARTS.iter().any(|part| kind.contains(part))
}

/// 节点之前、同一行内只有空白。
fn starts_line(node: Node<'_>, src: &[u8]) -> bool {
    src[line_start(src, node.start_byte())..node.start_byte()]
        .iter()
        .all(|byte| byte.is_ascii_whitespace())
}

fn line_start(src: &[u8], pos: usize) -> usize {
    src[..pos].iter().rposition(|&byte| byte == b'\n').map(|at| at + 1).unwrap_or(0)
}

/// 主体独占一行时的折叠起点：主体上方最近的非空行，不低于父节点首行。
/// 两者之间的几行完全不含花括号时，它们都是声明头的延续（`extends`、`where`、
/// 约束子句），直接取父节点首行。
fn header_row(src: &[u8], body_start: usize, body_row: usize, parent: Node<'_>) -> usize {
    let floor = parent.start_position().row;
    let parent_line = line_start(src, parent.start_byte());
    let mut cursor = line_start(src, body_start);
    let mut row = body_row;
    // 最近非空行的行首；一路空到父节点首行时保持父节点所在行的行首
    let mut nearest = parent_line;
    while row > floor && cursor > 0 {
        let newline = cursor - 1;
        let prev_start = line_start(src, newline);
        row -= 1;
        if !src[prev_start..newline].iter().all(|byte| byte.is_ascii_whitespace()) {
            nearest = prev_start;
            break;
        }
        cursor = prev_start;
    }
    let header = &src[parent_line..nearest];
    if header.contains(&b'{') || header.contains(&b'}') {
        row
    } else {
        floor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::grammar_for;
    use feather_core::fold::normalize;
    use tree_sitter::Parser;

    fn ranges(grammar: &str, src: &str) -> Vec<(usize, usize)> {
        let mut parser = Parser::new();
        parser.set_language(&grammar_for(grammar).unwrap()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        let mut out = tree_fold_ranges(tree.root_node(), src.as_bytes(), Some(grammar));
        normalize(&mut out);
        out
    }

    // Python 的主体是缩进块：三角落在 def/class/if 行，空行与注释行不影响。
    #[test]
    fn python_lifts_indented_body_to_the_header_line() {
        let src = "class A:\n    \"\"\"Doc.\n\n    More.\n    \"\"\"\n    def m(self):\n        if x:\n            # why\n            return 1\n        return 2\n";
        // 类主体提到 class 行；docstring 是多行字符串；方法主体提到 def 行；单行 if 体不折叠
        assert_eq!(ranges("python", src), vec![(0, 9), (1, 4), (5, 9)]);
    }

    // 只有两行主体的块（类里只有一个方法）也要能折；单行主体的 if 不折，
    // 也不把它上方的注释行卷进来。
    #[test]
    fn two_line_body_still_folds() {
        assert_eq!(
            ranges("python", "class A:\n    def m(self):\n        pass\n"),
            vec![(0, 2)]
        );
        assert_eq!(
            ranges("python", "if x:\n    # why\n    return 1\n"),
            Vec::<(usize, usize)>::new()
        );
    }

    // Allman 风格的 `{` 独占一行：起点提到上方的声明行。
    #[test]
    fn brace_bodies_lift_to_declaration_line() {
        let rust = "impl Foo\n{\n    fn new() -> u32 {\n        let x = unsafe {\n            1\n        };\n        x\n    }\n}\n";
        assert_eq!(ranges("rust", rust), vec![(0, 8), (2, 7), (3, 5)]);

        let csharp = "namespace Ns\n{\n    class C\n    {\n        public int P\n        {\n            get\n            {\n                return 1;\n            }\n        }\n    }\n}\n";
        assert_eq!(ranges("csharp", csharp), vec![(0, 12), (2, 11), (4, 10), (6, 9)]);
    }

    // `else` 独占一行：上方最近的非空行是 else，不是更上面的 if。
    #[test]
    fn else_block_on_its_own_line_starts_at_else() {
        let src = "function foo(a) {\n  if (a) {\n    return 1;\n  }\n  else\n  {\n    return 3;\n  }\n}\n";
        assert_eq!(ranges("javascript", src), vec![(0, 8), (1, 3), (4, 7)]);
    }

    // 声明头自己跨行（extends 子句）：中间没有花括号，取父节点首行。
    #[test]
    fn multi_line_header_folds_from_its_first_line() {
        let src = "class A\n  extends B\n{\n  m() {}\n}\n";
        assert_eq!(ranges("javascript", src), vec![(0, 4)]);
    }

    // 多行字面量与注释：起点是节点首行，闭合行是末行。
    #[test]
    fn literals_and_comments_fold_in_place() {
        let rust = "fn main() {\n    let s = r#\"\n{}\n\"#;\n    /* doc\n       comment\n       end */\n    // one\n    // two\n    // three\n}\n";
        // 原始字符串与块注释可折叠；逐行的行注释各自只有一行，不折叠
        assert_eq!(ranges("rust", rust), vec![(0, 10), (1, 3), (4, 6)]);
        assert_eq!(ranges("json", "[\n  {\n    \"a\": 1\n  }\n]\n"), vec![(0, 4), (1, 3)]);
    }

    // 空元素连带行尾换行符跨两行，不算区块；带闭合标签的元素才折叠。
    #[test]
    fn html_folds_only_elements_with_end_tag() {
        let src = "<div>\n  <img src=\"x\">\n  <span>y</span>\n</div>\n";
        assert_eq!(ranges("html", src), vec![(0, 3)]);
    }

    // `list` 只在 Python 里是字面量。
    #[test]
    fn python_only_literals_do_not_leak_into_other_grammars() {
        let src = "x = [\n    1,\n]\n";
        assert_eq!(ranges("python", src), vec![(0, 2)]);
        assert_eq!(ranges("bash", "a\n(\n  b\n)\n"), vec![(1, 3)]);
    }

    #[test]
    fn bash_blocks_and_case_fold() {
        let src = "f() {\n  for i in 1 2; do\n    echo $i\n  done\n  case $1 in\n    a)\n      echo a\n      ;;\n  esac\n}\n";
        assert_eq!(ranges("bash", src), vec![(0, 9), (1, 3), (4, 8), (5, 7)]);
    }
}
