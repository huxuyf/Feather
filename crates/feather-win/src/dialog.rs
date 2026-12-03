use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, HSTRING};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
    FOS_PATHMUSTEXIST, SIGDN_FILESYSPATH, SHCreateItemFromParsingName,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn item_path(item: &IShellItem) -> Option<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        if name.is_null() {
            return None;
        }
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
        text.map(PathBuf::from)
    }
}

fn build_filters(filters: &[(&str, &str)]) -> (Vec<Vec<u16>>, Vec<Vec<u16>>, Vec<COMDLG_FILTERSPEC>) {
    let mut names = Vec::new();
    let mut specs = Vec::new();
    for (name, spec) in filters {
        names.push(wide(name));
        specs.push(wide(spec));
    }
    let specs_ref: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .zip(specs.iter())
        .map(|(n, s)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(n.as_ptr()),
            pszSpec: PCWSTR(s.as_ptr()),
        })
        .collect();
    (names, specs, specs_ref)
}

pub fn open_file_dialog(hwnd: HWND, filters: &[(&str, &str)], multi: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let Ok(dialog) = CoCreateInstance::<_, IFileOpenDialog>(
            &FileOpenDialog,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return out;
        };
        let (_names, _specs, specs_ref) = build_filters(filters);
        let _ = dialog.SetFileTypes(&specs_ref);
        let mut options = FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST;
        if multi {
            options |= FOS_ALLOWMULTISELECT;
        }
        let _ = dialog.SetOptions(options);
        if dialog.Show(hwnd).is_err() {
            return out;
        }
        if multi {
            if let Ok(items) = dialog.GetResults() {
                if let Ok(count) = items.GetCount() {
                    for i in 0..count {
                        if let Ok(item) = items.GetItemAt(i) {
                            if let Some(p) = item_path(&item) {
                                out.push(p);
                            }
                        }
                    }
                }
            }
        } else if let Ok(item) = dialog.GetResult() {
            if let Some(p) = item_path(&item) {
                out.push(p);
            }
        }
    }
    out
}

pub fn save_file_dialog(
    hwnd: HWND,
    default_name: &str,
    default_ext: &str,
    filters: &[(&str, &str)],
) -> Option<PathBuf> {
    save_file_dialog_in(hwnd, default_name, default_ext, filters, None)
}

/// 同 `save_file_dialog`，可指定对话框打开时的初始目录。
pub fn save_file_dialog_in(
    hwnd: HWND,
    default_name: &str,
    default_ext: &str,
    filters: &[(&str, &str)],
    initial_dir: Option<&Path>,
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let (_names, _specs, specs_ref) = build_filters(filters);
        let _ = dialog.SetFileTypes(&specs_ref);
        let _ = dialog.SetOptions(
            FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_OVERWRITEPROMPT,
        );
        if !default_name.is_empty() {
            let name = HSTRING::from(default_name);
            let _ = dialog.SetFileName(&name);
        }
        if !default_ext.is_empty() {
            let ext = wide(default_ext);
            let _ = dialog.SetDefaultExtension(PCWSTR(ext.as_ptr()));
        }
        if let Some(dir) = initial_dir {
            if dir.is_dir() {
                let dir_str = wide(&dir.as_os_str().to_string_lossy());
                if let Ok(item) =
                    SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(dir_str.as_ptr()), None)
                {
                    let _ = dialog.SetFolder(&item);
                }
            }
        }
        if dialog.Show(hwnd).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}
