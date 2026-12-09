use crate::file_ops::{FileOpRequest, FileOpsEngine, OpProgress, UndoAction};
use crate::fs_worker::{sort_entries, FsRequest, FsResponse, FsWorker};
use crate::icon_cache::IconCache;
use crate::model::{
    path_display_title, ClipboardMode, ClipboardState, DriveInfo, PaneId, PaneState, QuickPlace,
    SortColumn, SortOrder, TabState,
};
use crate::platform;
use crate::preview::{PreviewContent, PreviewMode, PreviewWorker};
use crate::ui::ops_bar::draw_ops_bar;
use crate::ui::pane::draw_pane;
use crate::ui::preview_modal::{draw_quick_look_modal, PreviewUiAction, QuickLookState};
use crate::ui::sidebar::draw_sidebar;
use crate::ui::UiAction;
use egui::{Color32, RichText};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashSet;
use std::path::PathBuf;

enum ModalDialog {
    None,
    Rename {
        pane: PaneId,
        target: PathBuf,
        input: String,
        just_opened: bool,
    },
    NewFolder {
        pane: PaneId,
        parent_dir: PathBuf,
        input: String,
        just_opened: bool,
    },
    ConfirmPermanentDelete {
        pane: PaneId,
        paths: Vec<PathBuf>,
    },
}

pub struct RustyFilesApp {
    left_pane: PaneState,
    right_pane: PaneState,
    active_pane: PaneId,
    dual_pane: bool,
    split_ratio: f32,
    next_tab_id: u64,

    quick_places: Vec<QuickPlace>,
    drives: Vec<DriveInfo>,
    refresh_drives_flag: bool,

    fs_worker: FsWorker,
    file_ops: FileOpsEngine,
    icon_cache: IconCache,
    preview_worker: PreviewWorker,

    jobs: Vec<OpProgress>,
    undo_stack: Vec<UndoAction>,
    clipboard: Option<ClipboardState>,
    quick_look: QuickLookState,
    modal: ModalDialog,

    toast_message: Option<(String, bool)>,
    focus_filter_pane: Option<PaneId>,
    focus_address_pane: Option<PaneId>,
}

impl RustyFilesApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_visuals(&cc.egui_ctx);

        let start_dir = platform::default_start_dir();
        let left_tab = TabState::new(1, start_dir.clone());
        let right_tab = TabState::new(2, start_dir.clone());

        let fs_worker = FsWorker::spawn(cc.egui_ctx.clone());
        let file_ops = FileOpsEngine::spawn(cc.egui_ctx.clone());
        let icon_cache = IconCache::spawn(cc.egui_ctx.clone());
        let preview_worker = PreviewWorker::spawn(cc.egui_ctx.clone());

        let mut app = Self {
            left_pane: PaneState::new(PaneId::Left, left_tab),
            right_pane: PaneState::new(PaneId::Right, right_tab),
            active_pane: PaneId::Left,
            dual_pane: false,
            split_ratio: 0.5,
            next_tab_id: 3,

            quick_places: platform::default_quick_places(),
            drives: platform::enumerate_drives(),
            refresh_drives_flag: false,

            fs_worker,
            file_ops,
            icon_cache,
            preview_worker,

            jobs: Vec::new(),
            undo_stack: Vec::new(),
            clipboard: None,
            quick_look: QuickLookState::default(),
            modal: ModalDialog::None,

            toast_message: None,
            focus_filter_pane: None,
            focus_address_pane: None,
        };

        app.request_load_current_tab(PaneId::Left);
        app
    }

    fn pane(&self, id: PaneId) -> &PaneState {
        match id {
            PaneId::Left => &self.left_pane,
            PaneId::Right => &self.right_pane,
        }
    }

    fn pane_mut(&mut self, id: PaneId) -> &mut PaneState {
        match id {
            PaneId::Left => &mut self.left_pane,
            PaneId::Right => &mut self.right_pane,
        }
    }

    fn other_pane(id: PaneId) -> PaneId {
        match id {
            PaneId::Left => PaneId::Right,
            PaneId::Right => PaneId::Left,
        }
    }

    fn request_load_current_tab(&mut self, pane_id: PaneId) {
    let req_id = self.fs_worker.next_request_id();

    let (old_request_id, tab_id, path, sort_column, sort_order) = {
        let tab = self.pane_mut(pane_id).current_tab_mut();
        let old_request_id = tab.active_request_id;

        tab.active_request_id = req_id;
        tab.loading = true;
        tab.search_in_progress = false;
        tab.error_msg = None;

        (
            old_request_id,
            tab.id,
            tab.path.clone(),
            tab.sort_column,
            tab.sort_order,
        )
    };

    if old_request_id != 0 {
        self.fs_worker.send(FsRequest::CancelRequest {
            request_id: old_request_id,
        });
    }

    self.fs_worker.send(FsRequest::LoadDir {
        pane_id,
        tab_id,
        request_id: req_id,
        path,
        sort_column,
        sort_order,
    });
}
    fn request_search_or_filter(&mut self, pane_id: PaneId) {
        let (recursive, query_empty, active_req, tab_id, path, query, sort_col, sort_ord) = {
            let tab = self.pane_mut(pane_id).current_tab_mut();
            tab.recompute_filter();
            (
                tab.recursive_search,
                tab.filter_query.trim().is_empty(),
                tab.active_request_id,
                tab.id,
                tab.path.clone(),
                tab.filter_query.clone(),
                tab.sort_column,
                tab.sort_order,
            )
        };

        if !recursive {
            return;
        }

        if active_req != 0 {
            self.fs_worker.send(FsRequest::CancelRequest {
                request_id: active_req,
            });
        }

        if query_empty {
            self.request_load_current_tab(pane_id);
            return;
        }

        let req_id = self.fs_worker.next_request_id();
        let tab = self.pane_mut(pane_id).current_tab_mut();
        tab.active_request_id = req_id;
        tab.entries.clear();
        tab.filtered_indices.clear();
        tab.loading = true;
        tab.search_in_progress = true;
        tab.error_msg = None;

        self.fs_worker.send(FsRequest::SearchRecursive {
            pane_id,
            tab_id,
            request_id: req_id,
            root: path,
            query,
            sort_column: sort_col,
            sort_order: sort_ord,
        });
    }

    fn navigate_to(&mut self, pane_id: PaneId, path: PathBuf, push_history: bool) {
        let tab = self.pane_mut(pane_id).current_tab_mut();
        tab.path = path.clone();
        tab.title = path_display_title(&path);
        tab.address_input = path.to_string_lossy().to_string();
        tab.editing_address = false;
        tab.selected_paths.clear();
        tab.anchor_filtered_idx = None;
        tab.focused_filtered_idx = None;
        tab.recursive_search = false;

        if push_history {
            if tab.history_idx + 1 < tab.history.len() {
                tab.history.truncate(tab.history_idx + 1);
            }
            if tab.history.last() != Some(&path) {
                tab.history.push(path);
                tab.history_idx = tab.history.len().saturating_sub(1);
            }
        }

        self.request_load_current_tab(pane_id);
    }

    fn refresh_dirs_matching(&mut self, affected_dirs: &[PathBuf]) {
        if affected_dirs.is_empty() {
            return;
        }
        for pane_id in [PaneId::Left, PaneId::Right] {
            let current_path = self.pane(pane_id).current_tab().path.clone();
            if affected_dirs.iter().any(|d| d == &current_path) {
                self.request_load_current_tab(pane_id);
            }
        }
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        self.icon_cache.poll(ctx);

        while let Ok(msg) = self.fs_worker.res_rx.try_recv() {
            match msg {
                FsResponse::DirLoaded {
                    pane_id,
                    tab_id,
                    request_id,
                    path: _,
                    entries,
                    error,
                } => {
                    let pane = self.pane_mut(pane_id);
                    if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if tab.active_request_id == request_id {
                            tab.entries = entries;
                            tab.loading = false;
                            tab.search_in_progress = false;
                            tab.error_msg = error;
                            tab.recompute_filter();
                        }
                    }
                }
                FsResponse::SearchBatch {
                    pane_id,
                    tab_id,
                    request_id,
                    entries,
                    done,
                    error,
                } => {
                    let pane = self.pane_mut(pane_id);
                    if let Some(tab) = pane.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if tab.active_request_id == request_id {
                            tab.entries.extend(entries);
                            if done {
                                tab.loading = false;
                                tab.search_in_progress = false;
                            }
                            if error.is_some() {
                                tab.error_msg = error;
                            }
                            tab.recompute_filter();
                        }
                    }
                }
            }
        }

        let mut dirs_to_refresh: Vec<PathBuf> = Vec::new();
        while let Ok(progress) = self.file_ops.progress_rx.try_recv() {
            if progress.finished {
                for d in &progress.affected_dirs {
                    if !dirs_to_refresh.iter().any(|x| x == d) {
                        dirs_to_refresh.push(d.clone());
                    }
                }
                if let Some(ref undo) = progress.undo_record {
                    self.undo_stack.push(undo.clone());
                    if self.undo_stack.len() > 32 {
                        self.undo_stack.remove(0);
                    }
                }
                if let Some(ref err) = progress.error {
                    self.toast_message = Some((err.clone(), true));
                }
            }

            if let Some(existing) = self.jobs.iter_mut().find(|j| j.job_id == progress.job_id) {
                *existing = progress;
            } else {
                self.jobs.push(progress);
                if self.jobs.len() > 20 {
                    if let Some(idx) = self.jobs.iter().position(|j| j.finished) {
                        self.jobs.remove(idx);
                    }
                }
            }
        }
        if !dirs_to_refresh.is_empty() {
            self.refresh_dirs_matching(&dirs_to_refresh);
        }

        while let Ok(payload) = self.preview_worker.res_rx.try_recv() {
            if payload.seq == self.quick_look.requested_seq {
                self.quick_look.payload = Some(payload);
            }
        }

        if self.refresh_drives_flag {
            self.refresh_drives_flag = false;
            self.drives = platform::enumerate_drives();
        }
    }

    fn trigger_quick_look_for_active(&mut self) {
        let target = {
            let tab = self.pane(self.active_pane).current_tab();
            tab.focused_entry()
                .map(|e| e.path.clone())
                .or_else(|| tab.selected_entries_paths().into_iter().next())
        };
        let Some(path) = target else {
            return;
        };

        self.quick_look.open = true;
        self.quick_look.target_path = Some(path.clone());
        self.quick_look.image_texture = None;
        let seq = self.preview_worker.request(path.clone(), self.quick_look.mode);
        self.quick_look.requested_seq = seq;
        if let Some(ref mut p) = self.quick_look.payload {
            p.content = PreviewContent::Loading;
        }
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context, hwnd_raw: Option<isize>) {
        // Escape closes Quick Look or Modal first
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if !matches!(self.modal, ModalDialog::None) {
                self.modal = ModalDialog::None;
                return;
            }
            if self.quick_look.open {
                self.quick_look.open = false;
                return;
            }
        }

        if !matches!(self.modal, ModalDialog::None) {
            return;
        }

        let wants_kb = ctx.wants_keyboard_input();

        let (
            ctrl,
            shift,
            alt,
            space,
            enter,
            backspace,
            f2,
            f5,
            f6,
            del,
            up,
            down,
            left,
            right,
            tab_key,
            key_t,
            key_w,
            key_l,
            key_f,
            key_h,
            key_a,
            key_c,
            key_x,
            key_v,
            key_z,
            key_n,
        ) = ctx.input(|i| {
            (
                i.modifiers.command,
                i.modifiers.shift,
                i.modifiers.alt,
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Backspace),
                i.key_pressed(egui::Key::F2),
                i.key_pressed(egui::Key::F5),
                i.key_pressed(egui::Key::F6),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Tab),
                i.key_pressed(egui::Key::T),
                i.key_pressed(egui::Key::W),
                i.key_pressed(egui::Key::L),
                i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::H),
                i.key_pressed(egui::Key::A),
                i.key_pressed(egui::Key::C),
                i.key_pressed(egui::Key::X),
                i.key_pressed(egui::Key::V),
                i.key_pressed(egui::Key::Z),
                i.key_pressed(egui::Key::N),
            )
        });

        let active = self.active_pane;

        // Global Ctrl shortcuts work even when text fields aren't targeted
        if ctrl && key_t {
            self.handle_action(UiAction::NewTab(active), ctx, hwnd_raw);
            return;
        }
        if ctrl && key_w {
            let idx = self.pane(active).active_tab;
            self.handle_action(UiAction::CloseTab { pane: active, index: idx }, ctx, hwnd_raw);
            return;
        }
        if ctrl && key_l {
            self.focus_address_pane = Some(active);
            return;
        }
        if ctrl && key_f {
            self.focus_filter_pane = Some(active);
            return;
        }
        if ctrl && key_h {
            let tab = self.pane_mut(active).current_tab_mut();
            tab.show_hidden = !tab.show_hidden;
            tab.recompute_filter();
            return;
        }
        if ctrl && shift && key_n {
            self.handle_action(UiAction::StartNewFolder(active), ctx, hwnd_raw);
            return;
        }
        if ctrl && key_z && !wants_kb {
            self.trigger_undo();
            return;
        }
        if f6 {
            self.toggle_dual_pane();
            return;
        }

        if wants_kb {
            return;
        }

        if space {
            if self.quick_look.open {
                self.quick_look.open = false;
            } else {
                self.trigger_quick_look_for_active();
            }
            return;
        }

        if ctrl && key_a {
            let tab = self.pane_mut(active).current_tab_mut();
            let all: HashSet<PathBuf> = tab
                .filtered_indices
                .iter()
                .filter_map(|&ei| tab.entries.get(ei))
                .map(|e| e.path.clone())
                .collect();
            tab.selected_paths = all;
            return;
        }
        if ctrl && key_c {
            self.handle_action(UiAction::CopySelected(active), ctx, hwnd_raw);
            return;
        }
        if ctrl && key_x {
            self.handle_action(UiAction::CutSelected(active), ctx, hwnd_raw);
            return;
        }
        if ctrl && key_v {
            self.handle_action(UiAction::PasteInto(active), ctx, hwnd_raw);
            return;
        }
        if f2 {
            self.handle_action(UiAction::StartRename(active), ctx, hwnd_raw);
            return;
        }
        if f5 {
            if self.dual_pane && shift {
                self.handle_action(UiAction::CopyToOtherPane(active), ctx, hwnd_raw);
            } else {
                self.handle_action(UiAction::Refresh(active), ctx, hwnd_raw);
            }
            return;
        }
        if del {
            self.handle_action(
                UiAction::RequestDelete {
                    pane: active,
                    permanent: shift,
                },
                ctx,
                hwnd_raw,
            );
            return;
        }
        if tab_key && self.dual_pane {
            self.active_pane = Self::other_pane(active);
            return;
        }
        if alt && left {
            self.handle_action(UiAction::GoBack(active), ctx, hwnd_raw);
            return;
        }
        if alt && right {
            self.handle_action(UiAction::GoForward(active), ctx, hwnd_raw);
            return;
        }
        if (alt && up) || backspace {
            self.handle_action(UiAction::GoUp(active), ctx, hwnd_raw);
            return;
        }
        if enter {
            let target = self
                .pane(active)
                .current_tab()
                .focused_entry()
                .map(|e| (e.path.clone(), e.is_dir));
            if let Some((path, is_dir)) = target {
                self.handle_action(
                    UiAction::OpenItem {
                        pane: active,
                        path,
                        is_dir,
                    },
                    ctx,
                    hwnd_raw,
                );
            }
            return;
        }

        if up || down {
            let moved = {
                let tab = self.pane_mut(active).current_tab_mut();
                let len = tab.filtered_indices.len();
                if len == 0 {
                    false
                } else {
                    let next = match tab.focused_filtered_idx {
                        None => 0,
                        Some(cur) => {
                            if down {
                                (cur + 1).min(len - 1)
                            } else {
                                cur.saturating_sub(1)
                            }
                        }
                    };
                    tab.focused_filtered_idx = Some(next);
                    tab.anchor_filtered_idx = Some(next);
                    if let Some(&ei) = tab.filtered_indices.get(next) {
                        if let Some(entry) = tab.entries.get(ei) {
                            tab.selected_paths.clear();
                            tab.selected_paths.insert(entry.path.clone());
                        }
                    }
                    true
                }
            };
            if moved && self.quick_look.open {
                self.trigger_quick_look_for_active();
            }
        }
    }

    fn toggle_dual_pane(&mut self) {
        self.dual_pane = !self.dual_pane;
        if self.dual_pane {
            let right_empty = self.right_pane.current_tab().entries.is_empty()
                && !self.right_pane.current_tab().loading;
            if right_empty || self.right_pane.current_tab().active_request_id == 0 {
                let left_path = self.left_pane.current_tab().path.clone();
                self.navigate_to(PaneId::Right, left_path, false);
            }
        } else {
            self.active_pane = PaneId::Left;
        }
    }

    fn trigger_undo(&mut self) {
        if let Some(action) = self.undo_stack.pop() {
            let job_id = self.file_ops.next_job_id();
            self.file_ops
                .submit(FileOpRequest::Undo { job_id, action });
        }
    }

    fn handle_action(&mut self, action: UiAction, ctx: &egui::Context, hwnd_raw: Option<isize>) {
        match action {
            UiAction::FocusPane(p) => {
                self.active_pane = p;
            }
            UiAction::Navigate { pane, path } => {
                self.navigate_to(pane, path, true);
            }
            UiAction::GoBack(pane) => {
                let prev = {
                    let tab = self.pane_mut(pane).current_tab_mut();
                    if tab.can_go_back() {
                        tab.history_idx -= 1;
                        Some(tab.history[tab.history_idx].clone())
                    } else {
                        None
                    }
                };
                if let Some(p) = prev {
                    self.navigate_to(pane, p, false);
                }
            }
            UiAction::GoForward(pane) => {
                let next = {
                    let tab = self.pane_mut(pane).current_tab_mut();
                    if tab.can_go_forward() {
                        tab.history_idx += 1;
                        Some(tab.history[tab.history_idx].clone())
                    } else {
                        None
                    }
                };
                if let Some(p) = next {
                    self.navigate_to(pane, p, false);
                }
            }
            UiAction::GoUp(pane) => {
                let parent = self
                    .pane(pane)
                    .current_tab()
                    .path
                    .parent()
                    .map(|p| p.to_path_buf());
                if let Some(p) = parent {
                    self.navigate_to(pane, p, true);
                }
            }
            UiAction::Refresh(pane) => {
                self.request_load_current_tab(pane);
            }
            UiAction::NewTab(pane) => {
                let cur_path = self.pane(pane).current_tab().path.clone();
                let tab_id = self.next_tab_id;
                self.next_tab_id += 1;
                let p = self.pane_mut(pane);
                p.tabs.push(TabState::new(tab_id, cur_path));
                p.active_tab = p.tabs.len() - 1;
                self.request_load_current_tab(pane);
            }
    UiAction::CloseTab { pane, index } => {
    let req = {
        let p = self.pane_mut(pane);

        if p.tabs.len() > 1 && index < p.tabs.len() {
            let req = p.tabs[index].active_request_id;
            p.tabs.remove(index);

            if p.active_tab >= p.tabs.len() {
                p.active_tab = p.tabs.len() - 1;
            }

            Some(req)
        } else {
            None
        }
    };

    if let Some(req) = req {
        if req != 0 {
            self.fs_worker
                .send(FsRequest::CancelRequest { request_id: req });
        }
    }
}
            UiAction::SelectTab { pane, index } => {
                let p = self.pane_mut(pane);
                if index < p.tabs.len() {
                    p.active_tab = index;
                }
            }
            UiAction::OpenItem { pane, path, is_dir } => {
                if is_dir {
                    self.navigate_to(pane, path, true);
                } else if let Err(e) = platform::open_path(&path, hwnd_raw) {
                    self.toast_message = Some((e, true));
                }
            }
            UiAction::ToggleSort { pane, column } => {
                let tab = self.pane_mut(pane).current_tab_mut();
                if tab.sort_column == column {
                    tab.sort_order = tab.sort_order.toggle();
                } else {
                    tab.sort_column = column;
                    tab.sort_order = SortOrder::Ascending;
                }
                let col = tab.sort_column;
                let ord = tab.sort_order;
                sort_entries(&mut tab.entries, col, ord);
                tab.recompute_filter();
            }
            UiAction::TriggerFilterChanged(pane) => {
                self.request_search_or_filter(pane);
            }
            UiAction::ToggleQuickLook => {
                if self.quick_look.open {
                    self.quick_look.open = false;
                } else {
                    self.trigger_quick_look_for_active();
                }
            }
            UiAction::OpenNativeShellMenu(paths) => {
                if let Err(e) = platform::show_native_context_menu(&paths, hwnd_raw) {
                    self.toast_message = Some((e, true));
                } else {
                    self.request_load_current_tab(self.active_pane);
                }
            }
            UiAction::OpenInExplorer(path) => {
                if let Err(e) = platform::open_in_system_explorer(&path) {
                    self.toast_message = Some((e, true));
                }
            }
            UiAction::ShowProperties(path) => {
                if let Err(e) = platform::show_properties(&path, hwnd_raw) {
                    self.toast_message = Some((e, true));
                }
            }
            UiAction::CopySelected(pane) => {
                let paths = self.pane(pane).current_tab().selected_entries_paths();
                if !paths.is_empty() {
                    self.toast_message = Some((
                        format!("Copied {} item(s) to clipboard", paths.len()),
                        false,
                    ));
                    self.clipboard = Some(ClipboardState {
                        mode: ClipboardMode::Copy,
                        paths,
                    });
                }
            }
            UiAction::CutSelected(pane) => {
                let paths = self.pane(pane).current_tab().selected_entries_paths();
                if !paths.is_empty() {
                    self.toast_message =
                        Some((format!("Cut {} item(s) to clipboard", paths.len()), false));
                    self.clipboard = Some(ClipboardState {
                        mode: ClipboardMode::Cut,
                        paths,
                    });
                }
            }
            UiAction::PasteInto(pane) => {
                let Some(clip) = self.clipboard.clone() else {
                    return;
                };
                let dest_dir = self.pane(pane).current_tab().path.clone();
                let is_move = clip.mode == ClipboardMode::Cut;
                let job_id = self.file_ops.next_job_id();
                self.file_ops.submit(FileOpRequest::CopyOrMove {
                    job_id,
                    sources: clip.paths,
                    dest_dir,
                    is_move,
                });
                if is_move {
                    self.clipboard = None;
                }
            }
            UiAction::CopyToOtherPane(pane) => {
                if !self.dual_pane {
                    return;
                }
                let sources = self.pane(pane).current_tab().selected_entries_paths();
                if sources.is_empty() {
                    return;
                }
                let dest_dir = self.pane(Self::other_pane(pane)).current_tab().path.clone();
                let job_id = self.file_ops.next_job_id();
                self.file_ops.submit(FileOpRequest::CopyOrMove {
                    job_id,
                    sources,
                    dest_dir,
                    is_move: false,
                });
            }
            UiAction::MoveToOtherPane(pane) => {
                if !self.dual_pane {
                    return;
                }
                let sources = self.pane(pane).current_tab().selected_entries_paths();
                if sources.is_empty() {
                    return;
                }
                let dest_dir = self.pane(Self::other_pane(pane)).current_tab().path.clone();
                let job_id = self.file_ops.next_job_id();
                self.file_ops.submit(FileOpRequest::CopyOrMove {
                    job_id,
                    sources,
                    dest_dir,
                    is_move: true,
                });
            }
            UiAction::StartRename(pane) => {
                let target = self
                    .pane(pane)
                    .current_tab()
                    .selected_entries_paths()
                    .into_iter()
                    .next();
                if let Some(path) = target {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    self.modal = ModalDialog::Rename {
                        pane,
                        target: path,
                        input: name,
                        just_opened: true,
                    };
                }
            }
            UiAction::StartNewFolder(pane) => {
                let parent_dir = self.pane(pane).current_tab().path.clone();
                self.modal = ModalDialog::NewFolder {
                    pane,
                    parent_dir,
                    input: "New Folder".to_string(),
                    just_opened: true,
                };
            }
            UiAction::RequestDelete { pane, permanent } => {
                let paths = self.pane(pane).current_tab().selected_entries_paths();
                if paths.is_empty() {
                    return;
                }
                if permanent {
                    self.modal = ModalDialog::ConfirmPermanentDelete { pane, paths };
                } else {
                    let job_id = self.file_ops.next_job_id();
                    self.file_ops.submit(FileOpRequest::Delete {
                        job_id,
                        paths,
                        permanent: false,
                        hwnd_raw,
                    });
                }
            }
            UiAction::CopyPathText(path) => {
                ctx.copy_text(path.to_string_lossy().to_string());
                self.toast_message = Some(("Copied path to clipboard".to_string(), false));
            }
        }
    }

    fn draw_modals(&mut self, ctx: &egui::Context, hwnd_raw: Option<isize>) {
        let mut close_modal = false;
        let mut pending_op: Option<FileOpRequest> = None;

        match &mut self.modal {
            ModalDialog::None => {}
            ModalDialog::Rename {
                pane: _,
                target,
                input,
                just_opened,
            } => {
                egui::Window::new("Rename Item")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(format!("Rename: {}", target.display()));
                        let resp = ui.add_sized(
                            [340.0, 24.0],
                            egui::TextEdit::singleline(input),
                        );
                        if *just_opened {
                            resp.request_focus();
                            *just_opened = false;
                        }
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if (ui.button("Rename").clicked() || enter) && !input.trim().is_empty() {
                                let job_id = self.file_ops.next_job_id();
                                pending_op = Some(FileOpRequest::Rename {
                                    job_id,
                                    src: target.clone(),
                                    new_name: input.trim().to_string(),
                                });
                                close_modal = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close_modal = true;
                            }
                        });
                    });
            }
            ModalDialog::NewFolder {
                pane: _,
                parent_dir,
                input,
                just_opened,
            } => {
                egui::Window::new("New Folder")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(format!("Create inside: {}", parent_dir.display()));
                        let resp = ui.add_sized(
                            [340.0, 24.0],
                            egui::TextEdit::singleline(input),
                        );
                        if *just_opened {
                            resp.request_focus();
                            *just_opened = false;
                        }
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if (ui.button("Create").clicked() || enter) && !input.trim().is_empty() {
                                let job_id = self.file_ops.next_job_id();
                                pending_op = Some(FileOpRequest::CreateFolder {
                                    job_id,
                                    parent_dir: parent_dir.clone(),
                                    name: input.trim().to_string(),
                                });
                                close_modal = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close_modal = true;
                            }
                        });
                    });
            }
            ModalDialog::ConfirmPermanentDelete { pane: _, paths } => {
                egui::Window::new("Confirm Permanent Delete")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.colored_label(
                            Color32::from_rgb(248, 113, 113),
                            format!(
                                "Permanently delete {} item(s)? This cannot be undone.",
                                paths.len()
                            ),
                        );
                        for p in paths.iter().take(5) {
                            ui.label(format!("• {}", p.display()));
                        }
                        if paths.len() > 5 {
                            ui.label(format!("...and {} more", paths.len() - 5));
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new("Delete Permanently")
                                        .color(Color32::from_rgb(248, 113, 113)),
                                )
                                .clicked()
                            {
                                let job_id = self.file_ops.next_job_id();
                                pending_op = Some(FileOpRequest::Delete {
                                    job_id,
                                    paths: paths.clone(),
                                    permanent: true,
                                    hwnd_raw,
                                });
                                close_modal = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close_modal = true;
                            }
                        });
                    });
            }
        }

        if let Some(op) = pending_op {
            self.file_ops.submit(op);
        }
        if close_modal {
            self.modal = ModalDialog::None;
        }
    }
}

impl eframe::App for RustyFilesApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let hwnd_raw = extract_hwnd_raw(frame);

        self.poll_workers(ctx);
        self.handle_keyboard_shortcuts(ctx, hwnd_raw);

        let mut actions: Vec<UiAction> = Vec::new();

        // Top Header Toolbar
        egui::TopBottomPanel::top("top_global_bar")
            .exact_height(36.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("🦀 RustyFiles")
                            .size(15.0)
                            .strong()
                            .color(Color32::from_rgb(248, 152, 68)),
                    );
                    ui.label(
                        RichText::new("Win8.1 Edition")
                            .size(11.0)
                            .color(Color32::from_rgb(130, 145, 165)),
                    );
                    ui.separator();

                    if ui
                        .selectable_label(self.dual_pane, "◫ Dual Pane (F6)")
                        .clicked()
                    {
                        self.toggle_dual_pane();
                    }

                    if ui
                        .selectable_label(self.quick_look.open, "👁 Quick Look (Space)")
                        .clicked()
                    {
                        actions.push(UiAction::ToggleQuickLook);
                    }

                    if ui.button("📁+ New Folder").clicked() {
                        actions.push(UiAction::StartNewFolder(self.active_pane));
                    }

                    if !self.undo_stack.is_empty()
                        && ui
                            .button("↩ Undo (Ctrl+Z)")
                            .on_hover_text(
                                self.undo_stack
                                    .last()
                                    .map(|u| u.description())
                                    .unwrap_or_default(),
                            )
                            .clicked()
                    {
                        self.trigger_undo();
                    }

                     if let Some((msg, is_err)) = self.toast_message.clone() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                self.toast_message = None;
                            } else {
                                ui.colored_label(
                                    if is_err {
                                        Color32::from_rgb(248, 113, 113)
                                    } else {
                                        Color32::from_rgb(110, 231, 183)
                                    },
                                    msg,
                                );
                            }
                        });
                    }
                }); // closes horizontal_centered
            });     // closes TopBottomPanel.show
        // Bottom Non-blocking Operations Queue Bar
        if !self.jobs.is_empty() || !self.undo_stack.is_empty() {
            egui::TopBottomPanel::bottom("bottom_ops_bar")
                .resizable(false)
                .show(ctx, |ui| {
                    let ops_act = draw_ops_bar(ui, &self.jobs, &self.undo_stack, &self.file_ops);
                    if ops_act.trigger_undo {
                        self.trigger_undo();
                    }
                    if ops_act.clear_completed {
                        self.jobs.retain(|j| !j.finished);
                    }
                    if let Some(job_id) = ops_act.cancel_job_id {
                        self.file_ops.cancel(job_id);
                    }
                });
        }

        // Left Sidebar (Quick Access + Drives)
        egui::SidePanel::left("left_sidebar")
            .default_width(215.0)
            .min_width(165.0)
            .max_width(320.0)
            .show(ctx, |ui| {
                let cur_path = self.pane(self.active_pane).current_tab().path.clone();
                draw_sidebar(
                    ui,
                    self.active_pane,
                    &cur_path,
                    &self.quick_places,
                    &self.drives,
                    &mut self.refresh_drives_flag,
                    &mut actions,
                );
            });

        // Main Single / Dual Pane Area
        let focus_filter = self.focus_filter_pane.take();
        let focus_addr = self.focus_address_pane.take();

        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.dual_pane {
                draw_pane(
                    ui,
                    &mut self.left_pane,
                    true,
                    false,
                    &mut self.icon_cache,
                    focus_filter == Some(PaneId::Left),
                    focus_addr == Some(PaneId::Left),
                    &mut actions,
                );
            } else {
                let avail = ui.available_size();
                let splitter_w = 6.0;
                let left_w = ((avail.x - splitter_w) * self.split_ratio).max(220.0);
                let right_w = (avail.x - splitter_w - left_w).max(220.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui(egui::vec2(left_w, avail.y), |ui| {
                        draw_pane(
                            ui,
                            &mut self.left_pane,
                            self.active_pane == PaneId::Left,
                            true,
                            &mut self.icon_cache,
                            focus_filter == Some(PaneId::Left),
                            focus_addr == Some(PaneId::Left),
                            &mut actions,
                        );
                    });

                    let (split_rect, split_resp) = ui.allocate_exact_size(
                        egui::vec2(splitter_w, avail.y),
                        egui::Sense::drag(),
                    );
                    if split_resp.dragged() {
                        let dx = split_resp.drag_delta().x;
                        self.split_ratio =
                            (self.split_ratio + dx / avail.x.max(1.0)).clamp(0.25, 0.75);
                    }
                    let split_color = if split_resp.hovered() || split_resp.dragged() {
                        Color32::from_rgb(74, 158, 255)
                    } else {
                        Color32::from_rgb(42, 47, 56)
                    };
                    ui.painter()
                        .rect_filled(split_rect, egui::CornerRadius::same(2), split_color);

                    ui.allocate_ui(egui::vec2(right_w, avail.y), |ui| {
                        draw_pane(
                            ui,
                            &mut self.right_pane,
                            self.active_pane == PaneId::Right,
                            true,
                            &mut self.icon_cache,
                            focus_filter == Some(PaneId::Right),
                            focus_addr == Some(PaneId::Right),
                            &mut actions,
                        );
                    });
                });
            }
        });

        // Quick Look Modal
        match draw_quick_look_modal(ctx, &mut self.quick_look) {
            PreviewUiAction::None => {}
            PreviewUiAction::Close => {
                self.quick_look.open = false;
            }
            PreviewUiAction::SwitchMode(mode) => {
                self.quick_look.mode = mode;
                if let Some(path) = self.quick_look.target_path.clone() {
                    let seq = self.preview_worker.request(path, mode);
                    self.quick_look.requested_seq = seq;
                }
            }
            PreviewUiAction::OpenExternal(path) => {
                if let Err(e) = platform::open_path(&path, hwnd_raw) {
                    self.toast_message = Some((e, true));
                }
            }
        }

        // Rename / New Folder / Permanent Delete Dialogs
        self.draw_modals(ctx, hwnd_raw);

        for act in actions {
            self.handle_action(act, ctx, hwnd_raw);
        }
    }
}

fn extract_hwnd_raw(frame: &eframe::Frame) -> Option<isize> {
    let wh = frame.window_handle().ok()?;
    match wh.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

fn configure_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    visuals.window_fill = Color32::from_rgb(22, 22, 24);
    visuals.panel_fill = Color32::from_rgb(18, 18, 20);
    visuals.extreme_bg_color = Color32::from_rgb(13, 13, 15);
    visuals.faint_bg_color = Color32::from_rgb(30, 30, 33);

    visuals.selection.bg_fill = Color32::from_rgb(50, 76, 100);
    visuals.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(88, 135, 170));

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(29, 29, 32);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 43, 47);
    visuals.widgets.active.bg_fill = Color32::from_rgb(49, 58, 67);

    ctx.set_visuals(visuals);
}
