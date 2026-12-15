//! Projects gallery home screen shown on launch and when returning from the editor.
use std::{collections::HashMap, fs, time::Duration};

use bevy::prelude::Resource;
use bevy_egui::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, vec2,
};

use crate::{
    catalog::Catalog,
    editor::{Action, Editor},
    storage::{self, ProjectSummary},
    ui::{ACCENT, BORDER, ERROR, INK, MUTED, PAPER, SAND, TINT, WHITE, serif},
};

#[derive(Default, Resource)]
pub struct HomeState {
    projects: Vec<ProjectSummary>,
    thumbs: HashMap<String, (u64, TextureHandle)>,
    sample_thumb: Option<TextureHandle>,
    search: String,
    renders_count: usize,
    confirm_delete: Option<(String, String)>,
    loaded: bool,
}

impl HomeState {
    fn refresh(&mut self) {
        self.projects = storage::projects_dir()
            .map(|dir| storage::list_projects_in(&dir))
            .unwrap_or_default();
        self.renders_count = storage::renders_dir()
            .map(|dir| storage::count_renders_in(&dir))
            .unwrap_or(0);
        self.loaded = true;
    }

    fn load_thumbnail(
        &mut self,
        ctx: &egui::Context,
        summary: &ProjectSummary,
    ) -> Option<egui::TextureId> {
        let id = &summary.meta.id;
        let mtime = summary.preview_mtime;
        let fresh = self
            .thumbs
            .get(id)
            .is_some_and(|(cached_mtime, _)| *cached_mtime == mtime);
        if !fresh {
            if let Ok(bytes) = fs::read(&summary.preview_path)
                && let Ok(decoded) = image::load_from_memory(&bytes)
            {
                let rgba = decoded.thumbnail(640, 400).to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                let handle = ctx.load_texture(
                    format!("project_thumb/{id}/{mtime}"),
                    color,
                    egui::TextureOptions::LINEAR,
                );
                self.thumbs.insert(id.clone(), (mtime, handle));
            } else {
                self.thumbs.remove(id);
            }
        }
        self.thumbs.get(id).map(|(_, h)| h.id())
    }

    fn sample_texture(&mut self, ctx: &egui::Context, editor: &Editor) -> egui::TextureId {
        self.sample_thumb
            .get_or_insert_with(|| {
                let png = storage::render_plan_thumbnail(&editor.sample);
                let rgba = image::load_from_memory(&png)
                    .expect("sample thumbnail")
                    .to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                ctx.load_texture("sample_home_thumb", color, egui::TextureOptions::LINEAR)
            })
            .id()
    }
}

pub(crate) fn draw(
    ctx: &egui::Context,
    editor: &mut Editor,
    catalog: &mut Catalog,
    state: &mut HomeState,
) {
    if !state.loaded || editor.library_dirty {
        state.refresh();
        editor.library_dirty = false;
    }

    egui::TopBottomPanel::top("home_header")
        .exact_height(72.0)
        .frame(
            Frame::new()
                .fill(PAPER)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(Margin::symmetric(24, 10)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                let (logo, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                ui.painter().rect_filled(logo, 10, INK);
                crate::ui::draw_home_glyph(
                    ui.painter(),
                    logo.shrink(8.5),
                    Color32::from_rgb(222, 237, 211),
                );
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("Cozy Nook").font(FontId::new(30.0, serif())));
                    ui.label(
                        RichText::new("LOCAL-FIRST HOME PLANNER")
                            .size(9.5)
                            .strong()
                            .color(MUTED),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(RichText::new("+  New project").color(WHITE).strong())
                                .fill(ACCENT)
                                .min_size(vec2(120.0, 34.0)),
                        )
                        .clicked()
                    {
                        editor.perform(Action::New, Some(catalog));
                    }
                    ui.add_space(4.0);
                    if ui
                        .add(Button::new("Import…").min_size(vec2(84.0, 34.0)))
                        .on_hover_text("Import a .nook plan or a .nookbundle shareable archive")
                        .clicked()
                    {
                        editor.perform(Action::Open, Some(catalog));
                    }
                    let renders_label = if state.renders_count > 0 {
                        format!("Renders ({})", state.renders_count)
                    } else {
                        "Renders folder".into()
                    };
                    if ui
                        .add(Button::new(renders_label).min_size(vec2(100.0, 34.0)))
                        .on_hover_text("Open the folder where high-quality photo renders are saved")
                        .clicked()
                    {
                        match storage::renders_dir().and_then(|d| {
                            let _ = fs::create_dir_all(&d);
                            storage::open_path(&d)
                        }) {
                            Ok(()) => {}
                            Err(e) => editor.notify(e, true),
                        }
                    }
                });
            });
        });

    egui::TopBottomPanel::bottom("home_footer")
        .exact_height(32.0)
        .frame(
            Frame::new()
                .fill(PAPER)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(Margin::symmetric(24, 5)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                if let Some((message, error, _)) = editor
                    .status
                    .as_ref()
                    .filter(|(_, error, at)| *error || at.elapsed() < Duration::from_secs(8))
                {
                    ui.label(
                        RichText::new(message)
                            .color(if *error { ERROR } else { ACCENT })
                            .size(12.0),
                    );
                } else {
                    let count = state.projects.len();
                    let label = match count {
                        0 => "All plans save locally on your computer — no account or subscription needed.".into(),
                        1 => "1 saved project · Stored locally on your device".into(),
                        n => format!("{n} saved projects · Stored locally on your device"),
                    };
                    ui.label(RichText::new(label).color(MUTED).size(12.0));
                }
            });
        });

    egui::CentralPanel::default()
        .frame(Frame::new().fill(PAPER).inner_margin(Margin::symmetric(36, 28)))
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("home_gallery_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let max_content = avail.min(1240.0);
                    let side_pad = ((avail - max_content) * 0.5).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.vertical(|ui| {
                            ui.set_max_width(max_content);
                            gallery_contents(ctx, ui, editor, catalog, state, max_content);
                        });
                    });
                });
        });

    if let Some((del_id, del_name)) = state.confirm_delete.clone() {
        egui::Modal::new(egui::Id::new("confirm_delete_project")).show(ctx, |ui| {
            ui.label(RichText::new("Delete project?").font(FontId::new(26.0, serif())));
            ui.add_space(4.0);
            ui.label(format!(
                "“{del_name}” will be permanently removed from your local projects library."
            ));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    state.confirm_delete = None;
                }
                if ui
                    .add(Button::new(RichText::new("Delete permanently").color(WHITE)).fill(ERROR))
                    .clicked()
                {
                    match storage::projects_dir()
                        .and_then(|dir| storage::delete_local_project_in(&dir, &del_id))
                    {
                        Ok(()) => {
                            state.thumbs.remove(&del_id);
                            state.confirm_delete = None;
                            editor.library_dirty = true;
                            editor.notify(format!("Deleted “{del_name}”"), false);
                        }
                        Err(e) => {
                            state.confirm_delete = None;
                            editor.notify(e, true);
                        }
                    }
                }
            });
        });
    }
}

fn gallery_contents(
    ctx: &egui::Context,
    ui: &mut Ui,
    editor: &mut Editor,
    catalog: &mut Catalog,
    state: &mut HomeState,
    max_width: f32,
) {
    let spacing = 18.0_f32;
    let cols = ((max_width + spacing) / 300.0).floor().clamp(1.0, 4.0) as usize;
    let card_width = ((max_width - spacing * (cols.saturating_sub(1)) as f32) / cols as f32)
        .clamp(220.0, 360.0);

    if !state.projects.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Your projects").font(FontId::new(38.0, serif())));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.projects.len() >= 4 {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.search)
                            .desired_width(210.0)
                            .hint_text("Filter projects…"),
                    );
                }
            });
        });
        ui.add_space(12.0);

        let query = state.search.trim().to_lowercase();
        let filtered: Vec<ProjectSummary> = state
            .projects
            .iter()
            .filter(|p| query.is_empty() || p.meta.name.to_lowercase().contains(&query))
            .cloned()
            .collect();

        if filtered.is_empty() {
            ui.label(RichText::new("No projects match your filter.").color(MUTED));
        } else {
            let mut open_id: Option<String> = None;
            let mut duplicate_id: Option<String> = None;
            let mut export_bundle_id: Option<String> = None;
            let mut export_nook_id: Option<String> = None;
            let mut delete_req: Option<(String, String)> = None;

            for row in filtered.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    for summary in row {
                        let thumb = state.load_thumbnail(ctx, summary);
                        match project_card(ui, summary, thumb, card_width) {
                            CardAction::None => {}
                            CardAction::Open => open_id = Some(summary.meta.id.clone()),
                            CardAction::Duplicate => duplicate_id = Some(summary.meta.id.clone()),
                            CardAction::ExportBundle => {
                                export_bundle_id = Some(summary.meta.id.clone())
                            }
                            CardAction::ExportNook => {
                                export_nook_id = Some(summary.meta.id.clone())
                            }
                            CardAction::Delete => {
                                delete_req =
                                    Some((summary.meta.id.clone(), summary.meta.name.clone()))
                            }
                        }
                    }
                });
                ui.add_space(spacing);
            }

            if let Some(id) = open_id {
                editor.perform(Action::OpenLocal(id), Some(catalog));
            } else if let Some(id) = duplicate_id {
                match storage::projects_dir()
                    .and_then(|dir| storage::duplicate_local_project_in(&dir, &id))
                {
                    Ok(copy) => {
                        editor.library_dirty = true;
                        editor.notify(format!("Duplicated as “{}”", copy.meta.name), false);
                    }
                    Err(e) => editor.notify(e, true),
                }
            } else if let Some(id) = export_bundle_id {
                export_saved_project(&id, true, editor);
            } else if let Some(id) = export_nook_id {
                export_saved_project(&id, false, editor);
            } else if let Some(req) = delete_req {
                state.confirm_delete = Some(req);
            }
        }

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(16.0);
        ui.label(
            RichText::new("START SOMETHING NEW")
                .size(11.0)
                .strong()
                .color(MUTED),
        );
        ui.add_space(10.0);
    } else {
        ui.label(RichText::new("Welcome to Cozy Nook").font(FontId::new(42.0, serif())));
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Draw floor plans to scale, furnish in 3D, customize materials and lighting, and render photorealistic stills locally.",
            )
            .size(15.0)
            .color(MUTED),
        );
        ui.add_space(22.0);
    }

    let sample_tex = state.sample_texture(ctx, editor);
    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
        ui.spacing_mut().item_spacing = vec2(spacing, spacing);
        if starter_card(
            ui,
            "New blank project",
            "Start with an empty canvas and draw your own rooms from scratch.",
            None,
            card_width,
        ) {
            editor.perform(Action::New, Some(catalog));
        }
        if starter_card(
            ui,
            "The Elm Apartment (Sample)",
            "Explore a furnished two-room apartment with working lamp lighting.",
            Some(sample_tex),
            card_width,
        ) {
            editor.perform(Action::Example, Some(catalog));
        }
    });
    ui.add_space(24.0);
}

fn export_saved_project(id: &str, bundle: bool, editor: &mut Editor) {
    let loaded = storage::projects_dir()
        .and_then(|dir| Ok((dir.clone(), storage::load_local_project_in(&dir, id)?)));
    let Ok((dir, project)) = loaded else {
        editor.notify("Could not load project for export", true);
        return;
    };
    if bundle {
        let default_name = format!(
            "{}.nookbundle",
            storage::sanitize_filename(&project.name, "My floor plan")
        );
        let Some(dest) = rfd::FileDialog::new()
            .add_filter("Cozy Nook bundle", &["nookbundle"])
            .set_file_name(&default_name)
            .save_file()
            .map(|p| {
                if p.extension().is_none() {
                    p.with_extension("nookbundle")
                } else {
                    p
                }
            })
        else {
            return;
        };
        let preview = fs::read(dir.join(id).join("preview.png")).ok();
        let res = storage::libraries_dir().and_then(|libs| {
            crate::bundle::export_bundle(&project, &libs, preview.as_deref(), &dest)
        });
        match res {
            Ok(report) => editor.notify(
                format!(
                    "Exported bundle ({} custom assets included)",
                    report.embedded_count
                ),
                false,
            ),
            Err(e) => editor.notify(e, true),
        }
    } else {
        let default_name = format!(
            "{}.nook",
            storage::sanitize_filename(&project.name, "My floor plan")
        );
        let Some(dest) = rfd::FileDialog::new()
            .add_filter("Cozy Nook plan", &["nook"])
            .set_file_name(&default_name)
            .save_file()
            .map(|p| {
                if p.extension().is_none() {
                    p.with_extension("nook")
                } else {
                    p
                }
            })
        else {
            return;
        };
        match project.save(&dest) {
            Ok(()) => editor.notify(format!("Exported {}", dest.display()), false),
            Err(e) => editor.notify(e, true),
        }
    }
}

enum CardAction {
    None,
    Open,
    Duplicate,
    ExportBundle,
    ExportNook,
    Delete,
}

fn project_card(
    ui: &mut Ui,
    summary: &ProjectSummary,
    thumb: Option<egui::TextureId>,
    width: f32,
) -> CardAction {
    let mut action = CardAction::None;
    let inner_w = (width - 16.0).max(120.0);
    let img_height = (inner_w * 0.625).round();
    ui.push_id(&summary.meta.id, |ui| {
        let frame = Frame::new()
            .fill(WHITE)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0, BORDER))
            .inner_margin(Margin::same(8));
        frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                let (img_rect, img_resp) =
                    ui.allocate_exact_size(vec2(inner_w, img_height), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(img_rect, 8, SAND);
                if let Some(tex) = thumb {
                    painter.image(
                        tex,
                        img_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    painter.text(
                        img_rect.center(),
                        Align2::CENTER_CENTER,
                        "No preview",
                        FontId::proportional(13.0),
                        MUTED,
                    );
                }
                if img_resp.hovered() {
                    painter.rect_stroke(
                        img_rect,
                        8,
                        Stroke::new(2.0, ACCENT),
                        StrokeKind::Inside,
                    );
                }
                if img_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Click to open in editor")
                    .clicked()
                {
                    action = CardAction::Open;
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let title = if summary.meta.name.chars().count() > 26 {
                        format!(
                            "{}…",
                            summary.meta.name.chars().take(25).collect::<String>()
                        )
                    } else {
                        summary.meta.name.clone()
                    };
                    if ui
                        .add(
                            egui::Label::new(RichText::new(title).size(15.0).strong().color(INK))
                                .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(&summary.meta.name)
                        .clicked()
                    {
                        action = CardAction::Open;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.menu_button("⋯", |ui| {
                            if ui.button("Open").clicked() {
                                action = CardAction::Open;
                                ui.close();
                            }
                            if ui.button("Duplicate").clicked() {
                                action = CardAction::Duplicate;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Export shareable bundle (.nookbundle)…").clicked() {
                                action = CardAction::ExportBundle;
                                ui.close();
                            }
                            if ui.button("Export plan (.nook)…").clicked() {
                                action = CardAction::ExportNook;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(RichText::new("Delete…").color(ERROR)).clicked() {
                                action = CardAction::Delete;
                                ui.close();
                            }
                        });
                    });
                });

                let rooms_txt = if summary.meta.rooms == 1 {
                    "1 room".into()
                } else {
                    format!("{} rooms", summary.meta.rooms)
                };
                let area_txt = if summary.meta.area_m2 > 0.05 {
                    format!(" · {:.1} m²", summary.meta.area_m2)
                } else {
                    String::new()
                };
                let when = storage::format_relative_time(summary.meta.updated_unix);
                ui.label(
                    RichText::new(format!("{rooms_txt}{area_txt} · {when}"))
                        .size(12.0)
                        .color(MUTED),
                );
            });
        });
    });
    action
}

fn starter_card(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    thumb: Option<egui::TextureId>,
    width: f32,
) -> bool {
    let mut clicked = false;
    let inner_w = (width - 16.0).max(120.0);
    let img_height = (inner_w * 0.625).round();
    let frame = Frame::new()
        .fill(WHITE)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(Margin::same(8));
    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            let (img_rect, resp) =
                ui.allocate_exact_size(vec2(inner_w, img_height), Sense::click());
            let painter = ui.painter();
            if let Some(tex) = thumb {
                painter.rect_filled(img_rect, 8, SAND);
                painter.image(
                    tex,
                    img_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.rect_filled(img_rect, 8, TINT);
                let center = img_rect.center();
                let stroke = Stroke::new(2.2, ACCENT);
                painter.line_segment(
                    [center - vec2(18.0, 0.0), center + vec2(18.0, 0.0)],
                    stroke,
                );
                painter.line_segment(
                    [center - vec2(0.0, 18.0), center + vec2(0.0, 18.0)],
                    stroke,
                );
            }
            if resp.hovered() {
                painter.rect_stroke(img_rect, 8, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                clicked = true;
            }
            ui.add_space(8.0);
            ui.allocate_ui_with_layout(
                vec2(inner_w, 56.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_max_width(inner_w);
                    if ui
                        .add(
                            egui::Label::new(RichText::new(title).size(15.0).strong().color(INK))
                                .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        clicked = true;
                    }
                    ui.add_space(2.0);
                    ui.label(RichText::new(subtitle).size(12.0).color(MUTED));
                },
            );
        });
    });
    clicked
}
