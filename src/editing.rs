//! Geometry edits are evaluated against the document at pointer-down. Preview and commit use the same result.
use crate::editor::Selection;
use crate::model::{Point, Project, RoomFace, Storey, Wall};

const EPS: f64 = 1e-5;

fn edges(room: &RoomFace) -> impl Iterator<Item = (Point, Point)> + '_ {
    room.perimeter
        .iter()
        .copied()
        .zip(room.perimeter.iter().copied().cycle().skip(1))
}

pub fn boundary_of(wall: &Wall, room: &RoomFace) -> bool {
    edges(room).any(|(a, b)| wall.contains_point(a) && wall.contains_point(b))
}

pub fn opening_on_boundary(wall: &Wall, offset: f64, room: &RoomFace) -> bool {
    edges(room)
        .filter(|(a, b)| wall.contains_point(*a) && wall.contains_point(*b))
        .any(|(a, b)| {
            let (u, v) = (wall.offset_at(a), wall.offset_at(b));
            (u.min(v) - EPS..=u.max(v) + EPS).contains(&offset)
        })
}

// A host can span several rooms. Split only the portions involved in a room edit,
// keeping openings on their original physical wall segment.
fn split_wall(project: &mut Storey, index: usize, point: Point) -> Result<Option<u64>, String> {
    let wall = &project.walls[index];
    if !interior_of(wall, point) {
        return Ok(None);
    }
    let offset = wall.offset_at(point);
    if project
        .openings
        .iter()
        .any(|o| o.wall == wall.id && (offset - o.offset).abs() < o.width * 0.5 - EPS)
    {
        return Err("A wall junction crosses an opening. Move the opening first.".into());
    }
    let id = project.next_id();
    let tail = Wall {
        id,
        a: point,
        ..wall.clone()
    };
    for o in project
        .openings
        .iter_mut()
        .filter(|o| o.wall == wall.id && o.offset > offset)
    {
        o.wall = id;
        o.offset -= offset;
    }
    project.walls[index].b = point;
    project.walls.push(tail);
    Ok(Some(id))
}

pub fn members(
    project: &mut Storey,
    rooms: &[RoomFace],
    selection: &[Selection],
    preserve_neighbors: bool,
) -> Result<Vec<Selection>, String> {
    let mut ids: Vec<_> = selection
        .iter()
        .copied()
        .filter(|item| !matches!(item, Selection::Room(_)))
        .collect();
    let selected_rooms: Vec<_> = selection
        .iter()
        .filter_map(|s| match s {
            Selection::Room(i) => rooms.get(*i),
            _ => None,
        })
        .collect();
    for room in &selected_rooms {
        for p in &room.perimeter {
            for index in 0..project.walls.len() {
                split_wall(project, index, *p)?;
            }
        }
    }
    for room in selected_rooms {
        for wall in &project.walls {
            let shared = preserve_neighbors
                && rooms.iter().enumerate().any(|(i, other)| {
                    !selection.contains(&Selection::Room(i)) && boundary_of(wall, other)
                });
            if boundary_of(wall, room) && !shared {
                ids.push(Selection::Wall(wall.id));
            }
        }
        for f in &project.furniture {
            if room.contains(f.position) {
                ids.push(Selection::Furniture(f.id));
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// A picked floor is a rigid assembly. Shared boundaries stay available to both
/// rooms when they separate; only the stationary copy retains its openings.
pub struct RoomMove {
    checks: Vec<(Point, f64, bool)>,
    styles: Vec<usize>,
}

impl RoomMove {
    pub fn prepare(
        project: &mut Storey,
        rooms: &[RoomFace],
        selection: &[Selection],
        ids: &mut Vec<Selection>,
    ) -> Option<Self> {
        let picked = |i| selection.contains(&Selection::Room(i));
        if !(0..rooms.len()).any(picked) {
            return None;
        }
        let mut next = project.next_id();
        let mut copies = Vec::new();
        for wall in &project.walls {
            // A free-standing partition or an alcove stub belongs to the floor it sits on.
            if rooms.iter().enumerate().any(|(i, r)| {
                picked(i)
                    && r.contains(wall.a.midpoint(wall.b))
                    && [wall.a, wall.b].iter().all(|p| {
                        r.contains(*p)
                            || edges(r)
                                .any(|(a, b)| (a.dist(*p) + b.dist(*p) - a.dist(b)).abs() < EPS)
                    })
            }) && !ids.contains(&Selection::Wall(wall.id))
            {
                ids.push(Selection::Wall(wall.id));
            }
            if ids.contains(&Selection::Wall(wall.id))
                && rooms
                    .iter()
                    .enumerate()
                    .any(|(i, r)| picked(i) && boundary_of(wall, r))
                && rooms
                    .iter()
                    .enumerate()
                    .any(|(i, r)| !picked(i) && boundary_of(wall, r))
            {
                ids.retain(|s| *s != Selection::Wall(wall.id));
                ids.push(Selection::Wall(next));
                for o in project
                    .openings
                    .iter_mut()
                    .filter(|o| o.wall == wall.id && selection.contains(&Selection::Opening(o.id)))
                {
                    o.wall = next;
                }
                copies.push(Wall {
                    id: next,
                    ..wall.clone()
                });
                next += 1;
            }
        }
        project.walls.extend(copies);
        let styles = project
            .room_styles
            .iter()
            .enumerate()
            .filter(|(_, style)| {
                rooms
                    .iter()
                    .enumerate()
                    .any(|(i, r)| picked(i) && r.contains(style.anchor))
            })
            .map(|(i, _)| i)
            .collect();
        Some(Self {
            checks: rooms
                .iter()
                .enumerate()
                .map(|(i, r)| (r.interior(), r.area(), picked(i)))
                .collect(),
            styles,
        })
    }

    pub fn translate(
        &self,
        base: &Project,
        ids: &[Selection],
        delta: Point,
    ) -> Result<(Project, Vec<RoomFace>), String> {
        let mut next = base.clone();
        for w in next
            .walls
            .iter_mut()
            .filter(|w| ids.contains(&Selection::Wall(w.id)))
        {
            w.a = w.a + delta;
            w.b = w.b + delta;
        }
        for f in &mut next.furniture {
            if ids.contains(&Selection::Furniture(f.id)) {
                f.position = f.position + delta;
            }
        }
        for i in &self.styles {
            next.room_styles[*i].anchor = next.room_styles[*i].anchor + delta;
        }
        slide_openings(base, &mut next, ids, delta)?;
        let joined = weld_boundaries(&mut next, ids)?;
        let faces = next.faces();
        let mut used = vec![false; faces.len()];
        for (p, area, moving) in &self.checks {
            let at = if *moving { *p + delta } else { *p };
            let mut matching = faces.iter().enumerate().filter(|(_, r)| r.contains(at));
            // Nested disconnected boundaries can produce two floors containing the same probe.
            let Some((i, room)) = matching.next() else {
                return Err("The move would open a room boundary.".into());
            };
            if used[i] || matching.next().is_some() || (room.area() - area).abs() > EPS {
                return Err("Rooms would overlap or change shape here.".into());
            }
            if *moving {
                for (id, removed) in &joined {
                    let wall = next.walls.iter_mut().find(|w| w.id == *id).unwrap();
                    let d = (wall.b - wall.a) / wall.length();
                    let probe = wall.a.midpoint(wall.b);
                    let left = Point::new(-d.y, d.x) * (wall.thickness / 2. + 0.001);
                    let (front, back) = (crate::finishes::SIDE_A, crate::finishes::SIDE_B);
                    let (key, other) = if room.contains(probe + left) {
                        (front, back)
                    } else if room.contains(probe - left) {
                        (back, front)
                    } else {
                        continue;
                    };
                    let source = if wall.a.dist(removed.a) < EPS {
                        key
                    } else {
                        other
                    };
                    if let Some(f) = removed.finishes.get(source) {
                        wall.finishes.insert(key.into(), f.clone());
                    } else {
                        wall.finishes.remove(key);
                    }
                }
            }
            used[i] = true;
        }
        next.validate()?;
        Ok((next, faces))
    }
}

// A partially shared edge is split only where it actually meets its counterpart.
// Retain the removed segment when the two newly adjoining rooms have painted faces.
fn weld_boundaries(project: &mut Storey, ids: &[Selection]) -> Result<Vec<(u64, Wall)>, String> {
    let mut moving: std::collections::HashSet<_> = project
        .walls
        .iter()
        .filter(|w| ids.contains(&Selection::Wall(w.id)))
        .map(|w| w.id)
        .collect();
    let mut cuts = Vec::new();
    for (i, w) in project
        .walls
        .iter()
        .enumerate()
        .filter(|(_, w)| moving.contains(&w.id))
    {
        for (j, h) in project
            .walls
            .iter()
            .enumerate()
            .filter(|(_, w)| !moving.contains(&w.id))
        {
            let axis = (h.b - h.a) / h.length();
            if (w.a - h.a).cross(axis).abs() > EPS || (w.b - h.a).cross(axis).abs() > EPS {
                continue;
            }
            let (a, b) = (h.offset_at(w.a), h.offset_at(w.b));
            if a.max(b).min(h.length()) - a.min(b).max(0.) > EPS {
                cuts.extend([
                    (i, w.offset_at(h.a), h.a),
                    (i, w.offset_at(h.b), h.b),
                    (j, a, w.a),
                    (j, b, w.b),
                ]);
            }
        }
    }
    if cuts.is_empty() {
        return Ok(vec![]);
    }
    // Cutting from the far end always leaves the next cut on the original ID.
    cuts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
    for (i, _, p) in cuts {
        if let Some(tail) = split_wall(project, i, p)?
            && moving.contains(&project.walls[i].id)
        {
            moving.insert(tail);
        }
    }
    let mut painted = Vec::new();
    let mut duplicates = Vec::new();
    for w in project.walls.iter().filter(|w| moving.contains(&w.id)) {
        if let Some(h) = project
            .walls
            .iter()
            .filter(|h| !moving.contains(&h.id))
            .find(|h| {
                (h.a.dist(w.a) < EPS && h.b.dist(w.b) < EPS)
                    || (h.a.dist(w.b) < EPS && h.b.dist(w.a) < EPS)
            })
        {
            for o in project.openings.iter_mut().filter(|o| o.wall == w.id) {
                o.wall = h.id;
                if h.a.dist(w.b) < EPS {
                    o.offset = h.length() - o.offset;
                    o.hinge_right = !o.hinge_right;
                    o.reverse_swing = !o.reverse_swing;
                }
            }
            if !w.finishes.is_empty() || !h.finishes.is_empty() {
                painted.push((h.id, w.clone()));
            }
            duplicates.push(w.id);
        }
    }
    project.walls.retain(|w| !duplicates.contains(&w.id));
    Ok(painted)
}

/// Give vertices priority over spans, and test the moving geometry, not the mouse location.
pub fn anchored_delta(
    base: &Project,
    ids: &[Selection],
    endpoints: impl Iterator<Item = Point>,
    delta: Point,
    tolerance: f64,
) -> Point {
    if tolerance <= 0. {
        return delta;
    }
    let fixed: Vec<_> = base
        .walls
        .iter()
        .filter(|w| !ids.contains(&Selection::Wall(w.id)))
        .collect();
    let mut corner = (tolerance, None);
    let mut edge = (tolerance * 0.7, None);
    for origin in endpoints {
        let p = origin + delta;
        for wall in &fixed {
            for q in [wall.a, wall.b] {
                let d = p.dist(q);
                if d < corner.0 {
                    corner = (d, Some(q - origin));
                }
            }
            let q = wall.point_at(wall.offset_at(p).clamp(0., wall.length()));
            let d = p.dist(q);
            if d < edge.0 {
                edge = (d, Some(q - origin));
            }
        }
    }
    corner
        .1
        .or(edge.1)
        .unwrap_or_else(|| Point::new((delta.x * 10.).round() / 10., (delta.y * 10.).round() / 10.))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Body,
    WallEnd(u64, bool),
    FurnitureCorner(u64, f64, f64),
    Rotation(u64),
}

pub fn rotate(p: Point, angle: f64) -> Point {
    let (sin, cos) = angle.sin_cos();
    Point::new(cos * p.x - sin * p.y, sin * p.x + cos * p.y)
}

pub fn reshape(project: &mut Storey, changes: &[(Wall, Point, Point)]) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let mapped = |p: Point| {
        changes
            .iter()
            .filter(|(wall, _, _)| wall.contains_point(p))
            .min_by(|(a, _, _), (b, _, _)| {
                p.dist(a.a)
                    .min(p.dist(a.b))
                    .total_cmp(&p.dist(b.a).min(p.dist(b.b)))
            })
            .map_or(p, |(wall, a, b)| {
                *a + (*b - *a) * (wall.offset_at(p) / wall.length())
            })
    };
    if !project.room_styles.is_empty() {
        let faces = project.faces();
        for style in &mut project.room_styles {
            if let Some(face) = faces.iter().find(|f| f.contains(style.anchor)) {
                let verts = &face.perimeter;
                let flat: Vec<_> = verts.iter().flat_map(|p| [p.x, p.y]).collect();
                for tri in earcutr::earcut(&flat, &[], 2)
                    .unwrap_or_default()
                    .chunks_exact(3)
                {
                    let (a, b, c) = (verts[tri[0]], verts[tri[1]], verts[tri[2]]);
                    let cross = |u: Point, v: Point| u.x * v.y - u.y * v.x;
                    let determinant = cross(b - a, c - a);
                    if determinant.abs() < EPS {
                        continue;
                    }
                    let u = cross(style.anchor - a, c - a) / determinant;
                    let v = cross(b - a, style.anchor - a) / determinant;
                    if u >= -EPS && v >= -EPS && u + v <= 1. + EPS {
                        style.anchor = mapped(a) * (1. - u - v) + mapped(b) * u + mapped(c) * v;
                        break;
                    }
                }
            }
        }
    }
    for wall in &mut project.walls {
        let old_len = wall.length();
        let (a, b) = changes
            .iter()
            .find(|(old, _, _)| old.id == wall.id)
            .map_or_else(|| (mapped(wall.a), mapped(wall.b)), |(_, a, b)| (*a, *b));
        if wall.a == a && wall.b == b {
            continue;
        }
        let fixed_a = wall.a.dist(a) < EPS;
        let fixed_b = wall.b.dist(b) < EPS;
        wall.a = a;
        wall.b = b;
        let length = wall.length();
        if length < 0.05 {
            return Err("The edit would collapse a wall.".into());
        }
        for opening in project.openings.iter_mut().filter(|o| o.wall == wall.id) {
            if length < opening.width {
                return Err("The wall is too short for its opening.".into());
            }
            let offset = if fixed_a {
                opening.offset
            } else if fixed_b {
                length - (old_len - opening.offset)
            } else {
                opening.offset * length / old_len
            };
            opening.offset = offset.clamp(opening.width / 2., length - opening.width / 2.);
        }
    }
    Ok(())
}

fn slide_openings(
    base: &Project,
    result: &mut Storey,
    ids: &[Selection],
    shift: Point,
) -> Result<(), String> {
    for (old, opening) in base.openings.iter().zip(&mut result.openings) {
        if ids.contains(&Selection::Opening(opening.id))
            && !ids.contains(&Selection::Wall(opening.wall))
        {
            let i = base
                .walls
                .iter()
                .position(|w| w.id == opening.wall)
                .ok_or("Opening is missing its wall")?;
            let host = &result.walls[i];
            let center = base.walls[i].point_at(old.offset) + shift;
            opening.offset = host.offset_at(center).clamp(
                opening.width / 2.,
                (host.length() - opening.width / 2.).max(opening.width / 2.),
            );
        }
    }
    Ok(())
}

fn interior_of(wall: &Wall, p: Point) -> bool {
    wall.contains_point(p) && p.dist(wall.a) > EPS && p.dist(wall.b) > EPS
}

fn sliding_junction(fixed: &[&Wall], origin: Point, target: Point) -> Option<Point> {
    let touching: Vec<_> = fixed
        .iter()
        .copied()
        .filter(|w| w.contains_point(origin))
        .collect();
    for host in &touching {
        let mut lo = 0.;
        let mut hi = host.length();
        let mut through = interior_of(host, origin);
        for other in touching.iter().filter(|w| w.id != host.id) {
            let axis = (host.b - host.a) / host.length();
            if (other.b - other.a).cross(axis).abs() > EPS {
                continue;
            }
            let (a, b) = (host.offset_at(other.a), host.offset_at(other.b));
            lo = f64::min(lo, a.min(b));
            hi = hi.max(a.max(b));
            let at = host.offset_at(origin);
            through |= lo + EPS < at && at < hi - EPS;
        }
        if through {
            return Some(host.point_at(host.offset_at(target).clamp(lo, hi)));
        }
    }
    None
}

fn intersection(a: Point, axis: Point, b: Point, rail: Point) -> Option<Point> {
    let cross = axis.cross(rail);
    (cross.abs() > EPS).then(|| a + axis * ((b - a).cross(rail) / cross))
}

// In a partial selection the stationary end of a connected wall defines a rail.
// Parallel rails allow a slide. Two independent rails pin the assembly in place.
fn group_shift(walls: &[&Wall], fixed: &[&Wall], delta: Point) -> Result<Point, String> {
    let mut rail: Option<Point> = None;
    for w in fixed {
        let moving_end = |p| walls.iter().any(|m| m.contains_point(p));
        if moving_end(w.a) && moving_end(w.b) {
            continue;
        }
        if moving_end(w.a)
            || moving_end(w.b)
            || walls
                .iter()
                .any(|m| interior_of(w, m.a) || interior_of(w, m.b))
        {
            let axis = (w.b - w.a) / w.length();
            if rail.is_some_and(|r| r.cross(axis).abs() > EPS) {
                return Err("This wall group is anchored in two directions. Select a room to move it as a whole.".into());
            }
            rail = Some(axis);
        }
    }
    Ok(rail.map_or(delta, |r| r * delta.dot(r)))
}

pub fn moved(
    base: &Project,
    ids: &[Selection],
    handle: Handle,
    start: Point,
    end: Point,
    tolerance: f64,
) -> Result<Project, String> {
    let snap = tolerance > 0.;
    let mut result = base.clone();
    let delta = end - start;
    let grid = |v: f64| if snap { (v * 10.).round() / 10. } else { v };
    let mut shift = Point::new(grid(delta.x), grid(delta.y));
    match handle {
        Handle::Rotation(id) => {
            let f = result
                .furniture
                .iter_mut()
                .find(|i| i.id == id)
                .ok_or("Furniture was removed")?;
            let a = start - f.position;
            let b = end - f.position;
            let angle = f.rotation + b.y.atan2(b.x) - a.y.atan2(a.x);
            f.rotation = if snap {
                (angle.to_degrees() / 15.)
                    .round()
                    .mul_add(15., 0.)
                    .to_radians()
            } else {
                angle
            };
        }
        Handle::FurnitureCorner(id, x, y) => {
            let f = result
                .furniture
                .iter_mut()
                .find(|i| i.id == id)
                .ok_or("Furniture was removed")?;
            let local = rotate(delta, -f.rotation);
            let w = (f.width + grid(x * local.x)).clamp(0.02, 100.);
            let d = (f.depth + grid(y * local.y)).clamp(0.02, 100.);
            f.position = f.position
                + rotate(
                    Point::new(x * (w - f.width) / 2., y * (d - f.depth) / 2.),
                    f.rotation,
                );
            f.width = w;
            f.depth = d;
        }
        Handle::Body | Handle::WallEnd(_, _) => {
            let (walls, fixed): (Vec<_>, Vec<_>) = base
                .walls
                .iter()
                .partition(|w| ids.contains(&Selection::Wall(w.id)));
            let mut changes = Vec::new();
            if let [w] = walls.as_slice() {
                let axis = (w.b - w.a) / w.length();
                match handle {
                    Handle::WallEnd(_, first) => {
                        let (origin, other) = if first { (w.a, w.b) } else { (w.b, w.a) };
                        let mut target = origin
                            + anchored_delta(base, ids, std::iter::once(origin), delta, tolerance);
                        if let Some(on_rail) = sliding_junction(&fixed, origin, target) {
                            target = on_rail;
                        } else if snap && !fixed.iter().any(|h| h.contains_point(target)) {
                            if (target.x - other.x).abs() < tolerance {
                                target.x = other.x;
                            }
                            if (target.y - other.y).abs() < tolerance {
                                target.y = other.y;
                            }
                        }
                        changes.push((
                            (*w).clone(),
                            if first { target } else { w.a },
                            if first { w.b } else { target },
                        ));
                    }
                    _ => {
                        let normal = Point::new(-axis.y, axis.x);
                        shift = normal * grid(delta.dot(normal));
                        let on_support = |p| {
                            fixed
                                .iter()
                                .filter(|h| h.contains_point(p))
                                .filter_map(|h| intersection(p + shift, axis, h.a, h.b - h.a))
                                .next()
                                .unwrap_or(p + shift)
                        };
                        changes.push(((*w).clone(), on_support(w.a), on_support(w.b)));
                        // A partition touching the middle of the dragged wall also follows its own axis.
                        for h in &fixed {
                            let attached = |p| {
                                if interior_of(w, p) {
                                    intersection(w.a + shift, axis, h.a, h.b - h.a)
                                        .unwrap_or(p + shift)
                                } else if p.dist(w.a) < EPS || p.dist(w.b) < EPS {
                                    on_support(p)
                                } else {
                                    p
                                }
                            };
                            if interior_of(w, h.a) || interior_of(w, h.b) {
                                changes.push(((*h).clone(), attached(h.a), attached(h.b)));
                            }
                        }
                    }
                }
            } else if !walls.is_empty() {
                shift = group_shift(&walls, &fixed, shift)?;
                changes.extend(
                    walls
                        .iter()
                        .map(|w| ((*w).clone(), w.a + shift, w.b + shift)),
                );
            }
            reshape(&mut result, &changes)?;
            if !walls.is_empty() {
                for (idx, old) in base.walls.iter().enumerate() {
                    let new = &result.walls[idx];
                    if handle == Handle::Body && (old.b - old.a).dot(new.b - new.a) <= 0. {
                        return Err("The move would reverse a connected wall.".into());
                    }
                    if handle == Handle::Body
                        && ((old.b - old.a) / old.length()).cross(new.b - new.a).abs() > EPS
                    {
                        return Err("Another wall anchors this junction. Move the room or edit a wall endpoint.".into());
                    }
                    for (host, after) in base.walls.iter().zip(&result.walls) {
                        if host.id == old.id || (new == old && host == after) {
                            continue;
                        }
                        for (a, b) in [(old.a, new.a), (old.b, new.b)] {
                            if host.contains_point(a) && !after.contains_point(b) {
                                return Err(
                                    "The move would pull a junction past the end of its wall."
                                        .into(),
                                );
                            }
                        }
                    }
                }
            }
            for item in &mut result.furniture {
                if ids.contains(&Selection::Furniture(item.id)) {
                    item.position = item.position + shift;
                }
            }
            slide_openings(base, &mut result, ids, shift)?;
        }
    }
    result.validate()?;
    Ok(result)
}

pub fn resize_room(
    project: &mut Storey,
    rooms: &[RoomFace],
    index: usize,
    desired: Point,
    probe: Point,
) -> Result<Point, String> {
    let room = &rooms[index];
    let size = room
        .rectangular_size()
        .ok_or("Select a rectangular room for exact resizing.")?;
    if size.dist(desired) < EPS {
        return Ok(probe);
    }
    if desired.x.min(desired.y) < 0.35 || desired.x.max(desired.y) > 249. {
        return Err("Use interior dimensions between 0.35 and 249 metres.".into());
    }
    let mut min = room.perimeter[0];
    let mut max = min;
    for p in &room.perimeter {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let delta = desired - size;
    let map = |p: Point| {
        p + Point::new(
            (p.x - min.x) / (max.x - min.x) * delta.x,
            (p.y - min.y) / (max.y - min.y) * delta.y,
        )
    };
    let ids = members(project, rooms, &[Selection::Room(index)], false)?;
    let changes = project
        .walls
        .iter()
        .filter(|w| ids.contains(&Selection::Wall(w.id)))
        .map(|w| (w.clone(), map(w.a), map(w.b)))
        .collect::<Vec<_>>();
    reshape(project, &changes)?;
    let probe = map(probe);
    if !project
        .faces()
        .iter()
        .any(|r| r.contains(probe) && r.rectangular_size().is_some_and(|s| s.dist(desired) < 1e-4))
    {
        return Err("That size would intersect another wall or change the room layout.".into());
    }
    Ok(probe)
}

pub fn remove(
    project: &mut Storey,
    rooms: &[RoomFace],
    selection: &[Selection],
) -> Result<(), String> {
    let ids = members(project, rooms, selection, true)?;
    project.room_styles.retain(|s| {
        !selection
            .iter()
            .any(|i| matches!(i,Selection::Room(r) if rooms[*r].contains(s.anchor)))
    });
    project
        .walls
        .retain(|w| !ids.contains(&Selection::Wall(w.id)));
    project.openings.retain(|o| {
        !ids.contains(&Selection::Opening(o.id)) && !ids.contains(&Selection::Wall(o.wall))
    });
    project
        .furniture
        .retain(|f| !ids.contains(&Selection::Furniture(f.id)));
    Ok(())
}

pub fn paste(
    project: &mut Storey,
    source: &Project,
    rooms: &[RoomFace],
    selection: &[Selection],
    offset: Point,
    destination: Option<u64>,
) -> Result<Vec<Selection>, String> {
    let mut source = source.clone();
    let ids = members(&mut source, rooms, selection, false)?;
    let delta = if selection.iter().any(|s| matches!(s, Selection::Room(_))) {
        let left = source
            .walls
            .iter()
            .filter(|w| ids.contains(&Selection::Wall(w.id)))
            .map(|w| w.a.x.min(w.b.x))
            .fold(f64::INFINITY, f64::min);
        Point::new(
            project.bounds().map_or(left, |(_, max)| max.x) + 1. - left,
            0.,
        )
    } else {
        offset
    };
    for (i, room) in rooms.iter().enumerate() {
        if selection.contains(&Selection::Room(i))
            && let Some(style) = source.style(room)
        {
            let mut style = style.clone();
            style.anchor = style.anchor + delta;
            project.room_styles.push(style);
        }
    }
    let mut remap = std::collections::HashMap::new();
    let mut selected = Vec::new();
    for wall in source
        .walls
        .iter()
        .filter(|w| ids.contains(&Selection::Wall(w.id)))
    {
        let mut copy = wall.clone();
        copy.id = project.next_id();
        copy.a = copy.a + delta;
        copy.b = copy.b + delta;
        remap.insert(wall.id, copy.id);
        selected.push(Selection::Wall(copy.id));
        project.walls.push(copy);
    }
    for o in &source.openings {
        let mut copy = o.clone();
        if let Some(id) = remap.get(&o.wall) {
            copy.wall = *id;
        } else if ids.contains(&Selection::Opening(o.id)) {
            if let Some(id) = destination {
                copy.wall = id;
            }
            if !project.walls.iter().any(|w| w.id == copy.wall) {
                return Err("Select a host wall before pasting an opening.".into());
            }
            let host = project.walls.iter().find(|w| w.id == copy.wall).unwrap();
            let gap = o.width + 0.1;
            let is_free = |offset: f64| {
                offset >= o.width / 2.
                    && offset <= host.length() - o.width / 2.
                    && project.openings.iter().all(|other| {
                        other.wall != copy.wall
                            || (other.offset - offset).abs() >= (other.width + o.width) / 2.
                    })
            };
            copy.offset = [o.offset, o.offset + gap, o.offset - gap]
                .into_iter()
                .chain(
                    project
                        .openings
                        .iter()
                        .filter(|other| other.wall == copy.wall)
                        .map(|other| other.offset + (other.width + o.width) / 2. + 0.05),
                )
                .find(|x| is_free(*x))
                .ok_or("There is no space on this wall for another opening.")?;
        } else {
            continue;
        }
        copy.id = project.next_id();
        selected.push(Selection::Opening(copy.id));
        project.openings.push(copy);
    }
    for f in source
        .furniture
        .iter()
        .filter(|f| ids.contains(&Selection::Furniture(f.id)))
    {
        let mut copy = f.clone();
        copy.id = project.next_id();
        copy.position = copy.position + delta;
        selected.push(Selection::Furniture(copy.id));
        project.furniture.push(copy);
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::Editor,
        model::{Opening, OpeningKind, RoomStyle},
    };
    fn room_plan() -> Project {
        let mut p = Project::default();
        p.add_room(Point::new(0., 0.), Point::new(4., 3.));
        p.openings.push(Opening {
            model: None,
            finishes: Default::default(),
            id: 5,
            wall: 1,
            offset: 1.,
            width: 0.9,
            height: 2.1,
            sill: 0.,
            kind: OpeningKind::Door,
            hinge_right: false,
            reverse_swing: false,
            angle: 60.,
        });
        p
    }
    #[test]
    fn drag_wall_stretches_neighbors_preserves_t_joint_and_opening() {
        let mut p = room_plan();
        let top = p.walls[0].a.y;
        let bottom = p.walls[2].a.y;
        let divider = p
            .add_wall(Point::new(2., top), Point::new(2., bottom))
            .unwrap();
        let changed = moved(
            &p,
            &[Selection::Wall(1)],
            Handle::Body,
            Point::default(),
            Point::new(0.25, -1.),
            0.,
        )
        .unwrap();
        assert_eq!(changed.faces().len(), 2);
        assert_eq!(
            changed.walls.iter().find(|w| w.id == divider).unwrap().a.y,
            top - 1.
        );
        assert!((changed.openings[0].offset - 1.).abs() < EPS);
        assert_eq!(changed.walls[0].a.x, p.walls[0].a.x);
    }
    #[test]
    fn room_movement_keeps_name_floor_and_one_history_entry() {
        let mut p = room_plan();
        let color = [101, 150, 93];
        p.room_styles.push(RoomStyle {
            finishes: Default::default(),
            anchor: Point::new(2., 1.5),
            name: "Kitchen".into(),
            floor: color,
            ceiling: crate::model::default_ceiling_color(),
        });
        let mut e = Editor::new(p.clone());
        e.select(Some(Selection::Room(0)));
        e.begin_move(Point::default(), Handle::Body);
        for x in 1..=5 {
            e.preview_move(Point::new(x as f64, 0.), false);
        }
        e.finish_move();
        assert!((e.rooms[0].area() - 12.).abs() < EPS);
        assert_eq!(e.project.style(&e.rooms[0]).unwrap().floor, color);
        assert_eq!(e.selected, [Selection::Room(0)]);
        e.undo();
        assert_eq!(e.project, p);
        assert!(!e.can_undo());
    }
    #[test]
    fn opening_drag_stays_on_wall_and_conflicting_edits_are_atomic() {
        let mut e = Editor::new(room_plan());
        e.select(Some(Selection::Opening(5)));
        e.nudge(Point::new(1., 0.8));
        assert_eq!(e.project.openings[0].offset, 2.);
        let before = e.project.clone();
        let mut other = before.openings[0].clone();
        other.id = 6;
        assert!(!e.edit(|p| {
            p.openings.push(other);
            Ok(())
        }));
        assert_eq!(before, e.project);
        e.undo();
        assert_eq!(e.project, room_plan());
    }
    #[test]
    fn detached_room_keeps_both_rooms_rigid_and_leaves_neighbor_in_place() {
        let mut e = Editor::new(Project::demo());
        let before = e.project.clone();
        let probe = Point::new(3., 0.);
        let delta = Point::new(2., -1.);
        let index = e.rooms.iter().position(|r| r.contains(probe)).unwrap();
        let old_rooms = e.rooms.clone();
        e.select(Some(Selection::Room(index)));
        e.nudge(delta);
        for (i, room) in old_rooms.iter().enumerate() {
            let shift = if i == index { delta } else { Point::default() };
            let after = e
                .rooms
                .iter()
                .find(|r| r.contains(room.interior() + shift))
                .unwrap();
            assert!(
                (room.area() - after.area()).abs() < EPS,
                "room {i} changed area"
            );
            for corner in &room.perimeter {
                assert!(
                    after
                        .perimeter
                        .iter()
                        .any(|p| p.dist(*corner + shift) < EPS),
                    "junction displaced"
                );
            }
        }
        e.undo();
        assert_eq!(e.project, before);
    }
    #[test]
    fn partial_wall_selection_slides_on_rails_and_keeps_unselected_window_fixed() {
        let p = Project::demo();
        let bed = &p.furniture[6];
        let selection = [
            Selection::Wall(2),
            Selection::Wall(5),
            Selection::Furniture(bed.id),
            Selection::Opening(p.openings[1].id),
        ];
        let moved = moved(
            &p,
            &selection,
            Handle::Body,
            Point::default(),
            Point::new(0.7, -1.2),
            0.,
        )
        .unwrap();
        assert_eq!(moved.faces().len(), 2);
        for (old, new) in p.walls.iter().zip(&moved.walls) {
            assert_eq!(old.a.y, new.a.y);
            assert_eq!(old.b.y, new.b.y);
        }
        assert_eq!(moved.walls[0].a, p.walls[0].a);
        assert!(
            moved.furniture[6]
                .position
                .dist(bed.position + Point::new(0.7, 0.))
                < EPS
        );
        assert!((moved.openings[0].offset - p.openings[0].offset).abs() < EPS);
        assert!((moved.openings[1].offset - p.openings[1].offset - 0.7).abs() < EPS);
    }

    #[test]
    fn room_docks_to_a_partial_seam_and_rejects_an_overlapping_drop() {
        let mut e = Editor::new(Project::demo());
        let index = e
            .rooms
            .iter()
            .position(|r| r.contains(Point::new(3., 0.)))
            .unwrap();
        let area = e.rooms[index].area();
        e.select(Some(Selection::Room(index)));
        e.nudge(Point::new(2., 0.8));
        e.begin_move(Point::default(), Handle::Body);
        e.preview_move(Point::new(-1.97, 0.), true);
        e.finish_move();
        let joined = e.project.clone();
        let index = e
            .rooms
            .iter()
            .position(|r| r.contains(Point::new(3., 1.)))
            .unwrap();
        assert!((e.rooms[index].area() - area).abs() < EPS);
        assert_eq!(e.selected, [Selection::Room(index)]);
        assert_eq!(
            joined
                .walls
                .iter()
                .filter(|w| w.contains_point(Point::new(1., 0.)))
                .count(),
            1
        );
        assert!(
            e.rooms[index]
                .perimeter
                .iter()
                .any(|p| (p.x - 1.).abs() < EPS)
        );
        e.nudge(Point::new(-0.9, 0.));
        assert_eq!(e.project, joined);
        assert!(e.status.as_ref().unwrap().1);
        e.undo();
        assert!(e.rooms.iter().any(|r| r.contains(Point::new(5.5, 0.))));
    }

    #[test]
    fn docking_rooms_preserves_each_interior_finish_even_on_oppositely_drawn_walls() {
        use crate::finishes::{Finish, SIDE_A, SIDE_B};
        let mut e = Editor::new(Project::demo());
        let index = e
            .rooms
            .iter()
            .position(|r| r.contains(Point::new(3., 0.)))
            .unwrap();
        e.select(Some(Selection::Room(index)));
        e.nudge(Point::new(2., 0.8));
        let west = Finish::natural("smooth_paint");
        let east = Finish::natural("dark_brick_wall");
        e.edit(|p| {
            let w = p
                .walls
                .iter_mut()
                .find(|w| w.contains_point(Point::new(1., 0.)))
                .unwrap();
            w.finishes.insert(SIDE_A.into(), west.clone());
            let w = p
                .walls
                .iter_mut()
                .find(|w| w.contains_point(Point::new(3., 0.)))
                .unwrap();
            std::mem::swap(&mut w.a, &mut w.b);
            w.finishes.insert(SIDE_A.into(), east.clone());
            Ok(())
        });
        e.nudge(Point::new(-2., 0.));
        let seam = e
            .project
            .walls
            .iter()
            .find(|w| w.contains_point(Point::new(1., 0.)))
            .unwrap();
        assert_eq!(seam.finishes.get(SIDE_A), Some(&west));
        assert_eq!(seam.finishes.get(SIDE_B), Some(&east));
    }

    #[test]
    fn wall_handle_snaps_to_an_off_grid_host_and_stays_on_it() {
        let mut p = Project::default();
        p.add_wall(Point::new(0.137, 0.273), Point::new(4.137, 0.273));
        let id = p.add_wall(Point::new(2., 1.), Point::new(2., 3.)).unwrap();
        let ids = [Selection::Wall(id)];
        let drag = |p: &Project, delta, snap| {
            moved(
                p,
                &ids,
                Handle::WallEnd(id, true),
                Point::default(),
                delta,
                snap,
            )
            .unwrap()
        };
        let joined = drag(&p, Point::new(0.26, -0.69), 0.11);
        assert!(joined.walls[0].contains_point(joined.walls[1].a));
        let slid = drag(&joined, Point::new(0.4, -1.3), 0.);
        assert!(slid.walls[0].contains_point(slid.walls[1].a));
        assert!((slid.walls[1].a.x - 2.66).abs() < EPS);
    }

    #[test]
    fn a_split_through_wall_still_anchors_a_partition_endpoint() {
        let mut p = Project::default();
        p.add_wall(Point::new(0., 0.), Point::new(2., 0.));
        p.add_wall(Point::new(2., 0.), Point::new(4., 0.));
        let id = p.add_wall(Point::new(2., 0.), Point::new(2., 3.)).unwrap();
        let changed = moved(
            &p,
            &[Selection::Wall(id)],
            Handle::WallEnd(id, true),
            Point::default(),
            Point::new(0.35, -0.4),
            0.,
        )
        .unwrap();
        let joint = Point::new(2.35, 0.);
        for w in &changed.walls {
            assert!(w.contains_point(joint));
        }
        assert_eq!(changed.walls[0].a, p.walls[0].a);
        assert_eq!(changed.walls[1].b, p.walls[1].b);
    }

    #[test]
    fn room_carries_interior_partitions_and_can_move_a_selected_shared_door() {
        let mut p = Project::demo();
        let a = Point::new(3., 1.);
        let id = p.add_wall(a, Point::new(3.2, 0.)).unwrap();
        let door = p.openings.last().unwrap().clone();
        let mut e = Editor::new(p);
        let room = e.rooms.iter().position(|r| r.contains(a)).unwrap();
        e.select_many(vec![Selection::Room(room), Selection::Opening(door.id)]);
        let delta = Point::new(1.5, 0.2);
        e.nudge(delta);
        assert_eq!(
            e.project.walls.iter().find(|w| w.id == id).unwrap().a,
            a + delta
        );
        let opening = e.project.openings.iter().find(|o| o.id == door.id).unwrap();
        assert_ne!(door.wall, opening.wall);
        assert_eq!(opening.offset, door.offset);
    }
    #[test]
    fn wall_drag_cannot_shear_a_junction_with_two_nonparallel_supports() {
        let mut p = Project::default();
        p.add_wall(Point::new(0., 0.), Point::new(0., 3.));
        p.add_wall(Point::new(-2., 0.), Point::new(0., 0.));
        p.add_wall(Point::new(-2., -2.), Point::new(0., 0.));
        assert!(
            moved(
                &p,
                &[Selection::Wall(1)],
                Handle::Body,
                Point::default(),
                Point::new(0.5, 0.),
                0.
            )
            .is_err()
        );
    }
    #[test]
    fn angled_wall_slide_preserves_its_supports_and_partition_direction() {
        let mut p = Project::default();
        for (a, b) in [
            ((0., 0.), (4., 0.)),
            ((4., 0.), (5., 4.)),
            ((5., 4.), (-1., 4.)),
            ((-1., 4.), (0., 0.)),
            ((2., 0.), (3., 4.)),
        ] {
            p.add_wall(Point::new(a.0, a.1), Point::new(b.0, b.1));
        }
        let changed = moved(
            &p,
            &[Selection::Wall(1)],
            Handle::Body,
            Point::default(),
            Point::new(0., -0.6),
            0.,
        )
        .unwrap();
        assert_eq!(changed.faces().len(), 2);
        for (a, b) in p.walls.iter().zip(&changed.walls) {
            assert!((a.a - a.b).cross(b.a - b.b).abs() < EPS);
        }
    }

    #[test]
    fn shared_room_translation_splits_only_the_affected_spans() {
        let mut e = Editor::new(Project::demo());
        let before = e.project.clone();
        let index = e
            .rooms
            .iter()
            .position(|r| r.contains(Point::new(3., 0.)))
            .unwrap();
        e.select(Some(Selection::Room(index)));
        e.nudge(Point::new(0.5, 0.));
        assert_eq!(e.rooms.len(), 2);
        assert!(e.rooms.iter().any(|r| r.contains(Point::new(4.6, 0.))));
        assert_eq!(e.project.walls[0].a, before.walls[0].a);
        e.undo();
        assert_eq!(e.project, before);
    }
    #[test]
    fn historical_file_defaults_survive_save_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.nook");
        let p = room_plan();
        p.save(&path).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        value["version"] = 1.into();
        let opening = value["project"]["openings"][0].as_object_mut().unwrap();
        for key in ["hinge_right", "reverse_swing", "angle"] {
            opening.remove(key);
        }
        value["project"]
            .as_object_mut()
            .unwrap()
            .remove("room_styles");
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(Project::load(&path).unwrap(), p);
    }
    #[test]
    fn exact_resize_preserves_the_floor_style_and_hosted_opening() {
        let mut e = Editor::new(room_plan());
        e.select(Some(Selection::Room(0)));
        if let Some(crate::editor::Object::Room(_, style, size)) = &mut e.draft {
            style.name = "Reading room".into();
            *size = Some(Point::new(5.2, 2.4));
        }
        assert!(e.apply_draft());
        assert!((e.rooms[0].area() - 12.48).abs() < EPS);
        assert_eq!(e.project.style(&e.rooms[0]).unwrap().name, "Reading room");
        assert_eq!(e.project.openings.len(), 1);
    }
    #[test]
    fn adjoining_wall_meshes_share_the_miter_vertices() {
        let p = room_plan();
        let a = &p.walls[0];
        let b = &p.walls[1];
        let rail = |w: &Wall, start: bool, side: usize| {
            let v = (w.b - w.a) / w.length();
            let normal = Point::new(-v.y, v.x);
            let origin = if start { w.a } else { w.b };
            origin + v * p.join_cut(w, start)[side] + normal * w.thickness * (side as f64 - 0.5)
        };
        for side in 0..2 {
            assert!(rail(a, false, side).dist(rail(b, true, side)) < EPS);
        }
    }
}
