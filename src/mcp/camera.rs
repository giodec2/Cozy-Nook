use super::*;
use crate::{editor::Selection, lighting::CeilingMode, model::Point};
use bevy::math::Vec3;

#[derive(Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Plan,
    Floor,
    House,
    Room,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Camera {
    /// plan = 2D, floor = cutaway 3D, house = all floors and roofs, room = interior.
    mode: Option<Mode>,
    floor: Option<usize>,
    /// Room name or room:N. For room mode, defaults to the selected room.
    room: Option<String>,
    /// Restore a named view, including its floor and lens.
    saved: Option<String>,
    /// 2D plan centre [x,y].
    center: Option<[f64; 2]>,
    /// Fit the plan or model to the window.
    fit: Option<bool>,
    /// Eye [x,y,height] in metres relative to the active floor. Supply with look_at.
    eye: Option<[f32; 3]>,
    look_at: Option<[f32; 3]>,
    /// Move the 3D camera and aim together by [dx,dy,dheight] metres.
    move_by: Option<[f32; 3]>,
    /// Relative 3D orbit [yaw,pitch] in degrees.
    orbit: Option<[f32; 2]>,
    /// Relative factor (2 = twice as close).
    zoom: Option<f32>,
    /// Vertical field of view, 15–110 degrees.
    fov: Option<f32>,
    /// Width divided by height, 0.25–4.
    aspect: Option<f32>,
    /// Exposure adjustment in stops (-3 to +3).
    exposure: Option<f32>,
    walls: Option<bool>,
    ceilings: Option<Ceiling>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Ceiling {
    Auto,
    Show,
    Hide,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    name: String,
    /// Existing names are protected by default.
    replace: Option<bool>,
    remove: Option<bool>,
}

fn position([x, y, height]: [f32; 3]) -> Vec3 {
    Vec3::new(x, height, y)
}
fn plan_coords(p: Vec3) -> [f32; 3] {
    [p.x, p.z, p.y]
}

pub(super) fn camera_state(view: &SceneViewport) -> Value {
    json!({"eye":plan_coords(view.camera_position()),"look_at":plan_coords(view.focus()),
        "fov":view.fov.to_degrees(),"exposure":view.exposure,"aspect":view.frame_aspect(),"walls":view.show_walls,
        "ceilings": match view.ceiling_mode {CeilingMode::Auto=>"auto",CeilingMode::Show=>"show",CeilingMode::Hide=>"hide"}})
}

impl Session<'_> {
    pub(super) fn set_view(&mut self, args: Camera) -> ToolResult {
        let saved = args
            .saved
            .as_ref()
            .map(|name| {
                self.editor
                    .project
                    .views
                    .iter()
                    .find(|v| v.name == *name)
                    .cloned()
                    .ok_or("Unknown saved view. Check get_state.")
            })
            .transpose()?;
        if saved.is_some()
            && (args.mode.is_some()
                || args.floor.is_some()
                || args.room.is_some()
                || args.fit == Some(true))
        {
            return Err("A saved view already specifies its mode, floor and framing.".into());
        }
        let floor = self.floor_index(saved.as_ref().map(|v| v.floor).or(args.floor))?;
        let switching = floor != self.editor.project.active;
        let house = saved.as_ref().map_or_else(
            || match args.mode {
                Some(Mode::House) => true,
                Some(_) => false,
                None => self.editor.whole_house && args.room.is_none() && !switching,
            },
            |v| v.house,
        );
        let plan = args.mode == Some(Mode::Plan);
        let room = if args.room.is_some() || args.mode == Some(Mode::Room) {
            if house || plan {
                return Err("Use room mode for an interior camera.".into());
            }
            let storey = self.editor.project.level(floor);
            if let Some(key) = &args.room {
                Some(inspect::room_index(storey, &storey.faces(), key)?)
            } else if !switching && let [Selection::Room(i)] = self.editor.selected.as_slice() {
                Some(*i)
            } else {
                return Err("Specify room by name or select one room.".into());
            }
        } else {
            None
        };
        let zoom = args.zoom.unwrap_or(1.);
        if !(0.01..=100.).contains(&zoom)
            || args
                .center
                .is_some_and(|p| p.iter().any(|c| c.abs() > 100_000.))
            || args
                .orbit
                .is_some_and(|angles| angles.iter().any(|a| !(0.0..=360.).contains(&a.abs())))
            || args.fov.is_some_and(|v| !(15.0..=110.).contains(&v))
            || args.aspect.is_some_and(|v| !(0.25..=4.).contains(&v))
            || args.exposure.is_some_and(|v| !(-3.0..=3.).contains(&v))
            || [args.eye, args.look_at, args.move_by]
                .into_iter()
                .flatten()
                .flatten()
                .any(|n| n.abs() > 100_000.)
        {
            return Err(
                "Camera value outside the supported range. Check units, zoom, lens and exposure."
                    .into(),
            );
        }
        let aim = match (args.eye, args.look_at) {
            (None, None) => None,
            (Some(eye), Some(goal)) if position(eye).distance(position(goal)) >= 0.02 => {
                Some((position(eye), position(goal)))
            }
            _ => return Err("Provide both eye and look_at, at least 2 cm apart.".into()),
        };
        if (plan
            && (aim.is_some()
                || args.move_by.is_some()
                || args.orbit.is_some()
                || args.fov.is_some()
                || args.exposure.is_some()
                || args.walls.is_some()
                || args.ceilings.is_some()
                || args.aspect.is_some()))
            || (!plan && args.center.is_some())
        {
            return Err("2D uses center and zoom. Use a 3D view for camera settings.".into());
        }
        if switching {
            self.editor.switch_level(floor);
        }
        crate::levels_ui::view_mode(self.editor, !plan, house);
        self.editor.paint.open = false;
        if let Some(saved) = saved {
            self.view.restore(&saved);
            self.editor.fit_scene = false;
        }
        if let Some(v) = args.aspect {
            self.view.aspect = Some(v);
        }
        if let Some(v) = args.fov {
            self.view.fov = v.to_radians();
        }
        if let Some(v) = args.exposure {
            self.view.exposure = v;
        }
        if let Some(v) = args.walls {
            self.view.show_walls = v;
        }
        if let Some(v) = args.ceilings {
            self.view.ceiling_mode = match v {
                Ceiling::Auto => CeilingMode::Auto,
                Ceiling::Show => CeilingMode::Show,
                Ceiling::Hide => CeilingMode::Hide,
            };
        }
        if self.editor.fit_scene || !plan && args.fit.unwrap_or(args.mode.is_some()) {
            self.fit_scene();
        }
        self.editor.reset_camera = false;
        if plan {
            if args.fit.unwrap_or(false) || self.editor.fit_plan {
                let size = self
                    .editor
                    .plan_size
                    .unwrap_or(bevy_egui::egui::vec2(920., 760.));
                self.editor.camera = crate::plan::fit(
                    bevy_egui::egui::Rect::from_min_size(Default::default(), size),
                    &self.editor.project,
                );
            }
            if let Some([x, y]) = args.center {
                self.editor.camera.center = Point::new(x, y);
            }
            self.editor.camera.scale = (self.editor.camera.scale * zoom).clamp(0.5, 480.);
            self.editor.fit_plan = false;
        } else {
            if let Some(i) = room {
                self.editor.select(Some(Selection::Room(i)));
                if aim.is_none() {
                    self.view
                        .inside(&self.editor.project, &self.editor.rooms[i]);
                }
            }
            if let Some((eye, focus)) = aim {
                self.view.aim_at(eye, focus);
            }
            if args.move_by.is_some() || args.orbit.is_some() || args.zoom.is_some() {
                self.view.adjust_camera(
                    position(args.move_by.unwrap_or_default()),
                    args.orbit.unwrap_or_default(),
                    zoom,
                );
            }
        }
        self.view.set_visible(!plan || self.editor.preview);
        self.get_state(Empty {})
    }

    pub(super) fn save_view(&mut self, args: Save) -> ToolResult {
        let name = args.name.trim().to_owned();
        let p = &self.editor.project;
        let existing = p.views.iter().position(|v| v.name == name);
        let view = self.view.capture(name, p.active, self.editor.whole_house);
        if !view.valid(p.level_count()) {
            return Err("Invalid view or view name.".into());
        }
        let mut views = p.views.clone();
        if args.remove.unwrap_or(false) {
            views.remove(existing.ok_or("No such saved view.")?);
        } else if let Some(i) = existing {
            if args.replace != Some(true) {
                return Err("Name in use. Set replace=true to update it.".into());
            }
            views[i] = view;
        } else {
            if views.len() >= 128 {
                return Err("At most 128 saved views.".into());
            }
            views.push(view);
        }
        if views != p.views
            && !self.editor.edit(|p| {
                p.views = views;
                Ok(())
            })
        {
            return Err("Could not save this view.".into());
        }
        self.get_state(Empty {})
    }
}
