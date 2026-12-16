//! Parametric exterior objects use the same move, resize, duplicate and undo tools as furniture.
use crate::{
    editor::{Editor, Selection, Tool},
    model::{Furniture, Point, Storey},
    scene::Primitive,
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
pub enum Kind {
    Garden,
    Tree,
    Hedge,
    Fence,
    Driveway,
    Patio,
    Pool,
    Balcony,
    Mound,
    Hollow,
}

impl Kind {
    pub const ALL: [Self; 10] = [
        Self::Garden,
        Self::Tree,
        Self::Hedge,
        Self::Fence,
        Self::Driveway,
        Self::Patio,
        Self::Pool,
        Self::Balcony,
        Self::Mound,
        Self::Hollow,
    ];

    // Identifier, label, initial height (or depth), plan colour.
    fn specification(self) -> (&'static str, &'static str, f64, [u8; 3]) {
        match self {
            Self::Fence => ("site-fence", "Fence", 1.20, [142, 99, 66]),
            Self::Hedge => ("site-hedge", "Hedge", 1.05, [69, 107, 55]),
            Self::Tree => ("site-tree", "Tree", 3.9, [74, 114, 64]),
            Self::Garden => ("site-garden", "Garden bed", 0.48, [88, 126, 69]),
            Self::Driveway => ("site-driveway", "Driveway", 0.024, [158, 158, 150]),
            Self::Pool => ("site-pool", "Swimming pool", 1.50, [85, 174, 197]),
            Self::Patio => ("site-patio", "Patio", 0.095, [191, 165, 128]),
            Self::Balcony => ("site-balcony", "Balcony", 1.10, [94, 104, 101]),
            Self::Mound => ("site-mound", "Raise terrain", 0.9, [115, 139, 79]),
            Self::Hollow => ("site-hollow", "Lower terrain", 0.6, [108, 131, 84]),
        }
    }

    pub fn label(self) -> &'static str {
        self.specification().1
    }
    pub fn linear(self) -> bool {
        matches!(self, Self::Fence | Self::Hedge)
    }
    pub fn relief(self) -> bool {
        matches!(self, Self::Mound | Self::Hollow)
    }
    pub fn excavated(self) -> bool {
        self.relief() || self == Self::Pool
    }
    pub fn on_ground(self) -> bool {
        self != Self::Balcony
    }

    pub fn between(self, id: u64, a: Point, b: Point) -> Option<Furniture> {
        let (asset, name, height, color) = self.specification();
        let delta = b - a;
        let (width, depth, rotation) = if self.linear() {
            (
                a.dist(b),
                if self == Self::Fence { 0.105 } else { 0.48 },
                delta.y.atan2(delta.x),
            )
        } else {
            (delta.x.abs(), delta.y.abs(), 0.)
        };
        if width < 0.2 || depth < 0.1 || width > 100. || depth > 100. {
            return None;
        }
        Some(Furniture {
            stairs: None,
            id,
            asset: asset.into(),
            name: name.into(),
            width,
            depth,
            height,
            rotation,
            position: a.midpoint(b),
            elevation: 0.,
            color,
            pose: Default::default(),
            finishes: Default::default(),
            light: None,
        })
    }
}

impl Furniture {
    pub fn site(&self) -> Option<Kind> {
        if !self.asset.starts_with("site-") {
            return None;
        }
        Kind::ALL
            .into_iter()
            .find(|k| k.specification().0 == self.asset)
    }
}

pub fn place(editor: &mut Editor, kind: Kind, a: Point, b: Point) {
    let id = editor.project.next_id();
    let Some(item) = kind.between(id, a, b) else {
        editor.notify(
            "Drag a larger area or draw a shorter section (up to 100 m).",
            true,
        );
        return;
    };
    if editor.edit(|p| {
        if kind.on_ground() && matches!(p.environment.ground, crate::lighting::GroundStyle::Studio)
        {
            p.environment.ground = crate::lighting::GroundStyle::Grass;
        }
        p.furniture.push(item);
        Ok(())
    }) {
        editor.set_tool(Tool::Select);
        editor.select(Some(Selection::Furniture(id)));
    }
}

pub fn excavations(level: &Storey) -> Vec<Vec<Point>> {
    level
        .furniture
        .iter()
        .filter(|f| f.site().is_some_and(Kind::excavated))
        .map(Furniture::footprint)
        .collect()
}

pub fn terrain(holes: &[Vec<Point>], centre: Point, half: f64) -> Mesh {
    let edge = [(-half, -half), (half, -half), (half, half), (-half, half)]
        .map(|(x, y)| centre + Point::new(x, y));
    let mut positions = vec![];
    let mut indices = vec![];
    let mut uvs = vec![];
    for profile in crate::building::cut(&edge, holes) {
        let Some(order) = profile.triangulate() else {
            continue;
        };
        let base = positions.len() as u32;
        for p in &profile.points {
            positions.push([p.x as f32, 0., p.y as f32]);
            uvs.push([p.x as f32 / 2.2, p.y as f32 / 2.2]);
        }
        for f in order.chunks_exact(3) {
            let t = |i: usize| base + f[i] as u32;
            let [a, b, c] = [
                profile.points[f[0]],
                profile.points[f[1]],
                profile.points[f[2]],
            ];
            if (b - a).cross(c - a) > 0. {
                indices.extend([t(0), t(2), t(1)]);
            } else {
                indices.extend([t(0), t(1), t(2)]);
            }
        }
    }
    let count = positions.len();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0., 1., 0.]; count])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices));
    let _ = mesh.generate_tangents();
    mesh
}

pub fn relief(item: &Furniture, kind: Kind) -> Mesh {
    let count = 32u32;
    let mut vertices = vec![];
    let mut uvs = vec![];
    let mut indices = vec![];
    let sign = if kind == Kind::Mound { 1. } else { -1. };
    for j in 0..=count {
        for i in 0..=count {
            let x = i as f32 / count as f32 - 0.5;
            let z = j as f32 / count as f32 - 0.5;
            let factor = (x * std::f32::consts::PI).cos() * (z * std::f32::consts::PI).cos();
            vertices.push([x, sign * factor * factor - 0.028 / item.height as f32, z]);
            let p = item.position
                + crate::editing::rotate(
                    Point::new(x as f64 * item.width, z as f64 * item.depth),
                    item.rotation,
                );
            uvs.push([p.x as f32 / 2.2, p.y as f32 / 2.2]);
            if i < count && j < count {
                let a = j * (count + 1) + i;
                let b = a + count + 1;
                indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    let _ = mesh.generate_tangents();
    mesh
}

pub fn parts(
    kind: Kind,
    item: &Furniture,
    visit: &mut impl FnMut(Primitive, &'static str, [u8; 3], Vec3, Vec3),
) {
    use Primitive::Box as Cube;
    let mut add = |primitive, slot, color, p: [f32; 3], s: [f32; 3]| {
        visit(primitive, slot, color, p.into(), s.into())
    };
    let base = item.color;
    let timber = [124, 84, 53];
    let masonry = [210, 205, 186];
    let width = item.width as f32;
    let depth = item.depth as f32;
    let height = item.height as f32;
    match kind {
        Kind::Mound | Kind::Hollow => {}
        Kind::Tree | Kind::Hedge => {}
        Kind::Garden => {
            add(Cube, "soil", [76, 50, 37], [0., 0.06, 0.], [1., 0.12, 1.]);
            for side in [-0.5, 0.5] {
                add(
                    Cube,
                    "border",
                    timber,
                    [side, 0.085, 0.],
                    [(0.055 / width).min(0.1), 0.17, 1.],
                );
                add(
                    Cube,
                    "border",
                    timber,
                    [0., 0.085, side],
                    [1., 0.17, (0.055 / depth).min(0.1)],
                );
            }
        }
        Kind::Fence => {
            let count = (width / 1.9).ceil() as usize;
            for i in 0..=count {
                add(
                    Cube,
                    "posts",
                    timber,
                    [i as f32 / count as f32 - 0.5, 0.5, 0.],
                    [0.1 / width, 1., 1.],
                );
            }
            let slats = (height / 0.16).ceil().clamp(2., 24.) as usize;
            for i in 0..slats {
                add(
                    Cube,
                    "slats",
                    base,
                    [0., (i as f32 + 0.5) / slats as f32, 0.],
                    [1., 0.78 / slats as f32, 0.52],
                );
            }
        }
        Kind::Driveway | Kind::Patio => {
            add(Cube, "paving", base, [0., 0.4, 0.], [1., 1.2, 1.]);
        }
        Kind::Pool => {
            let w = (0.2 / width).min(0.18);
            let d = (0.2 / depth).min(0.18);
            let h = (0.09 / height).min(0.2);
            add(Cube, "liner", base, [0., -0.98, 0.], [1., 0.04, 1.]);
            for side in [-1., 1.] {
                add(
                    Cube,
                    "liner",
                    base,
                    [side * (0.5 - w * 0.5), -0.5, 0.],
                    [w, 1., 1.],
                );
                add(
                    Cube,
                    "liner",
                    base,
                    [0., -0.5, side * (0.5 - d * 0.5)],
                    [1. - 2. * w, 1., d],
                );
                add(
                    Cube,
                    "coping",
                    masonry,
                    [side * (0.5 - w * 0.5), 0., 0.],
                    [w, h, 1.],
                );
                add(
                    Cube,
                    "coping",
                    masonry,
                    [0., 0., side * (0.5 - d * 0.5)],
                    [1. - 2. * w, h, d],
                );
            }
            let inside = 1. - w * 2.;
            let length = 1. - d * 2.;
            if width > 1.3 && depth > 2.2 && height > 0.42 {
                // Three submerged entry steps follow the near end when rotated.
                let step = (0.30 / depth).min(length * 0.16);
                for i in 0..3 {
                    let drop = 0.20 + i as f32 * 0.18;
                    let z = length / 2. - step * (i as f32 + 0.5);
                    add(
                        Cube,
                        "liner",
                        base,
                        [0., -drop - (0.96 - drop) * 0.5, z],
                        [inside, 0.96 - drop, step],
                    );
                }
            }
            // A closed water volume lets Cycles absorb light with depth.
            let surface = (0.085 / height).min(0.13);
            let bottom = 0.958;
            add(
                Cube,
                "water",
                base,
                [0., -(bottom + surface) / 2., 0.],
                [inside * 0.999, bottom - surface, length * 0.999],
            );
        }
        Kind::Balcony => {
            let rail = (0.05 / height).min(0.12);
            add(Cube, "deck", masonry, [0., -0.065, 0.], [1., 0.13, 1.]);
            for y in [0.10, 1. - rail * 0.5] {
                add(
                    Cube,
                    "railing",
                    base,
                    [0., y, 0.485],
                    [1., rail, 0.05 / depth],
                );
                for side in [-0.485, 0.485] {
                    add(
                        Cube,
                        "railing",
                        base,
                        [side, y, 0.],
                        [0.05 / width, rail, 1.],
                    );
                }
            }
            for side in [-0.485, 0.485] {
                let count = (depth / 0.18).ceil().clamp(1., 48.) as usize;
                for i in 0..=count {
                    add(
                        Cube,
                        "railing",
                        base,
                        [side, 0.51, 0.97 * (i as f32 / count as f32 - 0.5)],
                        [0.025 / width, 0.96, 0.025 / depth],
                    );
                }
            }
            let count = (width / 0.18).ceil().clamp(1., 80.) as usize;
            for i in 1..count {
                add(
                    Cube,
                    "railing",
                    base,
                    [0.97 * (i as f32 / count as f32 - 0.5), 0.51, 0.485],
                    [0.025 / width, 0.96, 0.025 / depth],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;
    #[test]
    fn drawing_a_fence_follows_its_endpoints_and_pools_carve_the_terrain() {
        let mut editor = Editor::new(Project::default());
        let a = Point::new(-2., -2.);
        let b = Point::new(1., 2.);
        place(&mut editor, Kind::Fence, a, b);
        let fence = &editor.project.furniture[0];
        assert!((fence.width - 5.).abs() < 1e-6);
        assert!(fence.position.dist(a.midpoint(b)) < 1e-6);
        place(&mut editor, Kind::Pool, a, b);
        assert_eq!(excavations(&editor.project).len(), 1);
        assert_eq!(editor.project.furniture[1].depth, 4.);
        editor.undo();
        assert!(excavations(&editor.project).is_empty());
    }
}
