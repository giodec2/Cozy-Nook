use std::{path::PathBuf, sync::Arc, time::Duration};

use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{
        self, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily,
        FontId, Frame, Key, Layout, Margin, Painter, PointerButton, Pos2, Rect, RichText, Sense,
        Shape, Stroke, StrokeKind, Ui, Vec2, vec2,
    },
};

use crate::{
    catalog::{Catalog, CatalogItem},
    editor::{Action, Editor, Object, Screen, Shelf, Tool},
    lighting::{self, CeilingMode, GroundStyle},
    plan,
    scene::{QUALITY_PRESETS, SceneViewport, save_png},
};

pub(crate) const PAPER: Color32 = Color32::from_rgb(252, 251, 246);
pub(crate) const INK: Color32 = Color32::from_rgb(31, 47, 39);
pub(crate) const MUTED: Color32 = Color32::from_rgb(84, 101, 88);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(44, 102, 79);
pub(crate) const TINT: Color32 = Color32::from_rgb(226, 238, 222);
pub(crate) const BORDER: Color32 = Color32::from_rgb(216, 224, 212);
pub(crate) const WHITE: Color32 = Color32::from_rgb(255, 254, 250);
pub(crate) const SAND: Color32 = Color32::from_rgb(239, 233, 220);
pub(crate) const ERROR: Color32 = Color32::from_rgb(143, 57, 48);

pub(crate) fn serif() -> FontFamily {
    FontFamily::Name("editorial".into())
}

pub(crate) fn draw_home_glyph(painter: &Painter, rect: Rect, color: Color32) {
    glyph(painter, rect, Icon::Home, color);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    mut contexts: EguiContexts,
    mut editor: ResMut<Editor>,
    mut catalog: ResMut<Catalog>,
    mut viewport: ResMut<SceneViewport>,
    mut commands: Commands,
    _main_thread: bevy::ecs::system::NonSendMarker,
    mut photo: ResMut<crate::photo::PhotoJob>,
    mut libraries: ResMut<crate::library_browser::LibraryBrowser>,
    mut home: ResMut<crate::home::HomeState>,
) -> Result {
    let old_layout = (
        editor.screen,
        editor.shelf,
        editor.full_3d,
        editor.tool,
        editor.preview,
    );
    let old_selection = editor.selected.clone();
    let old_revision = editor.revision;
    let ctx = contexts.ctx_mut()?;
    if !editor.fonts_ready {
        configure(ctx);
        editor.fonts_ready = true;
        editor.start_import(ctx, None);
        ctx.request_repaint();
        return Ok(());
    }
    editor.poll_import(&mut catalog, ctx);
    if photo.busy() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    libraries.poll(ctx, &mut editor, &mut catalog);

    if editor.screen == Screen::Home {
        viewport.set_visible(false);
        crate::home::draw(ctx, &mut editor, &mut catalog, &mut home);
        if editor.screen != old_layout.0 {
            ctx.request_repaint();
        }
        return Ok(());
    }

    let assets_ready = editor
        .project
        .furniture
        .iter()
        .filter(|f| f.asset.contains(':'))
        .all(|f| {
            catalog
                .get(&f.asset)
                .is_some_and(|entry| !entry.model.is_empty())
        });
    if !libraries.open {
        shortcuts(ctx, &mut editor, &mut catalog);
    }
    if editor.fit_scene {
        editor.fit_scene = false;
        viewport.reset();
    }
    viewport.set_visible(editor.full_3d || editor.preview);

    if let Some(id) = editor.pending_preview_capture.take()
        && (editor.full_3d || editor.preview)
    {
        crate::scene::capture_preview(&mut commands, &viewport, id);
    }

    egui::TopBottomPanel::top("header")
        .exact_height(68.0)
        .frame(surface().inner_margin(Margin::symmetric(19, 9)))
        .show(ctx, |ui| {
            header(
                ui,
                &mut editor,
                &mut catalog,
                &mut viewport,
                &mut photo,
                &mut commands,
                assets_ready,
            )
        });
    egui::TopBottomPanel::bottom("footer")
        .exact_height(32.0)
        .frame(surface().inner_margin(Margin::symmetric(16, 5)))
        .show(ctx, |ui| footer(ui, &mut editor, &photo));
    egui::SidePanel::left("tools")
        .exact_width(264.0)
        .resizable(false)
        .frame(surface().inner_margin(Margin::symmetric(14, 14)))
        .show(ctx, |ui| {
            left_panel(ui, &mut editor, &catalog, &mut libraries)
        });
    egui::SidePanel::right("inspector")
        .exact_width(if editor.paint.open { 294. } else { 258. })
        .resizable(false)
        .frame(surface().inner_margin(Margin::symmetric(14, 14)))
        .show(ctx, |ui| {
            right_panel(ui, &mut editor, &mut viewport, &catalog)
        });
    egui::CentralPanel::default()
        .frame(Frame::new().fill(PAPER))
        .show(ctx, |ui| {
            if editor.full_3d {
                let height = ui.available_height();
                let response = viewport_widget(ui, &mut viewport, height, true);
                interact_scene(ui, &response, &mut viewport, &mut editor, &catalog);
            } else {
                plan::draw(ui, &mut editor, &catalog);
            }
        });

    // The inspector is laid out before the canvas. A canvas edit needs another pass
    // even if the pointer stops immediately after release.
    if editor.selected != old_selection
        || editor.revision != old_revision
        || old_layout
            != (
                editor.screen,
                editor.shelf,
                editor.full_3d,
                editor.tool,
                editor.preview,
            )
    {
        ctx.request_repaint();
    }
    libraries.show(ctx, &mut editor, &catalog);
    if editor.confirm.is_some() {
        confirm_discard(ctx, &mut editor, &mut catalog);
    }
    if editor.shortcuts {
        show_shortcuts(ctx, &mut editor.shortcuts);
    }
    Ok(())
}

pub(crate) fn configure(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "DM Sans".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/DM-Sans.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Instrument Serif".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Instrument-Serif.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "DM Sans".into());
    fonts
        .families
        .insert(serif(), vec!["Instrument Serif".into(), "DM Sans".into()]);
    fonts.font_data.insert(
        "DM Sans Measurements".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/DM-Sans-measurements.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Name("measurements".into()),
        vec!["DM Sans Measurements".into(), "DM Sans".into()],
    );
    ctx.set_fonts(fonts);

    let mut style = egui::Style::default();
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = PAPER;
    visuals.window_fill = WHITE;
    visuals.override_text_color = Some(INK);
    visuals.extreme_bg_color = WHITE;
    visuals.faint_bg_color = SAND;
    visuals.selection.bg_fill = TINT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.noninteractive.bg_fill = PAPER;
    for widgets in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widgets.corner_radius = CornerRadius::same(7);
        widgets.fg_stroke = Stroke::new(1.0, INK);
    }
    visuals.widgets.inactive.weak_bg_fill = WHITE;
    visuals.widgets.inactive.bg_fill = PAPER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.weak_bg_fill = TINT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.weak_bg_fill = TINT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(12);
    style.visuals = visuals;
    style.spacing.item_spacing = vec2(7.0, 7.0);
    style.spacing.button_padding = vec2(9.0, 5.0);
    style.spacing.interact_size.y = 26.0;
    style.spacing.indent = 15.0;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    ctx.set_style(style);
}

fn surface() -> Frame {
    Frame::new().fill(PAPER).stroke(Stroke::new(1.0, BORDER))
}

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut Ui,
    editor: &mut Editor,
    catalog: &mut Catalog,
    viewport: &mut SceneViewport,
    photo: &mut crate::photo::PhotoJob,
    commands: &mut Commands,
    assets_ready: bool,
) {
    ui.horizontal_centered(|ui| {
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
        ui.separator();
        if ui
            .button("← Projects")
            .on_hover_text("Browse all locally saved projects")
            .clicked()
        {
            editor.request_with_catalog(Action::Home, catalog);
        }
        let title = editor.project.name.clone();
        let short_title = if title.chars().count() > 22 {
            format!("{}…", title.chars().take(21).collect::<String>())
        } else {
            title.clone()
        };
        ui.menu_button(short_title, |ui| {
            for (label, action) in [
                ("All projects", Action::Home),
                ("New project", Action::New),
                ("Open sample apartment", Action::Example),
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
            if ui.button("Export shareable bundle (.nookbundle)…").clicked() {
                ui.close();
                editor.export_bundle();
            }
            if ui.button("Export plan (.nook)…").clicked() {
                ui.close();
                editor.export_nook();
            }
            ui.separator();
            if ui.button("Open renders folder").clicked() {
                ui.close();
                if let Err(e) = crate::storage::renders_dir().and_then(|d| {
                    let _ = std::fs::create_dir_all(&d);
                    crate::storage::open_path(&d)
                }) {
                    editor.notify(e, true);
                }
            }
        })
        .response
        .on_hover_text(title);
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
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                .on_hover_text("Save locally to your projects library (Ctrl+S)")
                .clicked()
            {
                editor.save(false);
            }

            // Prominent Render button + quality/options menu
            ui.menu_button("▾", |ui| {
                caption(ui, "CYCLES RENDER QUALITY");
                for (i, (_, label, _, _)) in QUALITY_PRESETS.iter().enumerate() {
                    ui.selectable_value(&mut viewport.photo_quality, i, *label);
                }
                ui.separator();
                if ui
                    .add_enabled(assets_ready && !photo.busy(), Button::new("Render & save as…"))
                    .clicked()
                {
                    ui.close();
                    if !editor.full_3d && !editor.preview {
                        editor.preview = true;
                        viewport.set_visible(true);
                    }
                    let default_name = format!(
                        "{}.png",
                        crate::storage::sanitize_filename(&editor.project.name, "Render")
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG image", &["png"])
                        .set_file_name(&default_name)
                        .save_file()
                        .map(png_path)
                    {
                        photo.request = Some(path);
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
                    let default_name = format!(
                        "{}_viewport.png",
                        crate::storage::sanitize_filename(&editor.project.name, "Cozy Nook")
                    );
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG image", &["png"])
                        .set_file_name(&default_name)
                        .save_file()
                        .map(png_path)
                    {
                        if save_png(commands, viewport, path.clone()) {
                            editor.notify(format!("Saving snapshot to {}", path.display()), false);
                        } else {
                            editor.notify("The 3D viewport is still loading", true);
                        }
                    }
                }
                ui.separator();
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
            })
            .response
            .on_hover_text("Render quality and export options");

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
            } else {
                let quality_name = QUALITY_PRESETS[viewport
                    .photo_quality
                    .min(QUALITY_PRESETS.len() - 1)]
                .0;
                if ui
                    .add_enabled(
                        assets_ready,
                        Button::new(RichText::new("Render").strong().color(INK)).fill(TINT),
                    )
                    .on_disabled_hover_text("Wait for furniture meshes to finish loading.")
                    .on_hover_text(format!(
                        "Render the current 3D view with Blender Cycles ({quality_name} quality) and auto-save to the Renders folder"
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

            ui.separator();
            if ui
                .add(Button::selectable(editor.full_3d, "3D  Orbit"))
                .clicked()
            {
                editor.full_3d = true;
            }
            if ui
                .add(Button::selectable(!editor.full_3d, "2D  Plan"))
                .clicked()
            {
                editor.cancel_gesture();
                editor.gizmo_mode = None;
                editor.full_3d = false;
            }
        });
    });
}

fn png_path(path: PathBuf) -> PathBuf {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    {
        path
    } else {
        path.with_extension("png")
    }
}

fn footer(ui: &mut Ui, editor: &mut Editor, photo: &crate::photo::PhotoJob) {
    ui.horizontal_centered(|ui| {
        ui.label(RichText::new(editor.tool.label()).color(ACCENT).strong());
        ui.separator();
        if let Some(crate::editor::Gesture::Move {
            issue: Some(reason),
            ..
        }) = &editor.gesture
        {
            ui.colored_label(ERROR, reason);
        } else if let Some((message, error, _)) = editor
            .status
            .as_ref()
            .filter(|(_, error, at)| *error || at.elapsed() < Duration::from_secs(10))
        {
            ui.label(
                RichText::new(message)
                    .color(if *error { ERROR } else { ACCENT })
                    .size(12.0),
            )
            .on_hover_text(message);
        } else {
            ui.label(
                RichText::new(if editor.full_3d {
                    "Left drag to orbit · Right drag to pan · Drag a selected item to move"
                } else {
                    editor.tool.hint()
                })
                .color(MUTED)
                .size(12.0),
            );
        }
        if let Some(last) = &photo.last_render {
            ui.add_space(6.0);
            if ui
                .small_button("Open last render")
                .on_hover_text(format!("{}", last.display()))
                .clicked()
                && let Err(e) = crate::storage::open_path(last)
            {
                editor.notify(e, true);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("Shortcuts").clicked() {
                editor.shortcuts = true;
            }
            ui.separator();
            ui.label(RichText::new("Metres").size(12.0).color(MUTED));
            if !editor.full_3d {
                ui.separator();
                ui.checkbox(&mut editor.snap, "Snap")
                    .on_hover_text("Snap to the plan grid and wall endpoints");
            }
        });
    });
}

fn left_panel(
    ui: &mut Ui,
    editor: &mut Editor,
    catalog: &Catalog,
    libraries: &mut crate::library_browser::LibraryBrowser,
) {
    ui.label(RichText::new("Workspace").font(FontId::new(35.0, serif())));
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        for (shelf, name) in [
            (Shelf::Build, "Build"),
            (Shelf::Furnish, "Furnish"),
            (Shelf::Materials, "Materials"),
        ] {
            if ui
                .add(Button::selectable(shelf == editor.shelf, name))
                .clicked()
            {
                editor.shelf = shelf;
                if editor.tool != Tool::Select {
                    editor.set_tool(Tool::Select);
                }
            }
        }
    });
    ui.add_space(9.0);
    ui.separator();
    if editor.shelf == Shelf::Furnish
        || (editor.shelf == Shelf::Build && editor.build_page.is_some())
    {
        crate::catalog_menu::panel(ui, editor, catalog, libraries);
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("left_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            match editor.shelf {
                Shelf::Build => {
                    caption(ui, "FLOOR PLAN");
                    tool_row(
                        ui,
                        editor,
                        Tool::Select,
                        Icon::Select,
                        "S",
                        "Pick and move furniture",
                    );
                    tool_row(
                        ui,
                        editor,
                        Tool::Room,
                        Icon::Room,
                        "B",
                        "Draw a rectangular room",
                    );
                    tool_row(
                        ui,
                        editor,
                        Tool::Wall,
                        Icon::Wall,
                        "W",
                        "Draw connected wall segments",
                    );
                    ui.add_space(13.0);
                    caption(ui, "BUILDING ELEMENTS");
                    for section in crate::taxonomy::BUILD {
                        if section != "Structure"
                            || catalog.items.iter().any(|item| item.room == section)
                        {
                            let icon = match section {
                                "Doors" => Icon::Door,
                                "Windows" => Icon::Window,
                                _ => Icon::Wall,
                            };
                            if menu_row(ui, section, icon, "›", false).clicked() {
                                editor.build_page = Some(section);
                                editor.build_query.clear();
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                    ui.add_space(13.0);
                    caption(ui, "CHECK");
                    tool_row(
                        ui,
                        editor,
                        Tool::Measure,
                        Icon::Ruler,
                        "M",
                        "Measure between two points",
                    );
                }
                Shelf::Furnish => unreachable!("furniture library has its own scrolling list"),
                Shelf::Materials => {
                    crate::paint_ui::launch(ui, editor, catalog);
                    materials(ui, editor)
                }
            }
        });
}

fn tool_row(
    ui: &mut Ui,
    editor: &mut Editor,
    tool: Tool,
    icon: Icon,
    key: &str,
    description: &str,
) {
    if menu_row(ui, tool.label(), icon, key, editor.tool == tool)
        .on_hover_text(description)
        .clicked()
    {
        editor.set_tool(tool);
    }
}

fn menu_row(ui: &mut Ui, title: &str, icon: Icon, key: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 39.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected || response.hovered() {
            painter.rect(
                rect,
                9,
                if selected { TINT } else { WHITE },
                Stroke::new(1.0, BORDER),
                StrokeKind::Inside,
            );
        }
        let icon_rect =
            Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), Vec2::splat(18.0));
        glyph(
            painter,
            icon_rect,
            icon,
            if selected { ACCENT } else { MUTED },
        );
        painter.text(
            rect.left_center() + vec2(36.0, 0.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.0),
            INK,
        );
        painter.text(
            rect.right_center() - vec2(13.0, 0.0),
            Align2::RIGHT_CENTER,
            key,
            FontId::proportional(11.0),
            MUTED,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, title)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn caption(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(10.0).strong().color(MUTED));
}

pub(super) fn item_preview(
    ui: &Ui,
    editor: &mut Editor,
    item: &CatalogItem,
) -> Option<egui::TextureHandle> {
    editor
        .previews
        .entry(item.id.clone())
        .or_insert_with(|| {
            if item.preview.is_none() && !item.model.is_empty() {
                return Some(ui.ctx().load_texture(
                    format!("card/{}", item.id),
                    crate::top_view::rasterize(item),
                    egui::TextureOptions::LINEAR,
                ));
            }
            let bytes = item.preview.as_ref()?;
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(1024);
            limits.max_image_height = Some(1024);
            reader.limits(limits);
            let image = reader.decode().ok()?.thumbnail(240, 180).into_rgba8();
            let size = [image.width() as usize, image.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            Some(
                ui.ctx()
                    .load_texture(&item.id, image, egui::TextureOptions::LINEAR),
            )
        })
        .clone()
}

pub(super) fn opening_tool(ui: &mut Ui, editor: &mut Editor, section: &str) {
    match section {
        "Windows" => tool_row(
            ui,
            editor,
            Tool::Window,
            Icon::Window,
            "N",
            "Insert an adjustable opening in a wall",
        ),
        "Doors" => tool_row(
            ui,
            editor,
            Tool::Door,
            Icon::Door,
            "D",
            "Insert an adjustable opening in a wall",
        ),
        _ => {}
    }
}

pub(super) fn furniture_card(
    ui: &mut Ui,
    editor: &mut Editor,
    item: &CatalogItem,
    width: f32,
    height: f32,
) {
    ui.push_id(&item.id, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let selected = editor.placement.as_deref() == Some(&item.id);
        let painter = ui.painter();
        painter.rect(
            rect,
            9,
            WHITE,
            Stroke::new(
                1.0,
                if selected || response.hovered() {
                    ACCENT
                } else {
                    BORDER
                },
            ),
            StrokeKind::Inside,
        );
        let preview =
            Rect::from_min_size(rect.left_top() + vec2(4.0, 4.0), vec2(width - 8.0, 73.0));
        painter.rect_filled(preview, 6, SAND);
        let texture = item_preview(ui, editor, item);
        if let Some(texture) = texture {
            let available = preview.size();
            let size = texture.size_vec2();
            let scale = (available.x / size.x).min(available.y / size.y);
            painter.image(
                texture.id(),
                Rect::from_center_size(preview.center(), size * scale),
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            glyph(
                painter,
                Rect::from_center_size(preview.center(), Vec2::splat(27.0)),
                Icon::Furniture,
                Color32::from_rgb(item.color[0], item.color[1], item.color[2]),
            );
        }
        let mut job = egui::text::LayoutJob::simple(
            item.name.clone(),
            FontId::proportional(12.),
            INK,
            width - 14.,
        );
        job.wrap.max_rows = 3;
        painter.galley(
            rect.left_top() + vec2(7., 81.),
            painter.layout_job(job),
            INK,
        );
        let dimension = if matches!(item.room.as_str(), "Windows" | "Doors") {
            item.height
        } else {
            item.depth
        };
        painter.text(
            rect.left_bottom() + vec2(7.0, -6.0),
            Align2::LEFT_BOTTOM,
            format!("{:.0} × {:.0} cm", item.width * 100.0, dimension * 100.0),
            FontId::proportional(10.0),
            MUTED,
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &item.name));
        response.dnd_set_drag_payload(item.id.clone());
        let tooltip = if item.creator.is_empty() {
            format!("{} · Click to place or drag onto the plan", item.name)
        } else {
            format!(
                "{}\n{} · {}\nClick to place or drag onto the plan",
                item.name, item.creator, item.license
            )
        };
        if response.on_hover_text(tooltip).clicked() {
            editor.place(item.id.clone());
        }
    });
}

fn materials(ui: &mut Ui, editor: &mut Editor) {
    let room_ids: Vec<_> = editor
        .selected
        .iter()
        .filter_map(|s| match *s {
            crate::editor::Selection::Room(i) => Some(i),
            _ => None,
        })
        .collect();
    caption(
        ui,
        if room_ids.is_empty() {
            "ALL FLOORS"
        } else {
            "SELECTED ROOM FINISH"
        },
    );
    for (name, color) in [
        ("Natural oak", [222, 191, 155]),
        ("Warm walnut", [161, 121, 92]),
        ("Pale ash", [220, 207, 183]),
        ("Soft limestone", [200, 201, 188]),
        ("Terracotta", [188, 128, 104]),
    ] {
        ui.horizontal(|ui| {
            let (square, _) = ui.allocate_exact_size(Vec2::splat(21.0), Sense::hover());
            ui.painter()
                .rect_filled(square, 5, Color32::from_rgb(color[0], color[1], color[2]));
            if ui
                .add(Button::selectable(
                    if room_ids.is_empty() {
                        editor.project.floor == color
                            && editor.project.room_styles.iter().all(|s| s.floor == color)
                    } else {
                        room_ids.iter().all(|i| {
                            editor
                                .project
                                .style(&editor.rooms[*i])
                                .map_or(editor.project.floor, |s| s.floor)
                                == color
                        })
                    },
                    name,
                ))
                .clicked()
            {
                editor.edit(|project| {
                    if room_ids.is_empty() {
                        project.floor = color;
                        for room in &mut project.room_styles {
                            room.floor = color;
                        }
                    } else {
                        let rooms = project.faces();
                        for i in &room_ids {
                            let room = &rooms[*i];
                            if let Some(style) = project
                                .room_styles
                                .iter_mut()
                                .find(|style| room.contains(style.anchor))
                            {
                                style.floor = color;
                            } else {
                                project.room_styles.push(crate::model::RoomStyle {
                                    anchor: room.interior(),
                                    name: format!("Room {}", i + 1),
                                    floor: color,
                                    ceiling: crate::model::default_ceiling_color(),
                                });
                            }
                        }
                    }
                    Ok(())
                });
            }
        });
    }
}

fn right_panel(
    ui: &mut Ui,
    editor: &mut Editor,
    viewport: &mut SceneViewport,
    catalog: &Catalog,
) {
    if crate::paint_ui::panel(ui, editor, catalog) {
        return;
    }
    if !editor.full_3d {
        ui.horizontal(|ui| {
            caption(ui, "LIVE PREVIEW");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if editor.preview { "Hide" } else { "Show" };
                if ui.small_button(label).clicked() {
                    editor.preview = !editor.preview;
                }
            });
        });
        if editor.preview {
            let frame = Frame::new()
                .fill(SAND)
                .corner_radius(10)
                .stroke(Stroke::new(1.0, BORDER));
            frame.show(ui, |ui| viewport_widget(ui, viewport, 154.0, false));
            if ui.button("Open 3D view  ↗").clicked() {
                editor.full_3d = true;
                editor.fit_scene = true;
            }
        }
        ui.add_space(9.0);
        ui.separator();
    } else {
        caption(ui, "SKY & LIGHTING");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (label, hour) in lighting::TIME_PRESETS {
                let active = (editor.project.environment.time_of_day - hour).abs() < 0.45;
                if ui
                    .add(Button::selectable(active, RichText::new(label).size(12.0)))
                    .clicked()
                {
                    editor.edit(|p| {
                        p.environment.time_of_day = hour;
                        Ok(())
                    });
                }
            }
        });
        let mut tod = editor.project.environment.time_of_day;
        let tod_label = lighting::format_time(tod);
        let tod_resp = ui.add(
            egui::Slider::new(&mut tod, 0.0..=24.0)
                .text("Time")
                .custom_formatter(|v, _| lighting::format_time(v as f32)),
        );
        if tod_resp.changed() {
            editor.project.environment.time_of_day = tod;
            editor.revision += 1;
        }
        if tod_resp.drag_stopped() {
            let target = tod;
            editor.edit(|p| {
                p.environment.time_of_day = target;
                Ok(())
            });
        }
        let mut az = editor.project.environment.sun_azimuth;
        let az_resp = ui.add(
            egui::Slider::new(&mut az, -180.0..=180.0)
                .text("Sun")
                .suffix("°"),
        );
        if az_resp.changed() {
            editor.project.environment.sun_azimuth = az;
            editor.revision += 1;
        }
        if az_resp.drag_stopped() {
            let target = az;
            editor.edit(|p| {
                p.environment.sun_azimuth = target;
                Ok(())
            });
        }
        let mut lights_on = editor.project.environment.lights_on;
        if ui
            .checkbox(&mut lights_on, format!("Interior lights ({tod_label})"))
            .on_hover_text("Toggle all practical lamp fixtures in 3D and Cycles renders")
            .changed()
        {
            editor.edit(|p| {
                p.environment.lights_on = lights_on;
                Ok(())
            });
        }

        ui.add_space(5.0);
        caption(ui, "GROUND & ARCHITECTURE");
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ground").size(12.5).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("ground_style")
                    .selected_text(editor.project.environment.ground.label())
                    .width(128.0)
                    .show_ui(ui, |ui| {
                        for style in GroundStyle::ALL {
                            if ui
                                .selectable_label(
                                    editor.project.environment.ground == style,
                                    style.label(),
                                )
                                .clicked()
                            {
                                editor.edit(|p| {
                                    p.environment.ground = style;
                                    Ok(())
                                });
                            }
                        }
                    });
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Ceilings").size(12.5).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for mode in CeilingMode::ALL.into_iter().rev() {
                    let selected = editor.project.environment.ceilings && viewport.ceiling_mode == mode
                        || (!editor.project.environment.ceilings && mode == CeilingMode::Hide);
                    if ui
                        .add(Button::selectable(selected, RichText::new(mode.label()).size(12.0)))
                        .on_hover_text(match mode {
                            CeilingMode::Auto => "Automatically show ceilings at eye-level and hide from above",
                            CeilingMode::Show => "Always show room ceilings",
                            CeilingMode::Hide => "Hide ceilings for an open dollhouse view",
                        })
                        .clicked()
                    {
                        viewport.ceiling_mode = mode;
                        let enable = mode != CeilingMode::Hide;
                        if editor.project.environment.ceilings != enable {
                            editor.edit(|p| {
                                p.environment.ceilings = enable;
                                Ok(())
                            });
                        }
                    }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut viewport.show_walls, "Walls");
            let mut baseboards = editor.project.environment.baseboards;
            if ui.checkbox(&mut baseboards, "Baseboards").changed() {
                editor.edit(|p| {
                    p.environment.baseboards = baseboards;
                    Ok(())
                });
            }
            let mut crown = editor.project.environment.crown_molding;
            if ui.checkbox(&mut crown, "Crown trim").changed() {
                editor.edit(|p| {
                    p.environment.crown_molding = crown;
                    Ok(())
                });
            }
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Fit camera").clicked() {
                viewport.reset();
            }
            let room = match editor.selected.as_slice() {
                [crate::editor::Selection::Room(i)] => editor.rooms.get(*i),
                _ => editor.rooms.first(),
            };
            if let Some(room) = room
                && ui.button("Inside room").clicked()
            {
                viewport.inside(room);
            }
        });
        ui.separator();
    }
    egui::ScrollArea::vertical()
        .id_salt("inspect_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(3.0);
            if editor.selected.len() > 1 {
                ui.label(
                    RichText::new(format!("{} selected", editor.selected.len()))
                        .font(FontId::new(28., serif())),
                );
                ui.label("Drag the group or use arrow keys to move it.");
                selection_actions(ui, editor);
            } else if editor.draft.is_some() {
                crate::paint_ui::launch(ui, editor, catalog);
                object_inspector(ui, editor, catalog);
            } else {
                if matches!(editor.tool, Tool::Room | Tool::Wall) {
                    tool_inspector(ui, editor);
                    ui.separator();
                }
                overview(ui, editor);
            }
        });
}

fn viewport_widget(
    ui: &mut Ui,
    viewport: &mut SceneViewport,
    height: f32,
    interactive: bool,
) -> egui::Response {
    let desired = vec2(ui.available_width(), height.max(1.0));
    let (rect, response) = ui.allocate_exact_size(
        desired,
        if interactive {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let pixels = ui.ctx().pixels_per_point();
    viewport.resize(
        (rect.width() * pixels) as u32,
        (rect.height() * pixels) as u32,
    );
    if let Some(texture) = viewport.texture {
        ui.painter_at(rect).image(
            texture,
            rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter().rect_filled(rect, 0, SAND);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Loading 3D view…",
            FontId::proportional(14.0),
            MUTED,
        );
    }
    response
}

fn interact_scene(
    ui: &mut Ui,
    response: &egui::Response,
    viewport: &mut SceneViewport,
    editor: &mut Editor,
    catalog: &Catalog,
) {
    use crate::{
        editing::Handle,
        editor::{Gesture, Selection},
    };
    let rect = response.rect;
    let pos = ui.input(|i| i.pointer.latest_pos());
    let shift = ui.input(|i| i.modifiers.shift);
    let hover = pos.filter(|p| rect.contains(*p));
    let target = hover
        .and_then(|p| viewport.ray(rect, p).plane(0.))
        .map(|p| {
            if editor.snap {
                crate::model::Point::new((p.x * 10.).round() / 10., (p.y * 10.).round() / 10.)
            } else {
                p
            }
        });
    if !editor.paint.open
        && editor.placement.is_none()
        && response.dnd_hover_payload::<String>().is_none()
        && crate::gizmo::interact(ui, response, viewport, editor, catalog)
    {
        if editor.gizmo_mode.is_none()
            && let [Selection::Furniture(id)] = editor.selected.as_slice()
            && let Some(f) = editor.project.furniture.iter().find(|f| f.id == *id)
        {
            crate::gizmo::bounds(&ui.painter_at(rect), viewport, rect, f);
        }
        return;
    }
    let motion = response.drag_delta();
    let primary = response.dragged_by(PointerButton::Primary);
    let panning = response.dragged_by(PointerButton::Secondary)
        || response.dragged_by(PointerButton::Middle)
        || (shift && primary && editor.gesture.is_none());
    if panning {
        viewport.pan(motion.x, motion.y);
    }
    if response.hovered() {
        viewport.zoom(ui.input(|i| i.smooth_scroll_delta.y));
    }
    let dragging = response.dnd_hover_payload::<String>();
    if let Some(id) = response.dnd_release_payload::<String>()
        && let Some((p, item)) = target.zip(catalog.get(&id))
    {
        crate::plan::insert_furniture(editor, item, p);
        return;
    }
    if let Some(id) = dragging.as_deref().or(editor.placement.as_ref())
        && let Some((p, item)) = target.zip(catalog.get(id))
    {
        let points = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| {
            p + crate::editing::rotate(
                crate::model::Point::new(x * item.width / 2., y * item.depth / 2.),
                editor.place_rotation,
            )
        });
        let points = points
            .into_iter()
            .filter_map(|p| viewport.screen(rect, Vec3::new(p.x as f32, 0.03, p.y as f32)))
            .collect();
        ui.painter_at(rect)
            .add(Shape::closed_line(points, Stroke::new(2., ACCENT)));
        if primary && !panning && dragging.is_none() {
            viewport.orbit(motion.x, motion.y);
        }
        if response.clicked_by(PointerButton::Primary) {
            crate::plan::insert_furniture(editor, item, p);
        }
        return;
    }
    if !editor.paint.open
        && response.drag_started_by(PointerButton::Primary)
        && !shift
        && !ui.input(|i| i.modifiers.alt)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        let ray = viewport.ray(rect, origin);
        if let Some(item) = ray.pick(&editor.project, &editor.rooms, catalog, viewport.show_walls)
            && editor.selected.contains(&item)
        {
            viewport.drag_height = match item {
                Selection::Furniture(id) => editor
                    .project
                    .furniture
                    .iter()
                    .find(|f| f.id == id)
                    .map_or(0., |f| f.elevation as f32),
                _ => 0.,
            };
            if let Some(p) = ray.plane(viewport.drag_height) {
                editor.begin_move(p, Handle::Body);
            }
        }
    }
    let editing = matches!(editor.gesture, Some(Gesture::Move { .. }));
    let finished = response.drag_stopped_by(PointerButton::Primary);
    if editing && (finished || response.dragged_by(PointerButton::Primary)) {
        if let Some(p) = pos.and_then(|p| viewport.ray(rect, p).plane(viewport.drag_height)) {
            editor.preview_move(p, editor.snap && !shift);
        }
        if finished {
            editor.finish_move();
        }
    } else if primary && !panning {
        viewport.orbit(motion.x, motion.y);
    }
    if response.clicked_by(PointerButton::Primary)
        && let Some(p) = pos
    {
        let surface = viewport.ray(rect, p).surface_hit(
            &editor.project,
            &editor.rooms,
            catalog,
            viewport.show_walls,
        );
        let hit = surface.map(|(selection, _)| selection);
        if !shift && let Some((selection, slot)) = surface {
            editor.paint.pick(selection, slot);
        }
        if shift && let Some(hit) = hit {
            let mut ids = editor.selected.clone();
            if ids.contains(&hit) {
                ids.retain(|i| *i != hit);
            } else {
                ids.push(hit);
            }
            editor.select_many(ids);
        } else {
            editor.select(hit);
        }
    }
    let painter = ui.painter_at(rect);
    let outline = |points: Vec<crate::model::Point>, height: f32| {
        let points: Option<Vec<_>> = points
            .into_iter()
            .map(|p| viewport.screen(rect, Vec3::new(p.x as f32, height, p.y as f32)))
            .collect();
        if let Some(points) = points {
            painter.add(Shape::closed_line(points, Stroke::new(1.8, ACCENT)));
        }
    };
    for selected in &editor.selected {
        match *selected {
            Selection::Furniture(id) => {
                if editor.gizmo_mode.is_none()
                    && let Some(f) = editor.project.furniture.iter().find(|f| f.id == id)
                {
                    crate::gizmo::bounds(&painter, viewport, rect, f);
                }
            }
            Selection::Room(i) => {
                if let Some(room) = editor.rooms.get(i) {
                    outline(room.polygon.clone(), 0.02);
                }
            }
            Selection::Wall(id) => {
                if let Some(w) = editor.project.walls.iter().find(|w| w.id == id) {
                    outline(vec![w.a, w.b], w.height as f32);
                }
            }
            Selection::Opening(id) => {
                if let Some(o) = editor.project.openings.iter().find(|o| o.id == id)
                    && let Some(w) = editor.project.walls.iter().find(|w| w.id == o.wall)
                {
                    outline(
                        vec![
                            w.point_at(o.offset - o.width / 2.),
                            w.point_at(o.offset + o.width / 2.),
                        ],
                        (o.sill + o.height) as f32,
                    );
                }
            }
        }
    }
}

fn overview(ui: &mut Ui, editor: &mut Editor) {
    ui.label(RichText::new("Plan details").font(FontId::new(30.0, serif())));
    caption(ui, "PROJECT NAME");
    let name = ui.add(
        egui::TextEdit::singleline(&mut editor.name_draft)
            .desired_width(f32::INFINITY)
            .char_limit(120),
    );
    if name.lost_focus() {
        editor.commit_name();
    }
    ui.add_space(8.0);
    for (label, count) in [
        ("Rooms", editor.rooms.len()),
        ("Walls", editor.project.walls.len()),
        ("Openings", editor.project.openings.len()),
        ("Furniture", editor.project.furniture.len()),
    ] {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(count.to_string()).strong());
            });
        });
    }
    if editor.project.walls.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Use Draw room to place two corners, or Draw wall to sketch a custom layout.",
            )
            .color(MUTED),
        );
    }
}

fn tool_inspector(ui: &mut Ui, editor: &mut Editor) {
    ui.label(RichText::new(editor.tool.label()).font(FontId::new(30.0, serif())));
    match editor.tool {
        Tool::Room => {
            ui.checkbox(&mut editor.room_exact, "Use exact inside dimensions");
            if editor.room_exact {
                metres(ui, "Width", &mut editor.room_width, 0.35..=100.0);
                metres(ui, "Depth", &mut editor.room_depth, 0.35..=100.0);
            }
            ui.label(
                RichText::new(
                    "Click the first corner, then move toward the opposite corner and click again.",
                )
                .size(12.0)
                .color(MUTED),
            );
        }
        Tool::Wall => {
            metres(ui, "Fixed length", &mut editor.wall_length, 0.0..=100.0);
            ui.label(RichText::new("Leave at zero to draw freely. Click to start, then click each corner. Esc ends the chain.").size(12.0).color(MUTED));
        }
        _ => {}
    }
}

fn object_inspector(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    let Some(draft) = editor.draft.as_mut() else {
        return;
    };
    ui.label(RichText::new(draft.title()).font(FontId::new(30.0, serif())));
    let mut immediate = false;
    match draft {
        Object::Room(index, style, size) => {
            if let Some(room) = editor.rooms.get(*index) {
                ui.label(format!("{:.2} m² interior", room.area()));
            }
            if let Some(size) = size {
                metres(ui, "Inside width", &mut size.x, 0.35..=249.);
                metres(ui, "Inside depth", &mut size.y, 0.35..=249.);
            }
            caption(ui, "ROOM NAME");
            ui.add(
                egui::TextEdit::singleline(&mut style.name)
                    .char_limit(90)
                    .desired_width(f32::INFINITY),
            );
            color_edit(ui, "Floor finish", &mut style.floor);
            color_edit(ui, "Ceiling colour", &mut style.ceiling);
            ui.label(
                RichText::new(
                    "Drag this room to move it with its furniture. Drag a wall to resize it.",
                )
                .size(12.)
                .color(MUTED),
            );
        }
        Object::Wall(wall) => {
            let mut length = wall.length();
            if metres(ui, "Length", &mut length, 0.1..=1000.0) {
                wall.b = wall.point_at(length);
            }
            metres(ui, "Thickness", &mut wall.thickness, 0.01..=3.0);
            metres(ui, "Height", &mut wall.height, 0.2..=20.0);
            ui.separator();
            caption(ui, "START POINT");
            metres(ui, "X", &mut wall.a.x, -10000.0..=10000.0);
            metres(ui, "Y", &mut wall.a.y, -10000.0..=10000.0);
            caption(ui, "END POINT");
            metres(ui, "X", &mut wall.b.x, -10000.0..=10000.0);
            metres(ui, "Y", &mut wall.b.y, -10000.0..=10000.0);
            color_edit(ui, "Base colour", &mut wall.color);
        }
        Object::Opening(opening) => {
            metres(ui, "Width", &mut opening.width, 0.1..=8.0);
            metres(ui, "Height", &mut opening.height, 0.1..=8.0);
            metres(ui, "Wall offset", &mut opening.offset, 0.0..=1000.0);
            if opening.kind == crate::model::OpeningKind::Door {
                caption(ui, "DOOR SWING");
                ui.horizontal(|ui| {
                    if ui
                        .button("Flip hinge")
                        .on_hover_text("Move the hinge to the opposite jamb")
                        .clicked()
                    {
                        opening.hinge_right = !opening.hinge_right;
                        immediate = true;
                    }
                    if ui
                        .button("Flip swing")
                        .on_hover_text("Open on the other side of the wall")
                        .clicked()
                    {
                        opening.reverse_swing = !opening.reverse_swing;
                        immediate = true;
                    }
                });
                ui.add(
                    egui::Slider::new(&mut opening.angle, 0.0..=180.0)
                        .text("Open")
                        .suffix("°"),
                );
            } else {
                metres(ui, "Sill height", &mut opening.sill, 0.0..=8.0);
            }
        }
        Object::Furniture(item) => {
            let entry = catalog.get(&item.asset);
            if let Some(mut cfg) = lighting::effective_lamp(item, entry) {
                caption(ui, "LIGHTING");
                let mut changed = false;
                if ui.checkbox(&mut cfg.enabled, "Lamp switched on").changed() {
                    changed = true;
                    immediate = true;
                }
                if cfg.enabled {
                    if ui
                        .add(
                            egui::Slider::new(&mut cfg.intensity, 0.1..=3.5)
                                .text("Brightness")
                                .fixed_decimals(2),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        let [r, g, b] = lighting::kelvin_to_srgb(cfg.warmth);
                        let swatch = Color32::from_rgb(
                            (r * 255.0) as u8,
                            (g * 255.0) as u8,
                            (b * 255.0) as u8,
                        );
                        let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 6.0, swatch);
                        ui.painter()
                            .circle_stroke(dot.center(), 6.0, Stroke::new(1.0, BORDER));
                        if ui
                            .add(
                                egui::Slider::new(&mut cfg.warmth, 1800.0..=6500.0)
                                    .step_by(50.0)
                                    .text("Warmth")
                                    .suffix(" K"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }
                if changed {
                    item.light = Some(cfg);
                }
                ui.separator();
            }
            caption(ui, "SIZE");
            metres(ui, "Width", &mut item.width, 0.01..=30.0);
            metres(ui, "Depth", &mut item.depth, 0.01..=30.0);
            metres(ui, "Height", &mut item.height, 0.008..=30.0);
            ui.separator();
            caption(ui, "PLACEMENT");
            metres(ui, "X", &mut item.position.x, -10000.0..=10000.0);
            metres(
                ui,
                if editor.full_3d { "Z" } else { "Y" },
                &mut item.position.y,
                -10000.0..=10000.0,
            );
            metres(ui, "Elevation", &mut item.elevation, 0.0..=100.0);
            if let Some(value) = angle_field(
                ui,
                if editor.full_3d { "Heading" } else { "Angle" },
                item.rotation,
            ) {
                item.rotation = value;
            }
            if editor.full_3d || item.tilted() {
                if let Some(value) = angle_field(ui, "Pitch (X)", f64::from(item.pose.pitch)) {
                    item.pose.pitch = value as f32;
                }
                if let Some(value) = angle_field(ui, "Roll (Z)", f64::from(item.pose.roll)) {
                    item.pose.roll = value as f32;
                }
            }
        }
    }
    ui.add_space(8.0);
    let released = ui.input(|i| i.pointer.any_released());
    let apply = ui.button("Apply properties").clicked();
    if immediate
        || (released && editor.draft_changed())
        || apply
        || ui.input(|i| i.key_pressed(Key::Enter))
    {
        editor.apply_draft();
    }
    selection_actions(ui, editor);
}

fn selection_actions(ui: &mut Ui, editor: &mut Editor) {
    ui.horizontal_wrapped(|ui| {
        if ui.button("Duplicate").on_hover_text("Ctrl+D").clicked() {
            editor.duplicate();
        }
        if editor
            .selected
            .iter()
            .all(|s| matches!(s, crate::editor::Selection::Furniture(_)))
            && ui.button("Rotate 45°").on_hover_text("R").clicked()
        {
            editor.rotate();
        }
        if ui
            .button(RichText::new("Delete").color(ERROR))
            .on_hover_text("Delete selection (undoable)")
            .clicked()
        {
            editor.remove();
        }
    });
}

fn color_edit(ui: &mut Ui, label: &str, value: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.color_edit_button_srgb(value);
        });
    });
}

fn angle_field(ui: &mut Ui, label: &str, radians: f64) -> Option<f64> {
    let mut degrees = radians.to_degrees();
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(&mut degrees).speed(1.).suffix("°"))
                .changed()
                .then(|| degrees.to_radians() % std::f64::consts::TAU)
        })
        .inner
    })
    .inner
}

fn metres(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(value)
                    .speed(0.01)
                    .fixed_decimals(3)
                    .range(range)
                    .suffix(" m"),
            )
            .changed()
        })
        .inner
    })
    .inner
}

pub(crate) fn editing_text(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
}

fn shortcuts(ctx: &egui::Context, editor: &mut Editor, catalog: &mut Catalog) {
    if editor.confirm.is_some() {
        return;
    }
    if editor.shortcuts {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            editor.shortcuts = false;
        }
        return;
    }
    let events = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } => Some((*key, *modifiers, *repeat)),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    for (key, m, repeat) in events {
        if m.command {
            if repeat {
                continue;
            }
            match key {
                Key::S => {
                    editor.save(m.shift);
                }
                Key::O => editor.request_with_catalog(Action::Open, catalog),
                Key::N => editor.request_with_catalog(Action::New, catalog),
                _ if editing_text(ctx) => {}
                Key::A => editor.select_all(),
                Key::C => editor.copy(),
                Key::X => {
                    editor.copy();
                    editor.remove();
                }
                Key::V => editor.paste(),
                Key::D => editor.duplicate(),
                Key::Z if m.shift => editor.redo(),
                Key::Z => editor.undo(),
                Key::Y => editor.redo(),
                _ => {}
            }
            continue;
        }
        if editing_text(ctx) || m.alt || m.ctrl {
            continue;
        }
        let step = if m.shift { 0.1 } else { 0.01 };
        match key {
            Key::ArrowLeft => editor.nudge(crate::model::Point::new(-step, 0.)),
            Key::ArrowRight => editor.nudge(crate::model::Point::new(step, 0.)),
            Key::ArrowUp => editor.nudge(crate::model::Point::new(0., -step)),
            Key::ArrowDown => editor.nudge(crate::model::Point::new(0., step)),
            _ if repeat => {}
            Key::Escape if editor.paint.open => {
                editor.paint.open = false;
            }
            Key::Escape => {
                let dragging = editor.gesture.is_some() || editor.gizmo_mode.is_some();
                editor.gizmo_mode = None;
                editor.set_tool(Tool::Select);
                if !dragging {
                    editor.select(None);
                }
            }
            Key::Delete | Key::Backspace => editor.remove(),
            Key::R => editor.rotate(),
            Key::F if editor.full_3d => editor.fit_scene = true,
            Key::F => editor.fit_plan = true,
            _ => {
                let tool = match key {
                    Key::S => Tool::Select,
                    Key::B => Tool::Room,
                    Key::W => Tool::Wall,
                    Key::D => Tool::Door,
                    Key::N => Tool::Window,
                    Key::M => Tool::Measure,
                    _ => continue,
                };
                editor.shelf = Shelf::Build;
                editor.build_page = match tool {
                    Tool::Door => Some("Doors"),
                    Tool::Window => Some("Windows"),
                    _ => None,
                };
                editor.build_query.clear();
                editor.set_tool(tool);
            }
        }
    }
}

fn confirm_discard(ctx: &egui::Context, editor: &mut Editor, catalog: &mut Catalog) {
    egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
        ui.heading("Save your changes?");
        ui.label("The current project has unsaved edits.");
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                editor.confirm = None;
            }
            if ui.button("Discard").clicked()
                && let Some(action) = editor.confirm.take()
            {
                editor.perform(action, Some(catalog));
            }
            if ui
                .add(Button::new(RichText::new("Save project").color(WHITE)).fill(ACCENT))
                .clicked()
                && editor.save(false)
                && let Some(action) = editor.confirm.take()
            {
                editor.perform(action, Some(catalog));
            }
        });
    });
}

fn show_shortcuts(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("Keyboard shortcuts")
        .open(open)
        .resizable(false)
        .show(ctx, |ui| {
            egui::Grid::new("shortcut_grid")
                .spacing([25.0, 7.0])
                .show(ui, |ui| {
                    for (action, keys) in [
                        ("Copy / Cut / Paste", "Ctrl+C / Ctrl+X / Ctrl+V"),
                        ("Add to selection", "Shift + click or drag"),
                        ("Box select", "Drag from empty floor or canvas"),
                        ("Move / Resize wall", "Drag wall body / end handle"),
                        ("Resize / Rotate furniture", "Drag corner / round handle"),
                        ("Select all / Duplicate", "Ctrl+A / Ctrl+D"),
                        ("Move 1 cm / 10 cm", "Arrows / Shift + arrows"),
                        ("Select / Room / Wall", "S / B / W"),
                        ("Door / Window / Measure", "D / N / M"),
                        ("Rotate furniture / Remove", "R / Delete"),
                        ("Fit view / Cancel tool", "F / Esc"),
                        ("Pan 2D plan", "Space + drag or middle drag"),
                        ("Orbit / Pan in 3D", "Left drag / Right drag"),
                        ("Orbit over a selected object", "Alt + left drag"),
                        ("Undo / Redo", "Ctrl+Z / Ctrl+Shift+Z"),
                        ("New / Open / Save", "Ctrl+N / Ctrl+O / Ctrl+S"),
                    ] {
                        ui.label(action);
                        ui.label(RichText::new(keys).color(MUTED));
                        ui.end_row();
                    }
                });
        });
}

#[derive(Clone, Copy)]
enum Icon {
    Home,
    Select,
    Room,
    Wall,
    Door,
    Window,
    Ruler,
    Furniture,
}

fn glyph(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let point = |x, y| rect.lerp_inside(vec2(x, y));
    let stroke = Stroke::new(1.6, color);
    let path = |points: &[(f32, f32)]| {
        painter.add(Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::Home => {
            path(&[(0.10, 0.46), (0.50, 0.12), (0.90, 0.46)]);
            path(&[(0.23, 0.41), (0.23, 0.86), (0.77, 0.86), (0.77, 0.41)]);
            path(&[(0.44, 0.86), (0.44, 0.60), (0.61, 0.60), (0.61, 0.86)]);
        }
        Icon::Select => path(&[
            (0.23, 0.15),
            (0.82, 0.56),
            (0.56, 0.59),
            (0.45, 0.86),
            (0.23, 0.15),
        ]),
        Icon::Room => {
            path(&[
                (0.10, 0.11),
                (0.89, 0.11),
                (0.89, 0.88),
                (0.10, 0.88),
                (0.10, 0.11),
            ]);
            path(&[
                (0.24, 0.26),
                (0.75, 0.26),
                (0.75, 0.73),
                (0.24, 0.73),
                (0.24, 0.26),
            ]);
        }
        Icon::Wall => path(&[
            (0.13, 0.79),
            (0.13, 0.16),
            (0.86, 0.16),
            (0.86, 0.34),
            (0.32, 0.34),
            (0.32, 0.79),
        ]),
        Icon::Door => {
            path(&[(0.16, 0.83), (0.16, 0.13), (0.76, 0.13), (0.76, 0.83)]);
            path(&[
                (0.23, 0.20),
                (0.60, 0.32),
                (0.60, 0.89),
                (0.23, 0.81),
                (0.23, 0.20),
            ]);
            painter.circle_filled(point(0.49, 0.59), 1.0, color);
        }
        Icon::Window => {
            path(&[
                (0.14, 0.18),
                (0.86, 0.18),
                (0.86, 0.82),
                (0.14, 0.82),
                (0.14, 0.18),
            ]);
            path(&[(0.50, 0.18), (0.50, 0.82)]);
            path(&[(0.14, 0.51), (0.86, 0.51)]);
        }
        Icon::Ruler => {
            path(&[
                (0.08, 0.62),
                (0.63, 0.09),
                (0.91, 0.37),
                (0.37, 0.91),
                (0.08, 0.62),
            ]);
            path(&[(0.27, 0.45), (0.39, 0.57)]);
            path(&[(0.44, 0.28), (0.56, 0.40)]);
            path(&[(0.62, 0.12), (0.74, 0.24)]);
        }
        Icon::Furniture => {
            path(&[
                (0.17, 0.70),
                (0.17, 0.49),
                (0.27, 0.49),
                (0.27, 0.28),
                (0.73, 0.28),
                (0.73, 0.49),
                (0.83, 0.49),
                (0.83, 0.70),
                (0.17, 0.70),
            ]);
            path(&[(0.28, 0.50), (0.71, 0.50)]);
            path(&[(0.28, 0.70), (0.28, 0.81)]);
            path(&[(0.72, 0.70), (0.72, 0.81)]);
        }
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use crate::{
        editor::Selection,
        model::{OpeningKind, Point, Project},
    };

    #[test]
    fn keyboard_modifiers_belong_to_each_key_even_if_released_in_the_same_frame() {
        let ctx = egui::Context::default();
        let mut e = Editor::new(Project::demo());
        let id = e.project.furniture[0].id;
        e.select(Some(Selection::Furniture(id)));
        let original = e.project.clone();
        let mut catalog = Catalog {
            items: Vec::new(),
            generation: 0,
        };
        let mut press = |key, mods, e: &mut Editor| {
            let event = egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: mods,
            };
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![
                        event,
                        egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed: false,
                            repeat: false,
                            modifiers: mods,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| shortcuts(ctx, e, &mut catalog),
            );
        };
        let cmd = egui::Modifiers::COMMAND;
        press(Key::C, cmd, &mut e);
        press(Key::V, cmd, &mut e);
        assert_eq!(e.project.furniture.len(), original.furniture.len() + 1);
        press(Key::Delete, egui::Modifiers::NONE, &mut e);
        assert_eq!(e.project, original);
        press(Key::Z, cmd, &mut e);
        assert_eq!(e.project.furniture.len(), original.furniture.len() + 1);
        press(Key::Z, cmd | egui::Modifiers::SHIFT, &mut e);
        assert_eq!(e.project, original);
        press(Key::A, cmd, &mut e);
        assert_eq!(
            e.selected.len(),
            original.walls.len() + original.openings.len() + original.furniture.len()
        );
    }

    #[test]
    fn door_controls_change_the_same_leaf_used_by_both_views_and_persist() {
        let mut e = Editor::new(Project::demo());
        let door = e
            .project
            .openings
            .iter()
            .find(|o| o.kind == OpeningKind::Door)
            .unwrap()
            .clone();
        e.select(Some(Selection::Opening(door.id)));
        if let Some(Object::Opening(o)) = &mut e.draft {
            o.hinge_right = true;
            o.reverse_swing = true;
            o.angle = 90.;
        }
        e.apply_draft();
        let d = e.project.openings.iter().find(|o| o.id == door.id).unwrap();
        let (hinge, dir) = d.leaf();
        assert!(hinge > 0. && dir.dist(Point::new(0., 1.)) < 1e-8);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hinge.nook");
        e.project.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap(), e.project);
        e.undo();
        assert!(e.project.openings.contains(&door));
    }
    #[test]
    fn left_drag_orbits_right_drag_pans_and_dragging_a_selected_piece_edits_it() {
        let catalog = Catalog::default();
        let mut project = catalog.example();
        let mut piece = project.furniture.remove(1);
        piece.position = Point::default();
        let p = Project {
            furniture: vec![piece.clone()],
            ..Default::default()
        };
        let mut editor = Editor::new(p.clone());
        editor.full_3d = true;
        let mut viewport = SceneViewport::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        viewport.resize(800, 600);

        let ctx = egui::Context::default();
        let mut t = 0.;
        let mut frame = |events: Vec<egui::Event>| {
            t += 0.016;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let (_, response) =
                                ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
                            interact_scene(ui, &response, &mut viewport, &mut editor, &catalog);
                        });
                },
            );
            (
                viewport.photo_camera().0,
                viewport.screen(rect, Vec3::new(0., 0.4, 0.)).unwrap(),
                editor.project.clone(),
            )
        };
        let button = |pos, pressed, button| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let left = PointerButton::Primary;
        let right = PointerButton::Secondary;
        let (before, at, _) = frame(vec![]);
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true, left)]);
        let end = at + vec2(50., 30.);
        frame(vec![egui::Event::PointerMoved(end)]);
        let (orbit, at, project) = frame(vec![button(end, false, left)]);
        assert_ne!(&before[..12], &orbit[..12]);
        assert_eq!(project, p);
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true, right)]);
        let end = at + vec2(40., -28.);
        frame(vec![egui::Event::PointerMoved(end)]);
        let (pan, at, project) = frame(vec![button(end, false, right)]);
        assert_eq!(&orbit[..12], &pan[..12]);
        assert_ne!(&orbit[12..15], &pan[12..15]);
        assert_eq!(project, p);
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true, left)]);
        frame(vec![button(at, false, left)]);
        frame(vec![button(at, true, left)]);
        let end = at + vec2(48., 30.);
        frame(vec![egui::Event::PointerMoved(end)]);
        let (camera, _, _) = frame(vec![button(end, false, left)]);
        assert_eq!(camera, pan);
        assert_eq!(editor.selected, [Selection::Furniture(piece.id)]);
        assert!(editor.project.furniture[0].position.dist(Point::default()) > 0.1);
        editor.undo();
        assert_eq!(editor.project, p);
    }
    #[test]
    fn inspector_release_cannot_apply_pre_drag_coordinates_over_a_live_move() {
        let p = Project::demo();
        let piece = p.furniture[1].clone();
        let mut e = Editor::new(p.clone());
        e.select(Some(Selection::Furniture(piece.id)));
        e.begin_move(piece.position, crate::editing::Handle::Body);
        let destination = piece.position + Point::new(1.2, 0.5);
        e.preview_move(destination, false);
        assert!(!e.draft_changed());
        let Some(Object::Furniture(draft)) = &e.draft else {
            panic!("missing inspector");
        };
        assert_eq!(draft.position, destination);
        // The inspector runs before the canvas in the release frame.
        assert!(e.apply_draft());
        e.finish_move();
        assert_eq!(e.project.furniture[1].position, destination);
        e.undo();
        assert_eq!(e.project, p);
    }
}
