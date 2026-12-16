use super::*;
use crate::{
    editing,
    editor::{Selection, Tool as EditorTool},
    finishes,
    model::{Point, Project, RoomFace, Storey},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    /// Defaults to the active floor. Reading another floor does not switch the editor.
    floor: Option<usize>,
    /// Optional room name or room:N to filter its walls, openings and contents.
    room: Option<String>,
    /// Include a floor-plan PNG showing all footprints.
    image: Option<bool>,
    /// Start at this offset in each of the four lists. Follow next_offset.
    offset: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Find {
    /// Words matched against the placed name, model name, ID and category.
    query: Option<String>,
    /// Exact model ID from search_catalog.
    asset: Option<String>,
    source: Option<catalogue::Source>,
    /// Omit to search all floors without switching the editor.
    floor: Option<usize>,
    offset: Option<usize>,
    /// 1–50, default 15.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Select {
    floor: Option<usize>,
    /// Use names of unique rooms or targets from inspect_floor (room:1, wall:2, opening:5, item:6). Empty clears the selection.
    targets: Vec<String>,
    expected_revision: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Object {
    floor: Option<usize>,
    target: String,
}

pub(super) fn target(id: Selection) -> String {
    match id {
        Selection::Room(i) => format!("room:{}", i + 1),
        Selection::Wall(id) => format!("wall:{id}"),
        Selection::Opening(id) => format!("opening:{id}"),
        Selection::Furniture(id) => format!("item:{id}"),
    }
}

fn room_name(p: &Storey, room: &RoomFace, i: usize) -> String {
    p.style(room)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| format!("Room {}", i + 1))
}

pub(super) fn room_index(p: &Storey, rooms: &[RoomFace], key: &str) -> Result<usize, String> {
    if let Some(n) = key
        .strip_prefix("room:")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return n
            .checked_sub(1)
            .filter(|i| *i < rooms.len())
            .ok_or_else(|| "Unknown room. Read inspect_floor.".into());
    }
    let key = key.trim().to_lowercase();
    let mut matching = rooms
        .iter()
        .enumerate()
        .filter(|(i, r)| room_name(p, r, *i).to_lowercase() == key);
    let index = matching
        .next()
        .ok_or("Unknown room. Use its name or room:N from inspect_floor.")?
        .0;
    if matching.next().is_some() {
        return Err("Ambiguous room name. Use room:N from inspect_floor.".into());
    }
    Ok(index)
}

pub(super) fn resolve(p: &Storey, rooms: &[RoomFace], key: &str) -> Result<Selection, String> {
    if let Some((kind, n)) = key.split_once(':')
        && let Ok(id) = n.parse::<u64>()
    {
        return match kind {
            "wall" if p.walls.iter().any(|w| w.id == id) => Ok(Selection::Wall(id)),
            "opening" if p.openings.iter().any(|o| o.id == id) => Ok(Selection::Opening(id)),
            "item" if p.furniture.iter().any(|f| f.id == id) => Ok(Selection::Furniture(id)),
            "room" => room_index(p, rooms, key).map(Selection::Room),
            _ => Err(format!(
                "Unknown target {key}. Read inspect_floor on this floor."
            )),
        };
    }
    room_index(p, rooms, key).map(Selection::Room)
}

pub(super) fn resolve_many(
    p: &Storey,
    rooms: &[RoomFace],
    targets: &[String],
) -> Result<Vec<Selection>, String> {
    if targets.len() > 1024 {
        return Err("Use at most 1024 targets per action.".into());
    }
    let mut ids = targets
        .iter()
        .map(|t| resolve(p, rooms, t))
        .collect::<Result<Vec<_>, _>>()?;
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

fn xy(p: Point) -> [f64; 2] {
    [p.x, p.y]
}

pub(super) fn room_summary(p: &Storey, room: &RoomFace, i: usize, area: f64) -> Value {
    json!({"target":target(Selection::Room(i)), "name":room_name(p,room,i),"area":area,
           "inside_point":xy(room.interior()),"inside_size":room.rectangular_size().map(xy)})
}

fn wall_data(w: &crate::model::Wall) -> Value {
    json!({"target":target(Selection::Wall(w.id)), "id":w.id,"a":xy(w.a),"b":xy(w.b),
        "thickness":w.thickness,"height":w.height,"length":w.length(),"color":w.color})
}

fn opening_data(p: &Storey, o: &crate::model::Opening, catalog: &Catalog) -> Value {
    let center = p
        .walls
        .iter()
        .find(|w| w.id == o.wall)
        .map(|w| xy(w.point_at(o.offset)));
    let model = o.model.as_deref().and_then(|id| catalog.get(id));
    json!({"asset_name":model.map(|m|&m.name),"source":model.map(catalogue::origin),
        "target":target(Selection::Opening(o.id)),"id":o.id,"wall":o.wall,"offset":o.offset,
        "position":center,"asset":o.model,"kind":o.kind,"width":o.width,"height":o.height,"sill":o.sill,
        "hinge_right":o.hinge_right,"reverse_swing":o.reverse_swing,"angle":o.angle})
}

fn item_data(
    f: &crate::model::Furniture,
    catalog: &Catalog,
    level: &Storey,
    rooms: &[RoomFace],
) -> Value {
    let asset = catalog.get(&f.asset);
    let room = rooms.iter().position(|r| r.contains(f.position));
    let status = if f.site().is_some() || !f.asset.contains(':') {
        "procedural"
    } else if asset.is_none() {
        "missing"
    } else if asset.is_some_and(|a| a.model.is_empty()) {
        "unloaded"
    } else {
        "loaded"
    };
    json!({"asset_name":asset.map(|a|&a.name),"source":asset.map(catalogue::origin),
        "category":asset.map(|a|&a.category),
        "room":room.map(|i| room_name(level, &rooms[i], i)),
        "room_target":room.map(|i| target(Selection::Room(i))),
        "target":target(Selection::Furniture(f.id)),"id":f.id,"asset":f.asset,"name":f.name,
        "position":xy(f.position),"rotation":f.rotation.to_degrees(),"elevation":f.elevation,
        "width":f.width,"depth":f.depth,"height":f.height,"geometry":status})
}

impl Session<'_> {
    pub(super) fn floor_index(&self, floor: Option<usize>) -> Result<usize, String> {
        if self.editor.screen != Screen::Editor {
            return Err("Open a plan first.".into());
        }
        let p = &self.editor.project;
        let i = floor.unwrap_or(p.active);
        if i >= p.level_count() {
            return Err("No such floor. Ground is 0.".into());
        }
        Ok(i)
    }

    fn floor_copy(&self, floor: Option<usize>) -> Result<Project, String> {
        let mut p = self.editor.project.clone();
        p.active = self.floor_index(floor)?;
        Ok(p)
    }

    pub(super) fn find_items(&self, args: Find) -> ToolResult {
        self.floor_index(args.floor)?;
        let query = args.query.unwrap_or_default().to_lowercase();
        let asset = args.asset.as_deref().map(crate::catalog::canonical_id);
        let (offset, limit) = catalogue::page(args.offset, args.limit)?;
        let mut items = Vec::new();
        let mut total = 0;
        for (floor, level) in self.editor.project.levels().enumerate() {
            if args.floor.is_some_and(|i| i != floor) {
                continue;
            }
            let mut rooms = None;
            for f in &level.furniture {
                let model = self.catalog.get(&f.asset);
                if asset
                    .as_ref()
                    .is_some_and(|key| *key != crate::catalog::canonical_id(&f.asset))
                    || args
                        .source
                        .is_some_and(|s| model.map(catalogue::origin) != Some(s))
                {
                    continue;
                }
                if !query.is_empty() {
                    let words = format!(
                        "{} {} {} {}",
                        f.name,
                        f.asset,
                        model.map_or("", |m| &m.name),
                        model.map_or("", |m| &m.category)
                    )
                    .to_lowercase();
                    if !query.split_whitespace().all(|word| words.contains(word)) {
                        continue;
                    }
                }
                if total >= offset && items.len() < limit {
                    let rooms = rooms.get_or_insert_with(|| level.faces());
                    let mut data = item_data(f, self.catalog, level, rooms);
                    data["floor"] = json!(floor);
                    items.push(data);
                }
                total += 1;
            }
        }
        let next = offset.saturating_add(items.len());
        success(
            json!({"revision":self.editor.revision,"items":items,"total":total,
            "next_offset":(next<total).then_some(next)}),
        )
    }

    pub(super) fn inspect_floor(&self, args: Inspect) -> ToolResult {
        let p = self.floor_copy(args.floor)?;
        let rooms = p.faces();
        let areas = p.floor_areas(p.active, &rooms);
        let filter = args.room.map(|s| room_index(&p, &rooms, &s)).transpose()?;
        let room = filter.map(|i| &rooms[i]);
        let offset = args.offset.unwrap_or_default();
        let mut more = false;
        const PAGE: usize = 50;
        let mut page = |items: &mut dyn Iterator<Item = Value>| {
            let mut rows = items.skip(offset).take(PAGE + 1).collect::<Vec<_>>();
            more |= rows.len() > PAGE;
            rows.truncate(PAGE);
            rows
        };
        let details = page(
            &mut rooms
                .iter()
                .enumerate()
                .filter(|(i, _)| filter.is_none_or(|f| f == *i))
                .map(|(i, r)| {
                    let mut data = room_summary(&p, r, i, areas[i]);
                    data["polygon"] = json!(r.polygon.iter().copied().map(xy).collect::<Vec<_>>());
                    data["wall_ids"] = json!(
                        p.walls
                            .iter()
                            .filter(|w| editing::boundary_of(w, r))
                            .map(|w| w.id)
                            .collect::<Vec<_>>()
                    );
                    data
                }),
        );
        let walls = page(
            &mut p
                .walls
                .iter()
                .filter(|w| room.is_none_or(|r| editing::boundary_of(w, r)))
                .map(wall_data),
        );
        let openings = page(
            &mut p
                .openings
                .iter()
                .filter(|o| {
                    room.is_none_or(|r| {
                        p.walls
                            .iter()
                            .any(|w| w.id == o.wall && editing::opening_on_boundary(w, o.offset, r))
                    })
                })
                .map(|o| opening_data(&p, o, self.catalog)),
        );
        let items = page(
            &mut p
                .furniture
                .iter()
                .filter(|f| room.is_none_or(|r| r.contains(f.position)))
                .map(|f| item_data(f, self.catalog, &p, &rooms)),
        );
        let next = offset.saturating_add(PAGE);
        let data = json!({"revision":self.editor.revision,"floor":p.active,"name":p.level_label(p.active),
            "rooms":details,"walls":walls,"openings":openings,"items":items,"next_offset":more.then_some(next),
            "floor_cutouts":p.apertures(p.active).iter().map(|poly|poly.iter().copied().map(xy).collect::<Vec<_>>()).collect::<Vec<_>>()});
        if args.image.unwrap_or(false) {
            output::image_result(
                data,
                &crate::storage::render_plan_thumbnail(&p),
                "image/png",
            )
        } else {
            success(data)
        }
    }

    pub(super) fn inspect_object(&self, args: Object) -> ToolResult {
        let p = self.floor_copy(args.floor)?;
        let rooms = p.faces();
        let id = resolve(&p, &rooms, &args.target)?;
        let mut data = match id {
            Selection::Room(i) => {
                let mut v = room_summary(&p, &rooms[i], i, p.floor_areas(p.active, &rooms)[i]);
                let style = p.style(&rooms[i]);
                v["floor_color"] = json!(style.map_or(p.floor, |s| s.floor));
                v["ceiling_color"] =
                    json!(style.map_or_else(crate::model::default_ceiling_color, |s| s.ceiling));
                v
            }
            Selection::Wall(id) => wall_data(p.walls.iter().find(|w| w.id == id).unwrap()),
            Selection::Opening(id) => opening_data(
                &p,
                p.openings.iter().find(|o| o.id == id).unwrap(),
                self.catalog,
            ),
            Selection::Furniture(id) => {
                let f = p.furniture.iter().find(|f| f.id == id).unwrap();
                let mut v = item_data(f, self.catalog, &p, &rooms);
                v["pitch"] = json!(f.pose.pitch.to_degrees());
                v["roll"] = json!(f.pose.roll.to_degrees());
                v["mirror_x"] = json!(f.pose.mirror_x);
                v["mirror_y"] = json!(f.pose.mirror_y);
                v["color"] = json!(f.color);
                v["lamp"] = json!(crate::lighting::effective_lamp(
                    f,
                    self.catalog.get(&f.asset)
                ));
                v["footprint"] = json!(f.footprint().into_iter().map(xy).collect::<Vec<_>>());
                if f.asset == crate::building::STAIRS {
                    v["stairs"] = json!(f.stairs.unwrap_or_default());
                }
                v
            }
        };
        data["finishes"] = json!(p.finishes(id));
        data["slots"] = json!(
            finishes::slots(&p, self.catalog, id)
                .iter()
                .map(|s| json!({"key":s.key,"name":s.name}))
                .collect::<Vec<_>>()
        );
        data["floor"] = json!(p.active);
        data["revision"] = json!(self.editor.revision);
        success(data)
    }

    pub(super) fn select_objects(&mut self, args: Select) -> ToolResult {
        self.check_revision(args.expected_revision)?;
        let i = self.floor_index(args.floor)?;
        let level = self.editor.project.level(i);
        let targets = resolve_many(level, &level.faces(), &args.targets)?;
        if self.editor.project.active != i {
            self.editor.switch_level(i);
        }
        self.editor.set_tool(EditorTool::Select);
        self.editor.paint.open = false;
        self.editor.select_many(targets);
        if self.editor.whole_house || self.editor.fit_scene {
            self.editor.whole_house = false;
            self.fit_scene();
        }
        success(json!({"floor":i,"revision":self.editor.revision,
            "selection":self.editor.selected.iter().copied().map(target).collect::<Vec<_>>()}))
    }
}
