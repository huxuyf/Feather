// ==FeatherPlugin==
// @id          trim-trailing-space
// @name        去除行尾空白
// @version     1.1.0
// @match       *
// @grant       editor.read editor.write ui.notify
// @order       120
// ==/FeatherPlugin==

// 偏移单位为 UTF-8 字节（docs/plugin-api.md）：text.length 是 UTF-16 码元数，
// 含非 ASCII 文本时小于字节数，直接当 replaceRange 终点会截断错位。
function byteLen(s) {
  let b = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    b += c >= 0xdc00 ? 0 : c >= 0xd800 ? 4 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
  }
  return b;
}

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
  editor.replaceRange(0, byteLen(text), cleaned).then(function () {
    ui.notify("已清理行尾空白", "info");
  });
});
