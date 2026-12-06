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
    time::Duration,
};

use bevy::{mesh::VertexAttributeValues, prelude::*};
use serde::Serialize;

use crate::{Editor, scene::SceneViewport};

#[derive(Default, Resource)]
pub struct PhotoJob {
    pub request: Option<PathBuf>,
    result: Option<Mutex<mpsc::Receiver<Result<PathBuf, String>>>>,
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
    texture: Option<usize>,
    metal_rough: Option<usize>,
    normal: Option<usize>,
}
#[derive(Serialize)]
struct Instance {
    geometry: usize,
    material: usize,
    transform: [f32; 16],
}
#[derive(Serialize)]
struct Snapshot {
    geometry: Vec<Geometry>,
    materials: Vec<Material>,
    objects: Vec<Instance>,
    camera: [f32; 16],
    fov: f32,
    sun: f32,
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
    ),
>;

fn snapshot(
    objects: &Objects,
    meshes: &Assets<Mesh>,
    materials: &Assets<StandardMaterial>,
    images: &Assets<Image>,
    view: &SceneViewport,
) -> Result<Snapshot, String> {
    let (camera, fov, resolution, samples) = view.photo_camera();
    let mut scene = Snapshot {
        geometry: vec![],
        materials: vec![],
        objects: vec![],
        camera,
        fov,
        sun: view.sun_angle,
        resolution,
        samples,
        images: vec![],
    };
    let (mut geometry_ids, mut material_ids, mut texture_ids) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for (mesh, material, transform, visible) in objects.iter() {
        if !visible.get() {
            continue;
        }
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
        let mat_id = if let Some(&idx) = material_ids.get(&material.id()) {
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
                texture: m.base_color_texture.as_ref().and_then(&mut image_id),
                normal: m.normal_map_texture.as_ref().and_then(&mut image_id),
                metal_rough: m.metallic_roughness_texture.as_ref().and_then(image_id),
            });
            material_ids.insert(material.id(), i);
            i
        };
        scene.objects.push(Instance {
            geometry,
            material: mat_id,
            transform: transform.to_matrix().to_cols_array(),
        });
    }
    Ok(scene)
}

fn render(scene: Snapshot, path: &Path, cancel: &AtomicBool) -> Result<(), String> {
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
    let mut blender=Command::new(std::env::var_os("COZY_NOOK_BLENDER").unwrap_or_else(||"blender".into()))
        .args(["--background","--factory-startup","--disable-autoexec","--python-exit-code","1","--python"])
        .arg(&script).arg("--").arg(dir).stdout(Stdio::from(out.try_clone().map_err(|e|e.to_string())?)).stderr(Stdio::from(out)).spawn()
        .map_err(|e|format!("Could not start Blender. Install Blender or set COZY_NOOK_BLENDER to its executable. {e}"))?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = blender.kill();
            let _ = blender.wait();
            return Err("Photo render cancelled".into());
        }
        if let Some(status) = blender.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                let log = fs::read_to_string(log).unwrap_or_default();
                let reason = log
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
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    fs::copy(dir.join("photo.png"), staged.path()).map_err(|e| e.to_string())?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn update(
    mut job: ResMut<PhotoJob>,
    mut editor: ResMut<Editor>,
    view: Res<SceneViewport>,
    objects: Objects,
    meshes: Res<Assets<Mesh>>,
    materials: Res<Assets<StandardMaterial>>,
    images: Res<Assets<Image>>,
) {
    if let Some(result) = &job.result {
        match result.lock().unwrap().try_recv() {
            Ok(Ok(path)) => editor.notify(format!("Photo saved to {}", path.display()), false),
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
    let scene = match snapshot(&objects, &meshes, &materials, &images, &view) {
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
        let result = render(scene, &path, &cancel).map(|()| path);
        let _ = tx.send(result);
    }));
}
