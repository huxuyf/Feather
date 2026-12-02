// ==FeatherPlugin==
// @id          smart-home
// @name        智能 Home
// @version     1.0.0
// @api         1.2
// @match       *
// @grant       editor.read editor.write
// @menu        main
// @order       100
// ==/FeatherPlugin==

// 不声明 @keybinding：默认不抢占 Home；用户可在「设置 → 快捷键」
// 将 Home 绑定为 plugin:smart-home:smart-home。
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
