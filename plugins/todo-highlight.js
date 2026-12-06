// ==FeatherPlugin==
// @id          todo-highlight
// @name        TODO 下划线高亮
// @version     1.1.0
// @match       *
// @grant       editor.read editor.decorate ui.notify
// @order       160
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：正则给出的是 JS 下标（UTF-16
// 码元），量字节宽用宿主提供的 feather.byteLength（API 1.3）；旧宿主没有该成员时
// 按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteLength = (feather && feather.byteLength) || function (s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点
    // 「（）、，」等）仍是 3 字节，一并记 0 会让高亮位置偏左。
    n += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  }
  return n;
};

commands.register("highlight-todos", function () {
  const text = editor.getText();
  decorations.clearAll();
  const re = /\b(TODO|FIXME|XXX)\b/g;
  let count = 0;
  let js = 0, by = 0;
  let m;
  while ((m = re.exec(text)) !== null) {
    // 每次只量增量区间，整体仍是 O(n)，不会为每个匹配重扫全文。
    by += byteLength(text.slice(js, m.index));
    const from = by;
    const end = m.index + m[0].length;
    by += byteLength(text.slice(m.index, end));
    js = end;
    decorations.add({ from: from, to: by, style: "warn" });
    count++;
  }
  ui.notify("已标记 " + count + " 处 TODO/FIXME", count > 0 ? "info" : "warn");
});
