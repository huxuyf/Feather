// ==FeatherPlugin==
// @id          duplicate-line
// @name        复制当前行
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.read editor.write ui.notify
// @keybinding  Ctrl+Alt+D
// @order       110
// ==/FeatherPlugin==

commands.register("duplicate-line", function () {
  const cursor = editor.getCursor();
  const line = lineOf(cursor);
  const text = editor.getLine(line);
  editor.insertText(editor.eol() + text).then(function () {
    ui.notify("已复制第 " + (line + 1) + " 行", "info");
  });
});
