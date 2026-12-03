// ==FeatherPlugin==
// @id          duplicate-line
// @name        复制当前行
// @version     1.1.0
// @match       *
// @grant       editor.read editor.write ui.notify
// @keybinding  Ctrl+Alt+D
// @order       110
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）；pos/lineOf 已按字节换算。
// 复制内容固定插到行尾：光标在行中/行首时插入会截断原文、复制出错位文本。
commands.register("duplicate-line", function () {
  const cursor = editor.getCursor();
  const ln = lineOf(cursor);
  const line = editor.getLine(ln);
  const at = pos(ln, line.length); // 行尾字节偏移
  editor.replaceRange(at, at, editor.eol() + line).then(function () {
    ui.notify("已复制第 " + (ln + 1) + " 行", "info");
  });
});
