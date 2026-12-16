//! Parametric plants. Each colour is one indexed mesh, shared by the viewport and
//! Cycles. The seed belongs to the object so moving it never rearranges the leaves.
use crate::{model::Furniture, site::Kind};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::f32::consts::TAU;

#[derive(Default)]
struct Batch {
    points: Vec<[f32; 3]>,
    triangles: Vec<u32>,
}

impl Batch {
    fn leaf(&mut self, root: Vec3, tip: Vec3, spread: Vec3) {
        let start = self.points.len() as u32;
        let mid = root.lerp(tip, 0.43);
        let side = spread + Vec3::Y * spread.length() * 0.18;
        // A folded blade. The normal varies across its central vein.
        for point in [root, mid - side, tip, mid + spread] {
            self.points.push(point.to_array());
        }
        self.triangles.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    }

    fn branch(&mut self, a: Vec3, b: Vec3, width: f32, end: f32) {
        let start = self.points.len() as u32;
        let (u, v) = (b - a).normalize().any_orthonormal_pair();
        for n in 0..6 {
            let (s, c) = (n as f32 * TAU / 6.).sin_cos();
            let delta = u * c + v * s;
            self.points.push((a + delta * width).to_array());
            self.points.push((b + delta * end).to_array());
            let i = start + n * 2;
            let j = start + (n + 1) % 6 * 2;
            self.triangles.extend([i, j, i + 1, i + 1, j, j + 1]);
        }
    }

    fn finish(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points)
        .with_inserted_indices(Indices::U32(self.triangles));
        mesh.compute_smooth_normals();
        mesh
    }
}

struct Seed(u32);
impl Seed {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / 16777216.
    }
}

fn radial(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

fn tree(batches: &mut [Batch; 5], seed: &mut Seed) {
    let bend = radial(seed.next() * TAU) * 0.035;
    let fork = Vec3::Y * 0.42 + bend;
    batches[0].branch(Vec3::NEG_Y * 0.01, fork, 0.038, 0.019);
    batches[0].branch(fork, Vec3::Y * 0.86, 0.022, 0.005);
    for i in 0..14 {
        let h = i as f32 / 14.;
        let angle = i as f32 * 2.4 + seed.next() * 0.32;
        let start = fork.lerp(Vec3::Y * 0.83, h) - Vec3::Y * 0.07;
        let end = radial(angle) * (0.24 * (1. - h * h)) + Vec3::Y * (0.50 + h * 0.35);
        batches[0].branch(start, end, 0.016 - h * 0.009, 0.005);
        for j in 0..5 {
            let centre = end
                + radial(angle + j as f32 * 2.4) * (0.055 + seed.next() * 0.054)
                + Vec3::Y * (seed.next() - 0.35) * 0.08;
            batches[0].branch(end, centre, 0.006, 0.002);
            for _ in 0..36 {
                let azimuth = seed.next() * TAU;
                let axis = radial(azimuth);
                let noise = Vec3::Y * (seed.next() - 0.5);
                let base = centre + axis * (0.01 + seed.next() * 0.076) + noise * 0.109;
                let tip =
                    base + axis * (0.025 + seed.next() * 0.043) + (noise + Vec3::Y * 0.06) * 0.075;
                let spread = axis.cross(Vec3::Y) * (0.014 + 0.021 * seed.next());
                let shade = if tip.y < 0.56 {
                    1
                } else {
                    1 + (seed.next() * 3.) as usize
                };
                batches[shade].leaf(base, tip, spread);
            }
        }
    }
}

fn border(batches: &mut [Batch; 5], seed: &mut Seed, item: &Furniture, hedge: bool) {
    let cols = (item.width / 0.43)
        .round()
        .clamp(1., if hedge { 56. } else { 18. }) as usize;
    let rows = if hedge {
        1
    } else {
        (item.depth / 0.38).round().clamp(1., 10.) as usize
    };
    let size = Vec3::new(1. / cols as f32, 1., 1. / rows as f32);
    let per_plant = if hedge {
        146
    } else {
        (3600 / (cols * rows)).clamp(18, 44)
    };
    for j in 0..rows {
        for i in 0..cols {
            let p =
                (Vec3::new(i as f32 + 0.5, 0., j as f32 + 0.5) * size) - Vec3::new(0.5, 0., 0.5);
            let height = if hedge {
                0.92 + seed.next() * 0.072
            } else {
                0.53 + seed.next() * 0.35
            };
            for _ in 0..per_plant {
                let angle = seed.next() * TAU;
                let dir = radial(angle) * size;
                let radius = seed.next().sqrt();
                let (base, tip, breadth) = if hedge {
                    let h = 0.11 + seed.next() * 0.88;
                    let tip = p
                        + Vec3::Y * h * height
                        + dir * (0.35 + 0.15 * radius) * (1. - h.powi(9) * 0.4);
                    let base = p + Vec3::Y * (h - 0.18) * height + dir * (radius * 0.28);
                    (base, tip, 0.111)
                } else {
                    let tip = p + dir * (0.52 * radius) + Vec3::Y * height * (1.0 - radius * 0.62);
                    (p + Vec3::Y * 0.07, tip, 0.04 + seed.next() * 0.064)
                };
                let tangent = radial(angle + TAU * 0.25) * size * breadth;
                let shade = if tip.y < 0.32 {
                    1
                } else {
                    1 + (seed.next() * 3.) as usize
                };
                batches[shade].leaf(base, tip, tangent);
            }
            if !hedge && !(i + j * cols).is_multiple_of(3) {
                for _ in 0..5 {
                    let bud = p
                        + radial(seed.next() * TAU) * size * 0.22
                        + Vec3::Y * (height * 0.78 + seed.next() * 0.23);
                    for k in 0..5 {
                        let angle = k as f32 * TAU / 5.;
                        let tip = bud + radial(angle) * size * 0.081 + Vec3::Y * 0.068;
                        batches[4].leaf(bud, tip, radial(angle + TAU * 0.25) * size * 0.042);
                    }
                }
            }
        }
    }
}

pub fn meshes(item: &Furniture, kind: Kind) -> impl Iterator<Item = (Mesh, [u8; 3])> {
    let mut batches: [Batch; 5] = Default::default();
    let mut seed = Seed(item.id as u32);
    match kind {
        Kind::Tree => tree(&mut batches, &mut seed),
        Kind::Garden | Kind::Hedge => border(&mut batches, &mut seed, item, kind == Kind::Hedge),
        _ => {}
    }
    let base = item.color;
    let shade = |f: f32| base.map(|v| (v as f32 * f) as u8);
    let colors = [
        [95, 62, 38],
        shade(0.63),
        shade(0.87),
        shade(1.13),
        [217, 139, 145],
    ];
    batches
        .into_iter()
        .zip(colors)
        .filter(|(batch, _)| !batch.points.is_empty())
        .map(|(batch, c)| (batch.finish(), c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Point;
    #[test]
    fn plants_use_a_handful_of_bounded_meshes_even_on_large_sites() {
        for kind in [Kind::Tree, Kind::Hedge, Kind::Garden] {
            let f = kind
                .between(4, Point::default(), Point::new(90., 30.))
                .unwrap();
            let parts: Vec<_> = meshes(&f, kind).collect();
            assert!((3..=5).contains(&parts.len()));
            assert!(parts.iter().map(|(m, _)| m.count_vertices()).sum::<usize>() < 36000);
            for (m, _) in &parts {
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(normals)) =
                    m.attribute(Mesh::ATTRIBUTE_NORMAL)
                else {
                    panic!()
                };
                assert!(normals.iter().flatten().all(|v| v.is_finite()));
            }
        }
    }
}
