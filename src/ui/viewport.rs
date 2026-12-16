//! Display and interaction for the live preview, floor editor and house viewer.
use super::{ACCENT, INK, MUTED, PAPER, SAND};
use crate::{
    catalog::Catalog,
    editor::{Editor, Tool},
    plan,
    scene::SceneViewport,
};
use bevy::math::Vec3;
use bevy_egui::egui::{
    self, Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Ui, vec2,
};

pub(super) fn viewport_widget(
    ui: &mut Ui,
    viewport: &mut SceneViewport,
    height: f32,
    interactive: bool,
) -> egui::Response {
    let desired = vec2(ui.available_width(), height.max(1.0));
    let (id, outer) = ui.allocate_space(desired);
    let rect = viewport.frame_rect(outer);
    if rect != outer {
        ui.painter_at(outer).rect_filled(outer, 0, INK);
    }
    let response = ui.interact(
        rect,
        id,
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

pub(super) fn interact_scene(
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
            if editor.snap && !shift {
                crate::model::Point::new((p.x * 10.).round() / 10., (p.y * 10.).round() / 10.)
            } else {
                p
            }
        });
    if !editor.whole_house
        && !editor.paint.open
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
    if !editor.whole_house
        && editor.tool == Tool::Select
        && !editor.paint.open
        && response.drag_started_by(PointerButton::Primary)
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
    let motion = response.drag_delta();
    let primary = response.dragged_by(PointerButton::Primary);
    let panning = response.dragged_by(PointerButton::Secondary)
        || response.dragged_by(PointerButton::Middle)
        || (shift && primary && editor.gesture.is_none());
    if panning {
        viewport.pan(motion, rect.height());
    }
    if response.hovered() {
        viewport.zoom(ui.input(|i| i.smooth_scroll_delta.y));
    }
    if editor.whole_house && response.dnd_hover_payload::<String>().is_none() {
        if primary && !panning {
            viewport.orbit(motion.x, motion.y);
        }
        return;
    }
    let dragging = response.dnd_hover_payload::<String>();
    let released = response.dnd_release_payload::<String>();
    let entry = released
        .as_deref()
        .or(dragging.as_deref())
        .or(editor.placement.as_ref())
        .and_then(|id| catalog.get(id));
    let kind = match entry {
        Some(i) => i.opening_kind(),
        None if editor.tool == Tool::Door => Some(crate::model::OpeningKind::Door),
        None if editor.tool == Tool::Window => Some(crate::model::OpeningKind::Window),
        _ => None,
    };
    if let Some(kind) = kind {
        if primary && !panning && dragging.is_none() {
            viewport.orbit(motion.x, motion.y);
        }
        if let Some(pos) = hover {
            let wall_target = hover
                .filter(|_| viewport.show_walls)
                .and_then(|p| viewport.ray(rect, p).wall_target(&editor.project));
            let result = wall_target
                .ok_or_else(|| String::from("Point at a visible wall"))
                .and_then(|p| {
                    crate::model::Opening::propose(&editor.project, p, kind, entry, 0.01)
                });
            let commit = released.is_some() || response.clicked_by(PointerButton::Primary);
            let painter = ui.painter_at(rect);
            match result {
                Ok(opening) => {
                    let w = editor
                        .project
                        .walls
                        .iter()
                        .find(|w| w.id == opening.wall)
                        .unwrap();
                    let sides = [-0.5, 0.5].map(|s| w.point_at(opening.offset + opening.width * s));
                    let corners: Option<Vec<_>> = [(0, 0.), (1, 0.), (1, 1.), (0, 1.)]
                        .map(|(i, f)| {
                            viewport.screen(
                                rect,
                                Vec3::new(
                                    sides[i].x as f32,
                                    (opening.sill + f * opening.height) as f32,
                                    sides[i].y as f32,
                                ),
                            )
                        })
                        .into_iter()
                        .collect();
                    if let Some(corners) = corners {
                        painter.add(Shape::convex_polygon(
                            corners,
                            ACCENT.gamma_multiply(0.26),
                            Stroke::new(2., ACCENT),
                        ));
                    }
                    if commit {
                        editor.insert_opening(opening, shift);
                    }
                }
                Err(message) => {
                    let text =
                        painter.layout_no_wrap(message.clone(), FontId::proportional(14.), INK);
                    let anchor = pos - vec2(text.size().x / 2., 30.);
                    painter.rect_filled(
                        Rect::from_min_size(anchor, text.size()).expand(5.),
                        6,
                        PAPER,
                    );
                    painter.galley(anchor, text, INK);
                    if commit {
                        editor.notify(message, true);
                    }
                }
            }
        }
        return;
    }
    if let Some(id) = released
        && let Some((p, item)) = target.zip(catalog.get(&id))
    {
        crate::plan::insert_furniture(editor, item, p, editor.snap && !shift);
        return;
    }
    if let Some(id) = dragging.as_deref().or(editor.placement.as_ref())
        && let Some((p, item)) = target.zip(catalog.get(id))
    {
        let (p, guides) = plan::placement(editor, item, p, editor.snap && !shift);
        crate::alignment::paint(&guides, &ui.painter_at(rect), |p| {
            viewport.screen(rect, Vec3::new(p.x as f32, 0.025, p.y as f32))
        });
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
            crate::plan::insert_furniture(editor, item, p, false);
        }
        return;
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
    // Keep the material preview unobstructed while still allowing face picking.
    if editor.paint.open {
        return;
    }
    let painter = ui.painter_at(rect);
    crate::alignment::paint(&editor.guides, &painter, |p| {
        viewport.screen(rect, Vec3::new(p.x as f32, 0.025, p.y as f32))
    });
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
