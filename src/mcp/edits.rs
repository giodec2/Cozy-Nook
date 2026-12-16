//! Evaluate a set of edits on a detached project. The editor sees one validated Undo step.
use super::*;
use crate::{
    editing,
    editor::Tool as EditorTool,
    model::{NewLevel, Opening, OpeningKind, Point, Project},
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    /// Ordered, atomic operations, maximum 100. Coordinates [x,y] in metres.
    operations: Vec<Edit>,
    /// Use the revision from get_state to reject stale object/room IDs.
    expected_revision: Option<u64>,
    /// Validate and return proposed IDs without changing the open plan.
    preview: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Edit {
    /// Apply a finish to an exact slot from inspect_object. Omit finish to restore the original.
    Paint {
        target: String,
        slot: String,
        finish: Option<Surface>,
    },
    /// Add or edit the automatic roof. pitch 0–65 degrees, overhang 0–3 m. enabled=false removes it.
    Roof {
        enabled: Option<bool>,
        kind: Option<crate::roof::Kind>,
        pitch: Option<f64>,
        overhang: Option<f64>,
        turn: Option<bool>,
        finish: Option<Surface>,
    },
    /// Set solar time (0–24 hours) or one of Dawn, Day, Golden, Dusk, Night. Sun azimuth is in degrees.
    Environment {
        time_of_day: Option<f32>,
        preset: Option<String>,
        sun_azimuth: Option<f32>,
        ground: Option<crate::lighting::GroundStyle>,
        ceilings: Option<bool>,
        baseboards: Option<bool>,
        crown_molding: Option<bool>,
        lights_on: Option<bool>,
    },
    /// Centre of a catalogue piece. Rotation is clockwise in degrees. Place stairs on the lower floor after adding an upper floor.
    Place {
        asset: String,
        position: [f64; 2],
        rotation: Option<f64>,
        width: Option<f64>,
        depth: Option<f64>,
        height: Option<f64>,
        elevation: Option<f64>,
        name: Option<String>,
    },
    /// Absolute transform in metres and degrees. Elevation is clearance under the piece.
    SetItem {
        id: u64,
        position: Option<[f64; 2]>,
        rotation: Option<f64>,
        width: Option<f64>,
        depth: Option<f64>,
        height: Option<f64>,
        elevation: Option<f64>,
        name: Option<String>,
        pitch: Option<f32>,
        roll: Option<f32>,
        mirror_x: Option<bool>,
        mirror_y: Option<bool>,
        color: Option<[u8; 3]>,
    },
    /// Change the settings of a placed light. Intensity 0–5, warmth 1800–6500 K.
    Lamp {
        id: u64,
        enabled: Option<bool>,
        intensity: Option<f32>,
        warmth: Option<f32>,
    },
    /// Configure an existing stair flight. Height follows floor rise.
    Stairs {
        id: u64,
        steps: Option<u8>,
        rails: Option<crate::building::Rails>,
    },
    /// Align furniture along an axis or distribute it with equal edge gaps.
    Arrange {
        targets: Vec<String>,
        axis: Axis,
        action: crate::alignment::Arrange,
    },
    /// Translate targets by [dx,dy]. Rooms carry their contents, wall junctions stay connected.
    Move {
        targets: Vec<String>,
        delta: [f64; 2],
    },
    /// Duplicate targets. The editor places copied rooms to the right of the plan.
    Duplicate {
        targets: Vec<String>,
        delta: Option<[f64; 2]>,
    },
    /// Remove objects or rooms with contents and unshared walls.
    Delete {
        targets: Vec<String>,
    },
    /// Fence or hedge endpoints, otherwise two opposite corners.
    AddSite {
        kind: crate::site::Kind,
        a: [f64; 2],
        b: [f64; 2],
        height: Option<f64>,
    },
    RenameProject {
        name: String,
    },
    /// Append an upper floor and make it active. Shell copies walls, rooms and openings.
    AddFloor {
        name: Option<String>,
        source: Option<NewLevel>,
    },
    /// Switch context for subsequent operations. Zero is ground.
    UseFloor {
        floor: usize,
    },
    SetFloor {
        name: Option<String>,
        wall_height: Option<f64>,
    },
    /// Remove an upper floor and its contents.
    RemoveFloor {
        floor: usize,
    },
    /// Draw a free wall between centreline endpoints. Connect dividers to the centre of existing walls.
    AddWall {
        a: [f64; 2],
        b: [f64; 2],
        thickness: Option<f64>,
        height: Option<f64>,
        color: Option<[u8; 3]>,
    },
    /// Move joined endpoints and their neighbours, or edit the wall finish colour and size.
    SetWall {
        id: u64,
        a: Option<[f64; 2]>,
        b: Option<[f64; 2]>,
        thickness: Option<f64>,
        height: Option<f64>,
        color: Option<[u8; 3]>,
    },
    /// Resize a rectangular room to clear [width,depth] or change its name and colours.
    SetRoom {
        room: String,
        name: Option<String>,
        inside_size: Option<[f64; 2]>,
        floor_color: Option<[u8; 3]>,
        ceiling_color: Option<[u8; 3]>,
    },
    /// Opening centre offset in metres from the host wall's a endpoint. Omit asset for a native door or window.
    AddOpening {
        kind: OpeningKind,
        wall: u64,
        offset: f64,
        asset: Option<String>,
        width: Option<f64>,
        height: Option<f64>,
        sill: Option<f64>,
        hinge_right: Option<bool>,
        reverse_swing: Option<bool>,
        angle: Option<f64>,
    },
    /// Adjust an opening, its host or swing angle in degrees.
    SetOpening {
        id: u64,
        wall: Option<u64>,
        offset: Option<f64>,
        width: Option<f64>,
        height: Option<f64>,
        sill: Option<f64>,
        hinge_right: Option<bool>,
        reverse_swing: Option<bool>,
        angle: Option<f64>,
    },
    /// Opposite wall-centre corners. Adjacent rooms share the same coordinates.
    AddRoom {
        a: [f64; 2],
        b: [f64; 2],
        name: Option<String>,
        /// Use interior corners instead of wall centres.
        inside: Option<bool>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Surface {
    texture: String,
    color: Option<[u8; 3]>,
    sheen: Option<crate::finishes::Sheen>,
}

impl Surface {
    fn finish(self) -> crate::finishes::Finish {
        crate::finishes::Finish {
            texture: self.texture,
            colour: self.color,
            sheen: self.sheen.unwrap_or_default(),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Axis {
    X,
    Y,
}

fn point([x, y]: [f64; 2]) -> Result<Point, String> {
    if x.abs() > 100_000. || y.abs() > 100_000. {
        return Err("Use plan coordinates within 100,000 m.".into());
    }
    Ok(Point::new(x, y))
}

fn assign<T>(to: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *to = value;
    }
}

fn insert(p: &mut Project, item: crate::model::Furniture) -> Value {
    let id = item.id;
    p.furniture.push(item);
    json!({"id":id,"target":format!("item:{id}")})
}

fn group(
    p: &Project,
    rooms: &[crate::model::RoomFace],
    targets: &[String],
) -> Result<Vec<crate::editor::Selection>, String> {
    if targets.is_empty() {
        return Err("Specify at least one target from inspect_floor.".into());
    }
    inspect::resolve_many(p, rooms, targets)
}

impl Edit {
    fn apply(self, p: &mut Project, catalog: &Catalog) -> Result<Value, String> {
        match self {
            Self::Paint {
                target,
                slot,
                finish,
            } => {
                let id = inspect::resolve(p, &p.faces(), &target)?;
                if !crate::finishes::slots(p, catalog, id)
                    .iter()
                    .any(|s| s.key == slot)
                {
                    return Err("This slot is not paintable. Wait for models_loading to finish and check inspect_object.slots.".into());
                }
                p.paint(id, &slot, finish.map(Surface::finish))?;
                Ok(json!({"target":target,"slot":slot}))
            }
            Self::Roof {
                enabled,
                kind,
                pitch,
                overhang,
                turn,
                finish,
            } => {
                if enabled == Some(false) {
                    p.roof = None;
                } else {
                    let roof = p.roof.get_or_insert_default();
                    assign(&mut roof.kind, kind);
                    assign(&mut roof.pitch, pitch);
                    assign(&mut roof.overhang, overhang);
                    assign(&mut roof.turn, turn);
                    assign(&mut roof.finish, finish.map(Surface::finish));
                }
                Ok(json!({"roof":p.roof}))
            }
            Self::Environment {
                time_of_day,
                preset,
                sun_azimuth,
                ground,
                ceilings,
                baseboards,
                crown_molding,
                lights_on,
            } => {
                let env = &mut p.environment;
                if let Some(preset) = preset {
                    if time_of_day.is_some() {
                        return Err("Use preset or time_of_day, not both.".into());
                    }
                    env.time_of_day = crate::lighting::TIME_PRESETS
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case(&preset))
                        .ok_or("Choose Dawn, Day, Golden, Dusk or Night.")?
                        .1;
                }
                assign(&mut env.time_of_day, time_of_day);
                assign(&mut env.sun_azimuth, sun_azimuth);
                assign(&mut env.ground, ground);
                assign(&mut env.ceilings, ceilings);
                assign(&mut env.baseboards, baseboards);
                assign(&mut env.crown_molding, crown_molding);
                assign(&mut env.lights_on, lights_on);
                Ok(json!(env))
            }
            Self::Place {
                asset,
                position,
                rotation,
                width,
                depth,
                height,
                elevation,
                name,
            } => {
                let model = catalog
                    .get(&asset)
                    .ok_or("Unknown asset. Use search_catalog for installed IDs.")?;
                if model.opening_kind().is_some() {
                    return Err("Use add_opening with a host wall for this asset.".into());
                }
                let mut item = crate::plan::piece(
                    model,
                    p.next_id(),
                    point(position)?,
                    (rotation.unwrap_or_default() % 360.).to_radians(),
                );
                assign(&mut item.width, width);
                assign(&mut item.depth, depth);
                assign(&mut item.height, height);
                assign(&mut item.elevation, elevation);
                assign(&mut item.name, name);
                Ok(insert(p, item))
            }
            Self::SetItem {
                id,
                position,
                rotation,
                width,
                depth,
                height,
                elevation,
                name,
                pitch,
                roll,
                mirror_x,
                mirror_y,
                color,
            } => {
                let f = p
                    .furniture
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or("Unknown item ID.")?;
                assign(&mut f.position, position.map(point).transpose()?);
                assign(&mut f.rotation, rotation.map(|d| (d % 360.).to_radians()));
                assign(&mut f.width, width);
                assign(&mut f.depth, depth);
                assign(&mut f.height, height);
                assign(&mut f.elevation, elevation);
                assign(&mut f.name, name);
                assign(&mut f.pose.pitch, pitch.map(|d| (d % 360.).to_radians()));
                assign(&mut f.pose.roll, roll.map(|d| (d % 360.).to_radians()));
                assign(&mut f.pose.mirror_x, mirror_x);
                assign(&mut f.pose.mirror_y, mirror_y);
                assign(&mut f.color, color);
                Ok(json!({"target":format!("item:{id}")}))
            }
            Self::Lamp {
                id,
                enabled,
                intensity,
                warmth,
            } => {
                let f = p
                    .furniture
                    .iter_mut()
                    .find(|f| f.id == id)
                    .ok_or("Unknown item ID.")?;
                let mut cfg = crate::lighting::effective_lamp(f, catalog.get(&f.asset))
                    .ok_or("This item is not a lamp.")?;
                assign(&mut cfg.enabled, enabled);
                assign(&mut cfg.intensity, intensity);
                assign(&mut cfg.warmth, warmth);
                f.light = Some(cfg);
                Ok(json!(cfg))
            }
            Self::Stairs { id, steps, rails } => {
                let f = p
                    .furniture
                    .iter_mut()
                    .find(|f| f.id == id && f.asset == crate::building::STAIRS)
                    .ok_or("Unknown stair flight.")?;
                let settings = f.stairs.get_or_insert_default();
                if let Some(n) = steps {
                    settings.steps = Some(n);
                }
                assign(&mut settings.rails, rails);
                Ok(json!(settings))
            }
            Self::AddSite { kind, a, b, height } => {
                let mut f = kind
                    .between(p.next_id(), point(a)?, point(b)?)
                    .ok_or("Invalid site element size. Use sides up to 100 m.")?;
                assign(&mut f.height, height);
                if kind.on_ground() && p.environment.ground == crate::lighting::GroundStyle::Studio
                {
                    p.environment.ground = crate::lighting::GroundStyle::Grass;
                }
                Ok(insert(p, f))
            }
            Self::Arrange {
                targets,
                axis,
                action,
            } => {
                let ids = group(p, &p.faces(), &targets)?;
                if !ids
                    .iter()
                    .all(|id| matches!(id, crate::editor::Selection::Furniture(_)))
                {
                    return Err("Only item targets can be aligned.".into());
                }
                crate::alignment::arrange(p, &ids, matches!(axis, Axis::X), action)?;
                Ok(json!({"arranged":ids.len()}))
            }
            Self::Move { targets, delta } => {
                let shift = point(delta)?;
                let rooms = p.faces();
                let selection = group(p, &rooms, &targets)?;
                if shift != Point::default() {
                    let mut ids = editing::members(p, &rooms, &selection, false)?;
                    *p = if let Some(group) =
                        editing::RoomMove::prepare(p, &rooms, &selection, &mut ids)
                    {
                        group.translate(p, &ids, shift)?.0
                    } else {
                        editing::moved(p, &ids, editing::Handle::Body, Point::default(), shift, 0.)?
                    };
                }
                Ok(json!({"moved":selection.len()}))
            }
            Self::Duplicate { targets, delta } => {
                let rooms = p.faces();
                let ids = group(p, &rooms, &targets)?;
                let originals = p.clone();
                let copies = editing::paste(
                    p,
                    &originals,
                    &rooms,
                    &ids,
                    point(delta.unwrap_or([0.3, 0.3]))?,
                    None,
                )?;
                Ok(json!({"targets":copies.into_iter().map(inspect::target).collect::<Vec<_>>()}))
            }
            Self::Delete { targets } => {
                let rooms = p.faces();
                let ids = group(p, &rooms, &targets)?;
                editing::remove(p, &rooms, &ids)?;
                Ok(json!({"deleted":ids.len()}))
            }
            Self::RenameProject { name } => {
                p.name = name.trim().to_owned();
                Ok(json!({"name":p.name}))
            }
            Self::AddFloor { name, source } => {
                p.add_level(source.unwrap_or(NewLevel::Empty))?;
                if let Some(name) = name {
                    p.level_name = name;
                }
                Ok(json!({"name":p.level_label(p.active)}))
            }
            Self::UseFloor { floor } => {
                if floor >= p.level_count() {
                    return Err("Unknown floor. Ground is 0.".into());
                }
                p.active = floor;
                Ok(json!({"name":p.level_label(floor)}))
            }
            Self::SetFloor { name, wall_height } => {
                if let Some(name) = name {
                    p.level_name = name;
                }
                if let Some(h) = wall_height {
                    p.new_wall_height = Some(h);
                    for w in &mut p.walls {
                        w.height = h;
                    }
                }
                Ok(json!({"name":p.level_label(p.active),"wall_height":p.wall_height()}))
            }
            Self::RemoveFloor { floor } => {
                if floor >= p.level_count() {
                    return Err("No such floor.".into());
                }
                p.active = floor;
                p.remove_level()?;
                Ok(json!({"removed":floor}))
            }
            Self::AddWall {
                a,
                b,
                thickness,
                height,
                color,
            } => {
                let first = p.walls.len();
                p.add_wall(point(a)?, point(b)?)
                    .ok_or("Invalid or already covered wall segment.")?;
                for w in &mut p.walls[first..] {
                    assign(&mut w.thickness, thickness);
                    assign(&mut w.height, height);
                    assign(&mut w.color, color);
                }
                Ok(json!({"wall_ids":p.walls[first..].iter().map(|w|w.id).collect::<Vec<_>>()}))
            }
            Self::SetWall {
                id,
                a,
                b,
                thickness,
                height,
                color,
            } => {
                let i = p
                    .walls
                    .iter()
                    .position(|w| w.id == id)
                    .ok_or("Unknown wall ID.")?;
                if a.is_some() || b.is_some() {
                    let wall = p.walls[i].clone();
                    let a = a.map(point).transpose()?.unwrap_or(wall.a);
                    let b = b.map(point).transpose()?.unwrap_or(wall.b);
                    editing::reshape(p, &[(wall, a, b)])?;
                }
                let w = &mut p.walls[i];
                assign(&mut w.thickness, thickness);
                assign(&mut w.height, height);
                assign(&mut w.color, color);
                Ok(json!({"target":format!("wall:{id}")}))
            }
            Self::SetRoom {
                room,
                name,
                inside_size,
                floor_color,
                ceiling_color,
            } => {
                let mut rooms = p.faces();
                let mut i = inspect::room_index(p, &rooms, &room)?;
                if let Some(size) = inside_size {
                    let probe =
                        editing::resize_room(p, &rooms, i, point(size)?, rooms[i].interior())?;
                    rooms = p.faces();
                    i = rooms
                        .iter()
                        .position(|r| r.contains(probe))
                        .ok_or("Resized room is no longer enclosed.")?;
                }
                let style = p.room_style_mut(&rooms[i], i);
                assign(&mut style.name, name);
                assign(&mut style.floor, floor_color);
                assign(&mut style.ceiling, ceiling_color);
                Ok(json!({"target":format!("room:{}",i+1),"name":style.name}))
            }
            Self::AddOpening {
                kind,
                wall,
                offset,
                asset,
                width,
                height,
                sill,
                hinge_right,
                reverse_swing,
                angle,
            } => {
                let host = p
                    .walls
                    .iter()
                    .find(|w| w.id == wall)
                    .ok_or("Unknown host wall ID.")?;
                let model = asset
                    .as_deref()
                    .map(|key| {
                        catalog
                            .get(key)
                            .ok_or("Asset is not installed. Use search_catalog.")
                    })
                    .transpose()?;
                if model.is_some_and(|item| item.opening_kind() != Some(kind)) {
                    return Err("Asset does not match the door or window type.".into());
                }
                let id = p.next_id();
                let mut opening = Opening::on_wall(host, id, offset, kind, model, [width, height]);
                assign(&mut opening.sill, sill);
                assign(&mut opening.hinge_right, hinge_right);
                assign(&mut opening.reverse_swing, reverse_swing);
                assign(&mut opening.angle, angle);
                p.openings.push(opening);
                Ok(json!({"id":id,"target":format!("opening:{id}")}))
            }
            Self::SetOpening {
                id,
                wall,
                offset,
                width,
                height,
                sill,
                hinge_right,
                reverse_swing,
                angle,
            } => {
                let o = p
                    .openings
                    .iter_mut()
                    .find(|o| o.id == id)
                    .ok_or("Unknown opening ID.")?;
                assign(&mut o.wall, wall);
                assign(&mut o.offset, offset);
                assign(&mut o.width, width);
                assign(&mut o.height, height);
                assign(&mut o.sill, sill);
                assign(&mut o.hinge_right, hinge_right);
                assign(&mut o.reverse_swing, reverse_swing);
                assign(&mut o.angle, angle);
                Ok(json!({"target":format!("opening:{id}")}))
            }
            Self::AddRoom { a, b, name, inside } => {
                let (a, b) = (point(a)?, point(b)?);
                let first = p.walls.len();
                let corners = if inside.unwrap_or(false) {
                    p.room_outline(a, b, None)
                        .ok_or("Check the interior room dimensions.")?
                        .0
                } else {
                    let top = a.y.min(b.y);
                    let left = a.x.min(b.x);
                    let bottom = a.y.max(b.y);
                    let right = a.x.max(b.x);
                    [
                        Point::new(left, top),
                        Point::new(right, top),
                        Point::new(right, bottom),
                        Point::new(left, bottom),
                    ]
                };
                if !p.add_outline(corners) {
                    return Err("No room added. Check dimensions and existing walls.".into());
                }
                let faces = p.faces();
                let (idx, room) = faces
                    .iter()
                    .enumerate()
                    .find(|(_, r)| {
                        corners
                            .iter()
                            .all(|corner| r.perimeter.iter().any(|pt| pt.dist(*corner) < 1e-5))
                    })
                    .ok_or("No single room spans those corners. Check intersecting walls.")?;
                if faces.iter().enumerate().any(|(i, r)| {
                    i != idx && (r.contains(room.interior()) || room.contains(r.interior()))
                }) {
                    return Err(
                        "Nested rooms would overlap. Join partitions to the existing walls.".into(),
                    );
                }
                if room
                    .rectangular_size()
                    .is_none_or(|size| size.x.min(size.y) < 0.35 - 1e-6)
                {
                    return Err("Leave at least 0.35 m of clear space in each direction.".into());
                }
                if let Some(name) = name {
                    p.room_style_mut(room, idx).name = name;
                }
                Ok(
                    json!({"target":format!("room:{}",idx+1),"wall_ids":p.walls[first..].iter().map(|w|w.id).collect::<Vec<_>>(),
                    "area":room.area()}),
                )
            }
        }
    }
}

impl Session<'_> {
    pub(super) fn apply_edits(&mut self, batch: Batch) -> ToolResult {
        self.check_revision(batch.expected_revision)?;
        if !(1..=100).contains(&batch.operations.len()) {
            return Err("Supply 1 to 100 operations.".into());
        }
        let only_navigation = batch
            .operations
            .iter()
            .all(|op| matches!(op, Edit::UseFloor { .. }));
        let mut next = self.editor.project.clone();
        let mut results = Vec::new();
        for (i, op) in batch.operations.into_iter().enumerate() {
            let result = op
                .apply(&mut next, self.catalog)
                .and_then(|result| {
                    next.fit_stairs();
                    next.validate()?;
                    Ok(result)
                })
                .map_err(|why| format!("Operation {} failed. Nothing applied. {why}", i + 1))?;
            results.push(json!({"floor":next.active, "result":result}));
        }
        let preview = batch.preview.unwrap_or(false);
        let changed = next != self.editor.project;
        if changed && !preview && only_navigation {
            self.editor.switch_level(next.active);
            self.fit_scene();
        } else if changed && !preview {
            let fit = self.editor.project.bounds().is_none();
            let topology_changed = next.walls != self.editor.project.walls;
            if !self.editor.edit(|p| {
                *p = next;
                Ok(())
            }) {
                return Err("Editor rejected the edit.".into());
            }
            self.editor.set_tool(EditorTool::Select);
            if topology_changed {
                self.editor.select(None);
            }
            self.after_edit();
            if fit {
                self.editor.fit_plan = true;
            }
            self.editor.notify(
                format!("MCP · {} edits applied · Undo to revert", results.len()),
                false,
            );
        }
        success(
            json!({"revision":self.editor.revision,"applied":changed && !preview,"preview":preview,"results":results}),
        )
    }
}
