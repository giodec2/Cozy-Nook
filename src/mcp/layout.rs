//! Fast placement feedback. These are conservative box tests, not mesh intersections.
use super::*;
use crate::{
    building, editing,
    model::{OpeningKind, Point},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    floor: Option<usize>,
}

// A rotated plan rectangle plus a vertical interval. Tilted pieces use the same
// projected size as the editor's alignment guides.
struct Bounds {
    center: Point,
    axes: [Point; 2],
    half: [f64; 2],
    bottom: f64,
    top: f64,
}

impl Bounds {
    fn new(center: Point, angle: f64, width: f64, depth: f64, bottom: f64, height: f64) -> Self {
        let (s, c) = angle.sin_cos();
        Self {
            center,
            axes: [Point::new(c, s), Point::new(-s, c)],
            half: [width / 2., depth / 2.],
            bottom,
            top: bottom + height,
        }
    }

    fn extent(&self, axis: Point) -> f64 {
        self.axes[0].dot(axis).abs() * self.half[0] + self.axes[1].dot(axis).abs() * self.half[1]
    }

    fn overlaps(&self, other: &Self) -> bool {
        const EPS: f64 = 0.01;
        if self.bottom >= other.top - EPS || other.bottom >= self.top - EPS {
            return false;
        }
        let d = self.center - other.center;
        self.axes
            .iter()
            .chain(&other.axes)
            .all(|&axis| d.dot(axis).abs() + EPS < self.extent(axis) + other.extent(axis))
    }
}

impl Session<'_> {
    pub(super) fn check_layout(&self, args: Check) -> ToolResult {
        let floor = self.floor_index(args.floor)?;
        let p = &self.editor.project;
        let level = p.level(floor);
        let mut obstacles = Vec::new();
        let mut doors = Vec::new();
        for w in &level.walls {
            let axis = w.b - w.a;
            let angle = axis.y.atan2(axis.x);
            obstacles.push((
                "wall_overlap",
                format!("wall:{}", w.id),
                Bounds::new(
                    w.a.midpoint(w.b),
                    angle,
                    w.length(),
                    w.thickness,
                    0.,
                    w.height,
                ),
            ));
            for o in level
                .openings
                .iter()
                .filter(|o| o.wall == w.id && o.kind == OpeningKind::Door)
            {
                doors.push((w, o));
                obstacles.push((
                    "door_blocked",
                    format!("opening:{}", o.id),
                    Bounds::new(
                        w.point_at(o.offset),
                        angle,
                        o.width,
                        w.thickness + 1.2,
                        0.,
                        o.height,
                    ),
                ));
            }
        }
        let holes = p.apertures(floor);
        for (i, h) in holes.iter().enumerate() {
            let axis = h[1] - h[0];
            obstacles.push((
                "opening_blocked",
                format!("cutout:{}", i + 1),
                Bounds::new(
                    h[0].midpoint(h[2]),
                    axis.y.atan2(axis.x),
                    h[0].dist(h[1]),
                    h[1].dist(h[2]),
                    0.,
                    2.,
                ),
            ));
        }
        let mut issues = vec![];
        for (i, r) in level.faces().iter().enumerate() {
            if !doors
                .iter()
                .any(|(w, o)| editing::opening_on_boundary(w, o.offset, r))
                && !holes.iter().any(|h| r.contains(h[0].midpoint(h[2])))
                && !level
                    .furniture
                    .iter()
                    .any(|f| f.asset == building::STAIRS && r.contains(f.position))
            {
                issues.push(json!({"kind":"no_door","targets":[format!("room:{}",i+1)]}));
            }
        }
        let mut items: Vec<_> = level
            .furniture
            .iter()
            .filter(|f| f.site().is_none() && f.asset != building::VOID && f.height >= 0.03)
            .map(|f| {
                let size = f.plan_extents();
                let b = Bounds::new(
                    f.position,
                    f.rotation,
                    size.x.into(),
                    size.z.into(),
                    f.elevation,
                    size.y.into(),
                );
                let x = b.extent(Point::new(1., 0.));
                (b.center.x - x, b.center.x + x, format!("item:{}", f.id), b)
            })
            .collect();
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        'check: for (i, (_, right, target, rect)) in items.iter().enumerate() {
            for (kind, other, b) in &obstacles {
                if rect.overlaps(b) {
                    issues.push(json!({"kind":kind,"targets":[target,other]}));
                    if issues.len() >= 100 {
                        break 'check;
                    }
                }
            }
            for (left, _, other, b) in &items[i + 1..] {
                if left >= right {
                    break;
                }
                if rect.overlaps(b) {
                    issues.push(json!({"kind":"overlap","targets":[target,other]}));
                    if issues.len() >= 100 {
                        break 'check;
                    }
                }
            }
        }
        let truncated = issues.len() >= 100;
        issues.truncate(100);
        success(
            json!({"revision":self.editor.revision,"floor":floor,"issues":issues,"limit_reached":truncated,
            "method":"Approximate oriented boxes with 1 cm tolerance and 60 cm door approaches. Check intentional overlaps manually. Skips site elements and thin objects. No code or structural assessment."}),
        )
    }
}
