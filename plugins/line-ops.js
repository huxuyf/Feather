// ==FeatherPlugin==
// @id          line-ops
// @name        行操作
// @version     1.0.0
// @api         1.2
// @match       *
// @grant       editor.read editor.write ui.notify
// @keybinding  sort-lines=Ctrl+Alt+S
// @keybinding  join-lines=Ctrl+J
// @keybinding  duplicate-line=Ctrl+D
// @keybinding  move-line-up=Alt+Up
// @keybinding  move-line-down=Alt+Down
// @order       100
// ==/FeatherPlugin==

// 行级操作集合（原「编辑 → 行操作」内置命令 + 原 sort-lines / duplicate-line 插件）。
// 偏移单位为 UTF-8 字节（docs/plugin-api.md），行内容一律通过 getLine 读取，
// 避免把字节偏移误当成 JS 字符串下标。

function charBytes(c) {
  return c >= 0xdc00 ? 0 : c >= 0xd800 ? 4 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
}

function utf8Len(s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) n += charBytes(s.charCodeAt(i));
  return n;
}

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
  editor.setSelection(start, start + utf8Len(text));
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

// 单行选区与下一行合并；多行选区合并为一行。连接处折叠为一个空格。
commands.register("join-lines", function () {
  const ctx = context();
  let span = lineSpan(ctx.sel);
  let first = span[0];
  let last = span[1];
  if (last === first) {
    if (first + 1 >= ctx.lines.length) return;
    last = first + 1;
  }
  const texts = ctx.lines.slice(first, last + 1);
  const head = texts[0].replace(/\s+$/, "");
  let joined = head;
  for (let i = 1; i < texts.length; i++) {
    const t = texts[i].trim();
    if (!t) continue;
    if (joined.length > 0) joined += " ";
    joined += t;
  }
  const start = pos(first, 0);
  const end = pos(last, ctx.lines[last].length);
  editor.replaceRange(start, end, joined);
  let caret = start + utf8Len(head);
  if (utf8Len(joined) > caret - start) caret += 1;
  editor.setSelection(caret, caret);
}, "合并行");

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

// 复制当前行/选中行到下方，光标与选区随副本下移。
commands.register("duplicate-line", function () {
  const ctx = context();
  const span = lineSpan(ctx.sel);
  const first = span[0];
  const last = span[1];
  const block = ctx.lines.slice(first, last + 1).join(ctx.eol);
  const hasTrailing = last + 1 < ctx.lines.length;
  const inserted = hasTrailing ? block + ctx.eol : ctx.eol + block;
  const at = lineEndOffset(ctx.lines, last);
  editor.replaceRange(at, at, inserted);
  const shift = utf8Len(inserted);
  editor.setSelection(ctx.sel.start + shift, ctx.sel.end + shift);
  const rows = first === last ? (first + 1) : (first + 1) + "-" + (last + 1);
  ui.notify("已复制第 " + rows + " 行", "info");
}, "复制当前行");

// 删除当前行/选中行；删到文档最后一行时连同其前面的换行符一起移除。
commands.register("delete-line", function () {
  const ctx = context();
  const span = lineSpan(ctx.sel);
  const first = span[0];
  const last = span[1];
  const contentEnd = pos(last, ctx.lines[last].length);
  let start = pos(first, 0);
  const end = lineEndOffset(ctx.lines, last);
  if (last + 1 >= ctx.lines.length && end === contentEnd && start > 0) {
    start = pos(first - 1, ctx.lines[first - 1].length);
  }
  editor.replaceRange(start, end, "");
  editor.setSelection(start, start);
}, "删除当前行");

function moveLines(up) {
  const ctx = context();
  const span = lineSpan(ctx.sel);
  const first = span[0];
  const last = span[1];
  const eolLen = utf8Len(ctx.eol);
  if (up) {
    if (first === 0) return;
    const prev = first - 1;
    const out = ctx.lines.slice(first, last + 1);
    out.push(ctx.lines[prev]);
    replaceBlock(ctx, prev, last, out);
    const shift = utf8Len(ctx.lines[prev]) + eolLen;
    editor.setSelection(
      Math.max(0, ctx.sel.start - shift),
      Math.max(0, ctx.sel.end - shift)
    );
  } else {
    if (last + 1 >= ctx.lines.length) return;
    const next = last + 1;
    const out = [ctx.lines[next]];
    for (let i = first; i <= last; i++) out.push(ctx.lines[i]);
    replaceBlock(ctx, first, next, out);
    const shift = utf8Len(ctx.lines[next]) + eolLen;
    editor.setSelection(ctx.sel.start + shift, ctx.sel.end + shift);
  }
}

commands.register("move-line-up", function () { moveLines(true); }, "上移当前行");
commands.register("move-line-down", function () { moveLines(false); }, "下移当前行");
