// ==FeatherPlugin==
// @id          trim-trailing-space
// @name        去除行尾空白
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.read editor.write ui.notify
// @order       120
// ==/FeatherPlugin==

commands.register("trim-trailing-space", function () {
  const text = editor.getText();
  const eol = editor.eol();
  const cleaned = text
    .split(/\r\n|\n|\r/)
    .map(function (line) { return line.replace(/[ \t]+$/, ""); })
    .join(eol);
  if (cleaned === text) {
    ui.notify("没有需要清理的行尾空白", "info");
    return;
  }
  editor.replaceRange(0, text.length, cleaned).then(function () {
    ui.notify("已清理行尾空白", "info");
  });
});
