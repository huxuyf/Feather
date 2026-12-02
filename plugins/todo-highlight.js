// ==FeatherPlugin==
// @id          todo-highlight
// @name        TODO 下划线高亮
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.read editor.decorate ui.notify
// @order       160
// ==/FeatherPlugin==

commands.register("highlight-todos", function () {
  const text = editor.getText();
  decorations.clearAll();
  const re = /\b(TODO|FIXME|XXX)\b/g;
  let count = 0;
  let m;
  while ((m = re.exec(text)) !== null) {
    decorations.add({ from: m.index, to: m.index + m[0].length, style: "warn" });
    count++;
  }
  ui.notify("已标记 " + count + " 处 TODO/FIXME", count > 0 ? "info" : "warn");
});
