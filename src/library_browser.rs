use crate::{
    catalog::{Catalog, ImportedLibrary, ModelPart},
    editor::{BuildPage, Editor, Shelf},
    packages::{self, PACKS, Transfer},
    ui::{ACCENT, INK, MUTED, PAPER, serif},
};
use bevy::prelude::Resource;
use bevy_egui::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, vec2,
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    time::Duration,
};

struct Download {
    pack: usize,
    progress: Arc<Transfer>,
    result: Mutex<mpsc::Receiver<Result<ImportedLibrary, String>>>,
}
type MeshResults = Vec<(String, Result<Vec<ModelPart>, String>)>;

#[derive(Resource, Default)]
pub struct LibraryBrowser {
    pub open: bool,
    pub repair_open: bool,
    pub unavailable: BTreeMap<String, String>,
    pack: usize,
    query: String,
    download: Option<Download>,
    seen: Option<(u64, u64, Option<String>)>,
    loading: Option<Mutex<mpsc::Receiver<MeshResults>>>,
    requested: HashSet<String>,
    failed: HashSet<String>,
    resident: HashSet<String>,
    message: Option<(String, bool)>,
}
impl LibraryBrowser {
    /// A bundle or direct import can repair a failed download without adding a
    /// new catalogue ID. Ignore stale results for the files it replaced.
    pub fn register(&mut self, catalog: &mut Catalog, library: ImportedLibrary) -> usize {
        for item in &library.items {
            self.failed.remove(&item.id);
            self.requested.remove(&item.id);
        }
        self.seen = None;
        catalog.install(library)
    }

    pub fn poll(&mut self, ctx: &egui::Context, editor: &mut Editor, catalog: &mut Catalog) {
        if let Some(task) = &self.download {
            let result = task.result.lock().unwrap().try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                let result = result
                    .unwrap_or_else(|_| Err("The download worker stopped. Try again.".into()));
                self.download = None;
                let (message, error) = match result {
                    Ok(lib) => {
                        let name = lib.name.clone();
                        let n = self.register(catalog, lib);
                        (
                            format!(
                                "{name} · {n} new {} added",
                                if n == 1 { "piece" } else { "pieces" }
                            ),
                            false,
                        )
                    }
                    Err(e) => (e, true),
                };
                editor.notify(&message, error);
                self.message = Some((message, error));
            }
        }
        if let Some(worker) = &self.loading {
            let result = worker.lock().unwrap().try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                self.loading = None;
                self.seen = None;
                match result {
                    Ok(models) => {
                        for (id, r) in models {
                            if !self.requested.remove(&id) {
                                continue;
                            }
                            match r {
                                Ok(mesh) if !mesh.is_empty() => {
                                    if catalog.set_geometry(&id, mesh) {
                                        self.resident.insert(id);
                                    }
                                }
                                other => {
                                    self.failed.insert(id);
                                    editor.notify(
                                        other.err().unwrap_or_else(|| {
                                            "This model contains no geometry.".into()
                                        }),
                                        true,
                                    );
                                }
                            }
                        }
                    }
                    Err(_) => editor.notify("Furniture loading was interrupted.", true),
                }
                self.failed.extend(self.requested.drain());
            }
        }
        let state = (
            editor.revision,
            catalog.generation,
            editor.placement.clone(),
        );
        if self.loading.is_none() && self.seen.as_ref() != Some(&state) {
            self.seen = Some(state);
            self.unavailable = self.missing(editor, catalog);
            let active: HashSet<_> = editor
                .project
                .asset_ids()
                .chain(editor.placement.as_deref())
                .filter(|_| editor.screen == crate::editor::Screen::Editor)
                .filter_map(|id| catalog.get(id))
                .map(|item| item.id.clone())
                .collect();
            // The archive remains installed. Release decoded vertices and plan textures
            // when switching projects or trying another piece from the catalogue.
            self.resident.retain(|id| {
                if active.contains(id) {
                    return true;
                }
                catalog.set_geometry(id, vec![]);
                editor.top_views.remove(id);
                false
            });
            let wanted: HashSet<_> = active
                .into_iter()
                .filter(|id| {
                    id.contains(':')
                        && !self.failed.contains(id)
                        && catalog.get(id).is_some_and(|item| item.model.is_empty())
                })
                .collect();
            if !wanted.is_empty() {
                let (tx, rx) = mpsc::channel();
                self.requested = wanted.clone();
                self.loading = Some(Mutex::new(rx));
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let result = match packages::directory() {
                        Ok(dir) => packages::load_models(&dir, &wanted),
                        Err(e) => wanted.into_iter().map(|id| (id, Err(e.clone()))).collect(),
                    };
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
            }
        }
        if self.download.is_some() || self.loading.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn missing(&self, editor: &Editor, catalog: &Catalog) -> BTreeMap<String, String> {
        editor
            .project
            .asset_refs()
            .filter(|(id, _)| id.contains(':'))
            .filter_map(|(id, name)| {
                let id = crate::catalog::canonical_id(id);
                if let Some(item) = catalog.get(&id)
                    && (!item.model.is_empty() || !self.failed.contains(&item.id))
                {
                    return None;
                }
                Some((id.into_owned(), name.to_owned()))
            })
            .collect()
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Returns true only for the explicit, non-destructive placeholder render.
    pub fn repair(&mut self, ctx: &egui::Context, editor: &mut Editor) -> bool {
        if !self.repair_open {
            return false;
        }
        if self.unavailable.is_empty() && !self.loading() {
            self.repair_open = false;
            return false;
        }
        let busy = self.installing() || editor.import_busy() || self.loading();
        let mut render = false;
        let mut download = None;
        let modal = egui::Modal::new(egui::Id::new("repair_models")).show(ctx, |ui| {
            ui.set_width(440.);
            ui.label(RichText::new("Restore missing models").font(FontId::new(28., serif())));
            ui.label(
                "Your layout is intact. Download a missing piece or locate its GLB or SH3F file.",
            );
            ui.separator();
            download = self.repair_items(ui, ctx, editor, busy);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Loading models…");
                });
            } else if let Some((msg, true, _)) = &editor.status {
                ui.colored_label(crate::ui::ERROR, msg);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Keep editing").clicked() {
                    self.repair_open = false;
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Render with placeholders"))
                    .clicked()
                {
                    render = true;
                    self.repair_open = false;
                }
            });
        });
        if modal.should_close() {
            self.repair_open = false;
        }
        if let Some((pack, idx)) = download {
            self.pack = pack;
            self.install(ctx, Some(idx));
        }
        render
    }

    fn repair_items(
        &self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        editor: &mut Editor,
        busy: bool,
    ) -> Option<(usize, usize)> {
        let mut download = None;
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                for (id, name) in &self.unavailable {
                    ui.horizontal(|ui| {
                        ui.add_sized([210., 30.], egui::Label::new(name).truncate())
                            .on_hover_text(id);
                        if let Some((pack, idx)) = PACKS.iter().enumerate().find_map(|(n, p)| {
                            p.items.iter().position(|i| i.id == *id).map(|i| (n, i))
                        }) {
                            let package = &PACKS[pack];
                            let size = package
                                .archive
                                .as_ref()
                                .map_or_else(|| package.items[idx].bytes(), |a| a.bytes);
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(format!("Restore · {}", mb(size))),
                                )
                                .on_hover_text(&package.name)
                                .clicked()
                            {
                                download = Some((pack, idx));
                            }
                        } else if ui
                            .add_enabled(!busy, egui::Button::new("Locate original…"))
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Model library", &["glb", "sh3f"])
                                .pick_file()
                        {
                            editor.start_import(ctx, Some(path));
                        }
                    });
                }
            });
        download
    }

    pub fn installing(&self) -> bool {
        self.download.is_some()
    }

    fn install(&mut self, ctx: &egui::Context, one: Option<usize>) {
        if self.download.is_some() {
            return;
        }
        let pack = self.pack;
        let progress = Arc::new(Transfer::default());
        let (tx, rx) = mpsc::channel();
        self.download = Some(Download {
            pack,
            progress: progress.clone(),
            result: Mutex::new(rx),
        });
        self.message = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = packages::directory()
                .and_then(|dir| packages::install(&dir, &PACKS[pack], one, &progress));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn pack_list(&mut self, ui: &mut egui::Ui, present: &HashSet<&str>) {
        for (n, p) in PACKS.iter().enumerate() {
            let installed = p
                .items
                .iter()
                .filter(|i| present.contains(i.id.as_str()))
                .count();
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 70.), Sense::click());
            let active = n == self.pack;
            let paint = ui.painter();
            if active || response.hovered() {
                paint.rect_filled(
                    rect,
                    7,
                    if active {
                        Color32::from_rgb(227, 238, 226)
                    } else {
                        PAPER
                    },
                );
            }
            let ink = if active { ACCENT } else { INK };
            let mut title = egui::text::LayoutJob::simple(
                p.name.clone(),
                FontId::proportional(16.),
                ink,
                rect.width() - 20.,
            );
            title.wrap.max_rows = 2;
            let title = paint.layout_job(title);
            let block_height = title.size().y + 20.;
            let top = rect.left_top() + vec2(10., (rect.height() - block_height) * 0.5);
            let count_top = top + vec2(0., title.size().y + 4.);
            paint.galley(top, title, ink);
            paint.text(
                count_top,
                Align2::LEFT_TOP,
                format!("{installed} of {} installed", p.items.len()),
                FontId::proportional(12.),
                MUTED,
            );
            if response.clicked() {
                self.pack = n;
                self.query.clear();
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, &p.name)
            });
        }
    }
    fn details(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        present: &HashSet<&str>,
        height: f32,
        top: f32,
    ) {
        let pack = &PACKS[self.pack];
        let installed = pack
            .items
            .iter()
            .filter(|p| present.contains(p.id.as_str()))
            .count();
        let available = pack.items.len() - installed;
        let repair = pack.ids.iter().any(|id| self.failed.contains(id));
        let image_height = (height * 0.25).clamp(85., 155.);
        if let Some(t) = texture(ui, editor, &pack.cover) {
            let (r, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), image_height), Sense::hover());
            image_cover(ui, r, &t);
        }
        ui.add_space(3.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&pack.name)
                    .font(FontId::new(25., serif()))
                    .color(INK),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.hyperlink_to(&pack.license, &pack.license_url)
                    .on_hover_text(&pack.license);
                ui.hyperlink_to("Source", &pack.website)
                    .on_hover_text(&pack.credit);
            });
        });
        ui.label(&pack.description);
        ui.label(
            RichText::new(format!(
                "{} pieces   ·   {} new   ·   {} total",
                pack.items.len(),
                available,
                mb(pack.bytes())
            ))
            .color(MUTED),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    (available > 0 || repair) && self.download.is_none() && !editor.import_busy(),
                    egui::Button::new(
                        RichText::new(if repair {
                            "Repair files".into()
                        } else if available == 0 {
                            "Package installed".into()
                        } else {
                            format!("Add package  ·  {available} new")
                        })
                        .color(Color32::WHITE),
                    )
                    .fill(ACCENT),
                )
                .clicked()
            {
                self.install(ui.ctx(), None);
            }
            if installed > 0 && ui.button("Show in Furnish").clicked() {
                editor.browse = crate::catalog_menu::Browse {
                    package: Some(self.pack),
                    ..Default::default()
                };
                editor.shelf = Shelf::Furnish;
                self.open = false;
            }
        });
        if pack.archive.is_some() {
            ui.label(
                RichText::new("The first Scopia piece downloads the shared 69.5 MB archive.")
                    .size(12.)
                    .color(MUTED),
            );
        }
        ui.separator();
        ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY)
                .hint_text("Search pieces in this package"),
        );
        let list_height = (height - (ui.cursor().top() - top) - 49.).max(66.);
        self.piece_list(ui, editor, present, list_height);
    }
    fn piece_list(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        present: &HashSet<&str>,
        list_height: f32,
    ) {
        let pack = &PACKS[self.pack];
        let query = self.query.trim().to_lowercase();
        let matches: Vec<_> = pack
            .items
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                query.is_empty()
                    || p.name.to_lowercase().contains(&query)
                    || p.room.to_lowercase().contains(&query)
                    || p.category.to_lowercase().contains(&query)
            })
            .collect();
        if matches.is_empty() {
            ui.label("No matching pieces.");
        }
        egui::ScrollArea::vertical()
            .id_salt(("package_items", self.pack, &self.query))
            .max_height(list_height)
            .auto_shrink([false, false])
            .show_rows(ui, 54., matches.len(), |ui, range| {
                for &(i, p) in &matches[range] {
                    ui.push_id(&p.id, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(66., 50.), Sense::hover());
                            if let Some(t) = texture(ui, editor, &p.id) {
                                let size = t.size_vec2();
                                let fit = (r.width() / size.x).min(r.height() / size.y);
                                ui.painter().image(
                                    t.id(),
                                    Rect::from_center_size(r.center(), size * fit),
                                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                                    Color32::WHITE,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&p.name).strong());
                                let [w, d, h] = p.size;
                                ui.label(
                                    RichText::new(format!(
                                        "{}   ·   {:.0} × {:.0} × {:.0} cm",
                                        p.category,
                                        w * 100.,
                                        d * 100.,
                                        h * 100.
                                    ))
                                    .size(12.)
                                    .color(MUTED),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if present.contains(p.id.as_str()) {
                                    if ui
                                        .button("Place")
                                        .on_hover_text("Installed · place in your plan")
                                        .clicked()
                                    {
                                        editor.place(p.id.clone());
                                        if let Some(section) =
                                            crate::taxonomy::build_section(&p.room)
                                        {
                                            editor.shelf = Shelf::Build;
                                            editor.build_page = Some(BuildPage::Library(section));
                                            editor.build_query.clear();
                                        } else {
                                            editor.shelf = Shelf::Furnish;
                                            editor.browse = crate::catalog_menu::Browse {
                                                page: crate::catalog_menu::Page::Pieces(
                                                    crate::catalog_menu::Group::Room(
                                                        p.room.clone(),
                                                    ),
                                                    p.category.clone(),
                                                ),
                                                ..Default::default()
                                            };
                                        }
                                        self.open = false;
                                    }
                                } else if ui
                                    .add_enabled(
                                        self.download.is_none() && !editor.import_busy(),
                                        egui::Button::new("Add piece"),
                                    )
                                    .on_hover_text(if pack.archive.is_some() {
                                        "Use the shared Scopia archive".into()
                                    } else {
                                        mb(p.bytes())
                                    })
                                    .clicked()
                                {
                                    self.install(ui.ctx(), Some(i));
                                }
                            });
                        })
                    });
                }
            });
    }

    pub fn show(&mut self, ctx: &egui::Context, editor: &mut Editor, catalog: &Catalog) {
        if !self.open {
            return;
        }
        let width = (ctx.content_rect().width() - 70.).clamp(580., 860.);
        let height = (ctx.content_rect().height() - 110.).clamp(380., 690.);
        let present: HashSet<_> = catalog.items.iter().map(|i| i.id.as_str()).collect();
        let id = egui::Id::new("furniture_packages");
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_size(vec2(width + 16., height + 16.)))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.set_height(height);
                let top = ui.cursor().top();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Furniture libraries")
                            .font(FontId::new(32., serif()))
                            .color(INK),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.open = false;
                        }
                    });
                });
                ui.separator();
                let body_height = height - (ui.cursor().top() - top) - 48.;
                ui.allocate_ui_with_layout(
                    vec2(width, body_height),
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        ui.allocate_ui_with_layout(
                            vec2(176., body_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                self.pack_list(ui, &present);
                                ui.add_space(12.);
                                if ui
                                    .add_enabled(
                                        !editor.import_busy(),
                                        egui::Button::new("Import local library…"),
                                    )
                                    .on_hover_text("Open a Sweet Home 3D furniture library")
                                    .clicked()
                                    && let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Furniture library", &["sh3f"])
                                        .pick_file()
                                {
                                    editor.browse = Default::default();
                                    editor.start_import(ctx, Some(path));
                                    self.open = false;
                                }
                            },
                        );
                        ui.separator();
                        ui.vertical(|ui| {
                            self.details(ui, editor, &present, height, top);
                        });
                    },
                );
                if let Some(job) = &self.download {
                    let done = job.progress.received.load(Ordering::Relaxed);
                    let total = job.progress.total.load(Ordering::Relaxed);
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Installing {}", PACKS[job.pack].name));
                        if total > 0 {
                            ui.add(
                                egui::ProgressBar::new((done as f32 / total as f32).min(1.))
                                    .desired_width(140.)
                                    .show_percentage(),
                            );
                        }
                        if ui.button("Cancel").clicked() {
                            job.progress.cancel.store(true, Ordering::Relaxed);
                        }
                    });
                } else if let Some((msg, error)) = &self.message {
                    ui.separator();
                    ui.colored_label(if *error { Color32::DARK_RED } else { ACCENT }, msg);
                }
            });
        if modal.should_close() {
            self.open = false;
        }
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}
fn texture(ui: &egui::Ui, editor: &mut Editor, id: &str) -> Option<egui::TextureHandle> {
    editor
        .previews
        .entry(id.to_owned())
        .or_insert_with(|| {
            let img = image::load_from_memory(packages::preview(id)?)
                .ok()?
                .into_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            Some(ui.ctx().load_texture(
                id,
                egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                egui::TextureOptions::LINEAR,
            ))
        })
        .clone()
}
fn image_cover(ui: &egui::Ui, rect: Rect, t: &egui::TextureHandle) {
    let size = t.size_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale));
    ui.painter().image(t.id(), rect, uv, Color32::WHITE);
    ui.painter()
        .rect_stroke(rect, 0, Stroke::new(0.6, PAPER), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unavailable_models_offer_repair_without_flagging_healthy_or_loading_models() {
        let mut catalog = Catalog::default();
        let editor = Editor::new(catalog.example());
        let mut browser = LibraryBrowser::default();
        let id = editor.project.furniture[0].asset.clone();
        assert!(
            browser
                .missing(&editor, &Catalog::from_items(vec![]))
                .contains_key(&id)
        );
        let geometry =
            std::mem::take(&mut catalog.items.iter_mut().find(|i| i.id == id).unwrap().model);
        assert!(browser.missing(&editor, &catalog).is_empty());
        browser.failed.insert(id.clone());
        assert!(browser.missing(&editor, &catalog).contains_key(&id));
        assert!(catalog.set_geometry(&id, geometry));
        assert!(browser.missing(&editor, &catalog).is_empty());
    }

    #[test]
    fn repairing_an_installed_piece_invalidates_failed_and_pending_loads() {
        let pack = PACKS.iter().find(|pack| pack.archive.is_none()).unwrap();
        let item = &pack.items[0];
        let mut catalog = Catalog::from_items(vec![item.metadata(pack)]);
        let mut browser = LibraryBrowser::default();
        browser.failed.insert(item.id.clone());
        browser.requested.insert(item.id.clone());
        browser.seen = Some((1, catalog.generation, None));
        let count = browser.register(
            &mut catalog,
            ImportedLibrary {
                name: pack.name.clone(),
                id: pack.key.clone(),
                items: vec![item.metadata(pack)],
                skipped: 0,
            },
        );
        assert_eq!(count, 0);
        assert!(browser.seen.is_none());
        assert!(!browser.failed.contains(&item.id));
        assert!(!browser.requested.contains(&item.id));
    }

    #[test]
    fn selector_stays_on_screen_with_a_status_and_a_long_catalogue() {
        let catalog = Catalog::default();
        for size in [vec2(960., 620.), vec2(1440., 920.)] {
            let ctx = egui::Context::default();
            crate::ui::configure(&ctx);
            let mut editor = Editor::new(catalog.example());
            let mut browser = LibraryBrowser {
                open: true,
                message: Some(("Living room installed".into(), false)),
                ..Default::default()
            };
            let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
            for frame in 0..24 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(frame as f64 / 30.),
                        ..Default::default()
                    },
                    |ctx| browser.show(ctx, &mut editor, &catalog),
                );
            }
            let actual = ctx
                .memory(|m| m.area_rect(egui::Id::new("furniture_packages")))
                .unwrap();
            assert!(
                screen.expand(1.).contains_rect(actual),
                "selector {actual:?} extends past {screen:?}"
            );
        }
    }
}
