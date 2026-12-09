use crate::file_ops::{FileOpsEngine, OpProgress, UndoAction};
use crate::model::format_size;
use egui::{Color32, RichText};

pub struct OpsBarActions {
    pub trigger_undo: bool,
    pub clear_completed: bool,
    pub cancel_job_id: Option<u64>,
}

pub fn draw_ops_bar(
    ui: &mut egui::Ui,
    jobs: &[OpProgress],
    undo_stack: &[UndoAction],
    _engine: &FileOpsEngine,
) -> OpsBarActions {
    let mut out = OpsBarActions {
        trigger_undo: false,
        clear_completed: false,
        cancel_job_id: None,
    };

    if jobs.is_empty() && undo_stack.is_empty() {
        return out;
    }

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Background Operations")
                .size(11.5)
                .strong()
                .color(Color32::from_rgb(148, 163, 184)),
        );

        if let Some(last_undo) = undo_stack.last() {
            if ui
                .small_button(format!("↩ {} (Ctrl+Z)", last_undo.description()))
                .clicked()
            {
                out.trigger_undo = true;
            }
        }

        let has_finished = jobs.iter().any(|j| j.finished);
        if has_finished {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear completed").clicked() {
                    out.clear_completed = true;
                }
            });
        }
    });

    for job in jobs.iter().rev().take(4) {
        ui.horizontal(|ui| {
            let status_icon = if let Some(ref err) = job.error {
                let _ = err;
                "❌"
            } else if job.cancelled {
                "⏹"
            } else if job.finished {
                "✅"
            } else {
                "⏳"
            };

            ui.label(RichText::new(format!("{status_icon} {}", job.label)).size(12.0));

            if !job.finished {
                let frac = if job.bytes_total > 0 {
                    (job.bytes_done as f32 / job.bytes_total as f32).clamp(0.0, 1.0)
                } else if job.files_total > 0 {
                    (job.files_done as f32 / job.files_total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                ui.add(
                    egui::ProgressBar::new(frac)
                        .desired_width(170.0)
                        .desired_height(12.0)
                        .show_percentage(),
                );
                let speed = format!("{}/s", format_size(job.bytes_per_sec as u64));
                ui.label(
                    RichText::new(format!("{} • {}", job.current_item, speed))
                        .size(11.5)
                        .color(Color32::from_rgb(156, 163, 175)),
                );
                if ui.small_button("Cancel").clicked() {
                    out.cancel_job_id = Some(job.job_id);
                }
            } else if let Some(ref err) = job.error {
                ui.label(
                    RichText::new(err)
                        .size(11.5)
                        .color(Color32::from_rgb(248, 113, 113)),
                );
            } else if job.cancelled {
                ui.label(
                    RichText::new("Cancelled")
                        .size(11.5)
                        .color(Color32::from_rgb(251, 191, 36)),
                );
            } else {
                ui.label(
                    RichText::new(format!(
                        "Done ({} item(s){})",
                        job.files_done,
                        if job.bytes_done > 0 {
                            format!(", {}", format_size(job.bytes_done))
                        } else {
                            String::new()
                        }
                    ))
                    .size(11.5)
                    .color(Color32::from_rgb(110, 231, 183)),
                );
            }
        });
    }

    out
}
