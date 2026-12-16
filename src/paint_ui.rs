use crate::{
    catalog::Catalog,
    editor::{Editor, Selection},
    finishes::{self, Finish, Sheen, Slot, TEXTURES},
    ui::{ACCENT, INK, MUTED, PAPER, serif},
};
use bevy_egui::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, vec2,
};

#[derive(Default)]
pub struct PaintUi {
    pub open: bool,
    pub picked: Option<(Selection, String)>,
    family: String,
    custom: Option<[u8; 3]>,
    samples: finishes::Samples,
    tiles: finishes::Samples,
}
impl PaintUi {
    pub fn tile(&mut self, ctx: &egui::Context, finish: &Finish) -> egui::TextureId {
        let dyed = finish.colour.is_some();
        self.tiles
            .entry((finish.texture.clone(), dyed))
            .or_insert_with(|| {
                let bytes = finishes::map_bytes(&finish.texture, finish.colour_map());
                let image = image::load_from_memory(&bytes)
                    .expect("bundled map")
                    .thumbnail(256, 256)
                    .into_rgb8();
                let size = [image.width() as usize, image.height() as usize];
                ctx.load_texture(
                    format!("floor/{}/{dyed}", finish.texture),
                    egui::ColorImage::from_rgb(size, image.as_raw()),
                    egui::TextureOptions::LINEAR_REPEAT,
                )
            })
            .id()
    }
    pub fn pick(&mut self, which: Selection, key: &str) {
        if !self
            .picked
            .as_ref()
            .is_some_and(|(s, k)| *s == which && k == key)
        {
            self.picked = Some((which, key.into()));
            self.family.clear();
            self.custom = None;
        }
    }
}

pub fn roller(p: &egui::Painter, at: Pos2, col: Color32) {
    let s = Stroke::new(1.7, col);
    p.rect_stroke(
        Rect::from_center_size(at + vec2(-1., -4.), vec2(12., 6.)),
        2,
        s,
        StrokeKind::Middle,
    );
    let points = [(5., -4.), (8., -4.), (8., 1.), (0., 3.), (0., 6.)].map(|(x, y)| at + vec2(x, y));
    p.add(egui::Shape::line(points.to_vec(), s));
    p.rect_filled(
        Rect::from_center_size(at + vec2(0., 7.), vec2(3.5, 6.)),
        1,
        col,
    );
}
pub fn launch(ui: &mut Ui, e: &mut Editor, c: &Catalog) {
    let [target] = e.selected.as_slice() else {
        return;
    };
    if finishes::slots(&e.project, c, *target).is_empty() {
        return;
    }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
    ui.painter().rect_filled(
        r,
        6,
        if resp.hovered() {
            Color32::from_rgb(209, 227, 212)
        } else {
            Color32::from_rgb(229, 238, 225)
        },
    );
    roller(ui.painter(), r.left_center() + vec2(16., 0.), ACCENT);
    ui.painter().text(
        r.left_center() + vec2(33., 0.),
        Align2::LEFT_CENTER,
        "Paint surface",
        FontId::proportional(14.),
        INK,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Paint surface"));
    if resp.clicked() {
        e.paint.open = true;
        ui.ctx().request_repaint();
    }
}
fn commit(e: &mut Editor, target: Selection, slot: &str, value: Option<Finish>) {
    e.edit(|p| p.paint(target, slot, value));
    e.paint.custom = None;
}
fn initial_family(target: Selection, slot: &Slot) -> &'static str {
    let name = slot.name.to_lowercase();
    if matches!(target, Selection::Wall(_)) || slot.key == finishes::CEILING {
        "Paint & plaster"
    } else if slot.key == "handle" || name.contains("metal") || name.contains("iron") {
        "Metal"
    } else if matches!(slot.key.as_str(), "liner" | "paving" | "coping") {
        "Tile"
    } else if slot.key == finishes::FLOOR
        || matches!(target, Selection::Opening(_))
        || ["table", "frame", "wood", "base", "feet", "oak", "walnut"]
            .iter()
            .any(|w| name.contains(w))
    {
        "Wood"
    } else {
        "Textiles"
    }
}
fn sample(ui: &Ui, state: &mut PaintUi, id: &str, dyed: bool) -> egui::TextureId {
    state
        .samples
        .entry((id.into(), dyed))
        .or_insert_with(|| {
            let bytes = finishes::map_bytes(id, if dyed { "dye-sample" } else { "colour-sample" });
            let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
            let (w, h) = image.dimensions();
            ui.ctx().load_texture(
                format!("material/{id}/{dyed}"),
                egui::ColorImage::from_rgb([w as usize, h as usize], image.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        })
        .id()
}
fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn panel(ui: &mut Ui, e: &mut Editor, catalog: &Catalog) -> bool {
    if !e.paint.open {
        return false;
    }
    let Some(&target) = e.selected.first().filter(|_| e.selected.len() == 1) else {
        e.paint.open = false;
        return false;
    };
    let slots = finishes::slots(&e.project, catalog, target);
    if slots.is_empty() {
        e.paint.open = false;
        return false;
    }
    let index = e
        .paint
        .picked
        .as_ref()
        .and_then(|(s, k)| {
            (*s == target)
                .then(|| slots.iter().position(|v| v.key == *k))
                .flatten()
        })
        .unwrap_or(0);
    e.paint.pick(target, &slots[index].key);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Surface studio")
                .font(FontId::new(27., serif()))
                .color(INK),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button("Done").clicked() {
                e.paint.open = false;
            }
        });
    });
    if let Some(obj) = &e.draft {
        ui.label(RichText::new(obj.title()).color(MUTED));
    }
    ui.add_space(6.);
    let mut next = index;
    egui::ComboBox::from_id_salt("surface_part")
        .truncate()
        .width(ui.available_width())
        .selected_text(&slots[index].name)
        .show_ui(ui, |ui| {
            for (i, s) in slots.iter().enumerate() {
                ui.selectable_value(&mut next, i, &s.name);
            }
        });
    let slot = &slots[next];
    e.paint.pick(target, &slot.key);
    let current = match target {
        Selection::Room(i) => e
            .rooms
            .get(i)
            .and_then(|r| e.project.style(r))
            .map(|s| &s.finishes),
        _ => e.project.finishes(target),
    }
    .and_then(|m| m.get(&slot.key))
    .cloned();
    if slot.key == finishes::CEILING {
        ui.label(
            RichText::new("Use Inside room or turn ceilings on in 3D to see this finish.")
                .color(MUTED)
                .size(12.),
        );
    }
    let spec = current.as_ref().and_then(|f| finishes::texture(&f.texture));
    if e.paint.family.is_empty() {
        e.paint.family =
            spec.map_or_else(|| initial_family(target, slot).into(), |s| s.family.clone());
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("surface_options")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let (Some(f), Some(spec)) = (&current, spec) {
                let t = sample(ui, &mut e.paint, &spec.id, f.colour.is_some());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(54., 44.), Sense::hover());
                    ui.painter().image(
                        t,
                        r,
                        Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                        rgb(f.colour.unwrap_or([255; 3])),
                    );
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&spec.name).strong());
                        if ui.small_button("Restore original").clicked() {
                            commit(e, target, &slot.key, None);
                        }
                    });
                });
                ui.add_space(4.);
                ui.label(RichText::new("Colour").strong());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(f.colour.is_none(), "Natural")
                        .on_hover_text("Use the photographed colour")
                        .clicked()
                    {
                        let mut n = f.clone();
                        n.colour = None;
                        commit(e, target, &slot.key, Some(n));
                    }
                    for &(name, hex) in finishes::palette(spec) {
                        let colour = finishes::rgb(hex);
                        let (r, response) = ui.allocate_exact_size(vec2(23., 23.), Sense::click());
                        ui.painter().circle(
                            r.center(),
                            9.,
                            rgb(colour),
                            Stroke::new(1., Color32::from_black_alpha(55)),
                        );
                        if f.colour == Some(colour) {
                            ui.painter()
                                .circle_stroke(r.center(), 11., Stroke::new(1.8, ACCENT));
                        }
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                        });
                        if response.on_hover_text(name).clicked() {
                            let mut n = f.clone();
                            n.colour = Some(colour);
                            commit(e, target, &slot.key, Some(n));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Custom colour");
                    let mut colour = e.paint.custom.unwrap_or_else(|| f.swatch());
                    if ui.color_edit_button_srgb(&mut colour).changed() {
                        e.paint.custom = Some(colour);
                    }
                    if ui
                        .add_enabled(e.paint.custom.is_some(), egui::Button::new("Apply"))
                        .clicked()
                    {
                        let mut n = f.clone();
                        n.colour = Some(colour);
                        commit(e, target, &slot.key, Some(n));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Finish");
                    let mut sheen = f.sheen;
                    egui::ComboBox::from_id_salt("finish_sheen")
                        .selected_text(format!("{sheen:?}"))
                        .show_ui(ui, |ui| {
                            for s in [Sheen::Natural, Sheen::Matte, Sheen::Satin, Sheen::Polished] {
                                ui.selectable_value(&mut sheen, s, format!("{s:?}"));
                            }
                        });
                    if sheen != f.sheen {
                        let mut n = f.clone();
                        n.sheen = sheen;
                        commit(e, target, &slot.key, Some(n));
                    }
                });
                ui.separator();
            }
            ui.label(RichText::new("Texture library").strong());
            egui::ComboBox::from_id_salt("finish_collection")
                .selected_text(&e.paint.family)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for group in [
                        "Textiles",
                        "Leather",
                        "Brick",
                        "Tile",
                        "Wood",
                        "Stone",
                        "Paint & plaster",
                        "Metal",
                    ] {
                        ui.selectable_value(&mut e.paint.family, group.into(), group);
                    }
                });
            ui.add_space(4.);
            let ids = TEXTURES
                .iter()
                .filter(|t| t.family == e.paint.family)
                .collect::<Vec<_>>();
            let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            for row in ids.chunks(2) {
                ui.horizontal(|ui| {
                    for t in row {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 72.), Sense::click());
                        let chosen = current.as_ref().is_some_and(|f| f.texture == t.id);
                        let photo = Rect::from_min_max(
                            r.min + vec2(2., 2.),
                            r.right_bottom() - vec2(2., 21.),
                        );
                        ui.painter().rect_filled(
                            r,
                            4,
                            if chosen {
                                Color32::from_rgb(224, 238, 225)
                            } else {
                                PAPER
                            },
                        );
                        let img = sample(ui, &mut e.paint, &t.id, false);
                        ui.painter().image(
                            img,
                            photo,
                            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
                            Color32::WHITE,
                        );
                        ui.painter().rect_stroke(
                            r,
                            4,
                            Stroke::new(
                                if chosen { 2. } else { 1. },
                                if chosen || resp.hovered() {
                                    ACCENT
                                } else {
                                    Color32::from_gray(211)
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        let text = ui.painter().with_clip_rect(r.shrink(2.));
                        text.text(
                            r.left_bottom() + vec2(6., -11.),
                            Align2::LEFT_CENTER,
                            &t.name,
                            FontId::proportional(12.),
                            INK,
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &t.name)
                        });
                        if resp.on_hover_text(&t.name).clicked() && !chosen {
                            commit(e, target, &slot.key, Some(Finish::natural(&t.id)));
                        }
                    }
                });
            }
        });
    true
}
