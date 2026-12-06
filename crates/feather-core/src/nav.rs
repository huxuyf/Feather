//! 导航窗格的纯逻辑：扩展名过滤与排序、展开成可见行、上级目录、可丢弃判定。
//!
//! 不依赖 Windows API，`cargo test -p feather-core` 在任何平台都能跑；
//! 目录读取与文件属性判断由 `feather-app` 完成，结果以 [`NavEntry`] 传入。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// 目录中的一项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavEntry {
    pub path: PathBuf,
    pub name: String,
    /// 是否为目录（用于排序与图标）。
    pub is_dir: bool,
    /// 能否展开：目录，且不是符号链接或目录联接点。
    pub expandable: bool,
}

impl NavEntry {
    pub fn new(path: PathBuf, name: String, is_dir: bool, expandable: bool) -> Self {
        Self {
            path,
            name,
            is_dir,
            expandable,
        }
    }

    /// 是否算作「文本格式」：文件夹一律通过，文件按扩展名判定。
    pub fn is_shown(&self, allowed: &HashSet<String>) -> bool {
        self.is_dir || ext_allowed(&self.path, allowed)
    }
}

/// 文件的扩展名是否属于允许显示的集合（大小写不敏感；无扩展名不通过）。
pub fn ext_allowed(path: &Path, allowed: &HashSet<String>) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| allowed.contains(&e.to_ascii_lowercase()))
        .unwrap_or(false)
}

/// 过滤并排序：目录在前、文件在后，各自按名称不区分大小写升序。
pub fn filter_sort(entries: Vec<NavEntry>, allowed: &HashSet<String>) -> Vec<NavEntry> {
    let mut out: Vec<NavEntry> = entries
        .into_iter()
        .filter(|e| e.is_shown(allowed))
        .collect();
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// 可见行：`(深度, 条目)`，只包含根目录及其已展开子目录的条目。
///
/// `lookup` 返回某个目录已过滤排序的条目；尚未读取的目录返回 `None`，视为空。
pub fn visible_rows<'a>(
    root: &Path,
    expanded: &HashSet<PathBuf>,
    lookup: &dyn Fn(&Path) -> Option<&'a [NavEntry]>,
) -> Vec<(usize, &'a NavEntry)> {
    let mut out = Vec::new();
    if let Some(entries) = lookup(root) {
        push_rows(entries, 0, expanded, lookup, &mut out, 0);
    }
    out
}

fn push_rows<'a>(
    entries: &'a [NavEntry],
    depth: usize,
    expanded: &HashSet<PathBuf>,
    lookup: &dyn Fn(&Path) -> Option<&'a [NavEntry]>,
    out: &mut Vec<(usize, &'a NavEntry)>,
    guard: usize,
) {
    // 深度上限兜底：正常情况下符号链接不展开，不会成环。
    if guard > 64 {
        return;
    }
    for entry in entries {
        out.push((depth, entry));
        if entry.expandable && expanded.contains(&entry.path) {
            if let Some(children) = lookup(&entry.path) {
                push_rows(children, depth + 1, expanded, lookup, out, guard + 1);
            }
        }
    }
}

/// 上级目录；盘符根与网络共享根返回 `None`。
pub fn parent_root(root: &Path) -> Option<PathBuf> {
    let parent = root.parent()?;
    if parent.as_os_str().is_empty() || parent == root {
        None
    } else {
        Some(parent.to_path_buf())
    }
}

/// 可丢弃判定：当前标签页能否被新文件替换而不丢失内容。
///
/// - 空的未命名文档（无路径且内容为空），无论是否带有未保存标记；
/// - 或者没有未保存修改，且从未编辑过（撤销栈与重做栈都为空）。
pub fn tab_discardable(
    is_dirty: bool,
    untitled: bool,
    len: usize,
    can_undo: bool,
    can_redo: bool,
) -> bool {
    (untitled && len == 0) || (!is_dirty && !can_undo && !can_redo)
}

/// 把滚动偏移钳制到 `[0, 内容高度 − 视口高度]`。
pub fn clamp_scroll(scroll: f32, content_h: f32, viewport_h: f32) -> f32 {
    let max = (content_h - viewport_h).max(0.0);
    scroll.clamp(0.0, max)
}

/// 滚动条滑块：返回 `(滑块在轨道内的偏移, 滑块高度)`。
/// 内容未超出视口时滑块占满整条轨道。
pub fn scroll_thumb(
    content_h: f32,
    viewport_h: f32,
    scroll: f32,
    track_h: f32,
    min_thumb: f32,
) -> (f32, f32) {
    if content_h <= viewport_h + 0.5 || track_h <= 0.0 {
        return (0.0, track_h.max(0.0));
    }
    let max_scroll = (content_h - viewport_h).max(1.0);
    let frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let thumb_h = (track_h * viewport_h / content_h).clamp(min_thumb.min(track_h), track_h);
    (frac * (track_h - thumb_h), thumb_h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn allowed(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    fn entry(dir: &str, name: &str, is_dir: bool) -> NavEntry {
        NavEntry::new(Path::new(dir).join(name), name.to_string(), is_dir, is_dir)
    }

    #[test]
    fn filter_keeps_dirs_and_supported_files() {
        let set = allowed(&["rs", "md"]);
        let entries = vec![
            entry("D:/p", "notes.docx", false),
            entry("D:/p", "src", true),
            entry("D:/p", "A.rs", false),
            entry("D:/p", "Makefile", false),
            entry("D:/p", "b.md", false),
        ];
        let sorted = filter_sort(entries, &set);
        let names: Vec<&str> = sorted.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["src", "A.rs", "b.md"]);
    }

    #[test]
    fn filter_is_case_insensitive_and_skips_extensionless() {
        let set = allowed(&["rs"]);
        assert!(ext_allowed(Path::new("D:/p/X.RS"), &set));
        assert!(!ext_allowed(Path::new("D:/p/Makefile"), &set));
        assert!(!ext_allowed(Path::new("D:/p/.gitignore"), &set));
        assert!(!ext_allowed(Path::new("D:/p/a.txt"), &set));
    }

    #[test]
    fn visible_rows_follow_expansion() {
        let set = allowed(&["rs"]);
        let root = Path::new("D:/p");
        let mut listings: HashMap<PathBuf, Vec<NavEntry>> = HashMap::new();
        listings.insert(
            root.to_path_buf(),
            filter_sort(
                vec![entry("D:/p", "src", true), entry("D:/p", "a.rs", false)],
                &set,
            ),
        );
        listings.insert(
            PathBuf::from("D:/p/src"),
            filter_sort(
                vec![
                    entry("D:/p/src", "inner", true),
                    entry("D:/p/src", "b.rs", false),
                ],
                &set,
            ),
        );
        let lookup = |p: &Path| listings.get(p).map(|v| v.as_slice());
        let collapsed: Vec<(usize, String)> = visible_rows(root, &HashSet::new(), &lookup)
            .into_iter()
            .map(|(d, e)| (d, e.name.clone()))
            .collect();
        assert_eq!(
            collapsed,
            vec![(0, "src".to_string()), (0, "a.rs".to_string())]
        );

        let mut expanded = HashSet::new();
        expanded.insert(PathBuf::from("D:/p/src"));
        let rows: Vec<(usize, String)> = visible_rows(root, &expanded, &lookup)
            .into_iter()
            .map(|(d, e)| (d, e.name.clone()))
            .collect();
        assert_eq!(
            rows,
            vec![
                (0, "src".to_string()),
                (1, "inner".to_string()),
                (1, "b.rs".to_string()),
                (0, "a.rs".to_string())
            ]
        );
    }

    #[test]
    fn visible_rows_skip_missing_and_nonexpandable() {
        let set = allowed(&["rs"]);
        let root = Path::new("D:/p");
        let link = NavEntry::new(PathBuf::from("D:/p/zlink"), "zlink".into(), true, false);
        let dir = entry("D:/p", "sub", true);
        let mut listings: HashMap<PathBuf, Vec<NavEntry>> = HashMap::new();
        listings.insert(
            root.to_path_buf(),
            filter_sort(vec![dir.clone(), link.clone()], &set),
        );
        // sub 已读取；link 没有读取，且 expandable=false
        listings.insert(PathBuf::from("D:/p/sub"), filter_sort(vec![entry("D:/p/sub", "x.rs", false)], &set));
        let lookup = |p: &Path| listings.get(p).map(|v| v.as_slice());
        let mut expanded = HashSet::new();
        expanded.insert(PathBuf::from("D:/p/sub"));
        expanded.insert(PathBuf::from("D:/p/zlink"));
        let rows: Vec<(usize, String)> = visible_rows(root, &expanded, &lookup)
            .into_iter()
            .map(|(d, e)| (d, e.name.clone()))
            .collect();
        assert_eq!(
            rows,
            vec![
                (0, "sub".to_string()),
                (1, "x.rs".to_string()),
                (0, "zlink".to_string())
            ]
        );

        // 完全没读过的目录：只列出根目录的直接子项。
        let empty: HashMap<PathBuf, Vec<NavEntry>> = HashMap::new();
        let no_lookup = |p: &Path| empty.get(p).map(|v| v.as_slice());
        assert!(visible_rows(root, &expanded, &no_lookup).is_empty());
    }

    #[test]
    fn parent_root_stops_at_root() {
        assert_eq!(
            parent_root(Path::new("D:/p/src")),
            Some(PathBuf::from("D:/p"))
        );
        assert_eq!(parent_root(Path::new("D:/")), None);
        // 共享根在 Windows 上 parent() 为 None；其他平台按普通路径处理，不做断言。
        #[cfg(windows)]
        {
            assert_eq!(parent_root(Path::new(r"\\server\share")), None);
            assert_eq!(
                parent_root(Path::new(r"\\server\share\dir")),
                Some(PathBuf::from(r"\\server\share"))
            );
        }
    }

    #[test]
    fn discardable_truth_table() {
        // 空的未命名文档：无论是否带未保存标记都可丢弃。
        assert!(tab_discardable(true, true, 0, true, false));
        assert!(tab_discardable(false, true, 0, false, false));
        // 有未保存修改：不可丢弃。
        assert!(!tab_discardable(true, false, 10, true, false));
        assert!(!tab_discardable(true, true, 10, false, false));
        // 已保存但编辑过（有撤销/重做历史）：不可丢弃。
        assert!(!tab_discardable(false, false, 10, true, false));
        assert!(!tab_discardable(false, false, 10, false, true));
        // 已保存且从未编辑：可丢弃。
        assert!(tab_discardable(false, false, 10, false, false));
    }

    #[test]
    fn scroll_clamps_both_ends() {
        assert_eq!(clamp_scroll(-10.0, 500.0, 100.0), 0.0);
        assert_eq!(clamp_scroll(50.0, 500.0, 100.0), 50.0);
        assert_eq!(clamp_scroll(999.0, 500.0, 100.0), 400.0);
        assert_eq!(clamp_scroll(10.0, 80.0, 100.0), 0.0);
    }

    #[test]
    fn scroll_thumb_tracks_fraction_and_min_size() {
        // 轨道 200，内容 500，视口 100 → 滑块 40。
        assert_eq!(scroll_thumb(500.0, 100.0, 0.0, 200.0, 24.0), (0.0, 40.0));
        assert_eq!(scroll_thumb(500.0, 100.0, 400.0, 200.0, 24.0), (160.0, 40.0));
        // 超出范围钳到两端。
        assert_eq!(scroll_thumb(500.0, 100.0, 999.0, 200.0, 24.0), (160.0, 40.0));
        // 内容很少时滑块不小于 min_thumb。
        assert_eq!(scroll_thumb(1000.0, 20.0, 0.0, 200.0, 24.0), (0.0, 24.0));
        // 内容未超出视口：滑块占满轨道。
        assert_eq!(scroll_thumb(80.0, 100.0, 0.0, 200.0, 24.0), (0.0, 200.0));
    }
}
