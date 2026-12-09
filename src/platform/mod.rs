use crate::model::{DriveInfo, QuickPlace};
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
mod windows_shell;
#[cfg(not(target_os = "windows"))]
mod fallback_shell;

#[cfg(target_os = "windows")]
use windows_shell as imp;
#[cfg(not(target_os = "windows"))]
use fallback_shell as imp;

#[derive(Clone, Debug)]
pub struct RgbaBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn init_thread_com() {
    imp::init_thread_com();
}

pub fn enumerate_drives() -> Vec<DriveInfo> {
    imp::enumerate_drives()
}

pub fn default_quick_places() -> Vec<QuickPlace> {
    let mut places = Vec::new();
    if let Some(user_dirs) = directories::UserDirs::new() {
        places.push(QuickPlace {
            label: "Home".to_string(),
            icon: "🏠",
            path: user_dirs.home_dir().to_path_buf(),
        });
        if let Some(p) = user_dirs.desktop_dir() {
            places.push(QuickPlace {
                label: "Desktop".to_string(),
                icon: "🖥",
                path: p.to_path_buf(),
            });
        }
        if let Some(p) = user_dirs.download_dir() {
            places.push(QuickPlace {
                label: "Downloads".to_string(),
                icon: "⬇",
                path: p.to_path_buf(),
            });
        }
        if let Some(p) = user_dirs.document_dir() {
            places.push(QuickPlace {
                label: "Documents".to_string(),
                icon: "📄",
                path: p.to_path_buf(),
            });
        }
        if let Some(p) = user_dirs.picture_dir() {
            places.push(QuickPlace {
                label: "Pictures".to_string(),
                icon: "🖼",
                path: p.to_path_buf(),
            });
        }
        if let Some(p) = user_dirs.audio_dir() {
            places.push(QuickPlace {
                label: "Music".to_string(),
                icon: "🎵",
                path: p.to_path_buf(),
            });
        }
        if let Some(p) = user_dirs.video_dir() {
            places.push(QuickPlace {
                label: "Videos".to_string(),
                icon: "🎬",
                path: p.to_path_buf(),
            });
        }
    }
    places
}

pub fn default_start_dir() -> PathBuf {
    if let Some(user_dirs) = directories::UserDirs::new() {
        return user_dirs.home_dir().to_path_buf();
    }
    #[cfg(target_os = "windows")]
    {
        PathBuf::from("C:\\")
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from("/")
    }
}

pub fn extract_shell_icon(path: &Path, is_dir: bool, size: i32) -> Option<RgbaBitmap> {
    imp::extract_shell_icon(path, is_dir, size)
}

pub fn extract_shell_thumbnail(path: &Path, size: i32) -> Option<RgbaBitmap> {
    imp::extract_shell_thumbnail(path, size)
}

pub fn open_path(path: &Path, hwnd_raw: Option<isize>) -> Result<(), String> {
    imp::open_path(path, hwnd_raw)
}

pub fn open_in_system_explorer(path: &Path) -> Result<(), String> {
    imp::open_in_system_explorer(path)
}

pub fn show_properties(path: &Path, hwnd_raw: Option<isize>) -> Result<(), String> {
    imp::show_properties(path, hwnd_raw)
}

pub fn show_native_context_menu(paths: &[PathBuf], hwnd_raw: Option<isize>) -> Result<(), String> {
    imp::show_native_context_menu(paths, hwnd_raw)
}

pub fn move_to_recycle_bin(paths: &[PathBuf], hwnd_raw: Option<isize>) -> Result<(), String> {
    imp::move_to_recycle_bin(paths, hwnd_raw)
}
