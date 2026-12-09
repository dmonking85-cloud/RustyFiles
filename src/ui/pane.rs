use crate::icon_cache::IconCache;
use crate::model::{
    format_size, FileEntry, PaneId, PaneState, SortColumn, TabState, ViewMode,
};
use crate::ui::UiAction;
use egui::{Color32, CornerRadius, RichText, Sense, Stroke, Vec2};
use std::path::PathBuf;

pub fn draw_pane(
    ui: &mut egui::Ui,
    pane: &mut PaneState,
    is_active: bool,
    dual_pane_enabled: bool,
    icons: &mut IconCache,
    focus_filter_requested: bool,
    focus_address_requested: bool,
    actions: &mut Vec<UiAction>,
) {
    let pane_id = pane.id;

    let frame = egui::Frame::NONE
        .fill(Color32::from_rgb(20, 23, 28))
        .stroke(Stroke::new(
            1.2,
            if is_active && dual_pane_enabled {
                Color32::from_rgb(74, 158, 255)
            } else {
                Color32::from_rgb(42, 47, 56)
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6));

    let resp = frame
        .show(ui, |ui| {
            draw_tab_strip(ui, pane, actions);
            ui.add_space(4.0);

            let tab = pane.current_tab_mut();
            draw_nav_toolbar(
                ui,
                pane_id,
                tab,
                dual_pane_enabled,
                focus_filter_requested && is_active,
                focus_address_requested && is_active,
                actions,
            );
            ui.add_space(4.0);

            if let Some(ref err) = tab.error_msg {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(64, 24, 28))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.colored_label(Color32::from_rgb(252, 165, 165), err);
                    });
                ui.add_space(4.0);
            }

            match tab.view_mode {
                ViewMode::Details => draw_details_view(ui, pane_id, tab, icons, actions),
                ViewMode::Grid => draw_grid_view(ui, pane_id, tab, icons, actions),
            }

            ui.add_space(2.0);
            draw_pane_status_bar(ui, tab);
        })
        .response;

    if resp.clicked() || ui.ui_contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
        if !is_active {
            actions.push(UiAction::FocusPane(pane_id));
        }
    }
}

fn draw_tab_strip(ui: &mut egui::Ui, pane: &mut PaneState, actions: &mut Vec<UiAction>) {
    let pane_id = pane.id;
    let active_idx = pane.active_tab;
    let tab_count = pane.tabs.len();

    egui::ScrollArea::horizontal()
        .id_salt(("tab_strip", pane_id))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (idx, tab) in pane.tabs.iter().enumerate() {
                    let selected = idx == active_idx;
                    let bg = if selected {
                        Color32::from_rgb(44, 54, 70)
                    } else {
                        Color32::from_rgb(28, 32, 39)
                    };
                    let stroke = if selected {
                        Stroke::new(1.0, Color32::from_rgb(74, 158, 255))
                    } else {
                        Stroke::new(1.0, Color32::from_rgb(44, 49, 58))
                    };

                    let tab_frame = egui::Frame::NONE
                        .fill(bg)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(egui::Margin::symmetric(8, 3));

                    tab_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let label_text = if tab.loading {
                                format!("⏳ {}", tab.title)
                            } else {
                                tab.title.clone()
                            };
                            let lbl = ui.add(
                                egui::Label::new(RichText::new(label_text).size(12.0))
                                    .sense(Sense::click()),
                            );
                            if lbl.clicked() {
                                actions.push(UiAction::FocusPane(pane_id));
                                actions.push(UiAction::SelectTab {
                                    pane: pane_id,
                                    index: idx,
                                });
                            }
                            if lbl.middle_clicked() && tab_count > 1 {
                                actions.push(UiAction::CloseTab {
                                    pane: pane_id,
                                    index: idx,
                                });
                            }

                            if tab_count > 1 {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("×").size(11.5))
                                            .frame(false),
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::CloseTab {
                                        pane: pane_id,
                                        index: idx,
                                    });
                                }
                            }
                        });
                    });
                }

                if ui
                    .small_button("+")
                    .on_hover_text("New Tab (Ctrl+T)")
                    .clicked()
                {
                    actions.push(UiAction::FocusPane(pane_id));
                    actions.push(UiAction::NewTab(pane_id));
                }
            });
        });
}

fn draw_nav_toolbar(
    ui: &mut egui::Ui,
    pane_id: PaneId,
    tab: &mut TabState,
    dual_pane_enabled: bool,
    focus_filter: bool,
    focus_address: bool,
    actions: &mut Vec<UiAction>,
) {
    if focus_address {
        tab.editing_address = true;
        tab.address_input = tab.path.to_string_lossy().to_string();
    }

    ui.horizontal(|ui| {
        if ui
            .add_enabled(tab.can_go_back(), egui::Button::new("◀"))
            .on_hover_text("Back (Alt+Left)")
            .clicked()
        {
            actions.push(UiAction::GoBack(pane_id));
        }
        if ui
            .add_enabled(tab.can_go_forward(), egui::Button::new("▶"))
            .on_hover_text("Forward (Alt+Right)")
            .clicked()
        {
            actions.push(UiAction::GoForward(pane_id));
        }
        if ui
            .add_enabled(tab.path.parent().is_some(), egui::Button::new("▲"))
            .on_hover_text("Up (Alt+Up / Backspace)")
            .clicked()
        {
            actions.push(UiAction::GoUp(pane_id));
        }
        if ui.button("↻").on_hover_text("Refresh (F5)").clicked() {
            actions.push(UiAction::Refresh(pane_id));
        }

        // Address bar / breadcrumbs
        let addr_width = (ui.available_width() - 320.0).max(160.0);
        if tab.editing_address {
            let resp = ui.add_sized(
                [addr_width, 24.0],
                egui::TextEdit::singleline(&mut tab.address_input)
                    .hint_text("Enter path..."),
            );
            if focus_address {
                resp.request_focus();
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter {
                tab.editing_address = false;
                let trimmed = tab.address_input.trim();
                if !trimmed.is_empty() {
                    actions.push(UiAction::Navigate {
                        pane: pane_id,
                        path: PathBuf::from(trimmed),
                    });
                }
            } else if esc || (resp.lost_focus() && !enter) {
                tab.editing_address = false;
                tab.address_input = tab.path.to_string_lossy().to_string();
            }
        } else {
            let bc_frame = egui::Frame::NONE
                .fill(Color32::from_rgb(28, 32, 39))
                .stroke(Stroke::new(1.0, Color32::from_rgb(52, 58, 68)))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(6, 2));

            let bc_resp = bc_frame
                .show(ui, |ui| {
                    ui.set_min_width(addr_width);
                    ui.set_max_width(addr_width);
                    ui.horizontal(|ui| {
                        let ancestors: Vec<PathBuf> = tab.path.ancestors().map(PathBuf::from).collect();
                        for (idx, anc) in ancestors.iter().rev().enumerate() {
                            if idx > 0 {
                                ui.label(
                                    RichText::new("›")
                                        .size(12.0)
                                        .color(Color32::from_rgb(120, 130, 145)),
                                );
                            }
                            let seg_name = anc
                                .file_name()
                                .and_then(|s| s.to_str())
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| anc.to_string_lossy().to_string());
                            if ui
                                .add(egui::Button::new(RichText::new(seg_name).size(12.0)).frame(false))
                                .clicked()
                            {
                                actions.push(UiAction::Navigate {
                                    pane: pane_id,
                                    path: (*anc).clone(),
                                });
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new("✎").frame(false))
                                .on_hover_text("Edit Path (Ctrl+L)")
                                .clicked()
                            {
                                tab.editing_address = true;
                                tab.address_input = tab.path.to_string_lossy().to_string();
                            }
                        });
                    });
                })
                .response
                .interact(Sense::click());

            if bc_resp.double_clicked() {
                tab.editing_address = true;
                tab.address_input = tab.path.to_string_lossy().to_string();
            }
        }

        // Instant filter + Deep recursive toggle
        let search_resp = ui.add_sized(
            [150.0, 24.0],
            egui::TextEdit::singleline(&mut tab.filter_query).hint_text("Filter / Search..."),
        );
        if focus_filter {
            search_resp.request_focus();
        }
        if search_resp.changed() {
            actions.push(UiAction::TriggerFilterChanged(pane_id));
        }

        if !tab.filter_query.is_empty() && ui.small_button("×").clicked() {
            tab.filter_query.clear();
            actions.push(UiAction::TriggerFilterChanged(pane_id));
        }

        if ui
            .selectable_label(tab.recursive_search, "Deep")
            .on_hover_text("Search recursively inside subfolders")
            .clicked()
        {
            tab.recursive_search = !tab.recursive_search;
            actions.push(UiAction::TriggerFilterChanged(pane_id));
        }

        let mode_icon = match tab.view_mode {
            ViewMode::Details => "☰",
            ViewMode::Grid => "⊞",
        };
        if ui
            .button(mode_icon)
            .on_hover_text("Toggle Details / Grid View")
            .clicked()
        {
            tab.view_mode = match tab.view_mode {
                ViewMode::Details => ViewMode::Grid,
                ViewMode::Grid => ViewMode::Details,
            };
        }

        if ui
            .selectable_label(tab.show_hidden, "👁")
            .on_hover_text("Show Hidden Files (Ctrl+H)")
            .clicked()
        {
            tab.show_hidden = !tab.show_hidden;
            tab.recompute_filter();
        }

        if dual_pane_enabled {
            if ui
                .small_button("⇄")
                .on_hover_text("Copy selected to other pane")
                .clicked()
            {
                actions.push(UiAction::CopyToOtherPane(pane_id));
            }
        }
    });
}

fn draw_details_view(
    ui: &mut egui::Ui,
    pane_id: PaneId,
    tab: &mut TabState,
    icons: &mut IconCache,
    actions: &mut Vec<UiAction>,
) {
    // Column headers
    let avail_w = ui.available_width();
    let type_w = 105.0;
    let size_w = 88.0;
    let mod_w = 132.0;
    let name_w = (avail_w - type_w - size_w - mod_w - 36.0).max(120.0);

    egui::Frame::NONE
        .fill(Color32::from_rgb(27, 31, 38))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                header_btn(ui, pane_id, tab, SortColumn::Name, "Name", name_w, actions);
                header_btn(
                    ui,
                    pane_id,
                    tab,
                    SortColumn::Extension,
                    "Type",
                    type_w,
                    actions,
                );
                header_btn(ui, pane_id, tab, SortColumn::Size, "Size", size_w, actions);
                header_btn(
                    ui,
                    pane_id,
                    tab,
                    SortColumn::Modified,
                    "Modified",
                    mod_w,
                    actions,
                );
            });
        });

    let total_rows = tab.filtered_indices.len();
    if tab.loading && total_rows == 0 {
        ui.centered_and_justified(|ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading directory...");
            });
        });
        return;
    }
    if total_rows == 0 {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("No matching items")
                    .size(13.5)
                    .color(Color32::from_rgb(130, 140, 155)),
            );
        });
        return;
    }

    let row_height = 24.0;
    let ctrl_down = ui.input(|i| i.modifiers.command);
    let shift_down = ui.input(|i| i.modifiers.shift);

    let mut pending_click: Option<(usize, PathBuf, bool)> = None;
    let mut pending_double_click: Option<(PathBuf, bool)> = None;
    let mut pending_right_click: Option<(usize, PathBuf)> = None;
    let mut open_native_shell_for: Option<Vec<PathBuf>> = None;

    egui::ScrollArea::vertical()
        .id_salt(("details_scroll", pane_id, tab.id))
        .auto_shrink([false, false])
        .show_rows(ui, row_height, total_rows, |ui, row_range| {
            for filtered_idx in row_range {
                let entry_idx = tab.filtered_indices[filtered_idx];
                let entry = &tab.entries[entry_idx];
                let is_selected = tab.selected_paths.contains(&entry.path);
                let is_focused = tab.focused_filtered_idx == Some(filtered_idx);

                let row_bg = if is_selected {
                    Color32::from_rgb(45, 76, 118)
                } else if is_focused {
                    Color32::from_rgb(35, 44, 58)
                } else if filtered_idx % 2 == 1 {
                    Color32::from_rgb(23, 27, 33)
                } else {
                    Color32::TRANSPARENT
                };

                let (rect, resp) = ui.allocate_exact_size(
                    Vec2::new(avail_w - 8.0, row_height),
                    Sense::click(),
                );

                if ui.is_rect_visible(rect) {
                    let hovered = resp.hovered();
                    let paint_bg = if is_selected {
                        row_bg
                    } else if hovered {
                        Color32::from_rgb(34, 40, 50)
                    } else {
                        row_bg
                    };
                    if paint_bg != Color32::TRANSPARENT {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(3), paint_bg);
                    }

                    let mut child_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(Vec2::new(6.0, 2.0)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );

                    // Shell icon or fallback glyph
                    if let Some(tex_id) =
                        icons.get_small_icon(&entry.path, entry.is_dir, &entry.ext_lower)
                    {
                        child_ui.add(egui::Image::from_texture(
                            egui::load::SizedTexture::new(tex_id, Vec2::new(16.0, 16.0)),
                        ));
                    } else {
                        child_ui.label(if entry.is_dir { "📁" } else { "📄" });
                    }

                    let name_color = if entry.is_hidden {
                        Color32::from_rgb(150, 160, 175)
                    } else if entry.is_dir {
                        Color32::from_rgb(235, 240, 250)
                    } else {
                        Color32::from_rgb(218, 224, 232)
                    };

                    child_ui.add_sized(
                        [name_w - 20.0, row_height - 4.0],
                        egui::Label::new(
                            RichText::new(&entry.name).size(12.5).color(name_color),
                        )
                        .truncate()
                        .selectable(false),
                    );

                    child_ui.add_sized(
                        [type_w, row_height - 4.0],
                        egui::Label::new(
                            RichText::new(&entry.type_display)
                                .size(11.5)
                                .color(Color32::from_rgb(148, 163, 184)),
                        )
                        .truncate()
                        .selectable(false),
                    );

                    child_ui.add_sized(
                        [size_w, row_height - 4.0],
                        egui::Label::new(
                            RichText::new(&entry.size_display)
                                .size(11.5)
                                .color(Color32::from_rgb(148, 163, 184)),
                        )
                        .truncate()
                        .selectable(false),
                    );

                    child_ui.add_sized(
                        [mod_w, row_height - 4.0],
                        egui::Label::new(
                            RichText::new(&entry.modified_display)
                                .size(11.5)
                                .color(Color32::from_rgb(148, 163, 184)),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }

                if resp.clicked() {
                    pending_click = Some((filtered_idx, entry.path.clone(), entry.is_dir));
                }
                if resp.double_clicked() {
                    pending_double_click = Some((entry.path.clone(), entry.is_dir));
                }
                if resp.secondary_clicked() {
                    if shift_down {
                        open_native_shell_for = Some(vec![entry.path.clone()]);
                    } else {
                        pending_right_click = Some((filtered_idx, entry.path.clone()));
                    }
                }

                resp.context_menu(|ui| {
                    draw_item_context_menu(
                        ui,
                        pane_id,
                        dual_pane_enabled_hint(true),
                        &entry.path,
                        actions,
                    );
                });
            }
        });

    apply_selection_events(
        pane_id,
        tab,
        ctrl_down,
        shift_down,
        pending_click,
        pending_double_click,
        pending_right_click,
        open_native_shell_for,
        actions,
    );
}

fn dual_pane_enabled_hint(_v: bool) -> bool {
    true
}

fn draw_grid_view(
    ui: &mut egui::Ui,
    pane_id: PaneId,
    tab: &mut TabState,
    icons: &mut IconCache,
    actions: &mut Vec<UiAction>,
) {
    let total_items = tab.filtered_indices.len();
    if total_items == 0 {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new(if tab.loading {
                    "Loading..."
                } else {
                    "No matching items"
                })
                .color(Color32::from_rgb(140, 150, 165)),
            );
        });
        return;
    }

    let tile_w = 112.0;
    let tile_h = 116.0;
    let avail_w = (ui.available_width() - 14.0).max(tile_w);
    let cols = ((avail_w / (tile_w + 8.0)).floor() as usize).max(1);
    let num_rows = total_items.div_ceil(cols);

    let ctrl_down = ui.input(|i| i.modifiers.command);
    let shift_down = ui.input(|i| i.modifiers.shift);

    let mut pending_click: Option<(usize, PathBuf, bool)> = None;
    let mut pending_double_click: Option<(PathBuf, bool)> = None;
    let mut pending_right_click: Option<(usize, PathBuf)> = None;
    let mut open_native_shell_for: Option<Vec<PathBuf>> = None;

    egui::ScrollArea::vertical()
        .id_salt(("grid_scroll", pane_id, tab.id))
        .auto_shrink([false, false])
        .show_rows(ui, tile_h, num_rows, |ui, row_range| {
            for grid_row in row_range {
                ui.horizontal(|ui| {
                    for col in 0..cols {
                        let filtered_idx = grid_row * cols + col;
                        if filtered_idx >= total_items {
                            break;
                        }
                        let entry_idx = tab.filtered_indices[filtered_idx];
                        let entry = &tab.entries[entry_idx];
                        let is_selected = tab.selected_paths.contains(&entry.path);

                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(tile_w, tile_h - 4.0),
                            Sense::click(),
                        );

                        if ui.is_rect_visible(rect) {
                            let bg = if is_selected {
                                Color32::from_rgb(45, 76, 118)
                            } else if resp.hovered() {
                                Color32::from_rgb(35, 41, 50)
                            } else {
                                Color32::from_rgb(25, 29, 36)
                            };
                            ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                            if is_selected {
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(6),
                                    Stroke::new(1.2, Color32::from_rgb(96, 165, 250)),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            let mut child_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(rect.shrink(6.0))
                                    .layout(egui::Layout::top_down(egui::Align::Center)),
                            );

                            if let Some(tex_id) =
                                icons.get_thumbnail(&entry.path, entry.is_dir, &entry.ext_lower)
                            {
                                child_ui.add(egui::Image::from_texture(
                                    egui::load::SizedTexture::new(tex_id, Vec2::new(64.0, 64.0)),
                                ));
                            } else {
                                child_ui.label(
                                    RichText::new(if entry.is_dir { "📁" } else { "📄" })
                                        .size(42.0),
                                );
                            }

                            child_ui.add_space(4.0);
                            child_ui.add(
                                egui::Label::new(RichText::new(&entry.name).size(11.5))
                                    .truncate()
                                    .selectable(false),
                            );
                        }

                        if resp.clicked() {
                            pending_click =
                                Some((filtered_idx, entry.path.clone(), entry.is_dir));
                        }
                        if resp.double_clicked() {
                            pending_double_click = Some((entry.path.clone(), entry.is_dir));
                        }
                        if resp.secondary_clicked() {
                            if shift_down {
                                open_native_shell_for = Some(vec![entry.path.clone()]);
                            } else {
                                pending_right_click = Some((filtered_idx, entry.path.clone()));
                            }
                        }
                        resp.context_menu(|ui| {
                            draw_item_context_menu(ui, pane_id, true, &entry.path, actions);
                        });
                    }
                });
            }
        });

    apply_selection_events(
        pane_id,
        tab,
        ctrl_down,
        shift_down,
        pending_click,
        pending_double_click,
        pending_right_click,
        open_native_shell_for,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn apply_selection_events(
    pane_id: PaneId,
    tab: &mut TabState,
    ctrl_down: bool,
    shift_down: bool,
    pending_click: Option<(usize, PathBuf, bool)>,
    pending_double_click: Option<(PathBuf, bool)>,
    pending_right_click: Option<(usize, PathBuf)>,
    open_native_shell_for: Option<Vec<PathBuf>>,
    actions: &mut Vec<UiAction>,
) {
    if let Some((filtered_idx, path, _is_dir)) = pending_click {
        actions.push(UiAction::FocusPane(pane_id));
        if shift_down {
            let anchor = tab.anchor_filtered_idx.unwrap_or(filtered_idx);
            let start = anchor.min(filtered_idx);
            let end = anchor.max(filtered_idx);
            if !ctrl_down {
                tab.selected_paths.clear();
            }
            for fi in start..=end {
                if let Some(&ei) = tab.filtered_indices.get(fi) {
                    if let Some(e) = tab.entries.get(ei) {
                        tab.selected_paths.insert(e.path.clone());
                    }
                }
            }
            tab.focused_filtered_idx = Some(filtered_idx);
        } else if ctrl_down {
            if tab.selected_paths.contains(&path) {
                tab.selected_paths.remove(&path);
            } else {
                tab.selected_paths.insert(path);
            }
            tab.anchor_filtered_idx = Some(filtered_idx);
            tab.focused_filtered_idx = Some(filtered_idx);
        } else {
            tab.selected_paths.clear();
            tab.selected_paths.insert(path);
            tab.anchor_filtered_idx = Some(filtered_idx);
            tab.focused_filtered_idx = Some(filtered_idx);
        }
    }

    if let Some((filtered_idx, path)) = pending_right_click {
        actions.push(UiAction::FocusPane(pane_id));
        if !tab.selected_paths.contains(&path) {
            tab.selected_paths.clear();
            tab.selected_paths.insert(path);
            tab.anchor_filtered_idx = Some(filtered_idx);
            tab.focused_filtered_idx = Some(filtered_idx);
        }
    }

    if let Some((path, is_dir)) = pending_double_click {
        actions.push(UiAction::OpenItem {
            pane: pane_id,
            path,
            is_dir,
        });
    }

    if let Some(paths) = open_native_shell_for {
        actions.push(UiAction::OpenNativeShellMenu(paths));
    }
}

fn draw_item_context_menu(
    ui: &mut egui::Ui,
    pane_id: PaneId,
    _show_dual_ops: bool,
    target_path: &PathBuf,
    actions: &mut Vec<UiAction>,
) {
    if ui.button("Open").clicked() {
        actions.push(UiAction::OpenItem {
            pane: pane_id,
            path: target_path.clone(),
            is_dir: target_path.is_dir(),
        });
        ui.close_menu();
    }
    if ui.button("Quick Look (Space)").clicked() {
        actions.push(UiAction::ToggleQuickLook);
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Copy (Ctrl+C)").clicked() {
        actions.push(UiAction::CopySelected(pane_id));
        ui.close_menu();
    }
    if ui.button("Cut (Ctrl+X)").clicked() {
        actions.push(UiAction::CutSelected(pane_id));
        ui.close_menu();
    }
    if ui.button("Paste Here (Ctrl+V)").clicked() {
        actions.push(UiAction::PasteInto(pane_id));
        ui.close_menu();
    }
    if ui.button("Copy to Other Pane (F5)").clicked() {
        actions.push(UiAction::CopyToOtherPane(pane_id));
        ui.close_menu();
    }
    if ui.button("Move to Other Pane").clicked() {
        actions.push(UiAction::MoveToOtherPane(pane_id));
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Rename (F2)").clicked() {
        actions.push(UiAction::StartRename(pane_id));
        ui.close_menu();
    }
    if ui.button("New Folder (Ctrl+Shift+N)").clicked() {
        actions.push(UiAction::StartNewFolder(pane_id));
        ui.close_menu();
    }
    if ui.button("Copy Path").clicked() {
        actions.push(UiAction::CopyPathText(target_path.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Windows Shell Menu (Shift+Right-Click)").clicked() {
        actions.push(UiAction::OpenNativeShellMenu(vec![target_path.clone()]));
        ui.close_menu();
    }
    if ui.button("Reveal in Windows Explorer").clicked() {
        actions.push(UiAction::OpenInExplorer(target_path.clone()));
        ui.close_menu();
    }
    if ui.button("Properties").clicked() {
        actions.push(UiAction::ShowProperties(target_path.clone()));
        ui.close_menu();
    }
    ui.separator();
    if ui
        .button(RichText::new("Move to Recycle Bin (Del)").color(Color32::from_rgb(251, 191, 36)))
        .clicked()
    {
        actions.push(UiAction::RequestDelete {
            pane: pane_id,
            permanent: false,
        });
        ui.close_menu();
    }
    if ui
        .button(
            RichText::new("Delete Permanently (Shift+Del)")
                .color(Color32::from_rgb(248, 113, 113)),
        )
        .clicked()
    {
        actions.push(UiAction::RequestDelete {
            pane: pane_id,
            permanent: true,
        });
        ui.close_menu();
    }
}

fn header_btn(
    ui: &mut egui::Ui,
    pane_id: PaneId,
    tab: &TabState,
    column: SortColumn,
    label: &str,
    width: f32,
    actions: &mut Vec<UiAction>,
) {
    let text = if tab.sort_column == column {
        format!("{label} {}", tab.sort_order.arrow())
    } else {
        label.to_string()
    };
    let resp = ui.add_sized(
        [width, 20.0],
        egui::Button::new(RichText::new(text).size(11.5).strong()).frame(false),
    );
    if resp.clicked() {
        actions.push(UiAction::ToggleSort { pane: pane_id, column });
    }
}

fn draw_pane_status_bar(ui: &mut egui::Ui, tab: &TabState) {
    ui.horizontal(|ui| {
        let mut msg = format!(
            "{} folders, {} files ({})",
            tab.total_dirs_visible,
            tab.total_files_visible,
            format_size(tab.total_bytes_visible)
        );
        if !tab.selected_paths.is_empty() {
            msg.push_str(&format!("  |  {} selected", tab.selected_paths.len()));
        }
        if tab.search_in_progress {
            msg.push_str("  |  Searching subfolders...");
        }
        ui.label(
            RichText::new(msg)
                .size(11.0)
                .color(Color32::from_rgb(148, 163, 184)),
        );
    });
}
