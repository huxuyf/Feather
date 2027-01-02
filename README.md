# Feather 轻量文本编辑器

Feather（羽毛）是面向 Windows 10/11 的**绿色便携**轻量文本编辑器：单个 exe，即下即用，启动快、内存占用低、界面干净，一个 JS 脚本文件就能扩展功能。

![Feather 主界面](docs/screenshots/editor.jpg)

## 为什么选 Feather

- **快** —— 原生 Direct2D 渲染，冷启动到首帧约 150–350ms，空载内存约 47MB，打开大文件不卡顿
- **便携** —— 配置、会话、插件全部保存在 exe 旁，整个目录拷走即迁移、删掉即卸载，不写注册表、不碰 %APPDATA%
- **可扩展** —— 油猴式插件：一个 `.js` 文件放进 `plugins\` 目录即装即用，QuickJS 沙箱隔离运行
- **干净** —— 无遥测、无广告、无自动更新，安装包约 4MB

## 功能亮点

### 现代编辑体验

- 多标签页：「＋」新建、标签页「×」关闭（可在设置中隐藏），`Ctrl+Tab` 按最近使用顺序切换，`Ctrl+Shift+T` 找回刚关闭的标签，中键/右键/双击关闭方式自选
- 语法高亮内置 24 个语言包（Python / Rust / C / C++ / C# / Go / Java / JavaScript / TypeScript / HTML / CSS / Bash / PowerShell / SQL / Delphi-Pascal / Lua…），覆盖 60 多种扩展名；tree-sitter 精准着色，超大文件自动切片解析保持流畅
- 正则查找替换（边输入边跳到最近匹配，上下键调出搜索历史）、转到行、配对括号高亮与跳转、选中词全文高亮、`Ctrl+/` 切换注释
- 行操作：`Ctrl+D` 复制当前行到下一行、`Ctrl+K` 删除当前行、`Alt+↑` / `Alt+↓` 上下移动行、`Ctrl+J` 合并行（接缝两侧空白去掉、不加分隔符）、`Ctrl+Enter` / `Ctrl+Shift+Enter` 插入空行↓ / ↑（带当前行缩进）、`Ctrl+L` 选择当前行（连按向下多选一行）；排序 / 按数字排序 / 去重 / 反转 / 删除空行由内置插件「行操作」提供（`Ctrl+Alt+S` 排序选中行）
- 选中即可拖：按住选中文本拖到目标位置释放即移动；三击选中整行；拖选到窗口外自动滚动
- 编辑器字号缩放（`Ctrl+=` / `Ctrl+-` / `Ctrl+0` / `Ctrl+滚轮`）、`F11` 全屏、显示不可见字符
- 代码折叠：行号左侧常显折叠三角，Markdown 标题与代码围栏、函数 / 类 / 控制流、多行括号与块注释都能收合；`Ctrl+Shift+[` 折叠 / 展开当前区块，「查看」菜单可全部折叠 / 全部展开；可在设置中关闭
- 自动换行、行号、当前行高亮、缩进参考线、自动缩进、混合换行符检测提示，UTF-8 / UTF-16 / GBK 自动识别，换行风格与编码一键转换
- 回车智能续行：列表（`1. ` 续 `2. `、`- `/`* ` 同前缀）、任务列表（`- [ ] `）、行注释（`// ` `# ` `-- `）、Markdown 引用（`> `）与代码围栏；空项回车即退出；代码语言里光标夹在 `{|}` 中间回车展开为三行
- 贴心开关按需开启（默认关闭，不影响原有习惯）：智能 Home、保存时去除行尾空白、自动保存、窗口失焦时变暗

### Markdown 写作

![Markdown 预览](docs/screenshots/markdown-preview.jpg)

- 独立预览窗口实时渲染：表格网格、代码块按语言着色、任务框点击直接回写源码
- 预览窗口支持全选/复制、双击选词、三击选整块、表格按格选择；拖选出界自动滚动，右侧滚动条，方向键 / PgUp / PgDn / Home / End 滚动，`Ctrl+滚轮` 缩放，代码块长行自动换行
- 选中文字一键加格式：粗体、斜体、删除线、行内代码、标题、列表 / 任务列表、引用（快捷键或命令面板，如 `Ctrl+B` `Ctrl+I` `Ctrl+1`）
- 标题与代码围栏折叠，粘贴图片自动保存到 `assets\` 并插入引用
- 一键导出 HTML / PNG，或复制为 Word 兼容富文本
- 专注模式（淡化非当前段落）与打字机模式（光标行居中）

### 命令面板

![命令面板](docs/screenshots/command-palette.jpg)

- `Ctrl+Shift+.` 唤起：直接输入即混合搜索，`>` 只搜命令、`@` 跳文件内符号、`:` 跳转行号
- `@` 符号列表不限于 Markdown 标题：代码文件按语法树列出函数 / 类 / 方法 / 结构体 / 常量等，按嵌套层级缩进显示，回车即跳转
- 最近使用自动排序，插件命令同样可被检索

### 界面随心

![查看菜单](docs/screenshots/view-menu.jpg)

![全屏模式](docs/screenshots/fullscreen.jpg)

- 亮色 / 暗色 / 日光 / 高对比四套内置主题，可跟随系统深浅色自动切换
- 标题栏显示当前文件的完整路径，也可以隐藏：隐藏后菜单栏移到标签栏下方，最小化 / 最大化 / 关闭按钮移到标签栏右端，按住标签栏空白处即可拖动窗口。状态栏左侧是操作提示与插件信息，右侧是行 / 列、字符数、行数、缩放比例、编码、换行符和语言
- 标题栏、标签栏、行号、状态栏等界面元素随时开关；记住窗口位置与大小，显示器拔掉后自动移回可见区域
- 导航窗格：可开关的左侧目录树，显示当前文件所在目录；点文件夹展开、点上方「上级目录」逐级向上；只列文本格式；单击文件在当前页打开（当前页有未保存修改或编辑历史时改开新标签页），右键可新标签页打开或复制路径；各标签页各自记住目录、展开与滚动位置；可拖动右缘调宽，内容超出时出现滚动条，文件行显示格式图标，支持悬停高亮与键盘导航（点窗格后上下键移动、回车打开、Esc 返回编辑器）

### 油猴式插件

把 `.js` 文件放进 exe 同级的 `plugins\` 目录，约 1 秒内自动加载，无需重启。头部注释声明元信息，能力按需授权：

```javascript
// ==FeatherPlugin==
// @name        选中行排序
// @grant       editor.read editor.write ui.notify
// @keybinding  sort-lines=Ctrl+Alt+S
// ==/FeatherPlugin==

commands.register("sort-lines", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) return ui.notify("请先选中多行", "warn");
  const text = editor.getText().slice(sel.start, sel.end);
  const sorted = text.split(/\r\n|\n|\r/).sort((a, b) => a.localeCompare(b)).join(editor.eol());
  editor.replaceRange(sel.start, sel.end, sorted).then(() => ui.notify("已排序"));
}, "排序选中行");
```

命令的第三个参数是界面显示名，「插件」菜单、命令面板和快捷键设置里都显示它；`@keybinding 命令=组合键` 可为插件的每条命令声明默认快捷键。

内置 7 个示例插件：行操作、字数统计（状态栏常驻）、数字递增 / 递减、插入日期时间、Markdown 表格对齐、TODO 下划线高亮、Base64 / URL 编解码，均可直接删除或改造。完整 API 见 [docs/plugin-api.md](docs/plugin-api.md)。

## 便捷细节

- **图形化设置面板**：字体、缩进、主题、快捷键（含插件命令、按语言覆盖）全部可视化修改，无需手改配置
- **文件关联**：31 种格式一键设为「默认由 Feather 打开」，每种格式可自定义图标
- **崩溃无忧**：1 秒粒度自动快照，意外退出后自动恢复未保存内容；文件被其他程序修改或删除时及时提示
- **统一预览入口**：`Ctrl+Shift+P` 或「查看 → 预览」按当前文件格式分流——Markdown、CSV/TSV（表格呈现）、JSON（自动美化）、Jupyter Notebook（按单元格渲染）打开内置预览窗口；HTML / XHTML / SVG（需已保存）交给系统默认浏览器，相对路径资源照常加载
- **格式化**：内置 JSON / TOML / HTML / CSS 格式化，并可对接 black、rustfmt、prettier、gofmt 等外部工具（`Shift+Alt+F`）
- **新建模板**与**代码片段**（`Ctrl+Shift+I`）：片段支持 `${1:默认值}` 占位符、`$SELECTION` / `$TM_FILENAME` 等变量，插入后按 `Tab` / `Shift+Tab` 在占位符间跳转
- **打开终端**（`Ctrl+Alt+T`）：在当前文件所在目录启动 Windows Terminal / PowerShell / cmd，默认自动选择，可在设置中指定

### 常用快捷键

| 快捷键 | 功能 |
|--------|------|
| `Ctrl+N / O / S` | 新建 / 打开 / 保存 |
| `Ctrl+F / H` | 查找 / 替换 |
| `Ctrl+G` | 转到行 |
| `Ctrl+L` | 选择当前行（连按向下多选一行） |
| `Ctrl+/` | 切换注释 |
| `Ctrl+D` / `Ctrl+J` / `Ctrl+K` | 复制当前行到下一行 / 合并行 / 删除当前行 |
| `Ctrl+Enter` / `Ctrl+Shift+Enter` | 在下方 / 上方插入空行 |
| `Alt+↑` / `Alt+↓` | 上移 / 下移当前行 |
| `Ctrl+Shift+T` | 重新打开关闭的标签 |
| `Ctrl+Shift+[` | 折叠 / 展开当前区块 |
| `Ctrl+Shift+I` | 插入代码片段 |
| `Ctrl+Shift+.` | 命令面板 |
| `Ctrl+Tab` | 按最近使用切换文档 |
| `Ctrl+= / Ctrl+- / Ctrl+0` | 编辑器缩放 |
| `F11` | 全屏 |
| `Ctrl+Shift+P` | 预览（按当前文件格式自动分流） |
| `Ctrl+Alt+T` | 在当前文件所在目录打开终端 |
| `Shift+Alt+F` | 格式化文档 |

全部快捷键可在设置界面中修改。

## 性能参考

（release 构建 / x64 / 静态 CRT，本机实测）

| 指标 | 实测 |
|------|------|
| 冷启动 → 首帧 | ≈ 150–350ms |
| 空文档私有内存 | ≈ 47MB |
| 1MB Python 文件（窗口切片高亮） | ≈ 55MB |
| 便携 zip | ≈ 4.1MB |

## 获取与运行

- **下载**：前往 [Releases](https://github.com/huxuyf/Feather/releases) 获取便携完整包（含文档与示例插件，解压即用）或单个 `feather.exe`；开发构建见 Actions 页面的 artifact
- **运行**：`feather.exe` 直接启动并恢复上次会话；`feather.exe 文件路径` 打开指定文件；`feather.exe --settings` 直接打开设置窗口
- **从 0.3.0 或更早版本升级**：行操作改由内置插件 `line-ops.js` 提供（取代原「编辑 → 行操作」菜单及 `sort-lines.js`、`duplicate-line.js` 两个示例插件）。请用完整包升级，或手动把 `plugins\line-ops.js` 复制到原有的 `plugins\` 目录并删除这两个旧插件；只替换 exe 会缺少这些命令
- **升级 `line-ops.js` 到 2.0.0**：按键型行操作（复制当前行到下一行、删除当前行、上移 / 下移当前行、合并行、插入空行、选择当前行）已迁回内核「编辑 → 行操作」，插件只保留排序 / 去重等批量变换。旧版 `line-ops.js` 仍会注册这些命令并抢占同名快捷键（插件快捷键优先于内核命令），请一并更新 `plugins\line-ops.js`，否则 `Ctrl+D` / `Ctrl+J` / `Alt+↑↓` 走的还是旧插件实现

首次运行会在 exe 同级生成 `settings.jsonc`（支持注释）、`languages\`、`themes\`、`plugins\` 等数据目录——全部可直接编辑、随目录整体迁移。若 exe 所在目录不可写（如 `Program Files`），启动时会明确提示。

## 从源码构建

需要 Rust（MSVC 或 GNU Windows 工具链均可）：

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release -p feather-app
```

单测：`cargo test --workspace`（其中 `feather-core`、`feather-syntax` 等核心 crate 不依赖 Windows，任意平台可跑）。

## 文档

- [插件 API 与权限模型](docs/plugin-api.md)
- [语法高亮与新增语言配置](docs/language-api.md)
- [接管系统记事本说明](docs/notepad-replacement.md)

## 许可证

MIT OR Apache-2.0 双许可。第三方依赖均为 MIT / Apache-2.0 / BSD 系许可。
