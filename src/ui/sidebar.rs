use crate::model::{format_size, DriveInfo, PaneId, QuickPlace};
use crate::ui::UiAction;
use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};
use std::path::Path;

pub fn draw_sidebar(
    ui: &mut egui::Ui,
    active_pane: PaneId,
    current_path: &Path,
    quick_places: &[QuickPlace],
    drives: &[DriveInfo],
    refresh_drives: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("QUICK ACCESS")
                .size(11.0)
                .strong()
                .color(Color32::from_rgb(148, 163, 184)),
        );
    });
    ui.add_space(4.0);

    for place in quick_places {
        let is_active = current_path == place.path;
        let btn = egui::Button::new(
            RichText::new(format!("{}  {}", place.icon, place.label)).size(13.0),
        )
        .min_size(Vec2::new(ui.available_width(), 26.0))
        .fill(if is_active {
            Color32::from_rgb(45, 72, 112)
        } else {
            Color32::TRANSPARENT
        })
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(5));

        let resp = ui.add(btn);
        if resp.clicked() {
            actions.push(UiAction::Navigate {
                pane: active_pane,
                path: place.path.clone(),
            });
        }
    }

    ui.add_space(12.0);
    ui.separator();
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("THIS PC / DRIVES")
                .size(11.0)
                .strong()
                .color(Color32::from_rgb(148, 163, 184)),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("↻")
                .on_hover_text("Refresh drives")
                .clicked()
            {
                *refresh_drives = true;
            }
        });
    });
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("sidebar_drives")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for drive in drives {
                let is_active = current_path.starts_with(&drive.root);
                let frame = egui::Frame::NONE
                    .fill(if is_active {
                        Color32::from_rgb(38, 52, 74)
                    } else {
                        Color32::from_rgb(28, 32, 38)
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if is_active {
                            Color32::from_rgb(76, 130, 210)
                        } else {
                            Color32::from_rgb(44, 49, 58)
                        },
                    ))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(8, 6));

                let resp = frame
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("💾").size(13.0));
                            ui.label(RichText::new(&drive.label).size(12.5).strong());
                        });
                        if drive.total_bytes > 0 {
                            let used = drive.total_bytes.saturating_sub(drive.free_bytes);
                            let frac = (used as f32 / drive.total_bytes as f32).clamp(0.0, 1.0);
                            let bar_color = if frac > 0.9 {
                                Color32::from_rgb(220, 76, 76)
                            } else {
                                Color32::from_rgb(74, 158, 255)
                            };
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_height(5.0)
                                    .fill(bar_color),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} free of {}",
                                    format_size(drive.free_bytes),
                                    format_size(drive.total_bytes)
                                ))
                                .size(10.5)
                                .color(Color32::from_rgb(156, 163, 175)),
                            );
                        } else {
                            ui.label(
                                RichText::new(&drive.kind_label)
                                    .size(10.5)
                                    .color(Color32::from_rgb(156, 163, 175)),
                            );
                        }
                    })
                    .response
                    .interact(egui::Sense::click());

                if resp.clicked() {
                    actions.push(UiAction::Navigate {
                        pane: active_pane,
                        path: drive.root.clone(),
                    });
                }
                ui.add_space(4.0);
            }
        });
}
