use bevy_egui::egui::{
    self, Align2, Color32, CursorIcon, FontId, Key, Painter, PointerButton, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, vec2,
};

use crate::{
    catalog::{Catalog, CatalogItem},
    editing::{Handle, rotate},
    editor::{Editor, Gesture, PlanCamera, Selection, Tool},
    model::{Furniture, Opening, OpeningKind, Point, Project, RoomFace, Wall},
    ui::{ACCENT, INK, MUTED, PAPER},
};

const GRID: Color32 = Color32::from_rgb(232, 234, 224);
const MAJOR: Color32 = Color32::from_rgb(220, 226, 214);
const LINE: Color32 = Color32::from_rgb(78, 91, 77);
const WALL: Color32 = Color32::from_rgb(59, 73, 63);
const BLUE: Color32 = Color32::from_rgb(74, 120, 139);

#[derive(Clone, Copy)]
struct View {
    rect: Rect,
    camera: PlanCamera,
}

impl View {
    fn screen(self, point: Point) -> Pos2 {
        let local = point - self.camera.center;
        self.rect.center() + vec2(local.x as f32, local.y as f32) * self.camera.scale
    }

    fn world(self, point: Pos2) -> Point {
        let local = (point - self.rect.center()) / self.camera.scale;
        self.camera.center + Point::new(f64::from(local.x), f64::from(local.y))
    }

    fn metres(self, value: f64) -> f32 {
        value as f32 * self.camera.scale
    }
}

pub(crate) fn draw(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    if rect.width() < 5.0 || rect.height() < 5.0 {
        return;
    }
    if editor.fit_plan {
        editor.camera = fit(rect, &editor.project);
        editor.fit_plan = false;
    }
    let mut view = View {
        rect,
        camera: editor.camera,
    };
    let hover = response
        .contains_pointer()
        .then(|| ui.input(|input| input.pointer.interact_pos()))
        .flatten();
    let scroll = ui.input(|input| input.smooth_scroll_delta.y);
    if let Some(position) = hover.filter(|_| scroll != 0.0) {
        zoom(&mut view, position, (scroll * 0.0025).exp());
    }
    let keyboard_pan =
        ui.input(|input| input.key_down(Key::Space)) && !crate::ui::editing_text(ui.ctx());
    let pan = response.dragged_by(PointerButton::Middle)
        || response.dragged_by(PointerButton::Secondary)
        || (keyboard_pan && response.dragged_by(PointerButton::Primary));
    if pan {
        let shift = response.drag_delta() / view.camera.scale;
        view.camera.center =
            view.camera.center - Point::new(f64::from(shift.x), f64::from(shift.y));
    }
    editor.camera = view.camera;

    let pointer = hover.map(|pos| view.world(pos));
    let free = ui.input(|input| input.modifiers.shift);
    let snap = editor.snap && !free;
    let target = pointer.map(|point| snap_point(&editor.project, point, view, snap));
    let wall_endpoint = target.map(|point| constrained_wall_end(editor, point, view, snap));
    let opening = pointer.and_then(|point| proposed_opening(editor, point, view));
    let hit = pointer.and_then(|point| selection_at(&editor.project, &editor.rooms, point, view));
    if !pan && !keyboard_pan {
        handle_pointer(
            &response,
            editor,
            catalog,
            view,
            target,
            wall_endpoint,
            opening.as_ref(),
            hit,
            snap,
        );
    }

    if response.secondary_clicked() {
        editor.context_room = pointer.and_then(|p| editor.rooms.iter().position(|r| r.contains(p)));
    }
    if response.secondary_clicked()
        && let Some(item) = hit
        && !editor.selected.contains(&item)
    {
        editor.select(Some(item));
    }
    response.context_menu(|ui| {
        if let Some(i) = editor.context_room.filter(|i| *i < editor.rooms.len())
            && ui.button("Select room").clicked()
        {
            editor.select(Some(Selection::Room(i)));
            ui.close();
        }
        for (label, enabled) in [
            ("Copy", !editor.selected.is_empty()),
            ("Paste", editor.can_paste()),
            ("Duplicate", !editor.selected.is_empty()),
            ("Delete", !editor.selected.is_empty()),
        ] {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                match label {
                    "Copy" => editor.copy(),
                    "Paste" => editor.paste(),
                    "Duplicate" => editor.duplicate(),
                    _ => editor.remove(),
                }
                ui.close();
            }
        }
    });
    let painter = ui.painter_at(rect);
    grid(&painter, view);
    for room in &editor.rooms {
        floor(
            &painter,
            view,
            &room.polygon,
            editor
                .project
                .style(room)
                .map_or(editor.project.floor, |s| s.floor),
        );
    }
    let mut wall_corners = Vec::with_capacity(editor.project.walls.len() * 4);
    for wall in &editor.project.walls {
        wall_corners.extend(draw_wall(
            &painter,
            view,
            &editor.project,
            wall,
            editor.selected.contains(&Selection::Wall(wall.id)),
        ));
    }
    let mut symbols = Rect::from_points(&wall_corners);
    for opening in &editor.project.openings {
        if let Some(wall) = editor
            .project
            .walls
            .iter()
            .find(|wall| wall.id == opening.wall)
        {
            symbols = symbols.union(draw_opening(
                &painter,
                view,
                wall,
                opening,
                editor.selected.contains(&Selection::Opening(opening.id)),
                false,
            ));
        }
    }
    for selection in &editor.selected {
        if let Selection::Room(i) = selection
            && let Some(room) = editor.rooms.get(*i)
        {
            painter.add(Shape::closed_line(
                room.polygon.iter().map(|p| view.screen(*p)).collect(),
                Stroke::new(3.2, Color32::from_rgb(25, 139, 92)),
            ));
        }
    }
    for item in &editor.project.furniture {
        let texture = catalog
            .get(&item.asset)
            .filter(|entry| !entry.model.is_empty())
            .map(|entry| {
                if item.tilted() || item.pose.mirror_y || !item.finishes.is_empty() {
                    let dims = [item.width, item.height, item.depth];
                    let cached = editor.posed_views.entry(item.id);
                    if let std::collections::hash_map::Entry::Occupied(ref v) = cached {
                        let view = v.get();
                        if view.asset == entry.id
                            && view.pose == item.pose
                            && view.dims == dims
                            && view.finishes == item.finishes
                        {
                            return view.texture.id();
                        }
                    }
                    let texture = ui.ctx().load_texture(
                        format!("plan/pose/{}", item.id),
                        crate::top_view::render(entry, Some(item)),
                        egui::TextureOptions::LINEAR,
                    );
                    return cached
                        .insert_entry(crate::top_view::CachedView {
                            asset: entry.id.clone(),
                            pose: item.pose,
                            dims,
                            finishes: item.finishes.clone(),
                            texture,
                        })
                        .get()
                        .texture
                        .id();
                }
                editor
                    .top_views
                    .entry(entry.id.clone())
                    .or_insert_with(|| {
                        ui.ctx().load_texture(
                            format!("plan/{}", entry.id),
                            crate::top_view::rasterize(entry),
                            egui::TextureOptions::LINEAR,
                        )
                    })
                    .id()
            });
        draw_furniture(
            &painter,
            view,
            item,
            item.position,
            editor.selected.contains(&Selection::Furniture(item.id)),
            false,
            texture,
        );
    }
    for room in &editor.rooms {
        area_label(
            &painter,
            view,
            room,
            editor.project.style(room).map(|s| s.name.as_str()),
        );
    }
    if let Some(Gesture::Marquee { start, end, .. }) = &editor.gesture {
        painter.rect(
            Rect::from_two_pos(view.screen(*start), view.screen(*end)),
            0,
            ACCENT.gamma_multiply(0.13),
            Stroke::new(1.3, ACCENT),
            StrokeKind::Inside,
        );
    }
    outer_dimensions(&painter, view, &wall_corners, symbols, &editor.rooms);
    if let [Selection::Wall(id)] = editor.selected.as_slice()
        && let Some(w) = editor.project.walls.iter().find(|w| w.id == *id)
    {
        dimension(
            &painter,
            view.screen(w.a),
            view.screen(w.b),
            19.,
            &format!("{:.2} m", w.length()),
            ACCENT,
        );
    }

    if let (Some(a), Some(b)) = (editor.start, target) {
        match editor.tool {
            Tool::Wall => {
                let b = wall_endpoint.unwrap_or(b);
                painter.line_segment([view.screen(a), view.screen(b)], Stroke::new(4.0, ACCENT));
                dimension(
                    &painter,
                    view.screen(a),
                    view.screen(b),
                    19.0,
                    &format!("{:.2} m", a.dist(b)),
                    ACCENT,
                );
            }
            Tool::Room => {
                let b = room_end(editor, a, b);
                let interior = Rect::from_two_pos(view.screen(a), view.screen(b));
                painter.rect(
                    interior,
                    1,
                    ACCENT.gamma_multiply(0.12),
                    Stroke::new(2.0, ACCENT),
                    StrokeKind::Inside,
                );
                dimension(
                    &painter,
                    interior.left_top(),
                    interior.right_top(),
                    18.0,
                    &format!("{:.2} m", (a.x - b.x).abs()),
                    ACCENT,
                );
                dimension(
                    &painter,
                    interior.right_top(),
                    interior.right_bottom(),
                    18.0,
                    &format!("{:.2} m", (a.y - b.y).abs()),
                    ACCENT,
                );
            }
            Tool::Measure => measure(&painter, view, a, b),
            _ => {}
        }
    }
    if let Some((a, b)) = editor.measurement {
        measure(&painter, view, a, b);
    }
    if let Some(item) = opening
        && let Some(wall) = editor
            .project
            .walls
            .iter()
            .find(|wall| wall.id == item.wall)
    {
        draw_opening(&painter, view, wall, &item, false, true);
    }

    let dragging = response.dnd_hover_payload::<String>();
    if let Some((point, item)) = target.zip(
        dragging
            .as_deref()
            .or(editor.placement.as_ref())
            .and_then(|id| catalog.get(id)),
    ) {
        let item = piece(item, 0, point, editor.place_rotation);
        let texture = editor.top_views.get(&item.asset).map(|t| t.id());
        draw_furniture(&painter, view, &item, point, true, true, texture);
    } else if let Some(point) =
        target.filter(|_| matches!(editor.tool, Tool::Room | Tool::Wall | Tool::Measure))
    {
        painter.circle(view.screen(point), 4.5, PAPER, Stroke::new(1.7, ACCENT));
    }

    if editor.project.walls.is_empty()
        && editor.project.furniture.is_empty()
        && editor.tool == Tool::Select
        && !pan
        && dragging.is_none()
    {
        let anchor = rect.center();
        painter.text(
            anchor - vec2(0.0, 15.0),
            Align2::CENTER_CENTER,
            "Make room.",
            FontId::new(39.0, crate::ui::serif()),
            INK,
        );
        painter.text(
            anchor + vec2(0.0, 23.0),
            Align2::CENTER_CENTER,
            "Choose Draw room or Draw wall to begin.",
            FontId::proportional(14.0),
            MUTED,
        );
    }

    if response.hovered() {
        ui.ctx().set_cursor_icon(if pan || keyboard_pan {
            CursorIcon::Grab
        } else if editor.tool != Tool::Select {
            CursorIcon::Crosshair
        } else if hit.is_some() {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Default
        });
    }

    let controls = Rect::from_min_size(rect.right_bottom() - vec2(135.0, 50.0), vec2(123.0, 36.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(controls), |ui| {
        ui.horizontal(|ui| {
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                zoom(&mut view, rect.center(), 0.82);
            }
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                zoom(&mut view, rect.center(), 1.22);
            }
            if ui.button("Fit").on_hover_text("Fit plan").clicked() {
                view.camera = fit(rect, &editor.project);
            }
        });
    });
    let cursor = ui.input(|input| input.pointer.interact_pos());
    if cursor.is_none_or(|position| !controls.contains(position))
        && let Some(id) = response.dnd_release_payload::<String>()
        && let Some((point, item)) = target.zip(catalog.get(&id))
    {
        insert_furniture(editor, item, point);
    }
    editor.camera = view.camera;
}

fn zoom(view: &mut View, pointer: Pos2, multiplier: f32) {
    let anchor = view.world(pointer);
    view.camera.scale = (view.camera.scale * multiplier).clamp(12.0, 480.0);
    view.camera.center = view.camera.center + (anchor - view.world(pointer));
}

fn fit(rect: Rect, project: &Project) -> PlanCamera {
    project.bounds().map_or_else(PlanCamera::default, |(a, b)| {
        let scale_x = (rect.width() - 150.0).max(170.0) / ((b.x - a.x) as f32 + 0.7);
        let scale_y = (rect.height() - 146.0).max(190.0) / ((b.y - a.y) as f32 + 0.7);
        PlanCamera {
            center: a.midpoint(b),
            scale: scale_x.min(scale_y).clamp(12.0, 170.0),
        }
    })
}

fn snap_point(project: &Project, point: Point, view: View, enabled: bool) -> Point {
    if !enabled {
        return point;
    }
    let tolerance = 11.0 / f64::from(view.camera.scale);
    project
        .walls
        .iter()
        .flat_map(|wall| [wall.a, wall.b])
        .filter(|vertex| vertex.dist(point) < tolerance)
        .min_by(|a, b| a.dist(point).total_cmp(&b.dist(point)))
        .or_else(|| {
            project
                .walls
                .iter()
                .map(|wall| wall.point_at(wall.offset_at(point).clamp(0.0, wall.length())))
                .filter(|vertex| vertex.dist(point) < tolerance * 0.65)
                .min_by(|a, b| a.dist(point).total_cmp(&b.dist(point)))
        })
        .unwrap_or_else(|| grid_point(point))
}

fn grid_point(point: Point) -> Point {
    Point::new(
        (point.x * 10.0).round() / 10.0,
        (point.y * 10.0).round() / 10.0,
    )
}

fn constrained_wall_end(editor: &Editor, point: Point, view: View, snap: bool) -> Point {
    let Some(a) = editor.start else { return point };
    let mut delta = point - a;
    let tolerance = 12.0 / f64::from(view.camera.scale);
    if snap
        && (editor.wall_length > 0.
            || !editor
                .project
                .walls
                .iter()
                .any(|wall| wall.contains_point(point)))
    {
        if delta.x.abs() < tolerance {
            delta.x = 0.0;
        }
        if delta.y.abs() < tolerance {
            delta.y = 0.0;
        }
    }
    let length = delta.x.hypot(delta.y);
    if editor.wall_length > 0.0 && length > 0.001 {
        delta = delta * (editor.wall_length / length);
    }
    a + delta
}

fn room_end(editor: &Editor, a: Point, b: Point) -> Point {
    if editor.room_exact {
        let direction = b - a;
        a + Point::new(
            editor.room_width.copysign(direction.x),
            editor.room_depth.copysign(direction.y),
        )
    } else {
        b
    }
}

fn nearest_wall(project: &Project, point: Point, view: View) -> Option<&Wall> {
    project
        .walls
        .iter()
        .filter_map(|wall| {
            let position = wall.point_at(wall.offset_at(point).clamp(0.0, wall.length()));
            let distance = point.dist(position);
            (distance <= wall.thickness / 2.0 + 8.0 / f64::from(view.camera.scale))
                .then_some((wall, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(wall, _)| wall)
}

fn proposed_opening(editor: &Editor, point: Point, view: View) -> Option<Opening> {
    let kind = match editor.tool {
        Tool::Door => OpeningKind::Door,
        Tool::Window => OpeningKind::Window,
        _ => return None,
    };
    let wall = nearest_wall(&editor.project, point, view)?;
    let (width, height, sill) = match kind {
        OpeningKind::Door => (0.90, 2.10, 0.0),
        OpeningKind::Window => (1.20, 1.20, 0.87),
    };
    let minimum = width / 2.0 + 0.02;
    let maximum = wall.length() - minimum;
    if maximum < minimum || wall.height < height + sill {
        return None;
    }
    let offset = wall.offset_at(point).clamp(minimum, maximum);
    if editor.project.openings.iter().any(|item| {
        item.wall == wall.id && (item.offset - offset).abs() < (item.width + width) / 2.0 + 0.015
    }) {
        return None;
    }
    Some(Opening {
        finishes: Default::default(),
        hinge_right: false,
        reverse_swing: false,
        angle: crate::model::default_door_angle(),
        id: editor.project.next_id(),
        wall: wall.id,
        offset,
        width,
        height,
        sill,
        kind,
    })
}

fn selection_at(
    project: &Project,
    rooms: &[RoomFace],
    point: Point,
    view: View,
) -> Option<Selection> {
    for item in project.furniture.iter().rev() {
        let local = rotate(point - item.position, -item.rotation);
        let size = item.plan_extents();
        if local.x.abs() < f64::from(size.x) * 0.5
            && local.y.abs() < f64::from(size.z) * 0.5
            && (!item.tilted() || crate::picking::Ray::above_item(point, item))
        {
            return Some(Selection::Furniture(item.id));
        }
    }
    for o in project
        .openings
        .iter()
        .filter(|o| o.kind == OpeningKind::Door)
    {
        if let Some(w) = project.walls.iter().find(|w| w.id == o.wall) {
            let axis = (w.b - w.a) / w.length();
            let left = Point::new(-axis.y, axis.x);
            let (offset, direction) = o.leaf();
            let hinge = w.point_at(o.offset + offset);
            let leaf = axis * direction.x + left * direction.y;
            let closest = hinge + leaf * (point - hinge).dot(leaf).clamp(0., o.width);
            if closest.dist(point) < 6. / f64::from(view.camera.scale) {
                return Some(Selection::Opening(o.id));
            }
        }
    }
    let Some(wall) = nearest_wall(project, point, view) else {
        return rooms
            .iter()
            .position(|room| room.contains(point))
            .map(Selection::Room);
    };
    let offset = wall.offset_at(point);
    project
        .openings
        .iter()
        .find(|item| item.wall == wall.id && (item.offset - offset).abs() <= item.width / 2.0)
        .map_or(Some(Selection::Wall(wall.id)), |item| {
            Some(Selection::Opening(item.id))
        })
}

fn handle_at(editor: &Editor, p: Point, view: View) -> Option<Handle> {
    let radius = 8.0 / f64::from(view.camera.scale);
    match editor.selected.as_slice() {
        [Selection::Wall(id)] => {
            let w = editor.project.walls.iter().find(|w| w.id == *id)?;
            if w.a.dist(p) < radius {
                Some(Handle::WallEnd(*id, true))
            } else if w.b.dist(p) < radius {
                Some(Handle::WallEnd(*id, false))
            } else {
                None
            }
        }
        [Selection::Furniture(id)] => {
            let f = editor.project.furniture.iter().find(|f| f.id == *id)?;
            let local = rotate(p - f.position, -f.rotation);
            let size = f.plan_extents();
            for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                if !f.tilted()
                    && local.dist(Point::new(x * f.width * 0.52, y * f.depth * 0.52)) < radius
                {
                    return Some(Handle::FurnitureCorner(*id, x, y));
                }
            }
            (local.dist(Point::new(
                0.,
                -f64::from(size.z) * 0.52 - 22. / f64::from(view.camera.scale),
            )) < radius)
                .then_some(Handle::Rotation(*id))
        }
        _ => None,
    }
}

fn collect_box(project: &Project, rooms: &[RoomFace], a: Point, b: Point) -> Vec<Selection> {
    let lo = Point::new(a.x.min(b.x), a.y.min(b.y));
    let hi = Point::new(a.x.max(b.x), a.y.max(b.y));
    let inside = |p: Point| (lo.x..=hi.x).contains(&p.x) && (lo.y..=hi.y).contains(&p.y);
    let enclosed: Vec<_> = rooms
        .iter()
        .enumerate()
        .filter(|(_, r)| r.perimeter.iter().copied().all(inside))
        .collect();
    let mut ids: Vec<_> = enclosed.iter().map(|(i, _)| Selection::Room(*i)).collect();
    for w in &project.walls {
        if inside(w.a)
            && inside(w.b)
            && !enclosed
                .iter()
                .any(|(_, r)| crate::editing::boundary_of(w, r))
        {
            ids.push(Selection::Wall(w.id));
        }
    }
    for o in &project.openings {
        if let Some(w) = project.walls.iter().find(|w| w.id == o.wall)
            && !enclosed
                .iter()
                .any(|(_, r)| crate::editing::opening_on_boundary(w, o.offset, r))
            && inside(w.point_at(o.offset - o.width / 2.))
            && inside(w.point_at(o.offset + o.width / 2.))
        {
            ids.push(Selection::Opening(o.id));
        }
    }
    for f in &project.furniture {
        if enclosed.iter().any(|(_, r)| r.contains(f.position)) {
            continue;
        }
        if f.floor_corners().into_iter().all(inside) {
            ids.push(Selection::Furniture(f.id));
        }
    }
    ids
}

fn select_gesture(
    response: &Response,
    editor: &mut Editor,
    view: View,
    hit: Option<Selection>,
    snap: bool,
) {
    let shift = response.ctx.input(|i| i.modifiers.shift);
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = response.ctx.input(|i| i.pointer.press_origin())
    {
        let start = view.world(origin);
        let hit = selection_at(&editor.project, &editor.rooms, start, view);
        if !shift && let Some(handle) = handle_at(editor, start, view) {
            editor.begin_move(start, handle);
        } else if !shift
            && let Some(item) = hit
            && (!matches!(item, Selection::Room(_)) || editor.selected.contains(&item))
        {
            if !editor.selected.contains(&item)
                && !editor
                    .selected
                    .iter()
                    .any(|s| matches!(s,Selection::Room(i) if editor.rooms[*i].contains(start)))
            {
                editor.select(Some(item));
            }
            editor.begin_move(start, Handle::Body);
        } else {
            editor.gesture = Some(Gesture::Marquee {
                start,
                end: start,
                prior: editor.selected.clone(),
            });
        }
    }
    let finished = response.drag_stopped_by(PointerButton::Primary);
    if (finished || response.dragged_by(PointerButton::Primary))
        && let Some(pointer) = response.ctx.input(|i| i.pointer.latest_pos())
    {
        let point = view.world(pointer);
        if let Some(Gesture::Marquee { start, end, prior }) = &mut editor.gesture {
            *end = point;
            let mut selected = if shift { prior.clone() } else { Vec::new() };
            selected.extend(collect_box(&editor.project, &editor.rooms, *start, point));
            editor.select_many(selected);
            if finished {
                editor.gesture = None;
            }
        } else {
            editor.preview_move(point, snap);
            if finished {
                editor.finish_move();
            }
        }
    }
    if response.clicked_by(PointerButton::Primary) {
        if shift {
            if let Some(item) = hit {
                let mut ids = editor.selected.clone();
                if ids.contains(&item) {
                    ids.retain(|i| *i != item);
                } else {
                    ids.push(item);
                }
                editor.select_many(ids);
            }
        } else {
            editor.select(hit);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_pointer(
    response: &Response,
    editor: &mut Editor,
    catalog: &Catalog,
    view: View,
    target: Option<Point>,
    wall_endpoint: Option<Point>,
    opening: Option<&Opening>,
    hit: Option<Selection>,
    snap: bool,
) {
    if editor.tool == Tool::Select {
        select_gesture(response, editor, view, hit, snap);
        return;
    }
    let drawing = matches!(editor.tool, Tool::Room | Tool::Wall | Tool::Measure);
    if drawing
        && response.drag_started_by(PointerButton::Primary)
        && editor.start.is_none()
        && let Some(origin) = response.ctx.input(|i| i.pointer.press_origin())
    {
        editor.start = Some(snap_point(&editor.project, view.world(origin), view, snap));
    }
    let Some(point) = target.filter(|_| {
        response.clicked_by(PointerButton::Primary)
            || (drawing && response.drag_stopped_by(PointerButton::Primary))
    }) else {
        return;
    };
    match editor.tool {
        Tool::Select => unreachable!(),
        Tool::Room => match editor.start {
            None => editor.start = Some(point),
            Some(a) => {
                let b = room_end(editor, a, point);
                if editor.edit(|project| {
                    project
                        .add_room(a, b)
                        .then_some(())
                        .ok_or_else(|| "Choose room dimensions of at least 0.35 m.".into())
                }) {
                    editor.set_tool(Tool::Select);
                    let center = a.midpoint(b);
                    editor.select(
                        editor
                            .rooms
                            .iter()
                            .position(|r| r.contains(center))
                            .map(Selection::Room),
                    );
                }
            }
        },
        Tool::Wall => match editor.start {
            None => editor.start = Some(point),
            Some(a) => {
                let b = constrained_wall_end(editor, wall_endpoint.unwrap_or(point), view, snap);
                if editor.edit(|project| {
                    project
                        .add_wall(a, b)
                        .map(|_| ())
                        .ok_or_else(|| "The new wall needs a distinct end point.".into())
                }) {
                    editor.start = Some(b);
                }
            }
        },
        Tool::Door | Tool::Window => {
            if let Some(opening) = opening {
                let item = opening.clone();
                let id = item.id;
                if editor.edit(|project| {
                    project.openings.push(item);
                    Ok(())
                }) && !response.ctx.input(|i| i.modifiers.shift)
                {
                    editor.set_tool(Tool::Select);
                    editor.select(Some(Selection::Opening(id)));
                }
            } else {
                editor.notify("Choose a clear section of wall for the opening", true);
            }
        }
        Tool::Measure => {
            if let Some(a) = editor.start.take() {
                editor.measurement = Some((a, point));
            } else {
                editor.measurement = None;
                editor.start = Some(point);
            }
        }
        Tool::Place => {
            if let Some(item) = editor.placement.as_ref().and_then(|id| catalog.get(id)) {
                insert_furniture(editor, item, point);
            }
        }
    }
}

fn piece(item: &CatalogItem, id: u64, position: Point, rotation: f64) -> Furniture {
    Furniture {
        finishes: Default::default(),
        id,
        asset: item.id.clone(),
        elevation: 0.,
        pose: Default::default(),
        name: item.name.clone(),
        position,
        width: item.width,
        depth: item.depth,
        height: item.height,
        rotation,
        color: item.color,
        light: None,
    }
}

pub(crate) fn insert_furniture(editor: &mut Editor, item: &CatalogItem, position: Point) {
    let id = editor.project.next_id();
    let furniture = piece(item, id, position, editor.place_rotation);
    if editor.edit(|project| {
        project.furniture.push(furniture);
        Ok(())
    }) {
        editor.set_tool(Tool::Select);
        editor.select(Some(Selection::Furniture(id)));
    }
}

fn grid(painter: &Painter, view: View) {
    painter.rect_filled(view.rect, 0, Color32::from_rgb(248, 249, 242));
    let a = view.world(view.rect.left_top());
    let b = view.world(view.rect.right_bottom());
    let step = if view.camera.scale > 38.0 { 0.25 } else { 1.0 };
    for index in (a.x / step).floor() as i32..=(b.x / step).ceil() as i32 {
        let x = view.screen(Point::new(f64::from(index) * step, 0.0)).x;
        let major = step == 1.0 || index % 4 == 0;
        painter.vline(
            x,
            view.rect.y_range(),
            Stroke::new(1.0, if major { MAJOR } else { GRID }),
        );
    }
    for index in (a.y / step).floor() as i32..=(b.y / step).ceil() as i32 {
        let y = view.screen(Point::new(0.0, f64::from(index) * step)).y;
        let major = step == 1.0 || index % 4 == 0;
        painter.hline(
            view.rect.x_range(),
            y,
            Stroke::new(1.0, if major { MAJOR } else { GRID }),
        );
    }
}

fn rgb(color: [u8; 3]) -> Color32 {
    Color32::from_rgb(color[0], color[1], color[2])
}

fn floor(painter: &Painter, view: View, polygon: &[Point], color: [u8; 3]) {
    let flat: Vec<_> = polygon.iter().flat_map(|p| [p.x, p.y]).collect();
    if let Ok(indices) = earcutr::earcut(&flat, &[], 2) {
        let mut mesh = egui::Mesh::default();
        for point in polygon {
            mesh.colored_vertex(view.screen(*point), rgb(color));
        }
        mesh.indices = indices.into_iter().map(|index| index as u32).collect();
        painter.add(Shape::mesh(mesh));
    }
    let top = polygon.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let bottom = polygon
        .iter()
        .map(|p| p.y)
        .fold(f64::NEG_INFINITY, f64::max);
    if view.camera.scale > 25.0 {
        let visible_top = view.world(view.rect.left_top()).y;
        let visible_bottom = view.world(view.rect.right_bottom()).y;
        for row in (top.max(visible_top) / 0.22).ceil() as i32
            ..(bottom.min(visible_bottom) / 0.22).ceil() as i32
        {
            let y = f64::from(row) * 0.22;
            let mut crossings = Vec::new();
            for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                if (a.y > y) != (b.y > y) {
                    crossings.push(a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y));
                }
            }
            crossings.sort_by(f64::total_cmp);
            for span in crossings.chunks_exact(2) {
                painter.line_segment(
                    [
                        view.screen(Point::new(span[0], y)),
                        view.screen(Point::new(span[1], y)),
                    ],
                    Stroke::new(1.0, Color32::from_black_alpha(16)),
                );
            }
        }
    }
}

fn area_label(painter: &Painter, view: View, room: &RoomFace, name: Option<&str>) {
    let polygon = &room.polygon;
    let signed = polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| a.x * b.y - a.y * b.x)
        .sum::<f64>();
    if signed.abs() > 0.01 && view.camera.scale > 40.0 {
        let at = view.screen(room.interior());
        let area = signed.abs() / 2.0;
        let label = format!("{area:.1} m²");
        let label = name
            .filter(|n| !n.is_empty())
            .map_or_else(|| label.clone(), |name| format!("{name} · {label}"));
        let galley = painter.layout_no_wrap(label, FontId::proportional(13.0), INK);
        let label_rect = Rect::from_center_size(at, galley.size() + vec2(16.0, 8.0));
        painter.rect_filled(
            label_rect,
            12,
            Color32::from_rgba_unmultiplied(251, 249, 239, 223),
        );
        painter.galley(at - galley.size() / 2.0, galley, INK);
    }
}

fn draw_wall(
    painter: &Painter,
    view: View,
    project: &Project,
    wall: &Wall,
    selected: bool,
) -> [Pos2; 4] {
    let dir = (wall.b - wall.a) / wall.length();
    let side = Point::new(-dir.y, dir.x) * (wall.thickness / 2.);
    let start = project.join_cut(wall, true);
    let end = project.join_cut(wall, false);
    let corners = [
        wall.a - side + dir * start[0],
        wall.a + side + dir * start[1],
        wall.b + side + dir * end[1],
        wall.b - side + dir * end[0],
    ]
    .map(|p| view.screen(p));
    let ink = if selected { ACCENT } else { WALL };
    painter.add(Shape::convex_polygon(corners.to_vec(), ink, Stroke::NONE));
    for (key, a, b) in [
        (crate::finishes::SIDE_A, 1, 2),
        (crate::finishes::SIDE_B, 0, 3),
    ] {
        if let Some(f) = wall.finishes.get(key) {
            painter.line_segment([corners[a], corners[b]], Stroke::new(2.2, rgb(f.swatch())));
        }
    }
    if selected {
        painter.circle_filled(view.screen(wall.a), 4.0, PAPER);
        painter.circle_filled(view.screen(wall.b), 4.0, PAPER);
    }
    corners
}

fn draw_opening(
    painter: &Painter,
    view: View,
    wall: &Wall,
    item: &Opening,
    selected: bool,
    preview: bool,
) -> Rect {
    let a = view.screen(wall.point_at(item.offset - item.width / 2.0));
    let b = view.screen(wall.point_at(item.offset + item.width / 2.0));
    let d = b - a;
    let n = d.normalized().rot90() * (view.metres(wall.thickness) / 2.0 + 0.5);
    let ink = if selected || preview {
        ACCENT
    } else if item.kind == OpeningKind::Window {
        BLUE
    } else {
        LINE
    };
    painter.add(Shape::convex_polygon(
        vec![a + n, a - n, b - n, b + n],
        if item.kind == OpeningKind::Window {
            Color32::from_rgb(210, 231, 234)
        } else {
            PAPER
        },
        Stroke::new(1.0, ink),
    ));
    if item.kind == OpeningKind::Window {
        painter.line_segment([a, b], Stroke::new(1.1, ink));
        Rect::from_two_pos(a, b)
    } else {
        let hinge = if item.hinge_right { b } else { a };
        let closed = if item.hinge_right { -d } else { d };
        let radial = if item.reverse_swing {
            -d.rot90()
        } else {
            d.rot90()
        };
        let angle = item.angle.to_radians() as f32;
        let leaf = closed * angle.cos() + radial * angle.sin();
        let paint = item.finishes.get(crate::finishes::LEAF);
        painter.line_segment(
            [hinge, hinge + leaf],
            Stroke::new(
                if paint.is_some() { 2.6 } else { 1.2 },
                paint.map_or(ink, |f| rgb(f.swatch())),
            ),
        );
        if let Some(f) = item.finishes.get(crate::finishes::FRAME) {
            for p in [a, b] {
                painter.line_segment([p + n, p - n], Stroke::new(2., rgb(f.swatch())));
            }
        }
        let points: Vec<_> = (0..=16)
            .map(|i| {
                let angle = angle * i as f32 / 16.0;
                hinge + closed * angle.cos() + radial * angle.sin()
            })
            .collect();
        let bounds = Rect::from_points(&points);
        painter.add(Shape::line(points, Stroke::new(1.0, ink)));
        bounds
    }
}

fn draw_furniture(
    painter: &Painter,
    view: View,
    item: &Furniture,
    position: Point,
    selected: bool,
    ghost: bool,
    top_view: Option<egui::TextureId>,
) {
    let ink = if selected {
        ACCENT
    } else {
        rgb(item.color).gamma_multiply(0.65)
    };
    let material = if ghost {
        rgb(item.color).gamma_multiply(0.6)
    } else {
        rgb(item.color)
    };
    let surface =
        |key: &str, fallback| item.finishes.get(key).map_or(fallback, |f| rgb(f.swatch()));
    let material = match item.asset.as_str() {
        "coffee-table" | "desk" | "dining-table" => surface("top", material),
        "chair" => surface("seat", material),
        "rug" => surface("pile", material),
        "plant" => surface("leaves", material),
        "floor-lamp" => surface("shade", material),
        "bookcase" | "wardrobe" => surface("frame", material),
        "bed" => surface("frame", material),
        "sofa" | "armchair" => surface("upholstery", material),
        _ => material,
    };
    let size = item.plan_extents();
    let point = |x: f64, y: f64| {
        view.screen(
            position
                + rotate(
                    Point::new(x * f64::from(size.x), y * f64::from(size.z)),
                    item.rotation,
                ),
        )
    };
    let outline = |x1, y1, x2, y2, fill, width| {
        painter.add(Shape::convex_polygon(
            vec![point(x1, y1), point(x2, y1), point(x2, y2), point(x1, y2)],
            fill,
            Stroke::new(width, ink),
        ));
    };
    if let Some(texture) = top_view {
        let mut mesh = egui::Mesh::with_texture(texture);
        for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: point(x, y),
                uv: egui::pos2(
                    if item.pose.mirror_x
                        && !item.tilted()
                        && !item.pose.mirror_y
                        && item.finishes.is_empty()
                    {
                        0.5 - x as f32
                    } else {
                        x as f32 + 0.5
                    },
                    y as f32 + 0.5,
                ),
                color: if ghost {
                    Color32::from_white_alpha(160)
                } else {
                    Color32::WHITE
                },
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(Shape::mesh(mesh));
    } else if item.tilted() {
        let corners = item.floor_corners().map(|p| view.screen(p));
        for [a, b, c, d] in [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 2, 6, 4],
            [1, 3, 7, 5],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
        ] {
            let mut face = vec![corners[a], corners[b], corners[c], corners[d]];
            if (face[1] - face[0]).rot90().dot(face[2] - face[0]) > 0. {
                face.reverse();
            }
            painter.add(Shape::convex_polygon(face, material, Stroke::new(1., ink)));
        }
    } else {
        match item.asset.as_str() {
            "plant" | "floor-lamp" | "coffee-table" => {
                let corners = (0..32)
                    .map(|index| {
                        let a = f64::from(index) * std::f64::consts::TAU / 32.0;
                        point(a.cos() * 0.5, a.sin() * 0.5)
                    })
                    .collect();
                painter.add(Shape::convex_polygon(
                    corners,
                    material,
                    Stroke::new(1.2, ink),
                ));
                if item.asset == "plant" {
                    for index in 0..6 {
                        let a = f64::from(index) * std::f64::consts::TAU / 6.0;
                        painter.circle_filled(
                            point(a.cos() * 0.28, a.sin() * 0.28),
                            view.metres(item.width.min(item.depth) * 0.18),
                            material.linear_multiply(1.24),
                        );
                    }
                }
            }
            "sofa" | "armchair" => {
                outline(-0.5, -0.5, 0.5, 0.5, material, 1.4);
                outline(
                    -0.39,
                    -0.30,
                    0.39,
                    0.46,
                    surface("cushions", material.linear_multiply(1.18)),
                    1.0,
                );
                painter.line_segment(
                    [point(-0.39, -0.15), point(0.39, -0.15)],
                    Stroke::new(1.0, ink),
                );
                if item.asset == "sofa" {
                    for split in [-0.13, 0.13] {
                        painter.line_segment(
                            [point(split, -0.15), point(split, 0.46)],
                            Stroke::new(1.0, ink),
                        );
                    }
                }
            }
            "bed" => {
                outline(-0.5, -0.5, 0.5, 0.5, material, 1.4);
                outline(
                    -0.44,
                    -0.41,
                    0.44,
                    0.43,
                    surface("sheets", material.linear_multiply(1.15)),
                    1.0,
                );
                for x in [-0.41, 0.02] {
                    outline(x, -0.36, x + 0.39, -0.16, surface("pillows", PAPER), 1.0);
                }
                outline(
                    -0.44,
                    -0.10,
                    0.44,
                    0.43,
                    surface("duvet", material.linear_multiply(0.84)),
                    1.0,
                );
            }
            "rug" => {
                outline(-0.5, -0.5, 0.5, 0.5, material, 1.0);
                outline(-0.44, -0.41, 0.44, 0.41, Color32::TRANSPARENT, 1.0);
            }
            _ => outline(-0.5, -0.5, 0.5, 0.5, material, 1.2),
        }
    }
    if selected {
        let top = point(0., -0.52);
        let knob = top + (top - view.screen(position)).normalized() * 22.;
        painter.line_segment([top, knob], Stroke::new(1., ACCENT));
        painter.circle(knob, 4., PAPER, Stroke::new(1.4, ACCENT));
        outline(-0.52, -0.52, 0.52, 0.52, Color32::TRANSPARENT, 1.6);
        if item.tilted() {
            return;
        }
        for (x, y) in [(-0.52, -0.52), (-0.52, 0.52), (0.52, 0.52), (0.52, -0.52)] {
            painter.circle(point(x, y), 3.2, PAPER, Stroke::new(1.2, ACCENT));
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DimensionSide {
    Bottom,
    Left,
    Right,
}

impl DimensionSide {
    // Coordinates along the dimension line and outward from the plan.
    fn local(self, p: Point) -> (f64, f64) {
        match self {
            Self::Bottom => (p.x, p.y),
            Self::Left => (p.y, -p.x),
            Self::Right => (p.y, p.x),
        }
    }
    fn world(self, along: f64, out: f64) -> Point {
        match self {
            Self::Bottom => Point::new(along, out),
            Self::Left => Point::new(-out, along),
            Self::Right => Point::new(out, along),
        }
    }
}

fn exterior_spans(rooms: &[RoomFace], side: DimensionSide) -> Vec<(f64, f64, f64)> {
    let mut spans = Vec::new();
    for room in rooms {
        for (a, b) in room.polygon.iter().zip(room.polygon.iter().cycle().skip(1)) {
            let ((u, h), (v, k)) = (side.local(*a), side.local(*b));
            if (h - k).abs() < 1e-5
                && (if side == DimensionSide::Right {
                    v > u
                } else {
                    u > v
                })
            {
                spans.push((u.min(v), u.max(v), h));
            }
        }
    }
    spans.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut visible = Vec::new();
    for span in spans {
        if !visible
            .iter()
            .any(|&(a, b, _): &(f64, f64, f64)| a.max(span.0) < b.min(span.1) - 1e-5)
        {
            visible.push(span);
        }
    }
    visible
}

fn outer_dimensions(
    painter: &Painter,
    view: View,
    corners: &[Pos2],
    symbols: Rect,
    rooms: &[RoomFace],
) {
    if corners.is_empty() {
        return;
    }
    let units_per_pixel = 1. / f64::from(view.camera.scale);
    let mut left_spans = Vec::new();
    for side in [
        DimensionSide::Bottom,
        DimensionSide::Left,
        DimensionSide::Right,
    ] {
        let local = |p| side.local(view.world(p));
        let out = local(symbols.left_bottom())
            .1
            .max(local(symbols.right_top()).1);
        let mut offset = 26.;
        let draw = |(a, fa), (b, fb), outside| {
            let at = |v, h| view.screen(side.world(v, h));
            dimension_line(
                painter,
                [at(a, fa), at(b, fb)],
                [at(a, outside), at(b, outside)],
                &format!("{:.2} m", b - a),
                INK,
            );
        };
        for (a, b, h) in exterior_spans(rooms, side) {
            if (b - a) / units_per_pixel < 70. {
                continue;
            }
            if side == DimensionSide::Right
                && left_spans
                    .iter()
                    .any(|&(u, v): &(f64, f64)| (u - a).abs() < 1e-5 && (v - b).abs() < 1e-5)
            {
                continue;
            }
            if side == DimensionSide::Left {
                left_spans.push((a, b));
            }
            draw((a, h), (b, h), out + 23. * units_per_pixel);
            offset = 50.;
        }
        if side == DimensionSide::Right {
            continue;
        }
        let mut first = local(corners[0]);
        let mut last = first;
        for p in corners.iter().copied().map(local) {
            if p.0 < first.0 || (p.0 == first.0 && p.1 > first.1) {
                first = p;
            }
            if p.0 > last.0 || (p.0 == last.0 && p.1 > last.1) {
                last = p;
            }
        }
        if (last.0 - first.0) / units_per_pixel >= 70. {
            draw(first, last, out + offset * units_per_pixel);
        }
    }
}

fn measure(painter: &Painter, view: View, a: Point, b: Point) {
    painter.circle_filled(view.screen(a), 3.0, ACCENT);
    painter.circle_filled(view.screen(b), 3.0, ACCENT);
    dimension(
        painter,
        view.screen(a),
        view.screen(b),
        12.0,
        &format!("{:.3} m", a.dist(b)),
        ACCENT,
    );
}

fn dimension(painter: &Painter, a: Pos2, b: Pos2, offset: f32, text: &str, color: Color32) {
    let n = (b - a).normalized().rot90() * offset;
    dimension_line(painter, [a, b], [a + n, b + n], text, color);
}

fn dimension_line(
    painter: &Painter,
    [a, b]: [Pos2; 2],
    [first, last]: [Pos2; 2],
    text: &str,
    color: Color32,
) {
    if first.distance(last) < 4. {
        return;
    }
    let tangent = (last - first).normalized();
    let normal = tangent.rot90();
    let outward = (first - a).normalized();
    let extension = Stroke::new(0.8, color.gamma_multiply(0.60));
    for (point, tip) in [(a, first), (b, last)] {
        if !painter
            .clip_rect()
            .intersects(Rect::from_two_pos(point, tip).expand(5.))
        {
            continue;
        }
        painter.extend(Shape::dashed_line(
            &[point + outward * 3., tip + outward * 4.],
            extension,
            3.5,
            2.5,
        ));
    }
    let label = painter.layout_no_wrap(
        text.into(),
        FontId::new(15., egui::FontFamily::Name("measurements".into())),
        color,
    );
    let half = label.size().x * 0.5 + 4.;
    let anchor = first.lerp(last, 0.5);
    let fits = first.distance(last) > 2. * half + 12.;
    let stroke = Stroke::new(1.25, color);
    if fits {
        painter.line_segment([first, anchor - tangent * half], stroke);
        painter.line_segment([anchor + tangent * half, last], stroke);
    } else {
        painter.line_segment([first, last], stroke);
    }
    for (tip, dir) in [(first, tangent), (last, -tangent)] {
        let tail = tip + dir * 5.5;
        painter.add(Shape::convex_polygon(
            vec![tip, tail + normal * 2.7, tail - normal * 2.7],
            color,
            Stroke::NONE,
        ));
    }
    let center = if fits { anchor } else { anchor + outward * 12. };
    let mut angle = tangent.angle();
    if angle >= std::f32::consts::FRAC_PI_2 {
        angle -= std::f32::consts::PI;
    }
    if angle < -std::f32::consts::FRAC_PI_2 {
        angle += std::f32::consts::PI;
    }
    let rotation = egui::emath::Rot2::from_angle(angle);
    let hw = label.size().x * 0.5 + 3.;
    let hh = label.size().y * 0.5;
    painter.add(Shape::convex_polygon(
        [vec2(-hw, -hh), vec2(hw, -hh), vec2(hw, hh), vec2(-hw, hh)]
            .map(|p| center + rotation * p)
            .to_vec(),
        PAPER,
        Stroke::NONE,
    ));
    let text = egui::epaint::TextShape::new(center - label.size() * 0.5, label, color);
    painter.add(text.with_angle_and_anchor(angle, Align2::CENTER_CENTER));
}

#[cfg(test)]
mod gesture_tests {
    use super::*;
    #[test]
    fn marquee_enclosing_the_bedroom_picks_the_room_and_dimensions_use_clear_spans() {
        let project = Project::demo();
        let rooms = project.faces();
        let i = rooms
            .iter()
            .position(|r| r.contains(Point::new(3., 0.)))
            .unwrap();
        assert_eq!(
            collect_box(&project, &rooms, Point::new(0.9, -3.), Point::new(5., 3.)),
            [Selection::Room(i)]
        );
        let mut widths: Vec<_> = exterior_spans(&rooms, DimensionSide::Bottom)
            .into_iter()
            .map(|(a, b, _)| ((b - a) * 100.).round() as i32)
            .collect();
        widths.sort();
        assert_eq!(widths, [322, 522]);
        let depth = exterior_spans(&rooms, DimensionSide::Left);
        assert_eq!(depth.len(), 1);
        assert!((depth[0].1 - depth[0].0 - 5.10).abs() < 1e-5);
    }
    #[test]
    fn wall_drawing_preserves_a_snap_on_an_angled_host() {
        let mut p = Project::default();
        p.add_wall(Point::new(0., 0.), Point::new(4., 1.));
        let mut e = Editor::new(p);
        e.start = Some(Point::new(2., 3.));
        let view = View {
            rect: Rect::EVERYTHING,
            camera: PlanCamera {
                center: Point::default(),
                scale: 80.,
            },
        };
        let on_host = Point::new(2.04, 0.51);
        let end = constrained_wall_end(&e, on_host, view, true);
        assert!(e.project.walls[0].contains_point(end));
    }
    #[test]
    fn empty_floor_inside_a_room_is_selectable() {
        let mut project = Project::default();
        assert!(project.add_room(Point::new(0.0, 0.0), Point::new(4.0, 3.0)));
        let view = View {
            rect: Rect::from_min_size(Pos2::ZERO, egui::Vec2::splat(500.0)),
            camera: PlanCamera::default(),
        };
        assert!(selection_at(&project, &project.faces(), Point::new(2.0, 1.5), view).is_some());
    }
    #[test]
    fn native_plan_gestures_move_objects_groups_rooms_and_walls() {
        let mut p = Project::default();
        p.add_room(Point::new(-3., -2.), Point::new(3., 2.));
        for x in [-1., 1.] {
            p.furniture.push(Furniture {
                finishes: Default::default(),
                id: p.next_id(),
                asset: "chair".into(),
                name: "Chair".into(),
                position: Point::new(x, 0.),
                width: 0.6,
                depth: 0.6,
                height: 0.8,
                rotation: 0.,
                elevation: 0.,
                pose: Default::default(),
                color: [100; 3],
                light: None,
            });
        }
        let mut editor = Editor::new(p.clone());
        editor.camera.center = Point::default();
        editor.camera.scale = 50.;
        editor.fit_plan = false;
        let catalog = Catalog {
            items: Vec::new(),
            generation: 0,
        };
        let ctx = egui::Context::default();
        crate::ui::configure(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let mut t = 0.;
        let mut frame = |e: &mut Editor, events: Vec<egui::Event>| {
            t += 0.016;
            let input = egui::RawInput {
                screen_rect: Some(screen),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| draw(ui, e, &catalog));
            });
        };
        frame(&mut editor, vec![]);
        frame(&mut editor, vec![]);
        let mut gesture = |e: &mut Editor, a: Pos2, b: Pos2| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(e, vec![egui::Event::PointerMoved(a)]);
            frame(e, vec![button(a, true)]);
            if a != b {
                frame(e, vec![egui::Event::PointerMoved(b)]);
            }
            frame(e, vec![button(b, false)]);
            frame(e, vec![]);
        };
        let pos = egui::pos2;
        gesture(&mut editor, pos(350., 300.), pos(350., 300.));
        assert_eq!(editor.selected, [Selection::Furniture(5)]);
        gesture(&mut editor, pos(350., 300.), pos(350., 330.));
        assert!((editor.project.furniture[0].position.y - 0.6).abs() < 0.001);
        editor.undo();
        gesture(&mut editor, pos(310., 260.), pos(490., 340.));
        assert_eq!(
            editor.selected,
            [Selection::Furniture(5), Selection::Furniture(6)]
        );
        gesture(&mut editor, pos(450., 300.), pos(475., 325.));
        assert_eq!(editor.project.furniture[0].position, Point::new(-0.5, 0.5));
        assert_eq!(editor.project.furniture[1].position, Point::new(1.5, 0.5));
        editor.undo();
        gesture(&mut editor, pos(400., 370.), pos(400., 370.));
        assert_eq!(editor.selected, [Selection::Room(0)]);
        gesture(&mut editor, pos(400., 370.), pos(420., 370.));
        assert!((editor.project.walls[0].a.x - p.walls[0].a.x - 0.4).abs() < 1e-6);
        editor.undo();
        gesture(&mut editor, pos(554., 300.), pos(574., 300.));
        assert!((editor.rooms[0].area() - 25.6).abs() < 1e-6);
        editor.undo();
        assert_eq!(editor.project, p);
    }
}
