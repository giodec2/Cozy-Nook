use crate::{
    editor::{BuildPage, Editor, Tool},
    model::NewLevel,
    ui::{ACCENT, BORDER, ERROR, INK, MUTED, TINT, WHITE, serif},
};
use bevy_egui::egui::{self, FontId, RichText, Ui, vec2};

pub struct FloorDialog {
    name: String,
    height: f64,
    adding: Option<NewLevel>,
    confirm_delete: bool,
    error: Option<String>,
}

impl FloorDialog {
    pub fn start(editor: &mut Editor, add: bool) {
        if !editor.apply_draft() || !editor.commit_name() {
            return;
        }
        editor.cancel_gesture();
        let p = &editor.project;
        editor.floor_dialog = Some(Self {
            name: if add {
                format!("Floor {}", p.level_count())
            } else {
                p.level_label(p.active)
            },
            height: p.wall_height(),
            adding: add.then_some(NewLevel::Shell),
            confirm_delete: false,
            error: None,
        });
    }
}

pub fn selector(ui: &mut Ui, editor: &mut Editor) {
    let count = editor.project.level_count();
    let active = editor.project.active;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let label = editor.project.level_label(active);
        egui::ComboBox::from_id_salt("select_level")
            .selected_text(RichText::new(label).color(INK).size(15.).strong())
            .width(ui.available_width() - 42.)
            .height(350.)
            .truncate()
            .show_ui(ui, |ui| {
                ui.set_min_width(187.);
                for i in (0..count).rev() {
                    let level = editor.project.level_label(i);
                    let height = editor.project.elevation(i);
                    if ui
                        .selectable_label(active == i, format!("{level}   ·   {height:.2} m"))
                        .clicked()
                    {
                        editor.switch_level(i);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Floor settings…").clicked() {
                    FloorDialog::start(editor, false);
                    ui.close();
                }
                if ui.button("+  Add floor…").clicked() {
                    FloorDialog::start(editor, true);
                    ui.close();
                }
            });
        if ui
            .add_sized(
                [34., 32.],
                egui::Button::new(RichText::new("+").size(21.).color(ACCENT)).fill(TINT),
            )
            .on_hover_text("Add a floor above the building")
            .clicked()
        {
            FloorDialog::start(editor, true);
        }
    });
    if active > 0 && !editor.full_3d {
        ui.checkbox(&mut editor.show_below, "Show floor below")
            .on_hover_text("Use the lower walls as a tracing guide");
    }
}

impl FloorDialog {
    fn apply(&self, project: &mut crate::model::Project) -> Result<(), String> {
        if let Some(kind) = self.adding {
            project.add_level(kind)?;
        } else if (project.wall_height() - self.height).abs() > 1e-8 {
            if project
                .openings
                .iter()
                .any(|o| o.sill + o.height > self.height)
            {
                return Err("The new height would cut through a door or window.".into());
            }
            project.new_wall_height = Some(self.height);
            for wall in &mut project.walls {
                wall.height = self.height;
            }
        }
        project.level_name = self.name.trim().to_owned();
        Ok(())
    }

    fn source_cards(ui: &mut Ui, kind: &mut NewLevel) {
        for (value, label, detail) in [
            (
                NewLevel::Shell,
                "Copy walls & openings",
                "Start from the current layout without furnishings.",
            ),
            (
                NewLevel::Duplicate,
                "Duplicate floor",
                "Copy the interior, excluding stairs and landscaping.",
            ),
            (
                NewLevel::Empty,
                "Empty floor",
                "Trace over the floor below or start fresh.",
            ),
        ] {
            let frame = egui::Frame::new()
                .inner_margin(10)
                .corner_radius(8)
                .fill(if *kind == value { TINT } else { WHITE })
                .stroke(egui::Stroke::new(1., BORDER));
            let r = frame.show(ui, |ui| {
                ui.set_width(356.);
                ui.radio_value(kind, value, RichText::new(label).strong());
                ui.label(RichText::new(detail).color(MUTED).size(12.));
            });
            if r.response.interact(egui::Sense::click()).clicked() {
                *kind = value;
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui, editor: &mut Editor) -> bool {
        ui.set_width(380.);
        let add = self.adding.is_some();
        let title = if add { "Add a floor" } else { "Floor settings" };
        ui.label(RichText::new(title).font(FontId::new(30., serif())));
        ui.add_space(8.);
        if self.confirm_delete {
            ui.label(
                "Remove this floor, its rooms, objects and saved views? You can undo the change.",
            );
            if editor.project.active + 1 == editor.project.level_count() {
                ui.label("Stairs leading to this floor will also be removed.");
            }
            return ui
                .horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_delete = false;
                    }
                    ui.button(RichText::new("Remove floor").color(ERROR))
                        .clicked()
                        && editor.edit(|p| p.remove_level())
                })
                .inner;
        }
        ui.label("Floor name");
        let text = ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .char_limit(36)
                .desired_width(f32::INFINITY),
        );
        let p = &editor.project;
        if let Some(kind) = self.adding.as_mut() {
            ui.add_space(10.);
            ui.label(format!(
                "Above {}   ·   +{:.2} m",
                p.level_label(p.level_count() - 1),
                p.elevation(p.level_count())
            ));
            if p.active + 1 != p.level_count() {
                ui.label(
                    RichText::new(format!("Copy from {}", p.level_label(p.active))).color(MUTED),
                );
            }
            ui.add_space(6.);
            Self::source_cards(ui, kind);
        } else {
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.label("Wall height");
                ui.add(
                    egui::DragValue::new(&mut self.height)
                        .range(0.5..=30.)
                        .speed(0.01)
                        .fixed_decimals(2)
                        .suffix(" m"),
                );
            });
            ui.label(RichText::new("This adjusts all walls here. Upper floors and connecting stairs follow automatically.").color(MUTED));
            if p.active > 0
                && ui
                    .button(RichText::new("Remove this floor…").color(ERROR))
                    .clicked()
            {
                self.confirm_delete = true;
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(ERROR, error);
        }
        ui.add_space(12.);
        let valid = !self.name.trim().is_empty();
        let (cancel, apply) = ui
            .horizontal(|ui| {
                let cancel = ui.button("Cancel").clicked();
                let label = if add { "Add floor" } else { "Apply" };
                let apply = ui
                    .add_enabled(
                        valid,
                        egui::Button::new(RichText::new(label).color(WHITE))
                            .fill(ACCENT)
                            .min_size(vec2(126., 34.)),
                    )
                    .clicked();
                (cancel, apply)
            })
            .inner;
        if cancel {
            return true;
        }
        if !(apply || valid && text.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            return false;
        }
        if !add
            && self.name.trim() == p.level_label(p.active)
            && (p.wall_height() - self.height).abs() < 1e-8
        {
            return true;
        }
        if !editor.edit(|p| self.apply(p)) {
            self.error = editor.status.as_ref().map(|(s, _, _)| s.clone());
            return false;
        }
        if add {
            editor.full_3d = false;
            editor.fit_plan = true;
            editor.shelf = crate::editor::Shelf::Build;
            editor.build_query.clear();
            editor.build_page = Some(BuildPage::Stairs);
            editor.notify(
                "Upper floor added. Place stairs on the floor below to connect them.",
                false,
            );
        }
        true
    }
}

pub fn dialog(ctx: &egui::Context, editor: &mut Editor) {
    let Some(mut form) = editor.floor_dialog.take() else {
        return;
    };
    let response =
        egui::Modal::new(egui::Id::new("floor_options")).show(ctx, |ui| form.controls(ui, editor));
    if !response.inner && !response.should_close() {
        editor.floor_dialog = Some(form);
    }
}

pub fn stair_settings(ui: &mut Ui, item: &mut crate::model::Furniture) -> bool {
    use crate::building::{Rails, StairSettings};
    let mut settings = item.stairs.unwrap_or_default();
    let mut automatic = settings.steps.is_none();
    let mut n = item.step_count() as u8;
    ui.label(RichText::new(format!("{:.2} m to the next floor", item.height)).color(MUTED));
    ui.horizontal(|ui| {
        ui.label("Steps");
        ui.add_enabled(!automatic, egui::DragValue::new(&mut n).range(2..=96));
        ui.checkbox(&mut automatic, "Auto");
    });
    let count = if automatic {
        (item.height / 0.18).ceil().clamp(2., 96.)
    } else {
        f64::from(n)
    };
    ui.label(
        RichText::new(format!(
            "Rise {:.1} cm   ·   Tread {:.1} cm",
            item.height * 100. / count,
            item.depth * 100. / count
        ))
        .size(12.)
        .color(MUTED),
    );
    settings.steps = (!automatic).then_some(n);
    ui.label("Handrails");
    ui.horizontal_wrapped(|ui| {
        for (side, name) in [
            (Rails::None, "None"),
            (Rails::Left, "Left"),
            (Rails::Right, "Right"),
            (Rails::Both, "Both"),
        ] {
            ui.selectable_value(&mut settings.rails, side, name);
        }
    });
    let changed = settings != item.stairs.unwrap_or_default();
    if changed {
        item.stairs = (settings != StairSettings::default()).then_some(settings);
    }
    ui.label(
        RichText::new("The opening above follows this flight.")
            .color(MUTED)
            .size(12.5),
    );
    changed && ui.input(|i| !i.pointer.primary_down())
}

pub fn structure_tools(ui: &mut Ui, editor: &mut Editor) {
    let up = editor.project.active + 1 < editor.project.level_count();
    let down = editor.project.active > 0;
    ui.add_space(6.);
    if !up && ui.button("+ Add the floor above…").clicked() {
        FloorDialog::start(editor, true);
    }
    if down
        && ui
            .button("Place stairs from below")
            .on_hover_text("Switch to the floor below to position the stairs")
            .clicked()
    {
        let below = editor.project.active - 1;
        editor.switch_level(below);
        if editor.project.active == below {
            editor.full_3d = false;
            editor.place(crate::building::STAIRS.into());
        }
    }
    if up
        && ui
            .button("Straight stairs to floor above")
            .on_hover_text(
                "Place on the lower floor. R rotates the flight. The opening above follows it.",
            )
            .clicked()
    {
        editor.place(crate::building::STAIRS.into());
    }
    if down
        && ui
            .button("Floor opening")
            .on_hover_text("Cut an opening through this floor and the ceiling below")
            .clicked()
    {
        editor.full_3d = false;
        editor.place(crate::building::VOID.into());
    }
    ui.label(
        RichText::new(if up {
            "Stairs cut their own opening above. Press R to rotate."
        } else if down {
            "Place stairs on the floor below. Use a floor opening for a separate void."
        } else {
            "Add a floor first, then place stairs on the lower floor. The opening follows the stairs."
        })
        .size(12.)
        .color(MUTED),
    );
}

pub fn view_mode(editor: &mut Editor, three_d: bool, house: bool) {
    if !editor.apply_draft() || !editor.commit_name() {
        return;
    }
    editor.cancel_gesture();
    editor.set_tool(Tool::Select);
    if editor.whole_house != house {
        editor.fit_scene = true;
    }
    editor.full_3d = three_d;
    editor.whole_house = house;
    if house {
        editor.select(None);
        editor.paint.open = false;
    }
}

pub fn roof_panel(ui: &mut Ui, editor: &mut Editor) {
    ui.horizontal(|ui| {
        if ui.button("‹ Back").clicked() {
            editor.build_page = None;
        }
        ui.label(RichText::new("Roof").font(FontId::new(26., serif())));
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("roof_controls")
        .show(ui, |ui| roof_controls(ui, editor));
}

fn roof_controls(ui: &mut Ui, editor: &mut Editor) {
    use crate::{
        finishes::{Finish, Sheen},
        roof::{Kind, Roof},
    };
    ui.label(RichText::new("The roof follows enclosed rooms. View the whole house to see it, or switch to 3D to work inside.").color(MUTED));
    let Some(mut roof) = editor.project.roof.clone() else {
        let ready = editor.project.levels().any(|l| !l.faces().is_empty());
        if ui
            .add_enabled(ready, egui::Button::new("Generate roof").fill(TINT))
            .clicked()
        {
            editor.edit(|p| {
                p.roof = Some(Roof::default());
                Ok(())
            });
            view_mode(editor, true, true);
        }
        if !ready {
            ui.label("Draw a closed room first.");
        }
        return;
    };
    if !editor.whole_house && ui.button("Preview on house").clicked() {
        view_mode(editor, true, true);
    }
    ui.add_space(8.);
    ui.label(RichText::new("Shape").strong());
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in [
            (Kind::Gable, "Gable"),
            (Kind::Hip, "Hip"),
            (Kind::Shed, "Shed"),
            (Kind::Flat, "Flat"),
        ] {
            if ui.selectable_label(roof.kind == kind, name).clicked() {
                editor.edit(|p| {
                    p.roof.as_mut().unwrap().kind = kind;
                    Ok(())
                });
            }
        }
    });
    if roof.kind != Kind::Flat {
        ui.label("Pitch");
        let r = ui.add(egui::Slider::new(&mut roof.pitch, 2.0..=60.).suffix("°"));
        editor.edit_slider(&r, |p| p.roof.as_mut().unwrap().pitch = roof.pitch);
    }
    ui.label("Overhang");
    let r = ui.add(
        egui::Slider::new(&mut roof.overhang, 0.0..=1.5)
            .suffix(" m")
            .fixed_decimals(2),
    );
    editor.edit_slider(&r, |p| p.roof.as_mut().unwrap().overhang = roof.overhang);
    if matches!(roof.kind, Kind::Shed | Kind::Gable)
        && ui.checkbox(&mut roof.turn, "Rotate 90°").changed()
    {
        editor.edit(|p| {
            p.roof.as_mut().unwrap().turn = roof.turn;
            Ok(())
        });
    }
    ui.separator();
    ui.label(RichText::new("Roof finish").strong());
    for (name, texture, rgb) in [
        ("Graphite", "metal_plate_02", [61, 78, 79]),
        ("Clay tile", "terracotta_floor_tiles", [172, 84, 55]),
        ("Warm stone", "red_sandstone_tiles", [152, 131, 110]),
        ("Pine green", "metal_plate", [44, 89, 82]),
        ("Concrete", "brushed_concrete", [168, 170, 165]),
    ] {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
            ui.painter()
                .rect_filled(r, 5, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            if ui
                .selectable_label(roof.finish.texture == texture, name)
                .clicked()
            {
                editor.edit(|p| {
                    p.roof.as_mut().unwrap().finish = Finish {
                        texture: texture.into(),
                        colour: Some(rgb),
                        sheen: if texture.starts_with("metal") {
                            Sheen::Satin
                        } else {
                            Sheen::Matte
                        },
                    };
                    Ok(())
                });
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label("Custom tint");
        let mut color = roof.finish.swatch();
        let response = ui.color_edit_button_srgb(&mut color);
        editor.edit_slider(&response, |p| {
            p.roof.as_mut().unwrap().finish.colour = Some(color)
        });
    });
    ui.separator();
    if ui
        .button(RichText::new("Remove roof").color(ERROR))
        .clicked()
    {
        editor.edit(|p| {
            p.roof = None;
            Ok(())
        });
    }
}
