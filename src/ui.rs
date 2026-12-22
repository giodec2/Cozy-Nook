mod inspector;
mod toolbar;
mod viewport;
mod workspace;

use inspector::right_panel;
use toolbar::{footer, header};
use viewport::{interact_scene, viewport_widget};
use workspace::left_panel;
pub(crate) use workspace::{furniture_card, item_preview, opening_tool};

use std::{sync::Arc, time::Duration};

use bevy::prelude::*;
use bevy_egui::{
    EguiContexts,
    egui::{
        self, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily,
        FontId, Frame, Key, Layout, Margin, Painter, Rect, RichText, Shape, Stroke, Ui, vec2,
    },
};

use crate::{
    catalog::Catalog,
    editor::{Action, BuildPage, Editor, Screen, Shelf, Tool},
    plan,
    scene::SceneViewport,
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

pub(crate) fn draw_logo(ui: &Ui, rect: Rect) {
    let id = egui::Id::new("reading-nook");
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let pixels = image::imageops::thumbnail(&*crate::APP_ICON, 96, 96);
            let image = egui::ColorImage::from_rgba_unmultiplied([96, 96], pixels.as_raw());
            let texture =
                ui.ctx()
                    .load_texture("Reading Nook", image, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    egui::Image::new(&texture)
        .corner_radius(10)
        .paint_at(ui, rect);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    mut contexts: EguiContexts,
    mut editor: ResMut<Editor>,
    mut catalog: ResMut<Catalog>,
    mut viewport: ResMut<SceneViewport>,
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
    editor.poll_import(&mut catalog, &mut libraries, ctx);
    editor.poll_bundle(&mut catalog, &mut libraries);
    if photo.busy() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    libraries.poll(ctx, &mut editor, &mut catalog);
    if !editor.mcp.show
        && !libraries.open
        && !libraries.repair_open
        && editor.confirm.is_none()
        && editor.bundle.is_none()
        && editor.floor_dialog.is_none()
        && !editor.gallery.open
        && !editor.shortcuts
        && !egui::Popup::is_any_open(ctx)
    {
        dropped_files(ctx, &mut editor, &mut catalog);
    }

    if editor.screen == Screen::Home {
        viewport.set_visible(false);
        crate::home::draw(ctx, &mut editor, &mut catalog, &mut home, &photo);
        editor.gallery.show(ctx);
        editor.mcp.dialog(ctx);
        if let Some(bundle) = &editor.bundle {
            bundle.show(ctx);
        }
        if editor.screen != old_layout.0 {
            ctx.request_repaint();
        }
        return Ok(());
    }

    editor.maintain_recovery();
    if !editor.mcp.show
        && !libraries.open
        && !libraries.repair_open
        && editor.floor_dialog.is_none()
        && editor.bundle.is_none()
        && !editor.gallery.open
    {
        shortcuts(ctx, &mut editor, &mut catalog);
    }
    if editor.reset_camera {
        editor.reset_camera = false;
        viewport.reset_document();
    }
    if editor.fit_scene {
        editor.fit_scene = false;
        viewport.reset();
    }
    viewport.set_visible(editor.full_3d || editor.preview);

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
                &mut libraries,
            )
        });
    egui::TopBottomPanel::bottom("footer")
        .exact_height(41.0)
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
    if libraries.repair(ctx, &mut editor) {
        match photo.start_auto_render(&editor.project.name) {
            Ok(_) => editor.notify("Rendering with placeholders…", false),
            Err(error) => editor.notify(error, true),
        }
    }
    libraries.show(ctx, &mut editor, &catalog);
    crate::levels_ui::dialog(ctx, &mut editor);
    editor.mcp.dialog(ctx);
    editor.gallery.show(ctx);
    if editor.confirm.is_some() {
        confirm_discard(ctx, &mut editor, &mut catalog);
    }
    if editor.shortcuts {
        show_shortcuts(ctx, &mut editor.shortcuts);
    }
    if let Some(bundle) = &editor.bundle {
        bundle.show(ctx);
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
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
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
    visuals.widgets.inactive.bg_fill = BORDER;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.weak_bg_fill = TINT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.weak_bg_fill = TINT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.window_corner_radius = CornerRadius::same(12);
    style.visuals = visuals;
    style.spacing.item_spacing = vec2(7.0, 7.0);
    style.spacing.button_padding = vec2(9.0, 5.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.window_margin = Margin::same(16);
    style.spacing.indent = 15.0;
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    ctx.set_style(style);
}

fn dropped_files(ctx: &egui::Context, editor: &mut Editor, catalog: &mut Catalog) {
    if ctx.current_pass_index() != 0 {
        return;
    }
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("files"),
        ));
        let at = ctx.content_rect().center();
        let card = Rect::from_center_size(at, vec2(356., 94.));
        painter.rect_filled(card, 14, INK);
        painter.text(
            at - vec2(0., 14.),
            Align2::CENTER_CENTER,
            "Drop a plan, image or model",
            FontId::proportional(19.),
            WHITE,
        );
        painter.text(
            at + vec2(0., 17.),
            Align2::CENTER_CENTER,
            "Nook, bundle, PNG, JPEG, GLB or SH3F",
            FontId::proportional(14.),
            TINT,
        );
    }
    let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
    if dropped.is_empty() {
        return;
    }
    let [file] = dropped.as_slice() else {
        editor.notify("Drop one plan, image or furniture file at a time.", true);
        return;
    };
    let Some(path) = &file.path else {
        editor.notify("Choose a local file from your computer.", true);
        return;
    };
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    match ext.as_str() {
        "nook" | "nookbundle" => {
            editor.request_with_catalog(Action::ImportPath(path.clone()), catalog)
        }
        "png" | "jpeg" | "jpg" => crate::blueprint::import_path(editor, path),
        "glb" | "sh3f" if editor.import_busy() => editor.notify(
            "Finish loading the library, then try this model again.",
            true,
        ),
        "glb" | "sh3f" => {
            if editor.screen == Screen::Editor {
                editor.shelf = Shelf::Furnish;
            }
            editor.start_import(ctx, Some(path.clone()));
        }
        _ => editor.notify(
            "Drop a .nook plan, .nookbundle, PNG, JPEG, GLB or SH3F file.",
            true,
        ),
    }
}

fn surface() -> Frame {
    Frame::new().fill(PAPER).stroke(Stroke::new(1.0, BORDER))
}

fn caption(ui: &mut Ui, label: &str) {
    ui.label(RichText::new(label).size(10.0).strong().color(MUTED));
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
    if editor.confirm.is_some() || egui::Popup::is_any_open(ctx) {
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
            if editor.whole_house && matches!(key, Key::A | Key::C | Key::V | Key::X | Key::D) {
                continue;
            }
            if repeat {
                continue;
            }
            match key {
                Key::S => {
                    editor.save(m.shift);
                }
                Key::P => editor.export_pdf(catalog),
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
            Key::Escape if editor.whole_house => crate::levels_ui::view_mode(editor, true, false),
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
                    Tool::Door => Some(BuildPage::Library("Doors")),
                    Tool::Window => Some(BuildPage::Library("Windows")),
                    _ => None,
                };
                editor.build_query.clear();
                editor.set_tool(tool);
            }
        }
    }
}

fn confirm_discard(ctx: &egui::Context, editor: &mut Editor, catalog: &mut Catalog) {
    let dialog = egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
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
    if dialog.should_close() {
        editor.confirm = None;
    }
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
                        ("Export floor plans to PDF", "Ctrl+P"),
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
    Tree,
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
        Icon::Tree => {
            path(&[
                (0.5, 0.07),
                (0.14, 0.58),
                (0.29, 0.58),
                (0.12, 0.77),
                (0.88, 0.77),
                (0.71, 0.58),
                (0.86, 0.58),
                (0.5, 0.07),
            ]);
            path(&[(0.5, 0.77), (0.5, 0.95)]);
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
        editor::{Object, Selection},
        model::{OpeningKind, Point, Project},
    };
    use egui::{PointerButton, Pos2, Sense};

    #[test]
    fn upper_floor_structure_tools_and_imports_fit_the_smallest_sidebar() {
        let ctx = egui::Context::default();
        configure(&ctx);
        let mut catalog = Catalog::default();
        catalog.items[0].room = "Structure".into();
        catalog.items[0].name = "Lift".into();
        let mut editor = Editor::new(crate::samples::linden(&catalog));
        editor.switch_level(1);
        editor.shelf = Shelf::Build;
        editor.build_page = Some(BuildPage::Stairs);
        let mut libraries = crate::library_browser::LibraryBrowser::default();
        // 620-point window minus header, footer and panel margins.
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(236., 480.));
        let mut panel = |events: Vec<egui::Event>| {
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            left_panel(ui, &mut editor, &catalog, &mut libraries);
                        });
                },
            );
            frame
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    Shape::Text(t) => {
                        let rect = Rect::from_min_size(t.pos, t.galley.size());
                        (bounds.contains_rect(rect) && s.clip_rect.contains_rect(rect))
                            .then(|| (t.galley.text().to_owned(), rect.center()))
                    }
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>()
        };
        panel(vec![]);
        let labels = panel(vec![]);
        for s in [
            "Place stairs from below",
            "Floor opening",
            "Add packages…",
            "Import…",
        ] {
            assert!(labels.contains_key(s), "{s} clipped, saw {labels:?}");
        }
        let pos = labels["Library (1)"];
        let click = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        panel(vec![egui::Event::PointerMoved(pos), click(pos, true)]);
        panel(vec![click(pos, false)]);
        let labels = panel(vec![]);
        for s in ["Lift", "Connect floors", "Add packages…", "Import…"] {
            assert!(labels.contains_key(s), "{s} clipped, saw {labels:?}");
        }

        // The Clear button appears after the first character. Keep the same field focused.
        let pos = labels["Search models…"];
        panel(vec![egui::Event::PointerMoved(pos), click(pos, true)]);
        panel(vec![click(pos, false)]);
        for key in ["l", "i", "f", "t"] {
            panel(vec![egui::Event::Text(key.into())]);
        }
        assert!(panel(vec![]).contains_key("lift"));
    }

    #[test]
    fn dragging_the_sun_or_clock_is_one_saved_undoable_change() {
        let catalog = Catalog::default();
        for label in ["Time", "Sun"] {
            let ctx = egui::Context::default();
            configure(&ctx);
            let mut editor = Editor::default();
            editor.full_3d = true;
            let mut viewport = SceneViewport::default();
            let original = editor.project.clone();
            let mut frame = |events: Vec<egui::Event>| {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(290., 1000.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            right_panel(ui, &mut editor, &mut viewport, &catalog);
                        });
                    },
                );
                output.shapes.into_iter().find_map(|s| match s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos.y + t.galley.size().y / 2.)
                    }
                    _ => None,
                })
            };
            frame(vec![]);
            let y = frame(vec![]).expect("slider is visible");
            let button = |x, pressed| egui::Event::PointerButton {
                pos: egui::pos2(x, y),
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![
                egui::Event::PointerMoved(egui::pos2(45., y)),
                button(45., true),
            ]);
            frame(vec![egui::Event::PointerMoved(egui::pos2(60., y))]);
            frame(vec![egui::Event::PointerMoved(egui::pos2(85., y))]);
            frame(vec![button(85., false)]);
            assert_ne!(original.environment, editor.project.environment, "{label}");
            assert!(editor.dirty(), "{label} must mark the plan as modified");
            let edited = editor.project.clone();
            editor.undo();
            assert_eq!(editor.project, original);
            assert!(!editor.dirty());
            editor.redo();
            assert_eq!(
                Project::from_json_bytes(&editor.project.to_json_bytes().unwrap()).unwrap(),
                edited
            );
        }
    }

    #[test]
    fn dropping_an_image_starts_tracing_and_dropping_a_plan_protects_unsaved_edits() {
        let ctx = egui::Context::default();
        let home = tempfile::tempdir().unwrap();
        let image = home.path().join("Floor.PNG");
        let bad = home.path().join("broken.png");
        std::fs::write(
            &image,
            crate::storage::encode_png(&image::RgbaImage::new(500, 300)),
        )
        .unwrap();
        std::fs::write(&bad, b"no image").unwrap();
        let mut editor = Editor::default();
        editor.screen = Screen::Home;
        let mut catalog = Catalog::from_items(vec![]);
        let mut drop_file = |editor: &mut Editor, path| {
            let input = egui::RawInput {
                dropped_files: vec![egui::DroppedFile {
                    path: Some(path),
                    ..default()
                }],
                ..default()
            };
            let _ = ctx.run(input, |ctx| dropped_files(ctx, editor, &mut catalog));
        };
        drop_file(&mut editor, bad.clone());
        assert!(editor.screen == Screen::Home);
        drop_file(&mut editor, image);
        assert!(editor.screen == Screen::Editor && editor.trace.capturing() && editor.dirty());
        assert_eq!(editor.build_page, Some(BuildPage::Trace));
        let p = editor.project.clone();
        drop_file(&mut editor, bad);
        assert_eq!(editor.project, p);
        let path = home.path().join("Different.nook");
        drop_file(&mut editor, path.clone());
        assert!(matches!(editor.confirm,Some(Action::ImportPath(ref selected)) if *selected==path));
        assert_eq!(editor.project, p);
        editor.confirm = None;
        editor.undo();
        assert!(editor.project.blueprint.is_none());
        editor.redo();
        assert_eq!(editor.project, p);
    }

    #[test]
    fn keyboard_modifiers_belong_to_each_key_even_if_released_in_the_same_frame() {
        let ctx = egui::Context::default();
        let mut e = Editor::new(Project::demo());
        let id = e.project.furniture[0].id;
        e.select(Some(Selection::Furniture(id)));
        let original = e.project.clone();
        let mut catalog = Catalog::from_items(vec![]);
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
        let mut p = Project::default();
        p.furniture.push(piece.clone());
        let mut editor = Editor::new(p.clone());
        editor.full_3d = true;
        let mut viewport = SceneViewport::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        viewport.resize(800, 600);

        let ctx = egui::Context::default();
        let mut t = 0.;
        let free = std::cell::Cell::new(false);
        let mut frame = |events: Vec<egui::Event>| {
            t += 0.016;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(rect),
                    modifiers: egui::Modifiers {
                        shift: free.get(),
                        ..default()
                    },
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
                viewport
                    .screen(rect, editor.project.furniture[0].centre())
                    .unwrap(),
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
        let (camera, at, snapped) = frame(vec![button(end, false, left)]);
        assert_eq!(camera, pan);
        assert!(snapped.furniture[0].position.dist(Point::default()) > 0.1);
        // Holding Shift before the press bypasses snapping without starting a pan.
        free.set(true);
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true, left)]);
        let end = at + vec2(27., -13.);
        frame(vec![egui::Event::PointerMoved(end)]);
        let (camera, _, moved) = frame(vec![button(end, false, left)]);
        assert_eq!(camera, pan);
        assert_eq!(editor.selected, [Selection::Furniture(piece.id)]);
        assert_ne!(moved, snapped);
        let x = moved.furniture[0].position.x * 10.;
        assert!((x - x.round()).abs() > 1e-4);
        editor.undo();
        assert_eq!(editor.project, snapped);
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
