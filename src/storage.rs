//! Local project library storage, automatic renders directory, and plan thumbnail generation.
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{OpeningKind, Point, Project};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub updated_unix: u64,
    pub rooms: usize,
    pub area_m2: f64,
    pub furniture: usize,
}

#[derive(Clone, Debug)]
pub struct ProjectSummary {
    pub meta: ProjectMeta,
    pub preview_path: PathBuf,
    pub preview_mtime: u64,
}

pub fn app_data_dir() -> Result<PathBuf, String> {
    directories::ProjectDirs::from("", "", "cozy-nook")
        .map(|d| d.data_local_dir().to_path_buf())
        .ok_or_else(|| "Could not locate Cozy Nook's local storage folder.".into())
}

pub fn projects_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("projects"))
}

pub fn recovery_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("recovery"))
}

pub fn renders_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("renders"))
}

pub fn libraries_dir() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("libraries"))
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

pub fn valid_project_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(crate) fn new_project_id(name: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let ms = now_millis();
    let mut hasher = Sha256::new();
    hasher.update(ms.to_le_bytes());
    hasher.update(NEXT.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    hasher.update(name.as_bytes());
    hasher.update(std::process::id().to_le_bytes());
    let digest = format!("{:x}", hasher.finalize());
    format!("p-{ms:x}-{}", &digest[..8])
}

pub(crate) fn atomic_write(dir: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create folder: {e}"))?;
    let mut staged =
        tempfile::NamedTempFile::new_in(dir).map_err(|e| format!("Could not stage file: {e}"))?;
    staged
        .write_all(bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|e| format!("Could not write file: {e}"))?;
    staged
        .persist(path)
        .map_err(|e| format!("Could not save file: {e}"))?;
    Ok(())
}

// Preview captures can replace the fallback floor drawing within one second.
fn preview_time(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_nanos() as u64)
}

pub fn file_mtime(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn compute_meta(id: String, project: &Project, updated_unix: u64) -> ProjectMeta {
    let mut rooms = 0;
    let mut area_m2 = 0.;
    for (index, level) in project.levels().enumerate() {
        let faces = level.faces();
        rooms += faces.len();
        area_m2 += project.floor_areas(index, &faces).iter().sum::<f64>();
    }
    ProjectMeta {
        id,
        name: project.name.clone(),
        updated_unix,
        rooms,
        area_m2,
        furniture: project.levels().map(|level| level.furniture.len()).sum(),
    }
}

pub fn version_paths(project_dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(project_dir.join("versions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|s| s == "nook")
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.len() == 20 && s.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths
}

fn read_previous(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut previous = Vec::new();
    fs::File::open(path)?
        .take(crate::model::MAX_FILE_BYTES + 1)
        .read_to_end(&mut previous)?;
    if previous.len() as u64 > crate::model::MAX_FILE_BYTES {
        return Err(std::io::Error::other(
            "Existing file exceeds 16 MiB. Export your edits to a new file.",
        ));
    }
    Ok(previous)
}

fn save_with_history(dir: &Path, project: &Project) -> Result<(), String> {
    let path = dir.join("project.nook");
    let bytes = project.to_json_bytes()?;
    match read_previous(&path) {
        Ok(previous) if previous == bytes => return Ok(()),
        Ok(previous) => {
            let versions = dir.join("versions");
            let last = version_paths(dir)
                .first()
                .and_then(|p| p.file_stem()?.to_str()?.parse::<u128>().ok())
                .unwrap_or_default();
            let stamp = now_millis().max(last + 1);
            atomic_write(
                &versions,
                &versions.join(format!("{stamp:020}.nook")),
                &previous,
            )?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Cannot back up the previous plan. {e}")),
    }
    atomic_write(dir, &path, &bytes)?;
    for old in version_paths(dir).into_iter().skip(8) {
        if let Err(e) = fs::remove_file(old) {
            bevy::log::warn!("Could not retire an old revision. {e}");
        }
    }
    Ok(())
}

pub fn save_local_project_in(
    root: &Path,
    existing_id: Option<&str>,
    project: &Project,
    preview_png: Option<&[u8]>,
) -> Result<ProjectSummary, String> {
    project.validate()?;
    let id = match existing_id {
        Some(id) if valid_project_id(id) => id.to_owned(),
        _ => new_project_id(&project.name),
    };
    let dir = root.join(&id);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create project folder: {e}"))?;
    save_with_history(&dir, project)?;
    let meta = compute_meta(id.clone(), project, now_unix());
    let meta_bytes =
        serde_json::to_vec_pretty(&meta).map_err(|e| format!("Could not encode metadata: {e}"))?;
    atomic_write(&dir, &dir.join("meta.json"), &meta_bytes)?;
    let preview_path = dir.join("preview.png");
    if let Some(bytes) = preview_png {
        atomic_write(&dir, &preview_path, bytes)?;
    } else if !preview_path.exists() {
        let thumb = render_plan_thumbnail(project);
        let _ = atomic_write(&dir, &preview_path, &thumb);
    }
    let preview_mtime = preview_time(&preview_path);
    Ok(ProjectSummary {
        meta,
        preview_path,
        preview_mtime,
    })
}

pub fn save_preview_bytes_in(root: &Path, id: &str, png_bytes: &[u8]) -> Result<PathBuf, String> {
    if !valid_project_id(id) {
        return Err("Invalid project identifier.".into());
    }
    let dir = root.join(id);
    if !dir.is_dir() {
        return Err("Project folder no longer exists.".into());
    }
    let preview_path = dir.join("preview.png");
    atomic_write(&dir, &preview_path, png_bytes)?;
    Ok(preview_path)
}

pub fn list_projects_in(root: &Path) -> Vec<ProjectSummary> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Some(id) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        if !valid_project_id(&id) {
            continue;
        }
        let project_path = dir.join("project.nook");
        if !project_path.is_file() {
            continue;
        }
        let meta_path = dir.join("meta.json");
        let meta = fs::read(&meta_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<ProjectMeta>(&b).ok())
            .filter(|m| m.id == id)
            .or_else(|| {
                let project = Project::load(&project_path).ok()?;
                Some(compute_meta(
                    id.clone(),
                    &project,
                    file_mtime(&project_path),
                ))
            });
        let Some(meta) = meta else {
            continue;
        };
        let preview_path = dir.join("preview.png");
        let preview_mtime = preview_time(&preview_path);
        list.push(ProjectSummary {
            meta,
            preview_path,
            preview_mtime,
        });
    }
    list.sort_by(|a, b| {
        b.meta
            .updated_unix
            .cmp(&a.meta.updated_unix)
            .then_with(|| a.meta.name.cmp(&b.meta.name))
    });
    list
}

pub fn load_local_project_in(root: &Path, id: &str) -> Result<Project, String> {
    if !valid_project_id(id) {
        return Err("Invalid project identifier.".into());
    }
    Project::load(&root.join(id).join("project.nook"))
}

pub fn delete_local_project_in(root: &Path, id: &str) -> Result<(), String> {
    if !valid_project_id(id) {
        return Err("Invalid project identifier.".into());
    }
    let dir = root.join(id);
    if dir.is_dir() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete project: {e}"))?;
    }
    Ok(())
}

pub fn duplicate_local_project_in(root: &Path, id: &str) -> Result<ProjectSummary, String> {
    let mut project = load_local_project_in(root, id)?;
    project.name = name_for_copy(&project.name, "copy");
    let preview = fs::read(root.join(id).join("preview.png")).ok();
    save_local_project_in(root, None, &project, preview.as_deref())
}

pub fn name_for_copy(name: &str, label: &str) -> String {
    let suffix = format!(" ({label})");
    let mut name = name.trim().to_owned();
    while name.len() + suffix.len() > 200 && name.pop().is_some() {}
    name + &suffix
}

/// Preserve the destination chosen in the file dialog. Never silently replace a
/// different file if the platform did not append the requested extension.
pub fn export_path(mut path: PathBuf, extension: &str) -> Result<PathBuf, String> {
    match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case(extension) => Ok(path),
        Some(_) => Err(format!("Choose a filename ending in .{extension}.")),
        None => {
            path.set_extension(extension);
            if path.exists() {
                Err(format!(
                    "{} already exists. Select that file explicitly to replace it.",
                    path.display()
                ))
            } else {
                Ok(path)
            }
        }
    }
}

pub fn sanitize_filename(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .take(64)
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        fallback.into()
    } else {
        trimmed.into()
    }
}

/// Convert unix timestamp (seconds) into `(year, month, day, hour, minute, second)` UTC.
fn unix_to_ymd_hms(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    // Howard Hinnant's civil_from_days algorithm (exact proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = y + i64::from(m <= 2);
    (year, m, d, hour, minute, second)
}

/// App-managed outputs must not follow a redirected renders or exports folder.
pub(crate) fn ensure_output_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(format!(
            "Use a regular folder for {}. Links are not supported.",
            dir.display()
        ));
    }
    Ok(())
}

pub fn next_render_path_in(renders_dir: &Path, project_name: &str) -> Result<PathBuf, String> {
    ensure_output_dir(renders_dir)?;
    let stem = sanitize_filename(project_name, "Cozy Nook");
    let (y, mo, d, h, mi, s) = unix_to_ymd_hms(now_unix());
    let base = format!("{stem}_{y:04}-{mo:02}-{d:02}_{h:02}-{mi:02}-{s:02}");
    let mut candidate = renders_dir.join(format!("{base}.png"));
    let mut suffix = 2u32;
    while candidate.exists() {
        candidate = renders_dir.join(format!("{base}_{suffix}.png"));
        suffix += 1;
    }
    Ok(candidate)
}

pub fn count_renders_in(renders_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(renders_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .count()
}

pub fn format_relative_time(updated_unix: u64) -> String {
    if updated_unix == 0 {
        return "Saved".into();
    }
    let now = now_unix();
    let diff = now.saturating_sub(updated_unix);
    if diff < 60 {
        "Just now".into()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 86_400 * 7 {
        format!("{}d ago", diff / 86_400)
    } else {
        let (y, m, d, ..) = unix_to_ymd_hms(updated_unix);
        let months = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mon = months
            .get((m.saturating_sub(1)) as usize)
            .copied()
            .unwrap_or("");
        format!("{mon} {d}, {y}")
    }
}

fn check_render_target(dir: &Path, path: &Path) -> Result<(), String> {
    ensure_output_dir(dir)?;
    if !dir.is_absolute() {
        return Err("The renders folder needs an absolute path.".into());
    }
    if path == dir {
        return Ok(());
    }
    if path.parent() != Some(dir)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err("Choose a PNG file from the renders folder.".into());
    }
    let mut signature = [0; 8];
    fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut signature))
        .map_err(|e| format!("Cannot read render: {e}"))?;
    if &signature != b"\x89PNG\r\n\x1a\n" {
        return Err("This file is not a PNG image.".into());
    }
    Ok(())
}

pub fn open_render(image: Option<&Path>) -> Result<(), String> {
    let dir = renders_dir()?;
    let path = image.unwrap_or(&dir);
    check_render_target(&dir, path)?;
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .ok_or("Cannot locate Windows Explorer.")?;
        let mut c = std::process::Command::new(windows.join("explorer.exe"));
        c.arg(path);
        c
    };
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open {}: {e}", path.display()))
}

/// Fast CPU renderer producing a clean `640x400` architectural floor-plan thumbnail PNG.
pub fn render_plan_thumbnail(project: &Project) -> Vec<u8> {
    const W: u32 = 640;
    const H: u32 = 400;
    let paper = Rgba([252, 251, 246, 255]);
    let grid = Rgba([238, 242, 234, 255]);
    let wall_fill = Rgba([44, 62, 53, 255]);
    let door_fill = Rgba([252, 251, 246, 255]);
    let window_fill = Rgba([186, 212, 224, 255]);

    let mut img = RgbaImage::from_pixel(W, H, paper);
    // Subtle blueprint grid
    for y in (0..H).step_by(20) {
        for x in 0..W {
            img.put_pixel(x, y, grid);
        }
    }
    for x in (0..W).step_by(20) {
        for y in 0..H {
            img.put_pixel(x, y, grid);
        }
    }

    let Some((min, max)) = project.bounds() else {
        return encode_png(&img);
    };
    let span_x = (max.x - min.x).max(0.5);
    let span_y = (max.y - min.y).max(0.5);
    let pad = 42.0;
    let scale = ((W as f64 - pad * 2.0) / span_x).min((H as f64 - pad * 2.0) / span_y);
    let cx = (min.x + max.x) * 0.5;
    let cy = (min.y + max.y) * 0.5;
    let to_px = |p: Point| -> (f64, f64) {
        (
            (p.x - cx) * scale + W as f64 * 0.5,
            (p.y - cy) * scale + H as f64 * 0.5,
        )
    };

    // 1. Rooms (scanline filled polygons)
    for room in project.faces() {
        let color = project.style(&room).map_or(project.floor, |s| s.floor);
        let poly: Vec<_> = room.polygon.iter().map(|&p| to_px(p)).collect();
        fill_polygon(&mut img, &poly, Rgba([color[0], color[1], color[2], 255]));
    }

    // 2. Furniture footprints (sort corners cyclically around centroid so quad never self-intersects)
    for item in &project.furniture {
        let mut corners: Vec<_> = item.floor_corners().into_iter().map(to_px).collect();
        if corners.len() >= 3 {
            let mx = corners.iter().map(|p| p.0).sum::<f64>() / corners.len() as f64;
            let my = corners.iter().map(|p| p.1).sum::<f64>() / corners.len() as f64;
            corners.sort_by(|a, b| {
                (a.1 - my)
                    .atan2(a.0 - mx)
                    .total_cmp(&(b.1 - my).atan2(b.0 - mx))
            });
        }
        // Blend slightly toward warm sand so dark-mesh imports read cleanly on plan cards
        let lift = |c: u8| ((u16::from(c) * 3 + 215) / 4) as u8;
        let fill = Rgba([
            lift(item.color[0]),
            lift(item.color[1]),
            lift(item.color[2]),
            255,
        ]);
        fill_polygon(&mut img, &corners, fill);
        let border = Rgba([
            fill[0].saturating_sub(42),
            fill[1].saturating_sub(42),
            fill[2].saturating_sub(42),
            255,
        ]);
        for i in 0..corners.len() {
            draw_thick_segment(
                &mut img,
                corners[i],
                corners[(i + 1) % corners.len()],
                1.4,
                border,
            );
        }
    }

    // 3. Walls (plus rounded corner caps so miter joints stay watertight)
    for wall in &project.walls {
        let a = to_px(wall.a);
        let b = to_px(wall.b);
        let thick = (wall.thickness * scale).clamp(3.0, 26.0);
        draw_thick_segment(&mut img, a, b, thick, wall_fill);
        fill_disc(&mut img, a, thick * 0.5, wall_fill);
        fill_disc(&mut img, b, thick * 0.5, wall_fill);
    }

    // 4. Doors & windows
    let swing_color = Rgba([92, 114, 102, 255]);
    for opening in &project.openings {
        let Some(wall) = project.walls.iter().find(|w| w.id == opening.wall) else {
            continue;
        };
        let p0 = to_px(wall.point_at(opening.offset - opening.width * 0.5));
        let p1 = to_px(wall.point_at(opening.offset + opening.width * 0.5));
        let thick = (wall.thickness * scale).clamp(3.0, 26.0);
        let col = if opening.kind == OpeningKind::Window {
            window_fill
        } else {
            door_fill
        };
        draw_thick_segment(&mut img, p0, p1, thick + 1.0, col);
        if opening.kind == OpeningKind::Door {
            let (hinge, dir) = opening.leaf();
            let axis = (wall.b - wall.a) / wall.length();
            let left = Point::new(-axis.y, axis.x);
            let origin = wall.point_at(opening.offset + hinge);
            let tip = origin + (axis * dir.x + left * dir.y) * opening.width;
            draw_thick_segment(&mut img, to_px(origin), to_px(tip), 1.8, swing_color);
        }
    }

    encode_png(&img)
}

fn fill_disc(img: &mut RgbaImage, center: (f64, f64), radius: f64, color: Rgba<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let r2 = radius * radius;
    let x0 = (center.0 - radius).floor().clamp(0.0, (w - 1) as f64) as i32;
    let x1 = (center.0 + radius).ceil().clamp(0.0, (w - 1) as f64) as i32;
    let y0 = (center.1 - radius).floor().clamp(0.0, (h - 1) as f64) as i32;
    let y1 = (center.1 + radius).ceil().clamp(0.0, (h - 1) as f64) as i32;
    for y in y0..=y1 {
        let dy = y as f64 + 0.5 - center.1;
        for x in x0..=x1 {
            let dx = x as f64 + 0.5 - center.0;
            if dx * dx + dy * dy <= r2 {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn fill_polygon(img: &mut RgbaImage, poly: &[(f64, f64)], color: Rgba<u8>) {
    if poly.len() < 3 {
        return;
    }
    let (w, h) = (img.width() as i32, img.height() as i32);
    let min_y = poly
        .iter()
        .map(|p| p.1)
        .fold(f64::INFINITY, f64::min)
        .floor()
        .clamp(0.0, (h - 1) as f64) as i32;
    let max_y = poly
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil()
        .clamp(0.0, (h - 1) as f64) as i32;
    let mut xs = Vec::new();
    for y in min_y..=max_y {
        let sy = y as f64 + 0.5;
        xs.clear();
        for i in 0..poly.len() {
            let (x0, y0) = poly[i];
            let (x1, y1) = poly[(i + 1) % poly.len()];
            if (y0 > sy) != (y1 > sy) {
                xs.push(x0 + (sy - y0) * (x1 - x0) / (y1 - y0));
            }
        }
        xs.sort_by(f64::total_cmp);
        for span in xs.chunks_exact(2) {
            let x_start = span[0].floor().clamp(0.0, (w - 1) as f64) as i32;
            let x_end = span[1].ceil().clamp(0.0, (w - 1) as f64) as i32;
            for x in x_start..=x_end {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn draw_thick_segment(
    img: &mut RgbaImage,
    a: (f64, f64),
    b: (f64, f64),
    thickness: f64,
    color: Rgba<u8>,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy);
    if len < 1e-4 {
        return;
    }
    let nx = -dy / len * (thickness * 0.5);
    let ny = dx / len * (thickness * 0.5);
    let poly = [
        (a.0 + nx, a.1 + ny),
        (b.0 + nx, b.1 + ny),
        (b.0 - nx, b.1 - ny),
        (a.0 - nx, a.1 - ny),
    ];
    fill_polygon(img, &poly, color);
}

pub fn encode_png(img: &RgbaImage) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let _ = img.write_to(&mut buf, ImageFormat::Png);
    buf.into_inner()
}

/// Resize an arbitrary RGBA image (such as a 3D viewport capture) to a clean 640×400 cover thumbnail PNG.
pub fn crop_preview_png(image: &bevy::prelude::Image) -> Result<Vec<u8>, String> {
    let dyn_img = image
        .clone()
        .try_into_dynamic()
        .map_err(|e| e.to_string())?;
    let resized = dyn_img
        .resize_to_fill(640, 400, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let first = resized.get_pixel(0, 0);
    if resized.pixels().all(|p| p == first) {
        return Err("The viewport is empty. Keep the floor plan thumbnail.".into());
    }
    Ok(encode_png(&resized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_gallery_pngs_and_their_folder_can_open_externally() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("renders");
        check_render_target(&dir, &dir).unwrap();
        let png = dir.join("day.png");
        RgbaImage::new(1, 1).save(&png).unwrap();
        check_render_target(&dir, &png).unwrap();
        for other in [home.path().join("outside.png"), dir.join("notes.txt")] {
            fs::copy(&png, &other).unwrap();
            assert!(check_render_target(&dir, &other).is_err());
        }
        #[cfg(unix)]
        {
            let link = dir.join("link.png");
            std::os::unix::fs::symlink(&png, &link).unwrap();
            assert!(check_render_target(&dir, &link).is_err());
        }
        fs::write(&png, b"wrong contents").unwrap();
        assert!(check_render_target(&dir, &png).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_redirect_the_render_gallery() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let renders = home.path().join("renders");
        std::os::unix::fs::symlink(elsewhere.path(), &renders).unwrap();
        assert!(next_render_path_in(&renders, "Kitchen").is_err());
    }

    #[test]
    fn simultaneous_copies_and_extension_changes_protect_existing_files() {
        let home = tempfile::tempdir().unwrap();
        let original = home.path().join("room.nook");
        fs::write(&original, b"saved").unwrap();
        assert!(export_path(home.path().join("room"), "nook").is_err());
        assert!(export_path(original.clone(), "nookbundle").is_err());
        assert_eq!(export_path(original.clone(), "nook").unwrap(), original);
        assert!(export_path(home.path().join("next.NOOK"), "nook").is_ok());
        let names: std::collections::HashSet<_> =
            (0..100).map(|_| new_project_id("Room")).collect();
        assert_eq!(names.len(), 100);
        let name = name_for_copy(&"é".repeat(100), "recovered");
        assert!(name.len() <= 200 && name.ends_with(" (recovered)"));
    }

    #[test]
    fn overwriting_a_plan_keeps_eight_distinct_recent_versions() {
        let root = tempfile::tempdir().unwrap();
        let mut p = Project::demo();
        let id = save_local_project_in(root.path(), None, &p, Some(b"preview"))
            .unwrap()
            .meta
            .id;
        for i in 1..=10 {
            p.name = format!("Layout {i}");
            save_local_project_in(root.path(), Some(&id), &p, Some(b"preview")).unwrap();
        }
        save_local_project_in(root.path(), Some(&id), &p, Some(b"preview")).unwrap();
        let versions = super::version_paths(&root.path().join(id));
        assert_eq!(versions.len(), 8);
        for (i, path) in versions.iter().enumerate() {
            assert_eq!(
                Project::load(path).unwrap().name,
                format!("Layout {}", 9 - i)
            );
        }
    }

    #[test]
    fn local_project_lifecycle_save_rename_duplicate_delete() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Project::demo();
        let saved = save_local_project_in(dir.path(), None, &p, None).unwrap();
        assert!(
            dir.path()
                .join(&saved.meta.id)
                .join("project.nook")
                .is_file()
        );
        assert!(saved.preview_path.is_file());
        assert_eq!(saved.meta.rooms, 2);

        // Renaming preserves stable project ID and does not duplicate
        p.name = "Renamed Loft".into();
        let updated = save_local_project_in(dir.path(), Some(&saved.meta.id), &p, None).unwrap();
        assert_eq!(updated.meta.id, saved.meta.id);
        assert_eq!(list_projects_in(dir.path()).len(), 1);
        assert_eq!(
            load_local_project_in(dir.path(), &saved.meta.id).unwrap(),
            p
        );

        // Duplicate creates a second independent entry
        let dup = duplicate_local_project_in(dir.path(), &saved.meta.id).unwrap();
        assert_ne!(dup.meta.id, saved.meta.id);
        assert_eq!(list_projects_in(dir.path()).len(), 2);

        // Delete removes only the target entry
        delete_local_project_in(dir.path(), &dup.meta.id).unwrap();
        assert_eq!(list_projects_in(dir.path()).len(), 1);
    }

    #[test]
    fn render_paths_create_unique_png_files_in_renders_folder() {
        let dir = tempfile::tempdir().unwrap();
        let renders = dir.path().join("renders");
        let p1 = next_render_path_in(&renders, "The Elm Apartment!").unwrap();
        assert!(renders.is_dir());
        assert_eq!(p1.extension().and_then(|e| e.to_str()), Some("png"));
        fs::write(&p1, b"x").unwrap();
        let p2 = next_render_path_in(&renders, "The Elm Apartment!").unwrap();
        assert_ne!(p1, p2);
        assert_eq!(count_renders_in(&renders), 1);
    }
}
