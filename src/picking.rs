//! CPU picking for the orbit camera. Intersect imported triangles after a cheap bounds check.
use crate::{
    catalog::Catalog,
    editor::Selection,
    model::{Point, Project, RoomFace},
};
use bevy::math::{Mat4, Quat, Vec3};

pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}
impl Ray {
    pub fn above_item(p: Point, item: &crate::model::Furniture) -> bool {
        let ray = Self {
            origin: Vec3::new(
                p.x as f32,
                item.centre().y + item.plan_extents().y + 1.,
                p.y as f32,
            ),
            direction: Vec3::NEG_Y,
        };
        ray.local(item.transform().to_matrix())
            .bounds(Vec3::new(-0.5, 0., -0.5), Vec3::new(0.5, 1., 0.5))
            .is_some()
    }

    pub fn plane(&self, y: f32) -> Option<Point> {
        if self.direction.y.abs() < 0.00001 {
            return None;
        }
        let t = (y - self.origin.y) / self.direction.y;
        (t >= 0.).then(|| {
            let v = self.origin + self.direction * t;
            Point::new(v.x.into(), v.z.into())
        })
    }
    fn local(&self, matrix: Mat4) -> Self {
        let inverse = matrix.inverse();
        Self {
            origin: inverse.transform_point3(self.origin),
            direction: inverse.transform_vector3(self.direction),
        }
    }
    fn bounds(&self, lo: Vec3, hi: Vec3) -> Option<f32> {
        let (mut near, mut far) = (0.0_f32, f32::INFINITY);
        for i in 0..3 {
            let (o, d) = (self.origin[i], self.direction[i]);
            if d.abs() < 1e-8 {
                if o < lo[i] || o > hi[i] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((lo[i] - o) / d, (hi[i] - o) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        Some(near)
    }
    fn triangle(&self, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
        let ab = b - a;
        let ac = c - a;
        let p = self.direction.cross(ac);
        let det = ab.dot(p);
        if det.abs() < 1e-8 {
            return None;
        }
        let off = self.origin - a;
        let u = off.dot(p) / det;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = off.cross(ab);
        let v = self.direction.dot(q) / det;
        let t = ac.dot(q) / det;
        (v >= 0. && u + v <= 1. && t >= 0.).then_some(t)
    }
    /// Intersect the uncut host, including the opening, so a drop on an
    /// existing window reports the collision rather than hitting the far wall.
    pub fn wall_target(&self, project: &Project) -> Option<Point> {
        self.first_wall(project).map(|(_, point)| point)
    }

    fn first_wall(&self, project: &Project) -> Option<(f32, Point)> {
        project
            .walls
            .iter()
            .filter_map(|w| {
                let d = w.b - w.a;
                let ray = self.local(Mat4::from_rotation_translation(
                    Quat::from_rotation_y(-d.y.atan2(d.x) as f32),
                    Vec3::new(w.a.x as f32, 0., w.a.y as f32),
                ));
                let half = w.thickness as f32 * 0.5;
                let t = ray.bounds(
                    Vec3::new(0., 0., -half),
                    Vec3::new(w.length() as f32, w.height as f32, half),
                )?;
                Some((t, w.point_at((ray.origin.x + t * ray.direction.x) as f64)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Fraction of a sight line clear of walls and oriented furniture bounds.
    /// Uses placement geometry even if a downloaded mesh is still loading.
    pub fn clear_fraction(&self, project: &Project) -> f32 {
        let wall = self.first_wall(project).map_or(1., |(t, _)| t.min(1.));
        project
            .furniture
            .iter()
            .filter_map(|item| {
                let (bottom, top) = item.local_heights();
                self.local(item.transform().to_matrix())
                    .bounds(Vec3::new(-0.5, bottom, -0.5), Vec3::new(0.5, top, 0.5))
            })
            .fold(wall, f32::min)
    }

    fn mesh_hit<'a>(&self, entry: &'a crate::catalog::CatalogItem) -> Option<(f32, &'a str)> {
        entry
            .model
            .iter()
            .filter_map(|part| {
                let t = part
                    .indices
                    .chunks_exact(3)
                    .filter_map(|tri| {
                        let p = |i: usize| Vec3::from_array(part.positions[tri[i] as usize]);
                        self.triangle(p(0), p(1), p(2))
                    })
                    .min_by(f32::total_cmp)?;
                Some((t, part.slot.as_str()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub fn pick(
        &self,
        project: &Project,
        rooms: &[RoomFace],
        catalog: &Catalog,
        show_walls: bool,
    ) -> Option<Selection> {
        self.surface_hit(project, rooms, catalog, show_walls)
            .map(|(hit, _)| hit)
    }
    pub fn surface_hit<'a>(
        &self,
        project: &Project,
        rooms: &[RoomFace],
        catalog: &'a Catalog,
        show_walls: bool,
    ) -> Option<(Selection, &'a str)> {
        use crate::{
            finishes::{SIDE_A, SIDE_B},
            scene,
        };
        let mut nearest = (f32::INFINITY, None);
        let consider = |nearest: &mut (f32, Option<(Selection, &'a str)>),
                        t: f32,
                        target: Selection,
                        slot: &'a str| {
            if t < nearest.0 {
                *nearest = (t, Some((target, slot)));
            }
        };
        for f in &project.furniture {
            let ray = self.local(f.transform().to_matrix());
            use crate::site::Kind;
            let (bottom, top) = f.local_heights();
            let Some(t) = ray.bounds(Vec3::new(-0.5, bottom, -0.5), Vec3::new(0.5, top, 0.5))
            else {
                continue;
            };
            if t >= nearest.0 {
                continue;
            }
            let target = Selection::Furniture(f.id);
            if matches!(
                f.site(),
                Some(Kind::Tree | Kind::Hedge | Kind::Mound | Kind::Hollow)
            ) {
                consider(&mut nearest, t, target, "");
            } else if let Some(entry) = catalog.get(&f.asset).filter(|e| !e.model.is_empty()) {
                if let Some((distance, slot)) = ray.mesh_hit(entry) {
                    consider(&mut nearest, distance, target, slot);
                }
            } else if !f.asset.contains(':') {
                if f.site() == Some(Kind::Garden) {
                    consider(&mut nearest, t, target, "soil");
                }
                scene::native_parts(f, |primitive, slot, _, pos, size| {
                    let hit = if matches!(primitive, scene::Primitive::Handrail) {
                        let local = ray.local(Mat4::from_rotation_translation(
                            Quat::from_rotation_x(std::f32::consts::FRAC_PI_4),
                            pos,
                        ));
                        local.bounds(-size * 0.5, size * 0.5)
                    } else {
                        ray.bounds(pos - size * 0.5, pos + size * 0.5)
                    };
                    if let Some(t) = hit {
                        consider(&mut nearest, t, target, slot);
                    }
                });
            } else {
                consider(&mut nearest, t, target, "");
            }
        }
        if show_walls {
            for w in &project.walls {
                let d = w.b - w.a;
                let rotation = Quat::from_rotation_y(-d.y.atan2(d.x) as f32);
                let ray = self.local(Mat4::from_rotation_translation(
                    rotation,
                    Vec3::new(w.a.x as f32, 0., w.a.y as f32),
                ));
                let half = w.thickness as f32 * 0.5;
                let openings: Vec<_> = project.openings.iter().filter(|o| o.wall == w.id).collect();
                for [a, b, lo, hi] in
                    scene::wall_sections(w.length() as f32, w.height as f32, 0., 0., &openings)
                {
                    if let Some(t) = ray.bounds(Vec3::new(a, lo, -half), Vec3::new(b, hi, half)) {
                        let z = ray.origin.z + t * ray.direction.z;
                        consider(
                            &mut nearest,
                            t,
                            Selection::Wall(w.id),
                            if z >= 0. { SIDE_A } else { SIDE_B },
                        );
                    }
                }
                for o in openings {
                    if let Some(entry) = o
                        .model
                        .as_ref()
                        .and_then(|id| catalog.get(id))
                        .filter(|e| !e.model.is_empty())
                    {
                        let local = self.local(o.fitted_model(w, entry).transform().to_matrix());
                        if let Some(t) =
                            local.bounds(Vec3::new(-0.5, 0., -0.5), Vec3::new(0.5, 1., 0.5))
                            && t < nearest.0
                        {
                            let (distance, slot) = local.mesh_hit(entry).unwrap_or((t, ""));
                            consider(&mut nearest, distance, Selection::Opening(o.id), slot);
                        }
                        continue;
                    }
                    scene::opening_parts(o, w.thickness as f32, |slot, transform| {
                        if let Some(t) = ray
                            .local(transform.to_matrix())
                            .bounds(Vec3::splat(-0.5), Vec3::splat(0.5))
                        {
                            consider(&mut nearest, t, Selection::Opening(o.id), slot);
                        }
                    });
                }
            }
        }
        nearest.1.or_else(|| {
            self.plane(0.).and_then(|p| {
                rooms
                    .iter()
                    .position(|r| r.contains(p))
                    .map(|i| (Selection::Room(i), crate::finishes::FLOOR))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orbit_view_selects_the_visible_furniture_before_the_room_below() {
        let catalog = Catalog::default();
        let project = catalog.example();
        let rooms = project.faces();
        let f = project
            .furniture
            .iter()
            .find(|f| f.asset == "scopia:76")
            .unwrap();
        let ray = Ray {
            origin: Vec3::new(f.position.x as f32, 10., f.position.y as f32),
            direction: Vec3::NEG_Y,
        };
        assert_eq!(
            ray.pick(&project, &rooms, &catalog, true),
            Some(Selection::Furniture(f.id))
        );
        let floor = Ray {
            origin: Vec3::new(-1., 10., 1.8),
            direction: Vec3::NEG_Y,
        };
        assert!(matches!(
            floor.pick(&project, &rooms, &catalog, true),
            Some(Selection::Room(_))
        ));
    }
}
