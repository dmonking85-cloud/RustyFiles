use crate::model::DriveInfo;
use crate::platform::RgbaBitmap;
use std::path::{Path, PathBuf};

pub fn init_thread_com() {}

pub fn enumerate_drives() -> Vec<DriveInfo> {
    vec![DriveInfo {
        root: PathBuf::from("/"),
        label: "Root (/)".to_string(),
        kind_label: "Filesystem".to_string(),
        total_bytes: 0,
        free_bytes: 0,
    }]
}

pub fn extract_shell_icon(_path: &Path, _is_dir: bool, _size: i32) -> Option<RgbaBitmap> {
    None
}

pub fn extract_shell_thumbnail(_path: &Path, _size: i32) -> Option<RgbaBitmap> {
    None
}

pub fn open_path(path: &Path, _hwnd_raw: Option<isize>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let cmd = "xdg-open";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let cmd = "xdg-open";

    std::process::Command::new(cmd)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open path: {e}"))
}

pub fn open_in_system_explorer(path: &Path) -> Result<(), String> {
    let dir = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    open_path(dir, None)
}

pub fn show_properties(_path: &Path, _hwnd_raw: Option<isize>) -> Result<(), String> {
    Err("Native Shell Properties dialog is only available on Windows".to_string())
}

pub fn show_native_context_menu(_paths: &[PathBuf], _hwnd_raw: Option<isize>) -> Result<(), String> {
    Err("Native Windows Shell context menu is only available on Windows".to_string())
}

pub fn move_to_recycle_bin(paths: &[PathBuf], _hwnd_raw: Option<isize>) -> Result<(), String> {
    for p in paths {
        if p.is_dir() {
            std::fs::remove_dir_all(p)
                .map_err(|e| format!("Failed to remove directory {}: {e}", p.display()))?;
        } else {
            std::fs::remove_file(p)
                .map_err(|e| format!("Failed to remove file {}: {e}", p.display()))?;
        }
    }
    Ok(())
}
