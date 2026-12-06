// ==FeatherPlugin==
// @id          todo-highlight
// @name        TODO 下划线高亮
// @version     1.1.0
// @match       *
// @grant       editor.read editor.decorate ui.notify
// @order       160
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：正则给出的是 JS 下标
// （UTF-16 码元），逐字符累加字节宽换算成字节偏移后再交给 decorations。
function charBytes(c) {
  // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点
  // 「（）、，」等）仍是 3 字节，一并记 0 会让高亮位置偏左。
  return c >= 0xd800 && c <= 0xdbff ? 4
       : c >= 0xdc00 && c <= 0xdfff ? 0
       : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
}

commands.register("highlight-todos", function () {
  const text = editor.getText();
  decorations.clearAll();
  const re = /\b(TODO|FIXME|XXX)\b/g;
  let count = 0;
  let js = 0, by = 0;
  let m;
  while ((m = re.exec(text)) !== null) {
    while (js < m.index) { by += charBytes(text.charCodeAt(js)); js++; }
    const from = by;
    const end = m.index + m[0].length;
    while (js < end) { by += charBytes(text.charCodeAt(js)); js++; }
    decorations.add({ from: from, to: by, style: "warn" });
    count++;
  }
  ui.notify("已标记 " + count + " 处 TODO/FIXME", count > 0 ? "info" : "warn");
});
