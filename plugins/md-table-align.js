// ==FeatherPlugin==
// @id          md-table-align
// @name        Markdown 表格对齐
// @version     1.1.0
// @match       *.md,*.markdown
// @grant       editor.read editor.write ui.notify
// @order       150
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：getSelection 返回字节偏移，
// JS 字符串的 slice 按 UTF-16 码元计，须先换算再切片。
// 列宽按显示宽度（CJK/全角记 2 列）；`\|` 转义不拆列；分隔行按内容探测。
// 字节偏移 → JS 下标：权威实现在宿主（feather.byteIndexOf，API 1.3）；
// 旧宿主没有该成员时按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteIndexOf = (feather && feather.byteIndexOf) || function (s, byte) {
  let b = 0, i = 0;
  while (i < s.length && b < byte) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化：码点 ≥ U+DC00 的普通 BMP 字符（全角标点
    // 「（）、，」、半角片假名、CJK 兼容表意等）仍是 3 字节；一并记 0 会短缺。
    b += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
    i++;
  }
  // 4 字节字符的低位代理字节宽为 0，上面的循环会在半个代理对处停下，补跳过去。
  while (i < s.length && s.charCodeAt(i) >= 0xdc00 && s.charCodeAt(i) <= 0xdfff) i++;
  return i;
};
// 显示宽度（近似）：CJK 相关区段记 2 列，其余记 1。
function dispLen(s) {
  let w = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xdc00 && c <= 0xdfff) continue; // 代理对低位，随高位计宽
    const cp = c >= 0xd800 && c <= 0xdbff
      ? 0x10000 + ((c - 0xd800) << 10) + (s.charCodeAt(i + 1) - 0xdc00)
      : c;
    if ((cp >= 0x1100 && cp <= 0x115f)        // Hangul Jamo
        || (cp >= 0x2e80 && cp <= 0x9fff)     // CJK 部首/标点/音节/表意
        || (cp >= 0xac00 && cp <= 0xd7a3)     // Hangul 音节
        || (cp >= 0xf900 && cp <= 0xfaff)     // CJK 兼容表意
        || (cp >= 0xff00 && cp <= 0xff60)     // 全角形式
        || (cp >= 0xffe0 && cp <= 0xffe6)     // 全角符号
        || cp >= 0x20000) {                   // CJK 扩展等
      w += 2;
    } else {
      w += 1;
    }
  }
  return w;
}
// 拆一行：忽略 \| 转义；单元格内保留转义写法，输出时原样带回。
function splitRow(line) {
  const cells = [];
  let cur = "";
  for (let i = 0; i < line.length; i++) {
    if (line[i] === "\\" && line[i + 1] === "|") { cur += "\\|"; i++; }
    else if (line[i] === "|") { cells.push(cur.trim()); cur = ""; }
    else cur += line[i];
  }
  cells.push(cur.trim());
  return cells;
}
// 计宽时把 \| 当作显示出来的单个 |。
function cellWidth(cell) {
  return dispLen(cell.replace(/\\\|/g, "|"));
}

commands.register("md-table-align", function () {
  // @match 由宿主声明但不强制执行，这里自行守卫：仅 Markdown 文件生效。
  const path = (editor.activeFile() || "").toLowerCase();
  const lang = (editor.language() || "").toLowerCase();
  if (!/markdown/.test(lang) && !/\.mdx?$/.test(path) && !path.endsWith(".markdown")) {
    ui.notify("请在 Markdown 文件中使用表格对齐", "warn");
    return;
  }
  const sel = editor.getSelection();
  if (!sel || sel.empty) {
    ui.notify("请先选中 Markdown 表格", "warn");
    return;
  }
  const all = editor.getText();
  const text = all.slice(byteIndexOf(all, sel.start), byteIndexOf(all, sel.end));
  const eol = editor.eol();
  // 选区以换行结尾时 split 会多出一个空行，去掉并在输出末尾补回换行。
  const endsWithEol = /(\r\n|\n|\r)$/.test(text);
  const rows = text.split(/\r\n|\n|\r/).map(function (line) {
    return splitRow(line.trim().replace(/^\||\|$/g, ""));
  });
  if (endsWithEol) rows.pop();
  const cols = Math.max.apply(null, rows.map(function (r) { return r.length; }));
  // 分隔行按内容探测（:--- / --- / :---: 形式），不再固定第 2 行；
  // 选区没有分隔行时全部按数据行处理，不凭空生成虚线。
  const isSep = function (r) {
    return r.some(function (c) { return c !== ""; })
      && r.every(function (c) { return c === "" || /^:?-+:?$/.test(c); });
  };
  let sepIdx = -1;
  for (let i = 0; i < rows.length; i++) {
    if (isSep(rows[i])) { sepIdx = i; break; }
  }
  const widths = [];
  for (let c = 0; c < cols; c++) {
    let w = 3;
    rows.forEach(function (r, i) {
      if (i === sepIdx) return;
      if (r[c]) w = Math.max(w, cellWidth(r[c]));
    });
    widths.push(w);
  }
  const out = rows.map(function (r, i) {
    const cells = [];
    for (let c = 0; c < cols; c++) {
      let cell = r[c] || "";
      if (i === sepIdx) {
        cell = "-".repeat(Math.max(3, widths[c]));
      } else {
        cell = cell + " ".repeat(Math.max(0, widths[c] - cellWidth(cell)));
      }
      cells.push(" " + cell + " ");
    }
    return "|" + cells.join("|") + "|";
  }).join(eol) + (endsWithEol ? eol : "");
  editor.replaceRange(sel.start, sel.end, out).then(function () {
    ui.notify("表格已对齐", "info");
  });
});
