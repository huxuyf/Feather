//! Windows 平台封装：DPI、深色标题栏、剪贴板、文件对话框、原子保存、外部进程、IME。

pub mod assoc;
pub mod clipboard;
pub mod dialog;
pub mod fileio;
pub mod image;
pub mod ime;
pub mod process;
pub mod window;

pub use assoc::{
    apply_association, association_prog_id, notify_associations_changed, remove_association,
};
pub use clipboard::{
    clipboard_get_text, clipboard_has_text, clipboard_set_files, clipboard_set_html,
    clipboard_set_text,
};
pub use dialog::{open_file_dialog, save_file_dialog, save_file_dialog_in};
pub use fileio::atomic_write;
pub use image::{clipboard_has_image, clipboard_image_to_png};
pub use window::{
    dpi_scale, enable_dpi_awareness, foreground_is_own_process, set_dark_title_bar,
    set_dim_inactive, set_window_alpha, shell_open_url, shell_open_url_checked,
    system_prefers_dark,
};
