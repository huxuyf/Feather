# Feather 插件 API v1.3

Feather 插件是「油猴式」JavaScript：一个 `.js` 文件（或含 `plugin.json` 的目录）放进插件目录即可加载。脚本运行在与 UI 隔离的 QuickJS 沙箱中，默认没有任何宿主能力；只有清单里 `@grant` 声明的能力才可用。

- 当前宿主 API 版本：`1.3`（脚本内可读 `feather.apiVersion`；1.3 起提供 `feather.byteLength` / `feather.byteIndexOf`）
- 插件用 `@api` 声明最低要求；要求高于宿主的插件不会加载，错误显示在「设置 → 插件 → 诊断 → 查看插件加载失败」
- 执行模型：每个插件独占 Runtime + Context，全部 JS 在独立 Host 线程运行；UI 线程在帧边界批量应用插件产生的操作
- 同步 / 异步：读取类 API 同步返回快照；写入类 API 立即返回 `Promise`，操作排队到本命令结束后由 UI 线程应用

## 目录与加载

插件目录只有一个：`<exe 同级>/plugins/`（同 `@id` 只加载第一个）。随附的示例插件也放在该目录，与其他插件一样可以被卸载。

Feather 为绿色便携软件，插件与数据目录均位于 exe 同级，不使用 `%APPDATA%`。

按 `@order` 升序加载，`@order` 相同时按 `@priority`，仍相同则按 `id`。同一插件连续崩溃 3 次会被自动禁用。

插件目录变化（新增 / 修改 / 删除）约 1 秒内自动热重载：按插件增量重建，未变更插件的 Runtime、事件订阅与状态栏文本段保持不变；「设置 → 插件 → 重载全部插件」可手动全量重载。

## 头部清单

```javascript
// ==FeatherPlugin==
// @id          my-plugin
// @name        我的插件
// @version     1.0.0
// @api         1.2
// @match       *.md,*.markdown      // 文件匹配（事件与命令按当前文件名过滤）
// @when        markdown,python      // 语言作用域，缺省 = 全部
// @events      command open change:5 beforeSave:10
// @grant       editor.read editor.write ui.notify ui.status
// @keybinding  Ctrl+Alt+T
// @order       100
// @priority    0
// @menu        main                 // main / settings / palette / hidden
// ==/FeatherPlugin==
```

| 字段 | 必填 | 说明 |
|-|-|-|
| `@id` | 是 | 唯一标识；也用于 `plugin-data/<id>.json` 与快捷键键名 |
| `@name` | 否 | 显示名称，缺省为文件名 |
| `@version` | 否 | 语义化版本，供「检查插件更新」比较 |
| `@api` | 否 | 最低宿主 API 版本（点分数字），高于宿主则拒绝加载 |
| `@match` | 否 | 文件匹配模式（`*`、`*.md`、具体文件名），逗号分隔，留空 = 全部；不匹配当前文件名时不接收事件、命令不进命令面板（菜单栏「插件」菜单不受影响）。未保存文档按显示名匹配 |
| `@when` | 否 | 语言作用域；只有当前文档语言匹配时才出现在命令面板、才接收事件。`*` 或留空表示全部 |
| `@events` | 否 | 订阅的事件；`事件名:数字` 指定优先级（越大越先收到，缺省 0） |
| `@grant` | 否 | 能力授权列表，见下表；未声明的能力调用会抛 `PermissionError` |
| `@keybinding` | 否 | 默认快捷键。`命令id=组合键` 为指定命令绑定（可多行）；只写组合键时绑定插件第一条命令。如 `Ctrl+Alt+T` 或 `sort-lines=Ctrl+Alt+S` |
| `@order` | 否 | 加载顺序，越大越靠后，缺省 100 |
| `@priority` | 否 | 加载排序的第二关键字，缺省 0 |
| `@menu` | 否 | 命令去处：`main`（命令面板 + 快捷键）、`settings`（仅设置页）、`palette`（仅命令面板）、`hidden`（静默，仅快捷键 / `commands.execute`） |

多文件插件使用 `plugin.json`：

```json
{
  "id": "my-plugin",
  "name": "我的插件",
  "main": "main.js",
  "grant": ["editor.read", "editor.write", "ui.status"],
  "api": "1.2",
  "priority": 0,
  "when": ["markdown"],
  "menu": "main",
  "events": ["command", "change:5"]
}
```

`plugin.json` 中的 `id`、`name`、`grant`、`api`、`priority`、`when`、`menu`、`events` 会覆盖脚本头部中的同名项；`main` 指向入口脚本。

## 命令

插件用 `commands.register(id, fn, label?)` 注册命令，命令 id 在单个插件内唯一；
可选的 `label` 是界面显示名（「插件」菜单与命令面板），缺省显示命令 id：

```javascript
commands.register("sort-lines", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) return ui.notify("请先选中多行", "warn");
  const text = editor.getText().slice(sel.start, sel.end);
  const lines = text.split(/\r\n|\n|\r/).sort((a, b) => a.localeCompare(b));
  return editor.replaceRange(sel.start, sel.end, lines.join(editor.eol()));
}, "排序选中行");
```

- 命令出现在命令面板，标题形如「插件: <插件名> / <显示名或命令 id>」；当前文档的 `@when` 语言或 `@match` 文件名不匹配时，该插件的命令不出现在面板（快捷键仍有效）
- `@keybinding 命令id=组合键` 为指定命令声明默认快捷键；只写 `@keybinding 组合键` 时作用于第一条注册的命令；其余命令可在「选项 → 设置 → 快捷键」中绑定，键名为 `plugin:<id>:<command>`
- `commands.execute(id, ...args)` 直接在当前沙箱内同步调用函数（不会经过 Host 线程）
- `commands.getAll()` 返回已注册命令 id 数组

## 事件

在 `@events` 中声明事件名后，用 `events.on(name, fn)` 注册处理函数：

```javascript
// @events beforeSave change:5
// @grant  editor.read ui.notify

events.on("change", function (ev) {
  console.log("语言:", ev.language);
});

events.on("beforeSave", function (ev) {
  if (editor.getText().length > 5_000_000) {
    ui.notify("文件过大，取消保存", "warn");
    return false; // 否决保存
  }
});
```

事件参数是一个对象，至少包含 `language`、`path`、`eol`、`encoding` 等当前文档上下文：

| 事件 | 时机 | 附加字段 | 返回值 |
|-|-|-|-|
| `start` | 所有插件加载完成后，对当前文档触发一次 | 无 | 忽略 |
| `open` | 文件打开后 | 无 | 忽略 |
| `close` | 标签页关闭前 | 无 | 忽略 |
| `beforeSave` | 写入磁盘前 | `path` | 返回 `false` 否决保存 |
| `afterSave` | 写入磁盘后 | `path` | 忽略 |
| `change` | 文本变化（按 `plugins.on_change_budget_ms` 节流） | 无 | 忽略 |
| `cursorMove` | 光标 / 选区变化（键盘导航、鼠标选择、切换或开关标签页） | 无 | 忽略 |
| `command` | 任意菜单 / 面板命令执行后 | `command`（命令键名） | 忽略 |

补充规则：

- `change` / `cursorMove` 在文档大于 4MB 时会跳过（每次事件都要克隆全文做快照），单次事件快照大于 16MB 时整条事件不发送
- `cursorMove` 由宿主定时器合并派发：连续移动 / 拖选在两次派发之间只收到一次事件
- 多个插件订阅同一事件时，按 `事件名:优先级` 从高到低调用；同优先级按加载顺序
- `@when` 不匹配当前语言、或 `@match` 不匹配当前文件名时，插件不会收到事件
- 事件处理函数内同样可以排队编辑、装饰、写状态栏、写 storage

## 能力授权（默认全关）

| 能力 | 说明 |
|-|-|
| `editor.read` | `getText/getLine/lineCount/getSelection/getCursor/activeFile/eol/encoding/language` |
| `editor.write` | `setSelection/insertText/replaceRange/applyEdits/format` |
| `editor.decorate` | `decorations.add/clear/clearAll` |
| `ui.notify` | `ui.notify(msg, level)`（文本显示在状态栏左区，保留到被新提示覆盖或切换标签页） |
| `ui.status` | `status.set/clear/clearAll`（状态栏文本段，常驻显示） |
| 未声明 | 调用时抛 `PermissionError: <capability>`，插件不会静默降级 |

## API

位置单位：**UTF-8 字节偏移（0-based）**。字节偏移与 JS 下标的互转一律用宿主提供的换算函数，别自己发明：

- `pos(line, col)` / `lineOf(offset)`：行列 ↔ 字节偏移互转（均按 UTF-8 字节累加，非 ASCII 文本安全）。`pos(line, col)` 的 `col` 是行内 JS 字符下标，返回该位置的字节偏移；`lineOf(offset)` 的 `offset` 是字节偏移，返回行号。
- `feather.byteLength(s)`：JS 字符串的 UTF-8 字节长度。
- `feather.byteIndexOf(s, offset)`：字节偏移 → 可传给 `s.slice`/`s.substr` 的 JS 下标；偏移超出长度时钳到末尾，落在 4 字节字符（emoji 等代理对）内部时贴到该字符之后，不会切出孤立代理。

注意 JS 字符串的 `.length`/`slice` 按 UTF-16 码元计，与字节偏移不相等，不要把字节偏移直接用于 `getText()` 结果的切片。

插件若自己逐字符累加字节宽（例如宿主 API < 1.3 时的兜底），只应把**代理区**（`D800`–`DFFF`）特殊化：高位代理记 4、低位代理记 0。按 `c >= 0xdc00` 一律记 0 是错的——码点 ≥ `U+DC00` 的普通 BMP 字符（全角标点「（）、，」、半角片假名、CJK 兼容表意等）都是 3 字节；少算会让累计字节数短缺，字节偏移换算走过头，选区靠近文档尾部时切片直接变空，插件把空结果写回选区、毁掉选中内容。

| 对象 | 成员 | 同步性 |
|-|-|-|
| `editor` | `getText()`、`getLine(n)`、`lineCount()`、`getSelection()`、`getCursor()`、`activeFile()`、`eol()`、`encoding()`、`language()` | 同步（命令开始时的快照） |
| `editor` | `setSelection(a,b)`、`insertText(s)`、`replaceRange(a,b,s)`、`applyEdits([{from,to,text}])`、`format()` | `Promise`（帧边界应用） |
| `decorations` | `add({from,to,style})`、`clear(h)`、`clearAll()` | 同步 |
| `commands` | `register(id, fn, label?)`、`execute(id, ...args)`、`getAll()` | 同步 |
| `events` | `on(name, fn)`、`off(name, fn)` | 同步 |
| `ui` | `notify(msg, level)`、`input(prompt)`、`pick(items)`、`panel(id, spec)` | 见说明 |
| `status` | `set(id, text)`、`clear(id)`、`clearAll()` | 同步（下一帧显示） |
| `storage` | `get(k)`、`set(k, v)` | 同步，落盘到 `plugin-data/<id>.json` |
| `formatters` | `register(spec)`、`unregister(id)` | 同步（尚未接入格式化流程） |
| `syntax` | `registerRules(language, rules)` | 同步（尚未接入高亮流程） |
| `console` | `log/info/warn/error` | 同步，输出到状态栏与插件日志 |
| 全局 | `feather.apiVersion`、`feather.version`、`feather.byteLength(s)`、`feather.byteIndexOf(s, offset)`、`pos(line, col)`、`lineOf(offset)` | 同步 |

### editor 读写

读取类方法都基于命令开始时的快照，命令内多次调用结果一致：

```javascript
const text = editor.getText();          // 全文
const line = editor.getLine(3);         // 第 4 行（0-based）
const count = editor.lineCount();
const sel = editor.getSelection();      // { start, end, empty } 或 null
const cursor = editor.getCursor();      // 字节偏移
const path = editor.activeFile();       // 未保存时为 null
const eol = editor.eol();               // "\r\n" / "\n"
const lang = editor.language();         // "python" 等
```

写入类方法把操作排入队列，命令返回后由 UI 线程按顺序应用：

```javascript
editor.insertText("hello");
editor.replaceRange(0, 5, "world");
editor.applyEdits([
  { from: 0, to: 3, text: "abc" },
  { from: 10, to: 12, text: "xy" }
]);
```

注意：

- 同一命令内多次写入按调用顺序排队；替换操作的偏移以命令开始时的文本为准
- `await editor.replaceRange(...)` 只等待操作入队，不等待 UI 应用；需要读取结果时，在后续事件 / 命令中重新调用 `editor.getText()`（宿主会在下一帧更新快照）
- `editor.format()` 触发宿主格式化流程（与菜单「格式化文档」一致）

### decorations

```javascript
decorations.clearAll();
decorations.add({ from: 0, to: 5, style: "warn" });   // 返回句柄
decorations.clear(handle);                            // 当前版本为占位实现
```

样式名由渲染层映射为语义色，推荐使用 `warn` / `underline` / `accent` 等宿主认识的名称。装饰随标签页关闭或 `clearAll()` 清除。

### 状态栏左区提示（ui.notify）

`ui.notify(msg, level)` 的文本显示在状态栏左区，并**保留到被新的提示覆盖或切换标签页**（级别前缀：`warn` 显示 `⚠ `，`error` 显示 `✖ `）。提示与文本段共存：插件文本段始终显示在提示之后。

```javascript
ui.notify("已保存", "info");          // 常驻显示，无前缀
ui.notify("请先选中文本", "warn");     // 带警告前缀 ⚠
```

### status（状态栏文本段）

`status.set/clear/clearAll` 按插件维护命名文本段，显示在状态栏左区（`ui.notify` 提示之后，多个段用 ` · ` 连接），不会像提示一样被新消息覆盖，切标签页也不会被清空——适合常驻信息（模式、字数、构建状态等）。

```javascript
// @grant ui.status

// 设置或更新一个文本段（同 id 覆盖）
status.set("word-count", "字数: 1234");

// 移除一个文本段
status.clear("word-count");

// 移除本插件写入的全部文本段
status.clearAll();
```

- `id` 为插件内的文本段标识；相同 `id` 再次 `set` 会覆盖原文本
- `text` 为空字符串等价于移除该段
- 多个插件 / 多个段按写入顺序显示，用 ` · ` 分隔
- 插件被停用或卸载后，其文本段不会自动清理，建议在 `@events start` 或命令中主动 `clearAll()`

示例：状态栏左区常驻显示词数与选区统计（即内置插件 `word-count` 2.1.0 的实现方式），并随事件刷新：

```javascript
// ==FeatherPlugin==
// @id word-count
// @name 字数统计
// @events start open change cursorMove
// @grant editor.read ui.status ui.notify
// ==/FeatherPlugin==

function refresh(ev) {
  const all = editor.getText();
  if (all.length > 4 * 1024 * 1024) return; // 与宿主事件守卫一致
  const sel = editor.getSelection();
  if (sel && !sel.empty) {
    // 选区偏移是字节，须换算成 JS 下标再切片（见「API」一节）
    status.set("word-count", "已选 " + selChars(all, sel) + " 字符");
  } else {
    status.set("word-count", "词 " + countWords(all));
  }
}

events.on("start", refresh);
events.on("open", refresh);
events.on("change", refresh);
events.on("cursorMove", refresh);
```

### ui.input / ui.pick

这两个函数会打开应用内的命令面板并**等待用户操作**（最长 60 秒），返回 `Promise`：

```javascript
const name = await ui.input("请输入名称");
if (name) {
  const choice = await ui.pick(["覆盖", "跳过", "取消"]);
  ui.notify(`name=${name}, choice=${choice}`);
}
```

- `ui.input`：面板输入框内容原样返回；Esc 返回 `null`
- `ui.pick`：从列表中选择一项文本返回；Esc 返回 `null`

### ui.panel

`ui.panel(id, spec)` 返回一个面板句柄，文本进入状态栏提示与插件日志（当前版本没有独立底部面板）：

```javascript
const panel = ui.panel("build", { text: "开始…" });
panel.append("编译中");
panel.setText("完成");
panel.clear();
```

### storage

按插件持久化的 JSON 键值存储，命令返回后自动落盘：

```javascript
const hits = (storage.get("hits") || 0) + 1;
storage.set("hits", hits);
```

值可以是任意可 JSON 序列化的数据；读取时返回深拷贝后的对象。

### console

`console.log/info/warn/error` 输出到插件日志（保留最近 200 条）与状态栏提示。查看方式：「设置 → 插件 → 诊断 → 查看插件日志」。

## 插件日志与排障入口

- 「设置 → 插件 → 诊断 → 查看插件日志」：全部插件的 `console.*` 输出与宿主记录的运行信息（最近 200 条）
- 「设置 → 插件 → 诊断 → 查看插件加载失败」：清单错误（缺少 `@id`、`@api` 高于宿主、JSON 损坏等）与失败原因
- 「设置 → 插件」：启停各插件、安装 zip、检查更新、重载全部
- 两者同时也是命令（`plugin.log` / `plugin.errors`），可从命令面板执行，并可在「设置 → 快捷键」绑定

## 执行与隔离

- 每个插件独立 QuickJS Runtime + Context，`set_memory_limit(32MB)`；一个插件超限只熔断自身
- 命令超时默认 5s（`plugins.command_timeout_ms`），到期由中断处理器终止
- 插件在独立 Host 线程执行，UI 线程在帧边界批量应用写入操作；Host 永不阻塞等待 UI
- 插件无网络、无进程、无定时器 API

## 安装、更新与校验

- 「设置 → 插件 → 安装插件」选择 zip：调用系统 `tar.exe` 解压，校验清单后复制到 `<exe 同级>/plugins/<id>/`
- 「检查更新」读取 `plugins_registry.json`（exe 同级），比较版本号
- 「卸载插件」可删除 `plugins` 目录中的任意插件，包括随附的示例插件
- 仓库提供 `tools/verify_plugins.py`：校验 id、版本、API、grant、事件名、重复 id

```powershell
python tools/verify_plugins.py
```

## 完整示例：TODO 下划线

```javascript
// ==FeatherPlugin==
// @id          todo-underline
// @name        TODO 下划线
// @api         1.2
// @grant       editor.read editor.decorate ui.notify ui.status
// @events      change:5
// @menu        main
// ==/FeatherPlugin==

function highlight() {
  decorations.clearAll();
  const text = editor.getText();
  const re = /\b(TODO|FIXME)\b/g;
  let m, count = 0;
  while ((m = re.exec(text)) !== null) {
    decorations.add({ from: m.index, to: m.index + m[0].length, style: "warn" });
    count++;
  }
  status.set("todos", "TODO: " + count);
  return count;
}

events.on("change", highlight);

commands.register("highlight-todos", function () {
  const count = highlight();
  ui.notify("已标记 " + count + " 处", count ? "info" : "warn");
});
```

## 调试建议

1. 先只声明 `@grant editor.read`，用 `console.log` + 「设置 → 插件 → 诊断 → 查看插件日志」确认快照内容（语言、路径、选区）
2. 用 `commands.register` 暴露一个手动命令，在命令面板中反复触发，缩短反馈循环
3. 写入类操作执行后用 `status.set` 显示计划写入的范围，便于排查偏移
4. 插件清单错误见「设置 → 插件 → 诊断 → 查看插件加载失败」，先修复 `@id` / `@api` / JSON 格式
5. 修改插件后无需重启：约 1 秒内自动热重载（只重建该插件）
6. 发布前运行 `python tools/verify_plugins.py`

## 已知限制

- `formatters.register` / `syntax.registerRules` 已接收但暂未接入格式化与高亮流程
- `decorations.clear(handle)` 目前是占位实现；使用 `decorations.clearAll()` 清除全部装饰
- `ui.panel` 目前是状态栏 + 日志视图，没有独立可停靠面板
- 写入类 API 的 `Promise` 在操作入队时即完成，不代表 UI 已应用；需要读取结果时请在后续事件 / 命令中重新读取
- 命令面板按当前文档的 `@when` / `@match` 过滤插件命令；菜单栏「插件」菜单始终列出全部（不随文档变化）
