use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, Cursor, Read, Seek, Write},
    path::Path,
    sync::Arc,
};

use bevy::{math::Vec3, prelude::Resource};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

const ARCHIVE_LIMIT: u64 = 128 * 1024 * 1024;
const EXPANDED_LIMIT: u64 = 512 * 1024 * 1024;
const IMAGE_LIMIT: u64 = 16 * 1024 * 1024;
const CATALOG_FILE: &str = "PluginFurnitureCatalog.properties";

#[derive(Resource)]
pub struct Catalog {
    pub items: Vec<CatalogItem>,
    by_id: HashMap<String, usize>,
    pub generation: u64,
}

pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub room: String,
    pub category: String,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub color: [u8; 3],
    pub creator: String,
    pub license: String,
    pub preview: Option<Vec<u8>>,
    pub model: Vec<ModelPart>,
    pub light_sources: Vec<crate::lighting::LightSource>,
}

pub struct ModelPart {
    pub slot: String,
    pub slot_name: String,
    // All parts share a centered unit footprint and a floor at y = 0.
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub color: [f32; 4],
    pub texture: Option<Arc<[u8]>>,
    pub metallic: f32,
    pub roughness: f32,
    pub metal_rough: Option<Arc<[u8]>>,
}

pub struct ImportedLibrary {
    pub id: String,
    pub name: String,
    pub items: Vec<CatalogItem>,
    pub skipped: usize,
}

impl Default for Catalog {
    fn default() -> Self {
        macro_rules! thumbnail {
            ($id:literal) => {
                (
                    $id,
                    include_bytes!(concat!("../assets/catalog/", $id, ".png")).as_slice(),
                )
            };
        }
        let legacy = [
            (
                thumbnail!("sofa"),
                "Moss Sofa",
                "Living room",
                "Sofas",
                [2.24, 0.96, 0.83],
                [107, 120, 95],
            ),
            (
                thumbnail!("armchair"),
                "Cove Armchair",
                "Living room",
                "Armchairs",
                [0.84, 0.83, 0.78],
                [173, 125, 86],
            ),
            (
                thumbnail!("coffee-table"),
                "Pebble Coffee Table",
                "Living room",
                "Coffee tables",
                [1.10, 0.57, 0.39],
                [151, 104, 75],
            ),
            (
                thumbnail!("bed"),
                "Linen Bed",
                "Bedroom",
                "Beds",
                [1.67, 2.15, 1.00],
                [206, 191, 169],
            ),
            (
                thumbnail!("plant"),
                "Rubber Plant",
                "Living room",
                "Plants",
                [0.46, 0.46, 1.06],
                [76, 106, 77],
            ),
            (
                thumbnail!("dining-table"),
                "Trestle Dining Table",
                "Dining room",
                "Tables",
                [1.68, 0.84, 0.75],
                [154, 111, 77],
            ),
            (
                thumbnail!("chair"),
                "Reed Dining Chair",
                "Dining room",
                "Chairs",
                [0.47, 0.52, 0.83],
                [184, 145, 98],
            ),
            (
                thumbnail!("bookcase"),
                "Alder Bookcase",
                "Office",
                "Shelves & storage",
                [0.88, 0.33, 1.76],
                [161, 122, 91],
            ),
            (
                thumbnail!("wardrobe"),
                "Fawn Wardrobe",
                "Bedroom",
                "Shelves & storage",
                [1.27, 0.57, 2.06],
                [166, 137, 108],
            ),
            (
                thumbnail!("desk"),
                "Porter Desk",
                "Office",
                "Desks",
                [1.22, 0.63, 0.76],
                [169, 127, 92],
            ),
            (
                thumbnail!("floor-lamp"),
                "Arc Floor Lamp",
                "Living room",
                "Lamps",
                [0.40, 0.47, 1.63],
                [188, 149, 91],
            ),
            (
                thumbnail!("rug"),
                "Weave Rug",
                "Living room",
                "Rugs & textiles",
                [2.40, 1.68, 0.018],
                [213, 196, 169],
            ),
        ]
        .into_iter()
        .map(
            |((id, preview), name, room, category, [width, depth, height], color)| CatalogItem {
                id: id.into(),
                name: name.into(),
                room: room.into(),
                category: category.into(),
                width,
                depth,
                height,
                color,
                creator: "Cozy Nook".into(),
                license: "AGPL-3.0-or-later".into(),
                preview: Some(preview.to_vec()),
                model: Vec::new(),
                light_sources: if id == "floor-lamp" {
                    vec![crate::lighting::LightSource {
                        local: [0.0, 0.86, 0.0],
                        diameter: 0.08,
                    }]
                } else {
                    Vec::new()
                },
            },
        );
        let mut items = decode(include_bytes!("../assets/scopia/interiors.sh3f"))
            .expect("bundled Scopia catalog must decode")
            .items;
        for item in &mut items {
            let index = item.id.rsplit(':').next().expect("catalog index");
            item.id = format!("scopia:{index}");
            crate::packages::apply_catalogue_labels(item);
        }
        items.extend(legacy);
        for (id, name, size) in [
            (
                crate::building::STAIRS,
                "Straight stairs",
                [1.05, 3.8, 2.85],
            ),
            (crate::building::VOID, "Floor opening", [1.1, 2.4, 0.015]),
        ] {
            items.push(CatalogItem {
                id: id.into(),
                name: name.into(),
                room: "Structure".into(),
                category: "Stairs & openings".into(),
                width: size[0],
                depth: size[1],
                height: size[2],
                color: [165, 119, 78],
                creator: "Cozy Nook".into(),
                license: "AGPL-3.0-or-later".into(),
                preview: None,
                model: vec![],
                light_sources: vec![],
            });
        }
        Self::from_items(items)
    }
}

pub(crate) fn bundled_scopia_ids() -> HashSet<String> {
    static IDS: std::sync::LazyLock<HashSet<String>> = std::sync::LazyLock::new(|| {
        let mut zip = ZipArchive::new(Cursor::new(
            include_bytes!("../assets/scopia/interiors.sh3f").as_slice(),
        ))
        .expect("bundled scopia archive");
        let mut props = Vec::new();
        zip.by_name(CATALOG_FILE)
            .expect("bundled catalog")
            .read_to_end(&mut props)
            .expect("bundled catalog bytes");
        java_properties::read(Cursor::new(props))
            .expect("bundled catalog properties")
            .keys()
            .filter_map(|k| k.strip_prefix("name#")?.parse::<u32>().ok())
            .map(|n| format!("scopia:{n}"))
            .collect()
    });
    IDS.clone()
}

pub fn canonical_id(id: &str) -> std::borrow::Cow<'_, str> {
    id.strip_prefix("sh3f:")
        .and_then(|s| s.strip_prefix(crate::packages::SCOPIA_HASH))
        .and_then(|s| s.strip_prefix(':'))
        .map_or_else(|| id.into(), |n| format!("scopia:{n}").into())
}

impl Catalog {
    pub fn example(&self) -> crate::model::Project {
        let mut plan = crate::model::Project::demo();
        for piece in &mut plan.furniture {
            let index = match piece.asset.as_str() {
                "rug" => 207,
                "sofa" => 76,
                "coffee-table" => 177,
                "armchair" => 69,
                "floor-lamp" => 87,
                "plant" => 157,
                "bed" => 4,
                _ => continue,
            };
            let model = self
                .get(&format!("scopia:{index}"))
                .expect("sample furniture");
            piece.asset.clone_from(&model.id);
            piece.name.clone_from(&model.name);
            if index != 207 {
                piece.width = model.width;
                piece.depth = model.depth;
                piece.height = model.height;
            }
            piece.color = model.color;
        }
        let floor = plan.floor;
        for room in plan.faces() {
            let anchor = room.interior();
            plan.room_styles.push(crate::model::RoomStyle {
                finishes: Default::default(),
                anchor,
                name: if anchor.x < 1. {
                    "Living room".into()
                } else {
                    "Bedroom".into()
                },
                floor,
                ceiling: crate::model::default_ceiling_color(),
            });
        }
        plan
    }

    pub fn from_items(items: Vec<CatalogItem>) -> Self {
        let by_id = items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        Self {
            items,
            by_id,
            generation: 0,
        }
    }

    pub fn get(&self, id: &str) -> Option<&CatalogItem> {
        let index = self.by_id.get(canonical_id(id).as_ref())?;
        self.items.get(*index)
    }

    pub fn set_geometry(&mut self, id: &str, geometry: Vec<ModelPart>) -> bool {
        let Some(&index) = self.by_id.get(canonical_id(id).as_ref()) else {
            return false;
        };
        let loading = !geometry.is_empty();
        self.items[index].model = geometry;
        if loading {
            self.generation += 1;
        }
        true
    }

    pub fn install(&mut self, library: ImportedLibrary) -> usize {
        let before = self.items.len();
        for item in library.items {
            if let Some(&i) = self.by_id.get(&item.id) {
                if self.items[i].model.is_empty() && !item.model.is_empty() {
                    self.set_geometry(&item.id, item.model);
                }
            } else {
                self.by_id.insert(item.id.clone(), self.items.len());
                self.items.push(item);
            }
        }
        let count = self.items.len() - before;
        if count > 0 {
            self.generation += 1;
        }
        count
    }

    pub fn import(source: &Path, cache_dir: &Path) -> Result<ImportedLibrary, String> {
        let bytes = read_archive(source)?;
        let is_glb = source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"));
        let name = source
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("Furniture");
        let library = if is_glb {
            crate::glb::decode(&bytes, name)?
        } else {
            decode(&bytes)?
        };
        fs::create_dir_all(cache_dir)
            .map_err(|error| format!("Could not create the furniture library folder: {error}"))?;
        let filename = if is_glb {
            let name: String = name
                .chars()
                .take(40)
                .map(|c| {
                    if c.is_alphanumeric() || c == ' ' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{}--{name}.glb", library.id)
        } else {
            format!("{}.sh3f", library.id)
        };
        let cache_file = cache_dir.join(filename);
        let mut staged = tempfile::NamedTempFile::new_in(cache_dir)
            .map_err(|error| format!("Could not stage the furniture library: {error}"))?;
        staged
            .write_all(&bytes)
            .and_then(|_| staged.as_file().sync_all())
            .map_err(|error| format!("Could not write the furniture library: {error}"))?;
        staged
            .persist(&cache_file)
            .map_err(|error| format!("Could not install the furniture library: {error}"))?;
        Ok(library)
    }

    pub fn read_cached(cache_dir: &Path) -> Result<Vec<ImportedLibrary>, String> {
        let entries = match fs::read_dir(cache_dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(format!(
                    "Could not open the furniture library folder: {error}"
                ));
            }
        };
        let mut paths: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("sh3f") || ext.eq_ignore_ascii_case("glb")
                })
            })
            .collect();
        paths.sort();
        let mut libraries = Vec::new();
        for path in paths {
            let restored = read_archive(&path).and_then(|bytes| {
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
                {
                    let stem = path
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Furniture");
                    crate::glb::decode(&bytes, stem.split_once("--").map_or(stem, |(_, name)| name))
                } else {
                    decode(&bytes)
                }
            });
            match restored {
                Ok(library) => libraries.push(library),
                Err(error) => bevy::log::warn!(
                    "Could not restore furniture library {}: {error}",
                    path.display()
                ),
            }
        }
        libraries.extend(crate::packages::restore(&cache_dir.join("packages")));
        Ok(libraries)
    }
}

fn read_archive(source: &Path) -> Result<Vec<u8>, String> {
    let source =
        File::open(source).map_err(|error| format!("Could not read the library: {error}"))?;
    let mut bytes = Vec::new();
    source
        .take(ARCHIVE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read the library: {error}"))?;
    if bytes.len() as u64 > ARCHIVE_LIMIT {
        return Err("Furniture libraries must be 128 MB or smaller.".into());
    }
    Ok(bytes)
}

pub(crate) struct ArchiveAssets<R> {
    zip: RefCell<ZipArchive<R>>,
    remaining: Cell<u64>,
    textures: RefCell<HashMap<String, Option<Arc<[u8]>>>>,
}

impl<R: Read + Seek> ArchiveAssets<R> {
    pub fn new(source: R) -> Result<Self, String> {
        let zip = ZipArchive::new(source).map_err(|_| {
            "This file is not a readable Sweet Home 3D furniture library.".to_owned()
        })?;
        if zip.len() > 25_000 {
            return Err("The library contains too many files.".into());
        }
        Ok(Self {
            zip: RefCell::new(zip),
            remaining: Cell::new(EXPANDED_LIMIT),
            textures: RefCell::default(),
        })
    }
    pub fn contains(&self, name: &str) -> bool {
        self.zip.borrow().index_for_name(name).is_some()
    }
    pub fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, String> {
        let mut zip = self.zip.borrow_mut();
        let file = zip.by_name(path).map_err(|_| format!("Missing {path}."))?;
        let allowed = limit.min(self.remaining.get());
        if file.size() > allowed {
            return Err(format!("{path} exceeds the import size limit."));
        }

        let mut bytes = Vec::new();
        file.take(allowed + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Could not read {path}: {error}"))?;
        let size = bytes.len() as u64;
        if size > allowed {
            self.remaining.set(0);
            return Err(format!("{path} exceeds the import size limit."));
        }

        self.remaining.set(self.remaining.get() - size);
        Ok(bytes)
    }

    fn image(&self, path: &str, max_side: u32) -> Option<Vec<u8>> {
        let bytes = self.read(path, IMAGE_LIMIT).ok()?;
        let image = image::ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?;
        let (width, height) = image.into_dimensions().ok()?;
        (width > 0 && height > 0 && width <= max_side && height <= max_side).then_some(bytes)
    }

    fn texture(&self, path: &str) -> Option<Arc<[u8]>> {
        let mut textures = self.textures.borrow_mut();
        textures
            .entry(path.into())
            .or_insert_with(|| self.image(path, 4096).map(Arc::from))
            .clone()
    }
}

pub(crate) fn decode(bytes: &[u8]) -> Result<ImportedLibrary, String> {
    let id = format!("{:x}", Sha256::digest(bytes));
    decode_source(Cursor::new(bytes), id, None)
}

/// Use the same decoder and vertex budget as the receiving machine. A valid
/// library may still skip a particular model referenced in the project.
pub(crate) fn library_model_ids(path: &Path, hash: &str) -> Result<HashSet<String>, String> {
    let source = File::open(path).map_err(|e| e.to_string())?;
    let library = decode_source(BufReader::new(source), hash.into(), None)?;
    Ok(library.items.into_iter().map(|item| item.id).collect())
}

pub(crate) fn scopia_items(path: &Path, indexes: &[u32]) -> Result<ImportedLibrary, String> {
    let source = File::open(path).map_err(|e| format!("Could not open Scopia: {e}"))?;
    decode_source(BufReader::new(source), "scopia".into(), Some(indexes))
}

fn decode_source(
    source: impl Read + Seek,
    id: String,
    selected: Option<&[u32]>,
) -> Result<ImportedLibrary, String> {
    let archive = ArchiveAssets::new(source)?;
    let properties = archive.read(CATALOG_FILE, 8 * 1024 * 1024).map_err(|_| {
        "Missing furniture catalog. If you downloaded a ZIP, extract the .sh3f file first."
            .to_owned()
    })?;
    let properties = java_properties::read(Cursor::new(properties))
        .map_err(|error| format!("Could not read the furniture catalog: {error}"))?;
    let name = properties
        .get("name")
        .cloned()
        .unwrap_or_else(|| "Imported furniture".to_owned());

    let mut indexes: Vec<_> = properties
        .keys()
        .filter_map(|key| key.strip_prefix("name#")?.parse::<u32>().ok())
        .collect();
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.len() > 2500 {
        return Err("The library contains more than 2,500 furniture entries.".into());
    }
    if let Some(selected) = selected {
        indexes.retain(|i| selected.contains(i));
    }
    let mut items = Vec::new();
    let mut first_issue = None;
    let mut vertex_budget = 4_000_000;
    for &index in &indexes {
        match read_item(&archive, &properties, &id, index, &mut vertex_budget) {
            Ok(item) => items.push(item),
            Err(error) => {
                if first_issue.is_none() {
                    first_issue = Some(error);
                }
            }
        }
    }

    if items.is_empty() {
        let detail = first_issue.unwrap_or_else(|| "No furniture entries were found.".to_owned());
        return Err(format!("No OBJ furniture could be imported. {detail}"));
    }

    let is_scopia_subset = properties
        .get("cozyNookScopiaSubset")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if id == "scopia" || id == crate::packages::SCOPIA_HASH || is_scopia_subset {
        for item in &mut items {
            item.id = format!("scopia:{}", item.id.rsplit(':').next().unwrap());
            crate::packages::apply_catalogue_labels(item);
        }
    }
    Ok(ImportedLibrary {
        id,
        name,
        skipped: indexes.len() - items.len(),
        items,
    })
}

fn parse_sh3d_lights(
    properties: &HashMap<String, String>,
    index: u32,
    width_m: f64,
    depth_m: f64,
    height_m: f64,
) -> Vec<crate::lighting::LightSource> {
    let parse_list = |key: &str| -> Vec<f64> {
        properties
            .get(&format!("{key}#{index}"))
            .map(|s| {
                s.split_whitespace()
                    .filter_map(|v| v.parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .collect()
            })
            .unwrap_or_default()
    };
    let xs = parse_list("lightSourceX");
    let ys = parse_list("lightSourceY");
    let zs = parse_list("lightSourceZ");
    if xs.is_empty() || xs.len() != ys.len() || xs.len() != zs.len() {
        return Vec::new();
    }
    let diams = parse_list("lightSourceDiameter");
    let (w_cm, d_cm, h_cm) = (width_m * 100.0, depth_m * 100.0, height_m * 100.0);
    if w_cm <= 1e-4 || d_cm <= 1e-4 || h_cm <= 1e-4 {
        return Vec::new();
    }
    xs.into_iter()
        .zip(ys)
        .zip(zs)
        .enumerate()
        .map(|(i, ((sx, sy), sz))| {
            let diam_cm = diams
                .get(i)
                .copied()
                .or_else(|| diams.first().copied())
                .unwrap_or(6.0);
            crate::lighting::LightSource {
                local: [
                    ((sx / w_cm) - 0.5).clamp(-0.6, 0.6) as f32,
                    (sz / h_cm).clamp(0.02, 1.05) as f32,
                    (0.5 - (sy / d_cm)).clamp(-0.6, 0.6) as f32,
                ],
                diameter: ((diam_cm / 100.0) as f32).clamp(0.02, 0.4),
            }
        })
        .collect()
}

fn read_item(
    archive: &ArchiveAssets<impl Read + Seek>,
    properties: &HashMap<String, String>,
    library: &str,
    index: u32,
    vertex_budget: &mut usize,
) -> Result<CatalogItem, String> {
    let property = |key| {
        properties
            .get(&format!("{key}#{index}"))
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    };
    let dimension = |key| {
        property(key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|centimeters| (0.01..=10_000.0).contains(centimeters))
            .map(|centimeters| centimeters / 100.0)
            .ok_or_else(|| format!("Furniture entry {index} has an invalid {key}."))
    };

    let width = dimension("width")?;
    let depth = dimension("depth")?;
    let height = dimension("height")?;
    let model_path = property("model")
        .and_then(|path| archive_path("", path))
        .ok_or_else(|| format!("Furniture entry {index} has an invalid model path."))?;
    // shortcut: direct OBJ entries are supported, add more loaders when real catalogs need them.
    if !Path::new(&model_path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("obj"))
    {
        return Err(format!("Unsupported model format for {model_path}."));
    }
    let rotation = parse_rotation(property("modelRotation"))?;
    let model = load_model(archive, &model_path, rotation, vertex_budget)?;
    let color = std::array::from_fn(|axis| (model[0].color[axis] * 255.0).round() as u8);
    let name = property("name").unwrap_or("Imported furniture").to_owned();
    let (room, category) = crate::taxonomy::imported(
        &name,
        property("category").unwrap_or_default(),
        property("tags").unwrap_or_default(),
        property("doorOrWindow").is_some_and(|v| v.eq_ignore_ascii_case("true")),
    );
    let preview = property("icon")
        .and_then(|icon| archive_path("", icon))
        .and_then(|icon| archive.image(&icon, 1024));
    let light_sources = parse_sh3d_lights(properties, index, width, depth, height);
    Ok(CatalogItem {
        id: format!("sh3f:{library}:{index}"),
        name,
        room: room.into(),
        category: category.into(),
        width,
        depth,
        height,
        color,
        creator: property("creator")
            .or_else(|| properties.get("creator").map(String::as_str))
            .unwrap_or_default()
            .into(),
        license: property("license")
            .or_else(|| properties.get("license").map(String::as_str))
            .unwrap_or_default()
            .into(),
        preview,
        model,
        light_sources,
    })
}

pub(crate) fn archive_path(base_file: &str, path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if path.contains(':') || path.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    if !path.starts_with('/')
        && let Some((folder, _)) = base_file.rsplit_once('/')
    {
        parts.extend(folder.split('/'));
    }
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn parse_rotation(properties: Option<&str>) -> Result<[Vec3; 3], String> {
    let Some(properties) = properties else {
        return Ok([Vec3::X, Vec3::Y, Vec3::Z]);
    };
    let values: Vec<f32> = properties
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| "Invalid furniture orientation.".to_owned())?;
    if values.len() != 9
        || values
            .iter()
            .any(|value| !value.is_finite() || value.abs() > 1.01)
    {
        return Err("Invalid furniture orientation.".into());
    }
    let rows = [
        Vec3::from_slice(&values[0..3]),
        Vec3::from_slice(&values[3..6]),
        Vec3::from_slice(&values[6..9]),
    ];
    if rows[0].cross(rows[1]).dot(rows[2]).abs() < 0.9 {
        return Err("Invalid furniture orientation.".into());
    }
    Ok(rows)
}

fn load_model(
    archive: &ArchiveAssets<impl Read + Seek>,
    path: &str,
    rotation: [Vec3; 3],
    vertex_budget: &mut usize,
) -> Result<Vec<ModelPart>, String> {
    let obj = archive.read(path, 24 * 1024 * 1024)?;
    let obj = model_text(&obj);
    let parse = |text: &str| {
        tobj::load_obj_buf(
            &mut Cursor::new(text.as_bytes()),
            &tobj::LoadOptions {
                triangulate: true,
                single_index: true,
                ignore_points: true,
                ignore_lines: true,
            },
            |mtl_name| {
                let mtl_path = mtl_name
                    .to_str()
                    .and_then(|name| archive_path(path, name))
                    .ok_or(tobj::LoadError::OpenFileFailed)?;
                let bytes = archive
                    .read(&mtl_path, 2 * 1024 * 1024)
                    .map_err(|_| tobj::LoadError::OpenFileFailed)?;
                let mtl = model_text(&bytes);
                let (mut materials, names) = tobj::load_mtl_buf(&mut Cursor::new(mtl.as_bytes()))?;
                for material in &mut materials {
                    material.diffuse_texture = material
                        .diffuse_texture
                        .as_deref()
                        .and_then(|texture| archive_path(&mtl_path, texture));
                }
                Ok((materials, names))
            },
        )
    };
    let (objects, materials) = parse(&obj)
        .or_else(|error| {
            if !matches!(
                error,
                tobj::LoadError::FaceVertexOutOfBounds
                    | tobj::LoadError::FaceTexCoordOutOfBounds
                    | tobj::LoadError::FaceNormalOutOfBounds
            ) {
                return Err(error);
            }
            // Some exporters reference positive indices declared under a later object.
            let ordered = declarations_first(&obj).ok_or(error)?;
            parse(&ordered)
        })
        .map_err(|error| format!("Could not import {path}: {error}"))?;
    let materials = materials.unwrap_or_default();
    let transform = |point| {
        Vec3::new(
            rotation[0].dot(point),
            rotation[1].dot(point),
            rotation[2].dot(point),
        )
    };
    let reflected = rotation[0].cross(rotation[1]).dot(rotation[2]) < 0.0;
    let mut low = Vec3::splat(f32::INFINITY);
    let mut high = Vec3::splat(f32::NEG_INFINITY);
    let mut parts = Vec::new();
    let vertices = objects
        .iter()
        .map(|object| object.mesh.positions.len() / 3)
        .sum::<usize>();
    let indices = objects
        .iter()
        .map(|object| object.mesh.indices.len())
        .sum::<usize>();
    if vertices == 0 || vertices > 500_000 || vertices > *vertex_budget || indices > 3_000_000 {
        return Err(format!(
            "{path} has no usable geometry or exceeds the mesh size limit."
        ));
    }

    for object in objects {
        let mesh = object.mesh;
        if mesh.indices.is_empty() {
            continue;
        }
        let positions: Vec<_> = mesh
            .positions
            .chunks_exact(3)
            .map(|p| transform(Vec3::from_slice(p)).to_array())
            .collect();
        if positions.is_empty()
            || positions
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 1.0e12)
            || mesh.indices.iter().any(|&i| i as usize >= positions.len())
        {
            return Err(format!("Invalid geometry in {path}."));
        }
        for &position in &positions {
            let position = Vec3::from_array(position);
            low = low.min(position);
            high = high.max(position);
        }

        let material = mesh.material_id.and_then(|id| materials.get(id));
        let rgb = material
            .and_then(|m| m.diffuse)
            .unwrap_or([0.71, 0.66, 0.60]);
        let alpha = material.and_then(|m| m.dissolve).unwrap_or(1.0);
        let texture = material
            .and_then(|m| m.diffuse_texture.as_deref())
            .and_then(|name| archive.texture(name));
        let mut indices = mesh.indices;
        if reflected {
            indices
                .chunks_exact_mut(3)
                .for_each(|triangle| triangle.swap(1, 2));
        }
        let normals = mesh
            .normals
            .chunks_exact(3)
            .map(|n| transform(Vec3::from_slice(n)).to_array())
            .collect();
        let uvs = mesh
            .texcoords
            .chunks_exact(2)
            .map(|uv| {
                if uv[0].is_finite() && uv[1].is_finite() {
                    [uv[0], 1.0 - uv[1]]
                } else {
                    [0.0; 2]
                }
            })
            .collect();

        let slot_index = mesh.material_id.map(|i| {
            material
                .and_then(|m| m.diffuse_texture.as_deref())
                .and_then(|path| {
                    materials
                        .iter()
                        .position(|m| m.diffuse_texture.as_deref() == Some(path))
                })
                .unwrap_or(i)
        });
        let slot = slot_index.map_or_else(|| "default".into(), |i| format!("material/{i}"));
        let slot_name = material
            .map(|m| m.name.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Surface".into());
        parts.push(ModelPart {
            slot,
            slot_name,
            positions,
            normals,
            uvs,
            indices,
            color: [rgb[0], rgb[1], rgb[2], alpha].map(|value| {
                if value.is_finite() {
                    value.clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }),
            metallic: 0.,
            roughness: material
                .and_then(|m| m.shininess)
                .map_or(0.75, |n| (2. / (n.max(0.) + 2.)).powf(0.25).clamp(0.12, 1.)),
            metal_rough: None,
            texture,
        });
    }

    if parts.is_empty() {
        return Err(format!("No mesh faces were found in {path}."));
    }

    let size = (high - low).max(Vec3::splat(1.0e-8));
    let origin = low + Vec3::new(size.x / 2.0, 0.0, size.z / 2.0);
    for part in &mut parts {
        for position in &mut part.positions {
            *position = ((Vec3::from_array(*position) - origin) / size).to_array();
        }
        if part.normals.len() == part.positions.len() {
            for normal in &mut part.normals {
                *normal = (Vec3::from_array(*normal) * size)
                    .normalize_or(Vec3::Y)
                    .to_array();
            }
        } else {
            part.normals = vertex_normals(&part.positions, &part.indices);
        }
        part.uvs.resize(part.positions.len(), [0.0; 2]);
    }
    *vertex_budget -= vertices;
    Ok(parts)
}

fn declarations_first(obj: &str) -> Option<String> {
    let mut declarations = String::new();
    let mut body = String::new();
    for line in obj.lines() {
        let mut words = line.split_whitespace();
        let kind = words.next().unwrap_or("");
        if matches!(kind, "f" | "l" | "p")
            && words
                .take_while(|w| !w.starts_with('#'))
                .flat_map(|w| w.split('/'))
                .any(|n| n.starts_with('-'))
        {
            return None;
        }
        let dest = if matches!(kind, "v" | "vt" | "vn") {
            &mut declarations
        } else {
            &mut body
        };
        dest.push_str(line);
        dest.push('\n');
    }
    declarations.push_str(&body);
    Some(declarations)
}

fn model_text(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(bytes.iter().copied().map(char::from).collect()),
    }
}

pub(crate) fn vertex_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for triangle in indices.chunks_exact(3) {
        let [a, b, c] = [
            triangle[0] as usize,
            triangle[1] as usize,
            triangle[2] as usize,
        ];
        let normal = (Vec3::from_array(positions[b]) - Vec3::from_array(positions[a]))
            .cross(Vec3::from_array(positions[c]) - Vec3::from_array(positions[a]));
        normals[a] += normal;
        normals[b] += normal;
        normals[c] += normal;
    }
    normals
        .into_iter()
        .map(|normal| normal.normalize_or(Vec3::Y).to_array())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    #[test]
    fn resolves_forward_uv_indices_without_reinterpreting_relative_faces() {
        let obj =
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\no first\nf 1/1 2/2 3/3\no next\nvt 1 0\nvt 0 1\n";
        let options = tobj::LoadOptions {
            single_index: true,
            triangulate: true,
            ..Default::default()
        };
        let parse = |text: &str| {
            tobj::load_obj_buf(&mut Cursor::new(text.as_bytes()), &options, |_| {
                Ok(Default::default())
            })
        };
        assert!(parse(obj).is_err());
        let fixed = declarations_first(obj).unwrap();
        let (models, _) = parse(&fixed).unwrap();
        assert_eq!(models[0].mesh.texcoords, [0., 0., 1., 0., 0., 1.]);
        assert!(declarations_first("f -1/-1 -2/-2 -3/-3").is_none());
    }
    #[test]
    fn imports_dimensions_rotation_material_and_license_then_reloads_cache() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("furniture.sh3f");
        let cache_dir = directory.path().join("cache");
        let mut zip = zip::ZipWriter::new(File::create(&source).unwrap());
        for (path, content) in [
            (
                CATALOG_FILE,
                r"name=Studio collection
license=CC BY 4.0
name#7=Fauteuil \u00c9pure
category#7=Living room
tags#7=Armchairs
width#7=80
depth#7=68
height#7=90
creator#7=Studio
model#7=/assets/chair.obj
modelRotation#7=0 0 -1 0 1 0 1 0 0
name#14=Unsupported
width#14=80
depth#14=70
height#14=90
model#14=/bed.dae
",
            ),
            (
                "assets/chair.obj",
                "mtllib ../materials/chair.mtl\nv 0 0 0\nv 2 0 0\nv 0 3 1\nusemtl Seat\nf 1 2 3\n",
            ),
            (
                "materials/chair.mtl",
                "newmtl Seat\nKd 0.5 0.25 0.75\nd 0.9\n",
            ),
        ] {
            zip.start_file(path, SimpleFileOptions::default()).unwrap();
            if path.ends_with(".obj") {
                zip.write_all(b"# Cr\xe9\xe9 par Studio\n").unwrap();
            }
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        let library = Catalog::import(&source, &cache_dir).unwrap();
        assert_eq!(library.name, "Studio collection");
        assert_eq!(library.skipped, 1);
        assert!(cache_dir.join(format!("{}.sh3f", library.id)).is_file());
        let chair = &library.items[0];
        assert_eq!(chair.name, "Fauteuil Épure");
        assert_eq!(chair.category, "Armchairs");
        assert_eq!(chair.license, "CC BY 4.0");
        assert_eq!(chair.creator, "Studio");
        assert_eq!([chair.width, chair.depth, chair.height], [0.8, 0.68, 0.9]);
        let mesh = &chair.model[0];
        assert_eq!(mesh.color, [0.5, 0.25, 0.75, 0.9]);
        assert_eq!(mesh.positions[2], [-0.5, 1.0, -0.5]);
        assert_eq!(mesh.positions[1], [0.5, 0.0, 0.5]);
        assert_eq!(mesh.normals.len(), mesh.positions.len());
        let id = chair.id.clone();

        fs::remove_file(source).unwrap();
        let mut catalog = Catalog::default();
        assert_eq!(catalog.install(library), 1);
        for library in Catalog::read_cached(&cache_dir).unwrap() {
            assert_eq!(catalog.install(library), 0);
        }
        assert!(catalog.get(&id).is_some());
    }

    #[test]
    fn resolves_only_paths_inside_the_library() {
        assert_eq!(
            archive_path("models/a/chair.obj", "../../textures/wood.png").as_deref(),
            Some("textures/wood.png")
        );
        assert!(archive_path("models/chair.obj", "../../outside.png").is_none());
        assert!(archive_path("", "https://example.test/wood.png").is_none());
        assert!(decode(b"not a zip").is_err());
    }
}

#[cfg(test)]
mod bundled_assets {
    use super::*;
    #[test]
    fn opening_apartment_uses_attributed_imports_that_draw_in_the_plan() {
        let catalog = Catalog::default();
        assert_eq!(
            catalog
                .items
                .iter()
                .filter(|item| item.id.starts_with("scopia:"))
                .count(),
            30
        );
        for f in &catalog.example().furniture {
            let item = catalog.get(&f.asset).unwrap();
            assert!(item.id.starts_with("scopia:"));
            assert!(!item.creator.is_empty() && !item.license.is_empty());
            assert!(item.model.iter().any(|part| !part.indices.is_empty()));
            assert!(
                crate::top_view::rasterize(item)
                    .pixels
                    .iter()
                    .any(|px| px.a() > 0)
            );
        }
    }
}
