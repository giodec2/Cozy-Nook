use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use bevy::prelude::*;
use bevy_egui::egui;

use crate::{
    catalog::{Catalog, ImportedLibrary},
    editing::{self, Handle},
    model::{Furniture, Opening, OpeningKind, Point, Project, RoomFace, RoomStyle, Wall},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    Select,
    Room,
    Wall,
    Door,
    Window,
    Measure,
    Place,
}

impl Tool {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Room => "Draw room",
            Self::Wall => "Draw wall",
            Self::Door => "Add door",
            Self::Window => "Add window",
            Self::Measure => "Measure",
            Self::Place => "Place model",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Select => {
                "Drag an object to move · Drag empty space to box-select · Shift adds to selection"
            }
            Self::Room => "Click two corners · Enter exact inside dimensions in the inspector",
            Self::Wall => "Click a start and end point · Hold Shift to draw freely",
            Self::Door | Self::Window => "Hover over a wall, then click to insert the opening",
            Self::Measure => "Click two points to measure · Esc to clear",
            Self::Place => "Click to place · R rotates · Esc cancels",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Selection {
    Room(usize),
    Wall(u64),
    Opening(u64),
    Furniture(u64),
}

#[derive(Clone, PartialEq)]
pub(crate) enum Object {
    Room(usize, RoomStyle, Option<Point>),
    Wall(Wall),
    Opening(Opening),
    Furniture(Furniture),
}

impl Object {
    pub(crate) fn title(&self) -> &str {
        match self {
            Self::Room(..) => "Room",
            Self::Wall(_) => "Wall",
            Self::Opening(item) => match item.kind {
                OpeningKind::Door => "Door",
                OpeningKind::Window => "Window",
            },
            Self::Furniture(item) => &item.name,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Home,
    Editor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shelf {
    Build,
    Furnish,
    Materials,
}

#[derive(Clone)]
pub(crate) enum Action {
    Home,
    New,
    Example,
    Open,
    OpenLocal(String),
    Quit,
}

#[derive(Clone, Copy)]
pub(crate) struct PlanCamera {
    pub center: Point,
    pub scale: f32,
}

impl Default for PlanCamera {
    fn default() -> Self {
        Self {
            center: Point::new(0.0, 0.0),
            scale: 86.0,
        }
    }
}

type ImportResult = Result<Vec<ImportedLibrary>, String>;

pub(crate) enum Gesture {
    Transform(crate::gizmo::Drag),
    Marquee {
        start: Point,
        end: Point,
        prior: Vec<Selection>,
    },
    Move {
        original: Box<Project>,
        prepared: Box<Project>,
        ids: Vec<Selection>,
        handle: Handle,
        start: Point,
        last: Option<(Point, bool)>,
        issue: Option<String>,
        selected_at_start: Vec<Selection>,
        rooms: Option<editing::RoomMove>,
        room_probes: Vec<Point>,
    },
}

#[derive(Resource)]
pub(crate) struct Editor {
    pub screen: Screen,
    pub project: Project,
    pub rooms: Vec<RoomFace>,
    pub context_room: Option<usize>,
    pub sample: Project,
    pub revision: u64,
    pub tool: Tool,
    pub shelf: Shelf,
    pub selected: Vec<Selection>,
    pub draft: Option<Object>,
    pub start: Option<Point>,
    pub measurement: Option<(Point, Point)>,
    pub camera: PlanCamera,
    pub fit_plan: bool,
    pub fit_scene: bool,
    pub snap: bool,
    pub full_3d: bool,
    pub preview: bool,
    pub placement: Option<String>,
    pub place_rotation: f64,
    pub gesture: Option<Gesture>,
    pub paint: crate::paint_ui::PaintUi,
    pub gizmo_mode: Option<(u64, crate::gizmo::Mode)>,
    clipboard: Option<(Project, Vec<Selection>, u32)>,
    pub top_views: std::collections::HashMap<String, egui::TextureHandle>,
    pub posed_views: std::collections::HashMap<u64, crate::top_view::CachedView>,
    pub name_draft: String,
    pub room_width: f64,
    pub room_depth: f64,
    pub room_exact: bool,
    pub wall_length: f64,
    pub browse: crate::catalog_menu::Browse,
    pub build_page: Option<&'static str>,
    pub build_query: String,
    pub previews: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub status: Option<(String, bool, Instant)>,
    pub confirm: Option<Action>,
    pub shortcuts: bool,
    pub fonts_ready: bool,
    pub quit: bool,
    pub local_id: Option<String>,
    pub library_dirty: bool,
    pub pending_preview_capture: Option<String>,
    pub(crate) filename: Option<PathBuf>,
    saved_revision: u64,
    history: VecDeque<(u64, Project)>,
    future: Vec<(u64, Project)>,
    document_revision: u64,
    sequence: u64,
    imports: Option<Mutex<mpsc::Receiver<ImportResult>>>,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new(Project::demo())
    }
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self {
            screen: Screen::Editor,
            rooms: project.faces(),
            context_room: None,
            sample: project.clone(),
            name_draft: project.name.clone(),
            project,
            revision: 1,
            tool: Tool::Select,
            shelf: Shelf::Build,
            selected: Vec::new(),
            draft: None,
            start: None,
            measurement: None,
            camera: PlanCamera::default(),
            fit_plan: true,
            fit_scene: true,
            snap: true,
            full_3d: false,
            preview: true,
            placement: None,
            place_rotation: 0.0,
            gesture: None,
            paint: Default::default(),
            gizmo_mode: None,
            clipboard: None,
            top_views: Default::default(),
            posed_views: Default::default(),
            room_width: 4.0,
            room_depth: 3.0,
            room_exact: false,
            wall_length: 0.0,
            browse: Default::default(),
            build_page: None,
            build_query: String::new(),
            previews: Default::default(),
            status: None,
            confirm: None,
            shortcuts: false,
            fonts_ready: false,
            quit: false,
            local_id: None,
            library_dirty: true,
            pending_preview_capture: None,
            filename: None,
            saved_revision: 0,
            history: VecDeque::new(),
            future: Vec::new(),
            document_revision: 0,
            sequence: 0,
            imports: None,
        }
    }
}

impl Editor {
    pub fn edit(&mut self, change: impl FnOnce(&mut Project) -> Result<(), String>) -> bool {
        self.cancel_gesture();
        let mut next = self.project.clone();
        if let Err(message) = change(&mut next).and_then(|()| next.validate()) {
            self.notify(message, true);
            return false;
        }
        if next == self.project {
            return false;
        }
        if self.history.len() >= 80 {
            self.history.pop_front();
        }
        let walls_changed = self.project.walls != next.walls;
        let previous = std::mem::replace(&mut self.project, next);
        self.history.push_back((self.document_revision, previous));
        self.future.clear();
        self.sequence += 1;
        self.document_revision = self.sequence;
        self.changed(walls_changed);
        true
    }

    fn changed(&mut self, walls_changed: bool) {
        self.revision += 1;
        if walls_changed {
            self.rooms = self.project.faces();
        }
        if !self.posed_views.is_empty() {
            let posed: std::collections::HashSet<_> = self
                .project
                .furniture
                .iter()
                .filter(|f| f.tilted() || f.pose.mirror_y || !f.finishes.is_empty())
                .map(|f| f.id)
                .collect();
            self.posed_views.retain(|id, _| posed.contains(id));
        }
        self.name_draft.clone_from(&self.project.name);
        self.refresh_selection();
    }

    pub fn dirty(&self) -> bool {
        self.document_revision != self.saved_revision
            || self.name_draft.trim() != self.project.name
            || self.draft_changed()
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        self.start = None;
        self.cancel_gesture();
        self.selected.retain(|s| !matches!(s, Selection::Room(_)));
        if let Some((revision, project)) = self.history.pop_back() {
            let walls_changed = self.project.walls != project.walls;
            let previous = std::mem::replace(&mut self.project, project);
            self.future.push((self.document_revision, previous));
            self.document_revision = revision;
            self.changed(walls_changed);
        }
    }

    pub fn redo(&mut self) {
        self.start = None;
        self.cancel_gesture();
        self.selected.retain(|s| !matches!(s, Selection::Room(_)));
        if let Some((revision, project)) = self.future.pop() {
            let walls_changed = self.project.walls != project.walls;
            let previous = std::mem::replace(&mut self.project, project);
            self.history.push_back((self.document_revision, previous));
            self.document_revision = revision;
            self.changed(walls_changed);
        }
    }

    pub fn select(&mut self, selection: Option<Selection>) {
        self.selected = selection.into_iter().collect();
        self.refresh_selection();
    }

    fn refresh_selection(&mut self) {
        self.selected.retain(|item| match item {
            Selection::Room(i) => *i < self.rooms.len(),
            Selection::Wall(id) => self.project.walls.iter().any(|w| w.id == *id),
            Selection::Opening(id) => self.project.openings.iter().any(|o| o.id == *id),
            Selection::Furniture(id) => self.project.furniture.iter().any(|f| f.id == *id),
        });
        if self
            .gizmo_mode
            .is_some_and(|(id, _)| self.selected.as_slice() != [Selection::Furniture(id)])
        {
            self.gizmo_mode = None;
        }
        self.draft = self.current_object();
    }

    fn current_object(&self) -> Option<Object> {
        match self.selected.as_slice() {
            [Selection::Room(i)] => {
                let room = &self.rooms[*i];
                Some(Object::Room(
                    *i,
                    self.project
                        .style(room)
                        .cloned()
                        .unwrap_or_else(|| RoomStyle {
                            anchor: room.interior(),
                            name: format!("Room {}", i + 1),
                            floor: self.project.floor,
                            ceiling: crate::model::default_ceiling_color(),
                        }),
                    room.rectangular_size(),
                ))
            }
            [Selection::Wall(id)] => self
                .project
                .walls
                .iter()
                .find(|item| item.id == *id)
                .cloned()
                .map(Object::Wall),
            [Selection::Opening(id)] => self
                .project
                .openings
                .iter()
                .find(|item| item.id == *id)
                .cloned()
                .map(Object::Opening),
            [Selection::Furniture(id)] => self
                .project
                .furniture
                .iter()
                .find(|item| item.id == *id)
                .cloned()
                .map(Object::Furniture),
            _ => None,
        }
    }

    pub fn draft_changed(&self) -> bool {
        self.gesture.is_none() && self.draft != self.current_object()
    }

    pub fn apply_draft(&mut self) -> bool {
        if !self.draft_changed() {
            return true;
        }
        let mut room_probe = None;
        let Some(object) = self.draft.clone() else {
            return true;
        };
        let changed = self.edit(|project| {
            match object {
                Object::Room(i, mut style, desired) => {
                    let faces = project.faces();
                    let room = faces.get(i).ok_or("Room no longer exists")?;
                    project.room_styles.retain(|old| !room.contains(old.anchor));
                    if let Some(size) = desired {
                        style.anchor =
                            editing::resize_room(project, &faces, i, size, style.anchor)?;
                    }
                    room_probe = Some(style.anchor);
                    project.room_styles.push(style);
                }
                Object::Wall(next) => {
                    let id = next.id;
                    let wall = project.walls.iter().find(|wall| wall.id == id).unwrap();
                    editing::reshape(project, &[(wall.clone(), next.a, next.b)])?;
                    *project.walls.iter_mut().find(|wall| wall.id == id).unwrap() = next;
                }
                Object::Opening(next) => {
                    let id = next.id;
                    *project
                        .openings
                        .iter_mut()
                        .find(|item| item.id == id)
                        .unwrap() = next;
                }
                Object::Furniture(next) => {
                    let id = next.id;
                    *project
                        .furniture
                        .iter_mut()
                        .find(|item| item.id == id)
                        .unwrap() = next;
                }
            }
            Ok(())
        });
        if changed && let Some(p) = room_probe {
            self.select(
                self.rooms
                    .iter()
                    .position(|r| r.contains(p))
                    .map(Selection::Room),
            );
        }
        changed
    }

    pub fn remove(&mut self) {
        let selection = self.selected.clone();
        let rooms = self.rooms.clone();
        if self.edit(|p| editing::remove(p, &rooms, &selection)) {
            self.select(None);
        }
    }

    pub fn copy(&mut self) {
        if !self.selected.is_empty() {
            self.clipboard = Some((self.project.clone(), self.selected.clone(), 0));
            self.notify("Selection copied", false);
        }
    }

    pub fn can_paste(&self) -> bool {
        self.clipboard.is_some()
    }

    pub fn paste(&mut self) {
        let Some((source, ids, mut count)) = self.clipboard.take() else {
            return;
        };
        let destination = match self.selected.as_slice() {
            [Selection::Wall(id)] => Some(*id),
            _ => None,
        };
        let step = 0.3 * f64::from(count + 1);
        if self.insert_copy(&source, &ids, Point::new(step, step), destination) {
            count += 1;
        }
        self.clipboard = Some((source, ids, count));
    }

    fn insert_copy(
        &mut self,
        source: &Project,
        ids: &[Selection],
        delta: Point,
        wall: Option<u64>,
    ) -> bool {
        let rooms = source.faces();
        let mut copies = Vec::new();
        if self.edit(|p| {
            copies = editing::paste(p, source, &rooms, ids, delta, wall)?;
            Ok(())
        }) {
            self.select_many(copies);
            true
        } else {
            false
        }
    }

    pub fn duplicate(&mut self) {
        self.insert_copy(
            &self.project.clone(),
            &self.selected.clone(),
            Point::new(0.3, 0.3),
            None,
        );
    }

    pub fn select_many(&mut self, mut selection: Vec<Selection>) {
        selection.sort_unstable();
        selection.dedup();
        self.selected = selection;
        self.refresh_selection();
    }

    pub fn select_all(&mut self) {
        self.select_many(
            self.project
                .walls
                .iter()
                .map(|w| Selection::Wall(w.id))
                .chain(
                    self.project
                        .openings
                        .iter()
                        .map(|o| Selection::Opening(o.id)),
                )
                .chain(
                    self.project
                        .furniture
                        .iter()
                        .map(|f| Selection::Furniture(f.id)),
                )
                .collect(),
        );
    }

    pub fn begin_move(&mut self, start: Point, handle: Handle) {
        if self.selected.is_empty() {
            return;
        }
        let mut prepared = self.project.clone();
        let mut ids = match editing::members(&mut prepared, &self.rooms, &self.selected, false) {
            Ok(ids) => ids,
            Err(e) => {
                self.notify(e, true);
                return;
            }
        };
        let rooms =
            editing::RoomMove::prepare(&mut prepared, &self.rooms, &self.selected, &mut ids);
        let room_probes = self
            .selected
            .iter()
            .filter_map(|s| match s {
                Selection::Room(i) => Some(self.rooms[*i].interior()),
                _ => None,
            })
            .collect();
        self.gesture = Some(Gesture::Move {
            original: Box::new(self.project.clone()),
            prepared: Box::new(prepared),
            ids,
            handle,
            start,
            last: None,
            issue: None,
            selected_at_start: self.selected.clone(),
            rooms,
            room_probes,
        });
    }

    pub fn preview_move(&mut self, end: Point, snap: bool) {
        let Some(Gesture::Move {
            prepared,
            original,
            ids,
            handle,
            start,
            last,
            issue,
            rooms,
            room_probes,
            selected_at_start,
        }) = &mut self.gesture
        else {
            return;
        };
        if *last == Some((end, snap)) {
            return;
        }
        *last = Some((end, snap));
        let tolerance = if snap {
            (9. / f64::from(self.camera.scale)).clamp(0.025, 0.18)
        } else {
            0.
        };
        let mut delta = end - *start;
        let result = if let Some(rooms) = rooms {
            let ends = prepared
                .walls
                .iter()
                .filter(|w| ids.contains(&Selection::Wall(w.id)))
                .flat_map(|w| [w.a, w.b]);
            delta = editing::anchored_delta(prepared, ids, ends, delta, tolerance);
            if delta.dist(Point::default()) < 1e-8 {
                Ok(((**original).clone(), Some(original.faces())))
            } else {
                rooms
                    .translate(prepared, ids, delta)
                    .map(|(p, faces)| (p, Some(faces)))
            }
        } else {
            editing::moved(prepared, ids, *handle, *start, end, tolerance).map(|p| (p, None))
        };
        match result {
            Ok((next, faces)) => {
                *issue = None;
                if next != self.project {
                    if self.project.walls != next.walls {
                        self.rooms = faces.unwrap_or_else(|| next.faces());
                    }
                    if !room_probes.is_empty() {
                        self.selected = selected_at_start
                            .iter()
                            .copied()
                            .filter(|s| !matches!(s, Selection::Room(_)))
                            .collect();
                        self.selected.extend(room_probes.iter().filter_map(|p| {
                            self.rooms
                                .iter()
                                .position(|r| r.contains(*p + delta))
                                .map(Selection::Room)
                        }));
                    }
                    self.project = next;
                    self.revision += 1;
                    self.refresh_selection();
                }
            }
            Err(error) => *issue = Some(error),
        }
    }

    pub fn preview_transform(&mut self, next: Furniture) {
        if let Some(item) = self.project.furniture.iter_mut().find(|f| f.id == next.id)
            && *item != next
        {
            *item = next;
            self.revision += 1;
            self.refresh_selection();
        }
    }

    pub fn finish_move(&mut self) {
        if matches!(self.gesture, Some(Gesture::Transform(_))) {
            let Some(Gesture::Transform(drag)) = self.gesture.take() else {
                unreachable!()
            };
            if let Some(item) = self
                .project
                .furniture
                .iter_mut()
                .find(|f| f.id == drag.original.id)
            {
                let next = std::mem::replace(item, drag.original);
                self.edit(|p| {
                    let item = p
                        .furniture
                        .iter_mut()
                        .find(|f| f.id == next.id)
                        .ok_or("Furniture was removed")?;
                    *item = next;
                    Ok(())
                });
            }
            self.refresh_selection();
            return;
        }
        let Some(Gesture::Move {
            original,
            selected_at_start,
            issue,
            ..
        }) = self.gesture.take()
        else {
            return;
        };
        let next = std::mem::replace(&mut self.project, *original);
        self.rooms = self.project.faces();
        self.revision += 1;
        if next == self.project {
            self.select_many(selected_at_start);
        } else {
            self.edit(|p| {
                *p = next;
                Ok(())
            });
        }
        if let Some(error) = issue {
            self.notify(error, true);
        }
    }

    pub fn cancel_gesture(&mut self) {
        match self.gesture.take() {
            Some(Gesture::Move {
                original,
                selected_at_start,
                ..
            }) => {
                self.selected = selected_at_start;
                self.project = *original;
                self.rooms = self.project.faces();
                self.revision += 1;
                self.refresh_selection();
            }
            Some(Gesture::Marquee { prior, .. }) => self.select_many(prior),
            Some(Gesture::Transform(drag)) => self.preview_transform(drag.original),
            None => {}
        }
    }

    pub fn nudge(&mut self, delta: Point) {
        self.begin_move(Point::default(), Handle::Body);
        self.preview_move(delta, false);
        self.finish_move();
    }

    pub fn rotate(&mut self) {
        if self.tool == Tool::Place {
            self.place_rotation = (self.place_rotation + std::f64::consts::FRAC_PI_4)
                .rem_euclid(std::f64::consts::TAU);
        } else if !self.selected.is_empty()
            && self
                .selected
                .iter()
                .all(|s| matches!(s, Selection::Furniture(_)))
        {
            let ids = self.selected.clone();
            self.edit(|project| {
                let center = project
                    .furniture
                    .iter()
                    .filter(|f| ids.contains(&Selection::Furniture(f.id)))
                    .fold(Point::default(), |p, f| p + f.position)
                    / ids.len() as f64;
                for item in &mut project.furniture {
                    if ids.contains(&Selection::Furniture(item.id)) {
                        item.position = center
                            + editing::rotate(item.position - center, std::f64::consts::FRAC_PI_4);
                        item.rotation = (item.rotation + std::f64::consts::FRAC_PI_4)
                            .rem_euclid(std::f64::consts::TAU);
                    }
                }
                Ok(())
            });
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.start = None;
        self.measurement = None;
        self.cancel_gesture();
        self.placement = None;
        self.place_rotation = 0.0;
        self.tool = tool;
        if tool != Tool::Select {
            self.select(None);
            self.full_3d = false;
        }
    }

    pub fn place(&mut self, item: String) {
        if self.placement.as_ref() != Some(&item) {
            let full_3d = self.full_3d;
            self.set_tool(Tool::Place);
            self.full_3d = full_3d;
            self.placement = Some(item);
        }
    }

    pub fn notify(&mut self, message: impl Into<String>, error: bool) {
        self.status = Some((message.into(), error, Instant::now()));
    }

    pub fn request(&mut self, action: Action) {
        self.cancel_gesture();
        if self.screen == Screen::Editor && self.dirty() {
            self.confirm = Some(action);
        } else {
            self.perform(action, None);
        }
    }

    pub fn request_with_catalog(&mut self, action: Action, catalog: &mut Catalog) {
        self.cancel_gesture();
        if self.screen == Screen::Editor && self.dirty() {
            self.confirm = Some(action);
        } else {
            self.perform(action, Some(catalog));
        }
    }

    pub fn perform(&mut self, action: Action, catalog: Option<&mut Catalog>) {
        match action {
            Action::Home => {
                self.cancel_gesture();
                self.paint.open = false;
                self.screen = Screen::Home;
                self.library_dirty = true;
            }
            Action::New => {
                self.open_document(Project::default(), None);
                self.local_id = None;
                self.screen = Screen::Editor;
            }
            Action::Example => {
                self.open_document(self.sample.clone(), None);
                self.local_id = None;
                self.screen = Screen::Editor;
            }
            Action::OpenLocal(id) => {
                let result = crate::storage::projects_dir()
                    .and_then(|dir| crate::storage::load_local_project_in(&dir, &id));
                match result {
                    Ok(project) => {
                        self.open_document(project, None);
                        self.local_id = Some(id);
                        self.screen = Screen::Editor;
                    }
                    Err(error) => self.notify(error, true),
                }
            }
            Action::Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Cozy Nook files", &["nookbundle", "nook"])
                    .add_filter("Cozy Nook bundle", &["nookbundle"])
                    .add_filter("Cozy Nook plan", &["nook"])
                    .pick_file()
                {
                    self.open_external_path(&path, catalog);
                }
            }
            Action::Quit => self.quit = true,
        }
    }

    pub fn open_external_path(&mut self, path: &std::path::Path, catalog: Option<&mut Catalog>) {
        let is_bundle = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("nookbundle") || e.eq_ignore_ascii_case("zip"));
        if is_bundle {
            let result = crate::storage::libraries_dir()
                .and_then(|libs| crate::bundle::import_bundle(path, &libs));
            match result {
                Ok(imported) => {
                    if let Some(cat) = catalog {
                        for lib in imported.libraries {
                            cat.install(lib);
                        }
                    }
                    let saved = crate::storage::projects_dir().and_then(|dir| {
                        crate::storage::save_local_project_in(
                            &dir,
                            None,
                            &imported.project,
                            imported.preview_png.as_deref(),
                        )
                    });
                    self.open_document(imported.project, None);
                    if let Ok(summary) = saved {
                        self.local_id = Some(summary.meta.id);
                        self.library_dirty = true;
                    }
                    self.screen = Screen::Editor;
                    let note = if imported.installed_assets > 0 {
                        format!(
                            "Bundle imported ({} furniture {} installed)",
                            imported.installed_assets,
                            if imported.installed_assets == 1 {
                                "piece"
                            } else {
                                "pieces"
                            }
                        )
                    } else {
                        "Bundle imported and saved locally".into()
                    };
                    self.notify(note, false);
                }
                Err(error) => self.notify(error, true),
            }
        } else {
            match Project::load(path) {
                Ok(project) => {
                    let saved = crate::storage::projects_dir().and_then(|dir| {
                        crate::storage::save_local_project_in(&dir, None, &project, None)
                    });
                    self.open_document(project, None);
                    if let Ok(summary) = saved {
                        self.local_id = Some(summary.meta.id);
                        self.library_dirty = true;
                    }
                    self.screen = Screen::Editor;
                    self.notify("Plan imported to your local library", false);
                }
                Err(error) => self.notify(error, true),
            }
        }
    }

    pub fn open_document(&mut self, project: Project, path: Option<PathBuf>) {
        self.cancel_gesture();
        self.paint.open = false;
        self.paint.picked = None;
        self.project = project;
        self.filename = path;
        self.local_id = None;
        self.history.clear();
        self.future.clear();
        self.sequence += 1;
        self.document_revision = self.sequence;
        self.saved_revision = self.sequence;
        self.set_tool(Tool::Select);
        self.select(None);
        self.shelf = Shelf::Build;
        self.full_3d = false;
        self.fit_plan = true;
        self.fit_scene = true;
        self.changed(true);
    }

    pub fn commit_name(&mut self) -> bool {
        let title = self.name_draft.trim().to_owned();
        if title == self.project.name {
            return true;
        }
        self.edit(|project| {
            project.name = title;
            Ok(())
        })
    }

    fn prepare_for_save(&mut self) -> bool {
        if matches!(
            self.gesture,
            Some(Gesture::Move { .. } | Gesture::Transform(_))
        ) {
            self.finish_move();
        }
        self.apply_draft() && self.commit_name()
    }

    /// Save locally into Cozy Nook's managed project library without opening a file picker.
    /// Pass `export_as = true` (e.g. `Ctrl+Shift+S`) to export a standalone `.nook` file.
    pub fn save(&mut self, export_as: bool) -> bool {
        if !self.prepare_for_save() {
            return false;
        }
        if export_as {
            return self.export_nook();
        }
        if let Some(path) = self.filename.clone().filter(|_| self.local_id.is_none()) {
            return match self.project.save(&path) {
                Ok(()) => {
                    self.saved_revision = self.document_revision;
                    self.notify("Project saved", false);
                    true
                }
                Err(error) => {
                    self.notify(error, true);
                    false
                }
            };
        }
        let thumb = crate::storage::render_plan_thumbnail(&self.project);
        let result = crate::storage::projects_dir().and_then(|dir| {
            crate::storage::save_local_project_in(
                &dir,
                self.local_id.as_deref(),
                &self.project,
                Some(&thumb),
            )
        });
        match result {
            Ok(saved) => {
                let id = saved.meta.id;
                self.local_id = Some(id.clone());
                self.pending_preview_capture = Some(id);
                self.saved_revision = self.document_revision;
                self.library_dirty = true;
                self.notify("Project saved", false);
                true
            }
            Err(error) => {
                self.notify(error, true);
                false
            }
        }
    }

    pub fn export_nook(&mut self) -> bool {
        if !self.prepare_for_save() {
            return false;
        }
        let default_name = format!(
            "{}.nook",
            crate::storage::sanitize_filename(&self.project.name, "My floor plan")
        );
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Cozy Nook plan", &["nook"])
            .set_file_name(&default_name)
            .save_file()
            .map(|p| {
                if p.extension().is_none() {
                    p.with_extension("nook")
                } else {
                    p
                }
            })
        else {
            return false;
        };
        match self.project.save(&path) {
            Ok(()) => {
                self.notify(format!("Exported {}", path.display()), false);
                true
            }
            Err(error) => {
                self.notify(error, true);
                false
            }
        }
    }

    pub fn export_bundle(&mut self) -> bool {
        if !self.prepare_for_save() {
            return false;
        }
        let default_name = format!(
            "{}.nookbundle",
            crate::storage::sanitize_filename(&self.project.name, "My floor plan")
        );
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Cozy Nook bundle", &["nookbundle"])
            .set_file_name(&default_name)
            .save_file()
            .map(|p| {
                if p.extension().is_none() {
                    p.with_extension("nookbundle")
                } else {
                    p
                }
            })
        else {
            return false;
        };
        let preview = self
            .local_id
            .as_deref()
            .and_then(|id| {
                crate::storage::projects_dir()
                    .ok()
                    .and_then(|dir| std::fs::read(dir.join(id).join("preview.png")).ok())
            })
            .unwrap_or_else(|| crate::storage::render_plan_thumbnail(&self.project));
        let result = crate::storage::libraries_dir().and_then(|libs| {
            crate::bundle::export_bundle(&self.project, &libs, Some(&preview), &path)
        });
        match result {
            Ok(report) => {
                let mut msg = format!("Bundle exported to {}", path.display());
                if report.embedded_count > 0 {
                    msg.push_str(&format!(
                        " · {} custom {} included",
                        report.embedded_count,
                        if report.embedded_count == 1 {
                            "asset"
                        } else {
                            "assets"
                        }
                    ));
                }
                if !report.missing_assets.is_empty() {
                    msg.push_str(&format!(" · {} unavailable", report.missing_assets.len()));
                }
                self.notify(msg, false);
                true
            }
            Err(error) => {
                self.notify(error, true);
                false
            }
        }
    }

    pub fn import_busy(&self) -> bool {
        self.imports.is_some()
    }

    pub fn start_import(&mut self, context: &egui::Context, source: Option<PathBuf>) {
        if self.import_busy() {
            return;
        }
        let Some(directories) = directories::ProjectDirs::from("", "", "cozy-nook") else {
            self.notify("Couldn't locate the local furniture library folder", true);
            return;
        };
        let directory = directories.data_local_dir().join("libraries");
        let ctx = context.clone();
        let (sender, receiver) = mpsc::channel();
        self.imports = Some(Mutex::new(receiver));
        std::thread::spawn(move || {
            let result = match source {
                Some(path) => Catalog::import(&path, &directory).map(|library| vec![library]),
                None => Catalog::read_cached(&directory),
            };
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    pub fn poll_import(&mut self, catalog: &mut Catalog, context: &egui::Context) {
        let Some(receiver) = &self.imports else {
            return;
        };
        let result = receiver.lock().unwrap().try_recv();
        match result {
            Ok(result) => {
                self.imports = None;
                match result {
                    Ok(libraries) if !libraries.is_empty() => {
                        let mut added = 0;
                        let mut skipped = 0;
                        let name = (libraries.len() == 1).then(|| libraries[0].name.clone());
                        for library in libraries {
                            skipped += library.skipped;
                            added += catalog.install(library);
                        }
                        self.revision += 1;
                        let mut message = format!("{added} furniture items imported");
                        if let Some(name) = name {
                            message.push_str(&format!(" from {name}"));
                        }
                        if skipped > 0 {
                            message.push_str(&format!(" · {skipped} unsupported items skipped"));
                        }
                        self.notify(message, false);
                    }
                    Ok(_) => {}
                    Err(message) => self.notify(message, true),
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(100))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.imports = None;
                self.notify("Furniture import ended unexpectedly", true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_room_is_a_single_undoable_change() {
        let mut editor = Editor::default();
        editor.open_document(Project::default(), None);
        assert!(editor.edit(|project| {
            assert!(project.add_room(Point::new(0.0, 0.0), Point::new(4.0, 3.0)));
            Ok(())
        }));
        assert_eq!(editor.project.walls.len(), 4);
        assert_eq!(editor.rooms.len(), 1);
        assert!(editor.dirty());

        editor.undo();
        assert!(editor.project.walls.is_empty());
        assert!(editor.rooms.is_empty());
        assert!(!editor.dirty());

        editor.redo();
        assert_eq!(editor.project.walls.len(), 4);
        assert_eq!(editor.rooms.len(), 1);
        assert!(editor.dirty());
    }
}
