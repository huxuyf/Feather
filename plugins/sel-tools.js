// ==FeatherPlugin==
// @id          sel-tools
// @name        选中文本工具
// @version     1.0.0
// @match       *
// @grant       editor.read editor.write ui.notify
// @order       170
// ==/FeatherPlugin==

// 对选中文本执行 Base64 / URL 编解码（借自 CudaText cuda_seltools）。
// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：选区按字节换算成 JS 下标后取文。

// ---- UTF-8 字节 ↔ JS 字符串（QuickJS 无 atob/btoa，全部自实现） ----

// 字节偏移 → JS 下标：权威实现在宿主（feather.byteIndexOf，API 1.3）；
// 旧宿主没有该成员时按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteIndexOf = (feather && feather.byteIndexOf) || function (s, byte) {
  let b = 0, i = 0;
  while (i < s.length && b < byte) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点
    // 「（）、，」等）仍是 3 字节，一并记 0 会让选区切片变空（编码结果成空串）。
    b += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
    i++;
  }
  // 4 字节字符的低位代理字节宽为 0，上面的循环会在半个代理对处停下，补跳过去。
  while (i < s.length && s.charCodeAt(i) >= 0xdc00 && s.charCodeAt(i) <= 0xdfff) i++;
  return i;
};

function utf8Bytes(str) {
  const bytes = [];
  for (let i = 0; i < str.length; i++) {
    const c = str.charCodeAt(i);
    if (c >= 0xdc00 && c <= 0xdfff) continue; // 低位代理随高位处理
    if (c >= 0xd800 && c <= 0xdbff && i + 1 < str.length) {
      const cp = 0x10000 + ((c - 0xd800) << 10) + (str.charCodeAt(i + 1) - 0xdc00);
      bytes.push(0xf0 | (cp >> 18), 0x80 | ((cp >> 12) & 63), 0x80 | ((cp >> 6) & 63), 0x80 | (cp & 63));
    } else if (c >= 0x800) {
      bytes.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    } else if (c >= 0x80) {
      bytes.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    } else {
      bytes.push(c);
    }
  }
  return bytes;
}

const B64_TABLE = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

function bytesToBase64(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i];
    const b1 = bytes[i + 1];
    const b2 = bytes[i + 2];
    out += B64_TABLE[b0 >> 2];
    out += B64_TABLE[((b0 & 3) << 4) | (b1 === undefined ? 0 : b1 >> 4)];
    out += b1 === undefined ? "=" : B64_TABLE[((b1 & 15) << 2) | (b2 === undefined ? 0 : b2 >> 6)];
    out += b2 === undefined ? "=" : B64_TABLE[b2 & 63];
  }
  return out;
}

function base64ToBytes(s) {
  const map = {};
  for (let i = 0; i < B64_TABLE.length; i++) map[B64_TABLE[i]] = i;
  s = s.replace(/\s+/g, "").replace(/=+$/, "");
  const bytes = [];
  let buffer = 0, bits = 0;
  for (let i = 0; i < s.length; i++) {
    const v = map[s[i]];
    if (v === undefined) throw new Error("非法 base64 字符: " + s[i]);
    buffer = (buffer << 6) | v;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((buffer >> bits) & 0xff);
    }
  }
  return bytes;
}

function bytesToUtf8(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length;) {
    const b = bytes[i];
    let cp, n;
    if (b < 0x80) { cp = b; n = 1; }
    else if (b < 0xe0) { cp = b & 0x1f; n = 2; }
    else if (b < 0xf0) { cp = b & 0x0f; n = 3; }
    else { cp = b & 0x07; n = 4; }
    if (i + n > bytes.length) throw new Error("UTF-8 字节不完整");
    for (let k = 1; k < n; k++) {
      if ((bytes[i + k] & 0xc0) !== 0x80) throw new Error("非法 UTF-8 字节序列");
      cp = (cp << 6) | (bytes[i + k] & 0x3f);
    }
    if (cp > 0xffff) {
      cp -= 0x10000;
      out += String.fromCharCode(0xd800 + (cp >> 10), 0xdc00 + (cp & 0x3ff));
    } else {
      out += String.fromCharCode(cp);
    }
    i += n;
  }
  return out;
}

function transformSelection(transform) {
  const sel = editor.getSelection();
  if (!sel || sel.empty) {
    ui.notify("请先选中文本", "warn");
    return;
  }
  const all = editor.getText();
  const text = all.slice(byteIndexOf(all, sel.start), byteIndexOf(all, sel.end));
  let out;
  try {
    out = transform(text);
  } catch (e) {
    ui.notify("转换失败: " + String((e && e.message) || e), "warn");
    return;
  }
  editor.replaceRange(sel.start, sel.end, out).then(function () {
    ui.notify("已转换 " + text.length + " 字符", "info");
  });
}

commands.register("b64-encode", function () {
  transformSelection(function (t) { return bytesToBase64(utf8Bytes(t)); });
}, "Base64 编码");

commands.register("b64-decode", function () {
  transformSelection(function (t) { return bytesToUtf8(base64ToBytes(t)); });
}, "Base64 解码");

commands.register("url-encode", function () {
  transformSelection(function (t) { return encodeURIComponent(t); });
}, "URL 编码");

commands.register("url-decode", function () {
  transformSelection(function (t) { return decodeURIComponent(t); });
}, "URL 解码");
