pub mod app;
pub mod ops_bar;
pub mod pane;
pub mod preview_modal;
pub mod sidebar;

use crate::model::{PaneId, SortColumn};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum UiAction {
    FocusPane(PaneId),
    Navigate {
        pane: PaneId,
        path: PathBuf,
    },
    GoBack(PaneId),
    GoForward(PaneId),
    GoUp(PaneId),
    Refresh(PaneId),
    NewTab(PaneId),
    CloseTab {
        pane: PaneId,
        index: usize,
    },
    SelectTab {
        pane: PaneId,
        index: usize,
    },
    OpenItem {
        pane: PaneId,
        path: PathBuf,
        is_dir: bool,
    },
    ToggleSort {
        pane: PaneId,
        column: SortColumn,
    },
    TriggerFilterChanged(PaneId),
    ToggleQuickLook,
    OpenNativeShellMenu(Vec<PathBuf>),
    OpenInExplorer(PathBuf),
    ShowProperties(PathBuf),
    CopySelected(PaneId),
    CutSelected(PaneId),
    PasteInto(PaneId),
    CopyToOtherPane(PaneId),
    MoveToOtherPane(PaneId),
    StartRename(PaneId),
    StartNewFolder(PaneId),
    RequestDelete {
        pane: PaneId,
        permanent: bool,
    },
    CopyPathText(PathBuf),
}
