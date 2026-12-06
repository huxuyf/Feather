use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};

use crate::manifest::{parse_manifest, MenuPlacement, PluginManifest, API_VERSION};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SelectionInfo {
    pub start: usize,
    pub end: usize,
    pub empty: bool,
}

/// 每次执行插件命令时传给 JS 的文档快照。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PluginSnapshot {
    pub text: String,
    pub lines: Vec<String>,
    pub sel: Option<SelectionInfo>,
    pub cursor: usize,
    pub path: Option<String>,
    pub eol: String,
    pub encoding: String,
    pub language: String,
    pub storage: serde_json::Value,
    /// 产生快照时的目标标签页下标（回传 ops 时校验目标未变）。
    pub tab: usize,
    /// 产生快照时的缓冲代际（回传 ops 时校验文档未变）。
    pub generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PluginOp {
    Replace { a: usize, b: usize, text: String },
    Insert { text: String },
    SetSelection { a: usize, b: usize },
    Notify { msg: String, level: Option<String> },
    Log { msg: String },
    Decorate { from: usize, to: usize, style: String },
    ClearDecorations,
    StorageSet { key: String, value: serde_json::Value },
    RegisterFormatter { spec: serde_json::Value },
    /// `ui.panel(id, spec)`：把文本送到状态栏 / 输出日志。
    Panel { id: String, text: String },
    /// `status.set(id, text)`：设置状态栏中的自定义文本段（text 为空表示移除该段）。
    Status { id: String, text: String },
    /// `status.clearAll()`：移除当前插件写入的全部状态栏文本段。
    StatusClearAll,
    /// `editor.format()`：请求宿主执行整篇格式化（与「格式化文档」菜单一致）。
    Format,
}

#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub commands: Vec<String>,
    /// 命令 id → 界面显示名（`commands.register` 的第三个参数，缺省为空）。
    pub command_labels: BTreeMap<String, String>,
    /// 命令 id → 清单里声明的默认快捷键。
    pub command_bindings: BTreeMap<String, String>,
    pub keybinding: Option<String>,
    pub events: Vec<String>,
    pub grants: Vec<String>,
    pub order: i32,
    pub api: Option<String>,
    pub when: Vec<String>,
    /// `@match` 文件匹配模式（空 = 全部文件）。
    pub matches: Vec<String>,
    pub menu: MenuPlacement,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiKind {
    Input,
    Pick,
}

#[derive(Debug)]
pub enum HostEvent {
    Loaded(Vec<PluginInfo>),
    /// 增量重载结果：仅包含被重建/失败/移除的插件，其余保持不变。
    Reloaded {
        infos: Vec<PluginInfo>,
        removed: Vec<String>,
        started: Vec<String>,
    },
    Ops {
        plugin: String,
        ops: Vec<PluginOp>,
        /// 产生 ops 时的目标标签页下标，供 UI 侧校验。
        tab: usize,
        /// 产生 ops 时的缓冲代际，供 UI 侧校验。
        generation: u64,
    },
    Error { plugin: String, message: String },
    Console { plugin: String, message: String },
    /// 插件调用 `ui.input` / `ui.pick`，需要 UI 线程弹层并把结果回传。
    UiRequest {
        plugin: String,
        kind: UiKind,
        prompt: String,
        items: Vec<String>,
        reply: Sender<Option<String>>,
    },
}

/// 事件分发结果：各插件产生的操作 + 是否有插件否决。
#[derive(Debug, Default)]
pub struct EventOutcome {
    pub plugins: Vec<(String, Vec<PluginOp>)>,
    pub veto: bool,
}

enum Request {
    Reload {
        dirs: Vec<PathBuf>,
    },
    /// 增量重载：只卸载并重建指定 id 的插件，其他实例不动。
    ReloadPlugins {
        dirs: Vec<PathBuf>,
        ids: Vec<String>,
    },
    Execute {
        plugin: String,
        command: String,
        snapshot: PluginSnapshot,
    },
    PostEvent {
        name: String,
        payload: serde_json::Value,
        snapshot: PluginSnapshot,
    },
    /// 仅向指定插件派发事件（用于增量重载后的 `start`）。
    PostEventTo {
        plugins: Vec<String>,
        name: String,
        payload: serde_json::Value,
        snapshot: PluginSnapshot,
    },
    EmitEvent {
        name: String,
        payload: serde_json::Value,
        snapshot: PluginSnapshot,
        reply: Sender<EventOutcome>,
    },
    Shutdown,
}

/// 插件宿主句柄（UI 线程侧）。所有 JS 都在独立 Host 线程执行。
pub struct PluginHost {
    tx: Sender<Request>,
    rx: Receiver<HostEvent>,
    join: Option<JoinHandle<()>>,
    command_timeout_ms: u64,
}

impl PluginHost {
    pub fn spawn(
        dirs: Vec<PathBuf>,
        storage_dir: PathBuf,
        memory_mb: u32,
        command_timeout_ms: u64,
    ) -> Self {
        let (req_tx, req_rx) = crossbeam_channel::unbounded::<Request>();
        let (ev_tx, ev_rx) = crossbeam_channel::unbounded::<HostEvent>();
        let join = std::thread::Builder::new()
            .name("feather-plugin-host".to_string())
            .spawn(move || {
                host_loop(
                    req_rx,
                    ev_tx,
                    dirs,
                    storage_dir,
                    memory_mb,
                    command_timeout_ms,
                )
            })
            .ok();
        Self {
            tx: req_tx,
            rx: ev_rx,
            join,
            command_timeout_ms,
        }
    }

    pub fn reload(&self, dirs: Vec<PathBuf>) {
        let _ = self.tx.send(Request::Reload { dirs });
    }

    /// 按 id 增量重载；未列出的插件 Runtime 保持不变。
    pub fn reload_plugins(&self, dirs: Vec<PathBuf>, ids: Vec<String>) {
        let _ = self.tx.send(Request::ReloadPlugins { dirs, ids });
    }

    pub fn execute(&self, plugin: &str, command: &str, snapshot: PluginSnapshot) {
        let _ = self.tx.send(Request::Execute {
            plugin: plugin.to_string(),
            command: command.to_string(),
            snapshot,
        });
    }

    /// 异步事件（不等待结果）。
    pub fn post_event(&self, name: &str, payload: serde_json::Value, snapshot: PluginSnapshot) {
        let _ = self.tx.send(Request::PostEvent {
            name: name.to_string(),
            payload,
            snapshot,
        });
    }

    /// 只向指定插件派发异步事件。
    pub fn post_event_to(
        &self,
        plugins: Vec<String>,
        name: &str,
        payload: serde_json::Value,
        snapshot: PluginSnapshot,
    ) {
        if plugins.is_empty() {
            return;
        }
        let _ = self.tx.send(Request::PostEventTo {
            plugins,
            name: name.to_string(),
            payload,
            snapshot,
        });
    }

    /// 同步事件：用于保存前等需要「否决」的场合。
    ///
    /// 等待时间与插件命令超时一致（并留少量余量）：
    /// 之前固定 800ms 会导致插件超时（默认 5s）内的合法否决被忽略（fail-open）。
    pub fn emit_event(
        &self,
        name: &str,
        payload: serde_json::Value,
        snapshot: PluginSnapshot,
    ) -> EventOutcome {
        let (tx, rx) = crossbeam_channel::bounded(1);
        if self
            .tx
            .send(Request::EmitEvent {
                name: name.to_string(),
                payload,
                snapshot,
                reply: tx,
            })
            .is_err()
        {
            return EventOutcome::default();
        }
        let wait = self.command_timeout_ms.max(800).saturating_add(500);
        rx.recv_timeout(Duration::from_millis(wait))
            .unwrap_or_default()
    }

    pub fn poll(&self) -> Vec<HostEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(Request::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        let _ = self.tx.send(Request::Shutdown);
    }
}

struct Instance {
    manifest: PluginManifest,
    /// 必须持有：Context 依赖 Runtime 存活。
    #[allow(dead_code)]
    runtime: Runtime,
    context: Context,
    storage: serde_json::Map<String, serde_json::Value>,
    storage_dirty: bool,
    deadline: Arc<AtomicU64>,
    /// 插件加载时刻：deadline 的时间基准必须与中断处理程序一致。
    started: Instant,
    crashes: u32,
}

fn host_loop(
    req_rx: Receiver<Request>,
    ev_tx: Sender<HostEvent>,
    mut dirs: Vec<PathBuf>,
    storage_dir: PathBuf,
    memory_mb: u32,
    command_timeout_ms: u64,
) {
    let mut instances: Vec<Instance> = Vec::new();
    // 首帧优先：稍后加载插件，避免 QuickJS 初始化与 UI 启动争抢 CPU。
    std::thread::sleep(Duration::from_millis(250));
    reload(
        &mut instances,
        &dirs,
        &storage_dir,
        memory_mb,
        command_timeout_ms,
        &ev_tx,
    );

    while let Ok(req) = req_rx.recv() {
        match req {
            Request::Shutdown => break,
            Request::Reload { dirs: new_dirs } => {
                dirs = new_dirs;
                instances.clear();
                reload(
                    &mut instances,
                    &dirs,
                    &storage_dir,
                    memory_mb,
                    command_timeout_ms,
                    &ev_tx,
                );
            }
            Request::ReloadPlugins {
                dirs: new_dirs,
                ids,
            } => {
                dirs = new_dirs;
                reload_selected(
                    &mut instances,
                    &dirs,
                    &ids,
                    &storage_dir,
                    memory_mb,
                    command_timeout_ms,
                    &ev_tx,
                );
            }
            Request::Execute {
                plugin,
                command,
                snapshot,
            } => {
                let Some(inst) = instances.iter_mut().find(|i| i.manifest.id == plugin) else {
                    let _ = ev_tx.send(HostEvent::Error {
                        plugin,
                        message: "插件未加载".to_string(),
                    });
                    continue;
                };
                if inst.crashes >= 3 {
                    let _ = ev_tx.send(HostEvent::Error {
                        plugin,
                        message: "插件连续崩溃 3 次，已自动禁用".to_string(),
                    });
                    continue;
                }
                let (ops, error) = execute_command(inst, &command, &snapshot, command_timeout_ms);
                finish_run(inst, &storage_dir, &ev_tx, &plugin, ops, error, &snapshot);
            }
            Request::PostEvent {
                name,
                payload,
                snapshot,
            } => {
                let outcome = dispatch_event(
                    &mut instances,
                    None,
                    &name,
                    &payload,
                    &snapshot,
                    command_timeout_ms,
                    &storage_dir,
                    &ev_tx,
                );
                for (plugin, ops) in outcome.plugins {
                    if !ops.is_empty() {
                        let _ = ev_tx.send(HostEvent::Ops {
                            plugin,
                            ops,
                            tab: snapshot.tab,
                            generation: snapshot.generation,
                        });
                    }
                }
            }
            Request::PostEventTo {
                plugins,
                name,
                payload,
                snapshot,
            } => {
                let outcome = dispatch_event(
                    &mut instances,
                    Some(&plugins),
                    &name,
                    &payload,
                    &snapshot,
                    command_timeout_ms,
                    &storage_dir,
                    &ev_tx,
                );
                for (plugin, ops) in outcome.plugins {
                    if !ops.is_empty() {
                        let _ = ev_tx.send(HostEvent::Ops {
                            plugin,
                            ops,
                            tab: snapshot.tab,
                            generation: snapshot.generation,
                        });
                    }
                }
            }
            Request::EmitEvent {
                name,
                payload,
                snapshot,
                reply,
            } => {
                let outcome = dispatch_event(
                    &mut instances,
                    None,
                    &name,
                    &payload,
                    &snapshot,
                    command_timeout_ms,
                    &storage_dir,
                    &ev_tx,
                );
                for (plugin, ops) in &outcome.plugins {
                    if !ops.is_empty() {
                        let _ = ev_tx.send(HostEvent::Ops {
                            plugin: plugin.clone(),
                            ops: ops.clone(),
                            tab: snapshot.tab,
                            generation: snapshot.generation,
                        });
                    }
                }
                let _ = reply.send(outcome);
            }
        }
    }
}

fn finish_run(
    inst: &mut Instance,
    storage_dir: &PathBuf,
    ev_tx: &Sender<HostEvent>,
    plugin: &str,
    ops: Vec<PluginOp>,
    error: Option<String>,
    snapshot: &PluginSnapshot,
) {
    if let Some(err) = error {
        inst.crashes += 1;
        let _ = ev_tx.send(HostEvent::Error {
            plugin: plugin.to_string(),
            message: err,
        });
        return;
    }
    inst.crashes = 0;
    persist_storage(inst, storage_dir);
    let _ = ev_tx.send(HostEvent::Ops {
        plugin: plugin.to_string(),
        ops,
        tab: snapshot.tab,
        generation: snapshot.generation,
    });
}

fn persist_storage(inst: &mut Instance, storage_dir: &PathBuf) {
    if !inst.storage_dirty {
        return;
    }
    inst.storage_dirty = false;
    let _ = std::fs::create_dir_all(storage_dir);
    let path = storage_dir.join(format!("{}.json", inst.manifest.id));
    if let Ok(text) = serde_json::to_string_pretty(&serde_json::Value::Object(inst.storage.clone()))
    {
        let _ = std::fs::write(path, text);
    }
}

fn dispatch_event(
    instances: &mut [Instance],
    only: Option<&[String]>,
    name: &str,
    payload: &serde_json::Value,
    snapshot: &PluginSnapshot,
    timeout_ms: u64,
    storage_dir: &PathBuf,
    ev_tx: &Sender<HostEvent>,
) -> EventOutcome {
    let mut order: Vec<(usize, i32, i32, String)> = instances
        .iter()
        .enumerate()
        .filter(|(_, inst)| {
            inst.manifest.events.iter().any(|e| e == name)
                && inst.manifest.applies_to(&snapshot.language)
                && only
                    .map(|ids| ids.iter().any(|id| *id == inst.manifest.id))
                    .unwrap_or(true)
        })
        .map(|(index, inst)| {
            let priority = inst
                .manifest
                .event_priority
                .get(name)
                .copied()
                .unwrap_or(0);
            (
                index,
                priority,
                inst.manifest.order,
                inst.manifest.id.clone(),
            )
        })
        .collect();
    // 优先级高的先收到；同优先级按加载顺序、id 稳定排序。
    order.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));

    let mut outcome = EventOutcome::default();
    for (index, _, _, id) in order {
        let inst = &mut instances[index];
        if inst.crashes >= 3 {
            continue;
        }
        let (ops, veto, error) = execute_event(inst, name, payload, snapshot, timeout_ms);
        if let Some(err) = error {
            inst.crashes += 1;
            let _ = ev_tx.send(HostEvent::Error {
                plugin: id.clone(),
                message: err,
            });
            continue;
        }
        inst.crashes = 0;
        persist_storage(inst, storage_dir);
        if veto {
            outcome.veto = true;
        }
        if !ops.is_empty() {
            outcome.plugins.push((id, ops));
        }
    }
    outcome
}

fn reload(
    instances: &mut Vec<Instance>,
    dirs: &[PathBuf],
    storage_dir: &PathBuf,
    memory_mb: u32,
    command_timeout_ms: u64,
    ev_tx: &Sender<HostEvent>,
) {
    let manifests = collect_manifests(dirs);
    let mut list: Vec<PluginManifest> = manifests.into_values().collect();
    list.sort_by_key(|m| (m.order, m.priority, m.id.clone()));

    let mut infos = Vec::new();
    for manifest in list {
        if let Some(problem) = manifest.problem() {
            infos.push(info_with_error(&manifest, problem));
            continue;
        }
        match load_instance(manifest, storage_dir, memory_mb, command_timeout_ms, ev_tx) {
            Ok((inst, info)) => {
                infos.push(info);
                instances.push(inst);
            }
            Err((manifest, err)) => {
                infos.push(info_with_error(&manifest, err));
            }
        }
    }
    let _ = ev_tx.send(HostEvent::Loaded(infos));
}

fn collect_manifests(dirs: &[PathBuf]) -> BTreeMap<String, PluginManifest> {
    let mut manifests: BTreeMap<String, PluginManifest> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(m) = parse_manifest(&path) {
                manifests.entry(m.id.clone()).or_insert(m);
            }
        }
    }
    manifests
}

/// 只重建 `ids` 中的插件；旧实例先卸载，加载失败则仅上报错误。
fn reload_selected(
    instances: &mut Vec<Instance>,
    dirs: &[PathBuf],
    ids: &[String],
    storage_dir: &PathBuf,
    memory_mb: u32,
    command_timeout_ms: u64,
    ev_tx: &Sender<HostEvent>,
) {
    let mut manifests = collect_manifests(dirs);
    let mut infos = Vec::new();
    let mut removed = Vec::new();
    let mut started = Vec::new();
    for id in ids {
        if let Some(pos) = instances.iter().position(|i| i.manifest.id == *id) {
            instances.remove(pos);
        }
        let Some(manifest) = manifests.remove(id) else {
            removed.push(id.clone());
            continue;
        };
        if let Some(problem) = manifest.problem() {
            infos.push(info_with_error(&manifest, problem));
            continue;
        }
        let id = manifest.id.clone();
        match load_instance(manifest, storage_dir, memory_mb, command_timeout_ms, ev_tx) {
            Ok((inst, info)) => {
                if info.events.iter().any(|event| event == "start") {
                    started.push(id);
                }
                infos.push(info);
                instances.push(inst);
            }
            Err((manifest, err)) => {
                infos.push(info_with_error(&manifest, err));
            }
        }
    }
    // 重建后保持与全量加载一致的顺序，避免事件派发顺序抖动。
    instances.sort_by_key(|i| (i.manifest.order, i.manifest.priority, i.manifest.id.clone()));
    let _ = ev_tx.send(HostEvent::Reloaded {
        infos,
        removed,
        started,
    });
}

fn info_with_error(manifest: &PluginManifest, err: String) -> PluginInfo {
    PluginInfo {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        path: manifest.main.clone(),
        commands: Vec::new(),
        command_labels: BTreeMap::new(),
        command_bindings: manifest.command_bindings.clone(),
        keybinding: manifest.keybinding.clone(),
        events: manifest.events.clone(),
        grants: manifest.grants.clone(),
        order: manifest.order,
        api: manifest.api.clone(),
        when: manifest.when.clone(),
        matches: manifest.matches.clone(),
        menu: manifest.menu,
        error: Some(err),
    }
}

fn load_instance(
    manifest: PluginManifest,
    storage_dir: &PathBuf,
    memory_mb: u32,
    command_timeout_ms: u64,
    ev_tx: &Sender<HostEvent>,
) -> Result<(Instance, PluginInfo), (PluginManifest, String)> {
    let source = std::fs::read_to_string(&manifest.main)
        .map_err(|e| (manifest.clone(), format!("读取脚本失败: {e}")))?;
    let storage = load_storage(&manifest.id, storage_dir);
    let runtime =
        Runtime::new().map_err(|e| (manifest.clone(), format!("QuickJS 初始化失败: {e}")))?;
    runtime.set_memory_limit(memory_mb as usize * 1024 * 1024);
    runtime.set_max_stack_size(1024 * 1024);

    let start = std::time::Instant::now();
    let deadline = Arc::new(AtomicU64::new(u64::MAX));
    let watchdog = deadline.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let d = watchdog.load(Ordering::Relaxed);
        d != u64::MAX && start.elapsed().as_millis() as u64 > d
    })));

    let context =
        Context::full(&runtime).map_err(|e| (manifest.clone(), format!("Context 创建失败: {e}")))?;
    let grants_json = serde_json::to_string(&manifest.grants).unwrap_or_else(|_| "[]".to_string());
    let prelude = PRELUDE
        .replace("__GRANTS__", &grants_json)
        .replace("__API_VERSION__", API_VERSION)
        .replace("__APP_VERSION__", env!("CARGO_PKG_VERSION"));

    // 加载阶段同样限时：顶层死循环不应卡死宿主线程（否则 shutdown 的 join 永久阻塞）。
    let load_budget = command_timeout_ms.max(10_000);
    deadline.store(
        start.elapsed().as_millis() as u64 + load_budget,
        Ordering::Relaxed,
    );

    let mut commands: Vec<String> = Vec::new();
    let mut command_labels: BTreeMap<String, String> = BTreeMap::new();
    let mut error = None;
    context.with(|ctx| {
        // 原生 UI 桥：插件线程阻塞等待 UI 线程返回结果。
        let input_ev = ev_tx.clone();
        let input_plugin = manifest.id.clone();
        let input = rquickjs::Function::new(ctx.clone(), move |prompt: String| {
            let (tx, rx) = crossbeam_channel::bounded(1);
            if input_ev
                .send(HostEvent::UiRequest {
                    plugin: input_plugin.clone(),
                    kind: UiKind::Input,
                    prompt,
                    items: Vec::new(),
                    reply: tx,
                })
                .is_err()
            {
                return None;
            }
            rx.recv_timeout(Duration::from_secs(60)).ok().flatten()
        });
        if let Ok(func) = input {
            let _ = ctx.globals().set("__feather_ui_input", func);
        }
        let pick_ev = ev_tx.clone();
        let pick_plugin = manifest.id.clone();
        let pick = rquickjs::Function::new(ctx.clone(), move |items: Vec<String>| {
            let (tx, rx) = crossbeam_channel::bounded(1);
            if pick_ev
                .send(HostEvent::UiRequest {
                    plugin: pick_plugin.clone(),
                    kind: UiKind::Pick,
                    prompt: String::new(),
                    items,
                    reply: tx,
                })
                .is_err()
            {
                return None;
            }
            rx.recv_timeout(Duration::from_secs(60)).ok().flatten()
        });
        if let Ok(func) = pick {
            let _ = ctx.globals().set("__feather_ui_pick", func);
        }

        if let Err(e) = ctx.eval::<(), _>(prelude.as_bytes()) {
            error = Some(format!("插件 API 初始化失败: {e}"));
            return;
        }
        if let Err(e) = ctx.eval::<(), _>(source.as_bytes()) {
            error = Some(format!("脚本执行失败: {e}"));
            return;
        }
        // 执行插件注册阶段产生的微任务（Promise 回调）。
        let mut guard = 0;
        while guard < 1000 && ctx.execute_pending_job() {
            guard += 1;
        }
        // 命令表在 prelude 闭包内，通过不可替换的运行入口读取。
        let run: Result<rquickjs::Function, _> = ctx.globals().get("__feather_run");
        if let Ok(run) = run {
            let json: Result<String, _> = run.call(("list", "", "", ""));
            if let Ok(json) = json {
                // 每条命令返回 [id, 显示名]；显示名为空时界面回落到 id。
                if let Ok(list) = serde_json::from_str::<Vec<(String, String)>>(&json) {
                    for (id, label) in list {
                        if !label.trim().is_empty() {
                            command_labels.insert(id.clone(), label);
                        }
                        commands.push(id);
                    }
                }
            }
        }
    });

    deadline.store(u64::MAX, Ordering::Relaxed);

    let info = PluginInfo {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        path: manifest.main.clone(),
        commands,
        command_labels,
        command_bindings: manifest.command_bindings.clone(),
        keybinding: manifest.keybinding.clone(),
        events: manifest.events.clone(),
        grants: manifest.grants.clone(),
        order: manifest.order,
        api: manifest.api.clone(),
        when: manifest.when.clone(),
        matches: manifest.matches.clone(),
        menu: manifest.menu,
        error: error.clone(),
    };

    let instance = Instance {
        manifest,
        runtime,
        context,
        storage,
        storage_dirty: false,
        deadline,
        started: start,
        crashes: 0,
    };
    Ok((instance, info))
}

fn load_storage(id: &str, storage_dir: &PathBuf) -> serde_json::Map<String, serde_json::Value> {
    let path = storage_dir.join(format!("{id}.json"));
    let Ok(text) = std::fs::read_to_string(path) else {
        return serde_json::Map::new();
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

fn execute_command(
    inst: &mut Instance,
    command: &str,
    snapshot: &PluginSnapshot,
    timeout_ms: u64,
) -> (Vec<PluginOp>, Option<String>) {
    let cmd_json = serde_json::to_string(command).unwrap_or_else(|_| "\"\"".to_string());
    let (ops, _, error) = run_js(inst, "command", &cmd_json, "", snapshot, timeout_ms);
    (ops, error)
}

fn execute_event(
    inst: &mut Instance,
    name: &str,
    payload: &serde_json::Value,
    snapshot: &PluginSnapshot,
    timeout_ms: u64,
) -> (Vec<PluginOp>, bool, Option<String>) {
    let name_json = serde_json::to_string(name).unwrap_or_else(|_| "\"\"".to_string());
    let payload_json = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
    run_js(inst, "event", &name_json, &payload_json, snapshot, timeout_ms)
}

fn snapshot_json(inst: &mut Instance, snapshot: &PluginSnapshot) -> String {
    let mut snap = snapshot.clone();
    snap.storage = serde_json::Value::Object(inst.storage.clone());
    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".to_string())
}

/// `__feather_run` 的返回结构（JSON）。
#[derive(serde::Deserialize, Default)]
struct RunResult {
    #[serde(default)]
    ops: Vec<PluginOp>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    veto: bool,
}

/// 在插件实例里执行一段模式化调用。
///
/// 快照、ops、命令表、事件表全部封装在 prelude 闭包内，插件代码无法直接
/// 读写 `__feather_ops` 之类的内部状态绕过 `@grant` 权限检查；宿主只通过
/// 属性不可写的 `__feather_run` 入口交互。
fn run_js(
    inst: &mut Instance,
    mode: &str,
    arg_json: &str,
    payload_json: &str,
    snapshot: &PluginSnapshot,
    timeout_ms: u64,
) -> (Vec<PluginOp>, bool, Option<String>) {
    let snapshot_json = snapshot_json(inst, snapshot);
    // deadline 必须与中断处理程序共用同一时间基准（插件加载时刻），
    // 之前用「本次运行起始」计算会导致加载超过 timeout 后任何命令都被立即中断。
    let deadline_ms = inst.started.elapsed().as_millis() as u64 + timeout_ms;
    inst.deadline.store(deadline_ms, Ordering::Relaxed);

    let mut result = RunResult::default();
    let mut hard_error: Option<String> = None;
    inst.context.with(|ctx| {
        let run: Result<rquickjs::Function, _> = ctx.globals().get("__feather_run");
        let Ok(run) = run else {
            hard_error = Some("插件 API 未初始化".to_string());
            return;
        };
        let first: Result<String, _> =
            run.call((mode, arg_json, snapshot_json.as_str(), payload_json));
        let mut failed = false;
        match first {
            Ok(text) => match serde_json::from_str::<RunResult>(&text) {
                Ok(parsed) => result = parsed,
                Err(e) => {
                    failed = true;
                    hard_error = Some(format!("插件返回解析失败: {e}"));
                }
            },
            Err(e) => {
                failed = true;
                hard_error = Some(format!("执行失败: {e}"));
            }
        }
        if !failed {
            // 让 `await ui.input(...)`、`.then(...)` 等微任务继续执行，再收集最终结果。
            let mut guard = 0;
            while guard < 1000 && ctx.execute_pending_job() {
                guard += 1;
            }
            if let Ok(text) = run.call::<_, String>(("collect", "", "", "")) {
                if let Ok(parsed) = serde_json::from_str::<RunResult>(&text) {
                    result = parsed;
                }
            }
        }
    });
    inst.deadline.store(u64::MAX, Ordering::Relaxed);

    if let Some(err) = hard_error {
        return (Vec::new(), false, Some(err));
    }
    if let Some(err) = result.error.filter(|e| !e.is_empty()) {
        return (Vec::new(), false, Some(err));
    }
    for op in &result.ops {
        if let PluginOp::StorageSet { key, value } = op {
            inst.storage.insert(key.clone(), value.clone());
            inst.storage_dirty = true;
        }
    }
    (result.ops, result.veto, None)
}

const PRELUDE: &str = r#"
(function () {
  var __snap = {text:"",lines:[],sel:null,cursor:0,path:null,eol:"\r\n",encoding:"UTF-8",language:"plain",storage:{}};
  var __ops = [];
  var __commands = {};
  var __labels = {};
  var __events = {};
  var __storage = {};
  var __error = null;
  var __veto = false;
  var __event = null;
  var __grant = new Set(__GRANTS__);
  var __perm = function (cond, name) { if (!cond) throw new Error("PermissionError: " + name); };

  // UTF-8 字节宽换算的权威实现：插件一律经 feather.byteLength / feather.byteIndexOf
  // 复用，不要再各自抄一份（曾因抄错一处，6 个插件的偏移换算同时出错）。
  // 只把代理区（D800–DFFF）特殊化：高位代理记 4、低位代理记 0；码点 ≥ U+DC00 的
  // 普通 BMP 字符（全角标点「（）、，」、半角片假名、CJK 兼容表意等）都是 3 字节，
  // 按 `c >= 0xdc00` 一并记 0 会让累计字节数短缺、换算走过头（切片越界变空）。
  var __charBytes = function (c) {
    return c >= 0xd800 && c <= 0xdbff ? 4
         : c >= 0xdc00 && c <= 0xdfff ? 0
         : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  };
  var __byteLen = function (s) {
    var b = 0;
    for (var i = 0; i < s.length; i++) b += __charBytes(s.charCodeAt(i));
    return b;
  };
  // 字节偏移 → 该处的 JS 下标（偏移超出长度时钳到末尾）。
  var __byteIndexOf = function (s, byte) {
    var b = 0, i = 0;
    while (i < s.length && b < byte) { b += __charBytes(s.charCodeAt(i)); i++; }
    // 4 字节字符（代理对）的低位代理字节宽为 0，上面的循环会在半个代理对处停下；
    // 补跳过去，避免切出孤立代理（切片/替换把 emoji 劈成乱码）。
    while (i < s.length && s.charCodeAt(i) >= 0xdc00 && s.charCodeAt(i) <= 0xdfff) i++;
    return i;
  };

  globalThis.feather = {
    apiVersion: "__API_VERSION__",
    version: "__APP_VERSION__",
    // UTF-8 字节长度（JS 字符串的 .length 是 UTF-16 码元数，非 ASCII 时不同）。
    byteLength: function (s) { return __byteLen(String(s)); },
    // 字节偏移 → JS 下标，供 getText()/getLine() 结果的切片换算。
    byteIndexOf: function (s, offset) { return __byteIndexOf(String(s), Number(offset) || 0); }
  };

  globalThis.editor = {
    getText: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.text; },
    getLine: function (n) { __perm(__grant.has("editor.read"), "editor.read"); return __snap.lines[n] || ""; },
    lineCount: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.lines.length; },
    getSelection: function () {
      __perm(__grant.has("editor.read"), "editor.read");
      return __snap.sel ? { start: __snap.sel.start, end: __snap.sel.end, empty: __snap.sel.empty } : null;
    },
    getCursor: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.cursor; },
    activeFile: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.path; },
    eol: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.eol; },
    encoding: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.encoding; },
    language: function () { __perm(__grant.has("editor.read"), "editor.read"); return __snap.language; },
    setSelection: function (a, b) {
      __perm(__grant.has("editor.write"), "editor.write");
      __ops.push({ op: "setSelection", a: a|0, b: (b === undefined ? a : b)|0 });
      return Promise.resolve();
    },
    insertText: function (s) {
      __perm(__grant.has("editor.write"), "editor.write");
      __ops.push({ op: "insert", text: String(s) });
      return Promise.resolve();
    },
    replaceRange: function (a, b, s) {
      __perm(__grant.has("editor.write"), "editor.write");
      __ops.push({ op: "replace", a: a|0, b: b|0, text: String(s) });
      return Promise.resolve();
    },
    applyEdits: function (list) {
      __perm(__grant.has("editor.write"), "editor.write");
      (list || []).forEach(function (e) { __ops.push({ op: "replace", a: e.from|0, b: e.to|0, text: String(e.text) }); });
      return Promise.resolve();
    },
    format: function () {
      __perm(__grant.has("editor.write"), "editor.write");
      __ops.push({ op: "format" });
      return Promise.resolve();
    }
  };

  globalThis.decorations = {
    add: function (d) {
      __perm(__grant.has("editor.decorate"), "editor.decorate");
      __ops.push({ op: "decorate", from: d.from|0, to: d.to|0, style: String(d.style || "underline") });
      return { id: __ops.length, dispose: function () {} };
    },
    clear: function () {},
    clearAll: function () { __ops.push({ op: "clearDecorations" }); }
  };

  globalThis.commands = {
    register: function (id, fn, label) {
      __commands[id] = fn;
      __labels[id] = typeof label === "string" ? label : "";
    },
    execute: function (id) {
      const f = __commands[id];
      if (typeof f === "function") return f.apply(null, Array.prototype.slice.call(arguments, 1));
    },
    getAll: function () { return Object.keys(__commands); }
  };

  globalThis.ui = {
    notify: function (msg, level) {
      __perm(__grant.has("ui.notify"), "ui.notify");
      __ops.push({ op: "notify", msg: String(msg), level: level || "info" });
      return Promise.resolve();
    },
    panel: function (id, spec) {
      const pid = String(id || "panel");
      const initial = spec && (spec.text || spec.value) ? String(spec.text || spec.value) : "";
      const push = function (t) { __ops.push({ op: "panel", id: pid, text: String(t) }); };
      push(initial);
      return {
        id: pid,
        setText: push,
        append: function (t) { push(t); },
        clear: function () { push(""); }
      };
    },
    input: function (prompt) {
      const r = typeof __feather_ui_input === "function" ? __feather_ui_input(String(prompt || "")) : null;
      return Promise.resolve(r === undefined ? null : r);
    },
    pick: function (items) {
      const list = Array.prototype.map.call(items || [], String);
      const r = typeof __feather_ui_pick === "function" ? __feather_ui_pick(list) : (list.length ? list[0] : null);
      return Promise.resolve(r === undefined ? null : r);
    }
  };

  globalThis.status = {
    set: function (id, text) {
      __perm(__grant.has("ui.status"), "ui.status");
      __ops.push({ op: "status", id: String(id || "status"), text: text === null || text === undefined ? "" : String(text) });
    },
    clear: function (id) {
      __perm(__grant.has("ui.status"), "ui.status");
      __ops.push({ op: "status", id: String(id || "status"), text: "" });
    },
    clearAll: function () {
      __perm(__grant.has("ui.status"), "ui.status");
      __ops.push({ op: "statusClearAll" });
    }
  };

  globalThis.formatters = {
    register: function (spec) { __ops.push({ op: "registerFormatter", spec: spec }); },
    unregister: function () {}
  };

  globalThis.storage = {
    get: function (k) { return __storage[k]; },
    set: function (k, v) { __storage[k] = v; __ops.push({ op: "storageSet", key: String(k), value: v }); }
  };

  globalThis.console = {
    log: function () { __ops.push({ op: "log", msg: Array.prototype.map.call(arguments, String).join(" ") }); },
    info: function () { __ops.push({ op: "log", msg: Array.prototype.map.call(arguments, String).join(" ") }); },
    warn: function () { __ops.push({ op: "log", msg: Array.prototype.map.call(arguments, String).join(" ") }); },
    error: function () { __ops.push({ op: "log", msg: Array.prototype.map.call(arguments, String).join(" ") }); }
  };

  globalThis.events = {
    on: function (name, fn) { (__events[name] = __events[name] || []).push(fn); },
    off: function (name, fn) {
      const list = __events[name] || [];
      __events[name] = list.filter(function (f) { return f !== fn; });
    }
  };

  // 快照偏移单位是 UTF-8 字节（docs/plugin-api.md），JS 字符串的 .length 是
  // UTF-16 码元数，两者对非 ASCII 文本不相等；行列换算按 __byteLen 累加。
  // pos(line, col)：col 为行内 JS 字符下标，返回该位置的字节偏移。
  globalThis.pos = function (line, col) {
    let off = 0;
    for (let i = 0; i < line && i < __snap.lines.length; i++) {
      off += __byteLen(__snap.lines[i]) + __byteLen(__snap.eol || "\n");
    }
    if (line < __snap.lines.length && col) {
      off += __byteLen(__snap.lines[line].slice(0, col));
    }
    return off;
  };
  globalThis.lineOf = function (offset) {
    let acc = 0;
    const eolLen = __byteLen(__snap.eol || "\n");
    for (let i = 0; i < __snap.lines.length; i++) {
      const next = acc + __byteLen(__snap.lines[i]) + eolLen;
      if (offset < next) return i;
      acc = next;
    }
    return Math.max(0, __snap.lines.length - 1);
  };

  // 唯一运行入口：属性不可写、不可配置，插件无法替换宿主的调用路径。
  // 快照 / ops / 命令表 / 事件表均为闭包私有，@grant 权限检查因此不可绕过。
  Object.defineProperty(globalThis, "__feather_run", {
    value: function (mode, argJson, snapJson, payloadJson) {
      if (mode === "collect") {
        return JSON.stringify({ ops: __ops, error: __error, veto: __veto });
      }
      if (mode === "list") {
        return JSON.stringify(Object.keys(__commands).map(function (id) {
          return [id, __labels[id] || ""];
        }));
      }
      try { __snap = JSON.parse(snapJson); } catch (e) { __snap = {text:"",lines:[],sel:null,cursor:0,path:null,eol:"\r\n",encoding:"UTF-8",language:"plain",storage:{}}; }
      __storage = __snap.storage || {};
      __ops = [];
      __error = null;
      __veto = false;
      try { __event = payloadJson ? JSON.parse(payloadJson) : null; } catch (e) { __event = null; }
      try {
        if (mode === "command") {
          const id = JSON.parse(argJson);
          const f = __commands[id];
          if (typeof f !== "function") throw new Error("未找到命令: " + id);
          f();
        } else if (mode === "event") {
          const name = JSON.parse(argJson);
          const list = __events[name] || [];
          for (const f of list) {
            if (f(__event) === false) __veto = true;
          }
        }
      } catch (e) {
        __error = String((e && e.stack) || e);
      }
      return JSON.stringify({ ops: __ops, error: __error, veto: __veto });
    },
    writable: false,
    configurable: false
  });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_loaded(host: &PluginHost) -> PluginInfo {
        for _ in 0..100 {
            for event in host.poll() {
                if let HostEvent::Loaded(infos) = event {
                    return infos.into_iter().next().expect("插件应已加载");
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("插件加载超时");
    }

    fn temp_plugin(tag: &str, source: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "feather-host-test-{}-{}",
            std::process::id(),
            tag
        ));
        let dir = base.join("plugins");
        let storage = base.join("data");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("demo.js"), source).unwrap();
        (dir, storage)
    }

    #[test]
    fn before_save_veto_and_language_scope() {
        let (dir, storage) = temp_plugin(
            "veto",
            r#"// ==FeatherPlugin==
// @id demo
// @name Demo
// @when plain
// @events beforeSave change:5
// @grant editor.read
// ==/FeatherPlugin==
events.on("beforeSave", function () { return false; });
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage, 16, 2000);
        let info = wait_loaded(&host);
        assert!(info.error.is_none(), "{:?}", info.error);

        let snapshot = PluginSnapshot {
            text: "hello".to_string(),
            lines: vec!["hello".to_string()],
            language: "plain".to_string(),
            ..Default::default()
        };
        let outcome = host.emit_event("beforeSave", serde_json::json!({}), snapshot);
        assert!(outcome.veto, "beforeSave 应被插件否决");
        host.shutdown();
    }

    #[test]
    fn storage_persists_and_api_version_exposed() {
        let (dir, storage) = temp_plugin(
            "storage",
            r#"// ==FeatherPlugin==
// @id demo-storage
// @name Storage
// @grant editor.read
// ==/FeatherPlugin==
commands.register("save", function () {
  storage.set("hits", (storage.get("hits") || 0) + 1);
  if (feather.apiVersion === undefined) throw new Error("apiVersion missing");
});
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage.clone(), 16, 2000);
        let info = wait_loaded(&host);
        assert!(info.commands.iter().any(|c| c == "save"));
        let snapshot = PluginSnapshot::default();
        host.execute("demo-storage", "save", snapshot.clone());
        for _ in 0..100 {
            let events = host.poll();
            if events
                .iter()
                .any(|e| matches!(e, HostEvent::Ops { .. }))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let text = std::fs::read_to_string(storage.join("demo-storage.json"))
            .expect("storage 应落盘");
        assert!(text.contains("\"hits\": 1"));
        host.shutdown();
    }

    #[test]
    fn status_bar_ops_are_forwarded() {
        let (dir, storage) = temp_plugin(
            "status",
            r#"// ==FeatherPlugin==
// @id demo-status
// @name Status
// @grant ui.status
// ==/FeatherPlugin==
commands.register("set-status", function () {
  status.set("mode", "预览");
});
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage, 16, 2000);
        wait_loaded(&host);
        host.execute("demo-status", "set-status", PluginSnapshot::default());
        let mut found = false;
        for _ in 0..100 {
            for event in host.poll() {
                if let HostEvent::Ops { ops, .. } = event {
                    if ops.iter().any(|op| {
                        matches!(op, PluginOp::Status { id, text } if id == "mode" && text == "预览")
                    }) {
                        found = true;
                    }
                }
            }
            if found {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(found, "状态栏写入应回传到 UI 线程");
        host.shutdown();
    }

    /// prelude 的行列↔偏移换算按 UTF-8 字节累加。字节宽函数曾写成
    /// `c >= 0xdc00 ? 0`（本意是低位代理 DC00–DFFF），把码点 ≥ U+DC00 的普通
    /// BMP 字符（全角标点等，3 字节）也算 0，导致 pos/lineOf 整体偏小；
    /// 依赖它换算字节切片的插件（line-ops 行块选区、increment-number 行内偏移）
    /// 随之错位。这里用「（中文）」锁定 3 字节口径。
    #[test]
    fn prelude_pos_and_line_of_count_utf8_bytes_for_fullwidth() {
        let (dir, storage) = temp_plugin(
            "byte-len",
            r#"// ==FeatherPlugin==
// @id demo-bytes
// @name Bytes
// @grant editor.read ui.notify
// ==/FeatherPlugin==
commands.register("probe", function () {
  ui.notify("pos01=" + pos(0, 1) + " pos10=" + pos(1, 0)
    + " line12=" + lineOf(12) + " line13=" + lineOf(13));
});
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage, 16, 2000);
        wait_loaded(&host);
        // 行 0「（中文）」= 3+3+3+3 = 12 字节（「（」「）」码点 U+FF08/U+FF09
        // 均 ≥ U+DC00）；行 1「ab」= 2 字节；eol = \n。
        let snapshot = PluginSnapshot {
            text: "（中文）\nab".to_string(),
            lines: vec!["（中文）".to_string(), "ab".to_string()],
            eol: "\n".to_string(),
            language: "plain".to_string(),
            ..Default::default()
        };
        host.execute("demo-bytes", "probe", snapshot);
        let mut msg = None;
        for _ in 0..100 {
            for event in host.poll() {
                if let HostEvent::Ops { ops, .. } = event {
                    if let Some(PluginOp::Notify { msg: m, .. }) =
                        ops.into_iter().find(|op| matches!(op, PluginOp::Notify { .. }))
                    {
                        msg = Some(m);
                    }
                }
            }
            if msg.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            msg.as_deref(),
            Some("pos01=3 pos10=13 line12=0 line13=1"),
            "pos/lineOf 应按 UTF-8 字节计（错误换算会得到 pos10=7）"
        );
        host.shutdown();
    }

    /// `feather.byteLength` / `feather.byteIndexOf` 是插件换算字节偏移的唯一出处
    /// （旧宿主没有时插件退回同口径本地实现，见插件目录里的兜底分支）。
    /// 覆盖全角字符（3 字节）、emoji（代理对 4 字节）与超界钳制。
    #[test]
    fn feather_byte_helpers_count_utf8_bytes() {
        let (dir, storage) = temp_plugin(
            "byte-helpers",
            r#"// ==FeatherPlugin==
// @id demo-helpers
// @name Helpers
// @grant ui.notify
// ==/FeatherPlugin==
commands.register("probe", function () {
  if (typeof feather.byteLength !== "function" || typeof feather.byteIndexOf !== "function") {
    throw new Error("feather.byteLength / feather.byteIndexOf 未提供");
  }
  const s = "（中文）ab";      // 3+3+3+3+1+1 = 14 字节
  const e = "🙂a";             // 代理对 4 字节 + 1
  ui.notify("len=" + feather.byteLength(s)
    + " i3=" + feather.byteIndexOf(s, 3)
    + " i12=" + feather.byteIndexOf(s, 12)
    + " i14=" + feather.byteIndexOf(s, 14)
    + " clamp=" + feather.byteIndexOf(s, 999)
    + " emoji=" + feather.byteLength(e) + "/" + feather.byteIndexOf(e, 4)
    + " mid=" + feather.byteIndexOf(e, 2));
});
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage, 16, 2000);
        wait_loaded(&host);
        host.execute("demo-helpers", "probe", PluginSnapshot::default());
        let mut msg = None;
        for _ in 0..100 {
            for event in host.poll() {
                if let HostEvent::Ops { ops, .. } = event {
                    if let Some(PluginOp::Notify { msg: m, .. }) =
                        ops.into_iter().find(|op| matches!(op, PluginOp::Notify { .. }))
                    {
                        msg = Some(m);
                    }
                }
            }
            if msg.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            msg.as_deref(),
            Some("len=14 i3=1 i12=4 i14=6 clamp=6 emoji=5/2 mid=2"),
            "feather.byteLength / byteIndexOf 的字节口径不对"
        );
        host.shutdown();
    }

    #[test]
    fn ui_input_bridge_and_promise_jobs() {
        let (dir, storage) = temp_plugin(
            "ui",
            r#"// ==FeatherPlugin==
// @id demo-ui
// @name UI
// @grant editor.read
// ==/FeatherPlugin==
commands.register("ask", async function () {
  const value = await ui.input("你的名字？");
  storage.set("answer", value);
});
"#,
        );
        let mut host = PluginHost::spawn(vec![dir], storage.clone(), 16, 5000);
        wait_loaded(&host);
        host.execute("demo-ui", "ask", PluginSnapshot::default());

        let mut replied = false;
        let mut finished = false;
        for _ in 0..200 {
            for event in host.poll() {
                match event {
                    HostEvent::UiRequest {
                        items,
                        reply,
                        prompt,
                        ..
                    } => {
                        assert!(items.is_empty());
                        assert_eq!(prompt, "你的名字？");
                        let _ = reply.send(Some("feather".to_string()));
                        replied = true;
                    }
                    HostEvent::Ops { .. } => finished = true,
                    _ => {}
                }
            }
            if replied && finished {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(replied, "应收收到 ui.input 请求");
        assert!(finished, "插件命令应执行完成");
        let text = std::fs::read_to_string(storage.join("demo-ui.json"))
            .expect("storage 应落盘");
        assert!(text.contains("feather"), "storage 应保存输入结果: {text}");
        host.shutdown();
    }
}
