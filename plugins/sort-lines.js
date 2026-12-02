// ==FeatherPlugin==
// @id          sort-lines
// @name        选中行排序
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.read editor.write ui.notify
// @keybinding  Ctrl+Alt+S
// @order       100
// ==/FeatherPlugin==

commands.register("sort-lines", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) {
    ui.notify("请先选中多行", "warn");
    return;
  }
  const text = editor.getText().slice(sel.start, sel.end);
  const eol = editor.eol();
  const sorted = text
    .split(/\r\n|\n|\r/)
    .sort(function (a, b) { return a.localeCompare(b); })
    .join(eol);
  editor.replaceRange(sel.start, sel.end, sorted).then(function () {
    ui.notify("已排序 " + sel.start + ".." + sel.end, "info");
  });
});
