//! Self-contained `.nookbundle` ZIP archives for sharing plans with custom & package furniture.
mod transfer;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
};
use transfer::Progress;
pub use transfer::{Completed, Job};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    catalog::{self, ImportedLibrary},
    model::Project,
    packages::PACKS,
};

const MAX_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
const MAX_BUNDLE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_EXPANDED_BYTES: u64 = 768 * 1024 * 1024;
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
}

pub struct ImportedBundle {
    pub project: Project,
    pub libraries: Vec<ImportedLibrary>,
    pub preview_png: Option<Vec<u8>>,
    pub installed_assets: usize,
}

/// Validate every embedded model before making any of them discoverable.
/// TempPath closes the file descriptor, including for large collections.
#[derive(Default)]
struct StagedAssets(Vec<Install>);

struct Install {
    staged: tempfile::TempPath,
    path: PathBuf,
    backup: Option<tempfile::TempPath>,
}

impl StagedAssets {
    fn add(&mut self, dir: &Path, name: &str, data: &[u8]) -> Result<(), String> {
        fs::create_dir_all(dir).map_err(|e| format!("Could not create library folder. {e}"))?;
        let path = dir.join(name);
        if self.0.iter().any(|change| change.path == path) {
            return Err(format!("Duplicate model in bundle: {name}"));
        }
        let temporary = || {
            tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("Could not stage model. {e}"))
        };
        let backup = match path.symlink_metadata() {
            Ok(info) => {
                if !info.is_file() || info.len() > MAX_ENTRY_BYTES {
                    return Err(format!("Cannot replace the existing library entry {name}."));
                }
                // Files are keyed by content. A repeated import normally needs no writes.
                let mut old = File::open(&path).map_err(|e| e.to_string())?;
                if info.len() == data.len() as u64 {
                    let mut digest = Sha256::new();
                    std::io::copy(&mut old, &mut digest).map_err(|e| e.to_string())?;
                    if digest.finalize() == Sha256::digest(data) {
                        return Ok(());
                    }
                    old.rewind().map_err(|e| e.to_string())?;
                }
                let mut backup = temporary()?;
                std::io::copy(&mut old, &mut backup).map_err(|e| e.to_string())?;
                Some(backup.into_temp_path())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("Cannot check the library entry {name}. {e}")),
        };
        let mut file = temporary()?;
        file.write_all(data)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| format!("Could not stage model. {e}"))?;
        self.0.push(Install {
            staged: file.into_temp_path(),
            path,
            backup,
        });
        Ok(())
    }

    fn install(self) -> Result<(), String> {
        let mut installed = Vec::<(PathBuf, Option<tempfile::TempPath>)>::new();
        for Install {
            staged,
            path,
            backup,
        } in self.0
        {
            let result = if backup.is_some() {
                staged.persist(&path)
            } else {
                staged.persist_noclobber(&path)
            };
            if let Err(error) = result {
                let mut message = format!("Could not install model. {error}");
                for (target, previous) in installed.into_iter().rev() {
                    let rollback = if let Some(old) = previous {
                        old.persist(&target).map_err(|e| {
                            let reason = e.error;
                            if let Ok(kept) = e.path.keep() {
                                message.push_str(&format!(
                                    " Original file retained at {}.",
                                    kept.display()
                                ));
                            }
                            reason
                        })
                    } else {
                        fs::remove_file(&target)
                    };
                    if let Err(e) = rollback {
                        message.push_str(&format!(" Cannot restore {}. {e}", target.display()));
                    }
                }
                return Err(message);
            }
            installed.push((path, backup));
        }
        Ok(())
    }
}

// Stage the whole archive before replacing the destination. External model files are
// streamed individually, so a furnished house does not need another full copy in RAM.
struct Writer<'a> {
    zip: ZipWriter<&'a File>,
    progress: &'a Progress,
    remaining: u64,
    count: usize,
}

impl Writer<'_> {
    fn finish(self) -> Result<(), String> {
        self.zip
            .finish()
            .map_err(|e| format!("Could not finish bundle. {e}"))?;
        Ok(())
    }

    fn add(&mut self, name: &str, data: impl Read) -> Result<(), String> {
        self.stream(name, data, None)
    }

    fn file(&mut self, name: &str, file: &Path, expected: &str) -> Result<(), String> {
        let data = File::open(file)
            .map_err(|e| format!("Missing model {name}. Restore the library and retry. {e}"))?;
        self.stream(name, data, Some(expected))
    }

    // Hash the bytes being packed. A separate verification pass could race
    // with an installer replacing a file, and doubles the disk reads.
    fn stream(
        &mut self,
        name: &str,
        mut data: impl Read,
        expected: Option<&str>,
    ) -> Result<(), String> {
        self.count += 1;
        if self.count > MAX_ENTRY_COUNT {
            return Err("Too many files for one bundle.".into());
        }
        let opts = SimpleFileOptions::default().compression_method(
            if name.ends_with(".sh3f") || name.ends_with(".png") {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            },
        );
        self.zip.start_file(name, opts).map_err(|e| e.to_string())?;
        let mut budget = self.remaining.min(MAX_ENTRY_BYTES);
        let mut digest = expected.map(|_| Sha256::new());
        let mut buffer = vec![0; 128 * 1024];
        loop {
            self.progress.check_cancelled()?;
            let n = data
                .read(&mut buffer)
                .map_err(|e| format!("Cannot read {name}. {e}"))?;
            if n == 0 {
                break;
            }
            if n as u64 > budget {
                return Err(
                    "Too much model data for one bundle. Export a standalone plan instead.".into(),
                );
            }
            if let Some(hash) = &mut digest {
                hash.update(&buffer[..n]);
            }
            self.zip
                .write_all(&buffer[..n])
                .map_err(|e| format!("Could not pack {name}. {e}"))?;
            budget -= n as u64;
            self.remaining -= n as u64;
        }
        if let Some((hash, expected)) = digest.zip(expected)
            && format!("{:x}", hash.finalize()) != expected
        {
            return Err(format!(
                "The file for {name} has changed. Restore it before sharing."
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn export_bundle(
    project: &Project,
    libraries_dir: &Path,
    preview_png: Option<&[u8]>,
    dest: &Path,
) -> Result<ExportReport, String> {
    write_bundle(
        project,
        libraries_dir,
        preview_png,
        dest,
        &Progress::default(),
    )
}

/// Export the exact dependencies, or fail without replacing an earlier good bundle.
fn write_bundle(
    project: &Project,
    libraries_dir: &Path,
    preview_png: Option<&[u8]>,
    dest: &Path,
    progress: &Progress,
) -> Result<ExportReport, String> {
    let project_json = project.to_json_bytes()?;
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Could not create export folder. {e}"))?;
    let staged = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Could not stage bundle. {e}"))?;
    let mut writer = Writer {
        zip: ZipWriter::new(staged.as_file()),
        progress,
        remaining: MAX_EXPANDED_BYTES,
        count: 0,
    };
    writer.add("project.nook", project_json.as_slice())?;
    if let Some(png) = preview_png {
        writer.add("preview.png", png)?;
    }
    let bundled_scopia = catalog::bundled_scopia_ids();
    let mut embedded = BTreeSet::new();
    let mut extras = BTreeSet::new();
    let mut libraries = HashMap::<String, HashSet<String>>::new();
    for asset in project.asset_ids() {
        let id = catalog::canonical_id(asset);
        if !id.contains(':')
            || bundled_scopia.contains(id.as_ref())
            || !embedded.insert(id.to_string())
        {
            continue;
        }
        let id = id.as_ref();
        progress.check()?;
        let missing = || format!("Model {id} is missing. Restore the library before sharing.");
        if let Some(hash) = id.strip_prefix("glb:").filter(|h| valid_hash(h)) {
            let filename = find_cached_glb(libraries_dir, hash).ok_or_else(missing)?;
            writer.file(
                &format!("assets/glb/{filename}"),
                &libraries_dir.join(filename),
                hash,
            )?;
        } else if let Some(rest) = id.strip_prefix("sh3f:") {
            let (hash, index) = rest.split_once(':').ok_or_else(missing)?;
            if !valid_hash(hash) || index.parse::<u32>().is_err() {
                return Err(missing());
            }
            let entries = match libraries.entry(hash.to_owned()) {
                std::collections::hash_map::Entry::Occupied(value) => value.into_mut(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let name = format!("{hash}.sh3f");
                    let path = libraries_dir.join(&name);
                    writer.file(&format!("assets/sh3f/{name}"), &path, hash)?;
                    slot.insert(catalog::library_model_ids(&path, hash)?)
                }
            };
            if !entries.contains(id) {
                return Err(missing());
            }
        } else if let Some(s) = id.strip_prefix("scopia:") {
            extras.insert(s.parse::<u32>().map_err(|_| missing())?);
        } else if let Some((pack, piece)) = package_entry(id) {
            let key = id.split_once(':').ok_or_else(missing)?.1;
            let name = format!("packages/{}/{key}.glb", pack.key);
            writer.file(
                &format!("assets/{name}"),
                &libraries_dir.join(name),
                piece.packed_digest()?,
            )?;
        } else {
            return Err(missing());
        }
    }

    if !extras.is_empty() {
        let full_libraries = [
            libraries_dir.join("packages/scopia-1.9.3/source.sh3f"),
            libraries_dir.join(format!("{}.sh3f", crate::packages::SCOPIA_HASH)),
        ];
        let mut sources = full_libraries.to_vec();
        if let Ok(entries) = fs::read_dir(libraries_dir) {
            sources.extend(entries.flatten().map(|e| e.path()).filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|s| s.starts_with("scopia-subset-") && s.ends_with(".sh3f"))
            }));
        }
        let mut batch = 0;
        for path in sources {
            if extras.is_empty() {
                break;
            }
            if !path.is_file() {
                continue;
            }
            let source = if full_libraries.contains(&path) {
                crate::packages::read_scopia(&path)?
            } else {
                catalog::read_archive(&path)?
            };
            let wanted: Vec<_> = extras.iter().copied().collect();
            // The same batch size as the lazy package loader keeps each SH3F decodable.
            for indices in wanted.chunks(8) {
                progress.check_cancelled()?;
                let (bytes, included) = subset_sh3f(&source, indices)?;
                if included.is_empty() {
                    continue;
                }
                let decoded = catalog::decode(&bytes)?;
                if decoded.items.len() != included.len() {
                    return Err("The selected models cannot be shared. Restore the Scopia library and try again.".into());
                }
                let name = if batch == 0 {
                    "assets/scopia_extra.sh3f".into()
                } else {
                    format!("assets/scopia_extra/{batch}.sh3f")
                };
                writer.add(&name, bytes.as_slice())?;
                extras.retain(|n| !included.contains(n));
                batch += 1;
            }
        }
        if !extras.is_empty() {
            return Err(format!(
                "Missing {} Scopia models. Restore them before sharing.",
                extras.len()
            ));
        }
    }
    let embedded_count = embedded.len();
    let manifest = BundleManifest {
        version: 1,
        app_version: env!("CARGO_PKG_VERSION").into(),
        project_name: project.name.clone(),
        embedded_assets: embedded.into_iter().collect(),
        missing_assets: vec![],
    };
    writer.add(
        "manifest.json",
        serde_json::to_vec_pretty(&manifest)
            .map_err(|e| e.to_string())?
            .as_slice(),
    )?;
    writer.finish()?;
    let file = staged.as_file();
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_BUNDLE_BYTES {
        return Err("Bundle exceeds the 512 MiB limit. Export a standalone plan instead.".into());
    }
    file.sync_all()
        .map_err(|e| format!("Could not sync bundle. {e}"))?;
    progress.commit()?;
    staged
        .persist(dest)
        .map_err(|e| format!("Could not save bundle. {e}"))?;
    Ok(ExportReport { embedded_count })
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
pub fn import_bundle(bundle_path: &Path, libraries_dir: &Path) -> Result<ImportedBundle, String> {
    read_bundle(bundle_path, libraries_dir, &Progress::default())
}

/// Import a `.nookbundle` archive, installing any bundled furniture assets into `libraries_dir`.
fn read_bundle(
    bundle_path: &Path,
    libraries_dir: &Path,
    progress: &Progress,
) -> Result<ImportedBundle, String> {
    let file = File::open(bundle_path).map_err(|e| format!("Could not open bundle: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("Could not inspect bundle: {e}"))?;
    if meta.len() > MAX_BUNDLE_BYTES {
        return Err("Bundle exceeds the 512 MiB size limit.".into());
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
        let limit = remaining.min(match name {
            "project.nook" => crate::model::MAX_FILE_BYTES,
            "preview.png" => 16 * 1024 * 1024,
            "manifest.json" => 2 * 1024 * 1024,
            _ => MAX_ENTRY_BYTES,
        });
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
    let preview_png = read_entry(&mut zip, "preview.png").ok().filter(|bytes| {
        let reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
        reader
            .into_dimensions()
            .is_ok_and(|(w, h)| w > 0 && h > 0 && w <= 2048 && h <= 2048)
    });
    let manifest = if zip.index_for_name("manifest.json").is_some() {
        let manifest: BundleManifest =
            serde_json::from_slice(&read_entry(&mut zip, "manifest.json")?)
                .map_err(|e| format!("Cannot read bundle manifest. {e}"))?;
        if manifest.version != 1 {
            return Err(format!("Unsupported bundle format {}.", manifest.version));
        }
        Some(manifest)
    } else {
        None
    };
    let mut staged = StagedAssets::default();

    let mut asset_names = Vec::new();
    for name in zip.file_names() {
        let name = name.map_err(|e| format!("Invalid filename in bundle: {e}"))?;
        if name.starts_with("assets/") && !name.ends_with('/') {
            asset_names.push(name.into_owned());
        }
    }

    let mut libraries = Vec::new();
    let mut installed_assets = 0usize;

    for name in asset_names {
        progress.check()?;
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
            if !stem.starts_with(&format!("{}--", lib.id)) {
                return Err("The GLB does not match the model in this bundle.".into());
            }
            staged.add(libraries_dir, filename, &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if let Some(filename) = name.strip_prefix("assets/sh3f/") {
            if !valid_filename(filename) || !filename.ends_with(".sh3f") {
                continue;
            }
            let lib = catalog::decode(&bytes)?;
            if filename != format!("{}.sh3f", lib.id) {
                return Err("The library does not match the model in this bundle.".into());
            }
            staged.add(libraries_dir, filename, &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if name == "assets/scopia_extra.sh3f" || name.starts_with("assets/scopia_extra/") {
            let lib = catalog::decode(&bytes)?;
            if lib.items.iter().any(|i| !i.id.starts_with("scopia:")) {
                return Err("Invalid Scopia subset in this bundle.".into());
            }
            let cache_name = format!("scopia-subset-{}.sh3f", lib.id);
            staged.add(libraries_dir, &cache_name, &bytes)?;
            installed_assets += lib.items.len();
            libraries.push(lib);
        } else if let Some(rel) = name.strip_prefix("assets/packages/") {
            let Some((pack_key, filename)) = rel.split_once('/') else {
                continue;
            };
            if !valid_filename(pack_key) || !valid_filename(filename) || !filename.ends_with(".glb")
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
            if pack.archive.is_some() {
                return Err("Scopia models require a library archive.".into());
            }
            piece.verify(&bytes)?;
            let pack_dir = libraries_dir.join("packages").join(pack_key);
            staged.add(&pack_dir, filename, &bytes)?;
            staged.add(&pack_dir, &format!("{piece_key}.installed"), b"1\n")?;
            installed_assets += 1;
            libraries.push(ImportedLibrary {
                id: pack.key.clone(),
                name: pack.name.clone(),
                items: vec![piece.metadata(pack)],
                skipped: 0,
            });
        }
    }

    if let Some(manifest) = manifest {
        let received: HashSet<_> = libraries
            .iter()
            .flat_map(|l| l.items.iter().map(|i| i.id.as_str()))
            .collect();
        if let Some(missing) = manifest
            .embedded_assets
            .iter()
            .find(|id| !received.contains(catalog::canonical_id(id).as_ref()))
        {
            return Err(format!(
                "Incomplete bundle. It lists {missing} but does not contain this model."
            ));
        }
    }
    progress.commit()?;
    staged.install()?;
    Ok(ImportedBundle {
        project,
        libraries,
        preview_png,
        installed_assets,
    })
}

fn find_cached_glb(libraries_dir: &Path, hash: &str) -> Option<String> {
    let prefix = format!("{hash}--");
    let entries = fs::read_dir(libraries_dir).ok()?;
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if valid_filename(&name) && name.starts_with(&prefix) && name.ends_with(".glb") {
            return Some(name);
        }
    }
    None
}

fn package_entry(
    asset_id: &str,
) -> Option<(
    &'static crate::packages::Pack,
    &'static crate::packages::Piece,
)> {
    let pack = PACKS
        .iter()
        .find(|p| p.archive.is_none() && p.ids.contains(asset_id))?;
    let item = pack.items.iter().find(|p| p.id == asset_id)?;
    Some((pack, item))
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
        && !name.contains(':')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && !name.contains('\0')
}

/// Extract only the requested catalog indices (and their OBJ/MTL/textures/icons) from an `.sh3f`
/// archive into a compact standalone `.sh3f` byte vector.
fn subset_sh3f(source: &[u8], indices: &[u32]) -> Result<(Vec<u8>, HashSet<u32>), String> {
    let src = catalog::ArchiveAssets::new(Cursor::new(source))?;
    let props_bytes = src.read("PluginFurnitureCatalog.properties", 8 * 1024 * 1024)?;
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
    filtered.insert("cozyNookScopiaSubset".into(), "true".into());

    for &idx in indices {
        let Some(model_raw) = props.get(&format!("model#{idx}")) else {
            continue;
        };
        let Some(obj_path) = catalog::archive_path("", model_raw) else {
            continue;
        };
        let obj_bytes = src.read(&obj_path, 24 * 1024 * 1024)?;
        included.insert(idx);
        files_to_copy.insert(obj_path.clone());

        if let Some(icon_raw) = props.get(&format!("icon#{idx}"))
            && let Some(icon_path) = catalog::archive_path("", icon_raw)
            && src.contains(&icon_path)
        {
            files_to_copy.insert(icon_path);
        }

        // Follow `mtllib` references inside OBJ and texture references inside MTL.
        let obj_text = String::from_utf8_lossy(&obj_bytes);
        let mut mtl_paths = Vec::new();
        for line in obj_text.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("mtllib ")
                && let Some(p) = catalog::archive_path(&obj_path, rest)
            {
                mtl_paths.push(p);
            }
        }
        for mtl_path in mtl_paths {
            let mtl_bytes = src.read(&mtl_path, 8 * 1024 * 1024)?;
            files_to_copy.insert(mtl_path.clone());
            let mtl_text = String::from_utf8_lossy(&mtl_bytes);
            for line in mtl_text.lines() {
                let trimmed = line.trim();
                for prefix in ["map_Kd ", "map_Ka ", "map_d ", "map_Bump ", "bump "] {
                    if let Some(rest) = trimmed.strip_prefix(prefix) {
                        let candidate = rest.trim();
                        if let Some(tex) = catalog::archive_path(&mtl_path, candidate)
                            && src.contains(&tex)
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
            let data = src.read(&path, 24 * 1024 * 1024)?;
            writer.start_file(&path, opts).map_err(|e| e.to_string())?;
            writer.write_all(&data).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
    }
    if buf.position() > MAX_ENTRY_BYTES {
        return Err("The Scopia subset exceeds 128 MiB.".into());
    }
    Ok((buf.into_inner(), included))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::model::{Furniture, Point};

    #[test]
    fn blocked_destination_leaves_earlier_libraries_untouched() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        fs::write(dir.join("existing.glb"), b"original").unwrap();
        fs::create_dir(dir.join("blocked.glb")).unwrap();
        let mut batch = StagedAssets::default();
        batch.add(dir, "existing.glb", b"replacement").unwrap();
        batch.add(dir, "extra.glb", b"new").unwrap();
        let result = batch
            .add(dir, "blocked.glb", b"blocked")
            .and_then(|_| batch.install());
        assert!(result.is_err());
        assert_eq!(fs::read(dir.join("existing.glb")).unwrap(), b"original");
        assert!(!dir.join("extra.glb").exists());
    }

    #[test]
    fn installation_conflict_rolls_back_both_new_and_replaced_files() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        fs::write(dir.join("existing.glb"), b"original").unwrap();
        let mut batch = StagedAssets::default();
        batch.add(dir, "existing.glb", b"replacement").unwrap();
        batch.add(dir, "extra.glb", b"new").unwrap();
        batch.add(dir, "concurrent.glb", b"from bundle").unwrap();
        // Another installer completed after our preflight but before the final rename.
        fs::write(dir.join("concurrent.glb"), b"other installer").unwrap();
        assert!(batch.install().is_err());
        assert_eq!(fs::read(dir.join("existing.glb")).unwrap(), b"original");
        assert_eq!(
            fs::read(dir.join("concurrent.glb")).unwrap(),
            b"other installer"
        );
        assert!(!dir.join("extra.glb").exists());
    }

    #[test]
    fn background_transfer_keeps_its_snapshot_and_cancellation_preserves_the_destination() {
        let temp = tempfile::tempdir().unwrap();
        let dst = temp.path().join("day.nookbundle");
        let models = temp.path().join("models");
        let mut plan = Project::demo();
        let original = plan.clone();
        let export = Job::save(plan.clone(), None, dst.clone(), models.clone());
        plan.name = "A later edit".into();
        assert!(matches!(export.finish().unwrap(), Completed::Exported(_)));
        let old = fs::read(&dst).unwrap();
        let cancelled = Progress::default();
        cancelled.cancel();
        assert!(write_bundle(&plan, &models, None, &dst, &cancelled).is_err());
        assert_eq!(fs::read(&dst).unwrap(), old);
        assert!(read_bundle(&dst, &models, &cancelled).is_err());
        let Completed::Imported(bundle) = Job::open(dst, models).finish().unwrap() else {
            panic!()
        };
        assert_eq!(bundle.project, original);
        assert!(bundle.preview_png.is_some());
    }

    #[test]
    fn re_export_includes_scopia_pieces_received_in_separate_bundles() {
        let home = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut plan = Project::demo();
        plan.furniture.truncate(2);
        // Two separate downloads on a machine without the 70 MB source library.
        for (i, piece) in plan.furniture.iter_mut().enumerate() {
            let n = 910 + i;
            piece.asset = format!("scopia:{n}");
            let path = home.path().join(format!("scopia-subset-{n}.sh3f"));
            let mut out = ZipWriter::new(File::create(path).unwrap());
            let opts = SimpleFileOptions::default();
            out.start_file("PluginFurnitureCatalog.properties", opts)
                .unwrap();
            writeln!(out,"cozyNookScopiaSubset=true\nname#{n}=Piece\nmodel#{n}=/piece.obj\nwidth#{n}=90\nheight#{n}=80\ndepth#{n}=40").unwrap();
            out.start_file("piece.obj", opts).unwrap();
            out.write_all(b"v 0 0 0\nv 1 0 0\nv 1 1 1\nf 1 2 3\n")
                .unwrap();
            out.finish().unwrap();
        }
        let path = home.path().join("house.nookbundle");
        let report = export_bundle(&plan, home.path(), None, &path).unwrap();
        assert_eq!(report.embedded_count, 2);
        let received = import_bundle(&path, other.path()).unwrap();
        assert_eq!(received.installed_assets, 2);
        let cached = Catalog::read_cached(other.path()).unwrap();
        for f in &plan.furniture {
            assert!(
                cached
                    .iter()
                    .flat_map(|l| &l.items)
                    .any(|i| i.id == f.asset)
            );
        }
    }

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
    fn streamed_entries_obey_the_combined_size_and_file_count_budget() {
        let file = tempfile::tempfile().unwrap();
        let progress = Progress::default();
        let mut writer = Writer {
            zip: ZipWriter::new(&file),
            progress: &progress,
            remaining: 12,
            count: 0,
        };
        writer.add("one", &b"1234567"[..]).unwrap();
        assert!(writer.add("two", &b"123456"[..]).is_err());
        writer.count = MAX_ENTRY_COUNT;
        assert!(writer.add("three", &b"1"[..]).is_err());
    }

    #[test]
    fn a_valid_library_without_the_requested_index_cannot_replace_a_good_bundle() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("share.nookbundle");
        fs::write(&file, b"preserved").unwrap();
        let bytes = include_bytes!("../assets/scopia/interiors.sh3f");
        let hash = format!("{:x}", Sha256::digest(bytes));
        fs::write(home.path().join(format!("{hash}.sh3f")), bytes).unwrap();
        let mut plan = Project::demo();
        plan.furniture[0].asset = format!("sh3f:{hash}:987654");
        assert!(export_bundle(&plan, home.path(), None, &file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"preserved");
    }

    #[test]
    fn sharing_requires_an_intact_local_model_and_preserves_a_good_export() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("share.nookbundle");
        fs::write(&file, b"previous plan").unwrap();
        let mut plan = Project::demo();
        let hash = format!("{:x}", Sha256::digest(minimal_glb()));
        plan.furniture[0].asset = format!("glb:{hash}");
        assert!(export_bundle(&plan, home.path(), None, &file).is_err());
        let path = home.path().join(format!("{hash}--Chair.glb"));
        fs::write(&path, b"broken").unwrap();
        assert!(export_bundle(&plan, home.path(), None, &file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"previous plan");
        fs::write(path, minimal_glb()).unwrap();
        export_bundle(&plan, home.path(), None, &file).unwrap();
    }

    #[test]
    fn incomplete_bundle_does_not_install_earlier_models_or_replace_package_data() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("share.nookbundle");
        let chair = minimal_glb();
        let hash = format!("{:x}", Sha256::digest(&chair));
        let cache = home.path().join("libraries");
        let first = format!("{hash}--Chair.glb");
        let pack = PACKS.iter().find(|p| p.archive.is_none()).unwrap();
        let second = format!(
            "packages/{}/{}.glb",
            pack.key,
            pack.items[0].id.split_once(':').unwrap().1
        );
        let installed = cache.join(&second);
        fs::create_dir_all(installed.parent().unwrap()).unwrap();
        fs::write(&installed, b"installed model").unwrap();
        let mut plan = Project::demo();
        plan.furniture[0].asset = format!("glb:{hash}");
        plan.furniture[1].asset = pack.items[0].id.clone();
        let mut out = ZipWriter::new(File::create(&file).unwrap());
        for (name, data) in [
            ("project.nook".into(), plan.to_json_bytes().unwrap()),
            (format!("assets/glb/{first}"), chair.clone()),
            (format!("assets/{second}"), chair),
        ] {
            out.start_file(name, SimpleFileOptions::default()).unwrap();
            out.write_all(&data).unwrap();
        }
        out.finish().unwrap();
        assert!(import_bundle(&file, &cache).is_err());
        assert!(!cache.join(first).exists());
        assert_eq!(fs::read(&installed).unwrap(), b"installed model");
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
        let id = project.next_id();
        project.furniture.push(Furniture {
            stairs: None,
            finishes: Default::default(),
            id,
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
        let preview = crate::storage::render_plan_thumbnail(&project);
        let report = export_bundle(&project, &libs_a, Some(&preview), &bundle_path).unwrap();
        assert_eq!(report.embedded_count, 1);

        let libs_b = machine_b.path().join("libraries");
        let restored = import_bundle(&bundle_path, &libs_b).unwrap();
        assert_eq!(restored.project, project);
        assert_eq!(restored.installed_assets, 1);
        assert_eq!(restored.preview_png.as_deref(), Some(preview.as_slice()));

        // Fresh restart on machine B restores the bundled asset offline automatically.
        let cached = Catalog::read_cached(&libs_b).unwrap();
        assert!(
            cached
                .iter()
                .flat_map(|l| &l.items)
                .any(|i| i.id == custom_id)
        );
    }
}
