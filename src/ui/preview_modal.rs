use crate::model::format_size;
use crate::preview::{PreviewContent, PreviewMode, PreviewPayload};
use egui::{Color32, RichText};
use std::path::PathBuf;

pub struct QuickLookState {
    pub open: bool,
    pub mode: PreviewMode,
    pub requested_seq: u64,
    pub target_path: Option<PathBuf>,
    pub payload: Option<PreviewPayload>,
    pub image_texture: Option<(u64, egui::TextureHandle)>,
}

impl Default for QuickLookState {
    fn default() -> Self {
        Self {
            open: false,
            mode: PreviewMode::Auto,
            requested_seq: 0,
            target_path: None,
            payload: None,
            image_texture: None,
        }
    }
}

pub enum PreviewUiAction {
    None,
    Close,
    SwitchMode(PreviewMode),
    OpenExternal(PathBuf),
}

pub fn draw_quick_look_modal(
    ctx: &egui::Context,
    state: &mut QuickLookState,
) -> PreviewUiAction {
    if !state.open {
        return PreviewUiAction::None;
    }

    let mut action = PreviewUiAction::None;

    // Upload image texture on demand if payload holds decoded image pixels
    if let Some(ref payload) = state.payload {
        if let PreviewContent::Image {
            width,
            height,
            rgba,
            ..
        } = &payload.content
        {
            let needs_upload = state
                .image_texture
                .as_ref()
                .map(|(seq, _)| *seq != payload.seq)
                .unwrap_or(true);
            if needs_upload {
                let color_img = egui::ColorImage::from_rgba_unmultiplied(
                    [*width as usize, *height as usize],
                    rgba,
                );
                let tex = ctx.load_texture(
                    format!("quicklook_img_{}", payload.seq),
                    color_img,
                    egui::TextureOptions::LINEAR,
                );
                state.image_texture = Some((payload.seq, tex));
            }
        }
    }

    let title = state
        .payload
        .as_ref()
        .map(|p| format!("Quick Look — {}", p.title))
        .unwrap_or_else(|| "Quick Look".to_string());

    let mut still_open = state.open;
    egui::Window::new(title)
        .open(&mut still_open)
        .default_size([720.0, 520.0])
        .resizable(true)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            let Some(ref payload) = state.payload else {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
                return;
            };

            ui.horizontal(|ui| {
                if ui
                    .selectable_label(state.mode == PreviewMode::Auto, "Auto Preview")
                    .clicked()
                    && state.mode != PreviewMode::Auto
                {
                    action = PreviewUiAction::SwitchMode(PreviewMode::Auto);
                }
                if ui
                    .selectable_label(state.mode == PreviewMode::Hex, "Hex Dump")
                    .clicked()
                    && state.mode != PreviewMode::Hex
                {
                    action = PreviewUiAction::SwitchMode(PreviewMode::Hex);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Open Externally").clicked() {
                        action = PreviewUiAction::OpenExternal(payload.path.clone());
                    }
                    ui.label(
                        RichText::new("Space / Esc to close")
                            .size(11.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                    );
                });
            });

            ui.separator();

            ui.columns(2, |cols| {
                // Left column (wider feel via split): Preview canvas
                cols[0].set_min_height(360.0);
                match &payload.content {
                    PreviewContent::Loading => {
                        cols[0].centered_and_justified(|ui| {
                            ui.spinner();
                        });
                    }
                    PreviewContent::Image {
                        orig_width,
                        orig_height,
                        ..
                    } => {
                        if let Some((_, ref tex)) = state.image_texture {
                            let avail = cols[0].available_size();
                            let tex_size = tex.size_vec2();
                            let scale = (avail.x / tex_size.x.max(1.0))
                                .min((avail.y - 24.0).max(60.0) / tex_size.y.max(1.0))
                                .min(1.0);
                            let draw_size = tex_size * scale;
                            cols[0].vertical_centered(|ui| {
                                ui.add(egui::Image::from_texture(
                                    egui::load::SizedTexture::new(tex.id(), draw_size),
                                ));
                                ui.label(
                                    RichText::new(format!("{orig_width} × {orig_height} px"))
                                        .size(11.5)
                                        .color(Color32::from_rgb(156, 163, 175)),
                                );
                            });
                        }
                    }
                    PreviewContent::Text {
                        text,
                        truncated,
                        total_bytes,
                    } => {
                        if *truncated {
                            cols[0].label(
                                RichText::new(format!(
                                    "Showing first 256 KB of {}",
                                    format_size(*total_bytes)
                                ))
                                .size(11.0)
                                .color(Color32::from_rgb(251, 191, 36)),
                            );
                        }
                        egui::ScrollArea::both()
                            .id_salt("ql_text_scroll")
                            .max_height(400.0)
                            .show(&mut cols[0], |ui| {
                                let mut read_text = text.as_str();
                                ui.add(
                                    egui::TextEdit::multiline(&mut read_text)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(f32::INFINITY)
                                        .interactive(true),
                                );
                            });
                    }
                    PreviewContent::Hex { dump, total_bytes } => {
                        cols[0].label(
                            RichText::new(format!(
                                "Hex view (first 16 KB of {})",
                                format_size(*total_bytes)
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(148, 163, 184)),
                        );
                        egui::ScrollArea::both()
                            .id_salt("ql_hex_scroll")
                            .max_height(400.0)
                            .show(&mut cols[0], |ui| {
                                let mut read_dump = dump.as_str();
                                ui.add(
                                    egui::TextEdit::multiline(&mut read_dump)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(f32::INFINITY)
                                        .interactive(true),
                                );
                            });
                    }
                    PreviewContent::Directory {
                        dirs,
                        files,
                        immediate_bytes,
                    } => {
                        cols[0].vertical_centered(|ui| {
                            ui.add_space(40.0);
                            ui.label(RichText::new("📁").size(54.0));
                            ui.add_space(8.0);
                            ui.label(RichText::new(&payload.title).size(16.0).strong());
                            ui.add_space(4.0);
                            ui.label(format!(
                                "{dirs} folders • {files} files • {}",
                                format_size(*immediate_bytes)
                            ));
                        });
                    }
                    PreviewContent::Error(err) => {
                        cols[0].colored_label(Color32::from_rgb(248, 113, 113), err);
                    }
                }

                // Right column: Metadata inspector
                cols[1].heading("Details");
                cols[1].separator();
                egui::Grid::new("ql_meta_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .striped(true)
                    .show(&mut cols[1], |ui| {
                        for (k, v) in &payload.metadata_rows {
                            ui.label(
                                RichText::new(k)
                                    .strong()
                                    .color(Color32::from_rgb(148, 163, 184)),
                            );
                            ui.add(egui::Label::new(v).wrap());
                            ui.end_row();
                        }
                    });
            });
        });

    if !still_open {
        state.open = false;
        action = PreviewUiAction::Close;
    }

    action
}
