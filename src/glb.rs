//! Import the static scene of a self-contained glTF binary, keeping the authored metre scale.
use crate::catalog::{CatalogItem, ImportedLibrary, ModelPart, vertex_normals};
use bevy::math::{Mat4, Vec3};
use gltf::{
    buffer,
    mesh::{Mode, Semantic},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub fn decode(bytes: &[u8], name: &str) -> Result<ImportedLibrary, String> {
    let file = gltf::Gltf::from_slice(bytes).map_err(|e| format!("Invalid GLB: {e}"))?;
    let blob = file
        .blob
        .as_deref()
        .ok_or("The GLB needs an embedded binary buffer.")?;
    if file
        .buffers()
        .any(|b| !matches!(b.source(), buffer::Source::Bin) || b.length() > blob.len())
        || file.views().any(|v| {
            v.offset()
                .checked_add(v.length())
                .is_none_or(|end| end > blob.len())
        })
    {
        return Err("Export a self-contained GLB with embedded buffers.".into());
    }
    let scene = file
        .default_scene()
        .or_else(|| file.scenes().next())
        .ok_or("GLB has no scene")?;
    let mut stack: Vec<_> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    let mut visited = HashSet::new();
    let mut model = Vec::new();
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    let mut images = HashMap::<usize, Arc<[u8]>>::new();
    let mut remaining = 1_000_000;
    let mut indices_left = 6_000_000;
    let mut image_bytes = |tex: gltf::Texture| -> Result<Arc<[u8]>, String> {
        let image = tex.source();
        if let Some(bytes) = images.get(&image.index()) {
            return Ok(bytes.clone());
        }
        let gltf::image::Source::View { view, .. } = image.source() else {
            return Err("Embed the model's images in the GLB.".into());
        };
        let bytes = &blob[view.offset()..view.offset() + view.length()];
        if bytes.len() > 16 * 1024 * 1024 {
            return Err("Embedded texture exceeds 16 MB".into());
        }
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (w, h) = reader
            .into_dimensions()
            .map_err(|_| "Use PNG or JPEG textures in the GLB.")?;
        if w.max(h) > 4096 {
            return Err("Embedded textures must be 4096 pixels or smaller.".into());
        }
        let data = Arc::<[u8]>::from(bytes);
        images.insert(image.index(), data.clone());
        Ok(data)
    };
    while let Some((node, parent)) = stack.pop() {
        if !visited.insert(node.index()) {
            return Err("GLB contains a repeated scene node".into());
        }
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        stack.extend(node.children().map(|child| (child, world)));
        let Some(mesh) = node.mesh() else {
            continue;
        };
        if node.skin().is_some() {
            return Err("Export a static furniture mesh before importing a skinned model.".into());
        }
        for primitive in mesh.primitives() {
            if primitive.mode() != Mode::Triangles {
                return Err("Export the GLB with triangulated surfaces.".into());
            }
            let count = primitive
                .get(&Semantic::Positions)
                .ok_or("Missing positions")?
                .count();
            let index_count = primitive.indices().map_or(count, |a| a.count());
            if count == 0 || count > remaining || index_count > indices_left {
                return Err("GLB exceeds the furniture mesh budget.".into());
            }
            remaining -= count;
            indices_left -= index_count;
            let reader = primitive.reader(|_| Some(blob));
            let positions: Vec<_> = reader
                .read_positions()
                .ok_or("Incomplete vertex data")?
                .map(|p| {
                    let p = world.transform_point3(Vec3::from_array(p));
                    low = low.min(p);
                    high = high.max(p);
                    p.to_array()
                })
                .collect();
            let mut indices: Vec<_> = reader
                .read_indices()
                .map(|v| v.into_u32().collect())
                .unwrap_or_else(|| (0..count as u32).collect());
            if positions.len() != count
                || positions.iter().flatten().any(|v| !v.is_finite())
                || indices.len() % 3 != 0
                || indices.iter().any(|i| *i as usize >= count)
            {
                return Err("Invalid GLB triangle data".into());
            }
            if world.determinant() < 0. {
                for tri in indices.chunks_exact_mut(3) {
                    tri.swap(1, 2);
                }
            }
            let normal_matrix = world.inverse().transpose();
            let normals = reader
                .read_normals()
                .map(|ns| {
                    ns.map(|v| {
                        normal_matrix
                            .transform_vector3(Vec3::from_array(v))
                            .normalize_or(Vec3::Y)
                            .to_array()
                    })
                    .collect::<Vec<_>>()
                })
                .unwrap_or_else(|| vertex_normals(&positions, &indices));
            let material = primitive.material();
            let pbr = material.pbr_metallic_roughness();
            let uv_set = pbr
                .base_color_texture()
                .or_else(|| pbr.metallic_roughness_texture())
                .map_or(0, |t| t.tex_coord());
            if pbr
                .metallic_roughness_texture()
                .is_some_and(|t| t.tex_coord() != uv_set)
            {
                return Err(
                    "Use the same UV set for base colour and metallic-roughness textures.".into(),
                );
            }
            let uvs = reader
                .read_tex_coords(uv_set)
                .map(|uv| uv.into_f32().collect::<Vec<_>>())
                .unwrap_or_else(|| vec![[0.; 2]; count]);
            if normals.len() != count
                || uvs.len() != count
                || uvs.iter().flatten().any(|v| !v.is_finite())
            {
                return Err("Invalid GLB vertex attributes.".into());
            }
            let mut color = pbr.base_color_factor();
            for c in &mut color[..3] {
                *c = if *c <= 0.0031308 {
                    12.92 * *c
                } else {
                    1.055 * c.powf(1. / 2.4) - 0.055
                };
            }
            let slot = pbr
                .base_color_texture()
                .map(|t| format!("image/{}", t.texture().source().index()))
                .unwrap_or_else(|| {
                    material
                        .index()
                        .map_or_else(|| "default".into(), |i| format!("material/{i}"))
                });
            let slot_name = material
                .name()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    material
                        .index()
                        .map_or_else(|| "Surface".into(), |i| format!("Material {}", i + 1))
                });
            model.push(ModelPart {
                slot,
                slot_name,
                positions,
                normals,
                uvs,
                indices,
                color,
                texture: pbr
                    .base_color_texture()
                    .map(|t| image_bytes(t.texture()))
                    .transpose()?,
                metallic: pbr.metallic_factor(),
                roughness: pbr.roughness_factor(),
                metal_rough: pbr
                    .metallic_roughness_texture()
                    .map(|t| image_bytes(t.texture()))
                    .transpose()?,
            });
        }
    }
    if model.is_empty() {
        return Err("The GLB contains no furniture surfaces.".into());
    }
    let size = (high - low).max(Vec3::splat(0.001));
    if size.max_element() > 100. {
        return Err("GLB is over 100 metres wide, deep or tall. Check its export scale.".into());
    }
    let origin = Vec3::new((low.x + high.x) / 2., low.y, (low.z + high.z) / 2.);
    for part in &mut model {
        for p in &mut part.positions {
            *p = ((Vec3::from_array(*p) - origin) / size).to_array();
        }
        for n in &mut part.normals {
            *n = (Vec3::from_array(*n) * size)
                .normalize_or(Vec3::Y)
                .to_array();
        }
    }
    let id = format!("{:x}", Sha256::digest(bytes));
    let color = std::array::from_fn(|i| (model[0].color[i] * 255.) as u8);
    let (room, category) = crate::taxonomy::imported(name, "", "", false);
    let item = CatalogItem {
        id: format!("glb:{id}"),
        name: name.into(),
        room: room.into(),
        category: category.into(),
        width: size.x.into(),
        height: size.y.into(),
        depth: size.z.into(),
        color,
        creator: file.as_json().asset.copyright.clone().unwrap_or_default(),
        license: String::new(),
        preview: None,
        model,
        light_sources: Vec::new(),
    };
    Ok(ImportedLibrary {
        id,
        name: name.into(),
        items: vec![item],
        skipped: 0,
    })
}

#[cfg(test)]
mod tests {
    use crate::catalog::Catalog;
    #[test]
    fn imports_static_mesh_with_native_scale_and_pbr_then_reopens_without_source() {
        let mut bin = Vec::new();
        for v in [0_f32, 0., 0., 1., 0., 0., 0., 1., 1.] {
            bin.extend(v.to_le_bytes());
        }
        let doc = serde_json::json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0,"scale":[2,1,3],"translation":[10,2,1]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0}]}],
            "buffers":[{"byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,1]}],
            "materials":[{"pbrMetallicRoughness":{"metallicFactor":0.83,"roughnessFactor":0.21}}]});
        let mut json = serde_json::to_vec(&doc).unwrap();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut data = b"glTF".to_vec();
        data.extend(2u32.to_le_bytes());
        data.extend(((28 + bin.len() + json.len()) as u32).to_le_bytes());
        data.extend((json.len() as u32).to_le_bytes());
        data.extend(b"JSON");
        data.extend(json);
        data.extend((bin.len() as u32).to_le_bytes());
        data.extend(b"BIN\0");
        data.extend(bin);
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("Reading chair.glb");
        let cache = tmp.path().join("catalog");
        std::fs::write(&file, data).unwrap();
        let imported = Catalog::import(&file, &cache).unwrap();
        let item = &imported.items[0];
        assert_eq!((item.width, item.depth, item.height), (2., 3., 1.));
        assert_eq!(item.model[0].indices, [0, 1, 2]);
        assert_eq!(item.model[0].metallic, 0.83);
        assert_eq!(item.model[0].roughness, 0.21);
        std::fs::remove_file(file).unwrap();
        let restored = Catalog::read_cached(&cache).unwrap();
        assert_eq!(restored[0].items[0].id, item.id);
        assert_eq!(restored[0].items[0].name, "Reading chair");
    }
}
