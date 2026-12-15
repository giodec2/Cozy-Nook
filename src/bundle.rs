//! Self-contained `.nookbundle` ZIP archives for sharing plans with custom & package furniture.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
};

use serde::{Deserialize, Serialize};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    catalog::{self, ImportedLibrary},
    model::Project,
    packages::PACKS,
};

const MAX_BUNDLE_BYTES: u64 = 160 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRY_COUNT: usize = 2048;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleManifest {
    pub version: u32,
    pub app_version: String,
    pub project_name: String,
    #[serde(default)]
    pub embedded_assets: Vec<String>,
    #[serde(default)]
    pub missing_assets: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ExportReport {
    pub embedded_count: usize,
    pub missing_assets: Vec<String>,
}

pub struct ImportedBundle {
    pub project: Project,
    pub libraries: Vec<ImportedLibrary>,
    pub preview_png: Option<Vec<u8>>,
    pub installed_assets: usize,
}

fn atomic_write(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create directory: {e}"))?;
    let mut staged =
        tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("Could not stage file: {e}"))?;
    staged
        .write_all(bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|e| format!("Could not write file: {e}"))?;
    staged
        .persist(path)
        .map_err(|e| format!("Could not save file: {e}"))?;
    Ok(())
}

/// Export a project and all referenced non-bundled furniture assets into a `.nookbundle` archive.
pub fn export_bundle(
    project: &Project,
    libraries_dir: &Path,
    preview_png: Option<&[u8]>,
    dest: &Path,
) -> Result<ExportReport, String> {
    let project_json = project.to_json_bytes()?;
    let bundled_scopia = catalog::bundled_scopia_ids();

    let referenced: BTreeSet<&str> = project
        .furniture
        .iter()
        .map(|f| f.asset.as_str())
        .collect();

    let mut embedded_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut embedded_assets: Vec<String> = Vec::new();
    let mut missing_assets: Vec<String> = Vec::new();
    let mut extra_scopia_indices: Vec<u32> = Vec::new();
    let mut sh3f_hashes: HashSet<String> = HashSet::new();

    for asset_id in referenced {
        if !asset_id.contains(':') {
            // Built-in procedural furniture.
            continue;
        }
        if bundled_scopia.contains(asset_id) {
            // Bundled in every Cozy Nook executable.
            continue;
        }
        if let Some(hash) = asset_id.strip_prefix("glb:") {
            if let Some((filename, bytes)) = find_cached_glb(libraries_dir, hash) {
                embedded_files.push((format!("assets/glb/{filename}"), bytes));
                embedded_assets.push(asset_id.to_owned());
            } else {
                missing_assets.push(asset_id.to_owned());
            }
        } else if let Some(rest) = asset_id.strip_prefix("sh3f:") {
            let Some((hash, _idx)) = rest.split_once(':') else {
                missing_assets.push(asset_id.to_owned());
                continue;
            };
            if hash == crate::packages::SCOPIA_HASH {
                if let Ok(idx) = _idx.parse::<u32>() {
                    extra_scopia_indices.push(idx);
                    embedded_assets.push(asset_id.to_owned());
                }
                continue;
            }
            if sh3f_hashes.insert(hash.to_owned()) {
                let path = libraries_dir.join(format!("{hash}.sh3f"));
                if let Ok(bytes) = fs::read(&path) {
                    embedded_files.push((format!("assets/sh3f/{hash}.sh3f"), bytes));
                    embedded_assets.push(asset_id.to_owned());
                } else {
                    missing_assets.push(asset_id.to_owned());
                }
            }
        } else if let Some(idx_str) = asset_id.strip_prefix("scopia:") {
            if let Ok(idx) = idx_str.parse::<u32>() {
                extra_scopia_indices.push(idx);
            } else {
                missing_assets.push(asset_id.to_owned());
            }
        } else if let Some((pack_key, piece_key)) = find_package_piece(asset_id) {
            let path = libraries_dir
                .join("packages")
                .join(pack_key)
                .join(format!("{piece_key}.glb"));
            if let Ok(bytes) = fs::read(&path) {
                embedded_files.push((
                    format!("assets/packages/{pack_key}/{piece_key}.glb"),
                    bytes,
                ));
                embedded_assets.push(asset_id.to_owned());
            } else {
                missing_assets.push(asset_id.to_owned());
            }
        } else {
            missing_assets.push(asset_id.to_owned());
        }
    }

    if !extra_scopia_indices.is_empty() {
        extra_scopia_indices.sort_unstable();
        extra_scopia_indices.dedup();
        let scopia_archive = libraries_dir
            .join("packages")
            .join("scopia-1.9.3")
            .join("source.sh3f");
        match subset_sh3f(&scopia_archive, &extra_scopia_indices, true) {
            Ok((subset_bytes, included)) => {
                if !subset_bytes.is_empty() {
                    embedded_files.push(("assets/scopia_extra.sh3f".into(), subset_bytes));
                }
                for idx in &extra_scopia_indices {
                    let id = format!("scopia:{idx}");
                    if included.contains(idx) {
                        embedded_assets.push(id);
                    } else {
                        missing_assets.push(id);
                    }
                }
            }
            Err(_) => {
                for idx in &extra_scopia_indices {
                    missing_assets.push(format!("scopia:{idx}"));
                }
            }
        }
    }

    let manifest = BundleManifest {
        version: 1,
        app_version: env!("CARGO_PKG_VERSION").into(),
        project_name: project.name.clone(),
        embedded_assets: embedded_assets.clone(),
        missing_assets: missing_assets.clone(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("Could not serialize bundle manifest: {e}"))?;

    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Could not create export folder: {e}"))?;
    let staged = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Could not create temporary bundle: {e}"))?;

    {
        let mut zip = ZipWriter::new(staged.as_file());
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        zip.start_file("project.nook", deflated)
            .map_err(|e| format!("Could not write plan to bundle: {e}"))?;
        zip.write_all(&project_json)
            .map_err(|e| format!("Could not write plan to bundle: {e}"))?;
        zip.start_file("manifest.json", deflated)
            .map_err(|e| format!("Could not write manifest to bundle: {e}"))?;
        zip.write_all(&manifest_bytes)
            .map_err(|e| format!("Could not write manifest to bundle: {e}"))?;
        if let Some(png) = preview_png {
            zip.start_file("preview.png", stored)
                .map_err(|e| format!("Could not write preview to bundle: {e}"))?;
            zip.write_all(png)
                .map_err(|e| format!("Could not write preview to bundle: {e}"))?;
        }
        for (entry_path, bytes) in embedded_files {
            let opts = if entry_path.ends_with(".sh3f") || entry_path.ends_with(".png") {
                stored
            } else {
                deflated
            };
            zip.start_file(entry_path, opts)
                .map_err(|e| format!("Could not write asset to bundle: {e}"))?;
            zip.write_all(&bytes)
                .map_err(|e| format!("Could not write asset to bundle: {e}"))?;
        }
        zip.finish()
            .map_err(|e| format!("Could not finalize bundle: {e}"))?;
    }
    staged
        .as_file()
        .sync_all()
        .map_err(|e| format!("Could not sync bundle: {e}"))?;
    staged
        .persist(dest)
        .map_err(|e| format!("Could not save bundle: {e}"))?;

    Ok(ExportReport {
        embedded_count: embedded_assets.len(),
        missing_assets,
    })
}

/// Import a `.nookbundle` archive, installing any bundled furniture assets into `libraries_dir`.
pub fn import_bundle(bundle_path: &Path, libraries_dir: &Path) -> Result<ImportedBundle, String> {
    let file = File::open(bundle_path).map_err(|e| format!("Could not open bundle: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("Could not inspect bundle: {e}"))?;
    if meta.len() > MAX_BUNDLE_BYTES {
        return Err("Bundle exceeds the 160 MB size limit.".into());
    }
    let mut zip = ZipArchive::new(file)
        .map_err(|_| "This file is not a valid Cozy Nook bundle (.nookbundle).".to_owned())?;
    if zip.len() > MAX_ENTRY_COUNT {
        return Err("Bundle contains too many entries.".into());
    }

    let mut remaining = MAX_EXPANDED_BYTES;
    let mut read_entry = |zip: &mut ZipArchive<File>, name: &str| -> Result<Vec<u8>, String> {
        let entry = zip
            .by_name(name)
            .map_err(|_| format!("Missing {name} in bundle."))?;
        let limit = remaining.min(MAX_BUNDLE_BYTES);
        if entry.size() > limit {
            return Err(format!("{name} exceeds the bundle import limit."));
        }
        let mut buf = Vec::new();
        entry
            .take(limit + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("Could not read {name}: {e}"))?;
        if buf.len() as u64 > limit {
            return Err(format!("{name} exceeds the bundle import limit."));
        }
        remaining = remaining.saturating_sub(buf.len() as u64);
        Ok(buf)
    };

    let project_bytes = read_entry(&mut zip, "project.nook")?;
    let project = Project::from_json_bytes(&project_bytes)?;
    let preview_png = read_entry(&mut zip, "preview.png").ok();

    let asset_names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_owned()))
        .filter(|name| name.starts_with("assets/") && !name.ends_with('/'))
        .collect();

    let mut libraries = Vec::new();
    let mut installed_assets = 0usize;

    for name in asset_names {
        if !safe_zip_path(&name) {
            continue;
        }
        let bytes = read_entry(&mut zip, &name)?;
        if let Some(filename) = name.strip_prefix("assets/glb/") {
            if !valid_filename(filename) || !filename.ends_with(".glb") {
                continue;
            }
            let stem = filename.trim_end_matches(".glb");
            let display_name = stem.split_once("--").map_or(stem, |(_, n)| n);
            let lib = crate::glb::decode(&bytes, display_name)?;
            atomic_write(libraries_dir, &libraries_dir.join(filename), &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if let Some(filename) = name.strip_prefix("assets/sh3f/") {
            if !valid_filename(filename) || !filename.ends_with(".sh3f") {
                continue;
            }
            let lib = catalog::decode(&bytes)?;
            atomic_write(libraries_dir, &libraries_dir.join(filename), &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if name == "assets/scopia_extra.sh3f" {
            let lib = catalog::decode(&bytes)?;
            let cache_name = format!("scopia-subset-{}.sh3f", &lib.id[..16.min(lib.id.len())]);
            atomic_write(libraries_dir, &libraries_dir.join(cache_name), &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if let Some(rel) = name.strip_prefix("assets/packages/") {
            let Some((pack_key, filename)) = rel.split_once('/') else {
                continue;
            };
            if !valid_filename(pack_key)
                || !valid_filename(filename)
                || !filename.ends_with(".glb")
            {
                continue;
            }
            let piece_key = filename.trim_end_matches(".glb");
            let Some(pack) = PACKS.iter().find(|p| p.key == pack_key) else {
                continue;
            };
            let Some(piece) = pack
                .items
                .iter()
                .find(|p| p.id.split_once(':').is_some_and(|(_, k)| k == piece_key))
            else {
                continue;
            };
            let mut decoded = crate::glb::decode(&bytes, &piece.name)?;
            let pack_dir = libraries_dir.join("packages").join(pack_key);
            atomic_write(&pack_dir, &pack_dir.join(filename), &bytes)?;
            atomic_write(
                &pack_dir,
                &pack_dir.join(format!("{piece_key}.installed")),
                b"1\n",
            )?;
            if let Some(item) = decoded.items.first_mut() {
                item.id.clone_from(&piece.id);
                item.name.clone_from(&piece.name);
                item.room.clone_from(&piece.room);
                item.category.clone_from(&piece.category);
                item.width = piece.size[0];
                item.depth = piece.size[1];
                item.height = piece.size[2];
                item.license.clone_from(&pack.license);
                item.creator = piece.creator.clone().unwrap_or_else(|| pack.credit.clone());
                item.preview = crate::packages::preview(&piece.id).map(<[u8]>::to_vec);
            }
            installed_assets += decoded.items.len();
            libraries.push(decoded);
        }
    }

    Ok(ImportedBundle {
        project,
        libraries,
        preview_png,
        installed_assets,
    })
}

fn find_cached_glb(libraries_dir: &Path, hash: &str) -> Option<(String, Vec<u8>)> {
    let prefix = format!("{hash}--");
    let entries = fs::read_dir(libraries_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_str()?.to_owned();
        if name.starts_with(&prefix) && name.ends_with(".glb") {
            let bytes = fs::read(entry.path()).ok()?;
            return Some((name, bytes));
        }
    }
    None
}

fn find_package_piece(asset_id: &str) -> Option<(&'static str, &str)> {
    for pack in PACKS.iter() {
        if pack.archive.is_some() {
            continue;
        }
        if pack.ids.contains(asset_id) {
            let piece_key = asset_id.split_once(':')?.1;
            return Some((pack.key.as_str(), piece_key));
        }
    }
    None
}

fn safe_zip_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains('\0')
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
}

/// Extract only the requested catalog indices (and their OBJ/MTL/textures/icons) from an `.sh3f`
/// archive into a compact standalone `.sh3f` byte vector.
fn subset_sh3f(
    source_path: &Path,
    indices: &[u32],
    mark_scopia_subset: bool,
) -> Result<(Vec<u8>, HashSet<u32>), String> {
    let file = File::open(source_path).map_err(|e| format!("Could not open archive: {e}"))?;
    let mut src = ZipArchive::new(file).map_err(|e| format!("Invalid sh3f archive: {e}"))?;
    let mut props_bytes = Vec::new();
    src.by_name("PluginFurnitureCatalog.properties")
        .map_err(|_| "Missing catalog properties".to_owned())?
        .read_to_end(&mut props_bytes)
        .map_err(|e| e.to_string())?;
    let props = java_properties::read(Cursor::new(&props_bytes))
        .map_err(|e| format!("Could not read catalog properties: {e}"))?;

    let wanted: HashSet<u32> = indices.iter().copied().collect();
    let mut included = HashSet::new();
    let mut files_to_copy: BTreeSet<String> = BTreeSet::new();
    let mut filtered: HashMap<String, String> = HashMap::new();

    for (k, v) in &props {
        if let Some((_, idx_str)) = k.rsplit_once('#') {
            if let Ok(idx) = idx_str.parse::<u32>()
                && wanted.contains(&idx)
            {
                filtered.insert(k.clone(), v.clone());
            }
        } else {
            filtered.insert(k.clone(), v.clone());
        }
    }
    if mark_scopia_subset {
        filtered.insert("cozyNookScopiaSubset".into(), "true".into());
    }

    let normalize = |base: &str, rel: &str| -> Option<String> {
        let rel = rel.trim().replace('\\', "/");
        let mut parts = Vec::new();
        if !rel.starts_with('/')
            && let Some((folder, _)) = base.rsplit_once('/')
        {
            parts.extend(folder.split('/'));
        }
        for seg in rel.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                s => parts.push(s),
            }
        }
        (!parts.is_empty()).then(|| parts.join("/"))
    };

    for &idx in indices {
        let Some(model_raw) = props.get(&format!("model#{idx}")) else {
            continue;
        };
        let Some(obj_path) = normalize("", model_raw) else {
            continue;
        };
        let Ok(mut obj_entry) = src.by_name(&obj_path) else {
            continue;
        };
        let mut obj_bytes = Vec::new();
        if obj_entry.read_to_end(&mut obj_bytes).is_err() {
            continue;
        }
        drop(obj_entry);
        included.insert(idx);
        files_to_copy.insert(obj_path.clone());

        if let Some(icon_raw) = props.get(&format!("icon#{idx}"))
            && let Some(icon_path) = normalize("", icon_raw)
        {
            files_to_copy.insert(icon_path);
        }

        // Follow `mtllib` references inside OBJ and texture references inside MTL.
        let obj_text = String::from_utf8_lossy(&obj_bytes);
        let mut mtl_paths = Vec::new();
        for line in obj_text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("mtllib ")
                && let Some(p) = normalize(&obj_path, rest)
            {
                mtl_paths.push(p);
            }
        }
        for mtl_path in mtl_paths {
            let Ok(mut mtl_entry) = src.by_name(&mtl_path) else {
                continue;
            };
            let mut mtl_bytes = Vec::new();
            if mtl_entry.read_to_end(&mut mtl_bytes).is_err() {
                continue;
            }
            drop(mtl_entry);
            files_to_copy.insert(mtl_path.clone());
            let mtl_text = String::from_utf8_lossy(&mtl_bytes);
            for line in mtl_text.lines() {
                let trimmed = line.trim();
                for prefix in ["map_Kd ", "map_Ka ", "map_d ", "map_Bump ", "bump "] {
                    if let Some(rest) = trimmed.strip_prefix(prefix) {
                        let candidate = rest.trim();
                        if let Some(tex) = normalize(&mtl_path, candidate)
                            && src.by_name(&tex).is_ok()
                        {
                            files_to_copy.insert(tex);
                        }
                    }
                }
            }
        }
    }

    if included.is_empty() {
        return Ok((Vec::new(), included));
    }

    let mut out_props = Vec::new();
    java_properties::write(&mut out_props, &filtered)
        .map_err(|e| format!("Could not write subset properties: {e}"))?;

    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer
            .start_file("PluginFurnitureCatalog.properties", opts)
            .map_err(|e| e.to_string())?;
        writer.write_all(&out_props).map_err(|e| e.to_string())?;
        for path in files_to_copy {
            if let Ok(mut entry) = src.by_name(&path) {
                let mut data = Vec::new();
                if entry.read_to_end(&mut data).is_ok() {
                    writer.start_file(&path, opts).map_err(|e| e.to_string())?;
                    writer.write_all(&data).map_err(|e| e.to_string())?;
                }
            }
        }
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok((buf.into_inner(), included))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::model::{Furniture, Point};

    fn minimal_glb() -> Vec<u8> {
        let mut bin = Vec::new();
        for v in [0_f32, 0., 0., 1., 0., 0., 0., 1., 1.] {
            bin.extend(v.to_le_bytes());
        }
        let doc = serde_json::json!({
            "asset": { "version": "2.0" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 } }] }],
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": bin.len() }],
            "accessors": [{
                "bufferView": 0,
                "componentType": 5126,
                "count": 3,
                "type": "VEC3",
                "min": [0.0, 0.0, 0.0],
                "max": [1.0, 1.0, 1.0]
            }]
        });
        let mut json = serde_json::to_vec(&doc).unwrap();
        json.resize(json.len().next_multiple_of(4), b' ');
        bin.resize(bin.len().next_multiple_of(4), 0);
        let total = 28 + json.len() + bin.len();
        let mut glb = Vec::with_capacity(total);
        glb.extend(b"glTF");
        glb.extend(2u32.to_le_bytes());
        glb.extend((total as u32).to_le_bytes());
        for (tag, chunk) in [(b"JSON", json), (b"BIN\0", bin)] {
            glb.extend((chunk.len() as u32).to_le_bytes());
            glb.extend(tag);
            glb.extend(chunk);
        }
        glb
    }

    #[test]
    fn bundle_exports_custom_glb_and_imports_cleanly_on_a_fresh_machine() {
        let machine_a = tempfile::tempdir().unwrap();
        let machine_b = tempfile::tempdir().unwrap();
        let glb_src = machine_a.path().join("Custom Lamp.glb");
        fs::write(&glb_src, minimal_glb()).unwrap();
        let libs_a = machine_a.path().join("libraries");
        let imported = Catalog::import(&glb_src, &libs_a).unwrap();
        let custom_id = imported.items[0].id.clone();

        let mut project = Project::demo();
        project.furniture.push(Furniture {
            finishes: Default::default(),
            id: project.next_id(),
            asset: custom_id.clone(),
            name: "Custom Lamp".into(),
            position: Point::new(0.5, 0.5),
            elevation: 0.0,
            width: 1.0,
            depth: 1.0,
            height: 1.0,
            rotation: 0.0,
            pose: Default::default(),
            color: [200, 180, 160],
            light: None,
        });

        let bundle_path = machine_a.path().join("shared.nookbundle");
        let report = export_bundle(&project, &libs_a, Some(b"PNGDATA"), &bundle_path).unwrap();
        assert_eq!(report.embedded_count, 1);
        assert!(report.missing_assets.is_empty());

        let libs_b = machine_b.path().join("libraries");
        let restored = import_bundle(&bundle_path, &libs_b).unwrap();
        assert_eq!(restored.project, project);
        assert_eq!(restored.installed_assets, 1);
        assert_eq!(restored.preview_png.as_deref(), Some(b"PNGDATA".as_slice()));

        // Fresh restart on machine B restores the bundled asset offline automatically.
        let cached = Catalog::read_cached(&libs_b).unwrap();
        assert!(cached.iter().flat_map(|l| &l.items).any(|i| i.id == custom_id));
    }
}
