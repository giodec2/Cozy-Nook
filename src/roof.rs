//! Automatic roofs. Merge room perimeters before pitching the connected outlines.
//! A roof is the lower envelope of one, two or four planes. Clip each plane's
//! region to the footprint first so a concave plan keeps its courtyards.
use crate::{
    building::Profile,
    model::{Point, Storey},
};
use bevy::{mesh::VertexAttributeValues, prelude::*};
use i_overlay::{
    core::{fill_rule::FillRule, overlay_rule::OverlayRule},
    float::{simplify::SimplifyShape, single::SingleFloatOverlay},
    mesh::float::{
        outline::offset::OutlineOffset,
        style::{LineJoin, OutlineStyle},
    },
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub enum Kind {
    Gable,
    Hip,
    Shed,
    Flat,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roof {
    pub kind: Kind,
    pub pitch: f64,
    pub overhang: f64,
    pub turn: bool,
    pub finish: crate::finishes::Finish,
}

impl Default for Roof {
    fn default() -> Self {
        Self {
            kind: Kind::Gable,
            pitch: 27.,
            overhang: 0.32,
            turn: false,
            finish: crate::finishes::Finish {
                texture: "metal_plate_02".into(),
                colour: Some([61, 78, 79]),
                sheen: crate::finishes::Sheen::Satin,
            },
        }
    }
}

type Shape = Vec<Vec<Point>>;

fn outline(shapes: &[Shape], distance: f64) -> Vec<Shape> {
    if distance < 1e-6 {
        return shapes.to_vec();
    }
    let style = OutlineStyle::new(distance).line_join(LineJoin::Miter(0.65));
    shapes.outline(&style)
}

fn footprint(level: &Storey) -> Vec<Shape> {
    let rooms = level.faces();
    if rooms.is_empty() {
        return vec![];
    }
    let mut paths: Vec<_> = rooms.iter().map(|r| r.perimeter.clone()).collect();
    // Extend to wall faces, respecting each wall's thickness at the eaves.
    for wall in &level.walls {
        if !rooms.iter().any(|r| crate::editing::boundary_of(wall, r)) {
            continue;
        }
        let d = (wall.b - wall.a) / wall.length() * (wall.thickness / 2.);
        let n = Point::new(-d.y, d.x);
        paths.push(vec![
            wall.a - d - n,
            wall.b + d - n,
            wall.b + d + n,
            wall.a - d + n,
        ]);
    }
    paths.simplify_shape(FillRule::NonZero)
}

#[derive(Clone, Copy)]
struct Plane {
    normal: Point,
    offset: f64,
}
impl Plane {
    fn run(self, point: Point) -> f64 {
        self.normal.dot(point) + self.offset
    }
    // Clip a convex cell to the side where this plane lies below another.
    fn trim(self, points: &[Point], other: Self) -> Vec<Point> {
        let mut out = vec![];
        for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
            let from = self.run(a) - other.run(a);
            let to = self.run(b) - other.run(b);
            if from <= 0. {
                out.push(a);
            }
            if (from < 0. && to > 0.) || (from > 0. && to < 0.) {
                out.push(a + (b - a) * (from / (from - to)));
            }
        }
        out
    }
}

impl Roof {
    pub fn valid(&self) -> bool {
        (0.0..=65.).contains(&self.pitch)
            && (0.0..=3.).contains(&self.overhang)
            && crate::finishes::texture(&self.finish.texture).is_some()
    }

    /// Conservative eaves and ridge bounds for the camera, independent of garden objects.
    pub fn bounds(&self, min: Vec2, max: Vec2, height: f32) -> [Vec3; 8] {
        let span = max - min;
        let run = match self.kind {
            Kind::Flat => 0.,
            Kind::Hip => span.min_element() / 2.,
            Kind::Gable | Kind::Shed => {
                let across = if self.turn {
                    span.max_element()
                } else {
                    span.min_element()
                };
                if self.kind == Kind::Shed {
                    across
                } else {
                    across / 2.
                }
            }
        };
        let peak = height + run * (self.pitch as f32).to_radians().tan();
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { height } else { peak },
                if i & 4 == 0 { min.y } else { max.y },
            )
        })
    }

    pub fn meshes(&self, level: &Storey, above: Option<&Storey>) -> Vec<(Mesh, bool)> {
        let mut results = vec![];
        let mut body = footprint(level);
        let covered = above.map(footprint).unwrap_or_default();
        if !covered.is_empty() {
            body = body.overlay(&covered, OverlayRule::Difference, FillRule::NonZero);
        }
        if body.is_empty() {
            return results;
        }
        let mut tops = outline(&body, self.overhang);
        if !covered.is_empty() {
            tops = tops.overlay(&covered, OverlayRule::Difference, FillRule::NonZero);
        }
        for top in tops {
            let mut min = Point::new(f64::INFINITY, f64::INFINITY);
            let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
            for p in &top[0] {
                min.x = min.x.min(p.x);
                min.y = min.y.min(p.y);
                max.x = max.x.max(p.x);
                max.y = max.y.max(p.y);
            }
            let mut planes = [
                Plane {
                    normal: Point::new(0., 1.),
                    offset: -min.y,
                },
                Plane {
                    normal: Point::new(0., -1.),
                    offset: max.y,
                },
                Plane {
                    normal: Point::new(1., 0.),
                    offset: -min.x,
                },
                Plane {
                    normal: Point::new(-1., 0.),
                    offset: max.x,
                },
            ];
            if self.turn ^ (max.x - min.x < max.y - min.y) {
                planes.rotate_left(2);
            }
            let slopes = &planes[..match self.kind {
                Kind::Gable => 2,
                Kind::Hip => 4,
                _ => 1,
            }];
            for (i, &plane) in slopes.iter().enumerate() {
                let mut cell = vec![min, Point::new(max.x, min.y), max, Point::new(min.x, max.y)];
                for (j, &other) in slopes.iter().enumerate() {
                    if i != j {
                        cell = plane.trim(&cell, other);
                    }
                }
                if cell.len() < 3 {
                    continue;
                }
                let faces = top.overlay(&cell, OverlayRule::Intersect, FillRule::NonZero);
                if self.kind != Kind::Flat && self.pitch > 0. {
                    for shape in faces.overlay(&body, OverlayRule::Intersect, FillRule::NonZero) {
                        if let Some(mesh) = self.facet(shape, plane, level, true) {
                            results.push((mesh, true));
                        }
                    }
                }
                for shape in faces {
                    if let Some(mesh) = self.facet(shape, plane, level, false) {
                        results.push((mesh, false));
                    }
                }
            }
        }
        results
    }

    fn facet(&self, shape: Shape, plane: Plane, level: &Storey, end: bool) -> Option<Mesh> {
        let profile = Profile::from_rings(shape);
        let mut mesh = crate::scene::slab_mesh(&profile, 0., 1.)?;
        let slope = if self.kind == Kind::Flat {
            0.
        } else {
            self.pitch.to_radians().tan()
        };
        let base = level.wall_height();
        let texture = crate::finishes::texture(&self.finish.texture)?;
        let mut uv = vec![];
        if let Some(VertexAttributeValues::Float32x3(vertices)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
        {
            for vertex in vertices {
                let point = Point::new(vertex[0] as f64, vertex[2] as f64);
                let rise = plane.run(point).max(0.) * slope;
                let top = vertex[1] > 0.5;
                vertex[1] = (base
                    + match (end, top) {
                        (true, false) => -0.002,
                        (true, true) => rise + 0.002,
                        (false, false) => rise,
                        (false, true) => rise + 0.12,
                    }) as f32;
                uv.push([
                    (point.cross(plane.normal) as f32) / texture.metres[0],
                    (point.dot(plane.normal) * slope.hypot(1.)) as f32 / texture.metres[1],
                ]);
            }
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.duplicate_vertices();
        mesh.compute_flat_normals();
        Some(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;

    #[test]
    fn pitched_and_flat_roofs_cover_only_the_exposed_lower_floor() {
        let lower = Project::demo();
        let mut upper = Project::default();
        assert!(upper.add_room(Point::new(-1., -1.), Point::new(1., 1.)));
        let expected = 8.92 * 5.42 - 2.32 * 2.32;
        for kind in [Kind::Gable, Kind::Hip, Kind::Shed, Kind::Flat] {
            for turn in [false, true] {
                let roof = Roof {
                    kind,
                    turn,
                    overhang: 0.,
                    ..Default::default()
                };
                let mut area = 0.;
                for (mesh, _) in roof
                    .meshes(&lower, Some(&upper))
                    .iter()
                    .filter(|(_, end)| !end)
                {
                    let Some(VertexAttributeValues::Float32x3(vertices)) =
                        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                    else {
                        panic!()
                    };
                    for t in vertices.chunks_exact(3) {
                        let a = Vec3::from(t[0]);
                        let b = Vec3::from(t[1]);
                        let c = Vec3::from(t[2]);
                        let projected = (b - a).cross(c - a).y * 0.5;
                        assert!(projected.is_finite());
                        if projected > 0. {
                            let centre = (a + b + c) / 3.;
                            assert!(centre.x.abs() >= 1.159 || centre.z.abs() >= 1.159);
                            area += projected;
                        }
                    }
                }
                assert!(
                    (area - expected).abs() < 0.001,
                    "{kind:?} turn {turn} area {area}"
                );
            }
        }
    }

    #[test]
    fn gable_has_a_single_ridge_over_two_rooms_and_no_internal_end_wall() {
        let p = Project::demo();
        let roof = Roof {
            kind: Kind::Gable,
            pitch: 45.,
            overhang: 0.,
            ..Default::default()
        };
        let pieces = roof.meshes(&p, None);
        assert_eq!(pieces.iter().filter(|(_, end)| !*end).count(), 2);
        let max = pieces
            .iter()
            .flat_map(|(mesh, _)| {
                let Some(VertexAttributeValues::Float32x3(v)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!()
                };
                v.iter().map(|p| p[1])
            })
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (max - (2.7 + 2.71 + 0.12)).abs() < 0.01,
            "ridge height {max}"
        );
        assert!(roof.meshes(&p, Some(&p)).is_empty());
    }
}
