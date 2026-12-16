//! Magnets work on the projected footprint, including tilted and mirrored models.
use crate::{
    editor::Selection,
    model::{Furniture, Point, Project},
};
use bevy_egui::egui::{self, Align2, Color32, FontId, Painter, Pos2, Stroke};

const X: Point = Point::new(1., 0.);
const Y: Point = Point::new(0., 1.);

pub struct Guide {
    from: Point,
    to: Point,
    label: Option<String>,
}

pub fn paint(guides: &[Guide], painter: &Painter, project: impl Fn(Point) -> Option<Pos2>) {
    let ink = Color32::from_rgb(0, 116, 132);
    for guide in guides {
        let (Some(a), Some(b)) = (project(guide.from), project(guide.to)) else {
            continue;
        };
        painter.line_segment([a, b], Stroke::new(1.6, ink));
        for p in [a, b] {
            painter.circle_filled(p, 3., ink);
        }
        if let Some(text) = &guide.label {
            let at = a.lerp(b, 0.5) - egui::vec2(0., 12.);
            let font = FontId::proportional(12.);
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), ink);
            painter.rect_filled(
                egui::Rect::from_center_size(at, galley.size() + egui::vec2(10., 4.)),
                5,
                crate::ui::PAPER,
            );
            painter.text(at, Align2::CENTER_CENTER, text, font, ink);
        }
    }
}

fn extent(item: &Furniture, axis: Point) -> f64 {
    let (sin, cos) = item.rotation.sin_cos();
    let size = item.plan_extents();
    0.5 * (f64::from(size.x) * axis.dot(Point::new(cos, sin)).abs()
        + f64::from(size.z) * axis.dot(Point::new(-sin, cos)).abs())
}

/// Returns a centre and the exact guides used to choose it. Wall clearance has
/// priority over an alignment if both would move the same edge.
pub fn snap(
    project: &Project,
    item: &Furniture,
    target: Point,
    tolerance: f64,
    gap: f64,
) -> (Point, Vec<Guide>) {
    let mut at = target;
    let mut guides = Vec::new();
    for (axis, across) in [(X, Y), (Y, X)] {
        let centre = at.dot(axis);
        let side = at.dot(across);
        let half = extent(item, axis);
        let breadth = extent(item, across);
        let mut left = f64::NEG_INFINITY;
        let mut right = f64::INFINITY;
        let mut best = tolerance;
        let mut line = None;
        for other in &project.furniture {
            if item.id == other.id || other.position.dist(target) > 8. {
                continue;
            }
            let edge = other.position.dot(axis);
            let edge_side = other.position.dot(across);
            let radius = extent(other, axis);
            let overlap = (edge_side - side).abs() < breadth + extent(other, across);
            if overlap {
                if edge + radius <= centre - half + tolerance {
                    left = left.max(edge + radius);
                }
                if edge - radius >= centre + half - tolerance {
                    right = right.min(edge - radius);
                }
            }
            for (p, q) in [
                (0., 0.),
                (-half, -radius),
                (half, radius),
                (-half, radius),
                (half, -radius),
            ] {
                let d = edge + q - centre - p;
                if d.abs() < best {
                    best = d.abs();
                    line = Some((
                        d,
                        Guide {
                            from: axis * (edge + q) + across * edge_side,
                            to: axis * (edge + q) + across * side,
                            label: None,
                        },
                    ));
                }
            }
        }
        let mid = (left + right) * 0.5;
        let space = (right - left) * 0.5 - half;
        if space > 0.02 && (mid - centre).abs() < tolerance {
            at = at + axis * (mid - centre);
            for (a, b) in [(left, mid - half), (mid + half, right)] {
                guides.push(Guide {
                    from: axis * a + across * side,
                    to: axis * b + across * side,
                    label: Some(format!("{space:.2} m")),
                });
            }
        } else if let Some((shift, guide)) = line {
            at = at + axis * shift;
            guides.push(guide);
        }
    }
    let mut walls = Vec::new();
    for wall in &project.walls {
        if item.elevation > wall.height {
            continue;
        }
        let tangent = (wall.b - wall.a) / wall.length();
        let normal = Point::new(-tangent.y, tangent.x);
        let offset = wall.offset_at(target);
        let reach = extent(item, tangent);
        if offset < -reach || offset > wall.length() + reach {
            continue;
        }
        let distance = (target - wall.a).dot(normal);
        let edge = extent(item, normal) + wall.thickness / 2. + gap;
        let shift = edge.copysign(distance) - distance;
        if shift.abs() <= tolerance {
            walls.push((shift.abs(), wall, normal, shift));
        }
    }
    walls.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pinned: Option<Point> = None;
    for (_, wall, normal, shift) in walls {
        if pinned.is_some_and(|axis| axis.dot(normal).abs() > 1e-5) {
            continue;
        }
        let adjust = normal * (shift - (at - target).dot(normal));
        if adjust.dist(Point::default()) > 1e-6 {
            guides.retain(|g| (g.to - g.from).dot(normal).abs() > 1e-6 && g.label.is_none());
        }
        at = at + adjust;
        let side = (at - wall.a).dot(normal).signum();
        let border = normal * (side * wall.thickness * 0.5);
        let tangent = (wall.b - wall.a) / wall.length();
        let foot = wall.point_at(wall.offset_at(at)) + border;
        let half = extent(item, tangent);
        guides.push(Guide {
            from: foot - tangent * half,
            to: foot + tangent * half,
            label: Some(if gap > 0.0001 {
                format!("{:.1} cm", gap * 100.)
            } else {
                "Flush".into()
            }),
        });
        if pinned.is_some() {
            break;
        }
        pinned = Some(normal);
    }
    (at, guides)
}

#[derive(Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
pub enum Arrange {
    Start,
    Middle,
    End,
    Space,
}

pub fn arrange(
    project: &mut Project,
    selection: &[Selection],
    horizontal: bool,
    action: Arrange,
) -> Result<(), String> {
    let axis = if horizontal { X } else { Y };
    let mut pieces: Vec<_> = project
        .furniture
        .iter_mut()
        .filter(|f| selection.contains(&Selection::Furniture(f.id)))
        .collect();
    if pieces.len() < 2 {
        return Err("Select at least two pieces.".into());
    }
    pieces.sort_by(|a, b| a.position.dot(axis).total_cmp(&b.position.dot(axis)));
    let low = pieces
        .iter()
        .map(|p| p.position.dot(axis) - extent(p, axis))
        .fold(f64::INFINITY, f64::min);
    let high = pieces
        .iter()
        .map(|p| p.position.dot(axis) + extent(p, axis))
        .fold(f64::NEG_INFINITY, f64::max);
    let space = (high - low - pieces.iter().map(|p| 2. * extent(p, axis)).sum::<f64>())
        / (pieces.len() - 1) as f64;
    if matches!(action, Arrange::Space) && space < -1e-6 {
        return Err("Move the end pieces further apart to make room.".into());
    }
    let mut cursor = low;
    for p in pieces {
        let radius = extent(p, axis);
        let target = match action {
            Arrange::Start => low + radius,
            Arrange::Middle => (low + high) * 0.5,
            Arrange::End => high - radius,
            Arrange::Space => cursor + radius,
        };
        p.position = p.position + axis * (target - p.position.dot(axis));
        cursor += 2. * radius + space;
    }
    Ok(())
}
