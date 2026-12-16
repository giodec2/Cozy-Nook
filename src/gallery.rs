//! Local render contact sheet and lightbox. Decode only visible images, off the UI thread.
use crate::{
    storage,
    ui::{ACCENT, BORDER, INK, MUTED, PAPER, serif},
};
use bevy_egui::egui::{
    self, Align, Button, Color32, CornerRadius, FontId, Key, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, vec2,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    time::Duration,
};

struct ImageFile {
    path: PathBuf,
    time: u64,
}

fn images_in(dir: &Path) -> Result<Vec<ImageFile>, String> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.extension()?.eq_ignore_ascii_case("png") || !entry.file_type().ok()?.is_file()
            {
                return None;
            }
            Some(ImageFile {
                time: storage::file_mtime(&path),
                path,
            })
        })
        .collect();
    list.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.path.cmp(&a.path)));
    Ok(list)
}

fn decode(path: &Path, width: u32) -> Result<egui::ColorImage, String> {
    let mut file = image::ImageReader::open(path).map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    file.limits(limits);
    let mut image = file.decode().map_err(|e| e.to_string())?;
    if image.width().max(image.height()) > width {
        image = image.thumbnail(width, width);
    }
    let rgba = image.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

type Job = Mutex<mpsc::Receiver<(usize, bool, Result<egui::ColorImage, String>)>>;

#[derive(Default)]
pub struct Gallery {
    pub open: bool,
    files: Vec<ImageFile>,
    index: usize,
    thumbs: HashMap<usize, Option<TextureHandle>>,
    preview: Option<(usize, TextureHandle)>,
    pending: Option<Job>,
    error: Option<String>,
}

impl Gallery {
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            ..Self::default()
        };
        let result = storage::renders_dir().and_then(|dir| {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            images_in(&dir)
        });
        match result {
            Ok(images) => self.files = images,
            Err(error) => self.error = Some(error),
        }
    }

    fn request(&mut self, ctx: &egui::Context, index: usize, large: bool) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(Mutex::new(rx));
        let ctx = ctx.clone();
        let path = self.files[index].path.clone();
        std::thread::spawn(move || {
            let result = decode(&path, if large { 1920 } else { 240 });
            let _ = tx.send((index, large, result));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.pending.as_ref() else {
            return;
        };
        let result = job.lock().unwrap().try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        self.pending = None;
        let Ok((index, large, result)) = result else {
            self.error = Some("The image reader stopped. Reopen the gallery to retry.".to_owned());
            self.thumbs.insert(self.index, None);
            return;
        };
        match result {
            Ok(pixels) => {
                let tex = ctx.load_texture(
                    format!("render-{index}-{large}"),
                    pixels,
                    egui::TextureOptions::LINEAR,
                );
                if large {
                    self.preview = Some((index, tex));
                } else {
                    self.thumbs.insert(index, Some(tex));
                }
            }
            Err(error) => {
                if index == self.index {
                    self.error = Some(format!("Preview unavailable. {error}"));
                }
                self.thumbs.insert(index, None);
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        self.poll(ctx);
        let modal = egui::Modal::new(egui::Id::new("render_gallery"))
            .show(ctx, |ui| self.contents(ui, ctx));
        if modal.should_close() || modal.inner {
            *self = Self::default();
        }
    }

    fn contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> bool {
        let width = (ctx.content_rect().width() - 110.).min(1180.);
        let height = (ctx.content_rect().height() - 110.).min(820.);
        let n = self.files.len();
        ui.set_width(width);
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Renders").font(FontId::new(30., serif())));
            if n > 0 {
                ui.label(RichText::new(format!("{} / {n}", self.index + 1)).color(MUTED));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Done").clicked();
                if ui.button("Open folder").clicked()
                    && let Err(e) = storage::renders_dir().and_then(|p| storage::open_path(&p))
                {
                    self.error = Some(e);
                }
                if let Some(file) = self.files.get(self.index)
                    && ui.button("Open full size").clicked()
                    && let Err(e) = storage::open_path(&file.path)
                {
                    self.error = Some(e);
                }
            });
        });
        ui.separator();
        if n == 0 {
            ui.add_space(18.);
            ui.label("Your gallery is empty. Choose a camera in 3D and click Render to save your first photo.");
            ui.add_space(18.);
        } else {
            let old = self.index;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.index > 0, Button::new("‹ Previous"))
                    .clicked()
                    || ui.input(|i| i.key_pressed(Key::ArrowLeft))
                {
                    self.index = self.index.saturating_sub(1);
                }
                if ui
                    .add_enabled(self.index + 1 < n, Button::new("Next ›"))
                    .clicked()
                    || ui.input(|i| i.key_pressed(Key::ArrowRight))
                {
                    self.index = (self.index + 1).min(n - 1);
                }
                ui.add(
                    egui::Label::new(
                        self.files[self.index]
                            .path
                            .file_name()
                            .unwrap()
                            .to_string_lossy(),
                    )
                    .truncate(),
                );
            });
            self.lightbox(ui, ctx, width, height);
            self.filmstrip(ui, ctx, old);
            if old != self.index {
                self.error = None;
                ctx.request_repaint();
            }
        }
        if let Some(reason) = &self.error {
            ui.colored_label(crate::ui::ERROR, reason);
        }
        close
    }

    fn lightbox(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, width: f32, height: f32) {
        let (frame, _) =
            ui.allocate_exact_size(vec2(width, (height - 218.).max(60.)), Sense::hover());
        ui.painter().rect_filled(frame, CornerRadius::same(9), INK);
        if let Some((id, tex)) = &self.preview
            && *id == self.index
        {
            let scale = (frame.size() / tex.size_vec2()).min_elem();
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(frame.center(), tex.size_vec2() * scale),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
        } else if self.thumbs.get(&self.index).is_some_and(Option::is_none) {
            ui.painter().text(
                frame.center(),
                egui::Align2::CENTER_CENTER,
                "No preview available",
                FontId::proportional(17.),
                PAPER,
            );
        } else {
            self.request(ctx, self.index, true);
            egui::Spinner::new()
                .color(PAPER)
                .paint_at(ui, Rect::from_center_size(frame.center(), vec2(40., 40.)));
        }
    }

    fn filmstrip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, old: usize) {
        let n = self.files.len();
        egui::ScrollArea::horizontal()
            .id_salt("render_strip")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for index in 0..n {
                        let (r, response) = ui.allocate_exact_size(vec2(127., 84.), Sense::click());
                        if response.clicked() {
                            self.index = index;
                        }
                        if old != self.index && self.index == index {
                            response.scroll_to_me(None);
                        }
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        ui.painter().rect_filled(r, 6, BORDER);
                        if let Some(Some(tex)) = self.thumbs.get(&index) {
                            let scale = (r.size() / tex.size_vec2()).min_elem();
                            ui.painter().image(
                                tex.id(),
                                Rect::from_center_size(r.center(), tex.size_vec2() * scale),
                                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        } else if !self.thumbs.contains_key(&index) {
                            self.request(ctx, index, false);
                        }
                        if index == self.index {
                            ui.painter().rect_stroke(
                                r,
                                6,
                                Stroke::new(3., ACCENT),
                                StrokeKind::Inside,
                            );
                        }
                    }
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_keeps_aspect_ratio_and_skips_non_images() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("day.png");
        image::RgbaImage::new(600, 300).save(&path).unwrap();
        fs::write(tmp.path().join("notes.txt"), b"hello").unwrap();
        assert_eq!(images_in(tmp.path()).unwrap().len(), 1);
        assert_eq!(decode(&path, 240).unwrap().size, [240, 120]);
    }
}
