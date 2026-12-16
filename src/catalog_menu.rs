use std::collections::BTreeMap;

use bevy_egui::egui::{
    self, Align, Button, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use crate::{
    catalog::{Catalog, CatalogItem},
    editor::{BuildPage, Editor, Shelf},
    library_browser::LibraryBrowser,
    packages::PACKS,
    taxonomy::{FAMILIES, ROOMS, build_section, family},
    ui::{ACCENT, INK, MUTED, furniture_card, item_preview, opening_tool, serif},
};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Group {
    Room(String),
    Family(String),
}
impl Group {
    fn title(&self) -> &str {
        match self {
            Self::Room(s) | Self::Family(s) => s,
        }
    }
    fn contains(&self, item: &CatalogItem) -> bool {
        match self {
            Self::Room(room) => &item.room == room,
            Self::Family(name) => family(&item.category) == name,
        }
    }
}

#[derive(Default, Debug, Hash, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Rooms,
    Types,
    Group(Group),
    Pieces(Group, String),
}

impl Page {
    fn title(&self) -> Option<&str> {
        match self {
            Self::Group(g) => Some(g.title()),
            Self::Pieces(_, cat) => Some(cat),
            _ => None,
        }
    }
    fn contains(&self, item: &CatalogItem) -> bool {
        match self {
            Self::Group(g) => g.contains(item),
            Self::Pieces(g, cat) => g.contains(item) && &item.category == cat,
            _ => true,
        }
    }
    fn back(&self) -> Self {
        match self {
            Self::Pieces(g, _) => Self::Group(g.clone()),
            Self::Group(Group::Family(_)) => Self::Types,
            _ => Self::Rooms,
        }
    }
}

#[derive(Default)]
pub(crate) struct Browse {
    pub page: Page,
    pub query: String,
    pub package: Option<usize>,
}

impl Browse {
    fn pieces<'a>(&self, catalog: &'a Catalog) -> Vec<&'a CatalogItem> {
        let query = self.query.trim().to_lowercase();
        catalog
            .items
            .iter()
            .filter(|i| {
                build_section(&i.room).is_none()
                    && self.package.is_none_or(|p| PACKS[p].ids.contains(&i.id))
                    && self.page.contains(i)
                    && matches_query(i, &query)
            })
            .collect()
    }
}

fn matches_query(i: &CatalogItem, query: &str) -> bool {
    query.is_empty()
        || [i.name.as_str(), &i.category, &i.room]
            .iter()
            .any(|text| text.to_lowercase().contains(query))
        || (build_section(&i.room).is_none() && family(&i.category).to_lowercase().contains(query))
}

pub fn panel(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog, libraries: &mut LibraryBrowser) {
    let size = vec2(ui.available_width(), (ui.available_height() - 44.).max(60.));
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        if editor.shelf == Shelf::Build {
            build(ui, editor, catalog);
        } else {
            furnish(ui, editor, catalog);
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        if ui
            .button(if libraries.installing() {
                "Installing…"
            } else {
                "Add packages…"
            })
            .clicked()
        {
            libraries.open = true;
        }
        if ui
            .add_enabled(
                !editor.import_busy(),
                Button::new(if editor.import_busy() {
                    "Importing…"
                } else {
                    "Import…"
                }),
            )
            .on_hover_text("Import a GLB model or a Sweet Home 3D library")
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Models and libraries", &["glb", "sh3f"])
                .pick_file()
        {
            editor.browse = Default::default();
            editor.start_import(ui.ctx(), Some(path));
        }
    });
}

fn heading(ui: &mut Ui, title: &str) -> bool {
    ui.horizontal(|ui| {
        let back = ui.button("‹ Back").clicked();
        ui.label(
            RichText::new(title)
                .font(FontId::new(22., serif()))
                .color(INK),
        );
        back
    })
    .inner
}

fn search(ui: &mut Ui, query: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cleared = !query.is_empty() && ui.small_button("Clear").clicked();
            if cleared {
                query.clear();
            }
            let edit = egui::TextEdit::singleline(query)
                .id(ui.make_persistent_id("catalogue_search"))
                .hint_text(hint);
            ui.add_sized([ui.available_width(), ui.spacing().interact_size.y], edit)
                .changed()
                || cleared
        })
        .inner
    })
    .inner
}

fn build(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    let section = match editor.build_page {
        Some(BuildPage::Library(section)) => section,
        Some(BuildPage::Stairs) => "Structure",
        _ => return,
    };
    if heading(ui, section) {
        editor.build_page = None;
        editor.build_query.clear();
        editor.set_tool(crate::editor::Tool::Select);
        ui.ctx().request_repaint();
        return;
    }
    opening_tool(ui, editor, section);
    let all = catalog.items.iter().filter(|i| {
        i.room == section
            && !matches!(
                i.id.as_str(),
                crate::building::STAIRS | crate::building::VOID
            )
    });
    let count = all.clone().count();
    if section == "Structure" {
        let tools = Some(BuildPage::Stairs);
        if count > 0 {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut editor.build_page, tools, "Connect floors");
                ui.selectable_value(
                    &mut editor.build_page,
                    Some(BuildPage::Library(section)),
                    format!("Library ({count})"),
                );
            });
        }
        if editor.build_page == tools || count == 0 {
            crate::levels_ui::structure_tools(ui, editor);
            return;
        }
    } else if count == 0 {
        ui.label(RichText::new("Add a library to browse more models.").color(MUTED));
        return;
    }
    let changed = search(ui, &mut editor.build_query, "Search models…");
    let query = editor.build_query.trim().to_lowercase();
    let matches = all.filter(|i| matches_query(i, &query)).collect::<Vec<_>>();
    ui.label(RichText::new("Library models").strong())
        .on_hover_text(if matches!(section, "Doors" | "Windows") {
            "Drop a model on a wall to cut a matching opening."
        } else {
            "Place a structural model in the plan."
        });
    show_items(
        ui,
        editor,
        matches,
        egui::Id::new(("build_models", section)),
        changed,
    );
}

fn furnish(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    if let Some(n) = editor.browse.package {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&PACKS[n].name).color(ACCENT));
            if ui.small_button("Show all").clicked() {
                editor.browse = Browse::default();
            }
        });
    }
    let mut go_to = None;
    if let Some(title) = editor.browse.page.title() {
        if heading(ui, title) {
            go_to = Some(editor.browse.page.back());
        }
    } else {
        ui.horizontal(|ui| {
            for (p, label) in [(Page::Rooms, "Rooms"), (Page::Types, "Categories")] {
                if ui
                    .selectable_label(editor.browse.page == p, label)
                    .clicked()
                    && p != editor.browse.page
                {
                    go_to = Some(p);
                }
            }
        });
    }
    contents(ui, editor, catalog);
    if let Some(page) = go_to {
        editor.browse.page = page;
        editor.browse.query.clear();
        ui.ctx().request_repaint();
    }
}

fn contents(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    let hint = if editor.browse.page.title().is_some() {
        "Search this category…"
    } else {
        "Search furniture…"
    };
    let changed = search(ui, &mut editor.browse.query, hint);
    let id = egui::Id::new((
        "furnish_page",
        &editor.browse.page,
        editor.browse.package,
        !editor.browse.query.is_empty(),
    ));
    let items = editor.browse.pieces(catalog);
    let single_type = matches!(editor.browse.page, Page::Group(_))
        && items
            .first()
            .is_some_and(|first| items.iter().all(|i| i.category == first.category));
    if single_type
        || !editor.browse.query.trim().is_empty()
        || matches!(editor.browse.page, Page::Pieces(..))
    {
        if items.is_empty() && editor.browse.page.title().is_none() {
            let query = editor.browse.query.trim().to_lowercase();
            for section in crate::taxonomy::BUILD {
                if catalog.items.iter().any(|i| {
                    i.room == section
                        && matches_query(i, &query)
                        && editor
                            .browse
                            .package
                            .is_none_or(|p| PACKS[p].ids.contains(&i.id))
                }) && ui.link(format!("View in Build › {section}")).clicked()
                {
                    editor.build_page = Some(
                        if section == "Structure"
                            && [crate::building::STAIRS, crate::building::VOID]
                                .iter()
                                .any(|id| {
                                    catalog
                                        .get(id)
                                        .is_some_and(|item| matches_query(item, &query))
                                })
                        {
                            BuildPage::Stairs
                        } else {
                            BuildPage::Library(section)
                        },
                    );
                    editor.build_query.clone_from(&editor.browse.query);
                    editor.shelf = Shelf::Build;
                    return;
                }
            }
        }
        show_items(ui, editor, items, id, changed);
        return;
    }

    let mut groups = BTreeMap::new();
    for item in items {
        let name = match editor.browse.page {
            Page::Rooms => item.room.as_str(),
            Page::Types => family(&item.category),
            _ => item.category.as_str(),
        };
        let (cover, count) = groups.entry(name).or_insert((item, 0usize));
        if cover.preview.is_none() && item.preview.is_some() {
            *cover = item;
        }
        *count += 1;
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    let atlas = match editor.browse.page {
        Page::Rooms => Some((
            &ROOMS,
            "ui/rooms",
            include_bytes!("../assets/catalog/rooms.jpg").as_slice(),
        )),
        Page::Types => Some((
            &FAMILIES,
            "ui/categories",
            include_bytes!("../assets/catalog/categories.jpg").as_slice(),
        )),
        _ => None,
    };
    if let Some((labels, ..)) = atlas {
        groups.sort_by_key(|(name, _)| {
            labels
                .iter()
                .position(|r| r == name)
                .unwrap_or(labels.len())
        });
    }
    let mut next = None;
    let width = card_width(ui);
    let height = width * 0.61 + 40.;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show_rows(ui, height, groups.len().div_ceil(2), |ui, rows| {
            for row in rows {
                ui.horizontal(|ui| {
                    for &(name, (sample, count)) in groups.iter().skip(row * 2).take(2) {
                        let illustration = if let Some((labels, key, bytes)) = atlas {
                            labels
                                .iter()
                                .position(|r| *r == name)
                                .and_then(|cell| atlas_image(ui, editor, key, bytes, cell))
                        } else {
                            item_preview(ui, editor, sample)
                                .map(|t| (t, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.))))
                        };
                        if category_card(
                            ui,
                            width,
                            height,
                            name,
                            count,
                            illustration,
                            atlas.is_some(),
                        ) {
                            next = Some(match &editor.browse.page {
                                Page::Rooms => Page::Group(Group::Room(name.into())),
                                Page::Types => Page::Group(Group::Family(name.into())),
                                Page::Group(group) => Page::Pieces(group.clone(), name.into()),
                                _ => unreachable!(),
                            });
                        }
                    }
                });
            }
        });
    if let Some(page) = next {
        editor.browse.page = page;
        ui.ctx().request_repaint();
    }
}

fn card_width(ui: &Ui) -> f32 {
    // Reserve room for the scrollbar on configurations with solid scrollbars.
    ((ui.available_width() - ui.spacing().item_spacing.x - ui.spacing().scroll.allocated_width())
        / 2.)
        .floor()
}

fn show_items(
    ui: &mut Ui,
    editor: &mut Editor,
    mut items: Vec<&CatalogItem>,
    id: egui::Id,
    reset: bool,
) {
    if items.is_empty() {
        ui.label(RichText::new("No matching pieces.").color(MUTED));
        return;
    }
    items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let width = card_width(ui);
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false]);
    if reset {
        scroll = scroll.vertical_scroll_offset(0.);
    }
    let row_height = 152.;
    scroll.show_rows(ui, row_height, items.len().div_ceil(2), |ui, rows| {
        for row in rows {
            ui.horizontal(|ui| {
                for item in items.iter().skip(row * 2).take(2) {
                    furniture_card(ui, editor, item, width, row_height);
                }
            });
        }
    });
}

fn atlas_image(
    ui: &Ui,
    editor: &mut Editor,
    key: &str,
    bytes: &[u8],
    cell: usize,
) -> Option<(egui::TextureHandle, Rect)> {
    let atlas = editor
        .previews
        .entry(key.into())
        .or_insert_with(|| {
            let image = image::load_from_memory(bytes).ok()?.into_rgb8();
            let pixels = egui::ColorImage::from_rgb(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            );
            Some(
                ui.ctx()
                    .load_texture(key, pixels, egui::TextureOptions::LINEAR),
            )
        })
        .as_ref()?;
    let (col, row) = ((cell % 3) as f32, (cell / 3) as f32);
    let inset = vec2(0.5, 0.5) / atlas.size_vec2();
    Some((
        atlas.clone(),
        Rect::from_min_max(
            pos2(col / 3., row / 4.) + inset,
            pos2((col + 1.) / 3., (row + 1.) / 4.) - inset,
        ),
    ))
}

fn category_card(
    ui: &mut Ui,
    width: f32,
    height: f32,
    name: &str,
    count: usize,
    illustration: Option<(egui::TextureHandle, Rect)>,
    cover: bool,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let accent = response.hovered() || response.has_focus();
    let p = ui.painter();
    p.rect_filled(rect, 7, Color32::WHITE);
    let mut image_rect = rect.shrink(1.);
    image_rect.max.y = rect.bottom() - 39.;
    if let Some((t, mut uv)) = illustration {
        let size = uv.size() * t.size_vec2();
        if cover {
            let scale = (image_rect.width() / size.x).max(image_rect.height() / size.y);
            uv = Rect::from_center_size(uv.center(), image_rect.size() / (scale * t.size_vec2()));
        } else {
            let scale = (image_rect.width() / size.x).min(image_rect.height() / size.y);
            image_rect = Rect::from_center_size(image_rect.center(), size * scale);
        }
        egui::Image::from_texture(&t)
            .uv(uv)
            .corner_radius(CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            })
            .paint_at(ui, image_rect);
    }
    p.rect_stroke(
        rect,
        7,
        Stroke::new(
            1.,
            if accent {
                ACCENT
            } else {
                Color32::from_rgb(219, 223, 215)
            },
        ),
        StrokeKind::Inside,
    );
    let mut job =
        egui::text::LayoutJob::simple(name.into(), FontId::proportional(13.), INK, width - 15.);
    job.wrap.max_rows = 2;
    let label = p.layout_job(job);
    p.galley(
        rect.left_bottom() + vec2(8., -20. - label.size().y * 0.5),
        label,
        INK,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{name} · {count} {}",
            if count == 1 { "piece" } else { "pieces" }
        ))
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, fs};

    #[test]
    fn installed_library_routes_remain_consistent_across_browse_search_and_back() {
        let temp = tempfile::tempdir().unwrap();
        let pack = &PACKS[0];
        let folder = temp.path().join(&pack.key);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("all.installed"), b"1").unwrap();
        fs::File::create(folder.join("source.sh3f")).unwrap();
        let mut catalog = Catalog::default();
        for lib in crate::packages::restore(temp.path()) {
            catalog.install(lib);
        }

        let browse = Browse::default();
        let furniture: HashSet<_> = browse
            .pieces(&catalog)
            .into_iter()
            .map(|i| i.id.as_str())
            .collect();
        for pack in PACKS.iter() {
            for item in &pack.items {
                assert!(ROOMS.contains(&item.room.as_str()) || build_section(&item.room).is_some());
                assert!(
                    item.category.chars().any(char::is_alphabetic)
                        && !matches!(item.category.as_str(), "Adjustable" | "SCPTS"),
                    "{}",
                    item.name
                );
                if let Some(installed) = catalog.get(&item.id) {
                    assert_eq!(
                        (&installed.room, &installed.category),
                        (&item.room, &item.category)
                    );
                    assert_eq!(
                        furniture.contains(item.id.as_str()),
                        build_section(&item.room).is_none()
                    );
                }
            }
        }
        let windows: Vec<_> = catalog
            .items
            .iter()
            .filter(|i| i.room == "Windows")
            .collect();
        assert_eq!(windows.len(), 14);
        assert!(
            windows
                .iter()
                .all(|w| w.name.to_lowercase().contains("window"))
        );
        assert!(windows.iter().any(|w| w.name == "Quadruple French window"));
        let mut browse = Browse {
            query: "quadruple".into(),
            ..Default::default()
        };
        assert!(browse.pieces(&catalog).is_empty());
        browse.query.clear();
        let room = Group::Room("Living room".into());
        let category = Group::Family("Seating".into());
        for group in [room.clone(), category.clone()] {
            browse.page = Page::Pieces(group.clone(), "Armchairs".into());
            let items = browse.pieces(&catalog);
            assert!(items.iter().any(|i| i.id == "scopia:69"));
            assert!(
                items
                    .iter()
                    .all(|i| i.category == "Armchairs" && group.contains(i))
            );
            assert_eq!(browse.page.back(), Page::Group(group));
        }
        assert_eq!(Page::Group(room).back(), Page::Rooms);
        assert_eq!(Page::Group(category).back(), Page::Types);
        browse.package = Some(0);
        assert!(
            browse
                .pieces(&catalog)
                .iter()
                .all(|i| pack.ids.contains(&i.id))
        );
    }
}
