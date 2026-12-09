use crate::model::DriveInfo;
use crate::platform::RgbaBitmap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, MAX_PATH, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, IContextMenu, IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName,
    SHFileOperationW, SHGetFileInfoW, ShellExecuteExW, CMF_NORMAL, CMIC_MASK_UNICODE,
    CMINVOKECOMMANDINFOEX, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FO_DELETE, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, SHFILEINFOW, SHFILEOPSTRUCTW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetIconInfo, TrackPopupMenuEx, HICON,
    ICONINFO, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn path_to_wide_null(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn raw_to_hwnd(hwnd_raw: Option<isize>) -> HWND {
    match hwnd_raw {
        Some(val) if val != 0 => HWND(val as *mut c_void),
        _ => HWND(std::ptr::null_mut()),
    }
}

pub fn init_thread_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

pub fn enumerate_drives() -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root_str = format!("{}:\\", letter);
        let root_w = to_wide_null(&root_str);

        let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        let kind_label = match drive_type {
            2 => "Removable",
            3 => "Local Disk",
            4 => "Network",
            5 => "CD/DVD",
            6 => "RAM Disk",
            _ => "Drive",
        }
        .to_string();

        let mut vol_name = [0u16; MAX_PATH as usize + 1];
        let vol_ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut vol_name),
                None,
                None,
                None,
                None,
                None,
            )
            .is_ok()
        };

        let vol_str = if vol_ok {
            let len = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
            String::from_utf16_lossy(&vol_name[..len])
        } else {
            String::new()
        };

        let label = if vol_str.is_empty() {
            format!("{} ({}:)", kind_label, letter)
        } else {
            format!("{} ({}:)", vol_str, letter)
        };

        let mut total_bytes = 0u64;
        let mut free_bytes = 0u64;
        let _ = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                None,
                Some(&mut total_bytes),
                Some(&mut free_bytes),
            )
        };

        drives.push(DriveInfo {
            root: PathBuf::from(root_str),
            label,
            kind_label,
            total_bytes,
            free_bytes,
        });
    }
    drives
}

pub fn extract_shell_icon(path: &Path, is_dir: bool, size: i32) -> Option<RgbaBitmap> {
    let size_flag = if size > 24 {
        SHGFI_LARGEICON
    } else {
        SHGFI_SMALLICON
    };

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let use_real_path = is_dir || matches!(ext.as_str(), "exe" | "lnk" | "ico" | "scr" | "cur");

    let (wide_target, attrs, flags) = if use_real_path {
        let attrs = if is_dir {
            FILE_ATTRIBUTE_DIRECTORY
        } else {
            FILE_ATTRIBUTE_NORMAL
        };
        (path_to_wide_null(path), attrs, SHGFI_ICON | size_flag)
    } else {
        let dummy = if ext.is_empty() {
            "file".to_string()
        } else {
            format!("file.{}", ext)
        };
        (
            to_wide_null(&dummy),
            FILE_ATTRIBUTE_NORMAL,
            SHGFI_ICON | size_flag | SHGFI_USEFILEATTRIBUTES,
        )
    };

    extract_icon_via_shgetfileinfo(&wide_target, attrs, flags)
}

fn extract_icon_via_shgetfileinfo(
    wide_path: &[u16],
    attrs: FILE_FLAGS_AND_ATTRIBUTES,
    flags: windows::Win32::UI::Shell::SHGFI_FLAGS,
) -> Option<RgbaBitmap> {
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide_path.as_ptr()),
            attrs,
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            flags,
        );
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let hicon = shfi.hIcon;
        let bmp = hicon_to_rgba(hicon);
        let _ = DestroyIcon(hicon);
        bmp
    }
}

pub fn extract_shell_thumbnail(path: &Path, size: i32) -> Option<RgbaBitmap> {
    let wide = path_to_wide_null(path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbitmap = factory
            .GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT)
            .ok()?;
        let rgba = hbitmap_to_rgba(hbitmap);
        let _ = DeleteObject(HGDIOBJ::from(hbitmap));
        rgba
    }
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<RgbaBitmap> {
    let mut info = ICONINFO::default();
    if GetIconInfo(hicon, &mut info).is_err() {
        return None;
    }

    let result = if !info.hbmColor.is_invalid() {
        let mut rgba = hbitmap_to_rgba(info.hbmColor);
        if let Some(ref mut bmp) = rgba {
            // Some legacy Windows icons store 0 in the alpha channel and rely on hbmMask.
            let has_alpha = bmp.rgba.chunks_exact(4).any(|px| px[3] != 0);
            if !has_alpha && !info.hbmMask.is_invalid() {
                if let Some(mask_rgba) = hbitmap_to_rgba(info.hbmMask) {
                    if mask_rgba.rgba.len() == bmp.rgba.len() {
                        for (px, mpx) in bmp.rgba.chunks_exact_mut(4).zip(mask_rgba.rgba.chunks_exact(4)) {
                            px[3] = if mpx[0] == 0 { 255 } else { 0 };
                        }
                    }
                } else {
                    for px in bmp.rgba.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                }
            }
        }
        rgba
    } else {
        None
    };

    if !info.hbmColor.is_invalid() {
        let _ = DeleteObject(HGDIOBJ::from(info.hbmColor));
    }
    if !info.hbmMask.is_invalid() {
        let _ = DeleteObject(HGDIOBJ::from(info.hbmMask));
    }
    result
}

unsafe fn hbitmap_to_rgba(hbitmap: HBITMAP) -> Option<RgbaBitmap> {
    let mut bmp = BITMAP::default();
    let got = GetObjectW(
        HGDIOBJ::from(hbitmap),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut BITMAP as *mut c_void),
    );
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;

    let hdc = GetDC(None);
    if hdc.is_invalid() {
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: bmp.bmWidth,
            biHeight: -bmp.bmHeight, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = GetDIBits(
        hdc,
        hbitmap,
        0,
        height,
        Some(pixels.as_mut_ptr() as *mut c_void),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, hdc);

    if lines == 0 {
        return None;
    }

    // Windows 32-bit DIBs are BGRA; convert to RGBA for egui.
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    Some(RgbaBitmap {
        width,
        height,
        rgba: pixels,
    })
}

pub fn open_path(path: &Path, hwnd_raw: Option<isize>) -> Result<(), String> {
    let wide = path_to_wide_null(path);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: raw_to_hwnd(hwnd_raw),
        lpVerb: w!("open"),
        lpFile: PCWSTR(wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut sei) }.map_err(|e| format!("Failed to open path: {e}"))
}

pub fn open_in_system_explorer(path: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("explorer.exe");
    if path.is_file() {
        cmd.arg("/select,").arg(path);
    } else {
        cmd.arg(path);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch Explorer: {e}"))
}

pub fn show_properties(path: &Path, hwnd_raw: Option<isize>) -> Result<(), String> {
    let wide = path_to_wide_null(path);
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd: raw_to_hwnd(hwnd_raw),
        lpVerb: w!("properties"),
        lpFile: PCWSTR(wide.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut sei) }.map_err(|e| format!("Failed to show properties: {e}"))
}

pub fn show_native_context_menu(paths: &[PathBuf], hwnd_raw: Option<isize>) -> Result<(), String> {
    let Some(first) = paths.first() else {
        return Ok(());
    };
    let wide = path_to_wide_null(first);
    let hwnd = raw_to_hwnd(hwnd_raw);

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
            .map_err(|e| format!("SHCreateItemFromParsingName failed: {e}"))?;
        let ctx_menu: IContextMenu = item
            .BindToHandler(None, &BHID_SFUIObject)
            .map_err(|e| format!("BindToHandler(IContextMenu) failed: {e}"))?;

        let hmenu = CreatePopupMenu().map_err(|e| format!("CreatePopupMenu failed: {e}"))?;
        const CMD_FIRST: u32 = 1;
        const CMD_LAST: u32 = 0x7FFF;

        if let Err(e) = ctx_menu.QueryContextMenu(hmenu, 0, CMD_FIRST, CMD_LAST, CMF_NORMAL) {
            let _ = DestroyMenu(hmenu);
            return Err(format!("QueryContextMenu failed: {e}"));
        }

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        let selected = TrackPopupMenuEx(
            hmenu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );

        let cmd_id = selected.0;
        let invoke_res = if cmd_id > 0 && (cmd_id as u32) >= CMD_FIRST {
            let offset = (cmd_id as u32 - CMD_FIRST) as usize;
            let info = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: CMIC_MASK_UNICODE,
                hwnd,
                lpVerb: windows::core::PCSTR(offset as *const u8),
                lpVerbW: PCWSTR(offset as *const u16),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: pt,
                ..Default::default()
            };
            ctx_menu
                .InvokeCommand(&info as *const CMINVOKECOMMANDINFOEX as *const _)
                .map_err(|e| format!("InvokeCommand failed: {e}"))
        } else {
            Ok(())
        };

        let _ = DestroyMenu(hmenu);
        invoke_res
    }
}

pub fn move_to_recycle_bin(paths: &[PathBuf], hwnd_raw: Option<isize>) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    // SHFileOperationW requires double-null-terminated list of paths.
    use std::os::windows::ffi::OsStrExt;
    let mut wide_list: Vec<u16> = Vec::new();
    for p in paths {
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf())
        };
        let raw = abs.to_string_lossy();
        let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        wide_list.extend(std::ffi::OsStr::new(cleaned).encode_wide());
        wide_list.push(0);
    }
    wide_list.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: raw_to_hwnd(hwnd_raw),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide_list.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };

    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && !op.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else if op.fAnyOperationsAborted.as_bool() {
        Err("Recycle Bin operation was cancelled".to_string())
    } else {
        Err(format!("SHFileOperationW failed with code {code}"))
    }
}
