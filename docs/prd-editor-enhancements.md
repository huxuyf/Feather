# Feather 编辑体验增强 · 产品开发需求文档(PRD)

| 项 | 内容 |
|-|-|
| 文档版本 | v1.4(2026-12-02) |
| 需求来源 | Zed 借鉴分析(FE-1~FE-11,经代码核对确认均为净新增);Helix 借鉴分析(v1.1 增补:新增 FE-12~FE-14,FE-1/2/3/6/8/11 对照补充);Notepad++ 借鉴分析(v1.2 增补:新增 FE-15;核实「启动会话恢复」「定期快照备份」已由既有机制完整覆盖,不立项);Notepad3 借鉴分析(v1.3 增补:新增 FE-16~FE-21;核实「编码检测/按编码重新打开」已由 `file.reopen*` 覆盖,本批仅补「转码保存」与「换行转换」;「替代系统记事本」受注册表只读约束,以文档交付);v1.4 按需求方要求移除 FE-11、FE-14、FE-16、FE-17(不立项,编号不复用) |
| 适用基线 | 仓库现状:crates 8 个、插件 API v1.2、README 所列功能与性能口径 |
| 读者 | 本项目开发者(可直接照此开发) |
| 关联文档 | [README.md](../README.md) · [docs/plugin-api.md](plugin-api.md) · [docs/language-api.md](language-api.md) |

---

## 1. 背景与目标

对照 Zed、Helix、Notepad++ 与 Notepad3 的设计经验,为 Feather 补齐一组「收益大、改动少、不影响已有功能」的编辑体验与工程性功能。全部需求满足:

1. **技术栈与框架不动**:Rust 单进程 + Direct2D 1.1/DirectWrite + ropey + tree-sitter + QuickJS(rquickjs)全部沿用;**不新增任何 crate 依赖**。
2. **纯增量**:每项功能默认关闭或无配置时行为与现状完全一致;每项可独立开发、独立回退。
3. **便携性原则不变**:所有新配置仍落在 `settings.jsonc`、`languages\*.json`、`themes\*.json`,不新增数据目录、不读写系统位置(注册表只读)。
4. **性能预算沿用 README 目标**:冷启动 ≤300ms、空文档内存 ≤80MB;新增轮询与绘制不得使预算劣化。

## 2. 范围

### 2.1 需求总表

| 编号 | 功能 | 实现形态 | 里程碑 | 预估代码量 |
|-|-|-|-|-|
| FE-1 | 命令面板模糊匹配 | 内核 | M3 | 100–200 行 |
| FE-2 | 括号配对高亮 + 跳转 | 内核 | M3 | ≈150 行 |
| FE-3 | 自动闭合括号/引号 | 内核 | M4 | ≈150 行 |
| FE-4 | 设置/主题/语言配置热重载 | 内核 | M1 | 120–180 行 |
| FE-5 | 插件热重载 | 内核 | M1 | 80–120 行 |
| FE-6 | 外部文件变更检测 | 内核 | M2 | 120–200 行 |
| FE-7 | 自动保存(默认关) | 内核 | M2 | 80–120 行 |
| FE-8 | 选中文本高亮全部匹配 | 内核 | M3 | 100–150 行 |
| FE-9 | 缩进参考线 | 内核 | M3 | 100–130 行 |
| FE-10 | 智能 Home | **内核**(2026-12-04 由插件并入,见 FE-10 节) | M4 | 设置项 + 按键处理 ≈60 行 |
| FE-12 | 数字递增/递减 | **插件**(附录 C) | M3 | 内核 0 行;插件 JS ≈60–80 行 |
| FE-13 | Markdown 代码围栏嵌入高亮 | 内核 | M4 | ≈300–400 行 |
| FE-15 | Ctrl+Tab 最近使用(MRU)文档切换 | 内核 | M3 | ≈75–100 行 |
| FE-18 | 编辑器字号缩放 | 内核 | M3 | ≈80–150 行 |
| FE-19 | 换行 / 编码转换命令 | 内核 | M3 | ≈60–100 行 |
| FE-20 | 替代系统记事本 | **文档**交付 | M4 | 内核 0 行;文档 1 篇 |
| FE-21 | 非活动窗口变暗 | 内核 | M4 | ≈40–60 行 |

### 2.2 实现形态判定(为什么 FE-10、FE-12 走插件,FE-20 走文档)

判定依据为插件 API v1.2 的实际能力边界(`docs/plugin-api.md`):

| 功能 | 形态 | 一句话理由(对照 API 事实) |
|-|-|-|
| FE-1 | 内核 | 命令面板过滤是内核逻辑,插件无面板钩子 |
| FE-2 | 内核 | 高亮属渲染层;跳转须与高亮共用同一扫描器与语义,插件重复实现会产生行为分叉 |
| FE-3 | 内核 | 需在**插入前**拦截按键;插件只有事后 `change` 事件与 `beforeSave` 否决,无输入拦截点 |
| FE-4 | 内核 | 需文件系统 mtime 轮询与消息泵定时器;插件「无网络、无进程、无定时器 API」,亦无文件 API |
| FE-5 | 内核 | 修改对象就是插件宿主本身(`PluginHost::reload` 通道),不可能由插件实现 |
| FE-6 | 内核 | 需 `Document.file_mtime` 与磁盘比对;插件无文件系统 API |
| FE-7 | 内核 | 需失焦事件与延时器;插件无定时器/失焦事件,且必须走内核原子保存路径 |
| FE-8 | 内核 | 需与查找高亮互斥让位(需感知查找状态),并复用 `search_all` 与查找绘制路径;`decorations` 无法满足 |
| FE-9 | 内核 | 渲染层新增;`decorations` 的语义色映射不覆盖参考线 |
| FE-10 | **插件** | `editor.read`(getCursor/getLine)+ `editor.write`(setSelection)足以完整实现;零内核改动,卸载/解绑即恢复旧行为,与「油猴式」定位一致 |
| FE-12 | **插件** | 「读 → 变换 → 写回」已被 API 完整覆盖:`editor.read`(getCursor/getLine)+ `editor.write`(replaceRange/setSelection);sort-lines 示例插件已验证同模式,零内核改动 |
| FE-13 | 内核 | 高亮属解析/渲染层;需访问语言注册表与各语言高亮路径,`decorations` 只做语义色装饰无法接管 |
| FE-15 | 内核 | 标签页激活顺序是应用层状态,切换须与标签页关闭/重定向逻辑联动;插件 API 无标签页枚举与激活能力 |
| FE-18 | 内核 | 滚轮/键位事件与布局重排属应用/渲染层;插件无窗口事件与布局 API |
| FE-19 | 内核 | 修改 `doc.encoding`/`doc.eol` 后走现有编码保存路径(`Document::encoded_bytes`);插件无文档属性与文件 API |
| FE-20 | **文档** | 依赖 IFEO 注册表写入,违反全局约束 3「注册表只读」;不做内核功能,仅提供操作文档与 `.reg` 示例,由用户显式执行 |
| FE-21 | 内核 | 需 `WS_EX_LAYERED`/`SetLayeredWindowAttributes` 与 `WM_ACTIVATE`;插件无窗口与系统能力 |

### 2.3 非目标(本期不做)

以下项在借鉴分析中已评估,因改动大或触及框架层,本期明确不做、后续单独立项:

- LSP 客户端(需新增 crate、异步消息循环、子进程管理,触及 `feather-win`)
- 项目级多文件查找替换(需新结果列表 UI 与目录遍历,约 500+ 行)
- 多光标(选区模型从单个 `Selection` 变为集合,贯穿编辑/撤销/绘制)
- 分屏(需面板布局系统,UI 框架级改动)；文件树侧栏已由 [prd-nav-pane.md](prd-nav-pane.md) 立项并实现
- Minimap(需扩展离屏渲染管线)
- 键位 when 上下文表达式(需重设计快捷键匹配层)
- 字形 shaping 缓存(性能专项,非功能点,单独立项)
- Ctrl+Tab 按住弹出文档预览浮层(npp 式 overlay;需浮层面板 UI,后续单独立项)
- 多语言 UI 语言包(Notepad3 提供完整本地化;需重构 UI 字符串层,后续单独立项)
- NFO/ANSI art 渲染(需点阵字体管线,彩蛋级功能,后续单独立项)
- 内嵌 Scintilla/Lexilla 替换自研编辑控件(与既有 Direct2D 自研渲染路线冲突,非功能点)

---

## 3. 全局约束与原则(适用于全部 FE)

1. 不新增 crate、不引入新第三方库;仅使用现有依赖(`windows`、`ropey`、`tree-sitter`、`serde`、`regex` 等)。
2. 所有开关的默认值必须保证「未配置 = 现状行为」。
3. 内核可测逻辑(扫描、评分、判定)放入 `feather-core`,保证 `cargo test -p feather-core` 在任意平台可跑;Windows 侧实现放 `feather-win` / `feather-app`。
4. 命令注册遵循现有 `CmdDef { id, key, label, accel }` 表;命令键命名 `域.蛇形名`。
5. 设置与主题键均为 snake_case,与现有文件一致;旧配置/旧主题文件(不含新键)解析不报错,行为不变。
6. 插件 API 版本保持 1.2,本期不新增宿主 API(FE-10、FE-12 仅用现有 API)。
7. 新增的周期性工作(配置轮询、插件目录轮询、mtime 比对、autosave 检查)共用**一个 1 秒定时器**(`SetTimer` → `WM_TIMER`),不各自开线程。
8. **防抖纪律**(借鉴 Helix `helix-event` 的 `AsyncHook` 模式,不引入其框架):所有跟随高频输入事件的重活(选区变化后的 occurrence 计算、配置轮询命中后的重载、自动保存判定)统一走「事件 → 可取消的延迟任务」,固定延迟窗口内新事件重置计时,到期执行,期间可取消;不在事件回调内同步做重活,不各自开线程,周期性工作仍按第 7 条共用定时器。现有落点:FR-4.2(500ms 防抖)、FR-8.1(100ms 节流)。

---

## 4. 功能需求

### FE-1 命令面板模糊匹配

**概述**:替换命令面板(默认混合模式、`>` 命令、`@` 符号、最近文件)的过滤逻辑为统一评分;`:` 行号不参与(纯数字)。借鉴 Zed fuzzy 思路。

**FR-1.1** 查询与候选均小写化后做**按序子序列匹配**,查询字符无法全部按序命中则淘汰。
**FR-1.2** 基础分三档:完全前缀命中 > 词首命中(候选名首字符,或 `-`、`_`、`.`、`/`、空格之后的首字符)> 普通子序列。
**FR-1.3** 加分项:连续命中段每段加分;查询首字符命中候选首字符加分。
**FR-1.4** 同分候选按现有「最近使用」次序排序(命令沿用 `recent_commands.json` 顺序;文件沿用最近文件列表顺序)。
**FR-1.5** 空查询时列表与现状完全一致(混合命令 + 最近文件)。
**FR-1.6** 无候选时显示空列表与提示,不崩溃。

**改动范围**:`feather-core` 新增 `src/fuzzy.rs`(纯评分函数,可单测,≈60–100 行)+ `feather-app/src/app.rs` 调色板过滤处接线(≈40–100 行)。合计 100–200 行。

**AC-1.1** 输入 `stx` 能命中「选中行排序」(sort-lines);输入完整命令名时其排在首位。
**AC-1.2** 输入 `zzz`(无候选)面板为空且可 Esc 退出;再清空查询恢复原列表。
**AC-1.3** `:` 行号输入行为不变;`@` 符号同样支持模糊。
**AC-1.4** `cargo test -p feather-core` 覆盖评分函数(前缀/词首/子序列/同分排序用例)。

**Helix 对照补充**:Helix(`helix-core/src/fuzzy.rs`)与 FR-1.1~1.4 为同一思路的独立实现:按序子序列匹配、前缀/词首分档、连续命中段加分、同分保持稳定次序;实现时可直接对照其评分细节调权重,无新增依赖。

---

### FE-2 括号配对高亮 + 配对间跳转

**概述**:光标贴着 `()[]{}` 时高亮另一半;命令在配对间跳转。借鉴 Zed matching bracket。

**FR-2.1** `feather-core` 新增 `src/bracket_match.rs`:`pub fn find_matching(bytes: &[u8], pos: usize, pairs: &[(u8, u8)], skip: &[(usize, usize)]) -> Option<usize>`。`pos` 为光标左侧或右侧字符;开括号向右扫描、闭括号向左扫描,同对字符按嵌套计数;返回配对字符字节偏移。
**FR-2.2** v1 为**纯字符扫描**(不跳过字符串/注释);`skip` 参数预留(后续可传高亮层的字符串/注释区间),本期恒传空。
**FR-2.3** 扫描范围为整个文档;文档 >8MB(现有大文件高亮关闭阈值)时不做高亮、命令提示「未找到配对括号」。
**FR-2.4** 高亮:光标左右邻字符为配对符且 `find_matching` 成功时,两个字符各画 `theme.bracket_match_bg` 底色(新主题键,缺省回退 `match_bg`)。
**FR-2.5** 新命令 `edit.matching_bracket`(label「转到配对括号」,accel `Ctrl+Shift+\`,入「编辑」菜单与命令面板):光标移动到配对字符之前,选区清空;无配对时状态栏提示且光标不动。

**改动范围**:`feather-core/src/bracket_match.rs`(新增 ≈80 行)+ `feather-core/src/lib.rs`(导出)+ `feather-app/src/app.rs`(CmdDef 与分发 ≈40 行)+ `feather-app/src/paint.rs`(绘制 ≈30 行)。合计 ≈150 行。

**AC-2.1** 光标在 `(` 右侧时,配对 `)` 加底色;移开光标高亮消失。
**AC-2.2** 嵌套 `((()))` 跳转正确;不成对时命令提示且光标不动。
**AC-2.3** >8MB 文档:无高亮,命令提示;不卡顿。
**AC-2.4** `cargo test -p feather-core` 覆盖 `find_matching`(嵌套、交叉对、EOF/文件头、>8MB 由调用方裁剪的约定)。

**Helix 对照补充**:Helix(`helix-core/src/match_brackets.rs`)同为纯字节扫描 + 同对嵌套计数,与 FR-2.1 设计一致;其「先字符级扫描、字符串/注释跳过留作增强」的分层策略即 FR-2.2 的 `skip` 预留,后续可直接接高亮层的字符串/注释区间。

---

### FE-3 自动闭合括号/引号

**概述**:`kind: code` 且语言配置开启时,输入括号/引号自动补全配对、越过、包裹选区。借鉴 Zed auto-closing pairs。

**FR-3.1** `languages/<id>.json` 新增可选字段 `"auto_close": true`;缺省或 `kind` 非 `code` 时不启用(现状行为)。
**FR-3.2** 配对表:`(`→`)`、`[`→`]`、`{`→`}`、`"`→`"`。
**FR-3.3** 输入左符且**无选区**:插入配对,光标位于两符之间。
**FR-3.4** 输入左符且**有选区**:用配对包裹选区,选区保持选中内部内容。
**FR-3.5** 输入右符且光标下一字符恰为该右符:越过(type-over),不重复插入。
**FR-3.6** 自动插入后光标紧随左符、下一字符为配对右符时按 Backspace:一次删除一对。
**FR-3.7** 以上每步均为单个撤销事务(走现有事务化撤销,`Ctrl+Z` 一步还原)。

**改动范围**:`feather-app/src/app.rs` 字符输入处理分支(≈120 行)+ `feather-syntax/src/language.rs` 配置字段(≈15 行)+ 示例语言配置更新。合计 ≈150 行。

**AC-3.1** 在启用语言(如 `rust.json` 加 `"auto_close": true`)输入 `(` 得 `()` 且光标在中间;输入 `)` 越过。
**AC-3.2** 选中 `foo` 后输入 `(` 得 `(foo)` 且 `foo` 仍被选中。
**AC-3.3** 自动闭合后按一次 Backspace 删除一对,`Ctrl+Z` 一步撤销。
**AC-3.4** `plain`/`markdown` 等未启用语言行为与现状完全一致。

**已知限制**(写入 README「当前限制」):引号不做字符串上下文判断;`regex`/`plain`/`markdown`/`ini`/`log` 不适用。

**Helix 对照补充**:Helix(`helix-core/src/auto_pairs.rs`)的核心要点,即每语言数据驱动配对表、包裹选区、右符越过、退格删对,已被 FR-3.1~3.7 覆盖;其差异仅在配对表完全由语言配置给出而非内置常量,FR-3.1 的 `auto_close` 语言字段即同思路,后续扩展非对称配对只需加字段、不改逻辑。

---

### FE-4 设置 / 主题 / 语言配置热重载

**概述**:配置文件修改后即时生效,无需重启。借鉴 Zed settings live reload;是「配置文件驱动」设计的补完。

**FR-4.1** 监听对象:exe 同级 `settings.jsonc`、`themes\*.json`、`languages\*.json`。
**FR-4.2** 机制:1 秒共享定时器(见全局约束 7)做 mtime + 大小快照比对;文件 mtime 稳定 500ms 后应用(防抖,避免写到一半被读)。
**FR-4.3** 应用顺序:languages → settings → 主题;复用现有启动加载/应用函数,**不引入第二套解析**。
**FR-4.4** 单个文件解析失败:跳过该文件,状态栏提示「配置重载失败:<文件名>」,全部旧配置保留。
**FR-4.5** 自写豁免:设置面板保存 `settings.jsonc` 时记录其 mtime,下次轮询豁免一次,避免重复应用。
**FR-4.6** 只影响配置,不触碰文档缓冲:所有未保存内容、光标、选区不受影响。

**改动范围**:`feather-app/src/main.rs`(WM_TIMER ≈20 行)+ `feather-app/src/app.rs`(轮询与应用 ≈100–160 行)。合计 120–180 行。

**AC-4.1** 修改 `themes\dark.json` 某颜色保存后 ≤1.5s 界面变色,无需重启。
**AC-4.2** 修改 `settings.jsonc` 的 `tab_width` 后新输入缩进即时变化;修改快捷键后按键即时生效。
**AC-4.3** 写入非法 JSON(如截断)→ 旧配置持续生效,状态栏出现失败提示;修复保存后恢复热重载。
**AC-4.4** 配置重载过程中正在编辑的文档内容与撤销历史不变。

---

### FE-5 插件热重载

**概述**:`plugins\` 目录变化后免重启生效,消除 README「当前限制」第一条。对应 Zed 扩展免重启。

**FR-5.1** 1 秒共享定时器轮询 `plugins\`(文件与目录的存在性 + mtime 快照),防抖 800ms。
**FR-5.2** 差异处理:新增插件 → 加载;已有插件文件变更 → 仅卸载并重建**该插件**(独立 Runtime 使单插件可独立重建);插件被删除 → 卸载;未变更插件的 Runtime、事件订阅、状态栏文本段均不动。
**FR-5.3** 复用 `feather-plugin/src/host.rs` 现有 `Request::Reload` 通道,新增按 id 的增量 reload 请求变体。
**FR-5.4** 重建完成后对新实例触发 `start` 事件(与启动加载一致);`plugin-data/<id>.json` storage 保留不丢。
**FR-5.5** 失败路径:清单/语法错误 → 该插件进入「设置 → 插件 → 加载失败」,旧实例卸载;「连续崩溃 3 次自动禁用」机制继续适用。
**FR-5.6** 兜底:「设置 → 插件」新增「重载全部插件」按钮,调用现有全量 reload。

**改动范围**:`feather-plugin/src/host.rs`(增量 reload ≈60–80 行)+ `feather-app/src/app.rs`(轮询与差异集 ≈40 行)+ 设置面板按钮(≈10 行)。合计 80–120 行。

**AC-5.1** 修改 `plugins\sort-lines.js` 保存后 ≤2s 新逻辑生效,期间其他插件状态栏段(如字数统计)不中断。
**AC-5.2** 新放入一个 `.js` → ≤2s 加载并可从命令面板执行;删除 → ≤2s 卸载。
**AC-5.3** 改出语法错误 → 插件出现在「加载失败」,旧实例已卸载;修正保存 → 自动恢复。
**AC-5.4** 插件 `storage` 数据在热重载前后保持。

---

### FE-6 外部文件变更检测

**概述**:文件被外部程序修改后,Feather 能发现并妥善处理,避免覆盖丢失。对应 Zed file-changed-on-disk。`Document.file_mtime` 基础设施已存在(`feather-core/src/document.rs`),本期补上比对与交互。

**FR-6.1** 1 秒共享定时器遍历打开的文档,stat 磁盘 mtime 与 `doc.file_mtime` 比对。
**FR-6.2** 本地**无未保存改动**且磁盘已变:静默重载(走现有文档加载路径,尽量恢复原光标偏移与滚动位置,越界则钳制)。受 `files.auto_reload_unchanged: bool`(默认 `true`)控制;为 `false` 时改为与 FR-6.3 相同的提示流程。
**FR-6.3** 本地**有未保存改动**且磁盘已变:状态栏提示 + 消息框选择「重载 / 保留」——重载=丢弃本地改动从磁盘重读;保留=不做任何动作。
**FR-6.4** 保留后标签页加「外部修改」标记(标签标题后缀),下次磁盘再变或用户保存前持续显示;用户显式保存按现有覆盖逻辑执行。
**FR-6.5** 文件被外部删除:状态栏警告,缓冲保留,不自动关闭标签;此后保存按现有写入路径重建文件。
**FR-6.6** 崩溃备份、会话恢复机制不变。

**改动范围**:`feather-app/src/app.rs`(比对、提示、重载 ≈100–180 行)+ `feather-win/src/fileio.rs`(mtime stat 辅助,如需 ≈20 行)。合计 120–200 行。设置字段 `files.auto_reload_unchanged`(`settings.rs` ≈5 行)。

**AC-6.1** 未改动文档在外部被改:≤2s 内容自动更新,光标/滚动位置大致保持。
**AC-6.2** 已改动的文档在外部被改:出现「重载 / 保留」选择;选保留后内容不变且标签有标记。
**AC-6.3** `files.auto_reload_unchanged: false` 时场景 AC-6.1 也走选择流程。
**AC-6.4** 外部删除文件:状态栏警告,标签保留,可继续编辑并保存重建。
**AC-6.5** 多文档(10+ 标签)同时监控,CPU/内存无可感知变化。

**Helix 对照补充**:Helix 采用「窗口聚焦时核对 mtime」的轻量方案;FR-6.1 的 1 秒轮询已覆盖且更及时,可在窗口激活(WM_ACTIVATE)时立即比对一次作为零成本增强。目录级 watcher(`ReadDirectoryChangesW`,经现有 `windows` crate、无新依赖)仅在需要毫秒级实时时另行立项,本期不做。

---

### FE-7 自动保存(默认关闭)

**概述**:可配置的自动保存,与崩溃快照、原子保存形成保存安全闭环。借鉴 Zed autosave。

**FR-7.1** 新设置键:`editor.autosave: "off" | "after_delay" | "on_focus_loss"`,默认 `"off"`(现状行为)。
**FR-7.2** 新设置键:`editor.autosave_delay_ms`,默认 `1000`。
**FR-7.3** `after_delay`:文档 dirty 且距最后一次编辑 ≥ delay → 自动保存(1 秒共享定时器检查)。
**FR-7.4** `on_focus_loss`:窗口失焦时保存所有 dirty 且有路径的文档。
**FR-7.5** 仅对**有路径**文档生效;从未保存过(无路径)的文档不触发。
**FR-7.6** 走完整保存流程:现有原子保存 + `beforeSave`/`afterSave` 插件事件;`beforeSave` 否决 → 本轮跳过,下次条件满足再试。
**FR-7.7** 与 FE-6 协同:自动保存后 mtime 一致,不会误报外部修改。

**改动范围**:`feather-core/src/settings.rs`(字段 ≈10 行)+ `feather-app/src/app.rs`(触发逻辑 ≈70–110 行)。合计 80–120 行。

**AC-7.1** 默认配置(无 `autosave` 键)行为与现状完全一致。
**AC-7.2** `after_delay` 下编辑后停手约 1s 文件落盘;继续输入则推迟。
**AC-7.3** `on_focus_loss` 下切到其他窗口后 dirty 文档全部落盘。
**AC-7.4** 有插件 `beforeSave` 否决时不落盘、不报错弹窗。
**AC-7.5** 无路径新文档不被自动保存,脏标记保持。

---

### FE-8 选中文本高亮全部匹配

**概述**:非空选区为「词」时,全文同词加浅底色(仅高亮不跳转)。对应 Zed occurrence 高亮的简化版,复用现有查找绘制路径。

**FR-8.1** 触发:选区变化(节流 100ms);条件:选区非空、长度 ≤64 字节、选区首尾字符均为词字符(复用 `feather-core/src/selection.rs::is_word_char`)。
**FR-8.2** 匹配:`search_all`(`use_regex: false`,大小写不敏感)取全部匹配。
**FR-8.3** 渲染:匹配区间画 `theme.occurrence_bg` 底色(新主题键,缺省回退 `match_bg`);当前选区本身保持现有选区色(绘制在其上)。
**FR-8.4** 让位:查找栏激活且有查询词时,本功能暂停渲染;查找关闭或清空后恢复。
**FR-8.5** 上限:文档 >8MB(大文件高亮关闭阈值)时不启用;渲染沿用现有 find 匹配绘制口径。
**FR-8.6** 不改变任何选择/编辑行为,纯渲染叠加。

**改动范围**:`feather-app/src/app.rs`(选区监听 + 调用 `search_all` ≈60–90 行)+ `feather-app/src/paint.rs`(绘制与让位 ≈40–60 行)。合计 100–150 行。

**AC-8.1** 双击选中变量名 → 全文同名加浅底色;点击别处高亮消失。
**AC-8.2** 选中 >64 字符或含非词字符的选区(如带引号)→ 不触发。
**AC-8.3** `Ctrl+F` 输入查询词后,occurrence 底色让位于查找高亮;清空查询后恢复。
**AC-8.4** >8MB 文档不触发。
**AC-8.5** 快速连续改变选区(按住方向键)无明显卡顿(100ms 节流生效)。

**Helix 对照补充**:对应 Helix「选区即搜索(selection is search)」模型的只读简化:Helix 中选区本身参与全部搜索派生行为,FE-8 仅取「全文同词高亮」一层,不做任何搜索词替换/派生,与现有 `Ctrl+F` 查找状态的关系按 FR-8.4 让位规则执行,不产生语义冲突。

**Notepad3 对照补充**:Notepad3 的 Mark Occurrences 支持「光标所在词无需选中」即标记。FE-8 的选中触发条件是 FR-8.1 的 v1 边界;实现时若选区为空,可复用同一 `search_all` 路径取光标下单词(边界同 `is_word_char`)作为查询词,该扩展不改变任何现有行为,作为实现期可选增强,不单独立项。

---

### FE-9 缩进参考线

**概述**:按每行前导缩进画竖直参考线。对应 Zed indent guides。

**FR-9.1** 新设置键:`editor.indent_guides: bool`,默认 `false`(现状行为)。
**FR-9.2** 绘制:对每个可见物理行,计算前导空白宽度 W(空格 = 1 列,Tab = `tab_width` 列),在列 `k × tab_width`(1 ≤ k ≤ ⌊W / tab_width⌋)画 1px 竖线。
**FR-9.3** 颜色:主题新键 `indent_guide`,缺省回退 `dim`。
**FR-9.4** 纯绘制:不参与点击命中、布局、选区计算;word_wrap 开启时按物理行首缩进绘制(换行延续行不画)。
**FR-9.5** 随现有绘制管线在帧内批量画线,无额外每行状态存储。

**改动范围**:`feather-app/src/paint.rs`(≈80–120 行)+ `feather-core/src/settings.rs`(字段 ≈10 行)+ 4 个内置主题 JSON 补键(可选,缺省回退已兜底)。合计 100–130 行。

**AC-9.1** 开启后 Python/Rust/JSON 缩进层级可见;关闭后与现状完全一致。
**AC-9.2** Tab 缩进与空格缩进文档中,参考线均落在 `tab_width` 整数倍列。
**AC-9.3** 大文件(窗口切片)滚动时仅可见区绘制,帧率无可感知下降。
**AC-9.4** 参考线上点击、选择行为与无参考线时完全一致。

---

### FE-10 智能 Home(已并入内核)

**概述**:Home 在「行首第 0 列」与「首个非空白字符」间往返。

> **2026-12-04 变更**:功能已由 `plugins\smart-home.js` 插件**并入内核原生实现**——设置项 `editor.smart_home`(「设置 → 编辑器 → 智能 Home」,默认关闭),开启后直接接管 Home 键行为,不再需要手工绑定快捷键。原插件已删除;历史设计见附录 B。

---

### FE-12 数字递增 / 递减(插件交付)

**概述**:对光标所在数字 +1 / −1,支持负数、前导零宽度保持与 `0x`/`0o`/`0b` 前缀进制。**本功能由独立插件交付,内核零改动**;完整插件需求、清单与参考实现见**附录 C**(归属插件:`increment-number`)。对应 Helix `increment` 思路。

**FR-12.1** 交付物为 `plugins\increment-number.js`(随仓库示例插件发布,可卸载)。
**FR-12.2** 原功能点中的「不与现有快捷键冲突」由插件模型天然实现:不声明 `@keybinding`、不抢占任何按键;用户在「选项 → 设置 → 快捷键」绑定后才生效,卸载/解绑即恢复现状。

**改动范围**:内核 0 行;插件 1 个文件(JS ≈60–80 行)。

---

### FE-13 Markdown 代码围栏嵌入高亮

**概述**:Markdown 代码围栏(``` 语言标记)内的代码按对应语言现有高亮路径渲染,与直接打开该语言文件一致。对应 Helix injections(嵌入语言)思路;现状为围栏内容统一按 `Style::CodeBlock` 绘制(`feather-syntax/src/highlight.rs` 的 `markdown_spans`),本 FE 让已注册语言的围栏内容接入其自身高亮。

**FR-13.1** 触发:围栏开始行的语言标记命中已注册语言(匹配 `languages/*.json` 已有字段 `id`/`extensions`/`aliases`,如 ```rust、```py、```mkd);无标记或未命中时回退现状样式。
**FR-13.2** 复用:围栏内容区间交给该语言现有高亮实现(与直接打开同语言文件同一路径),不引入第二套解析;markdown 自身仍走 `markdown_spans`。
**FR-13.3** 块级隔离:每个围栏块为独立解析单元(参照 Helix injections 的块级注入),块内高亮失效计算不引用块外上下文,块间互不影响;围栏开合判定沿用现状(``` 与 `~~~`)。
**FR-13.4** 性能:沿用窗口切片解析与「大文件高亮关闭阈值」;仅可见窗口内的围栏块参与解析,未命中围栏零额外开销。
**FR-13.5** 无新配置键、无新主题键:块内沿用各语言现有 scope → 样式映射。

**改动范围**:`feather-syntax/src/highlight.rs`(围栏块提取与分发 ≈150–200 行)+ `feather-syntax/src/language.rs`(标记 → 语言映射 ≈40 行)+ `feather-app/src/app.rs` 高亮调用处接线(如需 ≈50–100 行)。合计 ≈300–400 行。

**AC-13.1** `.md` 文件中 ```rust 围栏内按 Rust 高亮,与直接打开 `.rs` 文件一致;围栏外 markdown 样式不变。
**AC-13.2** 无标记 / 未注册标记(```foo)的围栏与现状完全一致。
**AC-13.3** 多个围栏块(不同语言)互不影响;编辑某块内容仅重算该块。
**AC-13.4** >8MB 的 Markdown 文档:不卡顿,阈值行为沿用现状。
**AC-13.5** `cargo test -p feather-syntax` 覆盖标记 → 语言映射(别名/扩展名/未命中)与围栏块区间提取。

---

### FE-15 Ctrl+Tab 最近使用(MRU)文档切换

**概述**:`Ctrl+Tab` / `Ctrl+Shift+Tab` 按最近使用顺序在打开的标签页间循环切换,可配置退化为按标签页顺序循环。对应 Notepad++ 的「切换文档时按最近使用顺序」。

**核实结论**(Notepad++ 借鉴分析时逐项对照过代码,防重复立项):该轮候选中的「启动会话恢复」与「定期快照备份」已由既有机制完整覆盖——`session.json`(v2)恢复标签页列表、活动标签、每页光标(`sel.head`)与滚动位置(`scroll_y`/`wrap_top`/`wrap_off`),未保存与无路径文档内容经 `crash/tabN.txt` 恢复;`crash/` 快照由 1 秒共享定时器驱动、签名去重增量写、单页 50MB 上限,强度不低于 Notepad++ 的 smart backup。两者不立项;本 FE 为该轮分析唯一净新增。

**FR-15.1** 新命令 `file.nextTab`(label「下一文档(最近使用)」,accel `Ctrl+Tab`)与 `file.prevTab`(label「上一文档(最近使用)」,accel `Ctrl+Shift+Tab`);两键位当前均未绑定(全仓库无 `Ctrl+Tab` 绑定),纯增量,不覆盖任何既有键。
**FR-15.2** MRU 状态:内存维护打开标签页的激活顺序(最近激活在前),入口为标签页激活处(点击、关闭后重定向);会话恢复后初始化为已恢复的标签页顺序(活动标签最前)。不落盘、不新增数据文件,随会话机制各管各的。
**FR-15.3** 切换行为:`file.nextTab` 切到 MRU 序列中当前文档之后一项,`file.prevTab` 切到之前一项;每次按下立即完成切换(非预览式);仅一个标签页或无标签页时为空操作。
**FR-15.4** 关闭修正:关闭标签页时从 MRU 移除该项并修正其后索引(MRU 以标签页下标为键,与现有 `tabs: Vec` 下标体系一致)。
**FR-15.5** 新设置键 `editor.ctrl_tab_mru: bool`,默认 `true`;`false` 时两命令退化为按标签页顺序循环(对应 Notepad++ 的顺序切换选项)。
**FR-15.6** MRU 顺序维护以纯结构实现(置顶、按索引移除并修正、按当前项取前/后项),与渲染、窗口解耦,便于单测。

**改动范围**:`feather-app/src/app.rs`(MruList 纯结构 + 两命令 CmdDef 与分发 + 激活/关闭/会话恢复接线 ≈70–90 行)+ `feather-core/src/settings.rs`(字段 ≈5 行)。合计 ≈75–100 行。

**AC-15.1** 依次激活标签 1→2→3 后按 `Ctrl+Tab` 回到 2,再按回到 1;`Ctrl+Shift+Tab` 反向。
**AC-15.2** 关闭任一标签后,切换在余下标签页中无跳过、无越界;连续关闭至仅剩一页时按键为空操作。
**AC-15.3** `editor.ctrl_tab_mru: false` 时退化为标签页顺序循环。
**AC-15.4** 会话恢复后首次切换顺序正确(活动标签的后一页优先)。
**AC-15.5** 既有快捷键(`Ctrl+Shift+.` 命令面板、`Ctrl+W` 关闭标签页等)不受影响;`cargo test -p feather-app` 覆盖 MRU 纯结构(置顶/移除修正/双向循环)。

**Notepad++ 对照补充**:Notepad++ 的 Ctrl+Tab 为按住弹出文档列表浮层、松开提交的两段式交互;FE-15 取其「最近使用序」语义、先做单段立即切换(改动量约一个数量级之差),浮层式交互列入 2.3 非目标,待面板浮层 UI 立项后再叠加。

---

### FE-18 编辑器字号缩放

**概述**:`Ctrl+滚轮` 与 `Ctrl+=`/`Ctrl+-`/`Ctrl+0` 调整编辑器字号,`Ctrl+0` 复位 100%。借鉴 Notepad3 zoom;预览窗口既有 `preview.zoom` 保持不变。

**FR-18.1** 新设置键 `editor.zoom: f32`,默认 `1.0`,范围 `0.5–3.0`,步进 `0.1`;写入 `settings.jsonc`,启动时应用。
**FR-18.2** 输入:`Ctrl+滚轮` 每格 ±0.1;`Ctrl+=` +0.1、`Ctrl+-` −0.1、`Ctrl+0` = 1.0;命令面板新增 `view.zoomIn`/`view.zoomOut`/`view.zoomReset`。滚轮仅当 `GET_KEYSTATE_WPARAM` 含 `MK_CONTROL` 时缩放,否则沿用现有滚动行为(`main.rs` 三处 `WM_MOUSEWHEEL` 处理点均先判 Ctrl)。
**FR-18.3** 应用:有效字号 = 基础字号 × `editor.zoom`;复用现有字号变更后的布局失效与重建路径,行高、gutter 宽度、光标宽度等缓存字段随 `scale` 一并刷新。
**FR-18.4** 状态栏:在现有字数/词数/行数区追加缩放百分比(如 `120%`),插件状态文本段不受影响。
**FR-18.5** 预览窗口 `preview.zoom` 独立,不受 `editor.zoom` 影响;DPI(Per-Monitor V2)缩放与主题不因字号缩放改变。
**FR-18.6** 纯增量:未使用新键位时行为与现状一致。

**改动范围**:`feather-core/src/settings.rs`(字段 ≈5 行)+ `feather-app/src/main.rs`(三处滚轮 Ctrl 判定 + 键位接线 ≈20 行)+ `feather-app/src/app.rs`(命令分发、字号应用、状态栏 ≈40–80 行)+ 状态栏绘制(≈10 行)。合计 ≈80–150 行。

**AC-18.1** `Ctrl+滚轮` 放大/缩小后文本与行号槽同步变化,光标保持可见。
**AC-18.2** `Ctrl+0` 复位 100%;缩放值写入 `settings.jsonc` 并在重启后保持。
**AC-18.3** 无 Ctrl 的滚轮仍按现状滚动;预览窗口内滚轮缩放行为不变。
**AC-18.4** 0.5×/3.0× 边界继续按键不越界,状态栏百分比同步更新。
**AC-18.5** 100% 时 `--bench --json` 启动、首帧、内存与现状无可感知差异。

---

### FE-19 换行 / 编码转换命令

**概述**:Notepad3 将换行与编码转换作为文本编辑器基本功。Feather 已有编码检测、按编码重新打开(`file.reopen*`)与按 `doc.encoding` 保存(`Document::encoded_bytes`);本项只补用户可见的「转换后保存」与换行风格转换。

**FR-19.1** 换行转换命令 `edit.eolLf`/`edit.eolCrlf`/`edit.eolCr`:把缓冲区全文现有换行(混合 `\r\n`、`\r`、`\n` 一律归一)改写为目标风格,设置 `doc.eol`,并走一次 `Document::edit`(整文替换,单撤销事务,与格式化保存路径同一模式);转换后光标按原「行号 + 行内偏移」重定位,越界钳制。
**FR-19.2** 编码转换命令 `file.convertUtf8`/`file.convertGbk`/`file.convertUtf16`(label「转码为 UTF-8 / GBK/ANSI / UTF-16 LE 并保存」):设置 `doc.encoding` 为目标后立即走 `save_active(false)`;无路径时沿用 Save As 对话框;保存成功后状态栏编码显示更新。
**FR-19.3** GBK 不可表示字符:`encode` 增加「是否发生替换」返回(GBK 编码失败标志),命令据此拒绝写出并提示「存在无法用 GBK 表示的字符」;磁盘文件与 `doc.encoding` 均不变。
**FR-19.4** 换行转换只置 dirty,不自动保存;编码转换按 FR-19.2 立即保存(与 Notepad3「转换并保存」语义一致)。
**FR-19.5** 纯增量:现有 `file.reopen*`(以编码重新打开,从磁盘重读)语义完全不变。

**改动范围**:`feather-core/src/encoding.rs`(GBK 编码失败标志返回 ≈5–10 行)+ `feather-app/src/app.rs`(6 条 CmdDef 与分发、光标重定位 ≈50–80 行)。合计 ≈60–100 行。

**AC-19.1** 混合换行文件执行「转换为 CRLF」后全文统一 CRLF,dirty 置位,`Ctrl+Z` 一步还原。
**AC-19.2** GBK 文件执行「转码为 UTF-8 并保存」后磁盘字节为 UTF-8,状态栏编码更新,重新打开识别为 UTF-8。
**AC-19.3** 含 emoji 的文档执行「转码为 GBK 并保存」:提示失败,磁盘文件字节与 `doc.encoding` 均不变。
**AC-19.4** 换行转换后光标行号保持;撤销/重做一致。
**AC-19.5** 既有「以 UTF-8/GBK/UTF-16 打开」命令行为与现状完全一致。

---

### FE-20 替代系统记事本(文档交付)

**概述**:Notepad3 的定位精髓是通过 IFEO(`Image File Execution Options`)注册表接管系统记事本。Feather 受全局约束「注册表只读」限制,不做内核功能;交付操作文档与可选 `.reg` 示例,由用户显式执行、显式撤销。

**FR-20.1** 交付物 `docs/notepad-replacement.md`:说明原理、注册表片段、备份与撤销步骤、风险提示(系统更新可能重置、部分系统版本或 UWP 记事本环境不适用)。
**FR-20.2** 文档内含可直接编辑的 `.reg` 示例(安装路径为占位符),不随安装器自动执行;Feather 运行时不读写该注册表位置,维持只读约束。
**FR-20.3** README「文件关联」一节增加一行指向该文档;设置 → 文件关联页增加「替代系统记事本(查看说明)」链接,仅打开文档,无任何注册表自动写入。
**FR-20.4** 内核与运行时零改动;设置页链接如需新增,计入 10 行以内。

**改动范围**:文档 1 篇(`docs/notepad-replacement.md`)+ `README.md` 一行 + 设置页链接(可选 ≈5–10 行)。内核 0 行。

**AC-20.1** 按文档步骤执行后,双击 `.txt` 由 Feather 打开;按撤销步骤后恢复系统记事本。
**AC-20.2** Feather 安装、启动、卸载过程不写该注册表键(仅文档说明,用户手动执行)。
**AC-20.3** README 与设置页均可找到该文档入口。

---

### FE-21 非活动窗口变暗

**概述**:窗口失去激活时整体降低不透明度,回到前台恢复。借鉴 Notepad3 的非活动窗口变暗。

**FR-21.1** 新设置键 `editor.dim_inactive: bool`,默认 `false`(现状行为)。
**FR-21.2** 实现:启用时给主窗口加 `WS_EX_LAYERED`;`WM_ACTIVATE`(`WA_INACTIVE`)时 `SetLayeredWindowAttributes(hwnd, 0, 230, LWA_ALPHA)`(≈90%),激活时恢复 `255`。
**FR-21.3** 自身对话框豁免:失活后若 `GetForegroundWindow()` 属于本进程(经 `GetWindowThreadProcessId` 比对),不变暗;避免打开设置/查找等自身窗口时主窗口变暗。
**FR-21.4** 失败静默:环境不支持分层窗口时不做任何事,不影响其他功能。
**FR-21.5** 仅作用于主窗口;预览窗口与插件面板不受影响。
**FR-21.6** 纯增量:默认关闭时不添加 `WS_EX_LAYERED`,窗口样式与现状完全一致;运行中关闭开关立即恢复不透明并移除样式。

**改动范围**:`feather-core/src/settings.rs`(字段 ≈5 行)+ `feather-app/src/main.rs`(`WM_ACTIVATE` 处理与样式切换 ≈30–45 行)+ 设置面板开关(≈10 行)。合计 ≈40–60 行。

**AC-21.1** 默认(`dim_inactive` 缺省)窗口外观与现状完全一致。
**AC-21.2** 启用后切到其他应用 Feather 变暗,切回恢复 100% 不透明。
**AC-21.3** 打开 Feather 自身的设置或查找窗口时主窗口不变暗。
**AC-21.4** 关闭开关后立即恢复不透明,样式不再改变。
**AC-21.5** `--bench` 无窗口交互路径不受影响。

---

## 5. 配置与数据变更汇总

### 5.1 `settings.jsonc` 新增键(全部可选,缺省 = 现状)

| 键 | 类型 | 默认 | 归属 |
|-|-|-|-|
| `editor.autosave` | `"off" \| "after_delay" \| "on_focus_loss"` | `"off"` | FE-7 |
| `editor.autosave_delay_ms` | number | `1000` | FE-7 |
| `editor.indent_guides` | bool | `false` | FE-9 |
| `files.auto_reload_unchanged` | bool | `true` | FE-6 |
| `editor.ctrl_tab_mru` | bool | `true` | FE-15 |
| `editor.zoom` | f32(0.5–3.0) | `1.0` | FE-18 |
| `editor.dim_inactive` | bool | `false` | FE-21 |

### 5.2 `languages/<id>.json` 新增键

| 键 | 类型 | 默认 | 归属 |
|-|-|-|-|
| `auto_close` | bool | 缺省 = 不启用 | FE-3 |

### 5.3 主题 JSON 新增键(缺省回退,旧主题文件无需更新)

| 键 | 回退 | 归属 |
|-|-|-|
| `bracket_match_bg` | `match_bg` | FE-2 |
| `occurrence_bg` | `match_bg` | FE-8 |
| `indent_guide` | `dim` | FE-9 |

### 5.4 新增命令(CmdDef)

| key | label | accel | 归属 |
|-|-|-|-|
| `edit.matching_bracket` | 转到配对括号 | `Ctrl+Shift+\` | FE-2 |
| `file.nextTab` | 下一文档(最近使用) | `Ctrl+Tab` | FE-15 |
| `file.prevTab` | 上一文档(最近使用) | `Ctrl+Shift+Tab` | FE-15 |
| `view.zoomIn` | 放大 | `Ctrl+=` | FE-18 |
| `view.zoomOut` | 缩小 | `Ctrl+-` | FE-18 |
| `view.zoomReset` | 重置缩放 | `Ctrl+0` | FE-18 |
| `edit.eolLf` | 转换为 LF | — | FE-19 |
| `edit.eolCrlf` | 转换为 CRLF | — | FE-19 |
| `edit.eolCr` | 转换为 CR | — | FE-19 |
| `file.convertUtf8` | 转码为 UTF-8 并保存 | — | FE-19 |
| `file.convertGbk` | 转码为 GBK/ANSI 并保存 | — | FE-19 |
| `file.convertUtf16` | 转码为 UTF-16 LE 并保存 | — | FE-19 |

### 5.5 兼容性规则

- 旧 `settings.jsonc`(无新键)与旧主题 JSON(无新键)解析、行为均不变;首次运行自动生成的默认文件追加新键并写默认值。
- 插件 API 保持 1.2;现有 7 个示例插件不受任何影响。
- 31 个文件关联、崩溃备份、会话恢复、`--bench --json` 等既有机制不改语义。
- `Ctrl+Tab`/`Ctrl+Shift+Tab` 当前未绑定任何功能,新增默认键位为纯增量;不满足时可用 `editor.ctrl_tab_mru: false` 退化为标签页顺序循环,或在快捷键设置中解绑。
- 新键位 `Ctrl+=`/`Ctrl+-`/`Ctrl+0` 与 `Ctrl+滚轮` 当前全仓库均未绑定任何功能,新增默认键位为纯增量;`Ctrl+滚轮` 与预览窗口既有 `preview.zoom` 互不影响。

---

## 6. 里程碑与交付顺序

| 里程碑 | 内容 | 目标 |
|-|-|-|
| M1 热重载专项 | FE-5、FE-4 | 砍掉 README「当前限制」的「插件重启后加载」与配置需重启两条 |
| M2 保存安全专项 | FE-6、FE-7(合并开发,共享定时器与 dirty 判定) | 外部修改不丢、防丢闭环 |
| M3 编辑体验 | FE-1、FE-2、FE-8、FE-9、FE-12(插件)、FE-15、FE-18、FE-19 | 编辑/阅读基础体验补齐 |
| M4 收尾 | FE-3、FE-13、FE-10(插件)、FE-21、FE-20(文档) | 输入便利、渲染增强、系统集成 |

---

## 7. 测试与验收总则

1. **单元测试**(`cargo test -p feather-core`,任意平台):`bracket_match`(FE-2)、`fuzzy` 评分(FE-1)、autosave 触发判定(FE-7)、缩进列计算(FE-9)、围栏标记 → 语言映射与围栏块区间提取(FE-13)、换行归一与光标重定位(FE-19);`cargo test -p feather-plugin` 覆盖增量 reload 差异集(FE-5);`cargo test -p feather-app` 覆盖 MRU 纯结构(置顶/移除修正/双向循环,FE-15)。
2. **手动验收**:逐条执行各 FE 的 AC;重点覆盖 AC-4.3(坏 JSON)、AC-6.2~6.4(外部修改三场景)、AC-5.3(错误插件)、AC-18.1(`Ctrl+滚轮`)、AC-19.2~19.3(编码往返与 GBK 不可表示)。
3. **性能回归**:每个里程碑跑 `feather.exe --bench --json`,对比启动、首帧、内存基线;确认 1 秒定时器空闲开销不影响帧预算,缩放路径不劣化首帧预算。
4. **兼容回归**:用不含新键的旧 `settings.jsonc`、旧主题 JSON 启动,确认全部现状行为不变;设置面板各原有开关不受影响。
5. **插件校验**:FE-10、FE-12 插件通过 `python tools/verify_plugins.py`。

---

# 附录 B · 插件实现需求(独立开发,与主文档分列)

> **2026-12-04 备注**:B.1 的 `smart-home` 插件已并入内核(设置项 `editor.smart_home`),本附录仅保留作为历史设计记录;插件文件已从仓库删除。

经 2.2 判定,**FE-10 可完全由现有插件 API v1.2 交付**,作为独立插件开发如下;FE-12 同为插件交付,见**附录 C**;其余功能所需的输入拦截、渲染、定时器、文件系统访问均为插件 API 不具备的能力,归属内核。

## B.1 插件 `smart-home`

| 项 | 内容 |
|-|-|
| 插件名 / 文件 | **smart-home**(`plugins\smart-home.js`,单文件,随仓库示例插件发布,可在「设置 → 插件」卸载) |
| 对应原功能 | **FE-10 智能 Home**(主文档第 4 节) |
| 归属插件 | smart-home(独立插件,不与其他功能共用) |
| 技术要求 | 仅使用插件 API v1.2 现有能力:`commands.register`、`editor.getCursor/getLine`(`editor.read`)、`editor.setSelection`(`editor.write`)、`pos`/`lineOf`;不新增宿主 API |

### 清单头

```javascript
// ==FeatherPlugin==
// @id          smart-home
// @name        智能 Home
// @version     1.0.0
// @api         1.2
// @grant       editor.read editor.write
// @menu        main
// @order       100
// ==/FeatherPlugin==
```

**注意**:**不声明 `@keybinding`**。默认不抢占任何按键;用户启用方式 = 在「选项 → 设置 → 快捷键」把 `Home` 绑定为 `plugin:smart-home:smart-home`。不绑定即内置 Home 行为完全不变(满足 FE-10「设置可关」)。

### 功能需求

- **FR-B1.1** 注册命令 `smart-home`,命令面板显示为「插件: 智能 Home / smart-home」。
- **FR-B1.2** 命令执行逻辑:
  1. `cursor = editor.getCursor()`(字节偏移);`ln = lineOf(cursor)`;`lineStart = pos(ln, 0)`。
  2. 读 `editor.getLine(ln)`,统计前导空白字符数 `col`(仅 ASCII 空格与 Tab;ASCII 空白字节数 = 字符数,与偏移单位一致)。
  3. 目标偏移:
     - 该行为空白行(去空白后为空)→ `lineStart`(行首);
     - `cursor === lineStart + col`(已在首个非空白位)→ `lineStart`(第 0 列);
     - 否则 → `lineStart + col`(首个非空白位)。
  4. `editor.setSelection(target, target)`。
- **FR-B1.3** 幂等往返:连续按 Home 在「第 0 列 ↔ 首个非空白」之间交替;对无缩进行,目标恒为行首(等效内置行为)。

### 参考实现

```javascript
commands.register("smart-home", function () {
  const cursor = editor.getCursor();      // 字节偏移
  const ln = lineOf(cursor);
  const lineStart = pos(ln, 0);
  const line = editor.getLine(ln);
  let col = 0;
  while (col < line.length && (line[col] === " " || line[col] === "\t")) col++;
  const blank = line.trim().length === 0;
  const target = (blank || cursor === lineStart + col) ? lineStart : lineStart + col;
  return editor.setSelection(target, target);
});
```

### 边界与异常

- 空文档 / 空行:目标为 0 或行首,`setSelection` 合法。
- 光标在行尾、行中间:按 FR-B1.2 规则计算,不依赖光标列。
- CRLF 文档:行定位经 `pos`/`lineOf` 完成,`\r` 位于上一行尾部,不影响前导空白统计。
- 命令超时(默认 5s)与 32MB 内存上限由宿主保障,无需插件处理。

### 验收标准

- **AC-B1.1** 含缩进行:Home → 首个非空白;再按 → 第 0 列;再按 → 首个非空白(往返)。
- **AC-B1.2** 无缩进行:Home 光标到行首。
- **AC-B1.3** 纯空白行(Tab/空格):Home → 行首。
- **AC-B1.4** 未在快捷键设置绑定 `Home` 时,`Home` 保持内置行为;卸载插件后亦然。
- **AC-B1.5** `python tools/verify_plugins.py` 校验通过;热重载(FE-5 落地后)修改本插件保存 ≤2s 生效。

---

# 附录 C · 插件实现需求(FE-12,独立开发,与主文档分列)

经 2.2 判定,FE-12(数字递增/递减)同样可完全由现有插件 API v1.2 交付:`editor.read`(getCursor/getLine)+ `editor.write`(replaceRange/setSelection)覆盖「读 → 变换 → 写回」全部所需能力,sort-lines 示例插件已验证同模式;FE-13 所需的语法解析为插件 API 不具备的能力,归属内核。

## C.1 插件 `increment-number`

| 项 | 内容 |
|-|-|
| 插件名 / 文件 | **increment-number**(`plugins\increment-number.js`,单文件,随仓库示例插件发布,可在「设置 → 插件」卸载) |
| 对应原功能 | **FE-12 数字递增 / 递减**(主文档第 4 节) |
| 归属插件 | increment-number(独立插件,不与其他功能共用) |
| 技术要求 | 仅使用插件 API v1.2 现有能力:`commands.register`、`editor.getCursor/getLine`(`editor.read`)、`editor.replaceRange/setSelection`(`editor.write`)、`status.set`(`ui.status`);不新增宿主 API |

### 清单头

```javascript
// ==FeatherPlugin==
// @id          increment-number
// @name        数字递增
// @version     1.0.0
// @api         1.2
// @grant       editor.read editor.write ui.status
// @menu        main
// @order       101
// ==/FeatherPlugin==
```

**注意**:**不声明 `@keybinding`**。默认不抢占任何按键;启用方式 = 在「选项 → 设置 → 快捷键」分别绑定 `plugin:increment-number:increment` 与 `plugin:increment-number:decrement`(默认键表未占用 `Ctrl+Alt+A` / `Ctrl+Alt+X`,可作参考,冲突时改绑)。

### 功能需求

- **FR-C1.1** 注册两条命令:`increment`(数字 +1)与 `decrement`(数字 −1),命令面板显示为「插件: 数字递增 / increment」等。
- **FR-C1.2** 定位(仅光标所在行内):命中光标处的连续数字串,光标在数字上,或紧贴数字串右端(前一字符为数字)时命中;行内更远处的数字不命中。前缀 `0x`/`0o`/`0b`(且其前无字母数字)时按对应进制整体识别,并从数字起点向后扩展该进制合法字符;紧贴数字左侧的 `-`(其前非字母数字)视为负号。
- **FR-C1.3** 运算:按进制解析为整数(JS 安全整数范围内)+1/−1;解析失败或超出安全整数范围 → 原文不动,`status.set` 提示。
- **FR-C1.4** 输出:无前缀按十进制输出,带前导零的输入保持原宽度(`009`+1 → `010`);带前缀时保持原前缀与原十六进制字母大小写风格,结果按原数字宽度补零(`0x0f`+1 → `0x10`)。
- **FR-C1.5** 写回:`replaceRange` 一次调用完成(单个撤销事务),随后 `setSelection` 选中更新后的数字;无命中时不产生任何编辑与撤销记录。
- **FR-C1.6** 幂等:无数字行执行 → 状态栏提示「未找到数字」,文本不变。

### 参考实现

```javascript
// 行内「JS 下标 → UTF-8 字节偏移」映射(getCursor 偏移单位为字节;数字与前缀均为
// ASCII,但行首可能含多字节字符,须按字节宽换算)
function byteMap(line) {
  const starts = [];
  let b = 0;
  for (let i = 0; i < line.length; i++) {
    starts[i] = b;
    const c = line.charCodeAt(i);
    b += c >= 0xdc00 ? 0 : c >= 0xd800 ? 4 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  }
  starts[line.length] = b;
  return starts;
}

function findNumber(line, cj) {
  const isD = (ch) => ch >= "0" && ch <= "9";
  let s = cj, e = cj;
  if (isD(line[s])) {                        // 光标在数字上(含紧贴其左端)
    while (s > 0 && isD(line[s - 1])) s--;
    while (e < line.length && isD(line[e])) e++;
  } else if (s > 0 && isD(line[s - 1])) {    // 光标紧贴数字串右端
    e = s;
    while (s > 0 && isD(line[s - 1])) s--;
  } else {
    return null;
  }
  const bases = { x: 16, X: 16, o: 8, O: 8, b: 2, B: 2 };
  let base = 10, prefix = "";
  if (s >= 2 && bases[line[s - 1]] && line[s - 2] === "0"
      && !/[0-9a-zA-Z]/.test(line[s - 3] || " ")) {
    base = bases[line[s - 1]];
    prefix = line[s - 2] + line[s - 1];
    s -= 2;
    const valid = base === 16 ? /[0-9a-fA-F]/ : base === 8 ? /[0-7]/ : /[01]/;
    while (e < line.length && valid.test(line[e])) e++;
  }
  let neg = false;
  if (s > 0 && line[s - 1] === "-"
      && !/[0-9a-zA-Z]/.test(line[s - 2] || " ")) { neg = true; s--; }
  return { s, e, base, prefix, neg };
}

function bump(delta) {
  const cursor = editor.getCursor();         // 字节偏移
  const ln = lineOf(cursor);
  const lineStart = pos(ln, 0);
  const line = editor.getLine(ln);
  const starts = byteMap(line);
  const rel = cursor - lineStart;
  if (rel < 0 || rel > starts[line.length]) return false;
  let lo = 0, hi = line.length;              // 字节偏移 → JS 下标(二分)
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (starts[mid] < rel) lo = mid + 1; else hi = mid;
  }
  const m = findNumber(line, lo);
  if (!m) { status.set("increment-number", "未找到数字"); return false; }
  const digits = line.slice(m.s, m.e);
  const v = parseInt((m.neg ? "-" : "") + digits, m.base);
  const next = v + delta;
  if (!isFinite(v) || Math.abs(next) > Number.MAX_SAFE_INTEGER) {
    status.set("increment-number", "数字溢出,保持不变");
    return false;
  }
  const upper = m.base !== 10 && digits.toUpperCase() === digits && /[A-F]/.test(digits);
  let body = Math.abs(next).toString(m.base);
  if (upper) body = body.toUpperCase();
  body = body.padStart(digits.length, "0");  // 前导零保持宽度
  const text = (next < 0 ? "-" : "") + m.prefix + body;
  const from = lineStart + starts[m.s];
  const to = lineStart + starts[m.e];
  editor.replaceRange(from, to, text);
  editor.setSelection(from, from + text.length);
  return true;
}

commands.register("increment", function () { return bump(1); });
commands.register("decrement", function () { return bump(-1); });
```

### 边界与异常

- 空文档 / 无数字行:`status.set` 提示,不产生编辑,撤销历史不变。
- 多字节字符:参考实现按 UTF-8 字节宽建立「JS 下标 ↔ 字节偏移」映射,与 `getCursor` 的字节偏移一致;数字、前缀、负号均为 ASCII。
- 负号判定:仅当紧贴数字且其前一字符非字母/数字(`a-1` 中的 `1` 按正十进制处理)。
- CRLF:行定位经 `lineOf`/`pos` 完成,`\r` 位于上一行尾部,不影响行内扫描。
- 命令超时(默认 5s)与 32MB 内存上限由宿主保障,无需插件处理。

### 验收标准

- **AC-C1.1** 光标在 `123` 任一位:递增 → `124`,递减 → `122`;更新后的数字被选中。
- **AC-C1.2** `009` +1 → `010`(宽度保持);`-5` 递减 → `-6`。
- **AC-C1.3** `0xff` +1 → `0x100`;`0b101` +1 → `0b110`;`017` +1 → `018`(无前缀按十进制,不做八进制误判);`a-1` 中光标在 `1` 时递增 → `a-2`。
- **AC-C1.4** 无数字行:状态栏提示,文本与撤销历史不变。
- **AC-C1.5** 未绑定快捷键时行为与现状完全一致;卸载插件后亦然。
- **AC-C1.6** `python tools/verify_plugins.py` 校验通过;热重载(FE-5 落地后)修改本插件保存 ≤2s 生效。
