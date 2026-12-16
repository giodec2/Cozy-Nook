//! Project commands, view selection, rendering and persistent status controls.
use super::{ACCENT, ERROR, INK, Icon, MUTED, TINT, WHITE, caption, glyph, metres, serif};
use crate::{
    catalog::Catalog,
    editor::{Action, Editor, Tool},
    scene::{QUALITY_PRESETS, SceneViewport},
};
use bevy_egui::egui::{
    self, Align, Button, Color32, FontId, Layout, RichText, Sense, Stroke, Ui, vec2,
};
use std::time::Duration;

fn file_menu(ui: &mut Ui, editor: &mut Editor, catalog: &mut Catalog) {
    ui.set_min_width(216.);
    for (label, action) in [
        ("All projects", Action::Home),
        ("New project", Action::New),
        ("The Elm Apartment", Action::Example),
        ("Linden House", Action::House),
    ] {
        if ui.button(label).clicked() {
            ui.close();
            editor.request_with_catalog(action, catalog);
        }
    }
    ui.separator();
    if ui.button("Import plan or bundle…").clicked() {
        ui.close();
        editor.request_with_catalog(Action::Open, catalog);
    }
    ui.separator();
    caption(ui, "EXPORT");
    if ui
        .button("Floor plans (.pdf)…")
        .on_hover_text("One dimensioned A4 sheet per floor · Ctrl+P")
        .clicked()
    {
        ui.close();
        editor.export_pdf(catalog);
    }
    if ui.button("Shareable bundle (.nookbundle)…").clicked() {
        ui.close();
        editor.export_bundle();
    }
    if ui.button("Standalone plan (.nook)…").clicked() {
        ui.close();
        editor.export_nook();
    }
    ui.separator();
    if ui.button("AI connection…").clicked() {
        editor.mcp.show = true;
        ui.close();
    }
    if ui.button("Render gallery…").clicked() {
        ui.close();
        editor.gallery.open();
    }
}

fn render_menu(
    ui: &mut Ui,
    editor: &mut Editor,
    viewport: &mut SceneViewport,
    photo: &mut crate::photo::PhotoJob,
    assets_ready: bool,
) {
    caption(ui, "CYCLES RENDER QUALITY");
    for (i, (_, label, _, _)) in QUALITY_PRESETS.iter().enumerate() {
        ui.selectable_value(&mut viewport.photo_quality, i, *label);
    }
    ui.separator();
    if ui
        .add_enabled(
            assets_ready && !photo.busy(),
            Button::new("Render & save as…"),
        )
        .clicked()
    {
        ui.close();
        if !editor.full_3d && !editor.preview {
            editor.preview = true;
            viewport.set_visible(true);
        }
        if let Some(path) =
            editor.export_destination(&editor.project.name.clone(), "PNG image", "png")
        {
            photo.queue(path);
            editor.notify("Rendering photo with Blender Cycles…", false);
        }
    }
    if ui
        .add_enabled(
            (editor.full_3d || editor.preview) && assets_ready,
            Button::new("Quick viewport PNG…"),
        )
        .clicked()
    {
        ui.close();
        if let Some(path) = editor.export_destination(
            &format!("{}_viewport", editor.project.name),
            "PNG image",
            "png",
        ) {
            editor.notify(format!("Saving snapshot to {}", path.display()), false);
            viewport.request_snapshot(path);
        }
    }
    ui.separator();
    if ui.button("Render gallery…").clicked() {
        ui.close();
        editor.gallery.open();
    }
    let renders_dir = crate::storage::renders_dir().ok();
    let folder_btn = ui.button("Open renders folder");
    let folder_resp = if let Some(dir) = &renders_dir {
        folder_btn.on_hover_text(dir.display().to_string())
    } else {
        folder_btn
    };
    if folder_resp.clicked() {
        ui.close();
        if let Err(e) = crate::storage::renders_dir().and_then(|d| {
            let _ = std::fs::create_dir_all(&d);
            crate::storage::open_path(&d)
        }) {
            editor.notify(e, true);
        }
    }
    if let Some(dir) = renders_dir {
        ui.label(
            RichText::new(dir.display().to_string())
                .size(10.5)
                .color(MUTED),
        );
    }
}

fn render_button(
    ui: &mut Ui,
    editor: &mut Editor,
    viewport: &mut SceneViewport,
    photo: &mut crate::photo::PhotoJob,
    libraries: &mut crate::library_browser::LibraryBrowser,
    loading: bool,
) {
    if photo.busy() {
        if ui
            .add(
                Button::new(RichText::new("Cancel render").color(ERROR))
                    .stroke(Stroke::new(1.0, ERROR)),
            )
            .on_hover_text("Rendering with Blender Cycles in the background…")
            .clicked()
        {
            photo.cancel();
        }
    } else if !loading && !libraries.unavailable.is_empty() {
        if ui
            .button(
                RichText::new(format!("Fix models ({})", libraries.unavailable.len())).color(ERROR),
            )
            .on_hover_text("Restore unavailable models or render with placeholders")
            .clicked()
        {
            libraries.repair_open = true;
        }
    } else {
        let quality_name = QUALITY_PRESETS[viewport.photo_quality.min(QUALITY_PRESETS.len() - 1)].0;
        if ui
            .add_enabled(
                !loading,
                Button::new(RichText::new("Render").strong().color(INK)).fill(TINT),
            )
            .on_disabled_hover_text("Wait for furniture meshes to finish loading.")
            .on_hover_text(format!(
                "Render with Cycles at {quality_name} quality and save to the gallery"
            ))
            .clicked()
        {
            if !editor.full_3d && !editor.preview {
                editor.preview = true;
                viewport.set_visible(true);
            }
            match photo.start_auto_render(&editor.project.name) {
                Ok(_) => editor.notify(
                    format!("Rendering ({quality_name}) with Blender Cycles…"),
                    false,
                ),
                Err(e) => editor.notify(e, true),
            }
        }
    }
}

fn brand(ui: &mut Ui, editor: &mut Editor, catalog: &mut Catalog, compact: bool) {
    let (logo, logo_resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    ui.painter()
        .rect_filled(logo, 10, if logo_resp.hovered() { ACCENT } else { INK });
    glyph(
        ui.painter(),
        logo.shrink(8.0),
        Icon::Home,
        Color32::from_rgb(222, 237, 211),
    );
    if logo_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Back to all projects")
        .clicked()
    {
        editor.request_with_catalog(Action::Home, catalog);
    }
    if !compact {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new("Cozy Nook").font(FontId::new(28.0, serif())));
            ui.label(
                RichText::new("FLOOR PLANNER")
                    .size(9.0)
                    .strong()
                    .color(MUTED),
            );
        });
    }
    ui.separator();
    if ui
        .button("← Projects")
        .on_hover_text("Browse all locally saved projects")
        .clicked()
    {
        editor.request_with_catalog(Action::Home, catalog);
    }
}

fn history_buttons(ui: &mut Ui, editor: &mut Editor) {
    ui.add_space(4.0);
    if ui
        .add_enabled(editor.can_undo(), Button::new("Undo"))
        .on_hover_text("Ctrl+Z")
        .clicked()
    {
        editor.undo();
    }
    if ui
        .add_enabled(editor.can_redo(), Button::new("Redo"))
        .on_hover_text("Ctrl+Shift+Z")
        .clicked()
    {
        editor.redo();
    }
}

fn save_button(ui: &mut Ui, editor: &mut Editor) {
    if ui
        .add(
            Button::new(
                RichText::new(if editor.dirty() {
                    "Save project •"
                } else {
                    "Save project"
                })
                .color(WHITE),
            )
            .fill(ACCENT),
        )
        .on_hover_text(if editor.filename.is_some() {
            "Save changes to the opened file (Ctrl+S)"
        } else if editor.backed_up() {
            "Recovery copy saved. Save this version to Projects (Ctrl+S)"
        } else {
            "Save locally to your projects library (Ctrl+S)"
        })
        .clicked()
    {
        editor.save(false);
    }
}

fn view_buttons(ui: &mut Ui, editor: &mut Editor) {
    ui.separator();
    for (label, three_d, house, hint) in [
        ("House", true, true, "View all floors and the roof together"),
        ("3D", true, false, "Edit the active floor in 3D"),
        ("2D", false, false, "Edit the floor plan"),
    ] {
        if ui
            .add(Button::selectable(
                editor.full_3d == three_d && editor.whole_house == house,
                label,
            ))
            .on_hover_text(hint)
            .clicked()
        {
            crate::levels_ui::view_mode(editor, three_d, house);
        }
    }
}

pub(super) fn header(
    ui: &mut Ui,
    editor: &mut Editor,
    catalog: &mut Catalog,
    viewport: &mut SceneViewport,
    photo: &mut crate::photo::PhotoJob,
    libraries: &mut crate::library_browser::LibraryBrowser,
) {
    let loading = libraries.loading() || editor.import_busy();
    let assets_ready = !loading && libraries.unavailable.is_empty();
    let compact = ui.available_width() < 1130.;
    let wide = ui.available_width() > 1260.;
    ui.horizontal_centered(|ui| {
        if compact {
            ui.spacing_mut().item_spacing.x = 5.;
        }
        brand(ui, editor, catalog, compact);
        ui.menu_button("File", |ui| file_menu(ui, editor, catalog))
            .response
            .on_hover_text("New, import, export and print plans");
        let name_width = if compact { 112. } else { 175. };
        ui.allocate_ui_with_layout(
            vec2(name_width, 32.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(egui::Label::new(RichText::new(&editor.project.name).strong()).truncate())
                    .on_hover_text(&editor.project.name);
            },
        );
        history_buttons(ui, editor);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            save_button(ui, editor);
            if wide
                && ui
                    .button("Export PDF")
                    .on_hover_text("One sheet for each floor · Ctrl+P")
                    .clicked()
            {
                editor.export_pdf(catalog);
            }
            if wide
                && ui
                    .button("Gallery")
                    .on_hover_text("Browse saved renders")
                    .clicked()
            {
                editor.gallery.open();
            }
            let quality = QUALITY_PRESETS[viewport.photo_quality.min(QUALITY_PRESETS.len() - 1)].0;
            let label = if wide {
                format!("Quality · {quality}")
            } else if compact {
                "…".into()
            } else {
                "Quality".into()
            };
            ui.menu_button(label, |ui| {
                render_menu(ui, editor, viewport, photo, assets_ready)
            })
            .response
            .on_hover_text(format!(
                "{quality} quality · Choose size, export PNG or browse renders"
            ));
            render_button(ui, editor, viewport, photo, libraries, loading);
            view_buttons(ui, editor);
        });
    });
}

pub(super) fn footer(ui: &mut Ui, editor: &mut Editor, photo: &crate::photo::PhotoJob) {
    ui.horizontal_centered(|ui| {
        if editor.mcp.enabled() {editor.mcp.button(ui);}
        let tool = if editor.whole_house {
            "House"
        } else if editor.paint.open {
            "Paint"
        } else {
            editor.tool.label()
        };
        ui.label(RichText::new(tool).color(ACCENT).strong());
        ui.separator();
        let show_gallery = photo.last_render.is_some() && !photo.busy();
        let reserve = if show_gallery { 399. } else { 328. };
        let space = vec2(
            (ui.available_width() - reserve).max(100.),
            ui.available_height(),
        );
        ui.allocate_ui_with_layout(space, Layout::left_to_right(Align::Center), |ui| {
            if photo.busy() {
                if let Ok(progress) = photo.progress.lock() {
                    progress.draw(ui);
                }
                return;
            }
            let (message, color): (&str, Color32) = match &editor.gesture {
                Some(crate::editor::Gesture::Move {
                    issue: Some(reason),
                    ..
                }) => (reason, ERROR),
                _ => match &editor.status {
                    Some((message, error, at))
                        if *error || at.elapsed() < Duration::from_secs(8) =>
                    {
                        (message, if *error { ERROR } else { ACCENT })
                    }
                    _ if editor.paint.open && editor.full_3d => (
                        "Click a surface to edit · Drag to orbit · Right drag to pan · Esc to finish", MUTED,
                    ),
                    _ if editor.paint.open => (
                        "Click another item to paint · Drag to pan · Esc to finish", MUTED,
                    ),
                    _ if editor.whole_house => (
                        "Drag to orbit · Right drag to pan · Choose 3D to edit a floor",
                        MUTED,
                    ),
                    _ if editor.full_3d && editor.tool == Tool::Select => (
                        "Drag to orbit · Right drag to pan · Drag a selected item to move",
                        MUTED,
                    ),
                    _ => (editor.tool.hint(), MUTED),
                },
            };
            ui.add(egui::Label::new(RichText::new(message).color(color).size(12.5)).truncate())
                .on_hover_text(message);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("Shortcuts").clicked() {
                editor.shortcuts = true;
            }
            ui.separator();
            ui.label(RichText::new("Metres").size(12.0).color(MUTED));
            if !editor.whole_house && !editor.paint.open {
                ui.separator();
                ui.menu_button("Snap options", |ui| {
                    ui.set_width(220.);
                    metres(ui, "Wall gap", &mut editor.wall_gap, 0.0..=2.);
                    ui.label("Hold Shift during a drag to move freely. Arrow keys move 1 cm.");
                });
                ui.checkbox(&mut editor.snap, "Snap")
                    .on_hover_text("Snap to walls, align edges and centre furniture in gaps");
            }
            if show_gallery && ui.small_button("Renders").clicked() {
                editor.gallery.open();
            }
        });
    });
}
