use encoding_rs::GBK;

/// 文件编码。保存时按原编码写回。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gbk,
}

impl Encoding {
    pub fn label(&self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Gbk => "GBK/ANSI",
        }
    }
}

/// 换行符风格。编辑时新增的换行沿用该风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Eol::Lf => "LF",
            Eol::CrLf => "CRLF",
            Eol::Cr => "CR",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DecodedFile {
    pub text: String,
    pub encoding: Encoding,
    pub eol: Eol,
    /// 文件内同时存在多种换行符（如 CRLF 与 LF 混用）。
    /// 打开时应提示用户，统一可用「编辑 → 换行风格」。
    pub mixed_eol: bool,
    /// 启发式置信度低时为 true，状态栏应提示用户确认编码。
    pub uncertain: bool,
}

pub fn decode(bytes: &[u8]) -> DecodedFile {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8_lossy(&bytes[3..]).into_owned();
        return finish(text, Encoding::Utf8Bom, false);
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let text = decode_utf16(&bytes[2..], true);
        return finish(text, Encoding::Utf16Le, false);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let text = decode_utf16(&bytes[2..], false);
        return finish(text, Encoding::Utf16Be, false);
    }

    // 无 BOM：先看是否有 UTF-16 的零字节分布特征，再判 UTF-8，最后 GBK。
    if let Some((enc, text)) = try_utf16_no_bom(bytes) {
        return finish(text, enc, false);
    }

    match std::str::from_utf8(bytes) {
        Ok(s) => finish(s.to_owned(), Encoding::Utf8, false),
        Err(_) => {
            let (cow, _, had_errors) = GBK.decode(bytes);
            let text = cow.into_owned();
            let replacement = text.chars().filter(|c| *c == '\u{FFFD}').count();
            let uncertain = had_errors || replacement > 0;
            finish(text, Encoding::Gbk, uncertain)
        }
    }
}

fn finish(text: String, encoding: Encoding, uncertain: bool) -> DecodedFile {
    let (eol, mixed_eol) = detect_eol_detail(&text);
    DecodedFile {
        text,
        encoding,
        eol,
        mixed_eol,
        uncertain,
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = if little_endian {
            u16::from_le_bytes([bytes[i], bytes[i + 1]])
        } else {
            u16::from_be_bytes([bytes[i], bytes[i + 1]])
        };
        units.push(u);
        i += 2;
    }
    String::from_utf16_lossy(&units)
}

fn try_utf16_no_bom(bytes: &[u8]) -> Option<(Encoding, String)> {
    if bytes.len() < 8 || bytes.len() % 2 != 0 || bytes.len() > 32 * 1024 * 1024 {
        return None;
    }
    let mut even_zero = 0usize;
    let mut odd_zero = 0usize;
    let n = bytes.len().min(8192) / 2;
    for i in 0..n {
        if bytes[i * 2] == 0 {
            even_zero += 1;
        }
        if bytes[i * 2 + 1] == 0 {
            odd_zero += 1;
        }
    }
    // ASCII 为主的 UTF-16LE：奇数位大量为 0；UTF-16BE 反之。
    if odd_zero > n / 3 && even_zero < n / 20 {
        return Some((Encoding::Utf16Le, decode_utf16(bytes, true)));
    }
    if even_zero > n / 3 && odd_zero < n / 20 {
        return Some((Encoding::Utf16Be, decode_utf16(bytes, false)));
    }
    None
}

pub fn detect_eol(text: &str) -> Eol {
    detect_eol_detail(text).0
}

/// 统计换行符分布：返回多数派风格与「是否混用多种换行符」。
/// 混用不静默归一（避免污染 git diff），由用户决定是否转换。
pub fn detect_eol_detail(text: &str) -> (Eol, bool) {
    let b = text.as_bytes();
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut cr = 0usize;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' => {
                if i + 1 < b.len() && b[i + 1] == b'\n' {
                    crlf += 1;
                    i += 1;
                } else {
                    cr += 1;
                }
            }
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    let kinds = [crlf > 0, lf > 0, cr > 0].iter().filter(|k| **k).count();
    let mixed = kinds > 1;
    let eol = if crlf == 0 && lf == 0 && cr == 0 {
        Eol::CrLf // Windows 默认
    } else if crlf >= lf && crlf >= cr {
        Eol::CrLf
    } else if lf >= cr {
        Eol::Lf
    } else {
        Eol::Cr
    };
    (eol, mixed)
}

/// 按指定编码强制解码（用户手动切换编码时使用）。
pub fn decode_as(bytes: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Utf8Bom => {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            String::from_utf8_lossy(body).into_owned()
        }
        Encoding::Utf16Le => {
            let body = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
            decode_utf16(body, true)
        }
        Encoding::Utf16Be => {
            let body = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
            decode_utf16(body, false)
        }
        Encoding::Gbk => {
            let (cow, _, _) = GBK.decode(bytes);
            cow.into_owned()
        }
    }
}

pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    encode_checked(text, encoding).0
}

/// 按指定编码编码；返回 `(字节, 是否发生不可表示字符替换)`。
///
/// GBK 无法表示的字符会被替换为 `?`，调用方据此拒绝写出（FE-19）。
pub fn encode_checked(text: &str, encoding: Encoding) -> (Vec<u8>, bool) {
    match encoding {
        Encoding::Utf8 => (text.as_bytes().to_vec(), false),
        Encoding::Utf8Bom => {
            let mut out = vec![0xEF, 0xBB, 0xBF];
            out.extend_from_slice(text.as_bytes());
            (out, false)
        }
        Encoding::Utf16Le => {
            let mut out = Vec::with_capacity(text.len() * 2 + 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for u in text.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            (out, false)
        }
        Encoding::Utf16Be => {
            let mut out = Vec::with_capacity(text.len() * 2 + 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for u in text.encode_utf16() {
                out.extend_from_slice(&u.to_be_bytes());
            }
            (out, false)
        }
        Encoding::Gbk => {
            let (cow, _, had_errors) = GBK.encode(text);
            (cow.into_owned(), had_errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_utf8() {
        let text = "hello 中文\r\nworld";
        let bytes = encode(text, Encoding::Utf8);
        let d = decode(&bytes);
        assert_eq!(d.text, text);
        assert_eq!(d.eol, Eol::CrLf);
        assert!(!d.uncertain);
    }

    #[test]
    fn roundtrip_gbk() {
        let text = "你好，Feather";
        let bytes = encode(text, Encoding::Gbk);
        let d = decode(&bytes);
        assert_eq!(d.text, text);
        assert_eq!(d.encoding, Encoding::Gbk);
    }

    #[test]
    fn utf8_bom() {
        let bytes = encode("abc", Encoding::Utf8Bom);
        let d = decode(&bytes);
        assert_eq!(d.encoding, Encoding::Utf8Bom);
        assert_eq!(d.text, "abc");
    }

    #[test]
    fn utf16_le() {
        let bytes = encode("hi 中", Encoding::Utf16Le);
        let d = decode(&bytes);
        assert_eq!(d.text, "hi 中");
    }

    #[test]
    fn mixed_eol_detected() {
        let (eol, mixed) = detect_eol_detail("a\r\nb\nc\r\nd");
        assert_eq!(eol, Eol::CrLf);
        assert!(mixed);

        let (eol, mixed) = detect_eol_detail("a\r\nb\r\nc");
        assert_eq!(eol, Eol::CrLf);
        assert!(!mixed);

        let (eol, mixed) = detect_eol_detail("a\nb\rc");
        assert_eq!(eol, Eol::Lf); // LF 与 CR 数量相同时取先判定者
        assert!(mixed);

        let (_, mixed) = detect_eol_detail("no newline at all");
        assert!(!mixed);
    }

    #[test]
    fn decode_reports_mixed_eol() {
        let d = decode(b"a\r\nb\n".as_slice());
        assert!(d.mixed_eol);
        let d = decode(b"a\r\nb\r\n".as_slice());
        assert!(!d.mixed_eol);
    }
}
