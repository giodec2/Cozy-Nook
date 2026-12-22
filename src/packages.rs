//! The registry contains previews and physical dimensions. Downloads and geometry stay off the UI thread.
use crate::catalog::{self, CatalogItem, ImportedLibrary};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use zip::ZipArchive;

pub const SCOPIA_HASH: &str = "7a977ac46177f6b89b5026f5abcd49fb374a7558b292431b27b8d2fd63972472";
const MAX_FILE: u64 = 128 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize)]
pub struct Source {
    pub url: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Deserialize)]
pub struct Piece {
    pub id: String,
    pub name: String,
    pub room: String,
    pub category: String,
    pub size: [f64; 3],
    pub creator: Option<String>,
    packed_sha256: Option<String>,
    #[serde(default)]
    pub files: Vec<Source>,
}
#[derive(Deserialize)]
pub struct Pack {
    pub key: String,
    pub name: String,
    pub description: String,
    pub license: String,
    pub credit: String,
    pub website: String,
    pub license_url: String,
    pub cover: String,
    pub archive: Option<Source>,
    pub items: Vec<Piece>,
    #[serde(skip)]
    pub ids: HashSet<String>,
}
pub static PACKS: LazyLock<Vec<Pack>> = LazyLock::new(|| {
    let mut packs: Vec<Pack> =
        serde_json::from_slice(include_bytes!("../assets/packages/index.json"))
            .expect("pack registry");
    for p in &mut packs {
        p.ids = p.items.iter().map(|i| i.id.clone()).collect();
    }
    packs
});
static THUMBS: LazyLock<HashMap<String, Vec<u8>>> = LazyLock::new(|| {
    let mut zip = ZipArchive::new(Cursor::new(
        include_bytes!("../assets/packages/thumbnails.zip").as_slice(),
    ))
    .expect("pack thumbnails");
    let mut thumbs = HashMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("thumbnail");
        let id = f
            .name()
            .expect("bundled thumbnail name")
            .trim_end_matches(".jpg")
            .replace('/', ":");
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).expect("thumbnail bytes");
        thumbs.insert(id, bytes);
    }
    thumbs
});

pub fn apply_catalogue_labels(item: &mut CatalogItem) {
    if let Some(piece) = PACKS
        .iter()
        .find(|p| p.ids.contains(&item.id))
        .and_then(|p| p.items.iter().find(|p| p.id == item.id))
    {
        item.room.clone_from(&piece.room);
        item.category.clone_from(&piece.category);
    }
}
pub fn preview(id: &str) -> Option<&'static [u8]> {
    THUMBS.get(id).map(Vec::as_slice)
}
pub fn directory() -> Result<PathBuf> {
    directories::ProjectDirs::from("", "", "cozy-nook")
        .map(|d| d.data_local_dir().join("libraries/packages"))
        .ok_or_else(|| "Could not locate local furniture storage.".into())
}
impl Piece {
    fn key(&self) -> &str {
        self.id
            .split_once(':')
            .expect("validated pack identifier")
            .1
    }
    fn glb(&self, dir: &Path) -> PathBuf {
        dir.join(format!("{}.glb", self.key()))
    }
    // Once the individual source files are assembled their original hashes
    // no longer cover the GLB that a collaborator actually receives.
    pub fn packed_digest(&self) -> Result<&str> {
        self.packed_sha256
            .as_deref()
            .or_else(|| {
                self.files
                    .first()
                    .filter(|f| f.path.ends_with(".glb"))
                    .map(|f| f.sha256.as_str())
            })
            .ok_or_else(|| format!("No assembled model digest for {}.", self.name))
    }

    pub fn verify(&self, bytes: &[u8]) -> Result<()> {
        if format!("{:x}", Sha256::digest(bytes)) != self.packed_digest()? {
            return Err(format!(
                "The file for {} does not match the catalogue. Restore the model and retry.",
                self.name
            ));
        }
        Ok(())
    }

    pub(crate) fn metadata(&self, pack: &Pack) -> CatalogItem {
        let [width, depth, height] = self.size;
        CatalogItem {
            id: self.id.clone(),
            name: self.name.clone(),
            room: self.room.clone(),
            category: self.category.clone(),
            width,
            depth,
            height,
            color: [255; 3],
            creator: self.creator.as_ref().unwrap_or(&pack.credit).clone(),
            license: pack.license.clone(),
            preview: preview(&self.id).map(<[u8]>::to_vec),
            model: Vec::new(),
            light_sources: Vec::new(),
        }
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}
impl Pack {
    pub fn bytes(&self) -> u64 {
        self.archive
            .as_ref()
            .map_or_else(|| self.items.iter().map(Piece::bytes).sum(), |s| s.bytes)
    }
    fn library(&self, items: Vec<CatalogItem>) -> ImportedLibrary {
        ImportedLibrary {
            id: self.key.clone(),
            name: self.name.clone(),
            items,
            skipped: 0,
        }
    }
    pub fn selected(&self, one: Option<usize>) -> &[Piece] {
        one.map_or(&self.items, |i| &self.items[i..=i])
    }
}
pub fn restore(root: &Path) -> Vec<ImportedLibrary> {
    if !root.is_dir() {
        return Vec::new();
    }
    PACKS
        .iter()
        .filter_map(|pack| {
            let dir = root.join(&pack.key);
            let entries = fs::read_dir(&dir).ok()?;
            let names: HashSet<_> = entries.flatten().map(|e| e.file_name()).collect();
            let has = |s: &str| names.contains(std::ffi::OsStr::new(s));
            if pack.archive.is_some() && !has("source.sh3f") {
                return None;
            }
            let all = has("all.installed");
            // GLB collections can grow without moving existing projects or cached models.
            // Version 0.3 used a boolean marker for the original four Poly Haven pieces.
            let manifest = if pack.archive.is_none() && all {
                fs::read_to_string(dir.join("all.installed")).unwrap_or_default()
            } else {
                String::new()
            };
            let installed: HashSet<_> = manifest.lines().collect();
            let items = pack
                .items
                .iter()
                .filter(|p| {
                    let legacy = pack.key == "haven-living-room-1"
                        && manifest.trim() == "1"
                        && matches!(
                            p.key(),
                            "modern_arm_chair_01"
                                | "coffee_table_round_01"
                                | "side_table_01"
                                | "potted_plant_01"
                        );
                    ((all && pack.archive.is_some())
                        || legacy
                        || installed.contains(p.id.as_str())
                        || has(&format!("{}.installed", p.key())))
                        && (pack.archive.is_some() || has(&format!("{}.glb", p.key())))
                })
                .map(|p| p.metadata(pack))
                .collect();
            Some(pack.library(items))
        })
        .collect()
}

#[derive(Default)]
pub struct Transfer {
    pub received: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}
impl Transfer {
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err("Download cancelled.".into())
        } else {
            Ok(())
        }
    }
}

fn atomic_file(dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let save = || -> io::Result<()> {
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        f.write_all(bytes)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        Ok(())
    };
    save().map_err(|e| format!("Could not save library data: {e}"))
}

fn transfer_bytes(
    reader: impl Read,
    mut out: impl Write,
    size: u64,
    digest: &str,
    progress: &Transfer,
    network: bool,
) -> Result<()> {
    let mut input = reader.take(size + 1);
    let mut hash = Sha256::new();
    let mut received = 0u64;
    let mut buffer = [0; 64 * 1024];
    loop {
        progress.check()?;
        let n = input
            .read(&mut buffer)
            .map_err(|e| format!("Transfer interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buffer[..n])
            .map_err(|e| format!("Could not store library data: {e}"))?;
        hash.update(&buffer[..n]);
        received += n as u64;
        if network {
            progress.received.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    if received != size || format!("{:x}", hash.finalize()) != digest {
        return Err("Size or checksum mismatch. Retry the download.".into());
    }
    Ok(())
}

fn download(
    agent: &ureq::Agent,
    source: &Source,
    out: impl Write,
    progress: &Transfer,
) -> Result<()> {
    progress.check()?;
    if source.bytes > MAX_FILE {
        return Err("Package file exceeds the download limit.".into());
    }
    let mut response = agent
        .get(&source.url)
        .call()
        .map_err(|e| format!("Could not download {}: {e}", source.path))?;
    transfer_bytes(
        response.body_mut().as_reader(),
        out,
        source.bytes,
        &source.sha256,
        progress,
        true,
    )
}

const SCOPIA_BYTES: u64 = 74_496_690;

/// Verify the same bytes we decode, once per background load or export.
pub(crate) fn read_scopia(path: &Path) -> Result<Vec<u8>> {
    let data = read_limited(path, SCOPIA_BYTES)?;
    if data.len() as u64 != SCOPIA_BYTES || format!("{:x}", Sha256::digest(&data)) != SCOPIA_HASH {
        return Err("Scopia library checksum mismatch. Restore the package and try again.".into());
    }
    Ok(data)
}

fn install_archive(
    dir: &Path,
    source: &Source,
    agent: &ureq::Agent,
    progress: &Transfer,
) -> Result<()> {
    let path = dir.join("source.sh3f");
    if let Ok(existing) = File::open(&path)
        && transfer_bytes(
            existing,
            io::sink(),
            SCOPIA_BYTES,
            SCOPIA_HASH,
            progress,
            false,
        )
        .is_ok()
    {
        return Ok(());
    }
    progress.check()?;
    progress.total.store(source.bytes, Ordering::Relaxed);
    let mut outer = tempfile::tempfile_in(dir).map_err(|e| e.to_string())?;
    download(agent, source, &mut outer, progress)?;
    outer.rewind().map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(outer).map_err(|e| e.to_string())?;
    let archive = zip.by_name(&source.path).map_err(|e| e.to_string())?;
    let mut staged = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    transfer_bytes(
        archive,
        &mut staged,
        SCOPIA_BYTES,
        SCOPIA_HASH,
        progress,
        false,
    )?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > limit {
        return Err("Cached package file is too large.".into());
    }
    Ok(data)
}

// Distributors may supply one self-contained GLB or a glTF with pinned sidecar files.
// Assemble sidecars in memory. Paths from a model are lookup keys, never filesystem paths.
fn assemble(mut files: HashMap<&str, Vec<u8>>, entry: &str) -> Result<Vec<u8>> {
    let bytes = files.remove(entry).ok_or("Missing model file.")?;
    if entry.ends_with(".glb") {
        return Ok(bytes);
    }
    let mut doc: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let buffers = doc["buffers"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or("Expected one geometry buffer.")?;
    let mut bin = files
        .remove(buffers[0]["uri"].as_str().ok_or("Missing geometry URI.")?)
        .ok_or("Missing geometry buffer.")?;
    let mut views = Vec::new();
    let first = doc["bufferViews"]
        .as_array()
        .ok_or("Missing buffer views.")?
        .len();
    if let Some(images) = doc
        .get_mut("images")
        .and_then(serde_json::Value::as_array_mut)
    {
        for image in images {
            let uri = image["uri"].as_str().ok_or("Missing texture URI.")?;
            let data = files.get(uri).ok_or("Missing texture.")?;
            let mime = if data.starts_with(b"\x89PNG") {
                "image/png"
            } else if data.starts_with(&[255, 216]) {
                "image/jpeg"
            } else {
                return Err("Unsupported texture encoding.".into());
            };
            bin.resize(bin.len().next_multiple_of(4), 0);
            views.push(
                serde_json::json!({"buffer":0,"byteOffset":bin.len(),"byteLength":data.len()}),
            );
            bin.extend_from_slice(data);
            image.as_object_mut().unwrap().remove("uri");
            image["bufferView"] = (first + views.len() - 1).into();
            image["mimeType"] = mime.into();
        }
    }
    doc["bufferViews"].as_array_mut().unwrap().extend(views);
    doc["buffers"] = serde_json::json!([{"byteLength":bin.len()}]);
    let mut json = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
    json.resize(json.len().next_multiple_of(4), b' ');
    bin.resize(bin.len().next_multiple_of(4), 0);
    let len = 28 + json.len() + bin.len();
    if len as u64 > MAX_FILE {
        return Err("The assembled model exceeds the size limit.".into());
    }
    let mut out = Vec::with_capacity(len);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((len as u32).to_le_bytes());
    for (tag, chunk) in [(b"JSON", json), (b"BIN\0", bin)] {
        out.extend((chunk.len() as u32).to_le_bytes());
        out.extend(tag);
        out.extend(chunk);
    }
    Ok(out)
}

pub fn install(
    root: &Path,
    pack: &Pack,
    one: Option<usize>,
    transfer: &Transfer,
) -> Result<ImportedLibrary> {
    let dir = root.join(&pack.key);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(180)))
        .user_agent(concat!("Cozy-Nook/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let pieces = pack.selected(one);
    if let Some(source) = &pack.archive {
        install_archive(&dir, source, &agent, transfer)?;
    } else {
        let mut needed = Vec::new();
        for piece in pieces {
            transfer.check()?;
            if !read_limited(&piece.glb(&dir), MAX_FILE).is_ok_and(|b| piece.verify(&b).is_ok()) {
                needed.push(piece);
            }
        }
        transfer
            .total
            .store(needed.iter().map(|p| p.bytes()).sum(), Ordering::Relaxed);
        for piece in needed {
            if piece.bytes() > MAX_FILE {
                return Err("Model is too large.".into());
            }
            let mut files = HashMap::new();
            for f in &piece.files {
                let mut bytes = Vec::with_capacity(f.bytes as usize);
                download(&agent, f, &mut bytes, transfer)?;
                files.insert(f.path.as_str(), bytes);
            }
            let bytes = assemble(
                files,
                &piece
                    .files
                    .first()
                    .ok_or("No model file in this pack.")?
                    .path,
            )?;
            piece.verify(&bytes)?;
            crate::glb::decode(&bytes, &piece.name)?;
            transfer.check()?;
            atomic_file(&dir, &piece.glb(&dir), &bytes)?;
        }
    }
    transfer.check()?;
    let flag = one.map_or("all", |i| pack.items[i].key());
    let marker = if one.is_none() && pack.archive.is_none() {
        pieces
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        "1\n".into()
    };
    atomic_file(
        &dir,
        &dir.join(format!("{flag}.installed")),
        marker.as_bytes(),
    )?;
    Ok(pack.library(pieces.iter().map(|p| p.metadata(pack)).collect()))
}

pub fn load_models(
    root: &Path,
    ids: &HashSet<String>,
) -> Vec<(String, Result<Vec<catalog::ModelPart>>)> {
    let mut result = Vec::new();
    for pack in PACKS.iter() {
        let dir = root.join(&pack.key);
        let wanted: Vec<_> = pack.items.iter().filter(|p| ids.contains(&p.id)).collect();
        if wanted.is_empty() {
            continue;
        }
        if pack.archive.is_some() {
            let archive = match read_scopia(&dir.join("source.sh3f")) {
                Ok(bytes) => bytes,
                Err(e) => {
                    result.extend(wanted.iter().map(|p| (p.id.clone(), Err(e.clone()))));
                    continue;
                }
            };
            // Each batch has its own decoder budget. A single corrupt entry does not hide its peers.
            for batch in wanted.chunks(8) {
                let indexes: Vec<_> = batch.iter().filter_map(|p| p.key().parse().ok()).collect();
                match catalog::scopia_items(&archive, &indexes) {
                    Ok(lib) => {
                        let mut meshes: HashMap<_, _> =
                            lib.items.into_iter().map(|i| (i.id, i.model)).collect();
                        for p in batch {
                            result.push((
                                p.id.clone(),
                                meshes
                                    .remove(&p.id)
                                    .ok_or_else(|| format!("Could not load {}.", p.name)),
                            ));
                        }
                    }
                    Err(e) => {
                        for p in batch {
                            result.push((p.id.clone(), Err(e.clone())));
                        }
                    }
                }
            }
        } else {
            for p in wanted {
                let model = read_limited(&p.glb(&dir), MAX_FILE)
                    .and_then(|b| {
                        p.verify(&b)?;
                        crate::glb::decode(&b, &p.name)
                    })
                    .map(|mut l| l.items.remove(0).model);
                result.push((p.id.clone(), model));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    #[test]
    fn a_substituted_catalogue_cannot_supply_installed_scopia_models() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(&PACKS[0].key);
        fs::create_dir(&dir).unwrap();
        // A valid but different library with matching model numbers.
        fs::write(
            dir.join("source.sh3f"),
            include_bytes!("../assets/scopia/interiors.sh3f"),
        )
        .unwrap();
        let ids = catalog::bundled_scopia_ids();
        let results = load_models(tmp.path(), &ids);
        assert_eq!(results.len(), ids.len());
        assert!(results.iter().all(|(_, result)| result.is_err()));
    }

    #[test]
    fn registry_has_unique_placeable_entries_with_previews() {
        let catalog = Catalog::default();
        let mut ids = HashSet::new();
        for pack in PACKS.iter() {
            assert!(preview(&pack.cover).is_some());
            for p in &pack.items {
                assert!(ids.insert(p.id.clone()) && preview(&p.id).is_some());
                assert!(
                    p.key()
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                );
                assert!(
                    p.size
                        .into_iter()
                        .all(|v| v.is_finite() && v > 0. && v <= 100.)
                );
                for file in &p.files {
                    assert!(
                        file.url.starts_with("https://")
                            && file.sha256.len() == 64
                            && file.bytes > 0
                    );
                }
            }
        }
        let scopia = &PACKS[0];
        assert_eq!(scopia.items.len(), 500);
        assert_eq!(
            scopia
                .items
                .iter()
                .filter(|p| catalog.get(&p.id).is_none())
                .count(),
            470
        );
    }

    #[test]
    fn short_oversized_and_changed_transfers_fail_verification() {
        let data = b"model";
        let checksum = format!("{:x}", Sha256::digest(data));
        let p = Transfer::default();
        for wrong in [&b"mode"[..], &b"model!"[..], &b"other"[..]] {
            assert!(transfer_bytes(wrong, io::sink(), 5, &checksum, &p, false).is_err());
        }
        let mut out = Vec::new();
        transfer_bytes(&data[..], &mut out, 5, &checksum, &p, true).unwrap();
        assert_eq!(out, data);
        assert_eq!(p.received.load(Ordering::Relaxed), 5);
    }
    #[test]
    fn cancellation_and_missing_data_do_not_register_an_install() {
        let tmp = tempfile::tempdir().unwrap();
        let transfer = Transfer::default();
        transfer.cancel.store(true, Ordering::Relaxed);
        assert!(install(tmp.path(), &PACKS[1], Some(0), &transfer).is_err());
        assert!(restore(tmp.path()).iter().all(|lib| lib.items.is_empty()));
        let dir = tmp.path().join(&PACKS[1].key);
        File::create(dir.join("all.installed")).unwrap();
        assert!(restore(tmp.path()).iter().all(|lib| lib.items.is_empty()));
    }

    #[test]
    fn original_haven_install_restores_only_committed_pieces_after_expansion() {
        let root = tempfile::tempdir().unwrap();
        let pack = &PACKS[1];
        let dir = root.path().join(&pack.key);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("all.installed"), "1\n").unwrap();
        for p in pack.items.iter().take(6) {
            File::create(p.glb(&dir)).unwrap();
        }
        File::create(dir.join(format!("{}.installed", pack.items[5].key()))).unwrap();
        let cached = restore(root.path());
        assert_eq!(cached[0].items.len(), 5);
        assert!(cached[0].items.iter().all(|i| i.id != pack.items[4].id));
    }

    #[test]
    fn gltf_assembly_preserves_geometry_and_requires_declared_sidecars() {
        let doc=br#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"buffers":[{"uri":"chair.bin","byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],"accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,1]}]}"#;
        let mut parts = HashMap::from([("chair.gltf", doc.to_vec())]);
        assert!(assemble(parts.clone(), "chair.gltf").is_err());
        let points = [0f32, 0., 0., 1., 0., 0., 0., 1., 1.];
        parts.insert(
            "chair.bin",
            points.into_iter().flat_map(f32::to_le_bytes).collect(),
        );
        let bytes = assemble(parts, "chair.gltf").unwrap();
        let model = crate::glb::decode(&bytes, "Chair").unwrap();
        assert_eq!(model.items[0].model[0].positions.len(), 3);
    }

    #[test]
    fn shared_atlas_primitives_are_one_slot_but_separate_frame_material_is_editable() {
        let photo = crate::finishes::map_bytes("smooth_paint", "colour");
        let points = [0f32, 0., 0., 1., 0., 0., 0., 1., 1.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        let mut doc = serde_json::json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"material":0},{"attributes":{"POSITION":0},"material":1}]}],
            "buffers":[{"uri":"chair.bin","byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,1]}],
            "images":[{"uri":"atlas.jpg"}],"textures":[{"source":0}],"materials":[
              {"name":"Seat","pbrMetallicRoughness":{"baseColorTexture":{"index":0}}},
              {"name":"Back","pbrMetallicRoughness":{"baseColorTexture":{"index":0}}},{"name":"Frame"}]});
        let read = |d: &serde_json::Value, name: &str| {
            let bytes = assemble(
                HashMap::from([
                    ("model.gltf", serde_json::to_vec(d).unwrap()),
                    ("chair.bin", points.clone()),
                    ("atlas.jpg", photo.clone()),
                ]),
                "model.gltf",
            )
            .unwrap();
            let entry = crate::glb::decode(&bytes, name).unwrap().items.remove(0);
            crate::finishes::furniture_slots(&entry)
        };
        assert!(read(&doc, "Reading chair").is_empty());
        assert_eq!(read(&doc, "Coffee table").len(), 1);
        doc["meshes"][0]["primitives"][1]["material"] = 2.into();
        let slots = read(&doc, "Reading chair");
        assert_eq!(slots.len(), 2);
        assert_ne!(slots[0].key, slots[1].key);
    }

    #[test]
    #[ignore = "Checks live upstream files and every downloadable mesh"]
    fn live_package_install_and_offline_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("packages");
        let mut catalog = Catalog::default();
        for pack in PACKS.iter() {
            let one = pack
                .items
                .iter()
                .position(|p| catalog.get(&p.id).is_none())
                .unwrap();
            let t = Transfer::default();
            let first = install(&root, pack, Some(one), &t).unwrap();
            assert!(t.received.load(Ordering::Relaxed) > 0);
            assert_eq!(catalog.install(first), 1);
            let restored = Catalog::read_cached(tmp.path()).unwrap();
            assert!(
                restored
                    .iter()
                    .any(|l| l.items.iter().any(|i| i.id == pack.items[one].id))
            );
            let t = Transfer::default();
            let all = install(&root, pack, None, &t).unwrap();
            let expected = pack
                .items
                .iter()
                .filter(|p| catalog.get(&p.id).is_none())
                .count();
            assert_eq!(catalog.install(all), expected);
            if pack.archive.is_some() {
                assert_eq!(t.received.load(Ordering::Relaxed), 0);
            }
            let cached = Transfer::default();
            install(&root, pack, None, &cached).unwrap();
            assert_eq!(cached.received.load(Ordering::Relaxed), 0);
            for batch in pack.items.chunks(8) {
                let ids = batch.iter().map(|p| p.id.clone()).collect();
                for (id, m) in load_models(&root, &ids) {
                    assert!(!m.unwrap_or_else(|e| panic!("{id}: {e}")).is_empty());
                }
            }
        }
        let mut reopened = Catalog::default();
        for lib in Catalog::read_cached(tmp.path()).unwrap() {
            reopened.install(lib);
        }
        let mut expected: HashSet<_> = Catalog::default().items.into_iter().map(|p| p.id).collect();
        for pack in PACKS.iter() {
            expected.extend(pack.ids.iter().cloned());
        }
        assert_eq!(reopened.items.len(), expected.len());
        assert_eq!(reopened.get("scopia:1").unwrap().model.len(), 0);

        // A receiving machine without either package can reopen and re-share a
        // multi-floor house containing a hosted window and a downloaded chair.
        let mut plan = crate::model::Project::default();
        plan.add_room(
            crate::model::Point::new(-3., -3.),
            crate::model::Point::new(3., 3.),
        );
        let window = reopened.get("scopia:224").unwrap();
        let host = &plan.walls[0];
        let opening = crate::model::Opening::propose(
            &plan,
            host.point_at(host.length() / 2.),
            crate::model::OpeningKind::Window,
            Some(window),
            0.01,
        )
        .unwrap();
        plan.openings.push(opening);
        plan.add_level(crate::model::NewLevel::Shell).unwrap();
        let chair = reopened.get("haven:modern_arm_chair_01").unwrap();
        let piece = crate::plan::piece(chair, plan.next_id(), crate::model::Point::default(), 0.);
        plan.furniture.push(piece);
        let mut source = tmp.path().to_path_buf();
        for _ in 0..2 {
            let path = tmp.path().join("all-floors.nookbundle");
            let report = crate::bundle::export_bundle(&plan, &source, None, &path).unwrap();
            assert_eq!(report.embedded_count, 2);
            source = source.join("receiver");
            let opened = crate::bundle::import_bundle(&path, &source).unwrap();
            assert_eq!(opened.project, plan);
            let mut catalog = Catalog::default();
            for library in Catalog::read_cached(&source).unwrap() {
                catalog.install(library);
            }
            assert!(!catalog.get(&window.id).unwrap().model.is_empty());
            assert!(catalog.get(&chair.id).is_some());
            let mut models =
                load_models(&source.join("packages"), &HashSet::from([chair.id.clone()]));
            assert!(!models.pop().unwrap().1.unwrap().is_empty());
        }
    }
}
