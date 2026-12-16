//! Inter-storey geometry shared by plans, the live scene and offline renders.
use crate::model::{Furniture, Point, Project};
use i_overlay::{
    core::{fill_rule::FillRule, overlay_rule::OverlayRule},
    float::single::SingleFloatOverlay,
    i_float::float::compatible::FloatPointCompatible,
};

impl FloatPointCompatible for Point {
    type Scalar = f64;
    fn from_xy(x: f64, y: f64) -> Self {
        Point::new(x, y)
    }
    fn x(&self) -> f64 {
        self.x
    }
    fn y(&self) -> f64 {
        self.y
    }
}

pub const STAIRS: &str = "stairs";
pub const VOID: &str = "floor-void";

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
pub enum Rails {
    None,
    Left,
    Right,
    #[default]
    Both,
}

impl Rails {
    pub fn sides(self) -> &'static [f32] {
        match self {
            Self::None => &[],
            Self::Left => &[-1.],
            Self::Right => &[1.],
            Self::Both => &[-1., 1.],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StairSettings {
    pub steps: Option<u8>,
    pub rails: Rails,
}

impl Furniture {
    pub fn structural(&self) -> bool {
        matches!(self.asset.as_str(), STAIRS | VOID)
    }
    pub fn step_count(&self) -> usize {
        self.stairs.and_then(|s| s.steps).map_or_else(
            || (self.height / 0.18).ceil().clamp(2., 96.) as usize,
            |n| usize::from(n.clamp(2, 96)),
        )
    }
    pub fn footprint(&self) -> Vec<Point> {
        [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
            .map(|(x, z)| {
                self.position
                    + crate::editing::rotate(
                        Point::new(x * self.width, z * self.depth),
                        self.rotation,
                    )
            })
            .to_vec()
    }
}

impl Project {
    /// Each hole is expressed only once: stairs on the lower floor or an independent
    /// void on the upper. The same outlines cut the floor slab and the ceiling below.
    pub fn apertures(&self, upper: usize) -> Vec<Vec<Point>> {
        if upper == 0 || upper >= self.level_count() {
            return vec![];
        }
        self.level(upper - 1)
            .furniture
            .iter()
            .filter(|f| f.asset == STAIRS)
            .chain(
                self.level(upper)
                    .furniture
                    .iter()
                    .filter(|f| f.asset == VOID),
            )
            .map(Furniture::footprint)
            .collect()
    }

    /// Count only floor surface. The same clipping as the slab mesh removes overlapping
    /// stairwells and voids once and clips each to the room it actually intersects.
    pub fn floor_areas(&self, level: usize, rooms: &[crate::model::RoomFace]) -> Vec<f64> {
        use crate::model::polygon_area;
        let apertures = self.apertures(level);
        rooms
            .iter()
            .map(|room| {
                if apertures.is_empty() {
                    return room.area();
                }
                cut(&room.polygon, &apertures)
                    .iter()
                    .map(|piece| {
                        let mut rings = piece.rings().map(polygon_area);
                        let outer = rings.next().unwrap_or_default();
                        (outer - rings.sum::<f64>()).max(0.)
                    })
                    .sum()
            })
            .collect()
    }

    pub fn fit_stairs(&mut self) {
        let rise = self.rise();
        if self
            .furniture
            .iter()
            .any(|f| f.asset == STAIRS && f.height != rise)
        {
            for item in &mut self.furniture {
                if item.asset == STAIRS {
                    item.height = rise;
                }
            }
        }
    }
}

/// One connected surface. Every ring after the first is a hole.
#[derive(Clone, Debug)]
pub struct Profile {
    pub points: Vec<Point>,
    pub holes: Vec<usize>,
}
impl Profile {
    pub fn from_rings(rings: Vec<Vec<Point>>) -> Self {
        let mut points = vec![];
        let mut holes = vec![];
        for ring in rings {
            if !points.is_empty() {
                holes.push(points.len());
            }
            points.extend(ring);
        }
        Self { points, holes }
    }
    pub fn triangulate(&self) -> Option<Vec<usize>> {
        let xy: Vec<_> = self.points.iter().flat_map(|p| [p.x, p.y]).collect();
        earcutr::earcut(&xy, &self.holes, 2)
            .ok()
            .filter(|v| !v.is_empty())
    }
    pub fn rings(&self) -> impl Iterator<Item = &[Point]> {
        let mut start = 0;
        self.holes
            .iter()
            .copied()
            .chain([self.points.len()])
            .map(move |end| {
                let ring = &self.points[start..end];
                start = end;
                ring
            })
    }
}

pub fn cut(points: &[Point], holes: &[Vec<Point>]) -> Vec<Profile> {
    if holes.is_empty() {
        return vec![Profile {
            points: points.to_vec(),
            holes: vec![],
        }];
    }
    points
        .overlay(&holes, OverlayRule::Difference, FillRule::NonZero)
        .into_iter()
        .map(Profile::from_rings)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stair_settings_follow_height_and_survive_reopening() {
        use crate::{catalog::Catalog, editor::Editor};
        let catalog = Catalog::default();
        let mut editor = Editor::new(crate::samples::linden(&catalog));
        let before = editor.project.apertures(1);
        assert!(editor.edit(|p| {
            for w in &mut p.walls {
                w.height = 3.45;
            }
            let stair = p.furniture.iter_mut().find(|f| f.asset == STAIRS).unwrap();
            stair.stairs = Some(StairSettings {
                steps: Some(19),
                rails: Rails::Right,
            });
            Ok(())
        }));
        let p = Project::from_json_bytes(&editor.project.to_json_bytes().unwrap()).unwrap();
        let stair = p.furniture.iter().find(|f| f.asset == STAIRS).unwrap();
        assert_eq!(p.apertures(1), before);
        assert!((stair.height - 3.60).abs() < 0.0001);
        assert_eq!(stair.step_count(), 19);
        let mut posts = 0;
        crate::scene::native_parts(stair, |_, slot, _, pos, _| {
            if slot == "rail" {
                assert!(pos.x > 0.);
                posts += 1;
            }
        });
        assert_eq!(posts, 20);
        editor.undo();
        assert_eq!(editor.project, crate::samples::linden(&catalog));
    }

    #[test]
    fn room_measurements_exclude_only_the_open_surface_and_update_after_undo() {
        use crate::{catalog::Catalog, editor::Editor, model::NewLevel, plan::piece};
        let catalog = Catalog::default();
        let mut p = Project::default();
        p.add_room(Point::default(), Point::new(4., 3.));
        p.add_level(NewLevel::Shell).unwrap();
        p.active = 0;
        let mut lower = piece(
            catalog.get(STAIRS).unwrap(),
            p.next_id(),
            Point::new(1., 1.5),
            0.,
        );
        lower.width = 1.;
        lower.depth = 2.;
        p.furniture.push(lower);
        p.active = 1;
        let mut e = Editor::new(p);
        assert_eq!(e.rooms[0].area(), 12.);
        assert!((e.floor_areas[0] - 10.).abs() < 1e-6);
        let mut extra = piece(
            catalog.get(VOID).unwrap(),
            e.project.next_id(),
            Point::new(1., 1.5),
            0.,
        );
        // Half a metre past the exterior wall plus a metre already cut for the stairs.
        extra.width = 3.;
        extra.depth = 2.;
        assert!(e.edit(|p| {
            p.furniture.push(extra);
            Ok(())
        }));
        assert!((e.floor_areas[0] - 7.).abs() < 1e-6);
        let root = tempfile::tempdir().unwrap();
        let saved =
            crate::storage::save_local_project_in(root.path(), None, &e.project, None).unwrap();
        assert!((saved.meta.area_m2 - 19.).abs() < 1e-6);
        e.undo();
        assert!((e.floor_areas[0] - 10.).abs() < 1e-6);
        e.switch_level(0);
        assert!((e.floor_areas[0] - 12.).abs() < 1e-6);
    }

    #[test]
    fn stairwell_and_overlapping_void_leave_one_opening_even_at_room_edge() {
        let room = vec![
            Point::new(0., 0.),
            Point::new(5., 0.),
            Point::new(5., 5.),
            Point::new(0., 5.),
        ];
        let cuts = [
            vec![
                Point::new(1., 1.),
                Point::new(2., 1.),
                Point::new(2., 4.),
                Point::new(1., 4.),
            ],
            vec![
                Point::new(1., 3.),
                Point::new(3., 3.),
                Point::new(3., 6.),
                Point::new(1., 6.),
            ],
        ];
        for (holes, expected) in [(&cuts[..1], 22.), (&cuts[..], 19.)] {
            let mut area = 0.;
            for p in cut(&room, holes) {
                let indices = p.triangulate().unwrap();
                for face in indices.chunks_exact(3) {
                    let [a, b, c] = [p.points[face[0]], p.points[face[1]], p.points[face[2]]];
                    area += (b - a).cross(c - a).abs() * 0.5;
                }
            }
            assert!((area - expected).abs() < 0.0001);
        }
    }
}
