# RustyFiles — Windows 8.1 Edition

A fast, non-blocking file explorer alternative for **Windows 8.1 (x64)** written in Rust, inspired by [gelenmedya/rustyfiles](https://github.com/gelenmedya/rustyfiles).

## Why a Dedicated Windows 8.1 Build?

Upstream `rustyfiles` is built on GPUI (Zed's UI framework) and targets Windows 10/11 APIs, while modern Rust MSVC binaries emit imports not present on Windows 8.1 out of the box. This project solves both:

- **UI Renderer (`eframe` / `egui` + `glow` OpenGL):** Renders virtualized lists and thumbnail grids cleanly on Windows 8.1 without DirectX 12 or Windows 10 compositor APIs.
- **Windows 8.1 Binary Compatibility (`thunk-rs`):** Integrates **YY-Thunks** and **VC-LTL5** via `build.rs` (configured with the `win7` target profile, covering Windows 7, 8, and 8.1) and embeds `app.manifest` declaring Windows 8.1 compatibility and Per-Monitor DPI awareness.

## Implemented Features

- **Non-Blocking Directory Loader & Virtualized Lists:** Directory enumeration (`std::fs::read_dir`) and parallel sorting (`rayon`) run off the UI thread. `ScrollArea::show_rows` renders only visible rows so folders with 100,000+ entries scroll smoothly.
- **Multi-Tab Browsing & Dual-Pane Split View:** Independent tab strips per pane (`Ctrl+T`, `Ctrl+W`, middle-click close), per-tab navigation history (`Alt+Left` / `Alt+Right`), breadcrumb & editable address bar (`Ctrl+L`), and resizable dual-pane split view (`F6`, `Tab` to switch panes).
- **Instant Filter & Deep Recursive Search:** Real-time multi-token filename filtering (`Ctrl+F`) plus an optional **Deep** subfolder search toggle with streaming background results and request cancellation.
- **Quick Look Preview (`Space`):** Floating preview modal with live arrow-key tracking, asynchronous image decoding (`png`, `jpg`, `gif`, `bmp`, `webp`, `ico`, `tiff`), UTF-8/lossy text viewer, Hex dump toggle, and full file/folder metadata.
- **Background File Operations Engine + Undo (`Ctrl+Z`):** Chunked copy/move/delete/rename/mkdir workers with live throughput (MB/s), progress bars, cancellation, Windows Recycle Bin (`SHFileOperationW` `FOF_ALLOWUNDO`), permanent delete confirmation (`Shift+Del`), and an Undo stack for Rename, New Folder, Move, and Copy.
- **Windows 8.1 Shell Integration:**
  - Extension-cached & per-path system icons (`SHGetFileInfoW`) and Grid thumbnails (`IShellItemImageFactory::GetImage`) loaded on a dedicated STA COM thread.
  - Drive enumeration (`GetLogicalDrives`, `GetVolumeInformationW`, `GetDiskFreeSpaceExW`) with capacity bars in the sidebar.
  - Native Windows right-click Shell context menu (`IContextMenu` via `Shift+Right-Click` or the context menu item), native `Properties` dialog, and default app launching (`ShellExecuteExW`).

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Space` | Toggle Quick Look preview |
| `F6` | Toggle Dual-Pane Split View |
| `Tab` | Switch active pane (Dual-Pane mode) |
| `Ctrl+T` / `Ctrl+W` | New tab / Close tab |
| `Ctrl+L` | Edit path / address bar |
| `Ctrl+F` | Focus filter / search input |
| `Ctrl+H` | Toggle hidden/system files |
| `Ctrl+A` | Select all visible items |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste |
| `Ctrl+Z` | Undo last Rename, Move, Copy, or New Folder |
| `F2` | Rename selected item |
| `Ctrl+Shift+N` | Create new folder |
| `F5` / `Shift+F5` | Refresh / Copy selected to other pane |
| `Del` / `Shift+Del` | Move to Recycle Bin / Permanent Delete |
| `Shift+Right-Click` | Open native Windows Shell Context Menu |

## Building for Windows 8.1

### Option 1: GitHub Actions (Recommended)
Push this repository to GitHub. The workflow in `.github/workflows/build-win81.yml` runs on `windows-2022`, runs `cargo test`, builds `rustyfiles-win81.exe` with `thunk-rs`, and uploads `rustyfiles-win81-x64.zip` as an artifact.

### Option 2: Build Locally on Windows
Prerequisites:
- Rust (`x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools
- `curl.exe` (built into Windows 10/11) and `7z.exe` (7-Zip in `PATH`, used by `thunk-rs` to unpack YY-Thunks & VC-LTL5)

Run:
```powershell
.\scripts\build-win81.ps1
```
Or directly:
```powershell
cargo build --release --target x86_64-pc-windows-msvc
```

### Syntax-only check on non-Windows hosts
```bash
SKIP_THUNK=1 cargo check
cargo test
```
