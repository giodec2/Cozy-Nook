//! Object-space bounds and screen-sized controls for a single furniture selection.
use crate::{
    editor::{Editor, Gesture, Selection},
    model::Furniture,
    scene::SceneViewport,
    ui::{ACCENT, INK, PAPER},
};
use bevy::math::{Quat, Vec3};
use bevy_egui::egui::{
    self, Align2, Color32, CursorIcon, FontId, Painter, PointerButton, Pos2, Rect, Response, Shape,
    Stroke, Ui, Vec2, vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Move,
    Rotate,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Axis {
    X,
    Y,
    Z,
}
const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];
impl Axis {
    fn direction(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::X => Color32::from_rgb(209, 62, 54),
            Self::Y => Color32::from_rgb(29, 147, 83),
            Self::Z => Color32::from_rgb(58, 103, 214),
        }
    }
    fn spoke(self, angle: f32) -> Vec3 {
        let start = match self {
            Self::X => Vec3::Y,
            Self::Y => Vec3::Z,
            Self::Z => Vec3::X,
        };
        Quat::from_axis_angle(self.direction(), angle) * start
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Control {
    Move,
    Lift,
    Turn,
    MirrorX,
    MirrorY,
    Paint,
    Delete,
    Done,
    Reset,
    Slide(Axis),
    Ring(Axis),
}
impl Control {
    fn hint(self) -> &'static str {
        match self {
            Self::Move => "Move along an axis",
            Self::Lift => "Drag to raise or lower",
            Self::Turn => "Drag to turn · Click for X/Y/Z rings",
            Self::MirrorX => "Mirror left / right",
            Self::MirrorY => "Mirror top / bottom",
            Self::Paint => "Paint surface",
            Self::Delete => "Delete piece",
            Self::Done => "Return to object controls",
            Self::Reset => "Reset rotation",
            Self::Slide(a) => match a {
                Axis::X => "Drag along X",
                Axis::Y => "Drag along Y · elevation",
                Axis::Z => "Drag along Z",
            },
            Self::Ring(a) => match a {
                Axis::X => "Rotate around X",
                Axis::Y => "Rotate around Y",
                Axis::Z => "Rotate around Z",
            },
        }
    }
}

pub struct Drag {
    pub original: Furniture,
    control: Control,
    start: Pos2,
    // Preserve the angle where the pointer first touched the ring, including on an edge-on view.
    ring_start: f32,
}

struct Overlay<'a> {
    paintable: bool,
    view: &'a SceneViewport,
    rect: Rect,
    centre: Vec3,
    pivot: Pos2,
    radius: f32,
    bar: Pos2,
    mode: Option<Mode>,
}
impl<'a> Overlay<'a> {
    fn new(view: &'a SceneViewport, rect: Rect, f: &Furniture, mode: Option<Mode>) -> Option<Self> {
        if rect.width() < 40. || rect.height() < 40. {
            return None;
        }
        let centre = f.centre();
        let pivot = view.screen(rect, centre)?;
        let corners = f
            .corners()
            .into_iter()
            .filter_map(|p| view.screen(rect, p))
            .collect::<Vec<_>>();
        let bounds = Rect::from_points(&corners);
        if !bounds.intersects(rect) {
            return None;
        }
        // The toolbar follows the selection. Keep the centre free for direct body drags.
        let half: f32 = if mode.is_some() { 72. } else { 123. };
        let bar_x = pivot.x.clamp(
            rect.left() + half.min(rect.width() / 2.),
            rect.right() - half.min(rect.width() / 2.),
        );
        let below = if mode.is_some() {
            pivot.y + 91.
        } else {
            bounds.bottom() + 25.
        };
        let above = if mode.is_some() {
            pivot.y - 91.
        } else {
            bounds.top() - 25.
        };
        let bar_y = if below + 20. <= rect.bottom() {
            below
        } else {
            above
        }
        .clamp(rect.top() + 20., rect.bottom() - 20.);
        let radius = view.world_per_point(rect, centre) * 65.;
        Some(Self {
            paintable: false,
            view,
            rect,
            centre,
            pivot,
            radius,
            bar: egui::pos2(bar_x, bar_y),
            mode,
        })
    }
    fn buttons(&self) -> Vec<(Control, Rect)> {
        let (all, step, w): (&[Control], f32, f32) = match self.mode {
            None => (
                &[
                    Control::Move,
                    Control::Lift,
                    Control::Turn,
                    Control::MirrorX,
                    Control::MirrorY,
                    Control::Paint,
                    Control::Delete,
                ],
                34.,
                32.,
            ),
            Some(Mode::Rotate) => (&[Control::Done, Control::Reset], 70., 66.),
            Some(Mode::Move) => (&[Control::Done], 70., 66.),
        };
        let controls = all
            .iter()
            .copied()
            .filter(|c| *c != Control::Paint || self.paintable)
            .collect::<Vec<_>>();
        controls
            .iter()
            .enumerate()
            .map(|(i, c)| {
                (
                    *c,
                    Rect::from_center_size(
                        self.bar + vec2((i as f32 - (controls.len() - 1) as f32 * 0.5) * step, 0.),
                        vec2(w, 32.),
                    ),
                )
            })
            .collect()
    }
    fn ring_point(&self, axis: Axis, angle: f32) -> Option<Pos2> {
        self.view
            .screen(self.rect, self.centre + self.radius * axis.spoke(angle))
    }
    fn axis_end(&self, axis: Axis) -> Option<Pos2> {
        self.view.screen(
            self.rect,
            self.centre + axis.direction() * self.radius * 1.12,
        )
    }
    fn segments(&self, axis: Axis) -> impl Iterator<Item = (Pos2, Pos2, f32)> + '_ {
        (0..72).filter_map(move |i| {
            let step = std::f32::consts::TAU / 72.;
            let a = i as f32 * step;
            Some((
                self.ring_point(axis, a)?,
                self.ring_point(axis, a + step)?,
                a,
            ))
        })
    }
    fn ring_hit(&self, axis: Axis, p: Pos2) -> Option<(f32, f32)> {
        self.segments(axis)
            .map(|(a, b, t)| {
                let u = along(a, b, p);
                let angle = t + u * std::f32::consts::TAU / 72.;
                // Break ties at projected crossings in favour of the near arc.
                let distance = (a + (b - a) * u).distance(p);
                let near = axis
                    .spoke(angle)
                    .dot(self.view.ray(self.rect, self.pivot).direction);
                (distance + near * 0.3, angle)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
    fn hit(&self, p: Pos2) -> Option<Control> {
        if let Some((c, _)) = self.buttons().into_iter().find(|(_, r)| r.contains(p)) {
            return Some(c);
        }
        match self.mode {
            Some(Mode::Rotate) => AXES
                .into_iter()
                .filter_map(|a| Some((self.ring_hit(a, p)?.0, Control::Ring(a))))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(d, _)| *d < 8.)
                .map(|(_, c)| c),
            Some(Mode::Move) => AXES
                .into_iter()
                .filter_map(|axis| {
                    let end = self.axis_end(axis)?;
                    let start = self.pivot + (end - self.pivot) * 0.18;
                    let u = along(start, end, p);
                    Some((
                        (start + (end - start) * u).distance(p),
                        Control::Slide(axis),
                    ))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(d, _)| *d < 10.)
                .map(|(_, c)| c),
            None => None,
        }
    }
    fn paint(&self, p: &Painter, hover: Option<Control>) {
        match self.mode {
            Some(Mode::Rotate) => {
                let sight = self.view.ray(self.rect, self.pivot).direction;
                for front in [false, true] {
                    for axis in AXES {
                        for (a, b, t) in self.segments(axis) {
                            if (axis.spoke(t).dot(sight) < 0.) != front {
                                continue;
                            }
                            let bold = hover == Some(Control::Ring(axis));
                            let color = if front {
                                axis.color()
                            } else {
                                axis.color().gamma_multiply(0.52)
                            };
                            p.line_segment(
                                [a, b],
                                Stroke::new(
                                    if bold {
                                        4.
                                    } else if front {
                                        3.
                                    } else {
                                        1.6
                                    },
                                    color,
                                ),
                            );
                        }
                    }
                }
            }
            Some(Mode::Move) => {
                for a in AXES {
                    if let Some(end) = self.axis_end(a) {
                        let v = end - self.pivot;
                        p.arrow(
                            self.pivot,
                            v,
                            Stroke::new(
                                if hover == Some(Control::Slide(a)) {
                                    4.
                                } else {
                                    2.6
                                },
                                a.color(),
                            ),
                        );
                        p.circle_filled(end, 9., a.color());
                        p.text(
                            end,
                            Align2::CENTER_CENTER,
                            a.label(),
                            FontId::proportional(11.),
                            Color32::WHITE,
                        );
                    }
                }
            }
            None => {}
        }
        let buttons = self.buttons();
        for (c, r) in &buttons {
            let at = r.center();
            let ink = if hover == Some(*c) {
                Color32::WHITE
            } else {
                INK
            };
            p.rect_filled(
                r.translate(vec2(0., 1.5)),
                16.,
                Color32::from_black_alpha(65),
            );
            p.rect_filled(*r, 16., if hover == Some(*c) { ACCENT } else { PAPER });
            if matches!(c, Control::Done | Control::Reset) {
                p.text(
                    at,
                    Align2::CENTER_CENTER,
                    if *c == Control::Done { "Done" } else { "Reset" },
                    FontId::proportional(13.),
                    ink,
                );
            } else {
                paint_icon(p, *c, at, ink);
            }
        }
    }
}

fn along(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let ab = b - a;
    ((p - a).dot(ab) / ab.length_sq().max(0.00001)).clamp(0., 1.)
}

fn paint_icon(p: &Painter, c: Control, at: Pos2, col: Color32) {
    let s = Stroke::new(1.7, col);
    let point = |x, y| at + vec2(x, y);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| point(x, y)).collect(),
            s,
        ));
    };
    match c {
        Control::Move | Control::Lift => {
            path(&[(0., -8.), (0., 8.)]);
            path(&[(-3., -4.), (0., -8.), (3., -4.)]);
            path(&[(-3., 4.), (0., 8.), (3., 4.)]);
            if c == Control::Move {
                path(&[(-8., 0.), (8., 0.)]);
                path(&[(-4., -3.), (-8., 0.), (-4., 3.)]);
                path(&[(4., -3.), (8., 0.), (4., 3.)]);
            }
        }
        Control::Turn => {
            let arc = (0..27)
                .map(|i| {
                    let t = 0.65 + i as f32 * 0.19;
                    point(7. * t.cos(), 7. * t.sin())
                })
                .collect();
            p.add(Shape::line(arc, s));
            path(&[(8., -7.), (8., -2.), (3., -3.)]);
        }
        Control::MirrorX | Control::MirrorY => {
            let pt = |x: f32, y: f32| {
                if c == Control::MirrorX {
                    point(x, y)
                } else {
                    point(y, x)
                }
            };
            p.line_segment([pt(0., -8.), pt(0., 8.)], s);
            for k in [-1., 1.] {
                p.add(Shape::convex_polygon(
                    vec![pt(k * 3., 5.), pt(k * 8., 5.), pt(k * 3., -4.)],
                    if k > 0. { col } else { Color32::TRANSPARENT },
                    s,
                ));
            }
        }
        Control::Paint => crate::paint_ui::roller(p, at, col),
        Control::Delete => {
            path(&[(-5., -3.), (-4., 7.), (4., 7.), (5., -3.)]);
            path(&[(-7., -5.), (7., -5.)]);
            path(&[(-2., -7.), (2., -7.)]);
        }
        _ => {}
    }
}

fn angle_between(a: Vec2, b: Vec2) -> f32 {
    (a.x * b.y - a.y * b.x).atan2(a.dot(b))
}
fn plane_angle(overlay: &Overlay, axis: Axis, start: Pos2, pos: Pos2) -> Option<f32> {
    let normal = axis.direction();
    let on_plane = |p| {
        let ray = overlay.view.ray(overlay.rect, p);
        let denom = ray.direction.dot(normal);
        if denom.abs() < 0.065 {
            return None;
        }
        let t = (overlay.centre - ray.origin).dot(normal) / denom;
        if t <= 0. {
            return None;
        }
        (ray.origin + t * ray.direction - overlay.centre).try_normalize()
    };
    let (a, b) = (on_plane(start)?, on_plane(pos)?);
    Some(a.cross(b).dot(normal).atan2(a.dot(b)))
}

fn ring_angle(overlay: &Overlay, axis: Axis, drag: &Drag, pos: Pos2) -> f32 {
    if let Some(angle) = plane_angle(overlay, axis, drag.start, pos) {
        return angle;
    }
    // A ring viewed edge-on projects to a line. Its projected tangent is still draggable.
    let a = overlay.ring_point(axis, drag.ring_start - 0.1);
    let b = overlay.ring_point(axis, drag.ring_start + 0.1);
    a.zip(b).map_or(0., |(a, b)| {
        let d = b - a;
        (pos - drag.start).dot(d.normalized()) * 0.2 / d.length().max(2.)
    })
}

fn preview(drag: &Drag, view: &SceneViewport, rect: Rect, pos: Pos2) -> Option<Furniture> {
    let mut f = drag.original.clone();
    let overlay = Overlay::new(view, rect, &f, None)?;
    let delta = pos - drag.start;
    match drag.control {
        Control::Lift | Control::Slide(_) => {
            let axis = if let Control::Slide(a) = drag.control {
                a
            } else {
                Axis::Y
            };
            let dir = axis.direction();
            // The direct elevation handle always responds to vertical screen travel, even overhead.
            let shift = if drag.control == Control::Lift {
                -delta.y * view.world_per_point(rect, overlay.centre)
            } else {
                let ray = view.ray(rect, pos);
                let coord = |p| {
                    let ray = view.ray(rect, p);
                    let dot = ray.direction.dot(dir);
                    let d = ray.origin - overlay.centre;
                    (d.dot(dir) - dot * d.dot(ray.direction)) / (1. - dot * dot).max(0.00001)
                };
                if ray.direction.cross(dir).length() < 0.075 {
                    -delta.y * view.world_per_point(rect, overlay.centre)
                } else {
                    coord(pos) - coord(drag.start)
                }
            };
            match axis {
                Axis::X => f.position.x = (f.position.x + f64::from(shift)).clamp(-10000., 10000.),
                Axis::Y => f.elevation = (f.elevation + f64::from(shift)).clamp(0., 100.),
                Axis::Z => f.position.y = (f.position.y + f64::from(shift)).clamp(-10000., 10000.),
            };
        }
        Control::Turn => {
            let a = drag.start - overlay.pivot;
            let b = pos - overlay.pivot;
            if a.length() < 3. || b.length() < 3. {
                return None;
            }
            let heading = plane_angle(&overlay, Axis::Y, drag.start, pos)
                .map_or_else(|| angle_between(a, b), |angle| -angle);
            f.rotation += f64::from(heading);
        }
        Control::Ring(axis) => {
            let angle = ring_angle(&overlay, axis, drag, pos);
            if angle.abs() > f32::EPSILON {
                f.set_orientation(Quat::from_axis_angle(axis.direction(), angle) * f.orientation());
            }
        }
        _ => return None,
    }
    Some(f)
}

pub fn bounds(p: &Painter, view: &SceneViewport, rect: Rect, f: &Furniture) {
    let corners = f.corners().map(|p| view.screen(rect, p));
    let stroke = Stroke::new(1.5, Color32::from_rgb(48, 173, 113));
    for (i, a) in corners.iter().enumerate() {
        for bit in [1, 2, 4] {
            if i & bit == 0
                && let Some((a, b)) = a.zip(corners[i | bit])
            {
                p.line_segment([a, b], stroke);
            }
        }
    }
}

fn structure_roller(ui: &Ui, r: &Response, view: &SceneViewport, e: &mut Editor) -> bool {
    let centre = match e.selected.as_slice() {
        [Selection::Room(i)] => e.rooms.get(*i).map(|room| {
            let p = room.interior();
            Vec3::new(p.x as f32, 0.12, p.y as f32)
        }),
        _ if !view.show_walls => return false,
        [Selection::Wall(id)] => e.project.walls.iter().find(|w| w.id == *id).map(|w| {
            let p = w.a.midpoint(w.b);
            Vec3::new(p.x as f32, w.height as f32 * 0.62, p.y as f32)
        }),
        [Selection::Opening(id)] => e
            .project
            .openings
            .iter()
            .find(|o| {
                o.id == *id && (o.kind == crate::model::OpeningKind::Door || o.model.is_some())
            })
            .and_then(|o| {
                let w = e.project.walls.iter().find(|w| w.id == o.wall)?;
                let p = w.point_at(o.offset);
                Some(Vec3::new(
                    p.x as f32,
                    (o.sill + o.height * 0.65) as f32,
                    p.y as f32,
                ))
            }),
        _ => None,
    };
    let Some(p) = centre
        .and_then(|p| view.screen(r.rect, p))
        .filter(|p| r.rect.shrink(18.).contains(*p))
    else {
        return false;
    };
    let hovered =
        r.hovered() && ui.input(|i| i.pointer.hover_pos().is_some_and(|q| q.distance(p) <= 17.));
    let painter = ui.painter_at(r.rect);
    painter.circle(
        p,
        16.,
        if hovered { ACCENT } else { PAPER },
        Stroke::new(1., Color32::from_black_alpha(65)),
    );
    crate::paint_ui::roller(&painter, p, if hovered { Color32::WHITE } else { INK });
    if hovered {
        r.clone().on_hover_text_at_pointer("Paint surface");
        if r.clicked_by(PointerButton::Primary) {
            e.paint.open = true;
            ui.ctx().request_repaint();
            return true;
        }
    }
    false
}

/// Returns true when the overlay owns this pointer gesture.
pub fn interact(
    ui: &Ui,
    r: &Response,
    view: &SceneViewport,
    e: &mut Editor,
    catalog: &crate::catalog::Catalog,
) -> bool {
    let [Selection::Furniture(id)] = e.selected.as_slice() else {
        return structure_roller(ui, r, view, e);
    };
    let id = *id;
    let Some(f) = e.project.furniture.iter().find(|f| f.id == id) else {
        return false;
    };
    if f.structural() || f.site().is_some() {
        return false;
    }
    let mode = e
        .gizmo_mode
        .filter(|(target, _)| *target == id)
        .map(|(_, m)| m);
    let mut overlay = Overlay::new(view, r.rect, f, mode);
    if let Some(o) = &mut overlay {
        o.paintable = catalog
            .get(&f.asset)
            .is_some_and(|entry| !crate::finishes::furniture_slots(entry).is_empty());
    }
    let pos = ui.input(|i| i.pointer.interact_pos());
    let active = matches!(e.gesture, Some(Gesture::Transform(_)));
    let hit = pos
        .filter(|_| r.hovered())
        .and_then(|p| overlay.as_ref()?.hit(p));
    if let Some(o) = &overlay {
        o.paint(&ui.painter_at(r.rect), hit);
        if let Some(c) = hit {
            ui.ctx().set_cursor_icon(match c {
                Control::Lift => CursorIcon::ResizeVertical,
                Control::Turn | Control::Slide(_) | Control::Ring(_) => CursorIcon::Grab,
                _ => CursorIcon::PointingHand,
            });
            if !active {
                r.clone().on_hover_text_at_pointer(c.hint());
            }
        }
    }
    if active
        || (e.gesture.is_none()
            && !ui.input(|i| i.modifiers.alt || i.modifiers.shift)
            && r.drag_started_by(PointerButton::Primary))
    {
        if !active {
            let Some(start) = ui.input(|i| i.pointer.press_origin()) else {
                return false;
            };
            let Some(o) = overlay else { return false };
            let Some(control) = o.hit(start) else {
                return false;
            };
            let ring_start = if let Control::Ring(a) = control {
                o.ring_hit(a, start).map_or(0., |h| h.1)
            } else {
                0.
            };
            e.gesture = Some(Gesture::Transform(Drag {
                original: f.clone(),
                control,
                start,
                ring_start,
            }));
        }
        if let Some(Gesture::Transform(drag)) = &e.gesture
            && let Some(next) = pos.and_then(|p| preview(drag, view, r.rect, p))
        {
            e.preview_transform(next);
        }
        if r.drag_stopped_by(PointerButton::Primary) {
            e.finish_move();
        } else if !ui.input(|i| i.pointer.primary_down()) {
            e.cancel_gesture();
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        return true;
    }
    if let Some(c) = hit
        && r.clicked_by(PointerButton::Primary)
        && !ui.input(|i| i.modifiers.alt || i.modifiers.shift)
    {
        match c {
            Control::Move => e.gizmo_mode = Some((id, Mode::Move)),
            Control::Turn => e.gizmo_mode = Some((id, Mode::Rotate)),
            Control::Done => e.gizmo_mode = None,
            Control::Paint => {
                e.paint.open = true;
            }
            Control::Delete => e.remove(),
            Control::MirrorX | Control::MirrorY | Control::Reset => {
                e.edit(|p| {
                    let f = p
                        .furniture
                        .iter_mut()
                        .find(|f| f.id == id)
                        .ok_or("Furniture was removed")?;
                    match c {
                        Control::MirrorX => f.pose.mirror_x ^= true,
                        Control::MirrorY => f.pose.mirror_y ^= true,
                        _ => {
                            f.rotation = 0.;
                            f.pose.pitch = 0.;
                            f.pose.roll = 0.;
                        }
                    }
                    Ok(())
                });
            }
            _ => {}
        }
        ui.ctx().request_repaint();
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Point, Project};
    struct Canvas {
        catalog: crate::catalog::Catalog,
        ctx: egui::Context,
        editor: Editor,
        view: SceneViewport,
        rect: Rect,
        time: f64,
    }
    impl Canvas {
        fn new() -> Self {
            let mut project = Project::demo();
            let mut f = project.furniture.remove(1);
            f.position = Point::default();
            f.elevation = 1.;
            let id = f.id;
            let mut plan = Project::default();
            plan.furniture.push(f);
            let mut editor = Editor::new(plan);
            editor.select(Some(Selection::Furniture(id)));
            let mut view = SceneViewport::default();
            view.resize(800, 600);
            let mut canvas = Self {
                catalog: crate::catalog::Catalog::from_items(vec![]),
                ctx: egui::Context::default(),
                editor,
                view,
                rect: Rect::from_min_size(Pos2::ZERO, vec2(800., 600.)),
                time: 0.,
            };
            canvas.frame(vec![]);
            canvas
        }
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.016;
            let _ = self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(self.rect),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let (_, r) = ui.allocate_exact_size(
                                self.rect.size(),
                                egui::Sense::click_and_drag(),
                            );
                            interact(ui, &r, &self.view, &mut self.editor, &self.catalog);
                        });
                },
            );
        }
        fn piece(&self) -> &Furniture {
            &self.editor.project.furniture[0]
        }
        fn layout(&self) -> Overlay<'_> {
            Overlay::new(
                &self.view,
                self.rect,
                self.piece(),
                self.editor.gizmo_mode.map(|(_, m)| m),
            )
            .unwrap()
        }
        fn button(&self, c: Control) -> Pos2 {
            self.layout()
                .buttons()
                .into_iter()
                .find(|(k, _)| *k == c)
                .unwrap()
                .1
                .center()
        }
        fn pointer(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            }]);
        }
        fn gesture(&mut self, at: Pos2, to: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.pointer(at, true);
            if at != to {
                self.frame(vec![egui::Event::PointerMoved(at + (to - at) * 0.4)]);
                self.frame(vec![egui::Event::PointerMoved(to)]);
            }
            self.pointer(to, false);
        }
        fn click(&mut self, c: Control) {
            let at = self.button(c);
            self.gesture(at, at);
        }
    }

    #[test]
    fn click_turn_opens_world_rings_and_each_ring_tracks_its_own_plane() {
        let mut c = Canvas::new();
        let original = c.piece().clone();
        c.click(Control::Turn);
        assert!(matches!(c.editor.gizmo_mode, Some((_, Mode::Rotate))));
        for axis in AXES {
            let o = c.layout();
            let t = (0..60)
                .map(|i| i as f32 * 0.1)
                .find(|a| o.hit(o.ring_point(axis, *a).unwrap()) == Some(Control::Ring(axis)))
                .unwrap();
            let (at, to) = (
                o.ring_point(axis, t).unwrap(),
                o.ring_point(axis, t + 0.65).unwrap(),
            );
            c.gesture(at, to);
            let expected = Quat::from_axis_angle(axis.direction(), 0.65) * original.orientation();
            assert!(
                c.piece().orientation().dot(expected).abs() > 0.99999,
                "{axis:?}"
            );
            c.editor.undo();
            assert_eq!(c.piece(), &original);
        }
        c.click(Control::Done);
        let at = c.button(Control::Turn);
        let pivot = c.piece().centre();
        let start = c.view.ray(c.rect, at).plane(pivot.y).unwrap();
        let offset = Vec3::new(start.x as f32 - pivot.x, 0., start.y as f32 - pivot.z);
        let end = pivot + Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * offset;
        let to = c.view.screen(c.rect, end).unwrap();
        c.gesture(at, to);
        assert!(
            (c.piece().rotation - original.rotation - std::f64::consts::FRAC_PI_2).abs() < 0.001
        );
        assert!(c.editor.gizmo_mode.is_none());
        c.click(Control::Turn);
        c.click(Control::Reset);
        assert_eq!(c.piece().orientation(), Quat::IDENTITY);
    }

    #[test]
    fn translation_handles_constrain_motion_and_mirrors_are_independently_undoable() {
        let mut c = Canvas::new();
        let original = c.piece().clone();
        let at = c.button(Control::Lift);
        c.gesture(at, at + vec2(13., -36.));
        assert!(c.piece().elevation > original.elevation);
        assert_eq!(c.piece().position, original.position);
        c.editor.undo();
        assert_eq!(c.piece(), &original);
        c.click(Control::Move);
        for axis in AXES {
            let o = c.layout();
            let end = o.axis_end(axis).unwrap();
            let at = o.pivot + (end - o.pivot) * 0.8;
            let to = at + (end - o.pivot) * 0.56;
            c.gesture(at, to);
            let shift = c.piece().centre() - original.centre();
            assert!(
                shift.dot(axis.direction()) > 0.1 && shift.cross(axis.direction()).length() < 1e-5,
                "{axis:?} {shift:?}"
            );
            c.editor.undo();
            assert_eq!(c.piece(), &original);
        }
        c.click(Control::Done);
        c.click(Control::MirrorX);
        c.click(Control::MirrorY);
        assert!(c.piece().pose.mirror_x && c.piece().pose.mirror_y);
        c.editor.undo();
        assert!(c.piece().pose.mirror_x && !c.piece().pose.mirror_y);
        c.editor.undo();
        assert_eq!(c.piece(), &original);
        assert!(!c.editor.can_undo());
    }
}
