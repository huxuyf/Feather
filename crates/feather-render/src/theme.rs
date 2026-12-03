/// 主题颜色（ARGB）。渲染层只关心数值，语义色由应用层映射。
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub bg: u32,
    pub fg: u32,
    pub dim: u32,
    pub gutter_bg: u32,
    pub gutter_fg: u32,
    pub gutter_active: u32,
    pub current_line: u32,
    pub selection: u32,
    pub caret: u32,
    pub tab_bar_bg: u32,
    pub tab_bg: u32,
    pub tab_active_bg: u32,
    pub tab_fg: u32,
    pub tab_active_fg: u32,
    pub status_bg: u32,
    pub status_fg: u32,
    pub accent: u32,
    pub border: u32,
    pub find_bar_bg: u32,
    pub find_bar_border: u32,
    pub match_bg: u32,
    pub match_active: u32,
    /// 配对括号底色（缺省回退 `match_bg`）。
    pub bracket_match_bg: u32,
    /// 选中词全文出现位置底色（缺省回退 `match_bg`）。
    pub occurrence_bg: u32,
    /// 缩进参考线颜色（缺省回退 `dim`）。
    pub indent_guide: u32,
    /// 不可见字符标记颜色（缺省回退 `dim`）。
    pub invisibles: u32,
    pub hover: u32,
    pub menu_bg: u32,
    pub keyword: u32,
    pub string: u32,
    pub comment: u32,
    pub number: u32,
    pub type_color: u32,
    pub function: u32,
    pub property: u32,
    pub constant: u32,
    pub tag: u32,
    pub attribute: u32,
    pub operator: u32,
    pub heading: u32,
    pub link: u32,
    pub emphasis: u32,
    pub code: u32,
    pub escape: u32,
}

impl Theme {
    /// 按名称加载主题：先查磁盘目录中的 `<name>.json`，再退回内置主题。
    pub fn load(name: &str, dirs: &[std::path::PathBuf]) -> Self {
        for dir in dirs {
            let path = dir.join(format!("{name}.json"));
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Some(theme) = Self::from_json(&text) {
                    return theme;
                }
            }
        }
        Self::for_name(name)
    }

    /// 从 `{ "ui": {...}, "syntax": {...} }` 格式解析主题。
    /// UI 与语法颜色分节，缺省项沿用 Dark。
    pub fn from_json(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let mut theme = Self::dark();
        if let Some(name) = value.get("name").and_then(|v| v.as_str()) {
            theme.name = name.to_string();
        }
        let ui = value.get("ui").and_then(|v| v.as_object());
        let syntax = value.get("syntax").and_then(|v| v.as_object());
        let has = |key: &str| {
            ui.map(|map| map.contains_key(key)).unwrap_or(false)
                || syntax.map(|map| map.contains_key(key)).unwrap_or(false)
        };
        let has_bracket = has("bracket_match_bg");
        let has_occurrence = has("occurrence_bg");
        let has_indent = has("indent_guide");
        let has_invisibles = has("invisibles");
        if let Some(ui) = ui {
            for (key, val) in ui {
                if let Some(color) = val.as_str().and_then(parse_color) {
                    theme.set_field(key, color);
                }
            }
        }
        if let Some(syntax) = syntax {
            for (key, val) in syntax {
                if let Some(color) = val.as_str().and_then(parse_color) {
                    theme.set_field(key, color);
                }
            }
        }
        if !has_bracket {
            theme.bracket_match_bg = theme.match_bg;
        }
        if !has_occurrence {
            theme.occurrence_bg = theme.match_bg;
        }
        if !has_indent {
            theme.indent_guide = theme.dim;
        }
        if !has_invisibles {
            theme.invisibles = theme.dim;
        }
        Some(theme)
    }

    fn set_field(&mut self, key: &str, color: u32) {
        match key {
            "bg" => self.bg = color,
            "fg" => self.fg = color,
            "dim" => self.dim = color,
            "gutter_bg" => self.gutter_bg = color,
            "gutter_fg" => self.gutter_fg = color,
            "gutter_active" => self.gutter_active = color,
            "current_line" => self.current_line = color,
            "selection" => self.selection = color,
            "caret" => self.caret = color,
            "tab_bar_bg" => self.tab_bar_bg = color,
            "tab_bg" => self.tab_bg = color,
            "tab_active_bg" => self.tab_active_bg = color,
            "tab_fg" => self.tab_fg = color,
            "tab_active_fg" => self.tab_active_fg = color,
            "status_bg" => self.status_bg = color,
            "status_fg" => self.status_fg = color,
            "accent" => self.accent = color,
            "border" => self.border = color,
            "find_bar_bg" => self.find_bar_bg = color,
            "find_bar_border" => self.find_bar_border = color,
            "match_bg" => self.match_bg = color,
            "match_active" => self.match_active = color,
            "bracket_match_bg" => self.bracket_match_bg = color,
            "occurrence_bg" => self.occurrence_bg = color,
            "indent_guide" => self.indent_guide = color,
            "invisibles" => self.invisibles = color,
            "hover" => self.hover = color,
            "menu_bg" => self.menu_bg = color,
            "keyword" => self.keyword = color,
            "string" => self.string = color,
            "comment" => self.comment = color,
            "number" => self.number = color,
            "type" => self.type_color = color,
            "function" => self.function = color,
            "property" => self.property = color,
            "constant" => self.constant = color,
            "tag" => self.tag = color,
            "attribute" => self.attribute = color,
            "operator" => self.operator = color,
            "heading" => self.heading = color,
            "link" => self.link = color,
            "emphasis" => self.emphasis = color,
            "code" => self.code = color,
            "escape" => self.escape = color,
            _ => {}
        }
    }

    /// 把内置主题写入目录（已存在的文件不覆盖），方便用户复制修改。
    pub fn write_defaults(dir: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        for (name, text) in EMBEDDED_THEMES {
            let path = dir.join(format!("{name}.json"));
            if !path.exists() {
                std::fs::write(path, text)?;
            }
        }
        Ok(())
    }

    pub fn for_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "light" => Self::light(),
            "solarized" => Self::solarized(),
            "high-contrast" | "highcontrast" | "hc" => Self::high_contrast(),
            _ => Self::dark(),
        }
    }

    pub fn dark() -> Self {
        Self {
            name: "dark".into(),
            bg: 0xFF1E1E1E,
            fg: 0xFFD4D4D4,
            dim: 0xFF858585,
            gutter_bg: 0xFF1E1E1E,
            gutter_fg: 0xFF6E7681,
            gutter_active: 0xFFCCCCCC,
            current_line: 0xFF252526,
            selection: 0xFF264F78,
            caret: 0xFFAEAFAD,
            tab_bar_bg: 0xFF181818,
            tab_bg: 0xFF1E1E1E,
            tab_active_bg: 0xFF2D2D2D,
            tab_fg: 0xFF9A9A9A,
            tab_active_fg: 0xFFFFFFFF,
            status_bg: 0xFF007ACC,
            status_fg: 0xFFFFFFFF,
            accent: 0xFF0E639C,
            border: 0xFF333333,
            find_bar_bg: 0xFF252526,
            find_bar_border: 0xFF3C3C3C,
            match_bg: 0x66E2C08D,
            match_active: 0xCCE2A93B,
            bracket_match_bg: 0x66E2C08D,
            occurrence_bg: 0x66E2C08D,
            indent_guide: 0xFF858585,
            invisibles: 0x90858585,
            hover: 0xFF2A2D2E,
            menu_bg: 0xFF252526,
            keyword: 0xFFC586C0,
            string: 0xFFCE9178,
            comment: 0xFF6A9955,
            number: 0xFFB5CEA8,
            type_color: 0xFF4EC9B0,
            function: 0xFFDCDCAA,
            property: 0xFF9CDCFE,
            constant: 0xFF569CD6,
            tag: 0xFF569CD6,
            attribute: 0xFF9CDCFE,
            operator: 0xFFD4D4D4,
            heading: 0xFF569CD6,
            link: 0xFF4FC1FF,
            emphasis: 0xFFD7BA7D,
            code: 0xFFCE9178,
            escape: 0xFFD7BA7D,
        }
    }

    pub fn light() -> Self {
        Self {
            name: "light".into(),
            bg: 0xFFFFFFFF,
            fg: 0xFF1F1F1F,
            dim: 0xFF6E6E6E,
            gutter_bg: 0xFFF8F8F8,
            gutter_fg: 0xFF9A9A9A,
            gutter_active: 0xFF1F1F1F,
            current_line: 0xFFF3F3F3,
            selection: 0xFFADD6FF,
            caret: 0xFF000000,
            tab_bar_bg: 0xFFEDEDED,
            tab_bg: 0xFFEDEDED,
            tab_active_bg: 0xFFFFFFFF,
            tab_fg: 0xFF6E6E6E,
            tab_active_fg: 0xFF1F1F1F,
            status_bg: 0xFF007ACC,
            status_fg: 0xFFFFFFFF,
            accent: 0xFF0066B8,
            border: 0xFFDDDDDD,
            find_bar_bg: 0xFFF3F3F3,
            find_bar_border: 0xFFD0D0D0,
            match_bg: 0x66F2C94C,
            match_active: 0xCCF2A93B,
            bracket_match_bg: 0x66F2C94C,
            occurrence_bg: 0x66F2C94C,
            indent_guide: 0xFF6E6E6E,
            invisibles: 0x906E6E6E,
            hover: 0xFFE8E8E8,
            menu_bg: 0xFFF3F3F3,
            keyword: 0xFFAF00DB,
            string: 0xFFA31515,
            comment: 0xFF008000,
            number: 0xFF098658,
            type_color: 0xFF267F99,
            function: 0xFF795E26,
            property: 0xFF001080,
            constant: 0xFF0000FF,
            tag: 0xFF800000,
            attribute: 0xFFE50000,
            operator: 0xFF1F1F1F,
            heading: 0xFF0000FF,
            link: 0xFF0070C1,
            emphasis: 0xFF795E26,
            code: 0xFFA31515,
            escape: 0xFF795E26,
        }
    }

    pub fn solarized() -> Self {
        Self {
            name: "solarized".into(),
            bg: 0xFFFDF6E3,
            fg: 0xFF657B83,
            dim: 0xFF93A1A1,
            gutter_bg: 0xFFF5EFDC,
            gutter_fg: 0xFF93A1A1,
            gutter_active: 0xFF586E75,
            current_line: 0xFFF0EAD6,
            selection: 0xFFDDE5C8,
            caret: 0xFF586E75,
            tab_bar_bg: 0xFFEEE8D5,
            tab_bg: 0xFFEEE8D5,
            tab_active_bg: 0xFFFDF6E3,
            tab_fg: 0xFF93A1A1,
            tab_active_fg: 0xFF586E75,
            status_bg: 0xFF268BD2,
            status_fg: 0xFFFDF6E3,
            accent: 0xFF268BD2,
            border: 0xFFE0D9C3,
            find_bar_bg: 0xFFEEE8D5,
            find_bar_border: 0xFFD8D0B8,
            match_bg: 0x66B58900,
            match_active: 0xCCCB4B16,
            bracket_match_bg: 0x66B58900,
            occurrence_bg: 0x66B58900,
            indent_guide: 0xFF93A1A1,
            invisibles: 0x9093A1A1,
            hover: 0xFFEEE8D5,
            menu_bg: 0xFFEEE8D5,
            keyword: 0xFF859900,
            string: 0xFF2AA198,
            comment: 0xFF93A1A1,
            number: 0xFFD33682,
            type_color: 0xFFB58900,
            function: 0xFF268BD2,
            property: 0xFF268BD2,
            constant: 0xFFCB4B16,
            tag: 0xFF268BD2,
            attribute: 0xFFB58900,
            operator: 0xFF657B83,
            heading: 0xFF268BD2,
            link: 0xFF268BD2,
            emphasis: 0xFFB58900,
            code: 0xFF2AA198,
            escape: 0xFFB58900,
        }
    }

    pub fn high_contrast() -> Self {
        Self {
            name: "high-contrast".into(),
            bg: 0xFF000000,
            fg: 0xFFFFFFFF,
            dim: 0xFFC8C8C8,
            gutter_bg: 0xFF000000,
            gutter_fg: 0xFFC8C8C8,
            gutter_active: 0xFFFFFFFF,
            current_line: 0xFF1A1A1A,
            selection: 0xFF004080,
            caret: 0xFFFFFFFF,
            tab_bar_bg: 0xFF000000,
            tab_bg: 0xFF000000,
            tab_active_bg: 0xFF303030,
            tab_fg: 0xFFC8C8C8,
            tab_active_fg: 0xFFFFFFFF,
            status_bg: 0xFF000000,
            status_fg: 0xFFFFFFFF,
            accent: 0xFF0078D7,
            border: 0xFF808080,
            find_bar_bg: 0xFF101010,
            find_bar_border: 0xFF808080,
            match_bg: 0x9900FF00,
            match_active: 0xCCFFFF00,
            bracket_match_bg: 0x9900FF00,
            occurrence_bg: 0x9900FF00,
            indent_guide: 0xFFC8C8C8,
            invisibles: 0x90C8C8C8,
            hover: 0xFF303030,
            menu_bg: 0xFF101010,
            keyword: 0xFFFFFF00,
            string: 0xFF00FF66,
            comment: 0xFFC0C0C0,
            number: 0xFF00FFFF,
            type_color: 0xFF00FFFF,
            function: 0xFFFFFF80,
            property: 0xFF80D0FF,
            constant: 0xFFFF8000,
            tag: 0xFFFF8000,
            attribute: 0xFF80D0FF,
            operator: 0xFFFFFFFF,
            heading: 0xFF00FFFF,
            link: 0xFF66CCFF,
            emphasis: 0xFFFFD700,
            code: 0xFF00FF66,
            escape: 0xFFFFD700,
        }
    }

}

/// `#RGB` / `#RRGGBB` / `#AARRGGBB`。
fn parse_color(text: &str) -> Option<u32> {
    let s = text.trim().trim_start_matches('#');
    match s.len() {
        3 => {
            let mut value = 0xFF00_0000u32;
            for (i, c) in s.chars().enumerate() {
                let v = c.to_digit(16)? * 17;
                value |= v << (16 - i * 8);
            }
            Some(value)
        }
        6 => u32::from_str_radix(s, 16).ok().map(|v| 0xFF00_0000 | v),
        8 => u32::from_str_radix(s, 16).ok(),
        _ => None,
    }
}

const EMBEDDED_THEMES: &[(&str, &str)] = &[
    ("dark", include_str!("../../../themes/dark.json")),
    ("light", include_str!("../../../themes/light.json")),
    ("solarized", include_str!("../../../themes/solarized.json")),
    (
        "high-contrast",
        include_str!("../../../themes/high-contrast.json"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: u32) -> f32 {
        let channel = |v: u32| {
            let c = v as f32 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let r = channel((color >> 16) & 0xFF);
        let g = channel((color >> 8) & 0xFF);
        let b = channel(color & 0xFF);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(a: u32, b: u32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn parses_color_forms() {
        assert_eq!(parse_color("#112233"), Some(0xFF112233));
        assert_eq!(parse_color("66E2C08D"), Some(0x66E2C08D));
        assert_eq!(parse_color("#fff"), Some(0xFFFFFFFF));
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn embedded_themes_parse() {
        for (name, text) in EMBEDDED_THEMES {
            let theme = Theme::from_json(text).unwrap_or_else(|| panic!("{name} 解析失败"));
            assert!(!theme.name.is_empty());
        }
    }

    #[test]
    fn high_contrast_meets_wcag() {
        let theme = Theme::from_json(include_str!("../../../themes/high-contrast.json")).unwrap();
        assert!(contrast(theme.fg, theme.bg) >= 7.0);
        assert!(contrast(theme.comment, theme.bg) >= 4.5);
        assert!(contrast(theme.keyword, theme.bg) >= 4.5);
    }
}
