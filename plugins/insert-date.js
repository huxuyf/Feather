// ==FeatherPlugin==
// @id          insert-date
// @name        插入日期时间
// @version     1.0.0
// @match       *
// @events      command
// @grant       editor.write ui.notify
// @order       130
// ==/FeatherPlugin==

commands.register("insert-date", function () {
  const d = new Date();
  const pad = function (n) { return (n < 10 ? "0" : "") + n; };
  const stamp = d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate())
    + " " + pad(d.getHours()) + ":" + pad(d.getMinutes());
  editor.insertText(stamp).then(function () {
    ui.notify("已插入 " + stamp, "info");
  });
});
