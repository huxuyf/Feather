// ==FeatherPlugin==
// @id          word-count
// @name        字数统计
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.read ui.notify
// @order       140
// ==/FeatherPlugin==

commands.register("word-count", function () {
  const text = editor.getText();
  const lines = editor.lineCount();
  const words = text.trim() ? text.trim().split(/\s+/).length : 0;
  ui.notify("字符 " + text.length + " · 单词 " + words + " · 行 " + lines, "info");
});
