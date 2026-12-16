//! Per-instance finishes refer to stable source material slots, independent of mesh count.
use crate::{
    catalog::{Catalog, CatalogItem},
    editor::Selection,
    model::{OpeningKind, Project},
};
use bevy::math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    io::{Cursor, Read},
    sync::{LazyLock, Mutex},
};

pub type Finishes = BTreeMap<String, Finish>;
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Finish {
    pub texture: String,
    pub colour: Option<[u8; 3]>,
    #[serde(default)]
    pub sheen: Sheen,
}
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
pub enum Sheen {
    #[default]
    Natural,
    Matte,
    Satin,
    Polished,
}
impl Sheen {
    pub fn roughness(self) -> f32 {
        match self {
            Self::Natural => 1.,
            Self::Matte => 0.92,
            Self::Satin => 0.48,
            Self::Polished => 0.19,
        }
    }
}
#[derive(Deserialize)]
pub struct Texture {
    pub id: String,
    pub name: String,
    pub family: String,
    pub metres: [f32; 2],
    pub colour: [u8; 3],
}
pub static TEXTURES: LazyLock<Vec<Texture>> = LazyLock::new(|| {
    serde_json::from_slice(include_bytes!("../assets/finishes/index.json"))
        .expect("surface library")
});
static MAPS: LazyLock<Mutex<zip::ZipArchive<Cursor<&'static [u8]>>>> = LazyLock::new(|| {
    Mutex::new(
        zip::ZipArchive::new(Cursor::new(
            include_bytes!("../assets/finishes/maps.zip").as_slice(),
        ))
        .expect("texture maps"),
    )
});
pub fn map_bytes(id: &str, map: &str) -> Vec<u8> {
    let mut store = MAPS.lock().unwrap();
    let mut file = store
        .by_name(&format!("{id}/{map}.jpg"))
        .expect("bundled map");
    let mut bytes = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut bytes).unwrap();
    bytes
}
pub fn texture(id: &str) -> Option<&'static Texture> {
    TEXTURES.iter().find(|t| t.id == id)
}
impl Finish {
    pub fn natural(id: &str) -> Self {
        Self {
            texture: id.into(),
            colour: None,
            sheen: Sheen::Natural,
        }
    }
    pub fn colour_map(&self) -> &'static str {
        if self.colour.is_some() {
            "dye"
        } else {
            "colour"
        }
    }
    pub fn swatch(&self) -> [u8; 3] {
        self.colour
            .or_else(|| texture(&self.texture).map(|t| t.colour))
            .unwrap_or([200; 3])
    }
}

pub fn palette(texture: &Texture) -> &'static [(&'static str, u32)] {
    match texture.id.as_str() {
        "rough_linen" | "cotton_jersey" | "waffle_pique_cotton" => {
            return &[
                ("Chalk", 0xeee8da),
                ("Unbleached", 0xdac6a5),
                ("Flax", 0xc6b08c),
                ("Blush", 0xd0a6a2),
                ("Sage", 0xa0ae92),
                ("Washed blue", 0x93afc3),
                ("Clay", 0xb78870),
                ("Ink", 0x434d5b),
            ];
        }
        "denim_fabric" => {
            return &[
                ("Raw indigo", 0x334563),
                ("Midwash", 0x577796),
                ("Stonewash", 0x859dae),
                ("Bleached", 0xb5c4ca),
                ("Ecru", 0xe2d6c1),
                ("Black denim", 0x43474d),
                ("Olive", 0x777e68),
            ];
        }
        "velour_velvet" | "crepe_satin" | "quatrefoil_jacquard_fabric" => {
            return &[
                ("Champagne", 0xd9c2a3),
                ("Amber", 0xb98e4c),
                ("Garnet", 0x873f53),
                ("Aubergine", 0x69475f),
                ("Peacock", 0x35747c),
                ("Emerald", 0x456f59),
                ("Midnight", 0x3e4d6c),
                ("Dusty rose", 0xb58a92),
            ];
        }
        _ => {}
    }
    match texture.family.as_str() {
        "Textiles" => &[
            ("Flax", 0xe4d5ba),
            ("Oat", 0xc6b898),
            ("Ochre", 0xc09643),
            ("Terracotta", 0xb96d53),
            ("Mulberry", 0x864e63),
            ("Moss", 0x77835c),
            ("Indigo", 0x425977),
            ("Ink", 0x343d49),
        ],
        "Leather" => &[
            ("Parchment", 0xe0cdb0),
            ("Saddle", 0xb67c48),
            ("Cognac", 0x94552f),
            ("Espresso", 0x49332b),
            ("Oxblood", 0x733e41),
            ("Forest", 0x425648),
            ("Graphite", 0x424340),
        ],
        "Brick" => &[
            ("Kiln red", 0xb25e48),
            ("Russet", 0x965943),
            ("Buff", 0xd3ac7f),
            ("Sand", 0xdcc9a5),
            ("Chalk", 0xeee7d8),
            ("Clinker", 0x655550),
            ("Charcoal", 0x484644),
        ],
        "Tile" => &[
            ("Porcelain", 0xf4eee2),
            ("Almond", 0xdbccb5),
            ("Celadon", 0xa1baa5),
            ("Jade", 0x558479),
            ("Cobalt", 0x476797),
            ("Ochre", 0xc89851),
            ("Rose", 0xc18a86),
            ("Slate", 0x505c67),
        ],
        "Wood" => &[
            ("Ash", 0xe1cba5),
            ("Oak", 0xc89b65),
            ("Teak", 0xb77e48),
            ("Cherry", 0xa96f52),
            ("Walnut", 0x805b43),
            ("Smoked oak", 0x695747),
            ("Ebony", 0x413b35),
        ],
        "Stone" => &[
            ("Ivory", 0xece4d8),
            ("Travertine", 0xd4bea1),
            ("Sandstone", 0xc6a37f),
            ("Pietra grey", 0x858381),
            ("Serpentine", 0x667b6e),
            ("Basalt", 0x535756),
        ],
        "Metal" => &[
            ("Steel", 0xb2b9ba),
            ("Pewter", 0x8e9592),
            ("Brass", 0xc8a65d),
            ("Copper", 0xbf8267),
            ("Bronze", 0x8b7854),
            ("Gunmetal grey", 0x545e64),
        ],
        _ => &[
            ("Limewash", 0xf0e9da),
            ("Putty", 0xd2c7b5),
            ("Pale clay", 0xd1ad96),
            ("Ochre", 0xc8ab70),
            ("Sage", 0xa8b39b),
            ("Dusty blue", 0xa1b0bd),
            ("Charcoal", 0x626461),
        ],
    }
}
pub fn rgb(hex: u32) -> [u8; 3] {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

#[derive(Clone)]
pub struct Slot {
    pub key: String,
    pub name: String,
}
fn named(key: &str, label: &str) -> Slot {
    Slot {
        key: key.into(),
        name: label.into(),
    }
}
pub const FLOOR: &str = "floor";
pub const CEILING: &str = "ceiling";
pub const LEAF: &str = "leaf";
pub const FRAME: &str = "frame";
pub const HANDLE: &str = "handle";
pub const SIDE_A: &str = "side-a";
pub const SIDE_B: &str = "side-b";

fn material_name(name: &str) -> String {
    let s = name.trim().trim_end_matches(".001");
    let lower = s.to_lowercase();
    if lower == "sillon_ref" {
        return "Upholstery".into();
    }
    if lower.contains("fusta_llit") {
        return "Bed frame".into();
    }
    if lower.contains("tela_lamp_tile") {
        return "Lampshade".into();
    }
    if lower.contains("wooden_plate") {
        return "Tabletop".into();
    }
    if lower.contains("sobrecolchon") {
        return "Bedspread".into();
    }
    if lower.contains("bump_sofa") {
        return "Sofa upholstery".into();
    }
    if lower == "cosins" {
        return "Cushions".into();
    }
    if lower == "cosins_brown" {
        return "Accent cushions".into();
    }
    let s = s.replace(['_', '-'], " ");
    let mut chars = s.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}
pub fn furniture_slots(entry: &CatalogItem) -> Vec<Slot> {
    if entry.model.is_empty() {
        let roles: &[(&str, &str)] = match entry.id.as_str() {
            crate::building::STAIRS => &[
                ("tread", "Steps"),
                ("riser", "Risers"),
                ("rail", "Handrails"),
            ],
            "bed" => &[
                (FRAME, "Bed frame"),
                ("sheets", "Sheets"),
                ("duvet", "Duvet"),
                ("throw", "Bed runner"),
                ("pillows", "Pillows"),
            ],
            "sofa" => &[
                ("upholstery", "Upholstery"),
                ("cushions", "Seat and back cushions"),
                ("pillows", "Throw pillows"),
                (FRAME, "Feet"),
            ],
            "armchair" => &[
                ("upholstery", "Upholstery"),
                ("cushions", "Seat and back cushions"),
                (FRAME, "Feet"),
            ],
            "chair" => &[(FRAME, "Frame"), ("seat", "Seat and back")],
            "bookcase" => &[
                (FRAME, "Case"),
                ("shelves", "Shelves"),
                ("books", "Book covers"),
            ],
            "wardrobe" => &[
                (FRAME, "Case"),
                ("doors", "Door panels"),
                (HANDLE, "Handles"),
            ],
            "floor-lamp" => &[
                ("shade", "Lampshade"),
                ("lining", "Shade lining"),
                ("post", "Post"),
                ("base", "Base"),
            ],
            "rug" => &[
                ("pile", "Pile"),
                ("border", "Border"),
                ("backing", "Backing"),
            ],
            "plant" => &[
                ("pot", "Planter"),
                ("leaves", "Leaves"),
                ("stem", "Stem"),
                ("soil", "Soil"),
            ],
            "coffee-table" => &[
                ("top", "Tabletop"),
                (FRAME, "Base"),
                ("books", "Book covers"),
            ],
            "desk" | "dining-table" => &[("top", "Tabletop"), (FRAME, "Base")],
            _ => &[],
        };
        return roles.iter().map(|(k, n)| named(k, n)).collect();
    }
    let mut slots = Vec::new();
    let mut used = std::collections::HashSet::new();
    for part in &entry.model {
        if used.insert(&part.slot) {
            slots.push(Slot {
                key: part.slot.clone(),
                name: material_name(&part.slot_name),
            });
        }
    }
    if slots.len() == 1 && entry.opening_kind().is_none() {
        let name = entry.name.to_lowercase();
        let kind = entry.category.to_lowercase();
        let mut words = name
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty());
        if kind.split_whitespace().any(|w| w == "tables") || words.next_back() == Some("table") {
            slots[0].name = "Table".into();
        } else {
            slots.clear();
        }
    }
    slots
}
pub fn slots(project: &Project, catalog: &Catalog, target: Selection) -> Vec<Slot> {
    match target {
        Selection::Wall(_) => vec![named(SIDE_A, "Wall face A"), named(SIDE_B, "Wall face B")],
        Selection::Opening(id) => match project.openings.iter().find(|o| o.id == id) {
            Some(o) if o.model.is_some() => o
                .model
                .as_ref()
                .and_then(|id| catalog.get(id))
                .map(furniture_slots)
                .unwrap_or_default(),
            Some(o) if o.kind == OpeningKind::Door => vec![
                named(LEAF, "Door panel"),
                named(FRAME, "Door frame"),
                named(HANDLE, "Handle"),
            ],
            _ => vec![],
        },
        Selection::Furniture(id) => project
            .furniture
            .iter()
            .find(|f| f.id == id)
            .map(|f| {
                if let Some(kind) = f.site() {
                    use crate::site::Kind;
                    let slots: &[(&str, &str)] = match kind {
                        Kind::Garden => &[("border", "Timber edge"), ("soil", "Soil")],
                        Kind::Fence => &[("posts", "Posts"), ("slats", "Slats")],
                        Kind::Driveway | Kind::Patio => &[("paving", "Paving")],
                        Kind::Pool => &[("coping", "Coping"), ("liner", "Pool liner")],
                        Kind::Balcony => &[("railing", "Railing"), ("deck", "Deck")],
                        _ => &[],
                    };
                    slots.iter().map(|(key, name)| named(key, name)).collect()
                } else {
                    let mut slots = catalog
                        .get(&f.asset)
                        .map(furniture_slots)
                        .unwrap_or_default();
                    if f.stairs
                        .is_some_and(|s| s.rails == crate::building::Rails::None)
                    {
                        slots.retain(|slot| slot.key != "rail");
                    }
                    slots
                }
            })
            .unwrap_or_default(),
        Selection::Room(_) => vec![named(FLOOR, "Floor"), named(CEILING, "Ceiling")],
    }
}
impl Project {
    pub fn finishes(&self, which: Selection) -> Option<&Finishes> {
        match which {
            Selection::Wall(id) => self.walls.iter().find(|v| v.id == id).map(|v| &v.finishes),
            Selection::Opening(id) => self
                .openings
                .iter()
                .find(|v| v.id == id && (v.kind == OpeningKind::Door || v.model.is_some()))
                .map(|v| &v.finishes),
            Selection::Furniture(id) => self
                .furniture
                .iter()
                .find(|v| v.id == id)
                .map(|v| &v.finishes),
            Selection::Room(i) => self.style(self.faces().get(i)?).map(|s| &s.finishes),
        }
    }

    pub fn room_style_mut(
        &mut self,
        room: &crate::model::RoomFace,
        index: usize,
    ) -> &mut crate::model::RoomStyle {
        let i = self
            .room_styles
            .iter()
            .position(|old| room.contains(old.anchor))
            .unwrap_or_else(|| {
                let floor = self.floor;
                self.room_styles.push(crate::model::RoomStyle {
                    anchor: room.interior(),
                    name: format!("Room {}", index + 1),
                    floor,
                    ceiling: crate::model::default_ceiling_color(),
                    finishes: Default::default(),
                });
                self.room_styles.len() - 1
            });
        &mut self.room_styles[i]
    }

    pub fn paint(
        &mut self,
        which: Selection,
        slot: &str,
        value: Option<Finish>,
    ) -> Result<(), String> {
        let target = match which {
            Selection::Wall(id) => self
                .walls
                .iter_mut()
                .find(|v| v.id == id)
                .map(|v| &mut v.finishes),
            Selection::Opening(id) => self
                .openings
                .iter_mut()
                .find(|v| v.id == id && (v.kind == OpeningKind::Door || v.model.is_some()))
                .map(|v| &mut v.finishes),
            Selection::Furniture(id) => self
                .furniture
                .iter_mut()
                .find(|v| v.id == id)
                .map(|v| &mut v.finishes),
            Selection::Room(index) => {
                let rooms = self.faces();
                let room = rooms.get(index).ok_or("This room is no longer enclosed.")?;
                if !matches!(slot, FLOOR | CEILING) {
                    return Err("Choose the floor or ceiling.".into());
                }
                Some(&mut self.room_style_mut(room, index).finishes)
            }
        }
        .ok_or("Select a paintable surface")?;
        if let Some(value) = value {
            target.insert(slot.into(), value);
        } else {
            target.remove(slot);
        }
        Ok(())
    }
}

/// Project real-world metres onto the dominant face plane. Also works on models with no UVs.
pub fn uv(normal: Vec3, p: Vec3, period: [f32; 2]) -> [f32; 2] {
    let n = normal.abs();
    let coords = if n.y >= n.x && n.y >= n.z {
        Vec2::new(p.x, p.z)
    } else if n.z >= n.x {
        Vec2::new(p.x, -p.y)
    } else {
        Vec2::new(p.z, -p.y)
    };
    (coords / Vec2::from_array(period)).to_array()
}
/// Keep fine weave and mortar stable as their projected size falls below a pixel.
pub fn mip_chain(base: image::RgbaImage) -> Vec<image::RgbaImage> {
    let mut levels = vec![base];
    while let Some(last) = levels.last() {
        let (w, h) = last.dimensions();
        if w == 1 && h == 1 {
            break;
        }
        levels.push(image::imageops::resize(
            last,
            (w / 2).max(1),
            (h / 2).max(1),
            image::imageops::FilterType::Triangle,
        ));
    }
    levels
}

pub type Samples = HashMap<(String, bool), bevy_egui::egui::TextureHandle>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{editor::Editor, model::Point, picking::Ray};
    #[test]
    fn original_catalogue_exposes_only_roles_assigned_to_actual_geometry() {
        let catalog = Catalog::default();
        let mut f = Project::demo().furniture.remove(0);
        for item in catalog.items.iter().filter(|i| !i.id.contains(':')) {
            f.asset.clone_from(&item.id);
            let mut actual = std::collections::BTreeSet::new();
            crate::scene::native_parts(&f, |_, role, _, _, _| {
                actual.insert(role.to_owned());
            });
            let offered = furniture_slots(item).into_iter().map(|s| s.key).collect();
            assert_eq!(actual, offered, "{}", item.name);
        }
    }

    #[test]
    fn library_maps_and_palettes_exist_offline() {
        let mut ids = std::collections::HashSet::new();
        for t in TEXTURES.iter() {
            assert!(ids.insert(&t.id) && t.metres.iter().all(|n| n.is_finite() && *n > 0.));
            assert!(palette(t).len() >= 6);
            for name in [
                "colour",
                "dye",
                "roughness",
                "normal",
                "colour-sample",
                "dye-sample",
            ] {
                let b = map_bytes(&t.id, name);
                let (w, h) = image::ImageReader::new(Cursor::new(b))
                    .with_guessed_format()
                    .unwrap()
                    .into_dimensions()
                    .unwrap();
                assert!((1..=512).contains(&w) && (1..=512).contains(&h));
            }
        }
    }

    #[test]
    fn imported_upholstery_is_an_instance_edit_with_undo_restore_and_a_matching_plan_view() {
        let catalog = Catalog::default();
        let mut project = catalog.example();
        let original = project
            .furniture
            .iter()
            .find(|f| f.asset == "scopia:76")
            .unwrap()
            .clone();
        let mut twin = original.clone();
        twin.id = project.next_id();
        twin.position.x += 4.;
        project.furniture.push(twin.clone());
        let target = Selection::Furniture(original.id);
        let slots = slots(&project, &catalog, target);
        let slot = slots.iter().find(|s| s.name == "Sofa upholstery").unwrap();
        let mut e = Editor::new(project.clone());
        let mut fabric = Finish::natural("wool_boucle");
        fabric.colour = Some([41, 68, 132]);
        fabric.sheen = Sheen::Matte;
        assert!(e.edit(|p| p.paint(target, &slot.key, Some(fabric.clone()))));
        assert!(
            e.project
                .finishes(Selection::Furniture(twin.id))
                .unwrap()
                .is_empty()
        );
        let entry = catalog.get(&original.asset).unwrap();
        let painted = e
            .project
            .furniture
            .iter()
            .find(|f| f.id == original.id)
            .unwrap();
        let image = crate::top_view::render(entry, Some(painted));
        assert_ne!(
            image.pixels,
            crate::top_view::render(entry, Some(&twin)).pixels
        );
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("finishes.nook");
        e.project.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap(), e.project);
        e.undo();
        assert_eq!(e.project, project);
        e.redo();
        assert!(e.edit(|p| p.paint(target, &slot.key, None)));
        assert_eq!(e.project, project);
        e.undo();
        assert_eq!(
            e.project.finishes(target).unwrap().get(&slot.key),
            Some(&fabric)
        );
    }
    #[test]
    fn floor_and_ceiling_finishes_survive_copy_and_only_affect_the_target_room() {
        let catalog = Catalog::default();
        let mut editor = Editor::new(catalog.example());
        let target = Selection::Room(0);
        editor.select(Some(target));
        let floor = Finish::natural("terracotta_floor_tiles");
        let ceiling = Finish::natural("white_plaster_02");
        assert!(editor.edit(|p| p.paint(target, FLOOR, Some(floor.clone()))));
        assert!(editor.edit(|p| p.paint(target, CEILING, Some(ceiling.clone()))));
        editor.undo();
        assert_eq!(editor.selected, [target]);
        assert_eq!(
            editor.project.finishes(target).unwrap().get(FLOOR),
            Some(&floor)
        );
        assert!(
            editor
                .project
                .finishes(target)
                .unwrap()
                .get(CEILING)
                .is_none()
        );
        editor.redo();
        assert!(
            editor
                .project
                .finishes(Selection::Room(1))
                .unwrap()
                .is_empty()
        );
        assert!(editor.edit(|p| p.add_level(crate::model::NewLevel::Shell)));
        assert!(editor.edit(|p| p.paint(target, FLOOR, None)));
        assert!(
            editor
                .project
                .finishes(target)
                .unwrap()
                .get(FLOOR)
                .is_none()
        );
        editor.switch_level(0);
        let reopened = Project::from_json_bytes(&editor.project.to_json_bytes().unwrap()).unwrap();
        assert_eq!(reopened.finishes(target).unwrap().get(FLOOR), Some(&floor));
        assert_eq!(
            reopened.finishes(target).unwrap().get(CEILING),
            Some(&ceiling)
        );
    }

    #[test]
    fn clicks_identify_opposite_wall_faces_and_a_swung_door() {
        let catalog = Catalog::from_items(vec![]);
        let mut p = Project::default();
        let id = p.add_wall(Point::new(0., 0.), Point::new(4., 0.)).unwrap();
        let door = crate::model::Opening {
            model: None,
            id: p.next_id(),
            kind: OpeningKind::Door,
            wall: id,
            offset: 2.,
            width: 1.,
            height: 2.,
            sill: 0.,
            angle: 90.,
            hinge_right: false,
            reverse_swing: false,
            finishes: Default::default(),
        };
        let target = Selection::Opening(door.id);
        p.openings.push(door.clone());
        for (z, expect) in [(2., SIDE_A), (-2., SIDE_B)] {
            let ray = Ray {
                origin: Vec3::new(0.5, 1.3, z),
                direction: Vec3::Z * (-z.signum()),
            };
            assert_eq!(
                ray.surface_hit(&p, &[], &catalog, true),
                Some((Selection::Wall(id), expect))
            );
        }
        let ray = Ray {
            origin: Vec3::new(4., 1.5, -0.5),
            direction: Vec3::NEG_X,
        };
        assert_eq!(
            ray.surface_hit(&p, &[], &catalog, true),
            Some((target, LEAF))
        );
        let gap = Ray {
            origin: Vec3::new(2., 1.5, 2.),
            direction: Vec3::NEG_Z,
        };
        assert_eq!(gap.surface_hit(&p, &[], &catalog, true), None);
        p.paint(
            Selection::Wall(id),
            SIDE_A,
            Some(Finish::natural("dark_brick_wall")),
        )
        .unwrap();
        p.paint(
            target,
            LEAF,
            Some(Finish::natural("american_walnut_veneer")),
        )
        .unwrap();
        assert_eq!(p.openings[0].finishes.len(), 1);
        assert!(!p.walls[0].finishes.contains_key(SIDE_B));
    }
}
