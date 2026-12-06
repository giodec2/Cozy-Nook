//! Orthographic catalog footprints share the 3D renderer's indexed meshes, UVs and materials.
use crate::catalog::CatalogItem;
use bevy_egui::egui::{Color32, ColorImage};
use std::collections::HashMap;

pub struct CachedView {
    pub asset: String,
    pub pose: crate::pose::Pose,
    pub dims: [f64; 3],
    pub finishes: crate::finishes::Finishes,
    pub texture: bevy_egui::egui::TextureHandle,
}

pub fn rasterize(item: &CatalogItem) -> ColorImage {
    render(item, None)
}

pub fn render(item: &CatalogItem, furniture: Option<&crate::model::Furniture>) -> ColorImage {
    use bevy::math::{Mat3, Vec3};
    // Transform vertices once per part. Plan projection excludes heading, which the canvas draws.
    let pose = furniture.map(|f| {
        let basis = Mat3::from_quat(f.tilt()) * Mat3::from_diagonal(f.scale());
        (basis, basis.inverse().transpose(), f.plan_extents())
    });
    const SIZE: usize = 192;
    let mut image = ColorImage::filled([SIZE, SIZE], Color32::TRANSPARENT);
    let mut depth = vec![f32::NEG_INFINITY; SIZE * SIZE];
    let mut textures = HashMap::new();
    let mut surface_maps = HashMap::new();
    for part in &item.model {
        let finish = furniture.and_then(|f| f.finishes.get(&part.slot));
        let surface = finish.map(|f| {
            &*surface_maps
                .entry((f.texture.as_str(), f.colour.is_some()))
                .or_insert_with(|| {
                    let b = crate::finishes::map_bytes(&f.texture, f.colour_map());
                    crate::finishes::mip_chain(image::load_from_memory(&b).unwrap().to_rgba8())
                })
        });
        let source_map = part
            .texture
            .as_ref()
            .filter(|_| finish.is_none())
            .and_then(|bytes| {
                textures
                    .entry(bytes.as_ptr())
                    .or_insert_with(|| {
                        image::load_from_memory(bytes)
                            .ok()
                            .map(|img| img.thumbnail(512, 512).into_rgba8())
                    })
                    .as_ref()
            });
        let colour = finish.map_or(part.color, |f| {
            let [r, g, b] = f.colour.unwrap_or([255; 3]).map(|c| c as f32 / 255.);
            [r, g, b, 1.]
        });
        let period = finish
            .and_then(|f| crate::finishes::texture(&f.texture))
            .map(|t| t.metres);
        let transformed = pose.map(|(basis, normal, size)| {
            let positions = part
                .positions
                .iter()
                .map(|p| ((basis * (Vec3::from_array(*p) - Vec3::Y * 0.5)) / size).to_array())
                .collect::<Vec<_>>();
            let normals = part
                .normals
                .iter()
                .map(|n| {
                    (normal * Vec3::from_array(*n))
                        .normalize_or_zero()
                        .to_array()
                })
                .collect::<Vec<_>>();
            (positions, normals)
        });
        let (positions, normals) = transformed
            .as_ref()
            .map_or((&part.positions, &part.normals), |(p, n)| (p, n));
        for tri in part.indices.chunks_exact(3) {
            let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let p = ids.map(|i| positions[i]);
            let xy = p.map(|v| [(v[0] + 0.5) * SIZE as f32, (v[2] + 0.5) * SIZE as f32]);
            let edge = |a: [f32; 2], b: [f32; 2], q: [f32; 2]| {
                (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])
            };
            let area = edge(xy[0], xy[1], xy[2]);
            if area.abs() < 0.00001 {
                continue;
            }
            let uvs = if let (Some(period), Some(f)) = (period, furniture) {
                let metric = ids.map(|i| Vec3::from_array(part.positions[i]) * f.scale().abs());
                let norm = (metric[1] - metric[0]).cross(metric[2] - metric[0]);
                metric.map(|v| crate::finishes::uv(norm, v, period))
            } else {
                ids.map(|i| part.uvs[i])
            };
            let map = surface
                .map(|levels| {
                    let du =
                        bevy::math::Vec2::from_array(uvs[1]) - bevy::math::Vec2::from_array(uvs[0]);
                    let dv =
                        bevy::math::Vec2::from_array(uvs[2]) - bevy::math::Vec2::from_array(uvs[0]);
                    let a =
                        bevy::math::Vec2::from_array(xy[1]) - bevy::math::Vec2::from_array(xy[0]);
                    let b =
                        bevy::math::Vec2::from_array(xy[2]) - bevy::math::Vec2::from_array(xy[0]);
                    let footprint = (du * b.y - dv * a.y)
                        .length()
                        .max((dv * a.x - du * b.x).length())
                        * levels[0].width() as f32
                        / area.abs();
                    &levels[(footprint.max(1.).log2().round() as usize).min(levels.len() - 1)]
                })
                .or(source_map);
            let bounds = |axis: usize| {
                let coord = xy.map(|v| v[axis]);
                let lo = coord
                    .into_iter()
                    .fold(f32::INFINITY, f32::min)
                    .floor()
                    .clamp(0., SIZE as f32) as usize;
                let hi = coord
                    .into_iter()
                    .fold(f32::NEG_INFINITY, f32::max)
                    .ceil()
                    .clamp(0., SIZE as f32) as usize;
                lo..hi
            };
            for y in bounds(1) {
                for x in bounds(0) {
                    let q = [x as f32 + 0.5, y as f32 + 0.5];
                    let a = edge(xy[1], xy[2], q) / area;
                    let b = edge(xy[2], xy[0], q) / area;
                    let c = 1. - a - b;
                    if a.min(b).min(c) < -0.00001 {
                        continue;
                    }
                    let height = a * p[0][1] + b * p[1][1] + c * p[2][1];
                    let pos = y * SIZE + x;
                    if height < depth[pos] {
                        continue;
                    }
                    let interp = |v: [f32; 3]| a * v[0] + b * v[1] + c * v[2];
                    let tex = map.map_or([255; 4], |map| {
                        let uv = |axis: usize| interp(uvs.map(|v| v[axis])).rem_euclid(1.);
                        map.get_pixel(
                            ((uv(0) * map.width() as f32) as u32).min(map.width() - 1),
                            ((uv(1) * map.height() as f32) as u32).min(map.height() - 1),
                        )
                        .0
                    });
                    if f32::from(tex[3]) * colour[3] < 32. {
                        continue;
                    }
                    let n = ids.map(|i| normals[i]);
                    let light = (0.68 + 0.3 * interp(n.map(|v| v[1])).abs()
                        - 0.12 * interp(n.map(|v| v[0]))
                        - 0.1 * interp(n.map(|v| v[2])))
                    .clamp(0.45, 1.15);
                    let rgb =
                        |i: usize| (f32::from(tex[i]) * colour[i] * light).clamp(0., 255.) as u8;
                    image.pixels[pos] = Color32::from_rgb(rgb(0), rgb(1), rgb(2));
                    depth[pos] = height;
                }
            }
        }
    }
    image
}
