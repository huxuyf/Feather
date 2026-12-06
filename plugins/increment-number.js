// ==FeatherPlugin==
// @id          increment-number
// @name        数字递增
// @version     1.0.0
// @api         1.2
// @match       *
// @grant       editor.read editor.write ui.status
// @menu        main
// @order       101
// ==/FeatherPlugin==

// getCursor / getLine 的偏移口径不同：光标是字节偏移，行内容按 JS 下标取。
// 字节宽换算用宿主提供的 feather.byteLength / feather.byteIndexOf（API 1.3）；
// 旧宿主没有这两个成员时按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteLength = (feather && feather.byteLength) || function (s) {
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点等）仍 3 字节。
    n += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  }
  return n;
};
var byteIndexOf = (feather && feather.byteIndexOf) || function (s, byte) {
  let b = 0, i = 0;
  while (i < s.length && b < byte) {
    const c = s.charCodeAt(i);
    b += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
    i++;
  }
  // 4 字节字符的低位代理字节宽为 0，上面的循环会在半个代理对处停下，补跳过去。
  while (i < s.length && s.charCodeAt(i) >= 0xdc00 && s.charCodeAt(i) <= 0xdfff) i++;
  return i;
};

function findNumber(line, cj) {
  const isD = (ch) => ch >= "0" && ch <= "9";
  let s = cj, e = cj;
  if (isD(line[s])) {                        // 光标在数字上（含紧贴其左端）
    while (s > 0 && isD(line[s - 1])) s--;
    while (e < line.length && isD(line[e])) e++;
  } else if (s > 0 && isD(line[s - 1])) {    // 光标紧贴数字串右端
    e = s;
    while (s > 0 && isD(line[s - 1])) s--;
  } else {
    return null;
  }
  const bases = { x: 16, X: 16, o: 8, O: 8, b: 2, B: 2 };
  let base = 10, prefix = "";
  if (s >= 2 && bases[line[s - 1]] && line[s - 2] === "0"
      && !/[0-9a-zA-Z]/.test(line[s - 3] || " ")) {
    base = bases[line[s - 1]];
    prefix = line[s - 2] + line[s - 1];
    s -= 2;
    const valid = base === 16 ? /[0-9a-fA-F]/ : base === 8 ? /[0-7]/ : /[01]/;
    while (e < line.length && valid.test(line[e])) e++;
  }
  let neg = false;
  if (s > 0 && line[s - 1] === "-"
      && !/[0-9a-zA-Z]/.test(line[s - 2] || " ")) { neg = true; s--; }
  return { s, e, base, prefix, neg };
}

function bump(delta) {
  const cursor = editor.getCursor();         // 字节偏移
  const ln = lineOf(cursor);
  const lineStart = pos(ln, 0);
  const line = editor.getLine(ln);
  const rel = cursor - lineStart;            // 行内字节偏移
  if (rel < 0 || rel > byteLength(line)) return false;
  const lo = byteIndexOf(line, rel);         // 字节偏移 → JS 下标
  const m = findNumber(line, lo);
  if (!m) { status.set("increment-number", "未找到数字"); return false; }
  const digits = line.slice(m.s, m.e);
  const v = parseInt((m.neg ? "-" : "") + digits, m.base);
  const next = v + delta;
  if (!isFinite(v) || Math.abs(next) > Number.MAX_SAFE_INTEGER) {
    status.set("increment-number", "数字溢出,保持不变");
    return false;
  }
  const upper = m.base !== 10 && digits.toUpperCase() === digits && /[A-F]/.test(digits);
  let body = Math.abs(next).toString(m.base);
  if (upper) body = body.toUpperCase();
  body = body.padStart(digits.length, "0");  // 前导零保持宽度
  const text = (next < 0 ? "-" : "") + m.prefix + body;
  const from = lineStart + byteLength(line.slice(0, m.s));
  const to = lineStart + byteLength(line.slice(0, m.e));
  editor.replaceRange(from, to, text);
  editor.setSelection(from, from + byteLength(text));
  return true;
}

commands.register("increment", function () { return bump(1); }, "递增 (+1)");
commands.register("decrement", function () { return bump(-1); }, "递减 (-1)");
