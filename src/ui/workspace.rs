//! Build tools, catalogue cards and room flooring shortcuts.
use super::{ACCENT, BORDER, INK, Icon, MUTED, SAND, TINT, WHITE, caption, glyph, serif};
use crate::{
    catalog::{Catalog, CatalogItem},
    editor::{BuildPage, Editor, Shelf, Tool},
};
use bevy_egui::egui::{
    self, Align2, Button, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    Vec2, vec2,
};

pub(super) fn left_panel(
    ui: &mut Ui,
    editor: &mut Editor,
    catalog: &Catalog,
    libraries: &mut crate::library_browser::LibraryBrowser,
) {
    crate::levels_ui::selector(ui, editor);
    ui.add_space(10.0);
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
                editor.trace.cancel();
                editor.build_page = None;
                if editor.tool != Tool::Select {
                    editor.set_tool(Tool::Select);
                }
            }
        }
    });
    ui.add_space(9.0);
    ui.separator();
    match (editor.shelf, editor.build_page) {
        (Shelf::Build, Some(BuildPage::Outdoors)) => return outdoors(ui, editor),
        (Shelf::Build, Some(BuildPage::Trace)) => return crate::blueprint::panel(ui, editor),
        (Shelf::Build, Some(BuildPage::Roof)) => return crate::levels_ui::roof_panel(ui, editor),
        (Shelf::Furnish, _) | (Shelf::Build, Some(_)) => {
            return crate::catalog_menu::panel(ui, editor, catalog, libraries);
        }
        _ => {}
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
                    for (title, icon, page) in [
                        ("Doors", Icon::Door, BuildPage::Library("Doors")),
                        ("Windows", Icon::Window, BuildPage::Library("Windows")),
                        ("Stairs & structure", Icon::Wall, BuildPage::Stairs),
                    ] {
                        if menu_row(ui, title, icon, "›", false).clicked() {
                            editor.build_page = Some(page);
                            editor.build_query.clear();
                            ui.ctx().request_repaint();
                        }
                    }
                    ui.add_space(13.0);
                    if menu_row(ui, "Roof", Icon::Home, "›", false)
                        .on_hover_text("Generate and edit the roof")
                        .clicked()
                    {
                        editor.build_page = Some(BuildPage::Roof);
                        crate::levels_ui::view_mode(editor, true, true);
                    }
                    ui.add_space(12.);
                    if menu_row(ui, "Outdoors", Icon::Tree, "›", false)
                        .on_hover_text("Terrain, planting, fencing, paths and pools")
                        .clicked()
                    {
                        editor.build_page = Some(BuildPage::Outdoors);
                        crate::levels_ui::view_mode(editor, false, false);
                    }
                    caption(ui, "REFERENCE");
                    if menu_row(ui, "Trace plan", Icon::Room, "›", false)
                        .on_hover_text("Import and calibrate a floor plan image")
                        .clicked()
                    {
                        editor.build_page = Some(BuildPage::Trace);
                        crate::levels_ui::view_mode(editor, false, false);
                    }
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
                Shelf::Materials => materials(ui, editor),
            }
        });
}

fn outdoors(ui: &mut Ui, editor: &mut Editor) {
    use crate::site::Kind;
    ui.horizontal(|ui| {
        if ui.button("‹ Back").clicked() {
            editor.build_page = None;
            editor.set_tool(Tool::Select);
        }
        ui.label(RichText::new("Outdoors").font(FontId::new(25., serif())));
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("site_tools")
        .show(ui, |ui| {
            if editor.project.active > 0 {
                ui.label("Use a balcony here, or switch to the ground floor for landscaping.");
                if ui.button("Go to ground floor").clicked() {
                    editor.switch_level(0);
                }
            } else {
                ui.label(
                    RichText::new("Drag to draw. Select the result to set exact dimensions.")
                        .size(13.)
                        .color(MUTED),
                );
            }
            for kind in Kind::ALL {
                if editor.project.active > 0 && kind.on_ground() {
                    continue;
                }
                if kind == Kind::Garden {
                    caption(ui, "PLANTING");
                }
                if kind == Kind::Fence {
                    caption(ui, "HARDSCAPE");
                }
                if kind == Kind::Mound {
                    caption(ui, "TERRAIN");
                }
                let icon = match kind {
                    Kind::Fence | Kind::Hedge => Icon::Wall,
                    Kind::Tree | Kind::Garden | Kind::Mound | Kind::Hollow => Icon::Tree,
                    _ => Icon::Room,
                };
                let tool = Tool::Site(kind);
                tool_row(
                    ui,
                    editor,
                    tool,
                    icon,
                    if kind.linear() { "line" } else { "area" },
                    tool.hint(),
                );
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

pub(crate) fn item_preview(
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

pub(crate) fn opening_tool(ui: &mut Ui, editor: &mut Editor, section: &str) {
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

pub(crate) fn furniture_card(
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
        if response.drag_started() && editor.whole_house {
            crate::levels_ui::view_mode(editor, true, false);
        }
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
    use crate::{
        editor::Selection,
        finishes::{FLOOR, Finish},
    };
    let mut rooms: Vec<_> = editor
        .selected
        .iter()
        .filter_map(|s| match *s {
            Selection::Room(i) => Some(i),
            _ => None,
        })
        .collect();
    if rooms.is_empty() {
        caption(ui, "ALL ROOMS ON THIS FLOOR");
        rooms.extend(0..editor.rooms.len());
    } else {
        caption(ui, "SELECTED ROOM FLOORING");
    }
    if rooms.is_empty() {
        ui.label("Draw a closed room to set its flooring.");
        return;
    }
    ui.label(
        RichText::new(
            "Select a room and choose Paint surface for the full library and ceiling finishes.",
        )
        .size(12.5)
        .color(MUTED),
    );
    ui.add_space(6.);
    for (name, id) in [
        ("Oak planks", "oak_wood_planks"),
        ("Warm walnut", "american_walnut_veneer"),
        ("Herringbone", "herringbone_parquet"),
        ("Marble mosaic", "marble_mosaic_tiles"),
        ("Terracotta", "terracotta_floor_tiles"),
        ("Terrazzo", "terrazzo_tiles"),
        ("Natural stone", "stone_floor"),
    ] {
        let finish = Finish::natural(id);
        let tile = editor.paint.tile(ui.ctx(), &finish);
        let selected = rooms.iter().all(|i| {
            editor
                .project
                .style(&editor.rooms[*i])
                .and_then(|s| s.finishes.get(FLOOR))
                .is_some_and(|f| f.texture == id)
        });
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::click());
        if selected || response.hovered() {
            ui.painter()
                .rect_filled(r, 8, if selected { TINT } else { WHITE });
        }
        let image = Rect::from_min_size(r.min + vec2(4., 4.), vec2(56., 40.));
        ui.painter().image(
            tile,
            image,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 0.72)),
            Color32::WHITE,
        );
        ui.painter().text(
            r.left_center() + vec2(73., 0.),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(14.),
            INK,
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, name)
        });
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            set_floor_finish(editor, &rooms, Some(finish));
        }
    }
    ui.separator();
    if ui.button("Restore original flooring").clicked() {
        set_floor_finish(editor, &rooms, None);
    }
}

fn set_floor_finish(
    editor: &mut Editor,
    selection: &[usize],
    finish: Option<crate::finishes::Finish>,
) {
    if !editor.apply_draft() {
        return;
    }
    editor.edit(|p| {
        let rooms = p.faces();
        for &i in selection {
            let room = rooms.get(i).ok_or("Select a room again.")?;
            if let Some(finish) = &finish {
                p.room_style_mut(room, i)
                    .finishes
                    .insert(crate::finishes::FLOOR.into(), finish.clone());
            } else if let Some(style) = p
                .room_styles
                .iter_mut()
                .find(|style| room.contains(style.anchor))
            {
                style.finishes.remove(crate::finishes::FLOOR);
            }
        }
        Ok(())
    });
}
