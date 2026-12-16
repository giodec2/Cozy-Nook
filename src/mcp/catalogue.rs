use super::*;
use crate::{
    catalog::{CatalogItem, bundled_scopia_ids},
    finishes, packages,
};
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize, Serialize, JsonSchema, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(super) enum Source {
    Bundled,
    Downloaded,
    Imported,
}

pub(super) fn origin(item: &CatalogItem) -> Source {
    static BUNDLED: LazyLock<HashSet<String>> = LazyLock::new(bundled_scopia_ids);
    if !item.id.contains(':') || BUNDLED.contains(&item.id) {
        Source::Bundled
    } else if packages::PACKS
        .iter()
        .any(|pack| pack.ids.contains(&item.id))
    {
        Source::Downloaded
    } else {
        Source::Imported
    }
}

pub(super) fn counts(catalog: &Catalog) -> BTreeMap<Source, usize> {
    let mut totals = BTreeMap::new();
    for item in &catalog.items {
        *totals.entry(origin(item)).or_default() += 1;
    }
    totals
}

fn metadata(item: &CatalogItem) -> Value {
    let collection = packages::PACKS
        .iter()
        .find(|pack| pack.ids.contains(&item.id))
        .map(|pack| &pack.name);
    let kind = match item.opening_kind() {
        Some(crate::model::OpeningKind::Door) => "door",
        Some(crate::model::OpeningKind::Window) => "window",
        None => "item",
    };
    json!({"asset":item.id,"name":item.name,"source":origin(item),"collection":collection,
        "room":item.room,"category":item.category,"kind":kind,
        "width":item.width,"depth":item.depth,"height":item.height})
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    /// Space-separated words matched against name, ID, category, room and collection.
    query: Option<String>,
    source: Option<Source>,
    room: Option<String>,
    category: Option<String>,
    max_width: Option<f64>,
    max_depth: Option<f64>,
    offset: Option<usize>,
    /// 1–50, default 15.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Asset {
    asset: String,
    /// Attach the catalogue thumbnail if available.
    image: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Finishes {
    /// Filter by texture ID, name or family.
    query: Option<String>,
    /// Include suggested colour names and RGB triplets.
    palettes: Option<bool>,
}

pub(super) fn page(offset: Option<usize>, limit: Option<usize>) -> Result<(usize, usize), String> {
    let limit = limit.unwrap_or(15);
    if !(1..=50).contains(&limit) {
        return Err("Choose a limit from 1 to 50.".into());
    }
    Ok((offset.unwrap_or_default(), limit))
}

impl Session<'_> {
    pub(super) fn refresh_catalog(&mut self, _: Empty) -> ToolResult {
        if self.libraries.installing() {
            return Err("Wait for the current package installation.".into());
        }
        self.editor.refresh_catalog()?;
        success(json!({"catalogue_loading":true}))
    }

    pub(super) fn search_catalog(&self, args: Search) -> ToolResult {
        if self.editor.import_busy() {
            return Err(
                "Restoring libraries. Retry when get_state.catalogue_loading is false.".into(),
            );
        }
        let (offset, limit) = page(args.offset, args.limit)?;
        let query = args.query.unwrap_or_default().to_lowercase();
        let mut items: Vec<_> = self
            .catalog
            .items
            .iter()
            .filter(|item| {
                if args.source.is_some_and(|s| s != origin(item))
                    || args
                        .room
                        .as_ref()
                        .is_some_and(|s| !item.room.eq_ignore_ascii_case(s))
                    || args
                        .category
                        .as_ref()
                        .is_some_and(|s| !item.category.eq_ignore_ascii_case(s))
                    || args.max_width.is_some_and(|w| item.width > w)
                    || args.max_depth.is_some_and(|d| item.depth > d)
                {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let collection = packages::PACKS
                    .iter()
                    .find(|pack| pack.ids.contains(&item.id))
                    .map_or("", |pack| pack.name.as_str());
                let words = format!(
                    "{} {} {} {} {} {}",
                    item.name, item.id, item.room, item.category, item.creator, collection
                )
                .to_lowercase();
                query.split_whitespace().all(|word| words.contains(word))
            })
            .collect();
        items.sort_by_cached_key(|i| {
            let name = i.name.to_lowercase();
            (
                !i.id.eq_ignore_ascii_case(&query),
                !name.contains(&query),
                name,
                &i.id,
            )
        });
        let page: Vec<_> = items
            .iter()
            .skip(offset)
            .take(limit)
            .map(|i| metadata(i))
            .collect();
        let next = offset.saturating_add(page.len());
        success(
            json!({"items":page, "total":items.len(),"next_offset":(next<items.len()).then_some(next)}),
        )
    }

    pub(super) fn get_asset(&self, args: Asset) -> ToolResult {
        let item = self
            .catalog
            .get(&args.asset)
            .ok_or("Unknown asset. Check search_catalog for installed IDs.")?;
        let mut data = metadata(item);
        data["creator"] = json!(item.creator);
        data["license"] = json!(item.license);
        data["mesh_parts"] = json!(item.model.len());
        data["geometry"] = json!(if !item.id.contains(':') {
            "procedural"
        } else if !item.model.is_empty() {
            "loaded"
        } else if self.libraries.unavailable.contains_key(&item.id) {
            "unavailable"
        } else {
            "on_demand"
        });
        if !item.id.contains(':') || !item.model.is_empty() {
            data["slots"] = json!(
                finishes::furniture_slots(item)
                    .iter()
                    .map(|s| json!({"key":s.key,"name":s.name}))
                    .collect::<Vec<_>>()
            );
        }
        let thumbnail = item
            .preview
            .as_deref()
            .or_else(|| packages::preview(&item.id));
        data["has_preview"] = json!(thumbnail.is_some());
        if args.image == Some(true)
            && let Some(bytes) = thumbnail
        {
            let image = image::load_from_memory(bytes)
                .map_err(|e| format!("Invalid asset preview: {e}"))?
                .thumbnail(384, 384);
            return output::image_result(
                data,
                &crate::storage::encode_png(&image.to_rgba8()),
                "image/png",
            );
        }
        success(data)
    }

    pub(super) fn list_finishes(&self, args: Finishes) -> ToolResult {
        let q = args.query.unwrap_or_default().to_lowercase();
        let mut textures = vec![];
        for t in finishes::TEXTURES.iter() {
            if !format!("{} {} {}", t.id, t.name, t.family)
                .to_lowercase()
                .contains(&q)
            {
                continue;
            }
            let mut item = json!({"texture":t.id,"name":t.name,"family":t.family,"rgb":t.colour});
            if args.palettes.unwrap_or(false) {
                item["palette"] = json!(
                    finishes::palette(t)
                        .iter()
                        .map(|(name, rgb)| (name, finishes::rgb(*rgb)))
                        .collect::<BTreeMap<_, _>>()
                );
            }
            textures.push(item);
        }
        success(json!({"textures":textures}))
    }
}
