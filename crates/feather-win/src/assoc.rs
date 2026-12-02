//! Windows 文件关联：写入 HKCU\Software\Classes，让某扩展名默认由 Feather 打开，
//! 并指定该类型显示的 .ico 图标。

use std::ffi::c_void;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn io_error(code: WIN32_ERROR) -> std::io::Error {
    std::io::Error::from_raw_os_error(code.0 as i32)
}

/// 写入一个字符串值（默认值）。自动创建父键。
fn set_default_string(subkey: &str, value: &str) -> std::io::Result<()> {
    unsafe {
        let path = wide(subkey);
        let mut key = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        );
        if status.is_err() {
            return Err(io_error(status));
        }
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        let status = RegSetValueExW(key, PCWSTR::null(), 0, REG_SZ, Some(&bytes));
        let _ = RegCloseKey(key);
        if status.is_err() {
            return Err(io_error(status));
        }
    }
    Ok(())
}

fn query_default_string(subkey: &str) -> Option<String> {
    unsafe {
        let path = wide(subkey);
        let mut size = 0u32;
        let mut kind = REG_VALUE_TYPE(0);
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if status.is_err() || size < 2 {
            return None;
        }
        let mut buffer = vec![0u16; (size as usize / 2) + 1];
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            Some(&mut kind),
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        );
        if status.is_err() {
            return None;
        }
        let len = buffer
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(buffer.len());
        Some(String::from_utf16_lossy(&buffer[..len]))
    }
}

fn delete_key(subkey: &str) -> std::io::Result<()> {
    unsafe {
        let path = wide(subkey);
        let status = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()));
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(io_error(status));
        }
    }
    Ok(())
}

/// 当前扩展名（不含点）在注册表里指向的 ProgID。
pub fn association_prog_id(extension: &str) -> Option<String> {
    let ext = extension.trim_start_matches('.');
    query_default_string(&format!("Software\\Classes\\.{ext}"))
}

/// 把扩展名关联到指定 ProgID，并设置默认图标与打开命令。
pub fn apply_association(
    extension: &str,
    prog_id: &str,
    icon: &Path,
    exe: &Path,
) -> std::io::Result<()> {
    let ext = extension.trim_start_matches('.');
    if ext.is_empty() {
        return Ok(());
    }
    set_default_string(&format!("Software\\Classes\\.{ext}"), prog_id)?;
    set_default_string(
        &format!("Software\\Classes\\{prog_id}"),
        &format!("{ext} 文件"),
    )?;
    set_default_string(
        &format!("Software\\Classes\\{prog_id}\\DefaultIcon"),
        &format!("\"{}\"", icon.display()),
    )?;
    set_default_string(
        &format!("Software\\Classes\\{prog_id}\\shell\\open\\command"),
        &format!("\"{}\" \"%1\"", exe.display()),
    )?;
    Ok(())
}

/// 移除关联：只有 `.ext` 当前指向我们的 ProgID 时才删除，避免覆盖用户其它选择。
pub fn remove_association(extension: &str, prog_id: &str) -> std::io::Result<()> {
    let ext = extension.trim_start_matches('.');
    if ext.is_empty() {
        return Ok(());
    }
    if association_prog_id(ext).as_deref() == Some(prog_id) {
        delete_key(&format!("Software\\Classes\\.{ext}"))?;
    }
    delete_key(&format!("Software\\Classes\\{prog_id}"))?;
    Ok(())
}

/// 通知资源管理器刷新文件类型图标。
pub fn notify_associations_changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_and_remove_association() {
        let ext = "featherassoctest";
        let prog_id = "Feather.featherassoctest";
        let icon = std::env::temp_dir().join("feather-assoc-test.ico");
        let _ = std::fs::write(&icon, b"\0\0\x01\0");
        let exe = std::env::current_exe().unwrap();

        apply_association(ext, prog_id, &icon, &exe).expect("写入关联失败");
        assert_eq!(association_prog_id(ext).as_deref(), Some(prog_id));

        remove_association(ext, prog_id).expect("移除关联失败");
        assert_ne!(association_prog_id(ext).as_deref(), Some(prog_id));
        let _ = std::fs::remove_file(icon);
    }
}
