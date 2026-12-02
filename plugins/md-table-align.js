// ==FeatherPlugin==
// @id          md-table-align
// @name        Markdown 表格对齐
// @version     1.0.0
// @match       *.md,*.markdown
// @events      command
// @grant       editor.read editor.write ui.notify
// @order       150
// ==/FeatherPlugin==

commands.register("md-table-align", function () {
  const sel = editor.getSelection();
  if (!sel || sel.empty) {
    ui.notify("请先选中 Markdown 表格", "warn");
    return;
  }
  const text = editor.getText().slice(sel.start, sel.end);
  const eol = editor.eol();
  const rows = text.split(/\r\n|\n|\r/).map(function (line) {
    return line.trim().replace(/^\||\|$/g, "").split("|").map(function (cell) {
      return cell.trim();
    });
  });
  const cols = Math.max.apply(null, rows.map(function (r) { return r.length; }));
  const widths = [];
  for (let c = 0; c < cols; c++) {
    let w = 3;
    rows.forEach(function (r, i) {
      if (i === 1) return;
      if (r[c]) w = Math.max(w, r[c].length);
    });
    widths.push(w);
  }
  const out = rows.map(function (r, i) {
    const cells = [];
    for (let c = 0; c < cols; c++) {
      let cell = r[c] || "";
      if (i === 1) {
        cell = "-".repeat(Math.max(3, widths[c]));
      } else {
        cell = cell + " ".repeat(Math.max(0, widths[c] - cell.length));
      }
      cells.push(" " + cell + " ");
    }
    return "|" + cells.join("|") + "|";
  }).join(eol);
  editor.replaceRange(sel.start, sel.end, out).then(function () {
    ui.notify("表格已对齐", "info");
  });
});
