use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::ops::{Add, Div, Mul, Sub};
use std::path::Path;

const DEFAULT_THICKNESS: f64 = 0.16;
const DEFAULT_HEIGHT: f64 = 2.7;
const WALL_COLOR: [u8; 3] = [231, 221, 204];
const EPSILON: f64 = 1e-6;
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn dist(self, other: Self) -> f64 {
        let delta = other - self;
        delta.x.hypot(delta.y)
    }

    pub fn midpoint(self, other: Self) -> Self {
        (self + other) / 2.0
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    fn left(self) -> Self {
        Self::new(-self.y, self.x)
    }

    fn valid(self) -> bool {
        self.x.abs() <= 100_000.0 && self.y.abs() <= 100_000.0
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f64> for Point {
    type Output = Self;

    fn mul(self, scalar: f64) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
}

impl Div<f64> for Point {
    type Output = Self;

    fn div(self, scalar: f64) -> Self {
        Self::new(self.x / scalar, self.y / scalar)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wall {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub finishes: crate::finishes::Finishes,
    pub id: u64,
    pub a: Point,
    pub b: Point,
    pub thickness: f64,
    pub height: f64,
    pub color: [u8; 3],
}

impl Wall {
    pub fn length(&self) -> f64 {
        self.a.dist(self.b)
    }

    pub fn point_at(&self, offset: f64) -> Point {
        self.a + (self.b - self.a) * (offset / self.length())
    }

    pub fn contains_point(&self, p: Point) -> bool {
        let at = self.offset_at(p);
        at >= -EPSILON && at <= self.length() + EPSILON && self.point_at(at).dist(p) < EPSILON
    }
    pub fn offset_at(&self, point: Point) -> f64 {
        (point - self.a).dot(self.b - self.a) / self.length()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningKind {
    Door,
    Window,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub finishes: crate::finishes::Finishes,
    pub id: u64,
    pub wall: u64,
    pub offset: f64,
    pub width: f64,
    pub height: f64,
    pub sill: f64,
    pub kind: OpeningKind,
    #[serde(default)]
    pub hinge_right: bool,
    #[serde(default)]
    pub reverse_swing: bool,
    #[serde(default = "default_door_angle")]
    pub angle: f64,
}

pub fn default_door_angle() -> f64 {
    60.0
}

impl Opening {
    /// Local wall coordinates. X follows the wall and positive Y points to its left.
    pub fn leaf(&self) -> (f64, Point) {
        let direction = if self.hinge_right { -1.0 } else { 1.0 };
        let side = if self.reverse_swing { 1.0 } else { -1.0 };
        let (sin, cos) = self.angle.to_radians().sin_cos();
        (
            -direction * self.width / 2.0,
            Point::new(direction * cos, side * sin),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Furniture {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub finishes: crate::finishes::Finishes,
    pub id: u64,
    pub asset: String,
    pub name: String,
    pub position: Point,
    #[serde(default)]
    pub elevation: f64,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub rotation: f64,
    #[serde(default)]
    pub pose: crate::pose::Pose,
    pub color: [u8; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<crate::lighting::LampConfig>,
}

pub fn default_ceiling_color() -> [u8; 3] {
    crate::lighting::DEFAULT_CEILING_COLOR
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomStyle {
    pub anchor: Point,
    pub name: String,
    pub floor: [u8; 3],
    #[serde(default = "default_ceiling_color")]
    pub ceiling: [u8; 3],
}

#[derive(Clone, Debug)]
pub struct RoomFace {
    pub polygon: Vec<Point>,
    pub perimeter: Vec<Point>,
}

impl RoomFace {
    pub fn contains(&self, p: Point) -> bool {
        let mut inside = false;
        for (a, b) in self.polygon.iter().zip(self.polygon.iter().cycle().skip(1)) {
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                inside = !inside;
            }
        }
        inside
    }

    pub fn rectangular_size(&self) -> Option<Point> {
        let mut min = self.polygon[0];
        let mut max = min;
        for p in &self.polygon {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        let size = max - min;
        ((size.x * size.y - self.area()).abs() < 1e-5).then_some(size)
    }
    pub fn area(&self) -> f64 {
        self.polygon
            .iter()
            .zip(self.polygon.iter().cycle().skip(1))
            .map(|(a, b)| a.cross(*b))
            .sum::<f64>()
            .abs()
            / 2.0
    }

    pub fn interior(&self) -> Point {
        let mean = self
            .polygon
            .iter()
            .copied()
            .fold(Point::default(), |a, b| a + b)
            / self.polygon.len() as f64;
        if self.contains(mean) {
            return mean;
        }
        let coords: Vec<_> = self.polygon.iter().flat_map(|p| [p.x, p.y]).collect();
        if let Ok(tris) = earcutr::earcut(&coords, &[], 2)
            && let Some(t) = tris.chunks_exact(3).next()
        {
            return (self.polygon[t[0]] + self.polygon[t[1]] + self.polygon[t[2]]) / 3.0;
        }
        mean
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    #[serde(default)]
    pub room_styles: Vec<RoomStyle>,
    pub walls: Vec<Wall>,
    pub openings: Vec<Opening>,
    pub furniture: Vec<Furniture>,
    pub floor: [u8; 3],
    #[serde(
        default,
        skip_serializing_if = "crate::lighting::Environment::is_default"
    )]
    pub environment: crate::lighting::Environment,
}

#[derive(Serialize, Deserialize)]
struct ProjectFile<P> {
    version: u32,
    project: P,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            name: "Untitled plan".into(),
            room_styles: Vec::new(),
            walls: Vec::new(),
            openings: Vec::new(),
            furniture: Vec::new(),
            floor: [222, 191, 155],
            environment: Default::default(),
        }
    }
}

impl Project {
    pub fn demo() -> Self {
        let mut project = Self {
            name: "The Elm Apartment".into(),
            ..Self::default()
        };
        project.add_room(Point::new(-4.3, -2.55), Point::new(4.3, 2.55));
        let divider = project
            .add_wall(Point::new(1.0, -2.63), Point::new(1.0, 2.63))
            .expect("sample divider must be valid");
        for (wall, offset, width, height, sill, kind) in [
            (1, 2.55, 1.8, 1.35, 0.78, OpeningKind::Window),
            (1, 7.03, 1.5, 1.35, 0.78, OpeningKind::Window),
            (3, 5.94, 0.95, 2.10, 0.0, OpeningKind::Door),
            (divider, 4.12, 0.88, 2.10, 0.0, OpeningKind::Door),
        ] {
            project.openings.push(Opening {
                finishes: Default::default(),
                id: project.next_id(),
                wall,
                offset,
                width,
                height,
                sill,
                kind,
                hinge_right: false,
                reverse_swing: false,
                angle: default_door_angle(),
            });
        }
        let furnishings = [
            (
                "rug",
                "Weave Rug",
                (-1.9, -0.5),
                (2.40, 1.68, 0.018),
                0.0,
                [213, 196, 169],
            ),
            (
                "sofa",
                "Moss Sofa",
                (-2.05, -1.78),
                (2.24, 0.96, 0.83),
                0.0,
                [107, 120, 95],
            ),
            (
                "coffee-table",
                "Pebble Coffee Table",
                (-2.0, -0.30),
                (1.10, 0.57, 0.39),
                0.10,
                [151, 104, 75],
            ),
            (
                "armchair",
                "Cove Armchair",
                (-3.54, 0.30),
                (0.84, 0.83, 0.78),
                -1.0,
                [173, 125, 86],
            ),
            (
                "floor-lamp",
                "Arc Floor Lamp",
                (-3.72, -1.66),
                (0.40, 0.47, 1.63),
                0.0,
                [188, 149, 91],
            ),
            (
                "plant",
                "Rubber Plant",
                (0.40, -1.82),
                (0.46, 0.46, 1.06),
                0.0,
                [76, 106, 77],
            ),
            (
                "bed",
                "Linen Bed",
                (2.75, -1.15),
                (1.67, 2.15, 1.00),
                0.0,
                [206, 191, 169],
            ),
            (
                "plant",
                "Rubber Plant",
                (3.85, 1.85),
                (0.46, 0.46, 1.06),
                0.0,
                [76, 106, 77],
            ),
        ];
        for (asset, name, (x, y), (width, depth, height), rotation, color) in furnishings {
            project.furniture.push(Furniture {
                finishes: Default::default(),
                id: project.next_id(),
                asset: asset.into(),
                name: name.into(),
                position: Point::new(x, y),
                elevation: 0.0,
                pose: Default::default(),
                width,
                depth,
                height,
                rotation,
                color,
                light: None,
            });
        }
        project
    }

    fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.walls
            .iter()
            .map(|wall| wall.id)
            .chain(self.openings.iter().map(|opening| opening.id))
            .chain(self.furniture.iter().map(|item| item.id))
    }

    pub fn next_id(&self) -> u64 {
        self.ids().max().unwrap_or_default() + 1
    }

    pub fn add_wall(&mut self, a: Point, b: Point) -> Option<u64> {
        let gaps = self.uncovered_wall(a, b)?;
        let first = self.next_id();
        if gaps.is_empty() {
            return None;
        }
        self.extend_walls(gaps);
        Some(first)
    }

    fn extend_walls(&mut self, segments: Vec<(Point, Point)>) {
        let first = self.next_id();
        self.walls
            .extend(segments.into_iter().enumerate().map(|(i, (a, b))| Wall {
                finishes: Default::default(),
                id: first + i as u64,
                a,
                b,
                thickness: DEFAULT_THICKNESS,
                height: DEFAULT_HEIGHT,
                color: WALL_COLOR,
            }));
    }

    fn uncovered_wall(&self, a: Point, b: Point) -> Option<Vec<(Point, Point)>> {
        if !valid_wall_span(a, b) {
            return None;
        }
        let length = a.dist(b);
        let axis = (b - a) / length;
        let mut spans: Vec<_> = self
            .walls
            .iter()
            .filter(|w| {
                (w.a - a).cross(axis).abs() < EPSILON && (w.b - a).cross(axis).abs() < EPSILON
            })
            .map(|w| {
                let x = (w.a - a).dot(axis);
                let y = (w.b - a).dot(axis);
                (x.min(y).max(0.), x.max(y).min(length))
            })
            .filter(|(x, y)| y - x > EPSILON)
            .collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        spans.push((length, length));
        let mut cursor: f64 = 0.;
        let mut gaps = Vec::new();
        for (start, end) in spans {
            if start - cursor > EPSILON {
                let from = a + axis * cursor;
                let to = a + axis * start;
                if !valid_wall_span(from, to) {
                    return None;
                }
                gaps.push((from, to));
            }
            cursor = cursor.max(end);
        }
        Some(gaps)
    }

    pub fn add_room(&mut self, a: Point, b: Point) -> bool {
        let width = (a.x - b.x).abs();
        let depth = (a.y - b.y).abs();
        if width < 0.35 || depth < 0.35 {
            return false;
        }
        // Clicking an existing wall uses that wall as the shared side. Keep the requested
        // inside dimension by including both sides' half-thicknesses in the opposite edge.
        let axis_span = |low: f64, high: f64, start: f64, end: f64, vertical: bool| {
            let coord = |p: Point| if vertical { (p.x, p.y) } else { (p.y, p.x) };
            let host = |value: f64| {
                self.walls.iter().find(|w| {
                    let (x, y) = coord(w.a);
                    let (u, v) = coord(w.b);
                    (x - u).abs() < EPSILON
                        && (x - value).abs() < EPSILON
                        && y.max(v) > start + EPSILON
                        && y.min(v) < end - EPSILON
                })
            };
            let half = DEFAULT_THICKNESS / 2.;
            match (host(low), host(high)) {
                (Some(_), Some(_)) => (low, high),
                (Some(w), None) => (low, high + half + w.thickness / 2.),
                (None, Some(w)) => (low - half - w.thickness / 2., high),
                _ => (low - half, high + half),
            }
        };
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        let (l, r) = axis_span(x0, x1, y0, y1, true);
        let (t, b) = axis_span(y0, y1, x0, x1, false);
        let corners = [
            Point::new(l, t),
            Point::new(r, t),
            Point::new(r, b),
            Point::new(l, b),
        ];
        let mut segments = Vec::new();
        for i in 0..4 {
            let Some(gaps) = self.uncovered_wall(corners[i], corners[(i + 1) % 4]) else {
                return false;
            };
            segments.extend(gaps);
        }
        if segments.is_empty() {
            return false;
        }
        self.extend_walls(segments);
        true
    }

    pub fn bounds(&self) -> Option<(Point, Point)> {
        let wall_corners = self.walls.iter().flat_map(|wall| {
            let half = Point::new(wall.thickness / 2.0, wall.thickness / 2.0);
            [wall.a - half, wall.a + half, wall.b - half, wall.b + half]
        });
        let furniture_corners = self.furniture.iter().flat_map(Furniture::floor_corners);
        let mut points = wall_corners.chain(furniture_corners);
        let first = points.next()?;
        Some(points.fold((first, first), |(min, max), point| {
            (
                Point::new(min.x.min(point.x), min.y.min(point.y)),
                Point::new(max.x.max(point.x), max.y.max(point.y)),
            )
        }))
    }

    /// Offset the two rails of a wall end to their intersections with the adjoining wall.
    /// Both walls at an L joint meet on the same cut. A partition ends on its host's face.
    pub fn join_cut(&self, wall: &Wall, start: bool) -> [f64; 2] {
        let p = if start { wall.a } else { wall.b };
        let axis = (wall.b - wall.a) / wall.length();
        let inward = if start { axis } else { axis * -1. };
        let adjacent: Vec<_> = self
            .walls
            .iter()
            .filter(|w| w.id != wall.id && w.contains_point(p))
            .collect();
        if adjacent.is_empty() {
            return [0.; 2];
        }
        let endpoint = |w: &Wall| w.a.dist(p) < EPSILON || w.b.dist(p) < EPSILON;
        let mut host = *adjacent
            .iter()
            .find(|w| !endpoint(w))
            .unwrap_or(&adjacent[0]);
        let mut through = !endpoint(host);
        if adjacent.len() >= 2 && !through {
            if adjacent
                .iter()
                .any(|w| (w.b - w.a).cross(axis).abs() < EPSILON)
            {
                return [0.; 2];
            }
            if let Some(w) = adjacent.iter().find(|w| {
                adjacent
                    .iter()
                    .any(|o| w.id != o.id && (w.b - w.a).cross(o.b - o.a).abs() < EPSILON)
            }) {
                host = w;
                through = true;
            }
        }
        let mut dir = (host.b - host.a) / host.length();
        if host.b.dist(p) < EPSILON {
            dir = dir * -1.;
        }
        let denominator = axis.cross(dir);
        if denominator.abs() < EPSILON {
            return [0.; 2];
        }
        let limit = (wall.thickness.max(host.thickness) * 4.).min(wall.length() * 0.4);
        [-1., 1.].map(|rail| {
            let side = if through {
                inward.dot(dir.left()).signum()
            } else if start {
                -rail
            } else {
                rail
            };
            let delta = dir.left() * (host.thickness * side / 2.)
                - axis.left() * (wall.thickness * rail / 2.);
            (delta.cross(dir) / denominator).clamp(-limit, limit)
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 200 {
            return Err("Enter a plan name between 1 and 200 bytes.".into());
        }
        if self.walls.len() > 1024 || self.openings.len() > 4096 || self.furniture.len() > 10_000 {
            return Err("This plan exceeds the editor's object limits.".into());
        }
        if self.room_styles.len() > 4096
            || self
                .room_styles
                .iter()
                .any(|room| !room.anchor.valid() || room.name.len() > 200)
        {
            return Err("Invalid room properties.".into());
        }
        let finishes = self
            .walls
            .iter()
            .map(|w| &w.finishes)
            .chain(self.openings.iter().map(|o| &o.finishes))
            .chain(self.furniture.iter().map(|f| &f.finishes));
        if finishes.into_iter().any(|m| {
            m.len() > 4096
                || m.iter().any(|(key, f)| {
                    key.is_empty()
                        || key.len() > 128
                        || crate::finishes::texture(&f.texture).is_none()
                })
        }) {
            return Err("Unknown or invalid surface finish.".into());
        }
        let mut ids = HashSet::new();
        if self
            .ids()
            .any(|id| id == 0 || id >= u64::MAX - 1 || !ids.insert(id))
        {
            return Err("The plan contains invalid or duplicate object IDs.".into());
        }
        for wall in &self.walls {
            if !valid_wall_span(wall.a, wall.b)
                || !(0.02..=3.0).contains(&wall.thickness)
                || !(0.10..=30.0).contains(&wall.height)
            {
                return Err("A wall has an invalid position or dimensions.".into());
            }
        }
        for (index, opening) in self.openings.iter().enumerate() {
            let Some(wall) = self.walls.iter().find(|wall| wall.id == opening.wall) else {
                return Err("An opening is missing its wall.".into());
            };
            let left = opening.offset - opening.width / 2.0;
            let right = opening.offset + opening.width / 2.0;
            let top = opening.sill + opening.height;
            if !(0.0..=180.0).contains(&opening.angle)
                || !opening.offset.is_finite()
                || !(0.10..=30.0).contains(&opening.width)
                || !(0.10..=30.0).contains(&opening.height)
                || !(0.0..=30.0).contains(&opening.sill)
                || left < -EPSILON
                || right > wall.length() + EPSILON
                || top > wall.height + EPSILON
            {
                return Err("An opening must fit within its wall.".into());
            }
            if self.openings[..index].iter().any(|other| {
                other.wall == opening.wall
                    && (other.offset - opening.offset).abs()
                        < (opening.width + other.width) / 2.0 - EPSILON
                    && opening.sill < other.sill + other.height - EPSILON
                    && other.sill < top - EPSILON
            }) {
                return Err("Two openings overlap on the same wall.".into());
            }
        }
        if !self.environment.valid() {
            return Err("Invalid environment or lighting settings.".into());
        }
        for item in &self.furniture {
            if !(0.0..=100.0).contains(&item.elevation)
                || item.asset.is_empty()
                || item.asset.len() > 1024
                || item.name.trim().is_empty()
                || item.name.len() > 1024
                || !item.position.valid()
                || !item.rotation.is_finite()
                || !item.pose.pitch.is_finite()
                || !item.pose.roll.is_finite()
                || item.light.is_some_and(|l| !l.valid())
                || [item.width, item.depth, item.height]
                    .iter()
                    .any(|value| !(0.001..=100.0).contains(value))
            {
                return Err("A furniture item has an invalid name, position or dimensions.".into());
            }
        }
        Ok(())
    }

    fn format_version(&self) -> u32 {
        if !self.environment.is_default()
            || self.furniture.iter().any(|f| f.light.is_some())
            || self
                .room_styles
                .iter()
                .any(|r| r.ceiling != default_ceiling_color())
        {
            5
        } else if self.walls.iter().any(|x| !x.finishes.is_empty())
            || self.openings.iter().any(|x| !x.finishes.is_empty())
            || self.furniture.iter().any(|x| !x.finishes.is_empty())
        {
            4
        } else if self.furniture.iter().any(|f| f.pose != Default::default()) {
            3
        } else {
            2
        }
    }

    pub fn to_json_bytes(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(&ProjectFile {
            version: self.format_version(),
            project: self,
        })
        .map_err(|error| format!("Could not write plan: {error}"))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err("The plan file would be larger than 16 MB.".into());
        }
        Ok(bytes)
    }

    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err("The plan file is larger than 16 MB.".into());
        }
        let saved: ProjectFile<Self> = serde_json::from_slice(bytes)
            .map_err(|error| format!("Could not read plan: {error}"))?;
        if !(1..=5).contains(&saved.version) {
            return Err(format!(
                "Plan format version {} is unsupported.",
                saved.version
            ));
        }
        saved.project.validate()?;
        Ok(saved.project)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(directory)
            .map_err(|error| format!("Could not create a temporary plan: {error}"))?;
        {
            let mut writer = BufWriter::new(temporary.as_file_mut());
            serde_json::to_writer_pretty(
                &mut writer,
                &ProjectFile {
                    version: self.format_version(),
                    project: self,
                },
            )
            .map_err(|error| format!("Could not write plan: {error}"))?;
            writer
                .flush()
                .map_err(|error| format!("Could not finish writing plan: {error}"))?;
        }
        temporary
            .as_file()
            .sync_all()
            .map_err(|error| format!("Could not sync plan to disk: {error}"))?;
        if temporary
            .as_file()
            .metadata()
            .map_err(|error| error.to_string())?
            .len()
            > MAX_FILE_BYTES
        {
            return Err("The plan file would be larger than 16 MB.".into());
        }
        temporary
            .persist(path)
            .map_err(|error| format!("Could not save plan: {error}"))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| format!("Could not open plan: {error}"))?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Could not read plan: {error}"))?;
        Self::from_json_bytes(&bytes)
    }

    pub fn style(&self, room: &RoomFace) -> Option<&RoomStyle> {
        self.room_styles
            .iter()
            .find(|style| room.contains(style.anchor))
    }
    #[cfg(test)]
    pub fn rooms(&self) -> Vec<Vec<Point>> {
        self.faces().into_iter().map(|room| room.polygon).collect()
    }
    pub fn faces(&self) -> Vec<RoomFace> {
        room_faces(&self.walls)
    }
}

fn valid_wall_span(a: Point, b: Point) -> bool {
    a.valid() && b.valid() && (0.05..=250.0).contains(&a.dist(b))
}

// Traverse the bounded faces of the centerline graph, then offset each face to the room-side finish.
fn room_faces(walls: &[Wall]) -> Vec<RoomFace> {
    let mut cuts = vec![vec![0.0, 1.0]; walls.len()];
    for (index, earlier) in walls.iter().enumerate() {
        for (later_index, later) in walls.iter().enumerate().skip(index + 1) {
            let r = earlier.b - earlier.a;
            let s = later.b - later.a;
            let delta = later.a - earlier.a;
            let denominator = r.cross(s);
            if denominator.abs() > EPSILON {
                let t = delta.cross(s) / denominator;
                let u = delta.cross(r) / denominator;
                let span = -EPSILON..=1.0 + EPSILON;
                if span.contains(&t) && span.contains(&u) {
                    cuts[index].push(t.clamp(0.0, 1.0));
                    cuts[later_index].push(u.clamp(0.0, 1.0));
                }
            } else if delta.cross(r).abs() <= EPSILON {
                for (wall, a, b) in [(index, earlier, later), (later_index, later, earlier)] {
                    let direction = a.b - a.a;
                    for p in [b.a, b.b] {
                        let t = (p - a.a).dot(direction) / direction.dot(direction);
                        if 0.0 < t && t < 1.0 {
                            cuts[wall].push(t);
                        }
                    }
                }
            }
        }
    }

    let mut points = Vec::new();
    let mut point_ids = HashMap::new();
    let mut edges = BTreeMap::<(usize, usize), f64>::new();
    for (wall, split) in walls.iter().zip(&mut cuts) {
        split.sort_by(f64::total_cmp);
        for span in split.windows(2) {
            let mut ends = [0; 2];
            for (end, t) in ends.iter_mut().zip(span) {
                let point = wall.a + (wall.b - wall.a) * *t;
                let key = (
                    (point.x / EPSILON).round() as i64,
                    (point.y / EPSILON).round() as i64,
                );
                *end = *point_ids.entry(key).or_insert_with(|| {
                    let id = points.len();
                    points.push(point);
                    id
                });
            }
            let [a, b] = ends;
            if a != b {
                edges
                    .entry((a.min(b), a.max(b)))
                    .and_modify(|thickness| *thickness = thickness.max(wall.thickness))
                    .or_insert(wall.thickness);
            }
        }
    }

    let mut neighbors = vec![Vec::new(); points.len()];
    for ((a, b), thickness) in edges {
        neighbors[a].push((b, thickness));
        neighbors[b].push((a, thickness));
    }
    let mut slots = HashMap::new();
    for (a, outgoing) in neighbors.iter_mut().enumerate() {
        outgoing.sort_by(|(p, _), (q, _)| {
            let p = points[*p] - points[a];
            let q = points[*q] - points[a];
            p.y.atan2(p.x).total_cmp(&q.y.atan2(q.x))
        });
        for (slot, (b, _)) in outgoing.iter().enumerate() {
            slots.insert((a, *b), slot);
        }
    }

    let mut visited = HashSet::new();
    let mut rooms = Vec::new();
    for (a, outgoing) in neighbors.iter().enumerate() {
        for (b, _) in outgoing {
            let mut edge = (a, *b);
            let mut ring = Vec::new();
            while visited.insert(edge) {
                let (from, to) = edge;
                let outgoing = &neighbors[to];
                let reverse = slots[&(to, from)];
                ring.push((from, to, outgoing[reverse].1));
                edge = (
                    to,
                    outgoing[(reverse + outgoing.len() - 1) % outgoing.len()].0,
                );
            }
            let area: f64 = ring
                .iter()
                .map(|&(from, to, _)| points[from].cross(points[to]))
                .sum();
            if area <= EPSILON {
                continue;
            }

            // A free-standing partition appears twice on a face and does not bound its floor.
            let boundary: HashSet<_> = ring.iter().map(|&(from, to, _)| (from, to)).collect();
            ring.retain(|&(from, to, _)| !boundary.contains(&(to, from)));
            if ring.len() < 3 {
                continue;
            }
            let floor = inset_face(&points, &ring);
            let floor_area: f64 = floor
                .iter()
                .zip(floor.iter().cycle().skip(1))
                .map(|(from, to)| from.cross(*to))
                .sum();
            if floor.len() >= 3 && floor_area > EPSILON {
                rooms.push(RoomFace {
                    polygon: floor,
                    perimeter: ring.iter().map(|(a, _, _)| points[*a]).collect(),
                });
            }
        }
    }
    rooms
}

fn inset_face(points: &[Point], edges: &[(usize, usize, f64)]) -> Vec<Point> {
    let mut floor = Vec::with_capacity(edges.len());
    for (index, &(a, b, next_thickness)) in edges.iter().enumerate() {
        let (prev, end, prev_thickness) = edges[(index + edges.len() - 1) % edges.len()];
        // shortcut: the floor mesh has a single boundary. Courtyards require polygon holes.
        if end != a {
            return Vec::new();
        }
        let point = points[a];
        let incoming = (point - points[prev]) / point.dist(points[prev]);
        let outgoing = (points[b] - point) / point.dist(points[b]);
        let left_start = point + incoming.left() * (prev_thickness / 2.0);
        let right_start = point + outgoing.left() * (next_thickness / 2.0);
        let denominator = incoming.cross(outgoing);
        if denominator.abs() > EPSILON {
            let distance = (right_start - left_start).cross(outgoing) / denominator;
            let corner = left_start + incoming * distance;
            if corner.dist(point) <= prev_thickness.max(next_thickness) * 4.0 {
                floor.push(corner);
                continue;
            }
        }
        floor.push(left_start);
        if left_start.dist(right_start) > EPSILON {
            floor.push(right_start);
        }
    }
    floor
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(polygon: &[Point]) -> f64 {
        polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .map(|(a, b)| a.cross(*b))
            .sum::<f64>()
            / 2.0
    }

    #[test]
    fn rectangular_room_preserves_inside_dimensions() {
        let mut plan = Project::default();
        assert!(plan.add_room(Point::new(0.0, 0.0), Point::new(4.0, 3.0)));
        let floors = plan.rooms();
        assert_eq!(floors.len(), 1);
        assert!((area(&floors[0]) - 12.0).abs() < EPSILON);
    }

    #[test]
    fn a_partition_snapped_to_two_wall_spans_creates_two_rooms() {
        let mut plan = Project::default();
        plan.add_room(Point::new(0.0, 0.0), Point::new(4.0, 3.0));
        plan.add_wall(Point::new(2.0, -0.08), Point::new(2.0, 3.08));
        let floors = plan.rooms();
        assert_eq!(floors.len(), 2);
        for room in floors {
            assert!((area(&room) - 5.76).abs() < EPSILON);
        }
    }

    #[test]
    fn dangling_wall_keeps_the_existing_floor() {
        let mut plan = Project::default();
        plan.add_room(Point::new(0.0, 0.0), Point::new(4.0, 3.0));
        plan.add_wall(Point::new(2.0, -0.08), Point::new(2.0, 0.6));
        let floors = plan.rooms();
        assert_eq!(floors.len(), 1);
        assert!((area(&floors[0]) - 12.0).abs() < EPSILON);
    }

    #[test]
    fn rejected_project_does_not_replace_an_existing_save() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("test.cozy");
        let project = Project::demo();
        project.save(&path).unwrap();
        let mut invalid = project.clone();
        invalid.openings[0].offset = -20.0;
        assert!(invalid.save(&path).is_err());
        assert_eq!(Project::load(&path).unwrap(), project);
    }
    #[test]
    fn adjacent_exact_rooms_share_one_wall() {
        let mut p = Project::default();
        p.add_room(Point::new(0., 0.), Point::new(4., 3.));
        let shared_x = p.walls[1].a.x;
        assert!(p.add_room(Point::new(shared_x, 0.), Point::new(shared_x + 2., 3.)));
        assert_eq!(p.walls.len(), 7);
        let mut areas = p.faces().iter().map(RoomFace::area).collect::<Vec<_>>();
        areas.sort_by(f64::total_cmp);
        assert!((areas[0] - 6.).abs() < 1e-6 && (areas[1] - 12.).abs() < 1e-6);
    }
}
