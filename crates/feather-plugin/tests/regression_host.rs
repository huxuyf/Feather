//! 临时验证探针（验证后删除）：确认 H1 看门狗与 M6 format op 修复生效。

use std::time::Duration;

use feather_plugin::{HostEvent, PluginHost, PluginOp, PluginSnapshot};

fn wait_loaded(host: &PluginHost) {
    for _ in 0..200 {
        for event in host.poll() {
            if let HostEvent::Loaded(_) = event {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("插件加载超时");
}

fn temp_plugin(tag: &str, source: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let base = std::env::temp_dir().join(format!("feather-fix-{}-{}", std::process::id(), tag));
    let dir = base.join("plugins");
    let storage = base.join("data");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("demo.js"), source).unwrap();
    (dir, storage)
}

#[test]
fn fix_watchdog_allows_command_after_timeout_elapsed_since_load() {
    let (dir, storage) = temp_plugin(
        "watchdog",
        r#"// ==FeatherPlugin==
// @id probe-watchdog
// @name Probe
// @grant editor.write
// ==/FeatherPlugin==
commands.register("busy", function () {
  const end = Date.now() + 120;
  while (Date.now() < end) {}
  editor.insertText("done");
});
"#,
    );
    let mut host = PluginHost::spawn(vec![dir], storage, 32, 300);
    wait_loaded(&host);
    std::thread::sleep(Duration::from_millis(900));
    host.execute("probe-watchdog", "busy", PluginSnapshot::default());
    let mut ops_seen = false;
    let mut errors = Vec::new();
    for _ in 0..200 {
        for event in host.poll() {
            match event {
                HostEvent::Ops { ops, .. } => {
                    if !ops.is_empty() {
                        ops_seen = true;
                    }
                }
                HostEvent::Error { message, .. } => errors.push(message),
                _ => {}
            }
        }
        if ops_seen {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    host.shutdown();
    assert!(
        ops_seen,
        "加载 900ms 后执行 120ms 命令（超时 300ms）应正常完成: {errors:?}"
    );
}

#[test]
fn fix_format_op_keeps_batch() {
    let (dir, storage) = temp_plugin(
        "formatop",
        r#"// ==FeatherPlugin==
// @id probe-format
// @name Probe
// @grant editor.write
// ==/FeatherPlugin==
commands.register("fmt", function () {
  editor.format();
  editor.insertText("X");
});
"#,
    );
    let mut host = PluginHost::spawn(vec![dir], storage, 32, 5000);
    wait_loaded(&host);
    host.execute("probe-format", "fmt", PluginSnapshot::default());
    let mut ops = Vec::new();
    for _ in 0..200 {
        for event in host.poll() {
            if let HostEvent::Ops { ops: list, .. } = event {
                ops = list;
            }
        }
        if !ops.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    host.shutdown();
    assert!(
        ops.iter().any(|op| matches!(op, PluginOp::Format))
            && ops.iter().any(|op| matches!(op, PluginOp::Insert { .. })),
        "format op 与同批 insert 都应保留: {ops:?}"
    );
}
