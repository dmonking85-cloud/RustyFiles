use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Extension,
    Size,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }

    pub fn arrow(self) -> &'static str {
        match self {
            Self::Ascending => "▲",
            Self::Descending => "▼",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Details,
    Grid,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub name: String,
    pub name_lower: String,
    pub path: PathBuf,
    pub ext_lower: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub size: u64,
    pub modified_secs: Option<i64>,
    pub modified_display: String,
    pub size_display: String,
    pub type_display: String,
}

impl FileEntry {
    pub fn from_metadata(path: PathBuf, name: String, meta: &std::fs::Metadata) -> Self {
        let is_dir = meta.is_dir();
        let name_lower = name.to_lowercase();
        let ext_lower = if is_dir {
            String::new()
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase())
                .unwrap_or_default()
        };

        let size = if is_dir { 0 } else { meta.len() };
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);

        let modified_display = modified_secs
            .map(format_timestamp)
            .unwrap_or_else(|| "—".to_string());

        let size_display = if is_dir {
            String::new()
        } else {
            format_size(size)
        };

        let type_display = if is_dir {
            "Folder".to_string()
        } else if ext_lower.is_empty() {
            "File".to_string()
        } else {
            format!("{} File", ext_lower.to_uppercase())
        };

        let is_hidden = is_entry_hidden(&name, meta);

        Self {
            name,
            name_lower,
            path,
            ext_lower,
            is_dir,
            is_hidden,
            size,
            modified_secs,
            modified_display,
            size_display,
            type_display,
        }
    }
}

#[cfg(windows)]
fn is_entry_hidden(name: &str, meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    let attrs = meta.file_attributes();
    (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0 || name.starts_with('.')
}

#[cfg(not(windows))]
fn is_entry_hidden(name: &str, _meta: &std::fs::Metadata) -> bool {
    name.starts_with('.')
}

pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else if b < TB {
        format!("{:.2} GB", b / GB)
    } else {
        format!("{:.2} TB", b / TB)
    }
}

pub fn format_timestamp(unix_secs: i64) -> String {
    use chrono::{DateTime, Local};
    if let Some(dt) = DateTime::from_timestamp(unix_secs, 0) {
        let local: DateTime<Local> = dt.into();
        local.format("%Y-%m-%d %H:%M").to_string()
    } else {
        "—".to_string()
    }
}

pub fn system_time_to_string(time: std::io::Result<SystemTime>) -> String {
    match time {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => format_timestamp(d.as_secs() as i64),
            Err(_) => "—".to_string(),
        },
        Err(_) => "—".to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct DriveInfo {
    pub root: PathBuf,
    pub label: String,
    pub kind_label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct QuickPlace {
    pub label: String,
    pub icon: &'static str,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneId {
    Left,
    Right,
}

#[derive(Clone, Debug)]
pub struct TabState {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub address_input: String,
    pub editing_address: bool,
    pub filter_query: String,
    pub recursive_search: bool,
    pub search_in_progress: bool,
    pub show_hidden: bool,
    pub sort_column: SortColumn,
    pub sort_order: SortOrder,
    pub view_mode: ViewMode,
    pub entries: Vec<FileEntry>,
    pub filtered_indices: Vec<usize>,
    pub selected_paths: HashSet<PathBuf>,
    pub anchor_filtered_idx: Option<usize>,
    pub focused_filtered_idx: Option<usize>,
    pub history: Vec<PathBuf>,
    pub history_idx: usize,
    pub loading: bool,
    pub active_request_id: u64,
    pub error_msg: Option<String>,
    pub total_bytes_visible: u64,
    pub total_dirs_visible: usize,
    pub total_files_visible: usize,
}

impl TabState {
    pub fn new(id: u64, path: PathBuf) -> Self {
        let title = path_display_title(&path);
        let address_input = path.to_string_lossy().to_string();
        Self {
            id,
            path: path.clone(),
            title,
            address_input,
            editing_address: false,
            filter_query: String::new(),
            recursive_search: false,
            search_in_progress: false,
            show_hidden: false,
            sort_column: SortColumn::Name,
            sort_order: SortOrder::Ascending,
            view_mode: ViewMode::Details,
            entries: Vec::new(),
            filtered_indices: Vec::new(),
            selected_paths: HashSet::new(),
            anchor_filtered_idx: None,
            focused_filtered_idx: None,
            history: vec![path],
            history_idx: 0,
            loading: true,
            active_request_id: 0,
            error_msg: None,
            total_bytes_visible: 0,
            total_dirs_visible: 0,
            total_files_visible: 0,
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.history_idx > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_idx + 1 < self.history.len()
    }

    pub fn recompute_filter(&mut self) {
        let query = self.filter_query.trim().to_lowercase();
        let tokens: Vec<&str> = query.split_whitespace().collect();

        self.filtered_indices.clear();
        let mut bytes = 0u64;
        let mut dirs = 0usize;
        let mut files = 0usize;

        for (idx, entry) in self.entries.iter().enumerate() {
            if !self.show_hidden && entry.is_hidden {
                continue;
            }
            if !tokens.is_empty() && !tokens.iter().all(|tok| entry.name_lower.contains(tok)) {
                continue;
            }
            self.filtered_indices.push(idx);
            if entry.is_dir {
                dirs += 1;
            } else {
                files += 1;
                bytes = bytes.saturating_add(entry.size);
            }
        }

        self.total_bytes_visible = bytes;
        self.total_dirs_visible = dirs;
        self.total_files_visible = files;

        if let Some(focused) = self.focused_filtered_idx {
            if focused >= self.filtered_indices.len() {
                self.focused_filtered_idx = if self.filtered_indices.is_empty() {
                    None
                } else {
                    Some(self.filtered_indices.len() - 1)
                };
            }
        }
    }

    pub fn focused_entry(&self) -> Option<&FileEntry> {
        self.focused_filtered_idx
            .and_then(|fi| self.filtered_indices.get(fi).copied())
            .and_then(|ei| self.entries.get(ei))
    }

    pub fn selected_entries_paths(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self
            .filtered_indices
            .iter()
            .filter_map(|&ei| self.entries.get(ei))
            .filter(|e| self.selected_paths.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
        if out.is_empty() {
            if let Some(focused) = self.focused_entry() {
                out.push(focused.path.clone());
            }
        }
        out
    }
}

pub struct PaneState {
    pub id: PaneId,
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
}

impl PaneState {
    pub fn new(id: PaneId, initial_tab: TabState) -> Self {
        Self {
            id,
            tabs: vec![initial_tab],
            active_tab: 0,
        }
    }

    pub fn current_tab(&self) -> &TabState {
        &self.tabs[self.active_tab.min(self.tabs.len().saturating_sub(1))]
    }

    pub fn current_tab_mut(&mut self) -> &mut TabState {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[idx]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    Copy,
    Cut,
}

#[derive(Clone, Debug)]
pub struct ClipboardState {
    pub mode: ClipboardMode,
    pub paths: Vec<PathBuf>,
}

pub fn path_display_title(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(1024 * 1024 * 5), "5.0 MB");
    }

    #[test]
    fn test_filter_tokens() {
        let mut tab = TabState::new(1, PathBuf::from("C:\\"));
        tab.entries = vec![
            FileEntry {
                name: "Report_2026_Final.pdf".into(),
                name_lower: "report_2026_final.pdf".into(),
                path: PathBuf::from("C:\\Report_2026_Final.pdf"),
                ext_lower: "pdf".into(),
                is_dir: false,
                is_hidden: false,
                size: 1024,
                modified_secs: None,
                modified_display: "—".into(),
                size_display: "1.0 KB".into(),
                type_display: "PDF File".into(),
            },
            FileEntry {
                name: ".git".into(),
                name_lower: ".git".into(),
                path: PathBuf::from("C:\\.git"),
                ext_lower: String::new(),
                is_dir: true,
                is_hidden: true,
                size: 0,
                modified_secs: None,
                modified_display: "—".into(),
                size_display: String::new(),
                type_display: "Folder".into(),
            },
        ];

        tab.filter_query = "report pdf".into();
        tab.recompute_filter();
        assert_eq!(tab.filtered_indices, vec![0]);

        tab.filter_query.clear();
        tab.show_hidden = false;
        tab.recompute_filter();
        assert_eq!(tab.filtered_indices, vec![0]);

        tab.show_hidden = true;
        tab.recompute_filter();
        assert_eq!(tab.filtered_indices, vec![0, 1]);
    }
}
