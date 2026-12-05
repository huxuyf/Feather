//! 内置插件与 prelude 偏移换算的回归测试。
//!
//! 背景：快照 cursor/sel 与 replaceRange/setSelection/decorations 的偏移
//! 契约是 UTF-8 字节（docs/plugin-api.md），但 prelude 的 pos/lineOf 曾按
//! JS `.length`（UTF-16 码元）累加，插件里也普遍用 `getText().slice` 解释
//! 字节偏移——纯 ASCII 文档两者相等、全部正常，含中文文档则算错范围：
//! sort-lines/md-table-align 可损坏文档，
//! line-ops 的复制行/increment-number 功能失效，todo-highlight 错位。
//! 本文件用仓库 `plugins/` 下的真实插件 + 含中文快照锁定修复后行为。
//! （smart-home / trim-trailing-space 已并入内核原生实现，不再有对应插件，
//! 其行为由 feather-app 的单元测试锁定。）

use feather_plugin::{HostEvent, PluginHost, PluginOp, PluginSnapshot, SelectionInfo};

fn plugins_dir() -> std::path::PathBuf {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.join("plugins")
}

fn snap(
    text: &str,
    lines: Vec<&str>,
    cursor: usize,
    sel: Option<(usize, usize)>,
) -> PluginSnapshot {
    PluginSnapshot {
        text: text.to_string(),
        lines: lines.into_iter().map(String::from).collect(),
        sel: sel.map(|(start, end)| SelectionInfo {
            start,
            end,
            empty: start == end,
        }),
        cursor,
        eol: "\n".to_string(),
        language: "markdown".to_string(),
        ..Default::default()
    }
}

fn wait_loaded(host: &PluginHost) -> Vec<feather_plugin::PluginInfo> {
    for _ in 0..200 {
        for ev in host.poll() {
            if let HostEvent::Loaded(infos) = ev {
                return infos;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    panic!("插件加载超时");
}

fn run_cmd(host: &PluginHost, plugin: &str, cmd: &str, snapshot: PluginSnapshot) -> Vec<PluginOp> {
    host.execute(plugin, cmd, snapshot);
    for _ in 0..300 {
        for ev in host.poll() {
            match ev {
                HostEvent::Ops { plugin: p, ops, .. } if p == plugin => return ops,
                HostEvent::Error { plugin: p, message } if p == plugin => {
                    panic!("插件 {plugin} 执行出错: {message}");
                }
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("插件 {plugin} 命令 {cmd} 执行超时");
}

fn replace_of(ops: &[PluginOp]) -> Option<(usize, usize, &str)> {
    ops.iter().find_map(|o| match o {
        PluginOp::Replace { a, b, text } => Some((*a, *b, text.as_str())),
        _ => None,
    })
}

fn notify_msg(ops: &[PluginOp]) -> Option<String> {
    ops.iter().find_map(|o| match o {
        PluginOp::Notify { msg, .. } => Some(msg.clone()),
        _ => None,
    })
}

fn status_text_of(ops: &[PluginOp]) -> Option<String> {
    ops.iter().find_map(|o| match o {
        PluginOp::Status { text, .. } => Some(text.clone()),
        _ => None,
    })
}

fn wait_ops(host: &PluginHost, plugin: &str) -> Vec<PluginOp> {
    for _ in 0..300 {
        for ev in host.poll() {
            if let HostEvent::Ops { plugin: p, ops, .. } = ev {
                if p == plugin {
                    return ops;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("插件 {plugin} 事件未产生操作");
}

#[test]
fn all_loaded_without_error() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    let infos = wait_loaded(&host);
    let ids: Vec<&str> = infos.iter().map(|i| i.id.as_str()).collect();
    for id in [
        "increment-number",
        "insert-date",
        "line-ops",
        "md-table-align",
        "sel-tools",
        "todo-highlight",
        "word-count",
    ] {
        let info = infos
            .iter()
            .find(|i| i.id == id)
            .unwrap_or_else(|| panic!("缺少插件 {id}，实际: {ids:?}"));
        assert!(info.error.is_none(), "插件 {id} 加载报错: {:?}", info.error);
        assert!(!info.commands.is_empty(), "插件 {id} 未注册任何命令");
        // 声明了显示名的命令应带回中文名，供「插件」菜单使用。
        if id == "line-ops" {
            assert_eq!(
                info.command_labels.get("sort-lines").map(|s| s.as_str()),
                Some("排序选中行")
            );
            assert_eq!(
                info.command_bindings.get("join-lines").map(|s| s.as_str()),
                Some("Ctrl+J")
            );
        }
    }
    host.shutdown();
}

#[test]
fn prelude_pos_lineof_are_byte_accurate_with_cjk() {
    // 独立探针插件：把 lineOf/pos 的结果通过 notify 传回断言。
    let base = std::env::temp_dir().join(format!("feather-prelude-test-{}", std::process::id()));
    let dir = base.join("plugins");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("probe.js"),
        r#"// ==FeatherPlugin==
// @id probe
// @grant editor.read ui.notify
// ==/FeatherPlugin==
commands.register("probe", function () {
  const cursor = editor.getCursor();
  const ln = lineOf(cursor);
  const line = editor.getLine(ln);
  ui.notify(JSON.stringify({
    ln: ln,
    ls: pos(ln, 0),
    le: pos(ln, line.length),
  }));
});
"#,
    )
    .unwrap();
    let mut host = PluginHost::spawn(vec![dir], base.join("data"), 64, 5000);
    wait_loaded(&host);
    // "中文\nAB CD\n"：第 1 行 6 字节 + \n，第 2 行起始字节 7，"AB CD" 5 字节。
    // 光标停在 'D'（字节 11）：lineOf 应为 1，pos(1,0)=7，pos(1,len)=12。
    let ops = run_cmd(
        &host,
        "probe",
        "probe",
        snap("中文\nAB CD\n", vec!["中文", "AB CD", ""], 11, None),
    );
    let msg = ops
        .iter()
        .find_map(|o| match o {
            PluginOp::Notify { msg, .. } => Some(msg.clone()),
            _ => None,
        })
        .expect("应产生 notify");
    assert_eq!(msg, r#"{"ln":1,"ls":7,"le":12}"#, "pos/lineOf 应按字节换算");
    host.shutdown();
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sort_lines_cjk_and_trailing_eol() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    // 含中文前置行：选第 2~3 行 "b\na"（字节 7..10），应得 "a\nb"。
    let ops = run_cmd(
        &host,
        "line-ops",
        "sort-lines",
        snap("中文\nb\na", vec!["中文", "b", "a"], 7, Some((7, 10))),
    );
    assert_eq!(replace_of(&ops), Some((7, 10, "a\nb")), "{ops:?}");
    // 选区含末尾换行：空段不应被排到最前。
    let ops = run_cmd(
        &host,
        "line-ops",
        "sort-lines",
        snap("b\na\n", vec!["b", "a", ""], 0, Some((0, 4))),
    );
    assert_eq!(replace_of(&ops), Some((0, 4, "a\nb\n")), "{ops:?}");
    host.shutdown();
}

#[test]
fn duplicate_line_cjk_and_midline() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    // 前置行含中文：光标在第 2 行行首（字节 7），应复制 "AB"。
    let ops = run_cmd(
        &host,
        "line-ops",
        "duplicate-line",
        snap("中文\nAB\n", vec!["中文", "AB", ""], 7, None),
    );
    assert_eq!(replace_of(&ops), Some((10, 10, "AB\n")), "{ops:?}");
    // 光标在行中：复制整行插到行尾，不得截断原文。
    let ops = run_cmd(
        &host,
        "line-ops",
        "duplicate-line",
        snap("ABCD\n", vec!["ABCD", ""], 2, None),
    );
    assert_eq!(replace_of(&ops), Some((5, 5, "ABCD\n")), "{ops:?}");
    host.shutdown();
}

#[test]
fn line_ops_block_commands_match_kernel_behavior() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    let cases: Vec<(&str, PluginSnapshot, (usize, usize, &str))> = vec![
        // 合并：当前行与下一行以单个空格连接，替换到下一行内容末尾。
        (
            "join-lines",
            snap("abc\ndef\nghi", vec!["abc", "def", "ghi"], 1, None),
            (0, 7, "abc def"),
        ),
        // 下移 / 上移首行：两行交换，末行无换行时保持无换行。
        (
            "move-line-down",
            snap("a\nb", vec!["a", "b"], 0, None),
            (0, 3, "b\na"),
        ),
        (
            "move-line-up",
            snap("a\nb", vec!["a", "b"], 2, None),
            (0, 3, "b\na"),
        ),
        // 删除当前行：连同行尾换行一起移除。
        (
            "delete-line",
            snap("abc\n", vec!["abc", ""], 1, None),
            (0, 4, ""),
        ),
        (
            "sort-numeric",
            snap(
                "item 12\nitem 3\nitem -1",
                vec!["item 12", "item 3", "item -1"],
                0,
                Some((0, 22)),
            ),
            (0, 22, "item -1\nitem 3\nitem 12"),
        ),
        (
            "reverse-lines",
            snap("a\nb\nc", vec!["a", "b", "c"], 0, Some((0, 5))),
            (0, 5, "c\nb\na"),
        ),
        (
            "unique-lines",
            snap("b\na\nb\na\nc", vec!["b", "a", "b", "a", "c"], 0, Some((0, 9))),
            (0, 9, "b\na\nc"),
        ),
        (
            "delete-blank-lines",
            snap(
                "a\n \nb\n\t\nc",
                vec!["a", " ", "b", "\t", "c"],
                0,
                Some((0, 9)),
            ),
            (0, 9, "a\nb\nc"),
        ),
    ];
    for (cmd, snapshot, expected) in cases {
        let ops = run_cmd(&host, "line-ops", cmd, snapshot);
        assert_eq!(replace_of(&ops), Some(expected), "{cmd}: {ops:?}");
    }
    host.shutdown();
}

#[test]
fn increment_number_cjk() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    // 光标在第 2 行数字 '0'（字节 15），"10" 占字节 14..16，应递增为 "11"。
    let ops = run_cmd(
        &host,
        "increment-number",
        "increment",
        snap("中文\n计数 10\n", vec!["中文", "计数 10", ""], 15, None),
    );
    assert_eq!(replace_of(&ops), Some((14, 16, "11")), "{ops:?}");
    host.shutdown();
}

#[test]
fn todo_highlight_cjk() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    // "TODO" 的 JS 下标是 3，字节偏移是 7..11。
    let ops = run_cmd(
        &host,
        "todo-highlight",
        "highlight-todos",
        snap("中文 TODO\n", vec!["中文 TODO", ""], 0, None),
    );
    assert!(ops.iter().any(|o| matches!(o, PluginOp::ClearDecorations)), "{ops:?}");
    assert!(
        ops.iter().any(|o| matches!(o, PluginOp::Decorate { from: 7, to: 11, .. })),
        "{ops:?}"
    );
    host.shutdown();
}

#[test]
fn md_table_align_cjk_and_escapes() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    // 表格前有中文行：表格占字节 7..28，对齐结果不得越界或删表。
    let ops = run_cmd(
        &host,
        "md-table-align",
        "md-table-align",
        snap(
            "中文\n|a|bb|\n|-|--|\n|c|d |\n",
            vec!["中文", "|a|bb|", "|-|--|", "|c|d |", ""],
            7,
            Some((7, 28)),
        ),
    );
    assert_eq!(
        replace_of(&ops),
        Some((7, 28, "| a   | bb  |\n| --- | --- |\n| c   | d   |\n")),
        "{ops:?}"
    );
    // CJK 单元格按显示宽度（记 2 列）对齐；无分隔行时不生成虚线行。
    // 全文 18 字节：|名称|值|=12、\n=1、|x|y|=5。
    let ops = run_cmd(
        &host,
        "md-table-align",
        "md-table-align",
        snap(
            "|名称|值|\n|x|y|",
            vec!["|名称|值|", "|x|y|"],
            0,
            Some((0, 18)),
        ),
    );
    // "名称"=4 列 → 列宽 max(3,4)=4；"值"=2 列 → 列宽 3。
    assert_eq!(
        replace_of(&ops),
        Some((0, 18, "| 名称 | 值  |\n| x    | y   |")),
        "{ops:?}"
    );
    host.shutdown();
}

#[test]
fn insert_date_and_word_count_still_work() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);
    let ops = run_cmd(
        &host,
        "insert-date",
        "insert-date",
        snap("abc", vec!["abc"], 3, None),
    );
    assert!(ops.iter().any(|o| matches!(o, PluginOp::Insert { .. })), "{ops:?}");
    assert!(ops.iter().any(|o| matches!(o, PluginOp::Notify { .. })), "{ops:?}");

    let ops = run_cmd(
        &host,
        "word-count",
        "word-count",
        snap("中文 abc\n", vec!["中文 abc", ""], 0, None),
    );
    let notify = notify_msg(&ops).expect("应产生通知");
    // 词数口径与原内置统计一致：中文一字一词（2）+ 连续英数一词（1）= 3。
    assert!(notify.contains("单词 3"), "{notify}");
    host.shutdown();
}

#[test]
fn word_count_driven_by_events() {
    // 词数/选区统计由 word-count 插件经 status.set 写入状态栏文本段
    // （常驻，不被提示覆盖）；内核不再显示词数与「已选 N」，
    // 插件靠 change/cursorMove 事件刷新。
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);

    // 无选区：显示全文词数（中文 2 词 + 英数 1 词）。
    host.post_event(
        "cursorMove",
        serde_json::json!({}),
        snap("中文 abc\n", vec!["中文 abc", ""], 9, None),
    );
    let msg = status_text_of(&wait_ops(&host, "word-count")).expect("应写状态栏文本段");
    assert_eq!(msg, "词 3", "{msg}");

    // 有选区：显示选区字符数与词数（全选 "中文 abc" = 6 码点 / 3 词）。
    host.post_event(
        "cursorMove",
        serde_json::json!({}),
        snap("中文 abc", vec!["中文 abc"], 10, Some((0, 10))),
    );
    let msg = status_text_of(&wait_ops(&host, "word-count")).expect("应写状态栏文本段");
    assert!(msg.contains("已选 6"), "{msg}");
    assert!(msg.contains("3 词"), "{msg}");

    // change 事件同样刷新（重新统计全文）。
    host.post_event(
        "change",
        serde_json::json!({}),
        snap("中文 abcdef\n", vec!["中文 abcdef", ""], 13, None),
    );
    let msg = status_text_of(&wait_ops(&host, "word-count")).expect("应写状态栏文本段");
    assert_eq!(msg, "词 3", "{msg}");
    host.shutdown();
}

#[test]
fn sel_tools_base64_and_url_roundtrip() {
    let mut host = PluginHost::spawn(
        vec![plugins_dir()],
        std::env::temp_dir().join("feather-builtin-plugin-data"),
        64,
        5000,
    );
    wait_loaded(&host);

    // Base64 编码含中文选区："中文A"（字节 4..11）→ 5Lit5paHQQ==
    let ops = run_cmd(
        &host,
        "sel-tools",
        "b64-encode",
        snap("pre 中文A post", vec!["pre 中文A post"], 0, Some((4, 11))),
    );
    let repl = replace_of(&ops).expect("应产生替换");
    assert_eq!(repl, (4, 11, "5Lit5paHQQ=="), "{ops:?}");

    // Base64 解码还原。
    let ops = run_cmd(
        &host,
        "sel-tools",
        "b64-decode",
        snap("x 5Lit5paHQQ== y", vec!["x 5Lit5paHQQ== y"], 0, Some((2, 14))),
    );
    assert_eq!(replace_of(&ops), Some((2, 14, "中文A")), "{ops:?}");

    // URL 编解码。
    let ops = run_cmd(
        &host,
        "sel-tools",
        "url-encode",
        snap("a=中文 b", vec!["a=中文 b"], 0, Some((2, 8))),
    );
    assert_eq!(replace_of(&ops), Some((2, 8, "%E4%B8%AD%E6%96%87")), "{ops:?}");

    let ops = run_cmd(
        &host,
        "sel-tools",
        "url-decode",
        snap("key %E4%B8%AD%E6%96%87", vec!["key %E4%B8%AD%E6%96%87"], 0, Some((4, 22))),
    );
    assert_eq!(replace_of(&ops), Some((4, 22, "中文")), "{ops:?}");

    // 非法 base64 应报错（notify warn），不产生替换。
    let ops = run_cmd(
        &host,
        "sel-tools",
        "b64-decode",
        snap("@@@@", vec!["@@@@"], 0, Some((0, 4))),
    );
    assert!(replace_of(&ops).is_none(), "{ops:?}");
    assert!(ops.iter().any(|o| matches!(o, PluginOp::Notify { .. })), "{ops:?}");

    host.shutdown();
}
