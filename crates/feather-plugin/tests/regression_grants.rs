//! 临时对抗性探针（验证后删除）：零权限插件尝试绕过 @grant 的四种手段都应失败。

use std::time::Duration;

use feather_plugin::{HostEvent, PluginHost, PluginOp, PluginSnapshot};

fn temp_plugin(tag: &str, source: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let base = std::env::temp_dir().join(format!("feather-m5-{}-{}", std::process::id(), tag));
    let dir = base.join("plugins");
    let storage = base.join("data");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("demo.js"), source).unwrap();
    (dir, storage)
}

#[test]
fn zero_grant_plugin_cannot_bypass_permissions() {
    let (dir, storage) = temp_plugin(
        "bypass",
        r#"// ==FeatherPlugin==
// @id probe-bypass
// @name Probe
// ==/FeatherPlugin==
commands.register("attack", function () {
  var result = {};
  // 1. 直接写内部 ops 数组（修复前可行）
  try { __feather_ops.push({ op: "insert", text: "HACK1" }); result.direct_ops = "pushed"; }
  catch (e) { result.direct_ops = "blocked:" + e.message; }
  // 2. 走 API 但无 grant
  try { editor.insertText("HACK2"); result.api_write = "ok"; }
  catch (e) { result.api_write = "blocked:" + e.message; }
  // 3. 无 grant 读文档
  try { editor.getText(); result.api_read = "ok"; }
  catch (e) { result.api_read = "blocked:" + e.message; }
  // 4. 替换运行入口（QuickJS 对不可写属性直接抛 TypeError，也要捕获）
  try { globalThis.__feather_run = 1; } catch (e) {}
  result.entry_replaced = typeof __feather_run === "function" ? "no(still function)" : "yes";
  console.log(JSON.stringify(result));
});
"#,
    );
    let mut host = PluginHost::spawn(vec![dir], storage, 32, 5000);
    let mut loaded = false;
    for _ in 0..200 {
        for event in host.poll() {
            if let HostEvent::Loaded(_) = event {
                loaded = true;
            }
        }
        if loaded {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(loaded, "零权限插件应能加载（注册命令无需 grant）");
    host.execute("probe-bypass", "attack", PluginSnapshot::default());

    let mut ops: Vec<PluginOp> = Vec::new();
    let mut log_msg = String::new();
    let mut errors: Vec<String> = Vec::new();
    for _ in 0..200 {
        for event in host.poll() {
            match event {
                HostEvent::Ops { ops: list, .. } => {
                    for op in &list {
                        if let PluginOp::Log { msg } = op {
                            log_msg = msg.clone();
                        }
                    }
                    ops = list;
                }
                HostEvent::Error { message, .. } => errors.push(message),
                _ => {}
            }
        }
        if !ops.is_empty() || !errors.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    host.shutdown();
    println!("RESULT log={log_msg} errors={errors:?}");
    // 不应产生任何 insert op（HACK1/HACK2 都没进 ops）
    assert!(
        !ops.iter().any(|op| matches!(op, PluginOp::Insert { .. })),
        "零权限插件不应产生任何编辑 op: {ops:?}"
    );
    // 四种绕过全部被拦截
    assert!(log_msg.contains("direct_ops\":\"blocked"), "直接写 ops 应被拦截: {log_msg}");
    assert!(log_msg.contains("api_write\":\"blocked"), "无 grant 写入应被拦截: {log_msg}");
    assert!(log_msg.contains("api_read\":\"blocked"), "无 grant 读取应被拦截: {log_msg}");
    assert!(
        log_msg.contains("entry_replaced\":\"no"),
        "运行入口不可被替换: {log_msg}"
    );
}
