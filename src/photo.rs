use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use bevy::{camera::visibility::RenderLayers, mesh::VertexAttributeValues, prelude::*};
use serde::Serialize;

use crate::{
    Editor,
    catalog::Catalog,
    lighting::{self, SolarState},
    scene::{GlassPart, GroundTag, LampShadePart, SceneViewport},
};

struct RenderReport {
    path: PathBuf,
    device: String,
    elapsed: Duration,
}

#[derive(Default, Clone)]
pub struct Progress {
    pub started: Option<Instant>,
    pub device: String,
    pub samples: Option<(u32, u32)>,
    remaining: Option<Duration>,
    reported_at: Option<Instant>,
}

impl Progress {
    fn read_line(&mut self, line: &str) {
        if let Some(device) = line.strip_prefix("COZY_NOOK_DEVICE:") {
            self.device = device.trim().to_owned();
        }
        let Some((_, sample)) = line.rsplit_once("Sample ") else {
            return;
        };
        let Some((a, b)) = sample.trim().split_once('/') else {
            return;
        };
        let (Ok(n), Ok(total)) = (a.parse::<u32>(), b.parse::<u32>()) else {
            return;
        };
        if total == 0 || n > total {
            return;
        }
        self.samples = Some((n, total));
        self.reported_at = Some(Instant::now());
        self.remaining = line.split_once("Remaining:").and_then(|(_, part)| {
            let time = part.split_whitespace().next()?;
            let secs = time.split(':').try_fold(0_f64, |sum, field| {
                Some(sum * 60. + field.parse::<f64>().ok()?)
            })?;
            Duration::try_from_secs_f64(secs).ok()
        });
    }

    pub fn draw(&self, ui: &mut bevy_egui::egui::Ui) {
        use bevy_egui::egui::ProgressBar;
        let elapsed = self
            .started
            .map(|t| format_elapsed(t.elapsed()))
            .unwrap_or_default();
        if let Some((n, total)) = self.samples {
            ui.add(
                ProgressBar::new(n as f32 / total as f32)
                    .desired_width(115.)
                    .show_percentage(),
            );
            ui.label(if n == total {
                "Finishing image".into()
            } else {
                format!("{n}/{total} samples")
            });
            if let Some(left) = self
                .remaining
                .zip(self.reported_at)
                .map(|(d, at)| d.saturating_sub(at.elapsed()))
                .filter(|d| d.as_secs() > 0)
            {
                ui.label(format!("~{} left", format_elapsed(left)));
            }
        } else {
            ui.spinner();
            ui.label(if self.device.is_empty() {
                "Preparing scene…"
            } else {
                "Starting Cycles…"
            });
        }
        ui.label(elapsed).on_hover_text(&self.device);
    }
}

#[derive(Default, Resource)]
pub struct PhotoJob {
    pub progress: Arc<Mutex<Progress>>,
    pub request: Option<PathBuf>,
    pub last_render: Option<PathBuf>,
    pub job_id: u64,
    pub last_error: Option<String>,
    result: Option<Mutex<mpsc::Receiver<Result<RenderReport, String>>>>,
    cancel: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl PhotoJob {
    pub fn busy(&self) -> bool {
        self.request.is_some() || self.result.is_some()
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn queue(&mut self, path: PathBuf) {
        self.job_id += 1;
        self.last_error = None;
        self.cancel.store(false, Ordering::Relaxed);
        self.request = Some(path);
    }

    pub fn start_auto_render(&mut self, project_name: &str) -> Result<PathBuf, String> {
        let dir = crate::storage::renders_dir()?;
        let path = crate::storage::next_render_path_in(&dir, project_name)?;
        self.queue(path.clone());
        Ok(path)
    }
}

impl Drop for PhotoJob {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Serialize)]
struct Geometry {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<usize>,
}

#[derive(Serialize)]
struct Material {
    color: [f32; 4],
    roughness: f32,
    metallic: f32,
    emissive: [f32; 3],
    glass: bool,
    water: bool,
    lamp_shade: bool,
    ground: Option<&'static str>,
    texture: Option<usize>,
    metal_rough: Option<usize>,
    normal: Option<usize>,
}

#[derive(Serialize)]
struct Instance {
    geometry: usize,
    material: usize,
    transform: [f32; 16],
    lamp_shade: bool,
    camera_hidden: bool,
}

#[derive(Serialize)]
struct LightExport {
    position: [f32; 3],
    color: [f32; 3],
    watts: f32,
    radius: f32,
}

#[derive(Serialize)]
struct Snapshot {
    geometry: Vec<Geometry>,
    materials: Vec<Material>,
    objects: Vec<Instance>,
    lights: Vec<LightExport>,
    camera: [f32; 16],
    fov: f32,
    sun: f32,
    time_of_day: f32,
    sun_elevation_deg: f32,
    sun_azimuth_rad: f32,
    sun_dir: [f32; 3],
    is_night: bool,
    ground: &'static str,
    exposure: f32,
    resolution: [u32; 2],
    samples: u32,
    #[serde(skip)]
    images: Vec<Image>,
}

type Objects<'w, 's> = Query<
    'w,
    's,
    (
        &'static Mesh3d,
        &'static MeshMaterial3d<StandardMaterial>,
        &'static GlobalTransform,
        &'static InheritedVisibility,
        Option<&'static RenderLayers>,
        Has<GlassPart>,
        Has<crate::scene::WaterPart>,
        Has<GroundTag>,
        Has<LampShadePart>,
    ),
>;

fn snapshot(
    objects: &Objects,
    meshes: &Assets<Mesh>,
    materials: &Assets<StandardMaterial>,
    images: &Assets<Image>,
    view: &SceneViewport,
    editor: &Editor,
    catalog: &Catalog,
) -> Result<Snapshot, String> {
    let (camera, fov, resolution, samples) = view.photo_camera();
    let env = &editor.project.environment;
    let solar = SolarState::compute(env.time_of_day, env.sun_azimuth, env.ground);
    let lights = lighting::resolve_lamps(&editor.project, catalog, editor.visible_levels())
        .into_iter()
        .map(|l| LightExport {
            position: l.position.to_array(),
            color: l.color,
            watts: l.watts,
            radius: l.radius,
        })
        .collect();

    // The daylight sky is calibrated for exteriors. A closed room sees only
    // part of it through the windows. Give indoor daylight shots a modest lift.
    let camera_position = view.camera_position();
    let indoors = !editor.whole_house
        && env.ceilings
        && view.show_walls
        && view.is_eye_level(editor.project.wall_height() as f32)
        && editor.rooms.iter().any(|room| {
            room.contains(crate::model::Point::new(
                f64::from(camera_position.x),
                f64::from(camera_position.z),
            ))
        });
    let indoor_compensation = if indoors {
        (solar.elevation_deg / 15.).clamp(0., 1.) * 0.9
    } else {
        0.
    };
    let mut scene = Snapshot {
        geometry: vec![],
        materials: vec![],
        objects: vec![],
        lights,
        camera,
        fov,
        sun: env.sun_azimuth,
        time_of_day: env.time_of_day,
        sun_elevation_deg: solar.elevation_deg,
        sun_azimuth_rad: solar.azimuth_rad,
        sun_dir: solar.light_from_dir.to_array(),
        is_night: solar.is_night,
        ground: env.ground.cycles_name(),
        exposure: solar.cycles_exposure + indoor_compensation + view.exposure,
        resolution,
        samples,
        images: vec![],
    };
    let (mut geometry_ids, mut material_ids, mut texture_ids) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for (
        mesh,
        material,
        transform,
        visible,
        layers,
        is_glass,
        is_water,
        is_ground,
        is_lamp_shade,
    ) in objects.iter()
    {
        if !visible.get() {
            continue;
        }
        let camera_hidden = layers.is_some_and(|l| !l.intersects(&RenderLayers::layer(0)));
        let geometry = if let Some(&idx) = geometry_ids.get(&mesh.id()) {
            idx
        } else {
            let m = meshes.get(mesh).ok_or("Mesh is still loading")?;
            let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return Err("Mesh has no positions".into());
            };
            let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL)
            else {
                return Err("Mesh has no normals".into());
            };
            let uv = match m.attribute(Mesh::ATTRIBUTE_UV_0) {
                Some(VertexAttributeValues::Float32x2(uv)) => uv.clone(),
                _ => vec![[0.; 2]; p.len()],
            };
            let indices = m
                .indices()
                .map_or_else(|| (0..p.len()).collect(), |idx| idx.iter().collect());
            let i = scene.geometry.len();
            scene.geometry.push(Geometry {
                positions: p.clone(),
                normals: n.clone(),
                uvs: uv,
                indices,
            });
            geometry_ids.insert(mesh.id(), i);
            i
        };
        let mat_key = (material.id(), is_glass, is_water, is_ground, is_lamp_shade);
        let mat_id = if let Some(&idx) = material_ids.get(&mat_key) {
            idx
        } else {
            let m = materials.get(material).ok_or("Material is still loading")?;
            let mut image_id = |h: &Handle<Image>| {
                *texture_ids.entry(h.id()).or_insert_with(|| {
                    images.get(h).map(|img| {
                        let i = scene.images.len();
                        scene.images.push(img.clone());
                        i
                    })
                })
            };
            let i = scene.materials.len();
            scene.materials.push(Material {
                color: m.base_color.to_linear().to_f32_array(),
                roughness: m.perceptual_roughness,
                metallic: m.metallic,
                emissive: [m.emissive.red, m.emissive.green, m.emissive.blue],
                glass: is_glass,
                water: is_water,
                lamp_shade: is_lamp_shade,
                ground: is_ground.then_some(env.ground.cycles_name()),
                texture: m.base_color_texture.as_ref().and_then(&mut image_id),
                normal: m.normal_map_texture.as_ref().and_then(&mut image_id),
                metal_rough: m.metallic_roughness_texture.as_ref().and_then(image_id),
            });
            material_ids.insert(mat_key, i);
            i
        };
        scene.objects.push(Instance {
            geometry,
            material: mat_id,
            transform: transform.to_matrix().to_cols_array(),
            lamp_shade: is_lamp_shade,
            camera_hidden,
        });
    }
    Ok(scene)
}

// Keep the original absolute path. Launchers such as /snap/bin/blender
// dispatch on their symlink name and would break if we canonicalised it.
fn blender_executable(
    override_path: Option<PathBuf>,
    search: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, String> {
    let executable = |path: &Path| {
        let Ok(meta) = path.metadata() else {
            return false;
        };
        if !path.is_absolute() || !meta.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(windows)]
        {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        }
    };
    if let Some(path) = override_path {
        return executable(&path).then_some(path).ok_or_else(|| {
            "Set COZY_NOOK_BLENDER to the absolute path of a trusted Blender executable.".into()
        });
    }
    let name = if cfg!(windows) {
        "blender.exe"
    } else {
        "blender"
    };
    search
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| executable(path))
        .ok_or_else(|| {
            "Install Blender 4.2+ on PATH or set COZY_NOOK_BLENDER to its absolute path.".into()
        })
}

fn render(
    scene: Snapshot,
    path: &Path,
    cancel: &AtomicBool,
    progress: &Mutex<Progress>,
) -> Result<RenderReport, String> {
    let started = Instant::now();
    let blender_path = blender_executable(
        std::env::var_os("COZY_NOOK_BLENDER").map(PathBuf::from),
        std::env::var_os("PATH").as_deref(),
    )?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = tmp.path();
    let file = fs::File::create(dir.join("scene.json")).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    serde_json::to_writer(&mut writer, &scene).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    for (i, image) in scene.images.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Photo render cancelled".into());
        }
        let mut image = image;
        let length = image.width() as usize * image.height() as usize * 4;
        if image.texture_descriptor.mip_level_count > 1
            && let Some(data) = &mut image.data
        {
            data.truncate(length);
            image.texture_descriptor.mip_level_count = 1;
        }
        // Preserve the linear map's original channel bytes; Cycles tags these PNGs Non-Color.
        if image.texture_descriptor.format
            == bevy::render::render_resource::TextureFormat::Rgba8Unorm
        {
            image.texture_descriptor.format =
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb;
        }
        image
            .try_into_dynamic()
            .map_err(|e| e.to_string())?
            .save(dir.join(format!("{i}.png")))
            .map_err(|e| e.to_string())?;
    }
    let script = dir.join("cycles.py");
    fs::write(&script, include_bytes!("../assets/render/cycles.py")).map_err(|e| e.to_string())?;
    let log = dir.join("blender.log");
    let out = fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(blender_path);
    #[cfg(target_os = "linux")]
    if let Some(ld_path) = augmented_linux_hip_library_path() {
        cmd.env("LD_LIBRARY_PATH", ld_path);
    }
    let mut blender = cmd
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--log",
            "render",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&script)
        .arg("--")
        .arg(dir)
        .stdout(Stdio::from(out.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(out))
        .spawn()
        .map_err(|e| {
            format!(
                "Could not start Blender. Install Blender 4.2+ or set COZY_NOOK_BLENDER to its executable. {e}"
            )
        })?;
    // Blender 4 and 5 use the same Sample N/M log record. Tail only new
    // bytes and keep the original file available for error diagnostics.
    let mut stream = fs::File::open(&log).ok();
    let mut pending = Vec::new();
    loop {
        if let Some(file) = &mut stream {
            use std::io::Read;
            let _ = file.read_to_end(&mut pending);
            if let Some(last) = pending.iter().rposition(|b| *b == b'\n') {
                if let Ok(mut state) = progress.lock() {
                    for line in String::from_utf8_lossy(&pending[..=last]).lines() {
                        state.read_line(line);
                    }
                }
                pending.drain(..=last);
            }
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = blender.kill();
            let _ = blender.wait();
            return Err("Photo render cancelled".into());
        }
        if let Some(status) = blender.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                let log_text = fs::read_to_string(&log).unwrap_or_default();
                let reason = log_text
                    .lines()
                    .rev()
                    .find(|line| {
                        line.contains("Error:")
                            || line.contains("Error ")
                            || line.contains("failed")
                    })
                    .unwrap_or("See your Blender installation.");
                return Err(format!("Blender render failed ({status}). {reason}"));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let log_text = fs::read_to_string(&log).unwrap_or_default();
    #[cfg(test)]
    if let Some(dir) = std::env::var_os("COZY_NOOK_QA_DIR") {
        let _ = fs::write(PathBuf::from(dir).join("cycles.log"), &log_text);
    }
    let device = log_text
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("COZY_NOOK_DEVICE:").map(str::trim))
        .unwrap_or("CPU")
        .to_owned();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    fs::copy(dir.join("photo.png"), staged.path()).map_err(|e| e.to_string())?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(RenderReport {
        path: path.to_path_buf(),
        device,
        elapsed: started.elapsed(),
    })
}

#[cfg(target_os = "linux")]
fn augmented_linux_hip_library_path() -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut maybe_add = |dir: PathBuf| {
        if dir.is_dir()
            && !dirs.contains(&dir)
            && fs::read_dir(&dir)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    e.file_name()
                        .to_str()
                        .is_some_and(|n| n.starts_with("libamdhip64.so"))
                })
        {
            dirs.push(dir);
        }
    };

    maybe_add(PathBuf::from("/opt/rocm/lib"));
    for root in ["/opt", "/usr/local/lib/ollama", "/usr/lib/ollama"] {
        if let Ok(entries) = fs::read_dir(root) {
            let mut candidates: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("rocm"))
                })
                .collect();
            candidates.sort();
            candidates.reverse();
            for cand in candidates {
                maybe_add(cand.join("lib"));
                maybe_add(cand);
            }
        }
    }

    if dirs.is_empty() {
        return None;
    }
    let existing = std::env::var_os("LD_LIBRARY_PATH");
    let mut all: Vec<PathBuf> = existing
        .as_deref()
        .map(|v| std::env::split_paths(v).collect())
        .unwrap_or_default();
    for d in dirs {
        if !all.contains(&d) {
            all.push(d);
        }
    }
    std::env::join_paths(all).ok()
}

fn format_elapsed(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    mut job: ResMut<PhotoJob>,
    mut editor: ResMut<Editor>,
    catalog: Res<Catalog>,
    view: Res<SceneViewport>,
    objects: Objects,
    meshes: Res<Assets<Mesh>>,
    materials: Res<Assets<StandardMaterial>>,
    images: Res<Assets<Image>>,
) {
    if let Some(result) = &job.result {
        let outcome = result.lock().unwrap().try_recv();
        match outcome {
            Ok(Ok(report)) => {
                editor.notify(
                    format!(
                        "Render saved in {} ({}) → {}",
                        format_elapsed(report.elapsed),
                        report.device,
                        report.path.display()
                    ),
                    false,
                );
                job.last_render = Some(report.path);
                if editor.gallery.open {
                    editor.gallery.open();
                }
                editor.library_dirty = true;
            }
            Ok(Err(message)) => {
                job.last_error = Some(message.clone());
                editor.notify(message, !job.cancelled());
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                job.last_error = Some("Photo render worker stopped".into());
                editor.notify("Photo render worker stopped", true)
            }
        }
        job.result = None;
        if let Some(worker) = job.worker.take() {
            let _ = worker.join();
        }
    }
    let Some(path) = job.request.take() else {
        return;
    };
    let scene = match snapshot(
        &objects, &meshes, &materials, &images, &view, &editor, &catalog,
    ) {
        Ok(scene) => scene,
        Err(error) => {
            job.last_error = Some(error.clone());
            editor.notify(error, true);
            return;
        }
    };
    let (tx, rx) = mpsc::channel();
    job.result = Some(Mutex::new(rx));
    let cancel = Arc::clone(&job.cancel);
    let progress = Arc::new(Mutex::new(Progress {
        started: Some(Instant::now()),
        ..Default::default()
    }));
    job.progress = progress.clone();
    job.worker = Some(std::thread::spawn(move || {
        let result = render(scene, &path, &cancel, &progress);
        let _ = tx.send(result);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::GroundStyle;

    fn build_headless_app(
        time_of_day: f32,
        ground: GroundStyle,
        inside_room: bool,
        crown: bool,
    ) -> (App, Snapshot) {
        let catalog = Catalog::default();
        let mut project = catalog.example();
        project.environment.time_of_day = time_of_day;
        project.environment.ground = ground;
        project.environment.ceilings = true;
        project.environment.baseboards = true;
        project.environment.crown_molding = crown;
        project.environment.lights_on = true;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::transform::TransformPlugin,
            bevy::camera::visibility::VisibilityPlugin,
        ));
        app.init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(Editor::new(project.clone()))
            .insert_resource(catalog);
        crate::scene::add_headless_systems(&mut app);

        {
            let mut view = app.world_mut().resource_mut::<SceneViewport>();
            view.resize(960, 640);
            view.photo_quality = 0; // Draft 960px, 24 spp for fast visual check
            if inside_room {
                let rooms = project.faces();
                view.inside(&project, &rooms[0]);
            } else {
                view.reset();
                view.fit_project(&project);
            }
        }
        // Run 2 updates so Startup, sync_project, apply_scene_controls, transform & visibility settle.
        app.update();
        app.update();

        let snap = read_scene(&mut app);
        (app, snap)
    }

    fn read_scene(app: &mut App) -> Snapshot {
        let world = app.world_mut();
        let mut state = bevy::ecs::system::SystemState::<(
            Objects,
            Res<Assets<Mesh>>,
            Res<Assets<StandardMaterial>>,
            Res<Assets<Image>>,
            Res<SceneViewport>,
            Res<Editor>,
            Res<Catalog>,
        )>::new(world);
        let (objects, meshes, materials, images, view, editor, catalog) = state.get(world);
        snapshot(
            &objects, &meshes, &materials, &images, &view, &editor, &catalog,
        )
        .unwrap()
    }

    #[test]
    fn complete_house_roundtrips_and_renders_all_storeys() {
        let (mut app, ground) = build_headless_app(14., GroundStyle::Grass, false, false);
        let house = crate::samples::linden(app.world().resource::<Catalog>());
        house.validate().unwrap();
        assert_eq!(house.level_count(), 2);
        assert_eq!(house.apertures(1).len(), 1);
        assert_eq!(house.level(1).faces().len(), 2);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("linden.nookbundle");
        crate::bundle::export_bundle(&house, dir.path(), None, &file).unwrap();
        let opened = crate::bundle::import_bundle(&file, dir.path()).unwrap();
        assert_eq!(opened.project, house);
        {
            let mut editor = app.world_mut().resource_mut::<Editor>();
            editor.open_document(opened.project, None);
            editor.whole_house = true;
        }
        app.update();
        app.update();
        let all = read_scene(&mut app);
        assert!(all.objects.len() > ground.objects.len());
        assert!(all.materials.iter().any(|m| m.water));
        assert!(all.objects.iter().all(|obj| !obj.camera_hidden));
        assert!(all.lights.iter().any(|l| l.position[1] > 2.85));
        app.world_mut().resource_mut::<Editor>().whole_house = false;
        app.update();
        let single = read_scene(&mut app);
        assert!(single.objects.len() < all.objects.len());
        assert!(single.lights.iter().all(|l| l.position[1] < 2.85));
    }

    #[test]
    #[ignore = "Render a real two-storey starter with the installed Blender"]
    fn render_house_exterior() {
        let (mut app, _) = build_headless_app(14., GroundStyle::Grass, false, false);
        let house = crate::samples::linden(app.world().resource::<Catalog>());
        let temp = tempfile::tempdir().unwrap();
        let dir = std::env::var_os("COZY_NOOK_QA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| temp.path().to_owned());
        fs::create_dir_all(&dir).unwrap();
        house.save(&dir.join("linden.nook")).unwrap();
        crate::print::save(
            &house,
            app.world().resource::<Catalog>(),
            &dir.join("linden.pdf"),
        )
        .unwrap();
        app.world_mut()
            .resource_mut::<SceneViewport>()
            .restore(&house.views[0]);
        {
            let mut e = app.world_mut().resource_mut::<Editor>();
            e.open_document(house, None);
            e.whole_house = true;
        }
        app.update();
        app.update();
        let snap = read_scene(&mut app);
        let progress = Mutex::<Progress>::default();
        render(
            snap,
            &dir.join("linden.png"),
            &AtomicBool::new(false),
            &progress,
        )
        .unwrap();
        println!("Cycles reported {:?}", progress.lock().unwrap().samples);
        let png = fs::read(dir.join("linden.png")).unwrap();
        let path = dir.join("linden.nookbundle");
        let project = &app.world().resource::<Editor>().project;
        crate::bundle::export_bundle(project, &dir, Some(&png), &path).unwrap();
        let restored = crate::bundle::import_bundle(&path, temp.path()).unwrap();
        assert_eq!(restored.project, *project);
        assert_eq!(restored.preview_png, Some(png));
        let bedroom = app.world().resource::<Editor>().project.views[1].clone();
        app.world_mut()
            .resource_mut::<SceneViewport>()
            .restore(&bedroom);
        app.world_mut()
            .resource_mut::<Editor>()
            .switch_level(bedroom.floor);
        app.update();
        app.update();
        let snap = read_scene(&mut app);
        render(
            snap,
            &dir.join("linden-bedroom.png"),
            &AtomicBool::new(false),
            &Mutex::default(),
        )
        .unwrap();
    }

    #[test]
    fn blender_requires_an_explicit_trusted_search_location() {
        let tmp = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) {
            "blender.exe"
        } else {
            "blender"
        };
        let binary = tmp.path().join(name);
        fs::write(&binary, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(blender_executable(Some(binary.clone()), None).is_err());
            fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let search = Some(tmp.path().as_os_str());
        assert!(blender_executable(Some(name.into()), search).is_err());
        assert!(blender_executable(Some(tmp.path().to_owned()), search).is_err());
        assert!(blender_executable(None, Some(std::ffi::OsStr::new("."))).is_err());
        assert_eq!(blender_executable(None, search).unwrap(), binary);
        assert_eq!(
            blender_executable(Some(binary.clone()), None).unwrap(),
            binary
        );
    }

    #[test]
    fn progress_uses_blender_sample_counts_and_remaining_time() {
        let mut state = Progress::default();
        state.read_line("00:03.078  render | Fra: 1 | Remaining: 01:02.30 | Mem: 5M | Sample 4/48");
        assert_eq!(state.samples, Some((4, 48)));
        assert_eq!(state.remaining.unwrap().as_secs(), 62);
        state.read_line("Fra:1 | Time:00:11.05 | Remaining:01:02:03.04 | Sample 8/48");
        assert_eq!(state.remaining.unwrap().as_secs(), 3723);
        state.read_line("00:15  render | Sample 48/48");
        assert!(state.remaining.is_none());
    }

    #[test]
    fn dragging_a_chair_or_moving_a_lamp_preserves_the_light_entity() {
        let (mut app, _) = build_headless_app(10.5, GroundStyle::Studio, false, false);
        fn light(app: &mut App) -> (Entity, Vec3) {
            let w = app.world_mut();
            let (id, t) = w
                .query_filtered::<(Entity, &GlobalTransform), With<PointLight>>()
                .single(w)
                .unwrap();
            (id, t.translation())
        }
        let first = light(&mut app);
        for index in [3, 4] {
            app.world_mut().resource_mut::<Editor>().edit(|p| {
                p.furniture[index].position.x += 1.;
                Ok(())
            });
            app.update();
            let (entity, pos) = light(&mut app);
            assert_eq!(entity, first.0);
            let expected = first.1 + if index == 4 { Vec3::X } else { Vec3::ZERO };
            assert!(pos.distance(expected) < 0.0001);
        }
    }

    #[test]
    fn relighting_a_fixture_reuses_geometry_and_home_releases_scene_entities() {
        let (mut app, _) = build_headless_app(14., GroundStyle::Studio, false, false);
        let mesh_ids = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<&Mesh3d, With<LampShadePart>>()
                .iter(world)
                .map(|m| m.0.id())
                .collect::<std::collections::HashSet<_>>()
        };
        let original = mesh_ids(&mut app);
        assert!(!original.is_empty());
        for v in [0.2, 0.3, 1.3, 2.1] {
            app.world_mut().resource_mut::<Editor>().edit(|p| {
                p.furniture[4].light = Some(lighting::LampConfig {
                    intensity: v,
                    ..Default::default()
                });
                Ok(())
            });
            app.update();
            assert_eq!(mesh_ids(&mut app), original);
        }
        app.world_mut()
            .resource_mut::<Editor>()
            .perform(crate::editor::Action::Home, None);
        app.update();
        assert!(mesh_ids(&mut app).is_empty());
        app.world_mut().resource_mut::<Editor>().screen = crate::editor::Screen::Editor;
        app.update();
        assert_eq!(mesh_ids(&mut app).len(), original.len());
    }

    #[test]
    fn snapshot_exports_lights_glass_ground_and_auto_ceilings() {
        let (_app_day, snap_day) = build_headless_app(10.5, GroundStyle::Grass, false, false);
        assert_eq!(snap_day.lights.len(), 1);
        assert_eq!(snap_day.ground, "grass");
        assert!(snap_day.materials.iter().any(|m| m.glass));
        assert!(snap_day.materials.iter().any(|m| m.ground == Some("grass")));
        assert!(snap_day.materials.iter().any(|m| m.lamp_shade));
        // The exporter marks auto-hidden slabs so Cycles can open the cutaway to daylight.
        assert!(snap_day.objects.iter().any(|o| o.camera_hidden));

        let (_app_night, snap_night) = build_headless_app(22.5, GroundStyle::Grass, true, true);
        assert!(snap_night.is_night);
        assert!(snap_night.exposure > snap_day.exposure);
        // Eye-level inside room renders ceiling slabs visibly to the camera as well.
        assert!(snap_night.objects.iter().all(|o| !o.camera_hidden));
    }

    #[test]
    #[ignore = "Runs local Blender Cycles to inspect rendered PNG quality visually"]
    fn render_visual_verification() {
        let temp = tempfile::tempdir().unwrap();
        let out_dir = std::env::var_os("COZY_NOOK_QA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| temp.path().to_owned());
        fs::create_dir_all(&out_dir).unwrap();
        let cancel = AtomicBool::new(false);

        // Save 2D floor plan thumbnail sample
        let catalog = Catalog::default();
        let sample = catalog.example();
        fs::write(
            out_dir.join("thumb_2d.png"),
            crate::storage::render_plan_thumbnail(&sample),
        )
        .unwrap();

        for (name, hour, ground, inside, crown) in [
            (
                "render_day_grass.png",
                10.5,
                GroundStyle::Grass,
                false,
                false,
            ),
            (
                "render_morning_interior.png",
                9.0,
                GroundStyle::Grass,
                true,
                false,
            ),
            (
                "render_golden_interior.png",
                18.0,
                GroundStyle::Grass,
                true,
                true,
            ),
            (
                "render_night_interior.png",
                22.5,
                GroundStyle::Grass,
                true,
                true,
            ),
        ] {
            let (_app, snap) = build_headless_app(hour, ground, inside, crown);
            let target = out_dir.join(name);
            let report = render(snap, &target, &cancel, &Mutex::default())
                .unwrap_or_else(|e| panic!("{name} failed: {e}"));
            let pixels = image::open(&target).unwrap().to_rgb8();
            assert_eq!(pixels.dimensions(), (960, 640));
            assert!(pixels.pixels().any(|p| p[0] > 35));
            println!(
                "Rendered {} in {} on {}",
                target.display(),
                format_elapsed(report.elapsed),
                report.device
            );
        }
    }
}
