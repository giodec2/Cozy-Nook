use crate::finishes::{self, Finish, Sheen};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    render::render_resource::TextureFormat,
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct FinishMaps(HashMap<(String, &'static str), Handle<Image>>);
impl FinishMaps {
    fn image(&mut self, images: &mut Assets<Image>, id: &str, map: &'static str) -> Handle<Image> {
        self.0
            .entry((id.into(), map))
            .or_insert_with(|| {
                let mut image = crate::scene::decode_texture(&finishes::map_bytes(id, map))
                    .expect("bundled finish image");
                if map == "normal" || map == "roughness" {
                    image.texture_descriptor.format = TextureFormat::Rgba8Unorm;
                }
                if map == "roughness"
                    && let Some(data) = &mut image.data
                {
                    // glTF PBR reads roughness from green and metalness from blue.
                    for pixel in data.chunks_exact_mut(4) {
                        pixel[2] = 255;
                    }
                }
                let base = image::RgbaImage::from_raw(
                    image.width(),
                    image.height(),
                    image.data.take().unwrap(),
                )
                .unwrap();
                let levels = finishes::mip_chain(base);
                image.texture_descriptor.mip_level_count = levels.len() as u32;
                image.data = Some(
                    levels
                        .into_iter()
                        .flat_map(image::RgbaImage::into_raw)
                        .collect(),
                );
                let mut sampler = ImageSamplerDescriptor::linear();
                sampler.address_mode_u = ImageAddressMode::Repeat;
                sampler.address_mode_v = ImageAddressMode::Repeat;
                image.sampler = ImageSampler::Descriptor(sampler);
                images.add(image)
            })
            .clone()
    }
    pub fn retain_used(&mut self, project: &crate::model::Project) {
        if self.0.is_empty() {
            return;
        }
        let active: std::collections::HashSet<_> = project
            .levels()
            .flat_map(|project| {
                project
                    .walls
                    .iter()
                    .map(|w| &w.finishes)
                    .chain(project.openings.iter().map(|o| &o.finishes))
                    .chain(project.furniture.iter().map(|f| &f.finishes))
                    .chain(project.room_styles.iter().map(|r| &r.finishes))
            })
            .flat_map(|m| m.values().map(|f| f.texture.as_str()))
            .chain(project.roof.iter().map(|r| r.finish.texture.as_str()))
            .collect();
        self.0.retain(|(id, _), _| active.contains(id.as_str()));
    }
    pub fn material(
        &mut self,
        f: &Finish,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        let spec = finishes::texture(&f.texture).expect("validated finish");
        let [r, g, b] = f.colour.unwrap_or([255; 3]);
        materials.add(StandardMaterial {
            base_color: Color::srgb_u8(r, g, b),
            base_color_texture: Some(self.image(images, &f.texture, f.colour_map())),
            normal_map_texture: Some(self.image(images, &f.texture, "normal")),
            metallic_roughness_texture: (f.sheen == Sheen::Natural)
                .then(|| self.image(images, &f.texture, "roughness")),
            perceptual_roughness: f.sheen.roughness(),
            metallic: if spec.family == "Metal" { 1. } else { 0. },
            cull_mode: None,
            double_sided: true,
            ..default()
        })
    }
}

/// Split UV seams only where the projection plane changes. Positions stay in mesh space.
pub(crate) fn project_mesh(
    mesh: &Mesh,
    scale: Vec3,
    offset: Vec3,
    period: [f32; 2],
    include: impl Fn(Vec3) -> bool,
) -> Option<Mesh> {
    let VertexAttributeValues::Float32x3(src) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else {
        return None;
    };
    let VertexAttributeValues::Float32x3(normals) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)? else {
        return None;
    };
    let indices: Vec<_> = mesh
        .indices()
        .map_or_else(|| (0..src.len()).collect(), |idx| idx.iter().collect());
    let mut keys = HashMap::new();
    let (mut p, mut n, mut uv, mut ix) = (vec![], vec![], vec![], vec![]);
    for tri in indices.chunks_exact(3) {
        let xyz = [tri[0], tri[1], tri[2]].map(|i| Vec3::from_array(src[i]) * scale);
        let normal = (xyz[1] - xyz[0]).cross(xyz[2] - xyz[0]);
        if !include(normal.normalize_or_zero()) {
            continue;
        }
        let abs = normal.abs();
        let plane = if abs.y >= abs.x && abs.y >= abs.z {
            1
        } else if abs.z >= abs.x {
            2
        } else {
            0
        };
        for &idx in tri {
            let i = *keys.entry((idx, plane)).or_insert_with(|| {
                let i = p.len() as u32;
                p.push(src[idx]);
                n.push(normals[idx]);
                uv.push(finishes::uv(
                    normal,
                    Vec3::from_array(src[idx]) * scale + offset,
                    period,
                ));
                i
            });
            ix.push(i);
        }
    }
    if ix.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, p)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, n)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(ix));
    let _ = mesh.generate_tangents();
    Some(mesh)
}
