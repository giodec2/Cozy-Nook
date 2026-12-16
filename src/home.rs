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
    sample_thumbs: [Option<TextureHandle>; 2],
    search: String,
    renders_count: usize,
    confirm_delete: Option<(String, String)>,
    drafts: Vec<crate::recovery::Draft>,
    versions: Option<Vec<std::path::PathBuf>>,
    discard_draft: Option<std::path::PathBuf>,
    loaded: bool,
}

impl HomeState {
    fn refresh(&mut self) {
        self.projects = storage::projects_dir()
            .map(|dir| storage::list_projects_in(&dir))
            .unwrap_or_default();
        if self.projects.is_empty() {
            self.search.clear();
        }
        self.renders_count = storage::renders_dir()
            .map(|dir| storage::count_renders_in(&dir))
            .unwrap_or(0);
        self.drafts = storage::recovery_dir()
            .map(|dir| crate::recovery::list(&dir))
            .unwrap_or_default();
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

    fn sample_texture(&mut self, ctx: &egui::Context, index: usize) -> egui::TextureId {
        self.sample_thumbs[index]
            .get_or_insert_with(|| {
                let bytes = if index == 0 {
                    include_bytes!("../assets/starters/elm.jpg").as_slice()
                } else {
                    include_bytes!("../assets/starters/linden.jpg").as_slice()
                };
                let img = image::load_from_memory(bytes)
                    .expect("bundled cover")
                    .to_rgb8();
                let pixels = egui::ColorImage::from_rgb(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                ctx.load_texture(
                    format!("starter-{index}"),
                    pixels,
                    egui::TextureOptions::LINEAR,
                )
            })
            .id()
    }
}

pub(crate) fn draw(
    ctx: &egui::Context,
    editor: &mut Editor,
    catalog: &mut Catalog,
    state: &mut HomeState,
    photo: &crate::photo::PhotoJob,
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
                        .add(Button::new("Import project…").min_size(vec2(84.0, 34.0)))
                        .on_hover_text("Import a .nook plan or a .nookbundle shareable archive")
                        .clicked()
                    {
                        editor.perform(Action::Open, Some(catalog));
                    }
                    let renders_label = if state.renders_count > 0 {
                        format!("Renders ({})", state.renders_count)
                    } else {
                        "Renders".into()
                    };
                    if ui
                        .add(Button::new(renders_label).min_size(vec2(100.0, 34.0)))
                        .on_hover_text("Browse saved renders")
                        .clicked()
                    {
                        editor.gallery.open();
                    }
                    editor.mcp.button(ui);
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
                if photo.busy() {
                    if let Ok(progress) = photo.progress.lock() {
                        progress.draw(ui);
                    }
                    if ui.small_button("Cancel render").clicked() {
                        photo.cancel();
                    }
                } else if let Some((message, error, _)) = editor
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
                        0 => "Drop a plan, image or model here. Projects and renders stay on this computer.".into(),
                        1 => "1 saved project · Stored locally on your device".into(),
                        n => format!("{n} saved projects · Stored locally on your device"),
                    };
                    ui.label(RichText::new(label).color(MUTED).size(12.0));
                }
            });
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(PAPER)
                .inner_margin(Margin::symmetric(36, 24)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("home_gallery_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    let max_content = (avail - 16.).min(1140.0);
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

    if let Some(path) = state.discard_draft.clone() {
        egui::Modal::new(egui::Id::new("discard_draft")).show(ctx, |ui| {
            ui.heading("Discard recovery copy?");
            ui.label("Your last saved project will stay in Projects.");
            ui.horizontal(|ui| {
                if ui.button("Keep").clicked() {
                    state.discard_draft = None;
                }
                if ui.button(RichText::new("Discard").color(ERROR)).clicked() {
                    if let Err(e) = fs::remove_file(path) {
                        editor.notify(e.to_string(), true);
                    }
                    state.discard_draft = None;
                    editor.library_dirty = true;
                }
            });
        });
    }
    if let Some(paths) = &state.versions {
        let response = egui::Modal::new(egui::Id::new("project_versions")).show(ctx, |ui| {
            ui.set_width(390.);
            ui.label(RichText::new("Previous versions").font(FontId::new(28., serif())));
            ui.label("Open a copy to keep the current project intact.");
            ui.separator();
            if paths.is_empty() {
                ui.label("Save a change to create the first backup.");
            }
            for (i, path) in paths.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{}  ·  {}",
                        if i == 0 {
                            "Latest backup".into()
                        } else {
                            format!("Backup {}", i + 1)
                        },
                        storage::format_relative_time(storage::file_mtime(path))
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Open copy").clicked() {
                            editor.open_plan_copy(path, Some("previous version"));
                            ui.close();
                        }
                    });
                });
            }
            ui.separator();
            if ui.button("Close").clicked() {
                ui.close();
            }
        });
        if response.should_close() || editor.screen == crate::editor::Screen::Editor {
            state.versions = None;
        }
    }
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
    let card_width =
        ((max_width - spacing * (cols.saturating_sub(1)) as f32) / cols as f32).clamp(220.0, 360.0);

    for draft in &state.drafts {
        Frame::new()
            .fill(TINT)
            .corner_radius(10)
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width((card_width + spacing) * cols as f32 - spacing - 28.);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("UNSAVED CHANGES")
                                .strong()
                                .size(11.)
                                .color(ACCENT),
                        );
                        ui.add_sized(
                            [max_width.min(480.) - 40., 22.],
                            egui::Label::new(format!(
                                "{} · {}",
                                draft.name,
                                storage::format_relative_time(draft.saved)
                            ))
                            .truncate(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Recover copy").clicked() {
                            editor.open_plan_copy(&draft.path, Some("recovered"));
                            if editor.screen == crate::editor::Screen::Editor
                                && editor.local_id.is_some()
                                && let Err(e) = fs::remove_file(&draft.path)
                            {
                                editor.notify(
                                    format!("Recovered. Could not clear the backup. {e}"),
                                    true,
                                );
                            }
                        }
                        if ui.button("Discard…").clicked() {
                            state.discard_draft = Some(draft.path.clone());
                        }
                    });
                });
            });
        ui.add_space(12.);
    }
    if !state.projects.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Your projects").font(FontId::new(38.0, serif())));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if state.projects.len() >= 4 || !state.search.is_empty() {
                    if !state.search.is_empty() && ui.small_button("Clear").clicked() {
                        state.search.clear();
                    }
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
                        let visible = ui.is_rect_visible(Rect::from_min_size(
                            ui.next_widget_position(),
                            vec2(card_width, card_width + 100.),
                        ));
                        let thumb = if visible {
                            state.load_thumbnail(ctx, summary)
                        } else {
                            None
                        };
                        match project_card(ui, summary, thumb, card_width) {
                            CardAction::None => {}
                            CardAction::Open => open_id = Some(summary.meta.id.clone()),
                            CardAction::Versions => match storage::projects_dir() {
                                Ok(root) => {
                                    state.versions =
                                        Some(storage::version_paths(&root.join(&summary.meta.id)))
                                }
                                Err(e) => editor.notify(e, true),
                            },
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
    }
    let pair = (max_width - spacing) * 0.5;
    let compact = ctx.content_rect().height() < 750.;
    let photos = if compact {
        180.
    } else {
        ((ctx.content_rect().height() - 504.) * 0.87)
            .max(236.)
            .min(pair * 0.65)
    };
    ui.label(RichText::new("Start a project").font(FontId::new(39., serif())));
    ui.add_space(5.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = spacing;
        if start_button(ui, pair, false) {
            editor.perform(Action::New, Some(catalog));
        }
        if start_button(ui, pair, true) {
            crate::blueprint::import(editor);
        }
    });
    ui.add_space(if compact { 6. } else { 24. });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Explore a sample").font(FontId::new(32., serif())));
        ui.add_space(12.);
        ui.label(
            RichText::new("Open a copy and make it your own.")
                .size(14.)
                .color(MUTED),
        );
    });
    ui.add_space(5.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = spacing;
        if sample_card(
            ui,
            state.sample_texture(ctx, 0),
            pair,
            photos,
            "The Elm Apartment",
            "Single floor   ·   Furniture, surfaces and lighting",
        ) {
            editor.perform(Action::Example, Some(catalog));
        }
        if sample_card(
            ui,
            state.sample_texture(ctx, 1),
            pair,
            photos,
            "Linden House",
            "Two floors   ·   Stairs, roof, garden and pool",
        ) {
            editor.perform(Action::House, Some(catalog));
        }
    });
    ui.add_space(24.0);
}

fn export_saved_project(id: &str, bundle: bool, editor: &mut Editor) {
    let loaded = storage::projects_dir().and_then(|dir| storage::load_local_project_in(&dir, id));
    let Ok(project) = loaded else {
        editor.notify("Could not load project for export", true);
        return;
    };
    if bundle {
        editor.share_project(project, Some(id));
    } else {
        let Some(dest) = editor.export_destination(&project.name, "Cozy Nook plan", "nook") else {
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
    Versions,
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
                    painter.rect_stroke(img_rect, 8, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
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
                        ui.menu_button("…", |ui| {
                            if ui.button("Open").clicked() {
                                action = CardAction::Open;
                                ui.close();
                            }
                            if ui.button("Previous versions…").clicked() {
                                action = CardAction::Versions;
                                ui.close();
                            }
                            if ui.button("Duplicate").clicked() {
                                action = CardAction::Duplicate;
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .button("Export shareable bundle (.nookbundle)…")
                                .clicked()
                            {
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

fn start_button(ui: &mut Ui, width: f32, trace: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(width, 86.), Sense::click());
    let accent = if trace {
        Color32::from_rgb(63, 103, 127)
    } else {
        ACCENT
    };
    let painter = ui.painter();
    painter.rect(
        r,
        12,
        WHITE,
        Stroke::new(1.0, if response.hovered() { accent } else { BORDER }),
        StrokeKind::Inside,
    );
    let dot = Rect::from_center_size(r.left_center() + vec2(43., 0.), vec2(48., 48.));
    painter.rect_filled(
        dot,
        12,
        if trace {
            Color32::from_rgb(229, 240, 244)
        } else {
            TINT
        },
    );
    let centre = dot.center();
    if trace {
        let rect = dot.shrink(12.);
        painter.rect_stroke(rect, 3, Stroke::new(1.8, accent), StrokeKind::Inside);
        painter.add(egui::Shape::line(
            vec![
                rect.left_bottom() - vec2(-1., 7.),
                centre - vec2(5., 2.),
                centre + vec2(1., 4.),
                centre + vec2(5., 1.),
                rect.right_bottom() - vec2(1., 5.),
            ],
            Stroke::new(1.7, accent),
        ));
        painter.circle_filled(centre + vec2(4., -5.), 2.5, accent);
    } else {
        for d in [vec2(11., 0.), vec2(0., 11.)] {
            painter.line_segment([centre - d, centre + d], Stroke::new(2., accent));
        }
    }
    let at = r.left_center() + vec2(84., 0.);
    let (name, subtitle) = if trace {
        (
            "Trace a floor plan",
            "Scale a PNG or JPEG and trace its walls",
        )
    } else {
        ("Draw a new plan", "Start with a blank grid and a room tool")
    };
    painter.text(
        at - vec2(0., 11.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(17.),
        INK,
    );
    painter.text(
        at + vec2(0., 13.),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(13.),
        MUTED,
    );
    painter.text(
        r.right_center() - vec2(22., 0.),
        Align2::CENTER_CENTER,
        "›",
        FontId::proportional(26.),
        accent,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn sample_card(
    ui: &mut Ui,
    tex: egui::TextureId,
    width: f32,
    height: f32,
    name: &str,
    details: &str,
) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(width, height + 76.), Sense::click());
    let painter = ui.painter();
    painter.rect(
        r,
        14,
        WHITE,
        Stroke::new(
            if response.hovered() { 1.7 } else { 1. },
            if response.hovered() { ACCENT } else { BORDER },
        ),
        StrokeKind::Inside,
    );
    let image = Rect::from_min_size(r.min + vec2(7., 7.), vec2(width - 14., height - 7.));
    let aspect = image.width() / image.height();
    let uv = Rect::from_center_size(
        egui::pos2(0.5, 0.5),
        vec2((aspect / 1.5).min(1.), (1.5 / aspect).min(1.)),
    );
    egui::Image::new((tex, image.size()))
        .uv(uv)
        .corner_radius(10)
        .paint_at(ui, image);
    let at = r.left_bottom() + vec2(19., -48.);
    painter.text(
        at,
        Align2::LEFT_CENTER,
        name,
        FontId::new(27., serif()),
        INK,
    );
    painter.text(
        at + vec2(0., 26.),
        Align2::LEFT_CENTER,
        details,
        FontId::proportional(13.),
        MUTED,
    );
    painter.text(
        r.right_bottom() - vec2(20., 39.),
        Align2::RIGHT_CENTER,
        "Open  ›",
        FontId::proportional(15.),
        ACCENT,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Open an editable copy")
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_can_be_cleared_even_after_the_fourth_project_is_deleted() {
        let ctx = egui::Context::default();
        crate::ui::configure(&ctx);
        let mut editor = Editor::default();
        editor.library_dirty = false;
        editor.screen = crate::editor::Screen::Home;
        let mut state = HomeState {
            loaded: true,
            search: "no results".into(),
            projects: (0..3)
                .map(|id| ProjectSummary {
                    meta: storage::ProjectMeta {
                        id: id.to_string(),
                        name: format!("Home {id}"),
                        rooms: 1,
                        area_m2: 20.,
                        furniture: 0,
                        updated_unix: 1,
                    },
                    preview_mtime: 0,
                    preview_path: Default::default(),
                })
                .collect(),
            ..Default::default()
        };
        let mut catalog = Catalog::from_items(vec![]);
        let photo = crate::photo::PhotoJob::default();
        let mut frame = |state: &mut HomeState, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 620.))),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                draw(ctx, &mut editor, &mut catalog, state, &photo)
            })
        };
        frame(&mut state, vec![]);
        let out = frame(&mut state, vec![]);
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Clear" => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("visible way to clear the filter");
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &mut state,
            vec![egui::Event::PointerMoved(pos), button(true)],
        );
        frame(&mut state, vec![button(false)]);
        assert!(state.search.is_empty());
    }
}
