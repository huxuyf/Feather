// ==FeatherPlugin==
// @id          line-ops
// @name        行操作
// @version     2.0.0
// @api         1.2
// @match       *
// @grant       editor.read editor.write ui.notify
// @keybinding  sort-lines=Ctrl+Alt+S
// @order       100
// ==/FeatherPlugin==

// 选中行块的批量变换：排序 / 按数字排序 / 反转行序 / 去重 / 删空行。
// 按键驱动的行级原语（复制当前行到下一行 Ctrl+D、删除当前行 Ctrl+K、上移/下移当前行
// Alt+↑↓、合并行 Ctrl+J、插入空行↓ Ctrl+Enter / 插入空行↑ Ctrl+Shift+Enter、
// 选择当前行 Ctrl+L）已迁回内核「编辑 → 行操作」，插件不再注册这些命令。
// 偏移单位为 UTF-8 字节（docs/plugin-api.md），行内容一律通过 getLine 读取，
// 避免把字节偏移误当成 JS 字符串下标。

// UTF-8 字节长度：权威实现在宿主（feather.byteLength，API 1.3）；
// 旧宿主没有该成员时按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteLength = (feather && feather.byteLength) || function (s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点
    // 「（）、，」等）仍是 3 字节，一并记 0 会让行块选区端点偏左。
    n += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  }
  return n;
};

function context() {
  let sel = editor.getSelection();
  if (!sel) {
    // 没有选区信息时退回光标位置（按当前行操作）。
    const cursor = editor.getCursor();
    sel = { start: cursor, end: cursor, empty: true };
  }
  const eol = editor.eol();
  const lines = [];
  const count = editor.lineCount();
  for (let i = 0; i < count; i++) lines.push(editor.getLine(i));
  return { sel: sel, eol: eol, lines: lines };
}

// 与内核 selected_line_span 一致：空选区取当前行；选区终点正好落在下一行
// 行首时，该行不计入。
function lineSpan(sel) {
  const first = lineOf(sel.start);
  let last = lineOf(sel.end);
  if (sel.end > sel.start && last > first && sel.end === pos(last, 0)) last--;
  return [first, last];
}

// 行块结束偏移：包含该行末尾的换行符（若存在）。
function lineEndOffset(lines, last) {
  return last + 1 < lines.length ? pos(last + 1, 0) : pos(last, lines[last].length);
}

// 用 out 替换 [first, last] 行块，并把选区设为新行块。
function replaceBlock(ctx, first, last, out) {
  const start = pos(first, 0);
  const end = lineEndOffset(ctx.lines, last);
  const trailing = last + 1 < ctx.lines.length ? ctx.eol : "";
  const text = out.join(ctx.eol) + trailing;
  editor.replaceRange(start, end, text);
  editor.setSelection(start, start + byteLength(text));
}

function firstNumber(line) {
  let i = 0;
  while (i < line.length && !/[0-9]/.test(line[i])) i++;
  if (i >= line.length) return null;
  let s = i;
  if (i > 0 && (line[i - 1] === "-" || line[i - 1] === "+")) s = i - 1;
  let e = i + 1;
  let dot = false;
  for (; e < line.length; e++) {
    const ch = line[e];
    if (/[0-9]/.test(ch)) continue;
    if (ch === "." && !dot && /[0-9]/.test(line[e + 1] || "")) { dot = true; continue; }
    break;
  }
  const n = parseFloat(line.slice(s, e));
  return isFinite(n) ? n : null;
}

function transformLines(pick, notifyText) {
  const ctx = context();
  const span = lineSpan(ctx.sel);
  const out = pick(ctx.lines.slice(span[0], span[1] + 1), ctx);
  replaceBlock(ctx, span[0], span[1], out);
  if (notifyText) ui.notify(notifyText(out.length), "info");
}

commands.register("sort-lines", function () {
  transformLines(function (rows) {
    return rows.sort(function (a, b) { return a.localeCompare(b); });
  }, function (n) { return "已排序 " + n + " 行"; });
}, "排序选中行");

commands.register("sort-numeric", function () {
  transformLines(function (rows) {
    return rows.sort(function (a, b) {
      const x = firstNumber(a);
      const y = firstNumber(b);
      if (x === null && y === null) return 0;
      if (x === null) return 1;
      if (y === null) return -1;
      return x - y;
    });
  }, function (n) { return "已按数字排序 " + n + " 行"; });
}, "按数字排序");

commands.register("reverse-lines", function () {
  transformLines(function (rows) { return rows.reverse(); });
}, "反转行序");

commands.register("unique-lines", function () {
  transformLines(function (rows) {
    const seen = {};
    return rows.filter(function (line) {
      if (Object.prototype.hasOwnProperty.call(seen, line)) return false;
      seen[line] = true;
      return true;
    });
  });
}, "去除重复行");

commands.register("delete-blank-lines", function () {
  transformLines(function (rows) {
    return rows.filter(function (line) { return line.trim() !== ""; });
  });
}, "删除空行");
