# Feather 语言配置 API

Feather 的格式支持完全由配置文件驱动：一个 `languages/<id>.json` 同时描述**语法高亮**、**外部格式化器**、**文件关联**与**文件图标**。把文件放进语言目录并重启即可生效，无需改代码或重新编译。

- 数据目录：exe 同级（绿色便携，不读写 `%APPDATA%`），语言配置位于 `<exe 同级>\languages\`
- 加载时机：启动时扫描 `languages\*.json`；新增或修改配置后需重启应用
- 内置配置：首次运行会把缺失的内置语言文件写入该目录；已存在的文件不会被覆盖
- 覆盖规则：先加载内置配置，再加载目录中的 `*.json`；同 `id` 时目录文件覆盖内置配置
- 文件格式：**严格 JSON**（不支持 `//` 注释、尾随逗号、UTF-8 BOM）；解析失败的配置会被静默跳过
- 扩展名匹配不区分大小写；`id` 同时用于 `settings.jsonc` 的语言覆盖（`languages.<id>`）与插件清单的 `@when`
- 本文键名与代码一致（snake_case），例如 `settings.format.tool_paths`；`settings.jsonc` 中不识别 camelCase 写法

## 最小示例

```json
{
  "id": "foo",
  "name": "FooLang",
  "extensions": ["foo"],
  "kind": "code",
  "line_comments": ["#"],
  "strings": ["\""],
  "numbers": true,
  "keywords": ["if", "else", "return"]
}
```

## 完整示例

一个文件即可同时声明三种能力（示例格式 `foo`）：

```json
{
  "id": "foo",
  "name": "FooLang",
  "extensions": ["foo", "fooz"],
  "aliases": ["foolang"],
  "kind": "code",
  "sample": "# demo\nif ready {\n  say \"hello\"\n}\n",
  "settings": { "tab_width": 2, "use_spaces": true, "auto_indent": true, "continue_lists": true, "continue_comments": true },
  "line_comments": ["#"],
  "block_comment": ["/*", "*/"],
  "strings": ["\"", "'"],
  "numbers": true,
  "keywords": ["if", "else", "return", "while", "for"],
  "constants": ["true", "false", "null"],
  "type_keywords": ["int", "string", "bool"],
  "operators": ["+", "-", "=="],
  "ignore_case": false,
  "format": {
    "command": "myfmt",
    "args": ["--stdin"],
    "label": "MyFmt"
  },
  "association": {
    "label": "Foo 文件",
    "icon": "foo.ico",
    "default_open": false
  }
}
```

## 字段总表

| 字段 | 类型 | 默认值 | 说明 |
|-|-|-|-|
| `id` | string | 文件名（去扩展名） | 语言唯一标识；留空时用文件名兜底。建议显式填写 |
| `name` | string | 空 | 显示名；也作为文件关联显示名的兜底 |
| `extensions` | string[] | `[]` | 文件扩展名，不带 `.`；决定打开文件时的高亮语言 |
| `aliases` | string[] | `[]` | 额外别名；供 `resolve_alias` 按别名解析语言（当前版本打开文件只按 `extensions` 匹配） |
| `kind` | string | `"plain"` | 高亮算法：`code` / `regex` / `markup` / `markdown` / `ini` / `log` / `plain` |
| `auto_close` | bool | `false` | 仅 `kind: "code"` 生效：自动闭合 `()`/`[]`/`{}`/`""`、右符越过、包裹选区、退格删对 |
| `grammar` | string | 无 | 内置 tree-sitter 语法名；见「tree-sitter」 |
| `keywords` | string[] | `[]` | 关键字 |
| `constants` | string[] | `[]` | 常量（如 `true`、`$null`） |
| `type_keywords` | string[] | `[]` | 类型名（如 `int`、`string`） |
| `line_comments` | string[] | `[]` | 行注释标记，如 `["#"]`、`["//"]` |
| `block_comment` | string[2] | 无 | 块注释起止标记，必须正好两个非空字符串 |
| `strings` | string[] | `[]` | 引号字符；**只支持单字符**，如 `["\"", "'"]` |
| `backslash_escape` | bool | `true` | 字符串里的 `\` 是否按转义跳过下一字节；Pascal 这类没有 `\` 转义的语言设为 `false`，否则 `'C:\Temp\'` 会吞掉闭合引号 |
| `numbers` | bool | `true` | 是否着色数字 |
| `operators` | string[] | `[]` | 运算符表；仅在 tree-sitter 语法生效时使用 |
| `ignore_case` | bool | `false` | 关键字/常量/类型/注释标记/正则规则是否忽略大小写 |
| `rules` | object[] | `[]` | 正则着色规则；`kind: "regex"` 时作为唯一着色来源，`kind: "code"` 时作为叠加层（字符串/注释优先，其余可被规则覆盖） |
| `sample` | string | 无 | 自测样例；仓库内置配置的单测会实际跑一次高亮，不参与运行时 |
| `settings` | object | `{}` | 按语言覆盖缩进与回车续行：`tab_width` / `use_spaces` / `auto_indent` / `continue_lists` / `continue_comments` |
| `format` | object | 无 | 外部格式化器；见「格式化」 |
| `association` | object | 无 | 文件关联与图标；见「文件关联与图标」 |

## 语法高亮

### kind 选择

| kind | 行为 |
|-|-|
| `code` | 通用词法着色：块注释、行注释、字符串、数字、关键字、类型、常量；配置了 `rules` 时再叠加规则 |
| `regex` | **只用** `rules` 正则着色；`keywords`/`strings`/`line_comments` 等在本 kind 下不生效 |
| `markup` | HTML/XML 风格：标签整体、标签名、属性名、属性值；支持 `block_comment` |
| `markdown` | Markdown 专用：标题、围栏代码块、引用、列表符号、行内代码、粗体/斜体、链接 |
| `ini` | 行首 `[section]` 作为标题，`key = value` 的 key 作为属性、value 作为字符串；`line_comments` 前缀匹配（区分大小写） |
| `log` | 不着色 |
| `plain` | 不着色 |

如果同时写了 `grammar` 且语法可用，tree-sitter 结果优先；`kind` 只作为语法不可用时的兜底。

### `code` 的扫描规则

- **块注释**：`block_comment` 可配置一对标记，优先于行注释匹配。未闭合时一直着色到本次扫描范围末尾
- **Pascal / Delphi** 的 `id` 为 `pascal` 且 `block_comment` 为 `["{", "}"]` 时，也识别 `(* … *)` 块注释。`$` 紧随起始符、后接英文字母且注释闭合时，整条编译指令按 `keyword` 着色，例如 `{$IFDEF DEBUG}`、`(*$R+*)`。字符串、行注释和普通块注释里的指令示例保持原色
- **行注释**：标记为纯符号（`#`、`//`、`--`）时直接匹配；标记首/尾是字母数字时要求单词边界（如 `rem` 不会命中 `prem`）；多个标记同时命中取最长
- **字符串**：仅识别单字符引号；`backslash_escape` 为 `true`（默认）时 `\` 视为转义并跳过下一个字节，为 `false` 时 `\` 是普通字符；遇到换行强制结束（不支持 here-string / 多行字符串）
- **数字**：以 ASCII 数字开头，向后吞并 ASCII 字母数字及 `.`、`_`、`x`、`X`
- **标识符**：起始为 `A-Z a-z _ $`，后续为 `A-Z a-z 0-9 _ $`；命中后按 `keyword` → `type_keyword` → `constant` 顺序判定
- 因此 `$true` 这类带 `$` 的常量可以写在 `constants` 里；而 `-eq`、`-ErrorAction` 这类以 `-` 开头的词元**无法**作为关键字命中，可改用 `rules` 叠加着色
- 非 ASCII 标识符不参与识别；`ignore_case` 只做 ASCII 大小写折叠
- `operators` 在 `code` 下不生效（仅 tree-sitter 路径使用）

### 正则规则（`kind: "regex"` 或 `kind: "code"` 叠加）

```json
{
  "id": "mylog",
  "name": "MyLog",
  "extensions": ["mylog"],
  "kind": "regex",
  "ignore_case": true,
  "rules": [
    { "pattern": "\\b(ERROR|FATAL)\\b", "style": "keyword" },
    { "pattern": "\\b\\d+ms\\b", "style": "number" },
    { "pattern": "\"[^\"]*\"", "style": "string" }
  ]
}
```

- `pattern` 为 Rust `regex` 语法；编译失败或 `style` 不认识的规则会被丢弃
- 规则按数组顺序参与竞争：先按起始位置，再按规则顺序取第一个，后续重叠匹配被跳过
- 正则始终按多行模式编译；`ignore_case: true` 时忽略大小写
- `style` 取值：`keyword` / `string` / `comment` / `number` / `type` / `function` / `property` / `constant` / `tag` / `attribute` / `operator` / `heading` / `link` / `emphasis` / `codeblock` / `escape`；`plain` 表示不着色
- `regex` 不会叠加 `code` 的关键字着色，需要着色什么就写全什么

### tree-sitter

`grammar` 只接受以下内置名：`python`、`javascript`、`typescript`、`rust`、`csharp`（或 `c-sharp`）、`json`、`html`、`css`、`bash`（或 `shell`）。写错名字不会报错，会静默退回 `kind` 的配置着色。

- 语法节点映射是通用规则（包含 `comment` / `string` / `number` / `type_identifier` / `property_identifier` / `call` / `function` 等命名的节点）；并非为某一门语言定制
- 关键字/常量/类型的最终判定仍会参考配置中的词表
- 超过 256KB 的文件改为「可见窗口 ±96KB」切片解析，不保留整棵树

### sample 与自测

`sample` 只在仓库内置配置的单测中使用：`cargo test -p feather-syntax` 会遍历内置语言，对每个有 `sample` 的配置实际跑一次高亮，若产生不了任何着色区间则测试失败。用户目录中的配置不会自动参与该测试，但仍建议填写，便于人工核对。

### settings：按语言覆盖缩进与回车续行

```json
"settings": { "tab_width": 2, "use_spaces": true, "auto_indent": true, "continue_lists": true, "continue_comments": true }
```

优先级：语言 JSON 的 `settings` > `settings.jsonc` 的 `languages.<id>` > `settings.jsonc` 的全局 `editor`。`tab_width` 小于 1 时按 1 处理。

回车时的上下文动作（均要求空选区，光标位置见各项）：

- **`continue_lists`**（默认开）：光标在行尾时续接列表前缀——`1. xxx` 续 `2. `（序号 +1），`- `/`* `/`+ ` 续同前缀，任务列表项（`- [ ] 待办` / `- [x] 已办`）续未勾选的 `- [ ] `；空列表项（含空任务项）回车清除前缀退出列表。所有语言生效，Markdown 也受此开关控制。
- **`continue_comments`**（默认开）：光标在整行注释的行尾时，下一行续接同一注释前缀（`// `、`# `、`-- `；`///`、`//!`、`---` 等延伸写法原样保留）；只有前缀的空注释行回车清除退出。注释起始串取自语言配置的 `line_comments`（多个时取行首匹配的最长者）。只看行首，不解析语法——多行字符串里恰好以注释符开头的行也会续行。Markdown 没有行注释语义（`#` 是标题），不受影响。
- **括号对展开**（无独立开关）：代码语言（`kind = code`）且开启自动缩进时，光标夹在空括号对中间（`{|}`、`(|)`、`[|]`）回车展开为三行，闭合括号与开括号同行缩进。

Markdown 另有两种不受开关控制的专属续行：代码围栏（行尾 ```` ``` ```` 自动补闭合）与引用块（`> 引用` 续 `> `，嵌套引用逐层保留，空引用项退出）。

### 大文件限制

- 超过 8MB 不再做语法高亮（当前版本为固定阈值）
- 超过 50MB 以只读模式打开，超过 200MB 拒绝打开

## 格式化

在语言配置里声明 `format`，即可为新格式接入外部格式化器（正文走 stdin，结果读 stdout）：

```json
"format": {
  "command": "myfmt",
  "args": ["--stdin"],
  "label": "MyFmt"
}
```

| 字段 | 类型 | 说明 |
|-|-|-|
| `command` | string | 可执行文件名或绝对路径；为空表示未配置，回退内置分支 |
| `args` | string[] | 原样传给命令的参数，不展开占位符、不经 shell |
| `label` | string | 状态栏/提示中的来源名；留空使用 `command` |

行为约定：

- **优先级**：`command` 非空时优先使用配置；为空时按语言 `id` 走内置分支（json/toml/html/xml/svg/css/scss/less/js/ts/md/yaml/python/rust），其余返回「该语言暂不支持格式化」
- **JSONC**：`.jsonc` 使用内置 JSONC 分支，允许 `//`、`/* */` 注释与尾随逗号（输出时移除尾随逗号），格式化时保留注释；`.json` 仍按严格 JSON 解析
- **命令解析**：先查 `settings.jsonc` 的 `format.tool_paths.<command>`（同名键），否则按 `command` 从 PATH 查找
- **执行方式**：直接创建进程，不经过 `cmd /c`；工作目录为当前文件所在目录；10 秒超时后强杀
- **输入输出**：待格式化文本（整篇或选区）写入 stdin；只有退出码为 0 且 stdout 是 UTF-8 才采纳
- **换行**：原文以换行结尾时，保证结果也以换行结尾；原文无结尾换行时不做追加
- **失败处理**：未找到命令、超时、非零退出（展示 stderr）、输出非 UTF-8 都会提示「格式化失败」，原文保持不变
- **触发入口**：「格式化文档」「格式化选区」，以及 `settings.jsonc` 中 `format.on_save: true` 时的保存流程；手动格式化会把结果转换成文档当前的 EOL，保存时格式化则直接写回格式化结果
- 不能引用文件路径（没有 `{path}` 占位符）；依赖文件名的工具请把文件名写进 `args`

示例（Python，使用 black）：

```json
"format": { "command": "black", "args": ["-q", "-"], "label": "black" }
```

内置语言配置已为部分语言预置 `format` 段，工具装好后即可直接格式化（均可通过 `format.tool_paths` 指定绝对路径）：

| 语言 | 命令 | 参数 |
|-|-|-|
| cpp（C/C++） | `clang-format` | `--style=file --assume-filename=stdin.cpp` |
| csharp | `csharpier` | 无（管道输入时结果写 stdout） |
| go | `gofmt` | 无 |
| java | `google-java-format` | `-` |
| bash（sh/bash/zsh/fish） | `shfmt` | 无 |
| sql | `sqlfluff` | `format --dialect ansi --nocolor -` |
| powershell | `pwsh` | `-NoProfile -Command "Invoke-Formatter -ScriptDefinition ([Console]::In.ReadToEnd())"` |

预置项的安装与调整说明：

- **SQL（SQLFluff）**：先 `pip install sqlfluff`；`--dialect` 按实际数据库改成 `postgres` / `mysql` / `sqlite` / `tsql` 等（`sqlfluff dialects` 可查）；`--nocolor` 防止 ANSI 颜色码混入输出；项目内有 `.sqlfluff` 时可去掉 `--dialect` 让工具自行读取。
- **PowerShell（PSScriptAnalyzer）**：先 `Install-Module PSScriptAnalyzer -Scope CurrentUser`；PowerShell 7 命令名为 `pwsh`，Windows PowerShell 5.1 可把 `command` 改为 `powershell`。
- 若提示「未检测到 xxx」，在 `settings.jsonc` 的 `format.tool_paths` 中把命令名映射到可执行文件绝对路径；新生成的配置已预置 `clang-format`、`gofmt`、`google-java-format`、`csharpier`、`shfmt`、`sqlfluff`、`pwsh` 等键。
- 已有 `languages\*.json` 不会被自动覆盖；从旧版本升级时需手动补上 `format` 段或删除文件让程序重新生成。

batch、ini、log、plain 没有通用的 stdin 格式化器；手头若有支持 stdin → stdout 的工具，可按同样方式接入。

`settings.jsonc` 中的相关配置（键名为 snake_case）：

```jsonc
{
  "format": {
    "on_save": false,
    "tool_paths": {
      "myfmt": "D:/tools/myfmt.exe"
    }
  }
}
```

## 文件关联与图标

`association` 段让语言进入「设置 → 文件关联」列表，并可指定 Explorer 图标：

```json
"association": {
  "label": "Foo 文件",
  "icon": "foo.ico",
  "default_open": false
}
```

| 字段 | 类型 | 说明 |
|-|-|-|
| `label` | string | 关联列表显示名；留空依次回退到语言 `name`、`id` |
| `icon` | string | `assoc_icons` 下的文件名或绝对路径；留空使用 `<id>.ico` |
| `default_open` | bool | `settings.jsonc` 尚无该格式配置时，启动后是否直接启用关联；默认 `false` |

行为约定：

- **扩展名来源**：新 `id` 使用语言配置的 `extensions`（为空则不会出现在列表）；内置格式 id 的扩展名以内置表为准，`association` 只覆盖显示名/图标/默认开关
- **图标解析**：`settings.jsonc` 的 `associations.<id>.icon` > 语言 `association.icon` > `<id>.ico`；相对文件名在 `<exe 同级>\assoc_icons\` 中查找，绝对路径直接使用
- **未找到图标的后果**：启用关联会被跳过，不会写入注册表；启动时静默跳过，在设置界面切换时会提示「找不到图标文件」
- **default_open 优先级**：只要 `settings.jsonc` 中存在该 `id` 的 `associations` 项，就以该项的 `enabled` 为准；用户界面开关会写回 `settings.jsonc`
- **生效时机**：启动时统一应用；在设置界面切换后立即写入注册表并刷新资源管理器图标
- **写入内容**：`HKCU\Software\Classes\.<扩展名>` → `Feather.<扩展名>`，包含 `DefaultIcon` 与 `shell\open\command`；关闭时仅当该扩展名仍指向 Feather 才移除
- **UserChoice**：若 Windows 设置中已为该扩展名手动指定过默认应用，系统会优先使用它；需要到「Windows 设置 → 默认应用」确认一次

手工启用（等价于设置界面开关）：

```jsonc
{
  "associations": {
    "foo": { "enabled": true, "icon": "foo.ico" }
  }
}
```

内置格式 id（新增格式请避开这些 id，除非有意覆盖）：

```text
assembly(asm,s) batch(bat,cmd) c(c,h) cpp(cpp,cc,cxx,hpp,hh,hxx)
csharp(cs,csx) css(css,scss,less) csv(csv,tsv) diff(diff,patch)
go(go) html(html,htm,xhtml,vue,svelte) ini(ini) config_cfg(cfg)
config_conf(conf) config_props(properties) java(java) js(js,mjs,cjs,jsx)
json(json,jsonc,json5,geojson) kotlin(kt,kts) log(log,out,err)
markdown(md,markdown,mdx) pascal(pas,dpr,dpk,inc,pp,lpr) powershell(ps1,psm1,psd1)
python(py,pyw,pyi)
rst(rst) rust(rs) shell(sh,bash,zsh,fish) sql(sql) text(txt,text)
toml(toml) typescript(ts,mts,cts,tsx) xml(xml,xsl,xslt,svg,xaml,csproj,resx)
yaml(yaml,yml)
```

新增格式使用自定义 id（如 `foo`）即可；与内置 id 同名时会覆盖内置项的显示名与图标，但扩展名仍取内置表。

## 常见问题与限制

- **配置被忽略**：JSON 语法错误（含注释、尾随逗号、BOM）、`kind` 等枚举值拼写错误都会导致整份配置被静默跳过；未知字段名不报错但也不会生效；`languages` 目录外的文件不加载；修改后未重启
- **扩展名冲突**：多个配置声明同一扩展名时，按 `id` 排序靠后的配置生效；请避免重复
- **语法高亮缺失**：`kind` 为 `plain`/`log`；把 `rules` 用在了 `kind: "code"`；文件超过 8MB
- **PowerShell 等高亮精度有限**：`code` 词法不支持 here-string、反引号转义、`-参数` 着色；需要精确高亮只能等待宿主增加对应 tree-sitter grammar（当前配置无法注册新 grammar）
- **Pascal 自定义配置** 如果覆盖了内置配置，请保留 `rules` 中的数字规则以识别 `$FF`、`#13`、`%1010` 等字面量，并设置 `backslash_escape: false` 让 `'C:\Temp\'` 正常收尾
- **格式化失败**：命令不在 PATH 且未配置 `tool_paths`；参数顺序不适配；工具要求文件路径而非 stdin；输出非 UTF-8；超过 10 秒
- **关联未生效**：没有语言配置文件（新 id 无从得知扩展名）；图标不存在；`default_open` 被 `settings.jsonc` 中的显式开关覆盖；系统 UserChoice 优先
- **键名写法**：`settings.jsonc` 使用 snake_case（`tool_paths`、`on_save`、`large_file_highlight_limit_mb`），写 camelCase 不会生效

## AI 生成配置检查清单

1. 选择不与内置 id 冲突的 `id`，并与文件名保持一致
2. `extensions` 不带点、小写；确保与需求中的后缀一致
3. 选择正确的 `kind`：一般语言用 `code`；无法用关键字覆盖的日志/自定义文本用 `regex`；HTML 类用 `markup`
4. `block_comment` 只写一对；`strings` 只写单字符引号
5. 大小写不敏感的语言设 `ignore_case: true`
6. 需要高亮正确性更高的语言，优先考虑现有 9 种 `grammar`；否则接受词法的已知限制
7. 写一个能产生着色的 `sample`
8. 需要格式化时填写 `format.command`，并确认命令存在或已配置 `format.tool_paths`
9. 需要默认打开/图标时填写 `association`，并保证 `<exe 同级>\assoc_icons\<icon>` 存在
10. 保存为 UTF-8（无 BOM）的严格 JSON，放进 `languages\` 后重启验证

验证命令（仓库开发态）：

```powershell
cargo test -p feather-syntax    # 内置配置解析、扩展名解析、样例高亮
cargo test -p feather-app       # 关联表合并与图标文件校验
```
