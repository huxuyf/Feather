// ==FeatherPlugin==
// @id          sort-lines
// @name        选中行排序
// @version     1.1.0
// @match       *
// @grant       editor.read editor.write ui.notify
// @keybinding  Ctrl+Alt+S
// @order       100
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：getSelection 返回字节偏移，
// 而 JS 字符串的 slice/length 按 UTF-16 码元计，须先换算再切片。
function charBytes(c) {
  return c >= 0xdc00 ? 0 : c >= 0xd800 ? 4 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
}
function byteIndex(s, byte) {
  let b = 0, i = 0;
  while (i < s.length && b < byte) { b += charBytes(s.charCodeAt(i)); i++; }
  return i;
}

commands.register("sort-lines", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) {
    ui.notify("请先选中多行", "warn");
    return;
  }
  const all = editor.getText();
  const text = all.slice(byteIndex(all, sel.start), byteIndex(all, sel.end));
  const eol = editor.eol();
  // 选区以换行结尾时 split 会多出一个空串，排序后空行会跑到最前；
  // 先去掉这一段，排序后补回结尾换行。
  const endsWithEol = /(\r\n|\n|\r)$/.test(text);
  const rows = text.split(/\r\n|\n|\r/);
  if (endsWithEol) rows.pop();
  rows.sort(function (a, b) { return a.localeCompare(b); });
  const sorted = rows.join(eol) + (endsWithEol ? eol : "");
  editor.replaceRange(sel.start, sel.end, sorted).then(function () {
    ui.notify("已排序 " + rows.length + " 行", "info");
  });
});
