// ==FeatherPlugin==
// @id          word-count
// @name        字数统计
// @version     2.1.0
// @api         1.2
// @match       *
// @grant       editor.read ui.status ui.notify
// @events      start open change cursorMove
// @order       140
// @menu        main
// ==/FeatherPlugin==

// 词数与选区统计常驻显示在状态栏左区（status.set 文本段，独立于 ui.notify
// 提示，不会被其他提示顶掉）。
// 词数口径与原内置统计一致：中日韩字符一字一词；英数按连续串计词；
// 其余非 ASCII 字符按词字符近似处理（个别符号的归类可能与原内置略有出入）。
// 文本超过 4MB 时跳过统计，与宿主 change/cursorMove 事件的 4MB 守卫一致。

var MAX_UNITS = 4 * 1024 * 1024; // JS 字符串长度上限（UTF-16 码元）
var cachedWords = 0;             // 缓存的全文词数（同一文档的 cursorMove 复用）
var cachedKey = null;            // 缓存对应的（路径|语言），换文档时强制重算
var cached = false;

// 字节偏移 → JS 下标：权威实现在宿主（feather.byteIndexOf，API 1.3）；
// 旧宿主没有该成员时按同一口径退回本地实现（只为兼容，别另写换算逻辑）。
var byteIndexOf = (feather && feather.byteIndexOf) || function (s, byte) {
  let b = 0, i = 0;
  while (i < s.length && b < byte) {
    const c = s.charCodeAt(i);
    // 只把代理区（D800–DFFF）特殊化；码点 ≥ U+DC00 的普通 BMP 字符（全角标点
    // 「（）、，」等）仍是 3 字节，一并记 0 会让字节换算短缺。
    b += c >= 0xd800 && c <= 0xdbff ? 4 : c >= 0xdc00 && c <= 0xdfff ? 0 : c < 0x80 ? 1 : c < 0x800 ? 2 : 3;
    i++;
  }
  // 4 字节字符的低位代理字节宽为 0，上面的循环会在半个代理对处停下，补跳过去。
  while (i < s.length && s.charCodeAt(i) >= 0xdc00 && s.charCodeAt(i) <= 0xdfff) i++;
  return i;
};

function isCjk(cp) {
  return (cp >= 0x3400 && cp <= 0x4dbf)      // CJK 扩展 A
      || (cp >= 0x4e00 && cp <= 0x9fff)      // CJK 基本区
      || (cp >= 0xf900 && cp <= 0xfaff)      // CJK 兼容表意
      || (cp >= 0x3040 && cp <= 0x30ff)      // 平假名/片假名
      || (cp >= 0xac00 && cp <= 0xd7af);     // 谚文音节
}
// 常见标点区段（近似）：打断单词而不是并入单词。
function isPunct(cp) {
  return (cp >= 0x2010 && cp <= 0x205e)      // 破折号/引号/省略号/项目符号等
      || (cp >= 0x3000 && cp <= 0x303f)      // CJK 标点（。、「」……）
      || (cp >= 0xff01 && cp <= 0xff0f)      // 全角 ！＂＃…
      || (cp >= 0xff1a && cp <= 0xff20)      // 全角 ：；＜＝＞＠
      || (cp >= 0xff3b && cp <= 0xff40)      // 全角 ［＼］＾＿
      || (cp >= 0xff5b && cp <= 0xff64);     // 全角 ｛｜｝～･
}
function isSpace(cp) {
  return cp === 0x20 || (cp >= 0x09 && cp <= 0x0d) || cp === 0xa0
      || cp === 0x1680 || (cp >= 0x2000 && cp <= 0x200a)
      || cp === 0x2028 || cp === 0x2029 || cp === 0x202f || cp === 0x205f
      || cp === 0x3000 || cp === 0xfeff;
}

// 单次遍历统计码点数与词数（口径见文件头注释）。
function countText(s) {
  var chars = 0, words = 0, inWord = false;
  for (var i = 0; i < s.length; ) {
    var c = s.charCodeAt(i);
    var cp = c, w = 1;
    if (c >= 0xd800 && c <= 0xdbff && i + 1 < s.length) {
      var lo = s.charCodeAt(i + 1);
      if (lo >= 0xdc00 && lo <= 0xdfff) {
        cp = 0x10000 + ((c - 0xd800) << 10) + (lo - 0xdc00);
        w = 2;
      }
    }
    i += w;
    chars++;
    if (isSpace(cp)) {
      inWord = false;
    } else if (isCjk(cp)) {
      words++; inWord = false;
    } else if (cp < 128) {
      var alnum = (cp >= 48 && cp <= 57) || (cp >= 65 && cp <= 90)
        || (cp >= 97 && cp <= 122) || cp === 95;
      if (alnum) { if (!inWord) { words++; inWord = true; } }
      else inWord = false;
    } else if (isPunct(cp)) {
      inWord = false;
    } else if (!inWord) {
      words++; inWord = true;
    }
  }
  return { chars: chars, words: words };
}

function showStats(recount, ev) {
  var all = editor.getText();
  if (all.length > MAX_UNITS) return; // 超大文档跳过，不清空已有显示
  var path = ev && ev.path ? ev.path : null;
  var lang = ev && ev.language ? ev.language : "";
  var key = path + "|" + lang;
  if (recount || !cached || key !== cachedKey) {
    cachedWords = countText(all).words;
    cachedKey = key;
    cached = true;
  }
  var sel = editor.getSelection();
  if (sel && !sel.empty) {
    var piece = all.slice(byteIndexOf(all, sel.start), byteIndexOf(all, sel.end));
    var s = countText(piece);
    status.set("word-count", "已选 " + s.chars + " 字符 · " + s.words + " 词");
  } else {
    status.set("word-count", "词 " + cachedWords);
  }
}

events.on("start", function (ev) { showStats(true, ev); });
events.on("open", function (ev) { showStats(true, ev); });
events.on("change", function (ev) { showStats(true, ev); });
events.on("cursorMove", function (ev) { showStats(false, ev); });

// 手动命令：一次性查看字符/词/行汇总（走 ui.notify 提示）。
commands.register("word-count", function () {
  var all = editor.getText();
  if (all.length > MAX_UNITS) {
    ui.notify("文档过大，跳过统计", "warn");
    return;
  }
  var s = countText(all);
  ui.notify("字符 " + s.chars + " · 单词 " + s.words + " · 行 " + editor.lineCount(), "info");
});
