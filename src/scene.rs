use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::{RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::Tonemapping,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    light::{CascadeShadowConfigBuilder, NotShadowCaster},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::{
            ColorGrading, ColorGradingGlobal, Hdr,
            screenshot::{Screenshot, ScreenshotCaptured},
        },
    },
};
use bevy_egui::{EguiContexts, EguiTextureHandle, egui};

use crate::{
    Editor,
    building::{Profile, cut},
    catalog::{Catalog, CatalogItem},
    finishes,
    lighting::{self, CeilingMode, GroundStyle, LampConfig, SolarState},
    model::{Furniture, Opening, OpeningKind, Point, Project, Storey},
    surface_render::{FinishMaps, project_mesh},
};

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render.add_systems(bevy::render::ExtractSchedule, follow_shader_compilation);
        }
        app.insert_resource(bevy::light::PointLightShadowMap { size: 512 })
            .insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
            .init_resource::<SceneViewport>()
            .init_resource::<SceneEntities>()
            .add_systems(Startup, setup_scene)
            .add_systems(
                Update,
                (
                    queue_captures,
                    update_viewport,
                    sync_project,
                    apply_scene_controls,
                )
                    .chain(),
            );
    }
}

pub(crate) fn add_headless_systems(app: &mut App) {
    app.init_resource::<SceneViewport>()
        .init_resource::<SceneEntities>()
        .add_systems(Startup, setup_scene)
        .add_systems(Update, (sync_project, apply_scene_controls).chain());
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Viewpoint {
    pub name: String,
    pub floor: usize,
    pub house: bool,
    focus: [f32; 3],
    yaw: f32,
    pitch: f32,
    distance: f32,
    fov: f32,
    #[serde(default)]
    aspect: Option<f32>,
    #[serde(default)]
    exposure: f32,
    walls: bool,
    force_ceiling: bool,
}

impl Viewpoint {
    pub fn valid(&self, levels: usize) -> bool {
        self.floor < levels
            && !self.name.trim().is_empty()
            && self.name.len() <= 200
            && self.focus.iter().all(|n| n.abs() <= 1_000_000.)
            && self.yaw.is_finite()
            && self.pitch.is_finite()
            && self.pitch.abs() < 1.571
            && (0.01..=1_000_000.).contains(&self.distance)
            && (0.1..=2.).contains(&self.fov)
            && self.exposure.abs() <= 3.
            && self.aspect.is_none_or(|a| (0.05..=20.).contains(&a))
    }
}

#[derive(Clone, PartialEq)]
struct FrameKey {
    revision: u64,
    catalog: u64,
    size: UVec2,
    transform: Transform,
    walls: bool,
    ceiling: CeilingMode,
    house: bool,
    lens: f32,
    exposure: f32,
}

/// The target image survives while the scene is still. A few extra frames
/// let the render world process new meshes, textures, and shadow pipelines.
#[derive(Default)]
struct Refresh {
    last: Option<FrameKey>,
    remaining: u8,
    compiling: bool,
}

impl Refresh {
    fn draw(&mut self, frame: Option<FrameKey>) -> bool {
        if frame != self.last {
            self.last = frame;
            self.remaining = if self.last.is_some() { 4 } else { 0 };
        }
        let draw = self.remaining > 0;
        self.remaining = self.remaining.saturating_sub(1);
        draw
    }
}

// A first-use material can finish compiling after the viewport has gone idle.
// Draw one more pair of frames on completion instead of rendering continuously.
fn follow_shader_compilation(
    mut main: ResMut<bevy::render::MainWorld>,
    cache: Res<bevy::render::render_resource::PipelineCache>,
) {
    let busy = cache.waiting_pipelines().next().is_some();
    let mut viewport = main.resource_mut::<SceneViewport>();
    if viewport.refresh.compiling && !busy && viewport.refresh.last.is_some() {
        viewport.refresh.remaining = viewport.refresh.remaining.max(2);
    }
    viewport.refresh.compiling = busy;
}

#[derive(Resource)]
pub struct SceneViewport {
    pub texture: Option<egui::TextureId>,
    pub show_walls: bool,
    pub ceiling_mode: CeilingMode,
    pub fov: f32,
    pub aspect: Option<f32>,
    pub exposure: f32,
    pub drag_height: f32,
    refresh: Refresh,
    snapshot: Option<PathBuf>,
    capturing: bool,
    pub photo_quality: usize,
    target: Handle<Image>,
    size: UVec2,
    allocated: UVec2,
    visible: bool,
    fit: bool,
    auto_fit: bool,
    focus: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

const START_YAW: f32 = 0.63;
const START_PITCH: f32 = 0.99;
const FOV: f32 = 0.70;

pub const QUALITY_PRESETS: [(&str, &str, f32, u32); 4] = [
    ("Draft", "Draft · 960 px (Fast)", 960., 24),
    ("Fine", "Fine · 1600 px", 1600., 64),
    ("Print", "Print · 2400 px (Best)", 2400., 128),
    ("Ultra", "Ultra · 3200 px (Max)", 3200., 192),
];

impl Default for SceneViewport {
    fn default() -> Self {
        Self {
            texture: None,
            show_walls: true,
            ceiling_mode: CeilingMode::Auto,
            fov: FOV,
            aspect: None,
            exposure: 0.,
            drag_height: 0.,
            refresh: Default::default(),
            snapshot: None,
            capturing: false,
            photo_quality: 2,
            target: default(),
            size: UVec2::new(480, 320),
            allocated: UVec2::new(480, 320),
            visible: true,
            fit: true,
            auto_fit: true,
            focus: Vec3::ZERO,
            yaw: START_YAW,
            pitch: START_PITCH,
            distance: 12.0,
        }
    }
}

impl SceneViewport {
    pub fn capture(&self, name: String, floor: usize, house: bool) -> Viewpoint {
        Viewpoint {
            name,
            floor,
            house,
            focus: self.focus.to_array(),
            yaw: self.yaw,
            pitch: self.pitch,
            distance: self.distance,
            fov: self.fov,
            aspect: Some(self.frame_aspect()),
            exposure: self.exposure,
            walls: self.show_walls,
            force_ceiling: self.ceiling_mode == CeilingMode::Show,
        }
    }

    pub fn restore(&mut self, saved: &Viewpoint) {
        self.focus = saved.focus.into();
        self.yaw = saved.yaw;
        self.pitch = saved.pitch;
        self.distance = saved.distance;
        self.fov = saved.fov;
        self.aspect = saved.aspect;
        self.exposure = saved.exposure;
        self.auto_fit = false;
        self.show_walls = saved.walls;
        self.ceiling_mode = if saved.force_ceiling {
            CeilingMode::Show
        } else {
            CeilingMode::Auto
        };
        self.fit = false;
    }

    pub fn ray(&self, rect: egui::Rect, at: egui::Pos2) -> crate::picking::Ray {
        let camera = self.transform();
        let uv = (at - rect.min) / rect.size();
        let aspect = self.size.x as f32 / self.size.y as f32;
        let f = (self.fov * 0.5).tan();
        crate::picking::Ray {
            origin: camera.translation,
            direction: camera.rotation
                * Vec3::new((2. * uv.x - 1.) * aspect * f, (1. - 2. * uv.y) * f, -1.).normalize(),
        }
    }

    pub fn screen(&self, rect: egui::Rect, world: Vec3) -> Option<egui::Pos2> {
        let camera = self.transform();
        let v = camera.rotation.inverse() * (world - camera.translation);
        if v.z >= -0.01 {
            return None;
        }
        let f = (self.fov * 0.5).tan();
        let aspect = self.size.x as f32 / self.size.y as f32;
        Some(
            rect.center()
                + egui::vec2(
                    v.x / (-v.z * f * aspect) * rect.width() * 0.5,
                    -v.y / (-v.z * f) * rect.height() * 0.5,
                ),
        )
    }

    pub fn world_per_point(&self, rect: egui::Rect, p: Vec3) -> f32 {
        let camera = self.transform();
        let local = camera.rotation.inverse() * (p - camera.translation);
        2. * (-local.z).max(0.01) * (self.fov * 0.5).tan() / rect.height().max(1.)
    }

    pub fn camera_position(&self) -> Vec3 {
        self.transform().translation
    }

    pub fn is_eye_level(&self, ceiling_height: f32) -> bool {
        self.camera_position().y < ceiling_height - 0.05
    }

    pub fn frame_aspect(&self) -> f32 {
        self.aspect
            .unwrap_or(self.size.x as f32 / self.size.y as f32)
            .clamp(0.05, 20.)
    }

    pub fn frame_rect(&self, available: egui::Rect) -> egui::Rect {
        let Some(aspect) = self.aspect else {
            return available;
        };
        let w = available.width().min(available.height() * aspect);
        egui::Rect::from_center_size(available.center(), egui::vec2(w, w / aspect))
    }

    pub fn photo_camera(&self) -> ([f32; 16], f32, [u32; 2], u32) {
        let (_, _, long, samples) =
            QUALITY_PRESETS[self.photo_quality.min(QUALITY_PRESETS.len() - 1)];
        let aspect = self.frame_aspect();
        (
            self.transform().to_matrix().to_cols_array(),
            self.fov,
            [
                ((long * aspect.min(1.)).round() as u32).max(64),
                ((long / aspect.max(1.)).round() as u32).max(64),
            ],
            samples,
        )
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
        let scale = (2560. / size.max_element()).min((64. / size.min_element()).max(1.));
        let next = (size * scale).round().as_uvec2().max(UVec2::ONE);
        if self.size != next && self.auto_fit {
            self.fit = true;
        }
        self.size = next;
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn orbit(&mut self, horizontal: f32, vertical: f32) {
        self.auto_fit = false;
        self.yaw -= horizontal * 0.008;
        self.pitch = (self.pitch + vertical * 0.007).clamp(-0.35, 1.53);
    }

    pub fn pan(&mut self, motion: egui::Vec2, frame_height: f32) {
        self.auto_fit = false;
        // A point on the focus plane tracks the pointer, even at eye level or on HiDPI.
        let scale = 2. * self.distance * (self.fov * 0.5).tan() / frame_height.max(1.);
        self.focus -= self.rotation() * Vec3::new(motion.x, -motion.y, 0.) * scale;
    }

    pub fn zoom(&mut self, scroll: f32) {
        if scroll != 0. {
            self.auto_fit = false;
            self.distance = (self.distance * (-scroll * 0.0025).exp()).clamp(0.65, 50_000.0);
        }
    }

    pub fn inside(&mut self, project: &Project, room: &crate::model::RoomFace) {
        if self.fov == FOV {
            self.fov = 64_f32.to_radians();
        }
        let aim = room.interior();
        let height = (project.wall_height() as f32 * 0.85).min(1.52);
        let focus = Vec3::new(aim.x as f32, 0.625 * height, aim.y as f32);
        let mut eye = Vec3::new(focus.x, height, focus.z);
        let mut best = 0.;
        // Try inset corners and wall midpoints. Prefer long, clear sight lines
        // through the centre and both sides of the frame. Bound work on complex plans.
        let points = &room.polygon;
        let half_width = (self.fov * 0.5).tan() * self.frame_aspect();
        let furniture: Vec<_> = project
            .furniture
            .iter()
            .filter(|f| f.height > 0.1 && room.contains(f.position))
            .map(Furniture::centre)
            .collect();
        for i in (0..points.len()).step_by(points.len().div_ceil(16).max(1)) {
            let corner = points[i];
            let middle = corner.midpoint(points[(i + 1) % points.len()]);
            for p in [corner, middle, corner.midpoint(aim)] {
                let p = p * 0.8 + aim * 0.2;
                if !room.contains(p) {
                    continue;
                }
                let origin = Vec3::new(p.x as f32, height, p.y as f32);
                let forward = focus - origin;
                let side = forward.cross(Vec3::Y) * half_width * 0.7;
                let clear =
                    |direction| crate::picking::Ray { origin, direction }.clear_fraction(project);
                let depth = 2. * clear(forward) + clear(forward - side) + clear(forward + side);
                // Favour a view into the furnishings over a view toward a bare corner.
                let direction = forward.normalize_or_zero();
                let edge = half_width.atan().cos();
                let framed = furniture
                    .iter()
                    .filter(|&&p| (p - origin).normalize_or_zero().dot(direction) >= edge)
                    .count();
                let coverage = framed as f32 / furniture.len().max(1) as f32;
                let score = forward.length() * depth * (1. + 0.5 * coverage);
                if score > best || (score == best && origin.x + origin.z > eye.x + eye.z) {
                    best = score;
                    eye = origin;
                }
            }
        }
        self.aim_at(eye, focus);
    }

    pub fn focus(&self) -> Vec3 {
        self.focus
    }

    pub fn aim_at(&mut self, eye: Vec3, focus: Vec3) {
        self.focus = focus;
        let offset = eye - focus;
        self.distance = offset.length().max(0.01);
        self.pitch = (offset.y / self.distance).clamp(-1., 1.).asin();
        self.yaw = offset.x.atan2(offset.z);
        self.fit = false;
        self.auto_fit = false;
    }

    pub fn adjust_camera(&mut self, translation: Vec3, orbit_degrees: [f32; 2], zoom: f32) {
        self.focus += translation;
        self.yaw += orbit_degrees[0].to_radians();
        self.pitch = (self.pitch + orbit_degrees[1].to_radians()).clamp(-1.57, 1.57);
        self.distance = (self.distance / zoom).clamp(0.01, 500_000.);
        self.fit = false;
        self.auto_fit = false;
    }

    pub fn request_snapshot(&mut self, path: PathBuf) {
        self.snapshot = Some(path);
    }

    pub fn reset_document(&mut self) {
        self.snapshot = None;
        self.fov = FOV;
        self.aspect = None;
        self.exposure = 0.;
        self.show_walls = true;
        self.ceiling_mode = CeilingMode::Auto;
        self.drag_height = 0.;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.yaw = START_YAW;
        self.pitch = START_PITCH;
        self.fit = true;
        self.auto_fit = true;
    }

    pub fn update_framing(&mut self, editor: &Editor, revised: bool) {
        if self.fit || (self.auto_fit && revised && editor.gesture.is_none()) {
            if editor.whole_house {
                self.fit_building(&editor.project);
            } else {
                self.fit_project(&editor.project);
            }
        }
    }

    pub(crate) fn fit_project(&mut self, project: &Project) {
        let level = (0..=project.active)
            .rev()
            .find(|&i| {
                let floor = project.level(i);
                !floor.walls.is_empty() || !floor.furniture.is_empty()
            })
            .unwrap_or(project.active);
        self.fit_levels(project, level..=level, false);
    }

    pub fn fit_building(&mut self, project: &Project) {
        self.pitch = 0.46;
        self.fit_levels(project, 0..project.level_count(), true);
    }

    /// Fit the projected geometry rather than a sphere around the lot. In view space
    /// a point fits horizontally when distance >= z + |x - focus.x| / half_width.
    /// Balance the limits from both sides to centre even a tall or L-shaped house.
    fn fit_levels(&mut self, project: &Project, levels: impl Iterator<Item = usize>, house: bool) {
        let rotation = self.rotation();
        let tan = (self.fov * 0.5).tan();
        let frame = Vec2::new(self.frame_aspect(), 1.) * (0.88 * tan);
        let mut positive = Vec2::splat(f32::NEG_INFINITY);
        let mut negative = positive;
        let mut depth = (f32::INFINITY, f32::NEG_INFINITY);
        let mut include = |point: Vec3| {
            let local = rotation.inverse() * point;
            let extent = local.truncate() / frame;
            positive = positive.max(Vec2::splat(local.z) + extent);
            negative = negative.max(Vec2::splat(local.z) - extent);
            depth = (depth.0.min(local.z), depth.1.max(local.z));
        };
        let datum = project.elevation(project.active);
        for i in levels {
            let level = project.level(i);
            let base = (project.elevation(i) - datum) as f32;
            for item in &level.furniture {
                for point in item.corners() {
                    include(point + base * Vec3::Y);
                }
            }
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = -min;
            for wall in &level.walls {
                for point in [wall.a, wall.b] {
                    let p = Vec2::new(point.x as f32, point.y as f32);
                    let half = Vec2::splat(wall.thickness as f32 * 0.5);
                    min = min.min(p - half);
                    max = max.max(p + half);
                    for side in [half, Vec2::new(half.x, -half.y)] {
                        for corner in [p - side, p + side] {
                            include(Vec3::new(corner.x, base, corner.y));
                            include(Vec3::new(corner.x, base + wall.height as f32, corner.y));
                        }
                    }
                }
            }
            if house
                && min.is_finite()
                && let Some(roof) = &project.roof
            {
                let pad = Vec2::splat(roof.overhang as f32);
                let top = base + level.wall_height() as f32 + 0.12;
                for p in roof.bounds(min - pad, max + pad, top) {
                    include(p);
                }
            }
        }
        self.fit = false;
        if !positive.is_finite() {
            self.focus = Vec3::ZERO;
            self.distance = 12.;
            return;
        }
        let centre = (positive - negative) * frame * 0.5;
        let z = (depth.0 + depth.1) * 0.5;
        self.focus = rotation * centre.extend(z);
        self.distance = ((positive + negative).max_element() * 0.5 - z)
            .max(depth.1 - z + 0.3)
            .max(1.5);
    }

    fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch)
    }

    fn transform(&self) -> Transform {
        let rotation = self.rotation();
        Transform::from_translation(self.focus + rotation * (self.distance * Vec3::Z))
            .with_rotation(rotation)
    }
}

// Bevy redirects a camera into a temporary texture on the frame of a
// screenshot. Requesting the screenshot from egui after Update can therefore
// replace an idle view with a blank texture. Schedule both operations together.
fn queue_captures(
    mut commands: Commands,
    mut viewport: ResMut<SceneViewport>,
    mut editor: ResMut<Editor>,
) {
    // Delay only the MCP readback while Bevy settles new meshes and shadows.
    let ready =
        !viewport.visible || (!viewport.refresh.compiling && viewport.refresh.remaining == 0);
    if viewport.snapshot.is_none()
        && editor.pending_preview_capture.is_none()
        && (editor.mcp.capture.is_none() || !ready)
    {
        return;
    }
    let mut mcp = if ready {
        editor.mcp.capture.take()
    } else {
        None
    };
    let snapshot = viewport.snapshot.take();
    let preview = editor
        .pending_preview_capture
        .take()
        .filter(|_| !editor.dirty());
    if !viewport.visible
        || editor.screen != crate::editor::Screen::Editor
        || viewport.texture.is_none()
    {
        if let Some(request) = mcp {
            request.unavailable();
        }
        if snapshot.is_some() {
            editor.notify("Show the 3D view before taking a snapshot.", true);
        }
        return;
    }
    if snapshot.is_none() && preview.is_none() && mcp.is_none() {
        return;
    }
    viewport.capturing = true;
    viewport.refresh.remaining = viewport.refresh.remaining.max(2);
    let revision = editor.revision;
    commands
        .spawn(Screenshot::image(viewport.target.clone()))
        .observe(
            move |capture: On<ScreenshotCaptured>, mut editor: ResMut<Editor>| {
                if let Some(request) = mcp.take() {
                    request.send(&capture.image, revision);
                }
                if let Some(path) = snapshot.as_ref() {
                    match write_png(&capture.image, path) {
                        Ok(()) => {
                            editor.notify(format!("Snapshot saved to {}", path.display()), false)
                        }
                        Err(error) => {
                            editor.notify(format!("Could not export snapshot. {error}"), true)
                        }
                    }
                }
                if let Some(id) = preview.as_ref()
                    && (editor.local_id.as_ref() != Some(id) || editor.revision == revision)
                    && let Ok(root) = crate::storage::projects_dir()
                    && let Ok(bytes) = crate::storage::crop_preview_png(&capture.image)
                    && crate::storage::save_preview_bytes_in(&root, id, &bytes).is_ok()
                {
                    editor.library_dirty = true;
                }
            },
        );
}

fn write_png(image: &Image, path: &Path) -> Result<(), String> {
    let rgb = image
        .clone()
        .try_into_dynamic()
        .map_err(|error| error.to_string())?
        .to_rgb8();
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(folder).map_err(|error| error.to_string())?;
    rgb.write_to(staged.as_file_mut(), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    staged.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

#[derive(Component)]
struct PreviewCamera;
#[derive(Component)]
struct WallFrame;
#[derive(Component)]
pub(crate) struct CeilingSlab;
#[derive(Component)]
pub(crate) struct GlassPart;
#[derive(Component)]
pub(crate) struct WaterPart;
#[derive(Component)]
pub(crate) struct GroundTag;
#[derive(Component)]
pub(crate) struct LampShadePart;
#[derive(Component)]
struct Sun;
#[derive(Component)]
struct FillLight;
#[derive(Component)]
struct GroundPlane;

#[derive(Resource)]
struct SceneAssets {
    cube: Handle<Mesh>,
    rounded: Handle<Mesh>,
    cylinder: Handle<Mesh>,
    sphere: Handle<Mesh>,
    floor: Handle<Image>,
    studio_ground: Handle<StandardMaterial>,
    grass_ground: Handle<StandardMaterial>,
    stone_ground: Handle<StandardMaterial>,
}

// Source meshes and texture handles are immutable. Instance tint, finishes and
// lamp settings must not allocate another copy of a model in the cache.
type ModelCache = HashMap<String, Vec<(Handle<Mesh>, Handle<StandardMaterial>, bool)>>;

struct LevelEntities {
    root: Entity,
    y: f32,
    structure: Option<Entity>,
    roof: Option<Entity>,
    furniture: HashMap<u64, (Furniture, Entity)>,
    holes: [Vec<Vec<Point>>; 2],
}

#[derive(Resource, Default)]
struct SceneEntities {
    floors: Vec<LevelEntities>,
    excavations: Vec<Vec<Point>>,
    ground_centre: Point,
    whole_house: bool,
    models: ModelCache,
    catalog_generation: u64,
    previous: Option<Project>,
    revision: Option<u64>,
    ceiling_height: f32,
}

fn mipmapped_repeat_image(bytes: &[u8], linear: bool) -> Image {
    let mut image = decode_texture(bytes).expect("bundled ground texture");
    if linear {
        image.texture_descriptor.format = TextureFormat::Rgba8Unorm;
    }
    let base =
        image::RgbaImage::from_raw(image.width(), image.height(), image.data.take().unwrap())
            .unwrap();
    let levels = finishes::mip_chain(base);
    image.texture_descriptor.mip_level_count = levels.len() as u32;
    image.data = Some(
        levels
            .into_iter()
            .flat_map(image::RgbaImage::into_raw)
            .collect(),
    );
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.address_mode_u = ImageAddressMode::Repeat;
    sampler.address_mode_v = ImageAddressMode::Repeat;
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

fn setup_scene(
    mut commands: Commands,
    mut viewport: ResMut<SceneViewport>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    viewport.target = images.add(Image::new_target_texture(
        viewport.size.x,
        viewport.size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let cylinder = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(24));
    let sphere = meshes.add(Sphere::new(0.5).mesh().uv(24, 16));
    let ground_mesh = meshes.add(crate::site::terrain(&[], Point::default(), 320.));

    let studio_ground = materials.add(surface([218, 228, 223]));
    let grass_color = images.add(mipmapped_repeat_image(
        include_bytes!("../assets/ground/grass.jpg"),
        false,
    ));
    let grass_normal = images.add(mipmapped_repeat_image(
        include_bytes!("../assets/ground/grass_normal.jpg"),
        true,
    ));
    let grass_ground = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(grass_color),
        normal_map_texture: Some(grass_normal),
        perceptual_roughness: 0.92,
        reflectance: 0.14,
        ..default()
    });
    let stone_color = images.add(mipmapped_repeat_image(
        &finishes::map_bytes("stone_floor", "colour"),
        false,
    ));
    let stone_normal = images.add(mipmapped_repeat_image(
        &finishes::map_bytes("stone_floor", "normal"),
        true,
    ));
    let stone_ground = materials.add(StandardMaterial {
        base_color: Color::srgb(0.92, 0.91, 0.88),
        base_color_texture: Some(stone_color),
        normal_map_texture: Some(stone_normal),
        perceptual_roughness: 0.85,
        reflectance: 0.24,
        ..default()
    });

    commands.insert_resource(SceneAssets {
        cube: cube.clone(),
        rounded: meshes.add(soft_box()),
        cylinder,
        sphere,
        floor: images.add(wood_texture()),
        studio_ground: studio_ground.clone(),
        grass_ground,
        stone_ground,
    });
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.91, 0.96, 1.0),
        brightness: 650.0,
        ..default()
    });
    commands.spawn((
        Sun,
        DirectionalLight {
            illuminance: 11_500.0,
            color: Color::srgb(1.0, 0.96, 0.90),
            shadows_enabled: true,
            ..default()
        },
        RenderLayers::layer(0).with(SHADOW_ONLY_LAYER),
        CascadeShadowConfigBuilder {
            first_cascade_far_bound: 9.0,
            maximum_distance: 130.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(-6.0, 14.0, -4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        FillLight,
        DirectionalLight {
            illuminance: 4100.0,
            color: Color::srgb(0.82, 0.91, 1.0),
            ..default()
        },
        Transform::from_xyz(3.0, 5.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        PreviewCamera,
        Camera3d::default(),
        bevy::camera::Exposure::default(),
        Camera {
            order: -1,
            clear_color: Color::srgb_u8(220, 231, 225).into(),
            ..default()
        },
        Hdr,
        // Keep highlight roll-off close to the AgX view transform in Cycles.
        Tonemapping::AgX,
        ColorGrading {
            global: ColorGradingGlobal {
                post_saturation: 1.32,
                exposure: -0.65,
                ..default()
            },
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: FOV,
            far: 55_000.0,
            ..default()
        }),
        RenderTarget::Image(viewport.target.clone().into()),
        viewport.transform(),
    ));
    commands.spawn((
        GroundPlane,
        GroundTag,
        Mesh3d(ground_mesh),
        MeshMaterial3d(studio_ground),
        Transform::from_xyz(0.0, -0.02, 0.0),
    ));
}

// Render one larger frame for a small docked preview. Preserve the lens and
// aspect, then return to the inexpensive preview size on the following frame.
fn capture_size(size: UVec2) -> UVec2 {
    let v = size.as_vec2();
    let scale = (640. / v.x)
        .max(400. / v.y)
        .max(1.)
        .min(2560. / v.max_element());
    (v * scale).round().as_uvec2().max(UVec2::ONE)
}

fn update_viewport(
    mut viewport: ResMut<SceneViewport>,
    editor: Res<Editor>,
    catalog: Res<Catalog>,
    mut contexts: EguiContexts,
    mut redraw: MessageWriter<bevy::window::RequestRedraw>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<
        (
            &mut Camera,
            &mut Transform,
            &mut Projection,
            &mut bevy::camera::Exposure,
        ),
        With<PreviewCamera>,
    >,
) {
    if viewport.texture.is_none() {
        viewport.texture =
            Some(contexts.add_image(EguiTextureHandle::Strong(viewport.target.clone())));
    }
    let output = if std::mem::take(&mut viewport.capturing) {
        capture_size(viewport.size)
    } else {
        viewport.size
    };
    if viewport.allocated != output
        && let Some(image) = images.get_mut(&viewport.target)
    {
        image.resize(Extent3d {
            width: output.x,
            height: output.y,
            depth_or_array_layers: 1,
        });
        viewport.allocated = output;
    }
    let revised = viewport
        .refresh
        .last
        .as_ref()
        .is_some_and(|last| last.revision != editor.revision);
    viewport.update_framing(&editor, revised);
    if let Ok((mut camera, mut transform, mut lens, mut exposure)) = cameras.single_mut() {
        exposure.ev100 = bevy::camera::Exposure::default().ev100 - viewport.exposure;
        if let Projection::Perspective(lens) = &mut *lens {
            lens.fov = viewport.fov;
        }
        let next = viewport.transform();
        let visible = viewport.visible && editor.screen == crate::editor::Screen::Editor;
        let key = visible.then_some(FrameKey {
            revision: editor.revision,
            catalog: catalog.generation,
            size: output,
            transform: next,
            walls: viewport.show_walls,
            ceiling: viewport.ceiling_mode,
            house: editor.whole_house,
            lens: viewport.fov,
            exposure: viewport.exposure,
        });
        camera.is_active = viewport.refresh.draw(key);
        if camera.is_active {
            redraw.write(bevy::window::RequestRedraw);
        }
        if *transform != next {
            *transform = next;
        }
    }
}

const SHADOW_ONLY_LAYER: usize = 1;

type SunLightQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut DirectionalLight),
    (With<Sun>, Without<FillLight>),
>;
type CeilingQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Visibility, &'static mut RenderLayers),
    (With<CeilingSlab>, Without<WallFrame>),
>;

#[allow(clippy::too_many_arguments)]
fn apply_scene_controls(
    view: Res<SceneViewport>,
    editor: Res<Editor>,
    assets: Res<SceneAssets>,
    scene: Res<SceneEntities>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut frames: Query<&mut Visibility, (With<WallFrame>, Without<CeilingSlab>)>,
    mut ceilings: CeilingQuery,
    mut sun: SunLightQuery,
    mut fill: Query<&mut DirectionalLight, (With<FillLight>, Without<Sun>)>,
    mut cameras: Query<&mut Camera, With<PreviewCamera>>,
    mut ground: Query<&mut MeshMaterial3d<StandardMaterial>, With<GroundPlane>>,
) {
    let env = &editor.project.environment;
    let wall_vis = if view.show_walls {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut frames {
        if *v != wall_vis {
            *v = wall_vis;
        }
    }
    let ceiling_height = if scene.ceiling_height > 0.5 {
        scene.ceiling_height
    } else {
        2.7
    };
    let ceiling_enabled = env.ceilings && view.show_walls && view.ceiling_mode != CeilingMode::Hide;
    let ceiling_visible_to_camera = editor.whole_house
        || match view.ceiling_mode {
            CeilingMode::Auto => view.is_eye_level(ceiling_height),
            CeilingMode::Show => true,
            CeilingMode::Hide => false,
        };
    let ceiling_vis = if ceiling_enabled {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let ceiling_layer = if ceiling_visible_to_camera {
        RenderLayers::layer(0)
    } else {
        RenderLayers::layer(SHADOW_ONLY_LAYER)
    };
    for (mut v, mut layers) in &mut ceilings {
        if *v != ceiling_vis {
            *v = ceiling_vis;
        }
        if *layers != ceiling_layer {
            *layers = ceiling_layer.clone();
        }
    }

    let solar = SolarState::compute(env.time_of_day, env.sun_azimuth, env.ground);
    if let Ok((mut transform, mut light)) = sun.single_mut() {
        let orientation = Transform::from_translation(solar.light_from_dir * 16.0)
            .looking_at(Vec3::ZERO, Vec3::Y);
        if *transform != orientation {
            *transform = orientation;
        }
        light.illuminance = solar.sun_illuminance;
        light.color = Color::srgb(solar.sun_color[0], solar.sun_color[1], solar.sun_color[2]);
    }
    if let Ok(mut light) = fill.single_mut() {
        light.illuminance = solar.fill_illuminance;
        light.color = Color::srgb(
            solar.fill_color[0],
            solar.fill_color[1],
            solar.fill_color[2],
        );
    }
    ambient.brightness = solar.ambient_brightness;
    ambient.color = Color::srgb(
        solar.ambient_color[0],
        solar.ambient_color[1],
        solar.ambient_color[2],
    );
    if let Ok(mut camera) = cameras.single_mut() {
        camera.clear_color = Color::srgb(
            solar.sky_clear_color[0],
            solar.sky_clear_color[1],
            solar.sky_clear_color[2],
        )
        .into();
    }
    if let Ok(mut mat) = ground.single_mut() {
        let desired = match env.ground {
            GroundStyle::Studio => &assets.studio_ground,
            GroundStyle::Grass => &assets.grass_ground,
            GroundStyle::Stone => &assets.stone_ground,
        };
        if mat.0 != *desired {
            mat.0 = desired.clone();
        }
    }
}

fn surface(rgb: [u8; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
        perceptual_roughness: 0.81,
        reflectance: 0.24,
        ..default()
    }
}

fn wood_texture() -> Image {
    const SIZE: usize = 192;
    let mut bytes = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        let row = y / 32;
        for x in 0..SIZE {
            let timber = ((y * 17 + x / 7 * 13 + (x * y) % 13) % 21) as u8;
            let base = 205 + ((row * 73 + 19) % 36) as u8;
            let value = if y % 32 == 0 || (x + row * 67) % SIZE == 0 {
                base - 34
            } else {
                base.saturating_add(timber / 2)
            };
            bytes.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE as u32,
            height: SIZE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.address_mode_u = ImageAddressMode::Repeat;
    sampler.address_mode_v = ImageAddressMode::Repeat;
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

#[allow(clippy::too_many_arguments)]
fn sync_project(
    mut commands: Commands,
    mut paint_maps: Local<FinishMaps>,
    editor: Res<Editor>,
    catalog: Res<Catalog>,
    assets: Res<SceneAssets>,
    scene: ResMut<SceneEntities>,
    ground_plane: Query<Entity, With<GroundPlane>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let scene = scene.into_inner();
    if editor.screen == crate::editor::Screen::Home {
        if scene.previous.take().is_some() {
            for level in scene.floors.drain(..) {
                commands.entity(level.root).despawn();
            }
            scene.models.clear();
            scene.revision = None;
            *paint_maps = FinishMaps::default();
        }
        return;
    }
    let catalog_changed = scene.catalog_generation != catalog.generation;
    scene.catalog_generation = catalog.generation;
    let document = &editor.project;
    let visible_count = editor.visible_levels();
    if scene.revision == Some(editor.revision)
        && !catalog_changed
        && scene.floors.len() == visible_count
        && scene.whole_house == editor.whole_house
    {
        return;
    }
    scene.whole_house = editor.whole_house;
    scene.ceiling_height = document.wall_height() as f32;
    let previous = scene.previous.as_ref();
    let env = &document.environment;
    let structure_settings = previous.is_none_or(|old| {
        old.environment.ceilings != env.ceilings
            || old.environment.baseboards != env.baseboards
            || old.environment.crown_molding != env.crown_molding
            || old.environment.ground != env.ground
    });
    let lights_master_changed =
        previous.is_none_or(|old| old.environment.lights_on != env.lights_on);
    let base_y = -(document.elevation(document.active) as f32);
    if let Ok(ground) = ground_plane.single() {
        let below = document.level(0);
        let holes = crate::site::excavations(below);
        let centre = below.walls.first().map_or_else(
            || {
                below
                    .furniture
                    .first()
                    .map_or(Point::default(), |f| f.position)
            },
            |w| w.a,
        );
        let centre = Point::new(
            (centre.x / 50.).round() * 50.,
            (centre.y / 50.).round() * 50.,
        );
        if holes != scene.excavations || centre != scene.ground_centre {
            scene.ground_centre = centre;
            scene.excavations = holes;
            commands
                .entity(ground)
                .insert(Mesh3d(meshes.add(crate::site::terrain(
                    &scene.excavations,
                    centre,
                    320.,
                ))));
        }
        commands
            .entity(ground)
            .insert(Transform::from_xyz(0., base_y - 0.02, 0.));
    }
    while scene.floors.len() > visible_count {
        if let Some(level) = scene.floors.pop() {
            commands.entity(level.root).despawn();
        }
    }
    for (index, project) in document.levels().enumerate().take(visible_count) {
        let y = base_y + document.elevation(index) as f32;
        if index == scene.floors.len() {
            let root = commands
                .spawn((Transform::from_xyz(0., y, 0.), Visibility::default()))
                .id();
            scene.floors.push(LevelEntities {
                root,
                y,
                structure: None,
                roof: None,
                furniture: HashMap::new(),
                holes: Default::default(),
            });
        }
        let level = &mut scene.floors[index];
        if y != level.y {
            commands
                .entity(level.root)
                .insert(Transform::from_xyz(0., y, 0.));
            level.y = y;
        }
        let old = previous.and_then(|doc| (index < doc.level_count()).then(|| doc.level(index)));
        let holes = [document.apertures(index), document.apertures(index + 1)];
        let structure_changed = level.structure.is_none()
            || structure_settings
            || holes != level.holes
            || (catalog_changed && project.openings.iter().any(|o| o.model.is_some()))
            || old.is_none_or(|old| {
                old.walls != project.walls
                    || old.openings != project.openings
                    || old.floor != project.floor
                    || old.room_styles != project.room_styles
            });
        if structure_changed {
            if let Some(entity) = level.structure.take() {
                commands.entity(entity).despawn();
            }
            level.holes = holes;
            let entity = spawn_structure(
                &mut commands,
                project,
                index,
                env,
                &level.holes,
                &catalog,
                &mut scene.models,
                &assets,
                &mut meshes,
                &mut materials,
                &mut images,
                &mut paint_maps,
            );
            commands.entity(entity).insert(ChildOf(level.root));
            level.structure = Some(entity);
        }
        let above = document.levels().nth(index + 1);
        let roof_changed = structure_changed
            || previous.is_none_or(|p| {
                p.roof != document.roof
                    || p.levels().nth(index + 1).map(|l| &l.walls) != above.map(|l| &l.walls)
            });
        if (roof_changed || !editor.whole_house)
            && let Some(root) = level.roof.take()
        {
            commands.entity(root).despawn();
        }
        if editor.whole_house
            && level.roof.is_none()
            && let Some(roof) = &document.roof
        {
            let root = commands
                .spawn((
                    Transform::IDENTITY,
                    Visibility::default(),
                    WallFrame,
                    ChildOf(level.root),
                ))
                .id();
            level.roof = Some(root);
            let surface_material = paint_maps.material(&roof.finish, &mut images, &mut materials);
            let end_material = materials.add(surface(
                project.walls.first().map_or([227, 218, 206], |w| w.color),
            ));
            for (mesh, end) in roof.meshes(project, above) {
                let mat = if end {
                    &end_material
                } else {
                    &surface_material
                };
                commands.spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(mat.clone()),
                    ChildOf(root),
                ));
            }
        }
        if !catalog_changed
            && !lights_master_changed
            && old.is_some_and(|p| p.furniture == project.furniture)
            && !level.furniture.is_empty()
        {
            continue;
        }

        let active_furniture: HashMap<_, _> = project
            .furniture
            .iter()
            .map(|item| (item.id, item))
            .collect();
        level.furniture.retain(|id, (old, entity)| {
            let matches = active_furniture.get(id).copied().filter(|item| {
                !catalog_changed
                    && (!lights_master_changed
                        || !lighting::is_lamp(item, catalog.get(&item.asset)))
                    && (!item.site().is_some_and(|k| k.relief()) || old == *item)
                    && old.name == item.name
                    && old.asset == item.asset
                    && old.color == item.color
                    && old.finishes == item.finishes
                    && old.stairs == item.stairs
                    && old.light == item.light
                    && (old.scale().abs() == item.scale().abs()
                        || (item.site().is_none()
                            && !item.structural()
                            && item.finishes.is_empty()
                            && !lighting::is_lamp(item, catalog.get(&item.asset))))
            });
            if let Some(item) = matches {
                if old != item {
                    commands.entity(*entity).insert(item.transform());
                    old.clone_from(item);
                }
            } else {
                commands.entity(*entity).despawn();
            }
            matches.is_some()
        });
        for item in &project.furniture {
            level.furniture.entry(item.id).or_insert_with(|| {
                let entry = catalog.get(&item.asset);
                let lamp_active = env
                    .lights_on
                    .then(|| lighting::effective_lamp(item, entry))
                    .flatten()
                    .filter(|cfg| cfg.enabled && cfg.intensity > 0.001);
                let entity = spawn_furniture(
                    &mut commands,
                    item,
                    entry,
                    lamp_active,
                    &assets,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                    &mut scene.models,
                    &mut paint_maps,
                );
                commands.entity(entity).insert(ChildOf(level.root));
                (item.clone(), entity)
            });
        }
    }
    let used: std::collections::HashSet<_> = document
        .asset_ids()
        .map(crate::catalog::canonical_id)
        .collect();
    scene
        .models
        .retain(|asset, _| used.contains(asset.as_str()));
    paint_maps.retain_used(document);
    scene.previous = Some(document.clone());
    scene.revision = Some(editor.revision);
}

fn room_ceiling_height(project: &Storey, room: &crate::model::RoomFace) -> f32 {
    let mut sum = 0.0_f64;
    let mut count = 0usize;
    for p in &room.perimeter {
        for w in &project.walls {
            if w.contains_point(*p) {
                sum += w.height;
                count += 1;
            }
        }
    }
    if count > 0 {
        (sum / count as f64) as f32
    } else {
        project.walls.first().map_or(2.7, |w| w.height as f32)
    }
}

fn mitered_wall_box(
    start: f32,
    end: f32,
    length: f32,
    height: f32,
    thickness: f32,
    start_cut: [f32; 2],
    end_cut: [f32; 2],
) -> Mesh {
    let mut mesh = Mesh::from(Cuboid::new(end - start, height, thickness));
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(vertices)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for v in vertices {
            let side = usize::from(v[2] > 0.);
            if start.abs() < 1e-5 && v[0] < 0. {
                v[0] += start_cut[side];
            } else if (end - length).abs() < 1e-5 && v[0] > 0. {
                v[0] += end_cut[side];
            }
        }
    }
    mesh.duplicate_vertices();
    mesh.compute_flat_normals();
    mesh
}

#[allow(clippy::too_many_arguments)]
fn spawn_structure(
    commands: &mut Commands,
    project: &Storey,
    index: usize,
    env: &lighting::Environment,
    holes: &[Vec<Vec<Point>>; 2],
    catalog: &Catalog,
    cache: &mut ModelCache,
    assets: &SceneAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    paint_maps: &mut FinishMaps,
) -> Entity {
    let root = commands
        .spawn((Transform::IDENTITY, Visibility::default()))
        .id();
    let plinth_material = (index > 0 || env.ground != GroundStyle::Studio).then(|| {
        materials.add(StandardMaterial {
            perceptual_roughness: 0.90,
            ..surface([196, 192, 184])
        })
    });
    for room in project.faces() {
        let style = project.style(&room);
        let finish = style.and_then(|s| s.finishes.get(finishes::FLOOR));
        let floor = if let Some(f) = finish {
            paint_maps.material(f, images, materials)
        } else {
            materials.add(StandardMaterial {
                base_color_texture: Some(assets.floor.clone()),
                perceptual_roughness: 0.67,
                ..surface(style.map_or(project.floor, |s| s.floor))
            })
        };
        for mesh in cut(&room.polygon, &holes[0]).iter().filter_map(floor_mesh) {
            let mesh = room_material_uv(mesh, finish);
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(floor.clone()),
                ChildOf(root),
            ));
        }
        if let Some(plinth_mat) = &plinth_material {
            for mesh in cut(&room.perimeter, &holes[0])
                .iter()
                .filter_map(|profile| {
                    slab_mesh(profile, if index > 0 { -0.15 } else { -0.08 }, 0.004)
                })
            {
                commands.spawn((
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(plinth_mat.clone()),
                    ChildOf(root),
                ));
            }
        }
        if env.ceilings {
            let ceiling_h = room_ceiling_height(project, &room);
            let finish = style.and_then(|s| s.finishes.get(finishes::CEILING));
            let ceil_mat = if let Some(f) = finish {
                paint_maps.material(f, images, materials)
            } else {
                materials.add(StandardMaterial {
                    perceptual_roughness: 0.89,
                    reflectance: 0.18,
                    ..surface(style.map_or(crate::model::default_ceiling_color(), |s| s.ceiling))
                })
            };
            for mesh in cut(&room.perimeter, &holes[1])
                .iter()
                .filter_map(|p| slab_mesh(p, ceiling_h - 0.006, ceiling_h - 0.001))
            {
                let mesh = room_material_uv(mesh, finish);
                commands.spawn((
                    CeilingSlab,
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(ceil_mat.clone()),
                    Visibility::Inherited,
                    RenderLayers::layer(SHADOW_ONLY_LAYER),
                    ChildOf(root),
                ));
            }
        }
    }
    let wall_frames = materials.add(StandardMaterial {
        perceptual_roughness: 0.44,
        reflectance: 0.34,
        ..surface([236, 230, 218])
    });
    let trim_material = materials.add(StandardMaterial {
        perceptual_roughness: 0.38,
        reflectance: 0.36,
        ..surface([244, 241, 234])
    });
    let wood = materials.add(StandardMaterial {
        perceptual_roughness: 0.56,
        ..surface([157, 105, 61])
    });
    let metal = materials.add(StandardMaterial {
        metallic: 0.72,
        perceptual_roughness: 0.32,
        ..surface([100, 89, 72])
    });
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.76, 0.88, 0.92, 0.22),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.06,
        reflectance: 0.75,
        ..default()
    });
    for (wall_idx, wall) in project.walls.iter().enumerate() {
        let length = wall.length() as f32;
        if length < 0.0001 {
            continue;
        }
        let angle = (wall.b.y - wall.a.y).atan2(wall.b.x - wall.a.x) as f32;
        let frame = commands
            .spawn((
                WallFrame,
                Transform::from_xyz(wall.a.x as f32, 0., wall.a.y as f32)
                    .with_rotation(Quat::from_rotation_y(-angle)),
                Visibility::default(),
                ChildOf(root),
            ))
            .id();
        let openings: Vec<_> = project
            .openings
            .iter()
            .filter(|o| o.wall == wall.id)
            .collect();
        let wall_material = materials.add(surface(wall.color));
        let sides = [finishes::SIDE_A, finishes::SIDE_B].map(|key| {
            wall.finishes
                .get(key)
                .map(|f| (f, paint_maps.material(f, images, materials)))
        });
        let t = wall.thickness as f32;
        let wall_h = wall.height as f32;
        let start_cut = project.join_cut(wall, true).map(|v| v as f32);
        let end_cut = project.join_cut(wall, false).map(|v| v as f32);
        for [start, end, bottom, top] in wall_sections(length, wall_h, 0., 0., &openings) {
            let mesh = mitered_wall_box(start, end, length, top - bottom, t, start_cut, end_cut);
            let offset = Vec3::new((start + end) * 0.5, (bottom + top) * 0.5, 0.);
            let mut segment = |geometry: Mesh, mat: Handle<StandardMaterial>| {
                commands.spawn((
                    Mesh3d(meshes.add(geometry)),
                    MeshMaterial3d(mat),
                    Transform::from_translation(offset),
                    ChildOf(frame),
                ));
            };
            if sides.iter().all(Option::is_none) {
                segment(mesh, wall_material.clone());
            } else {
                let side_for = |n: Vec3| {
                    if n.z > 0.999 {
                        Some(0)
                    } else if n.z < -0.999 {
                        Some(1)
                    } else {
                        None
                    }
                };
                if let Some(bare) = project_mesh(&mesh, Vec3::ONE, offset, [1.; 2], |n| {
                    side_for(n).is_none_or(|i| sides[i].is_none())
                }) {
                    segment(bare, wall_material.clone());
                }
                for (i, side) in sides.iter().enumerate() {
                    if let Some((finish, mat)) = side
                        && let Some(geometry) = project_mesh(
                            &mesh,
                            Vec3::ONE,
                            offset,
                            finishes::texture(&finish.texture).unwrap().metres,
                            |n| side_for(n) == Some(i),
                        )
                    {
                        segment(geometry, mat.clone());
                    }
                }
            }

            // Architectural baseboards along floor-touching solid wall spans.
            let trim_bias = (wall_idx % 4) as f32 * 0.0004;
            if env.baseboards && bottom < 0.01 && (top - bottom) >= 0.14 {
                let board_h = 0.095_f32;
                let board =
                    mitered_wall_box(start, end, length, board_h, t + 0.024, start_cut, end_cut);
                commands.spawn((
                    Mesh3d(meshes.add(board)),
                    MeshMaterial3d(trim_material.clone()),
                    Transform::from_xyz(
                        (start + end) * 0.5,
                        board_h * 0.5 + 0.004 + trim_bias,
                        0.0,
                    ),
                    ChildOf(frame),
                ));
            }

            // Optional architectural crown molding along wall tops.
            // Kept 8 mm below wall_h (2 mm below the ceiling underside, with tiny per-wall bias)
            // so its top face never Z-fights with wall top caps, ceiling slabs, or T-junctions.
            if env.crown_molding && (top - wall_h).abs() < 0.01 && (top - bottom) >= 0.16 {
                let upper_h = 0.042_f32;
                let lower_h = 0.032_f32;
                let crown_top = wall_h - 0.008 - trim_bias;
                let upper =
                    mitered_wall_box(start, end, length, upper_h, t + 0.046, start_cut, end_cut);
                let lower = mitered_wall_box(
                    start,
                    end,
                    length,
                    lower_h + 0.003,
                    t + 0.024,
                    start_cut,
                    end_cut,
                );
                commands.spawn((
                    Mesh3d(meshes.add(upper)),
                    MeshMaterial3d(trim_material.clone()),
                    Transform::from_xyz((start + end) * 0.5, crown_top - upper_h * 0.5, 0.0),
                    ChildOf(frame),
                ));
                commands.spawn((
                    Mesh3d(meshes.add(lower)),
                    MeshMaterial3d(trim_material.clone()),
                    Transform::from_xyz(
                        (start + end) * 0.5,
                        crown_top - upper_h - lower_h * 0.5 + 0.0015,
                        0.0,
                    ),
                    ChildOf(frame),
                ));
            }
        }
        for opening in openings {
            if opening.kind == OpeningKind::Door && opening.sill < 0.001 {
                shape(
                    commands,
                    frame,
                    &assets.cube,
                    &wood,
                    Vec3::new(opening.offset as f32, -0.003, 0.0),
                    Vec3::new(opening.width as f32, 0.018, t),
                );
            }
            if let Some(model) = opening
                .model
                .as_ref()
                .and_then(|id| catalog.get(id))
                .filter(|e| !e.model.is_empty())
            {
                let fitted = opening.fitted_model(wall, model);
                let node = spawn_furniture(
                    commands,
                    &fitted,
                    Some(model),
                    None,
                    assets,
                    meshes,
                    materials,
                    images,
                    cache,
                    paint_maps,
                );
                commands.entity(node).insert((ChildOf(root), WallFrame));
                continue;
            }
            let mut painted = HashMap::new();
            for (slot, finish) in &opening.finishes {
                painted.insert(
                    slot.as_str(),
                    paint_maps.material(finish, images, materials),
                );
            }
            opening_parts(opening, t, |key, transform| {
                let mut mesh = assets.cube.clone();
                let mat = if let Some(mat) = painted.get(key) {
                    let finish = &opening.finishes[key];
                    let period = finishes::texture(&finish.texture).unwrap().metres;
                    if let Some(g) = project_mesh(
                        meshes.get(&mesh).unwrap(),
                        transform.scale,
                        Vec3::ZERO,
                        period,
                        |_| true,
                    ) {
                        mesh = meshes.add(g);
                    }
                    mat
                } else {
                    match key {
                        finishes::LEAF => &wood,
                        finishes::HANDLE => &metal,
                        "glass" => &glass,
                        _ => &wall_frames,
                    }
                };
                let mut entity = commands.spawn((
                    Mesh3d(mesh),
                    MeshMaterial3d(mat.clone()),
                    transform,
                    ChildOf(frame),
                ));
                if key == "glass" {
                    entity.insert((GlassPart, NotShadowCaster));
                }
            });
        }
    }
    root
}

pub(crate) fn wall_sections(
    length: f32,
    height: f32,
    before: f32,
    after: f32,
    openings: &[&Opening],
) -> Vec<[f32; 4]> {
    let holes: Vec<_> = openings
        .iter()
        .map(|opening| {
            let left = (opening.offset - opening.width * 0.5) as f32;
            let right = (opening.offset + opening.width * 0.5) as f32;
            [
                left.clamp(0.0, length),
                right.clamp(0.0, length),
                (opening.sill as f32).clamp(0.0, height),
                ((opening.sill + opening.height) as f32).clamp(0.0, height),
            ]
        })
        .collect();
    let mut edges = vec![before, length + after];
    for &[left, right, _, _] in &holes {
        edges.extend([left, right]);
    }
    edges.sort_by(f32::total_cmp);

    let mut sections = Vec::new();
    for span in edges.windows(2).filter(|span| span[1] - span[0] > 0.00001) {
        let center = (span[0] + span[1]) * 0.5;
        let mut cuts: Vec<_> = holes
            .iter()
            .filter(|hole| hole[0] < center && center < hole[1])
            .collect();
        cuts.sort_by(|a, b| a[2].total_cmp(&b[2]));
        let mut bottom = 0.0;
        for cut in cuts {
            if cut[2] > bottom {
                sections.push([span[0], span[1], bottom, cut[2]]);
            }
            bottom = bottom.max(cut[3]);
        }
        if height > bottom {
            sections.push([span[0], span[1], bottom, height]);
        }
    }
    sections
}

pub(crate) fn opening_parts(
    o: &Opening,
    depth: f32,
    mut visit: impl FnMut(&'static str, Transform),
) {
    let (w, h) = (o.width as f32, o.height as f32);
    let trim = 0.045_f32.min(w * 0.12).min(h * 0.12);
    let at = Vec3::new(o.offset as f32, o.sill as f32, 0.);
    let mut part = |slot, x, y, z, width, height, depth| {
        visit(
            slot,
            Transform::from_translation(at + Vec3::new(x, y, z))
                .with_scale(Vec3::new(width, height, depth)),
        );
    };
    for side in [-1., 1.] {
        part(
            finishes::FRAME,
            side * (w - trim) * 0.5,
            h * 0.5,
            0.,
            trim,
            h,
            depth + 0.028,
        );
    }
    part(
        finishes::FRAME,
        0.,
        h - trim * 0.5,
        0.,
        w - 2. * trim,
        trim,
        depth + 0.028,
    );
    if o.kind == OpeningKind::Window {
        part(
            finishes::FRAME,
            0.,
            trim * 0.45,
            0.,
            w + 0.05,
            trim * 0.9,
            depth + 0.065,
        );
        part(
            finishes::FRAME,
            0.,
            h * 0.5,
            0.,
            trim * 0.72,
            h - 2. * trim,
            0.055,
        );
        part(
            "glass",
            0.,
            h * 0.5,
            0.,
            w - 2. * trim,
            h - 2. * trim,
            0.007,
        );
    } else {
        let (hinge, dir) = o.leaf();
        let width = w - 2. * trim;
        let pivot = at + Vec3::X * hinge as f32 * (1. - 2. * trim / w);
        let rot = Quat::from_rotation_y(-dir.y.atan2(dir.x) as f32);
        for (role, pos, size) in [
            (
                finishes::LEAF,
                Vec3::new(width * 0.5, (h - trim) * 0.5, 0.),
                Vec3::new(width, h - trim - 0.012, 0.04),
            ),
            (
                finishes::HANDLE,
                Vec3::new(width - 0.08, h * 0.5, 0.),
                Vec3::new(0.085, 0.026, 0.12),
            ),
        ] {
            visit(
                role,
                Transform::from_translation(pivot + rot * pos)
                    .with_rotation(rot)
                    .with_scale(size),
            );
        }
    }
}

fn room_material_uv(mesh: Mesh, finish: Option<&finishes::Finish>) -> Mesh {
    finish
        .and_then(|f| finishes::texture(&f.texture))
        .and_then(|spec| project_mesh(&mesh, Vec3::ONE, Vec3::ZERO, spec.metres, |_| true))
        .unwrap_or(mesh)
}

fn floor_mesh(profile: &Profile) -> Option<Mesh> {
    let points = &profile.points;
    let order = profile.triangulate()?;
    let mut indices = Vec::with_capacity(order.len());
    for face in order.chunks_exact(3) {
        let [a, b, c] = [points[face[0]], points[face[1]], points[face[2]]];
        let sign = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        indices.extend([
            face[0] as u32,
            face[if sign > 0.0 { 2 } else { 1 }] as u32,
            face[if sign > 0.0 { 1 } else { 2 }] as u32,
        ]);
    }
    Some(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            points
                .iter()
                .map(|p| [p.x as f32, 0.006, p.y as f32])
                .collect::<Vec<_>>(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; points.len()])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            points
                .iter()
                .map(|p| [(p.x / 1.7) as f32, (p.y / 1.45) as f32])
                .collect::<Vec<_>>(),
        )
        .with_inserted_indices(Indices::U32(indices)),
    )
}

/// Solid extruded polygon slab (`y_bottom..y_top`) with top, bottom, and perimeter rim faces.
pub(crate) fn slab_mesh(profile: &Profile, y_bottom: f32, y_top: f32) -> Option<Mesh> {
    let points = &profile.points;
    let order = profile.triangulate()?;
    let n = points.len();
    let mut positions = Vec::with_capacity(n * 2 + n * 4);
    let mut normals = Vec::with_capacity(n * 2 + n * 4);
    let mut uvs = Vec::with_capacity(n * 2 + n * 4);
    let mut indices = Vec::with_capacity(order.len() * 2 + n * 6);

    // Top face (+Y)
    for p in points {
        positions.push([p.x as f32, y_top, p.y as f32]);
        normals.push([0.0, 1.0, 0.0]);
        uvs.push([p.x as f32, p.y as f32]);
    }
    // Bottom face (-Y)
    let bot_base = n as u32;
    for p in points {
        positions.push([p.x as f32, y_bottom, p.y as f32]);
        normals.push([0.0, -1.0, 0.0]);
        uvs.push([p.x as f32, p.y as f32]);
    }
    for face in order.chunks_exact(3) {
        let [a, b, c] = [points[face[0]], points[face[1]], points[face[2]]];
        let sign = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        let (i0, i1, i2) = (
            face[0] as u32,
            face[if sign > 0.0 { 2 } else { 1 }] as u32,
            face[if sign > 0.0 { 1 } else { 2 }] as u32,
        );
        indices.extend([i0, i1, i2]);
        // Reversed winding for downward-facing underside
        indices.extend([bot_base + i0, bot_base + i2, bot_base + i1]);
    }

    // Inner rings have exposed faces pointing into the hole.
    for (ring, points) in profile.rings().enumerate() {
        let n = points.len();
        let poly_area: f64 = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(a, b)| a.cross(*b))
            .sum();
        let orient = if (poly_area >= 0.0) == (ring == 0) {
            1.0_f32
        } else {
            -1.0_f32
        };
        for i in 0..n {
            let a = points[i];
            let b = points[(i + 1) % n];
            let dx = (b.x - a.x) as f32;
            let dz = (b.y - a.y) as f32;
            let len = dx.hypot(dz);
            if len < 1e-5 {
                continue;
            }
            let nx = (dz / len) * orient;
            let nz = (-dx / len) * orient;
            let base = positions.len() as u32;
            positions.extend([
                [a.x as f32, y_bottom, a.y as f32],
                [b.x as f32, y_bottom, b.y as f32],
                [b.x as f32, y_top, b.y as f32],
                [a.x as f32, y_top, a.y as f32],
            ]);
            normals.extend([[nx, 0.0, nz]; 4]);
            uvs.extend([
                [0.0, 0.0],
                [len, 0.0],
                [len, y_top - y_bottom],
                [0.0, y_top - y_bottom],
            ]);
            if orient > 0.0 {
                indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            } else {
                indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    }

    Some(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices)),
    )
}

fn shape(
    commands: &mut Commands,
    parent: Entity,
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    size: Vec3,
) -> Entity {
    commands
        .spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(position).with_scale(size),
            ChildOf(parent),
        ))
        .id()
}

fn soft_box() -> Mesh {
    const RADIUS: f32 = 0.095;
    const GRID: [f32; 8] = [-0.5, -0.475, -0.44, -0.405, 0.405, 0.44, 0.475, 0.5];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let inner = Vec3::splat(0.5 - RADIUS);
    for (normal, across) in [
        (Vec3::X, Vec3::Y),
        (Vec3::NEG_X, Vec3::Y),
        (Vec3::Y, Vec3::Z),
        (Vec3::NEG_Y, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (Vec3::NEG_Z, Vec3::X),
    ] {
        let upward = normal.cross(across);
        let start = positions.len() as u32;
        for y in GRID {
            for x in GRID {
                let point = normal * 0.5 + across * x + upward * y;
                let rounded_corner = point.clamp(-inner, inner);
                let vertex_normal = (point - rounded_corner).normalize();
                positions.push((rounded_corner + vertex_normal * RADIUS).to_array());
                normals.push(vertex_normal.to_array());
                uvs.push([x + 0.5, y + 0.5]);
            }
        }
        let side = GRID.len() as u32;
        for row in 0..side - 1 {
            for col in 0..side - 1 {
                let a = start + row * side + col;
                indices.extend([a, a + 1, a + side, a + 1, a + side + 1, a + side]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

#[allow(clippy::too_many_arguments)]
fn spawn_furniture(
    commands: &mut Commands,
    item: &Furniture,
    entry: Option<&CatalogItem>,
    lamp_active: Option<LampConfig>,
    assets: &SceneAssets,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cache: &mut ModelCache,
    paint_maps: &mut FinishMaps,
) -> Entity {
    let root = commands
        .spawn((item.transform(), Visibility::default()))
        .id();
    // Until the real mesh arrives, keep the footprint visible using the fallback box.
    // Parent lights and bulbs to the fixture. A drag updates only its transform.
    if let Some(cfg) = lamp_active {
        for lamp in lighting::fixture_lights(item, entry, cfg) {
            let [r, g, b] = lamp.color;
            commands.spawn((
                PointLight {
                    color: Color::srgb(r, g, b),
                    intensity: lamp.lumens,
                    range: lamp.range,
                    radius: lamp.radius,
                    shadows_enabled: true,
                    shadow_depth_bias: 0.06,
                    ..default()
                },
                RenderLayers::layer(0).with(SHADOW_ONLY_LAYER),
                Transform::from_translation(lamp.position),
                ChildOf(root),
            ));
            let bulb_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.96, 0.88),
                emissive: LinearRgba::rgb(r * 16.0, g * 14.0, b * 11.0),
                unlit: true,
                ..default()
            });
            commands.spawn((
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(bulb_mat),
                NotShadowCaster,
                Transform::from_translation(lamp.position).with_scale(
                    Vec3::splat((lamp.radius * 0.75).clamp(0.022, 0.045)) / item.scale().abs(),
                ),
                ChildOf(root),
            ));
        }
    }
    let is_lit = lamp_active.is_some();
    let glow_emissive = lamp_active.map(|cfg| {
        let [r, g, b] = lighting::kelvin_to_srgb(cfg.warmth);
        let boost = (0.75 + cfg.intensity * 1.15).clamp(0.4, 4.0);
        LinearRgba::rgb(r * boost, g * boost * 0.92, b * boost * 0.80)
    });
    if let Some(entry) = entry.filter(|entry| !entry.model.is_empty()) {
        let parts = cache.entry(entry.id.clone()).or_insert_with(|| {
            let mut handles = Vec::new();
            let mut textures = HashMap::new();
            for part in &entry.model {
                if part.positions.is_empty() || part.indices.is_empty() {
                    continue;
                }
                let mesh = meshes.add(
                    Mesh::new(
                        PrimitiveTopology::TriangleList,
                        RenderAssetUsages::default(),
                    )
                    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, part.positions.clone())
                    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, part.normals.clone())
                    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, part.uvs.clone())
                    .with_inserted_indices(Indices::U32(part.indices.clone())),
                );
                let map = part.texture.as_ref().and_then(|bytes| {
                    textures
                        .entry(bytes.as_ptr())
                        .or_insert_with(|| decode_texture(bytes).map(|image| images.add(image)))
                        .clone()
                });
                let texture = map.as_ref().and_then(|handle| images.get(handle));
                let has_alpha = texture
                    .as_ref()
                    .and_then(|image| image.data.as_ref())
                    .is_some_and(|pixels| {
                        pixels
                            .iter()
                            .skip(3)
                            .step_by(4)
                            .any(|&alpha| alpha != u8::MAX)
                    });
                let color = part.color;
                let is_shade = lighting::is_lamp_glow_part(&part.slot_name, &part.positions);
                let std_mat = StandardMaterial {
                    base_color: Color::srgba(color[0], color[1], color[2], color[3]),
                    base_color_texture: map,
                    alpha_mode: if color[3] < 0.99 {
                        AlphaMode::Blend
                    } else if has_alpha {
                        AlphaMode::Mask(0.5)
                    } else {
                        AlphaMode::Opaque
                    },
                    double_sided: true,
                    cull_mode: None,
                    metallic: part.metallic,
                    perceptual_roughness: part.roughness,
                    metallic_roughness_texture: part
                        .metal_rough
                        .as_deref()
                        .and_then(decode_texture)
                        .map(|mut img| {
                            img.texture_descriptor.format = TextureFormat::Rgba8Unorm;
                            images.add(img)
                        }),
                    ..default()
                };
                let material = materials.add(std_mat);
                handles.push((mesh, material, is_shade));
            }
            handles
        });
        let mut finishes = HashMap::new();
        for (part, (mesh, material, is_shade)) in entry
            .model
            .iter()
            .filter(|p| !p.indices.is_empty() && !p.positions.is_empty())
            .zip(parts.iter())
        {
            let is_shade = is_lit && *is_shade;
            let (mut mesh, mut material) = (mesh.clone(), material.clone());
            if let Some(finish) = item.finishes.get(&part.slot) {
                material = finishes
                    .entry(&part.slot)
                    .or_insert_with(|| {
                        let mat = paint_maps.material(finish, images, materials);
                        if is_shade
                            && let Some(em) = glow_emissive
                            && let Some(m) = materials.get_mut(&mat)
                        {
                            m.emissive = em;
                        }
                        mat
                    })
                    .clone();
                if let Some(geometry) = project_mesh(
                    meshes.get(&mesh).unwrap(),
                    item.scale().abs(),
                    Vec3::ZERO,
                    finishes::texture(&finish.texture).unwrap().metres,
                    |_| true,
                ) {
                    mesh = meshes.add(geometry);
                }
            } else if (item.color != entry.color || is_shade)
                && let Some(mut std_mat) = materials.get(&material).cloned()
            {
                let mut color = part.color;
                if item.color != entry.color {
                    for (channel, (paint, original)) in color
                        .iter_mut()
                        .zip(item.color.into_iter().zip(entry.color))
                    {
                        *channel = (*channel + (f32::from(paint) - f32::from(original)) / 255.0)
                            .clamp(0.0, 1.0);
                    }
                }
                std_mat.base_color = Color::srgba(color[0], color[1], color[2], color[3]);
                if is_shade && let Some(em) = glow_emissive {
                    std_mat.emissive = LinearRgba::rgb(
                        em.red * color[0].max(0.35),
                        em.green * color[1].max(0.30),
                        em.blue * color[2].max(0.22),
                    );
                }
                material = materials.add(std_mat);
            }
            let mut entity =
                commands.spawn((Mesh3d(mesh), MeshMaterial3d(material), ChildOf(root)));
            if entry.opening_kind().is_some()
                && part.color[3] < 0.8
                && !item.finishes.contains_key(&part.slot)
            {
                entity.insert((GlassPart, NotShadowCaster));
            }
            if is_shade {
                entity.insert((LampShadePart, NotShadowCaster));
            }
        }
        return root;
    }

    if let Some(kind) = item.site().filter(|kind| kind.relief()) {
        commands.spawn((
            Mesh3d(meshes.add(crate::site::relief(item, kind))),
            MeshMaterial3d(assets.grass_ground.clone()),
            GroundTag,
            ChildOf(root),
        ));
        return root;
    }
    if let Some(kind) = item.site() {
        for (mesh, color) in crate::planting::meshes(item, kind) {
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(materials.add(StandardMaterial {
                    cull_mode: None,
                    double_sided: true,
                    perceptual_roughness: 0.94,
                    ..surface(color)
                })),
                ChildOf(root),
            ));
        }
    }
    let mut palette = HashMap::new();
    let mut painted = HashMap::new();
    native_parts(item, |kind, slot, color, pos, size| {
        let source = match kind {
            Primitive::Box | Primitive::Handrail => &assets.cube,
            Primitive::Rounded => &assets.rounded,
            Primitive::Cylinder => &assets.cylinder,
            Primitive::Sphere => &assets.sphere,
        };
        let is_shade = is_lit && matches!(slot, "shade" | "lining");
        let mut mesh = source.clone();
        let material = if slot == "water" {
            palette.entry((color, true)).or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: Color::srgba(0.13, 0.52, 0.62, 0.39),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 0.09,
                    reflectance: 0.5,
                    ..default()
                })
            })
        } else if let Some(f) = item.finishes.get(slot) {
            if let Some(g) = project_mesh(
                meshes.get(source).unwrap(),
                size * item.scale().abs(),
                pos * item.scale().abs(),
                finishes::texture(&f.texture).unwrap().metres,
                |_| true,
            ) {
                mesh = meshes.add(g);
            }
            painted.entry(slot).or_insert_with(|| {
                let mat = paint_maps.material(f, images, materials);
                if is_shade
                    && let Some(em) = glow_emissive
                    && let Some(m) = materials.get_mut(&mat)
                {
                    m.emissive = em;
                }
                mat
            })
        } else {
            palette.entry((color, is_shade)).or_insert_with(|| {
                let mut mat = StandardMaterial {
                    cull_mode: None,
                    double_sided: true,
                    ..surface(color)
                };
                if is_shade && let Some(em) = glow_emissive {
                    let boost = if slot == "lining" { 2.2 } else { 1.0 };
                    mat.emissive =
                        LinearRgba::rgb(em.red * boost, em.green * boost, em.blue * boost);
                }
                materials.add(mat)
            })
        };
        let entity = shape(commands, root, &mesh, material, pos, size);
        if matches!(kind, Primitive::Handrail) {
            commands.entity(entity).insert(
                Transform::from_translation(pos)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_4))
                    .with_scale(size),
            );
        }
        if slot == "water" {
            commands.entity(entity).insert((WaterPart, NotShadowCaster));
        }
        if is_shade {
            commands
                .entity(entity)
                .insert((LampShadePart, NotShadowCaster));
        }
    });
    root
}

#[derive(Clone, Copy)]
pub(crate) enum Primitive {
    Box,
    Handrail,
    Rounded,
    Cylinder,
    Sphere,
}
pub(crate) fn native_parts(
    item: &Furniture,
    mut visit: impl FnMut(Primitive, &'static str, [u8; 3], Vec3, Vec3),
) {
    let (cube, fabric, cylinder, sphere) = (
        Primitive::Box,
        Primitive::Rounded,
        Primitive::Cylinder,
        Primitive::Sphere,
    );
    let mut piece = |kind, slot, color, pos: [f32; 3], size: [f32; 3]| {
        visit(kind, slot, color, pos.into(), size.into())
    };
    if let Some(kind) = item.site() {
        crate::site::parts(kind, item, &mut visit);
        return;
    }
    let base = item.color;
    let bright = blend(base, [255, 247, 230], 0.14);
    let shade = blend(base, [49, 37, 28], 0.23);
    let timber = [134, 93, 62];
    let dark = [63, 54, 46];
    let linen = [244, 230, 207];

    match item.asset.as_str() {
        crate::building::STAIRS => {
            let count = item.step_count();
            let step = 1. / count as f32;
            // The local stair is a unit square in section. Its parent scales
            // the 45 degree rail to the actual floor rise and run.
            let width = item.width as f32;
            let height = item.height as f32;
            let depth = item.depth as f32;
            let rail_height = 0.90 / height;
            for side in item.stairs.unwrap_or_default().rails.sides() {
                let x = side * (0.5 - (0.045 / width).min(0.12));
                let span = (1. - step) * std::f32::consts::SQRT_2;
                piece(
                    Primitive::Handrail,
                    "rail",
                    dark,
                    [x, (1. + step) * 0.5 + rail_height, 0.],
                    [0.055 / width, 0.047 / height, span],
                );
                for i in 0..count {
                    let top = (i + 1) as f32 * step;
                    let z = 0.5 - (i as f32 + 0.5) * step;
                    piece(
                        cube,
                        "rail",
                        dark,
                        [x, top + rail_height * 0.5, z],
                        [0.021 / width, rail_height, 0.021 / depth],
                    );
                }
            }
            for i in 0..count {
                let top = (i + 1) as f32 * step;
                let z = 0.5 - (i as f32 + 0.5) * step;
                let lip = step * 0.16;
                piece(
                    cube,
                    "riser",
                    shade,
                    [0., (top - lip) * 0.5, z],
                    [0.98, top - lip, step],
                );
                piece(
                    cube,
                    "tread",
                    base,
                    [0., top - lip * 0.5, z],
                    [1., lip, step * 1.04],
                );
            }
        }
        crate::building::VOID => {}
        "sofa" | "armchair" => {
            piece(
                fabric,
                "upholstery",
                shade,
                [0.0, 0.33, 0.0],
                [0.94, 0.31, 0.91],
            );
            piece(
                fabric,
                "upholstery",
                base,
                [0.0, 0.65, -0.37],
                [0.94, 0.66, 0.24],
            );
            for side in [-1.0, 1.0] {
                piece(
                    fabric,
                    "upholstery",
                    base,
                    [side * 0.44, 0.58, 0.01],
                    [0.115, 0.36, 0.92],
                );
                for end in [-1.0, 1.0] {
                    piece(
                        cylinder,
                        "frame",
                        timber,
                        [side * 0.39, 0.085, end * 0.34],
                        [0.045, 0.17, 0.078],
                    );
                }
            }
            let sections = if item.asset == "armchair" { 1 } else { 3 };
            for index in 0..sections {
                let width = 0.77 / sections as f32;
                let x = -0.385 + (index as f32 + 0.5) * width;
                piece(
                    fabric,
                    "cushions",
                    bright,
                    [x, 0.53, 0.08],
                    [width - 0.012, 0.12, 0.70],
                );
                piece(
                    fabric,
                    "cushions",
                    bright,
                    [x, 0.77, -0.21],
                    [width - 0.012, 0.34, 0.16],
                );
            }
            if sections > 1 {
                piece(
                    sphere,
                    "pillows",
                    linen,
                    [-0.29, 0.69, -0.10],
                    [0.16, 0.29, 0.22],
                );
                piece(
                    sphere,
                    "pillows",
                    [173, 103, 70],
                    [0.29, 0.69, -0.10],
                    [0.15, 0.26, 0.19],
                );
            }
        }
        "coffee-table" => {
            piece(cylinder, "top", base, [0.0, 0.91, 0.0], [1.0, 0.18, 1.0]);
            for i in 0..3 {
                let angle = i as f32 * std::f32::consts::TAU / 3.0;
                piece(
                    cylinder,
                    "frame",
                    shade,
                    [angle.sin() * 0.28, 0.42, angle.cos() * 0.30],
                    [0.065, 0.84, 0.085],
                );
            }
            piece(
                cube,
                "books",
                linen,
                [0.18, 1.019, 0.04],
                [0.22, 0.037, 0.26],
            );
            piece(
                cube,
                "books",
                [111, 130, 110],
                [0.175, 1.051, 0.035],
                [0.19, 0.03, 0.21],
            );
        }
        "bed" => {
            piece(cube, "frame", timber, [0.0, 0.25, 0.0], [1.0, 0.24, 1.0]);
            piece(cube, "frame", timber, [0.0, 0.50, -0.46], [1.0, 1.0, 0.075]);
            piece(
                fabric,
                "sheets",
                linen,
                [0.0, 0.49, 0.014],
                [0.97, 0.23, 0.92],
            );
            piece(
                fabric,
                "duvet",
                base,
                [0.0, 0.625, 0.16],
                [0.98, 0.08, 0.66],
            );
            piece(cube, "throw", shade, [0.0, 0.681, 0.39], [0.99, 0.04, 0.16]);
            for side in [-1.0, 1.0] {
                piece(
                    sphere,
                    "pillows",
                    [255, 248, 229],
                    [side * 0.235, 0.655, -0.291],
                    [0.43, 0.155, 0.23],
                );
                for end in [-1.0, 1.0] {
                    piece(
                        cylinder,
                        "frame",
                        dark,
                        [side * 0.43, 0.08, end * 0.41],
                        [0.06, 0.16, 0.05],
                    );
                }
            }
        }
        "plant" => {
            piece(
                cylinder,
                "pot",
                [174, 107, 76],
                [0.0, 0.18, 0.0],
                [0.68, 0.36, 0.68],
            );
            piece(
                cylinder,
                "pot",
                [191, 128, 92],
                [0.0, 0.345, 0.0],
                [0.73, 0.06, 0.73],
            );
            piece(
                cylinder,
                "soil",
                dark,
                [0.0, 0.377, 0.0],
                [0.59, 0.015, 0.59],
            );
            piece(
                cylinder,
                "stem",
                shade,
                [0.0, 0.55, 0.0],
                [0.048, 0.37, 0.045],
            );
            piece(
                sphere,
                "leaves",
                base,
                [0.02, 0.81, -0.02],
                [0.54, 0.37, 0.56],
            );
            for index in 0..7 {
                let angle = index as f32 * 2.4;
                let tone = if index % 2 == 0 { bright } else { shade };
                let height = 0.59 + (index % 3) as f32 * 0.10;
                piece(
                    sphere,
                    "leaves",
                    tone,
                    [angle.sin() * 0.29, height, angle.cos() * 0.29],
                    [0.41, 0.28, 0.37],
                );
            }
        }
        "dining-table" | "desk" => {
            piece(cube, "top", base, [0.0, 0.96, 0.0], [1.0, 0.08, 1.0]);
            piece(cube, "frame", shade, [0.0, 0.875, 0.0], [0.92, 0.11, 0.90]);
            for x in [-0.42, 0.42] {
                for z in [-0.40, 0.40] {
                    piece(cube, "frame", shade, [x, 0.45, z], [0.061, 0.90, 0.10]);
                }
            }
            if item.asset == "desk" {
                piece(cube, "frame", bright, [0.31, 0.68, 0.0], [0.31, 0.30, 0.89]);
                piece(
                    cube,
                    "frame",
                    dark,
                    [0.31, 0.74, 0.46],
                    [0.115, 0.024, 0.025],
                );
            }
        }
        "chair" => {
            for x in [-0.38, 0.38] {
                piece(
                    cylinder,
                    "frame",
                    timber,
                    [x, 0.46, -0.37],
                    [0.086, 0.92, 0.095],
                );
                piece(
                    cylinder,
                    "frame",
                    timber,
                    [x, 0.25, 0.37],
                    [0.086, 0.50, 0.095],
                );
            }
            piece(
                cube,
                "frame",
                timber,
                [0.0, 0.495, 0.01],
                [0.93, 0.07, 0.92],
            );
            piece(cube, "seat", base, [0.0, 0.552, 0.02], [0.90, 0.07, 0.88]);
            piece(
                cube,
                "seat",
                bright,
                [0.0, 0.862, -0.40],
                [0.91, 0.27, 0.14],
            );
        }
        "bookcase" | "wardrobe" => {
            for side in [-1.0, 1.0] {
                piece(
                    cube,
                    "frame",
                    base,
                    [side * 0.47, 0.50, 0.0],
                    [0.06, 1.0, 1.0],
                );
            }
            piece(cube, "frame", shade, [0.0, 0.51, -0.46], [0.9, 0.95, 0.06]);
            piece(cube, "frame", base, [0.0, 0.975, 0.0], [1.0, 0.05, 1.0]);
            piece(cube, "frame", base, [0.0, 0.055, 0.0], [0.9, 0.08, 1.0]);
            if item.asset == "wardrobe" {
                for side in [-1.0, 1.0] {
                    piece(
                        cube,
                        "doors",
                        bright,
                        [side * 0.226, 0.524, 0.45],
                        [0.44, 0.85, 0.10],
                    );
                    piece(
                        cylinder,
                        "handle",
                        dark,
                        [side * 0.07, 0.49, 0.518],
                        [0.025, 0.13, 0.04],
                    );
                }
            } else {
                for level in 1..=3 {
                    let y = level as f32 * 0.213;
                    piece(cube, "shelves", base, [0.0, y, 0.0], [0.89, 0.03, 0.97]);
                    let colors = [
                        [166, 112, 82],
                        [104, 126, 116],
                        [195, 175, 127],
                        [228, 213, 183],
                    ];
                    for (book, color) in colors.into_iter().enumerate() {
                        let x = -0.32 + book as f32 * 0.085 + (level % 2) as f32 * 0.36;
                        let size = 0.085 + ((book + level) % 3) as f32 * 0.022;
                        piece(
                            cube,
                            "books",
                            color,
                            [x, y + 0.019 + size * 0.5, 0.08],
                            [0.078, size, 0.42],
                        );
                    }
                }
            }
        }
        "floor-lamp" => {
            piece(
                cylinder,
                "base",
                dark,
                [0.0, 0.019, 0.0],
                [0.69, 0.038, 0.69],
            );
            piece(
                cylinder,
                "post",
                timber,
                [0.0, 0.43, 0.0],
                [0.067, 0.835, 0.067],
            );
            piece(
                cylinder,
                "shade",
                base,
                [0.0, 0.903, 0.0],
                [1.0, 0.194, 1.0],
            );
            piece(
                cylinder,
                "lining",
                linen,
                [0.0, 0.806, 0.0],
                [0.81, 0.014, 0.81],
            );
        }
        "rug" => {
            piece(cube, "backing", shade, [0.0, 0.31, 0.0], [1.0, 0.62, 1.0]);
            piece(cube, "pile", base, [0.0, 0.64, 0.0], [0.965, 0.56, 0.96]);
            for side in [-1.0, 1.0] {
                piece(
                    cube,
                    "border",
                    bright,
                    [side * 0.45, 0.92, 0.0],
                    [0.017, 0.11, 0.91],
                );
                piece(
                    cube,
                    "border",
                    bright,
                    [0.0, 0.92, side * 0.45],
                    [0.92, 0.11, 0.017],
                );
                piece(
                    cube,
                    "border",
                    shade,
                    [side * 0.416, 0.92, 0.0],
                    [0.011, 0.11, 0.83],
                );
                piece(
                    cube,
                    "border",
                    shade,
                    [0.0, 0.92, side * 0.414],
                    [0.83, 0.11, 0.011],
                );
            }
        }
        _ => {
            let placeholder = if item.asset.contains(':') {
                [236, 177, 97]
            } else {
                base
            };
            piece(cube, "", placeholder, [0.0, 0.5, 0.0], [1.0, 1.0, 1.0]);
        }
    }
}

fn blend(a: [u8; 3], b: [u8; 3], fraction: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        (f32::from(a[i]) * (1.0 - fraction) + f32::from(b[i]) * fraction).round() as u8
    })
}

pub(crate) fn decode_texture(bytes: &[u8]) -> Option<Image> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_views_reproduce_the_same_camera_after_a_file_roundtrip() {
        let mut p = Project::demo();
        p.add_level(crate::model::NewLevel::Shell).unwrap();
        let mut original = SceneViewport::default();
        original.orbit(75., -33.);
        original.pan(egui::vec2(4., 8.), 320.);
        original.zoom(133.);
        original.exposure = 0.75;
        p.views
            .push(original.capture("Landing".into(), p.active, false));
        let copy = Project::from_json_bytes(&p.to_json_bytes().unwrap()).unwrap();
        let mut restored = SceneViewport::default();
        restored.restore(&copy.views[0]);
        let tall = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(440., 860.));
        let frame = restored.frame_rect(tall);
        assert!(tall.contains_rect(frame));
        restored.resize(frame.width() as u32, frame.height() as u32);
        assert!(!restored.fit);
        assert_eq!(restored.photo_camera(), original.photo_camera());
        assert_eq!(restored.exposure, original.exposure);
        p.remove_level().unwrap();
        assert!(p.views.is_empty());
    }

    #[test]
    fn fit_keeps_roofs_and_site_in_frame_and_pan_tracks_the_pointer() {
        use bevy::mesh::VertexAttributeValues;
        let catalog = Catalog::default();
        let mut p = crate::samples::linden(&catalog);
        // Use the higher side of a single-slope roof to exercise the vertical fit.
        p.roof.as_mut().unwrap().kind = crate::roof::Kind::Shed;
        p.roof.as_mut().unwrap().turn = true;
        p.active = 1;
        let mut points = Vec::new();
        for (i, floor) in p.levels().enumerate() {
            let base = (p.elevation(i) - p.elevation(p.active)) as f32 * Vec3::Y;
            for item in &floor.furniture {
                points.extend(item.corners().map(|pos| pos + base));
            }
        }
        for (mesh, _) in p.roof.as_ref().unwrap().meshes(&p, None) {
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            points.extend(positions.iter().copied().map(Vec3::from));
        }
        for (width, height) in [(460, 750), (960, 640), (1440, 480)] {
            let rect = egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32, height as f32),
            );
            let mut view = SceneViewport::default();
            view.resize(width, height);
            view.fit_building(&p);
            let mut occupied = egui::Rect::NOTHING;
            for &point in &points {
                occupied.extend_with(view.screen(rect, point).unwrap());
            }
            assert!(
                rect.shrink(5.).contains_rect(occupied),
                "clipped geometry {occupied:?} in {rect:?}"
            );
            assert!(
                occupied.height() > 0.65 * rect.height() || occupied.width() > 0.65 * rect.width()
            );
            for pitch in [0., 0.9, 1.53] {
                view.pitch = pitch;
                let origin = view.focus;
                let motion = egui::vec2(57., -41.);
                view.pan(motion, rect.height());
                let tracked = view.screen(rect, origin).unwrap();
                assert!(tracked.distance(rect.center() + motion) < 0.001);
            }
        }
    }

    #[test]
    fn idle_snapshot_wakes_the_camera_and_returns_to_preview_size() {
        let small = UVec2::new(228, 94);
        let full = capture_size(small);
        assert!(full.x >= 640 && full.y >= 400);
        assert!(((full.x as f32 / full.y as f32) - (228. / 94.)).abs() < 0.01);
        let mut editor = Editor::default();
        editor.pending_preview_capture = Some("test".to_owned());
        let view = SceneViewport {
            texture: Some(egui::TextureId::User(1)),
            size: small,
            ..Default::default()
        };
        let mut app = App::new();
        app.insert_resource(view)
            .insert_resource(editor)
            .add_systems(Update, queue_captures);
        app.update();
        let mut viewport = app.world_mut().resource_mut::<SceneViewport>();
        assert!(viewport.capturing);
        assert_eq!(viewport.size, small);
        let frame = FrameKey {
            revision: 1,
            catalog: 0,
            size: small,
            transform: Transform::IDENTITY,
            walls: true,
            ceiling: CeilingMode::Auto,
            house: false,
            lens: FOV,
            exposure: 0.,
        };
        assert!(viewport.refresh.draw(Some(frame.clone())));
        for _ in 0..4 {
            viewport.refresh.draw(Some(frame.clone()));
        }
        assert!(!viewport.refresh.draw(Some(frame.clone())));
        app.world_mut()
            .resource_mut::<SceneViewport>()
            .request_snapshot("test.png".into());
        app.update();
        let mut viewport = app.world_mut().resource_mut::<SceneViewport>();
        assert!(viewport.refresh.draw(Some(frame)));
        assert!(!viewport.refresh.draw(None));
    }

    #[test]
    fn wall_structure_leaves_a_full_sized_window_hole() {
        let window = Opening {
            model: None,
            finishes: Default::default(),
            id: 2,
            wall: 1,
            offset: 2.0,
            width: 1.2,
            height: 1.0,
            sill: 0.9,
            kind: OpeningKind::Window,
            hinge_right: false,
            reverse_swing: false,
            angle: 60.0,
        };
        let sections = wall_sections(4.0, 2.7, 0.0, 0.0, &[&window]);
        let area: f32 = sections
            .iter()
            .map(|[a, b, low, high]| (b - a) * (high - low))
            .sum();
        assert!((area - 9.6).abs() < 0.00001);
        assert!(
            sections
                .iter()
                .all(|[a, b, low, high]| { !(a < &2.0 && b > &2.0 && low < &1.3 && high > &1.3) })
        );
    }
}
