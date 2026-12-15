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

use bevy::{
    camera::visibility::RenderLayers,
    mesh::VertexAttributeValues,
    prelude::*,
};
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

#[derive(Default, Resource)]
pub struct PhotoJob {
    pub request: Option<PathBuf>,
    pub last_render: Option<PathBuf>,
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
    pub fn start_auto_render(&mut self, project_name: &str) -> Result<PathBuf, String> {
        let dir = crate::storage::renders_dir()?;
        let path = crate::storage::next_render_path_in(&dir, project_name)?;
        self.request = Some(path.clone());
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
    let lights = lighting::resolve_lamps(&editor.project, catalog)
        .into_iter()
        .map(|l| LightExport {
            position: l.world_position.to_array(),
            color: l.color,
            watts: l.watts,
            radius: l.radius,
        })
        .collect();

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
        exposure: solar.cycles_exposure,
        resolution,
        samples,
        images: vec![],
    };
    let (mut geometry_ids, mut material_ids, mut texture_ids) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for (mesh, material, transform, visible, layers, is_glass, is_ground, is_lamp_shade) in
        objects.iter()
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
        let mat_key = (material.id(), is_glass, is_ground, is_lamp_shade);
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

fn render(scene: Snapshot, path: &Path, cancel: &AtomicBool) -> Result<RenderReport, String> {
    let started = Instant::now();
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
    let mut cmd = Command::new(
        std::env::var_os("COZY_NOOK_BLENDER").unwrap_or_else(|| "blender".into()),
    );
    #[cfg(target_os = "linux")]
    if let Some(ld_path) = augmented_linux_hip_library_path() {
        cmd.env("LD_LIBRARY_PATH", ld_path);
    }
    let mut blender = cmd
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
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
    loop {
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
    let device = log_text
        .lines()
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
            }
            Ok(Err(message)) => editor.notify(message, true),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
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
    let scene = match snapshot(&objects, &meshes, &materials, &images, &view, &editor, &catalog) {
        Ok(scene) => scene,
        Err(error) => {
            editor.notify(error, true);
            return;
        }
    };
    let (tx, rx) = mpsc::channel();
    job.result = Some(Mutex::new(rx));
    job.cancel.store(false, Ordering::Relaxed);
    let cancel = Arc::clone(&job.cancel);
    job.worker = Some(std::thread::spawn(move || {
        let result = render(scene, &path, &cancel);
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
                view.inside(&rooms[0]);
            } else {
                view.reset();
                view.fit_project(&project);
            }
        }
        // Run 2 updates so Startup, sync_project, apply_scene_controls, transform & visibility settle.
        app.update();
        app.update();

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
        let snap = snapshot(&objects, &meshes, &materials, &images, &view, &editor, &catalog).unwrap();
        (app, snap)
    }

    #[test]
    fn snapshot_exports_lights_glass_ground_and_auto_ceilings() {
        let (_app_day, snap_day) = build_headless_app(10.5, GroundStyle::Grass, false, false);
        assert_eq!(snap_day.lights.len(), 1);
        assert_eq!(snap_day.ground, "grass");
        assert!(snap_day.materials.iter().any(|m| m.glass));
        assert!(snap_day.materials.iter().any(|m| m.ground == Some("grass")));
        assert!(snap_day.materials.iter().any(|m| m.lamp_shade));
        // Overhead Auto cutaway keeps ceiling slabs in Cycles with camera_hidden = true so lighting never jumps.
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
        let out_dir = Path::new(
            "/home/giodec/.gemini/antigravity/brain/1b1e2274-4676-48e2-bca5-b4f81e6dd9f8/scratch",
        );
        let _ = fs::create_dir_all(out_dir);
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
            ("render_day_grass.png", 10.5, GroundStyle::Grass, false, false),
            ("render_morning_interior.png", 9.0, GroundStyle::Grass, true, false),
            ("render_golden_interior.png", 18.0, GroundStyle::Grass, true, true),
            ("render_night_interior.png", 22.5, GroundStyle::Grass, true, true),
        ] {
            let (_app, snap) = build_headless_app(hour, ground, inside, crown);
            let target = out_dir.join(name);
            let report =
                render(snap, &target, &cancel).unwrap_or_else(|e| panic!("{name} failed: {e}"));
            println!(
                "Rendered {} in {} on {}",
                target.display(),
                format_elapsed(report.elapsed),
                report.device
            );
        }
    }
}

