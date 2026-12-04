# Feather 轻量文本编辑器

Feather（羽毛）是面向 Windows 10/11 的轻量文本编辑器：**Rust 单进程 + Direct2D 1.1 原生渲染 + DirectWrite 文本排版 + QuickJS 脚本插件**。启动快、内存低、脚本丢进目录即可扩展。

- 目标平台：Windows 10 1809 ~ Windows 11（x64；ARM64 可编译）
- 渲染：`ID2D1DeviceContext` + DXGI flip-model 交换链 + `Present1`，`Per-Monitor V2` DPI
- 缓冲：`ropey` Rope（≥64KB）/ `String`（<64KB）双路径，事务化撤销
- 高亮：**配置文件驱动的多语言高亮**（`languages/*.json`）；带 grammar 的语言使用 tree-sitter 增量解析，其余使用配置规则着色，大文件自动切换「可视窗口切片解析」
- 插件：`rquickjs`（QuickJS），每插件独立 Runtime + Context，能力授权、超时中断、32MB 内存上限
- 预览：独立预览窗口（原生 Direct2D 渲染 Markdown），支持行内代码 / 粗体 / 斜体 / 删除线 / 链接 / 本地图片，表格按网格渲染、代码块语法着色、任务框可点击回写源码，可导出 HTML 与 PNG
- Markdown 增强：选中文字弹出格式工具条（粗体/斜体/删除线/行内代码/标题/列表/任务），标题折叠与大纲面板，粘贴图片自动保存到 `assets/`，复制为 Word 兼容富文本
- 写作体验：状态栏实时字符/行数，词数与选区统计由示例插件「字数统计」常驻显示在状态栏中部；专注模式（淡化非当前段落）与打字机模式（光标行居中）
- 主题：`themes/*.json`，UI 与语法颜色分节；内置 亮色 / 暗色 / 日光 / 高对比，可跟随系统深浅色自动切换
- 文件关联：在设置中按格式启用「默认由 Feather 打开」，并为每种格式选择 `.ico`（`assoc_icons`，与 CudaText 同款命名）
- 命令面板：`>` 命令、`@` 文件内符号、`:` 行号，默认模式混合命令与最近文件，带最近使用排序
- 语言数据包：扩展名别名、自测样例、轻量正则词法（`kind: "regex"`）
- 新建模板（`templates/index.json`）与代码片段（`snippets/index.json`）
- 崩溃备份与默认会话分离
- 插件：事件订阅（含保存前否决）、`ui.input/ui.pick/ui.panel`、状态栏文本（`status.set`）、按插件持久化配置、zip 安装与更新检查
- 自动换行、图形化设置面板、可配置快捷键（含插件命令、按语言覆盖）、1 秒临时快照恢复
- 显示不可见字符（空格「·」、Tab「→」、行尾「¶」，查看菜单开关）；窗口位置/大小/最大化记忆，显示器拔掉后自动回移
- 混合换行符检测提示（不静默归一，可用「编辑 → 换行风格」统一）；查找栏记忆开关状态与搜索历史（上下键调出），输入即跳到最近匹配

## 构建

需要 Rust（MSVC 或 GNU Windows 工具链均可）与 Visual Studio Build Tools / MinGW。

```powershell
# 静态 CRT + 体积优化（根 Cargo.toml 已配置 opt-level="z" / fat LTO / strip）
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release -p feather-app
```

产物：`target\release\feather.exe`（约 15MB，zip 约 3.9MB，含 31 个文件关联图标）。图标资源在 `crates/feather-app/assets/` 中随构建嵌入。

```powershell
# 单测（core 不依赖 Windows，可在任意平台运行）
cargo test -p feather-core
cargo test -p feather-syntax
```

## 运行

```powershell
feather.exe                     # 恢复上次会话
feather.exe samples\test.py     # 打开文件
feather.exe --bench --json      # 无头启动基准（结果写入 exe 同级 bench.json）
feather.exe --version
feather.exe --settings          # 启动后直接打开设置窗口
feather.exe --settings-page=associations   # 打开设置并跳到「文件关联」
```

Feather 是绿色便携软件：所有可写数据固定落在 exe 同级目录（或其子目录），不读写 `%APPDATA%` 等系统位置。整个目录拷贝即可迁移，删除目录即彻底卸载；若 exe 所在目录不可写（如 `Program Files`），启动时会明确提示并退出。

数据目录（exe 同级）：
- `settings.jsonc`：主题、字体、缩进、快捷键覆盖等（支持 `//` 与 `/* */` 注释）
- `settings.jsonc` 的 `languages.<语言>` 段可按语言覆盖缩进与快捷键；`languages\` 下的语言 JSON 也可写 `settings` 段
- `languages\`：语法高亮配置（首次运行自动生成，可直接编辑或新增）
- `themes\`：主题配置（首次运行自动生成 UI/语法分节 JSON）
- `assoc_icons\`：文件关联图标，文件名对应格式（`python.ico`、`js.ico`、`config_cfg.ico`…）
- `templates\`、`snippets\`：用户模板与代码片段（`index.json`）
- `session.json` / `crash\`：默认会话与 1 秒崩溃快照（关闭软件不询问，下次启动恢复）
- `recent_commands.json`：命令面板最近使用
- `plugins\` / `plugin-data\`：用户插件目录与插件 `storage` 持久化
- `plugins_registry.json`（可选）：插件更新源，供「检查插件更新」使用

## 语法高亮配置

每种格式对应 `languages/<id>.json`，新增格式只需新增一个配置文件。完整字段、格式化与文件关联/图标配置见 [docs/language-api.md](docs/language-api.md)：

```json
{
  "id": "foo",
  "name": "FooLang",
  "extensions": ["foo"],
  "aliases": ["foolang"],          // 别名（供 resolve_alias 解析；打开文件仍按扩展名）
  "kind": "code",
  "sample": "hello = 1\n",         // 自测样例（内置配置单测会跑）
  "settings": { "tab_width": 2 },  // 按语言覆盖缩进
  "line_comments": ["#"],
  "strings": ["\""],
  "numbers": true,
  "keywords": ["hello", "world"],
  "constants": ["magic"],
  "format": {                           // 可选：外部格式化器（stdin → stdout）
    "command": "myfmt",                 // PATH 中的命令名，或 settings.format.tool_paths 同名键
    "args": ["--stdin"],
    "label": "MyFmt"                    // 状态栏展示名，留空用 command
  },
  "association": {                      // 可选：纳入「设置 → 文件关联」
    "label": "FooLang 文件",
    "icon": "foo.ico",                  // assoc_icons 下的文件名或绝对路径
    "default_open": false               // true：settings 尚未覆盖时启动即启用关联
  }
}
```

`kind` 可取 `code` / `markup` / `markdown` / `ini` / `log` / `plain` / `regex`；`regex` 用于无需 grammar 的格式：

```json
{
  "id": "mylog",
  "name": "MyLog",
  "extensions": ["mylog"],
  "kind": "regex",
  "ignore_case": true,
  "rules": [
    { "pattern": "\\b(ERROR|FATAL)\\b", "style": "keyword" },
    { "pattern": "\\b\\d+ms\\b", "style": "number" }
  ]
}
```

`style` 取值与语义色一致：`keyword/string/comment/number/type/function/property/constant/tag/attribute/operator/heading/link/emphasis/codeblock/escape`。`rules` 也可与 `kind: "code"` 搭配做叠加着色：字符串/注释保持基础着色，其余区间允许规则覆盖（例如 PowerShell 的 `Get-ChildItem`、`-Path`、`$var`）。`grammar` 可指定内置 tree-sitter grammar（python/javascript/typescript/rust/csharp/json/html/css/bash）。查找顺序：`<安装目录>/languages/`（与 exe 同级，唯一数据目录）。

`format` 段让新格式无需改代码即可格式化：正文从 stdin 传入、结果从 stdout 读取，失败时保留原文；若语言同时命中内置分支，配置优先。`association` 段让新格式出现在「设置 → 文件关联」，并可用 `icon` 指定图标；`default_open: true` 会在 `settings.jsonc` 尚无该格式配置时于启动后直接启用，用户后续的开关写入 `settings` 后以其为准。

`.jsonc` 使用内置 JSONC 格式化：允许 `//`、`/* */` 注释与尾随逗号（输出时移除），格式化时保留注释；`.json` 仍按严格 JSON 解析。

## 文件关联

「设置 → 文件关联」列出 31 种格式（图标来自 `assoc_icons/`，命名与 CudaText 一致）。每一行：

- 右侧开关：开启后该格式的所有扩展名默认由 Feather 打开
- 左侧图标胶囊：点击选择自定义 `.ico`（可从 `assoc_icons/` 选，也可选任意 `.ico`）

实现方式：写入当前用户注册表 `HKCU\Software\Classes\.<扩展名>` → `Feather.<扩展名>`，并设置 `DefaultIcon` 与 `shell\open\command`，随后调用 `SHChangeNotify(SHCNE_ASSOCCHANGED)` 刷新资源管理器图标。关闭开关时，只有该扩展名仍指向 Feather 才会移除，避免覆盖其它程序的选择。若系统里已存在该扩展名的 UserChoice（在 Windows 设置中手动指定过默认应用），Windows 会优先使用它；此时请在「Windows 设置 → 默认应用」里确认一次。配置保存在 `settings.jsonc` 的 `associations` 段：

若希望让系统「记事本」入口（双击 `.txt` 等）由 Feather 接管，见 [docs/notepad-replacement.md](docs/notepad-replacement.md)：该文档仅提供 IFEO 注册表片段与撤销步骤，Feather 运行时保持注册表只读、不会自动写入。 

```jsonc
{
  "associations": {
    "python": { "enabled": true, "icon": "python.ico" },
    "rust":   { "enabled": true, "icon": "C:/icons/my-rust.ico" }
  }
}
```

## 快捷键

| 快捷键 | 功能 |
|-|-|
| `Ctrl+N / O / S` | 新建 / 打开 / 保存 |
| `Ctrl+Shift+S` | 另存为 |
| `Ctrl+W` | 关闭标签页 |
| `Ctrl+Z / Y` | 撤销 / 重做 |
| `Ctrl+F / H` | 查找 / 替换（`Enter` 下一个，`Shift+Enter` 上一个，`Tab` 切换到替换框） |
| `Ctrl+Shift+.` | 命令面板（`>` 命令 / `@` 符号 / `:` 行号） |
| `Ctrl+Tab / Ctrl+Shift+Tab` | 按最近使用顺序切换文档（可在设置中改为标签页顺序） |
| `Ctrl+= / Ctrl+- / Ctrl+0` | 放大 / 缩小 / 重置编辑器缩放；`Ctrl+滚轮` 同样缩放 |
| `Ctrl+Shift+\` | 转到配对括号 |
| `Ctrl+Shift+P` | 预览窗口开关 |
| `Ctrl+B / I` | 粗体 / 斜体（Markdown） |
| `Ctrl+Shift+X` | 删除线 |
| `Ctrl+1 / 2 / 3` | 一级 / 二级 / 三级标题 |
| `Ctrl+Shift+7 / 8 / 9` | 有序 / 无序 / 任务列表 |
| `Ctrl+Shift+Q` | 引用 |
| `Ctrl+Shift+O` | 大纲面板 |
| `Ctrl+Shift+[` | 折叠/展开当前标题 |
| `Shift+Alt+F` | 格式化文档 |
| `Ctrl+Tab` | 下一个标签页 |
| `Ctrl+加号 / 减号` | 调整字号 |

以上快捷键均可在「选项 → 设置」的图形界面中修改；插件命令的快捷键（清单 `@keybinding` 或设置覆盖）同样可配置。

## 插件（油猴式）

把 `.js` 文件放进 exe 同级的 `plugins\`，重启后加载。头部注释声明清单：

```javascript
// ==FeatherPlugin==
// @id          sort-lines
// @name        选中行排序
// @api         1.0                  // 最低 API 版本
// @match       *                    // 文件匹配
// @when        *                    // 语言作用域（可写 markdown,python）
// @events      command change:5     // 事件订阅，冒号后为优先级
// @grant       editor.read editor.write ui.notify
// @keybinding  Ctrl+Alt+S
// @order       100
// @menu        main                 // main / settings / palette / hidden
// ==/FeatherPlugin==

commands.register("sort-lines", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) return ui.notify("请先选中多行", "warn");
  const text = editor.getText().slice(sel.start, sel.end);
  const sorted = text.split(/\r\n|\n|\r/).sort((a, b) => a.localeCompare(b)).join(editor.eol());
  editor.replaceRange(sel.start, sel.end, sorted).then(() => ui.notify("已排序"));
});
```

示例插件：`plugins/`（排序、复制行、清理行尾、插入日期、字数统计——词数/选区统计常驻状态栏中部、Markdown 表格对齐、TODO 下划线），可随时删除或替换。

完整 API、事件、`ui.input/ui.pick/ui.panel`、状态栏文本（`status.set`）与权限模型见 [docs/plugin-api.md](docs/plugin-api.md)。插件 `storage` 自动持久化到 `plugin-data/<id>.json`；「设置 → 插件」支持 zip 安装，`tools/verify_plugins.py` 可校验清单。

## 性能（本机实测，release / x86_64-pc-windows-msvc / 静态 CRT）

| 指标 | 实测 | 目标 |
|-|-|-|
| 冷启动 → 首帧 | ≈ 150–350ms（视机器与杀软负载；插件在首帧后加载） | ≤ 300ms |
| 空文档私有内存 | ≈ 47MB | ≤ 80MB |
| 1MB Python（窗口切片高亮） | ≈ 55MB | ≤ 80MB |
| 预览窗口打开（原生 D2D） | ≈ 30～80ms，内存 +5～15MB | - |
| 便携 zip | ≈ 3.7MB（含 assoc_icons） | ≤ 8MB |

测量口径：`PrivateMemorySize64`（3 秒稳定值）；启动为 `App::new` → 首帧 `EndDraw`。不同 GPU / DPI / 系统字体缓存会影响数值。

## 当前限制

- `settings.jsonc`、`themes/*.json`、`languages/*.json` 修改后约 1 秒内自动生效；单个文件 JSON 损坏时保留旧配置并在状态栏提示
- `plugins/` 目录变化会自动热重载（按插件增量重建，其他插件状态不受影响）
- 自动闭合括号/引号需在对应 `languages/<id>.json` 显式写 `"auto_close": true`（仅 `kind: "code"`）；引号不做字符串上下文判断，`plain`/`markdown`/`ini`/`log` 等不适用
- 外部格式化（black / rustfmt / biome / prettier / clang-format / gofmt / google-java-format / CSharpier / shfmt / SQLFluff / PSScriptAnalyzer）需要工具位于 PATH 或 `format.tool_paths`
- 状态栏中部的提示（含插件 `ui.notify` 文本）一直保留到被新提示覆盖；词数/选区统计依赖示例插件「字数统计」，停用或删除该插件后不再显示
- 插件 `status.set` 写入的文本段当前仅存储、暂不在状态栏显示（见 plugin-api.md「已知限制」）；`ui.panel/input/pick` 为简化实现
- 原生预览仅支持 Markdown（SVG / mermaid 等不提供预览）；表格按网格渲染、代码块按围栏语言着色；仅显示本地图片，远程图片显示为占位文本
- 粘贴图片需要文档已保存，图片写入同级 `assets/` 目录并插入相对路径
- >50MB 文件只读，>200MB 拒绝打开；超过 `files.large_file_highlight_limit_mb`（默认 8，MB）关闭语法高亮并提示
- 无遥测、无自动更新

## 目录结构

```
crates/
  feather-core      缓冲/行索引/撤销/编码/设置/查找（无 Windows 依赖）
  feather-syntax    tree-sitter 运行时、窗口切片高亮、正则保底
  feather-format    内置 JSON/TOML/HTML/CSS + 外部格式化器
  feather-md        pulldown-cmark → 块模型 / HTML 导出
  feather-plugin    QuickJS 宿主、清单解析、权限与隔离
  feather-render    D2D 1.1 / DWrite / 主题
  feather-win       窗口、DPI、IME、剪贴板、文件对话框、原子保存、进程
  feather-app       消息泵、标签页、编辑交互、查找、命令面板、预览、设置面板
plugins/            示例插件（可删除）
languages/          语法高亮配置（新增 JSON 即可支持新格式）
samples/            示例文件
```

## 许可证

本项目采用 MIT OR Apache-2.0。第三方依赖均为 MIT / Apache-2.0 / BSD 系（`windows`、`ropey`、`tree-sitter`、`pulldown-cmark`、`rquickjs`、`toml_edit`、`serde`、`regex`、`encoding_rs`、`crossbeam-channel`）。
