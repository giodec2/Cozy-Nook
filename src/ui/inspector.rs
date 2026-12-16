//! Selection properties, saved views and environment controls.
use super::{BORDER, ERROR, MUTED, SAND, caption, metres, serif, viewport_widget};
use crate::{
    catalog::Catalog,
    editor::{Editor, Object, Tool},
    lighting::{self, CeilingMode, GroundStyle},
    scene::SceneViewport,
};
use bevy_egui::egui::{
    self, Align, Button, Color32, FontId, Frame, Key, Layout, RichText, Sense, Stroke, Ui, vec2,
};

pub(super) fn right_panel(
    ui: &mut Ui,
    editor: &mut Editor,
    viewport: &mut SceneViewport,
    catalog: &Catalog,
) {
    if crate::paint_ui::panel(ui, editor, catalog) {
        return;
    }
    if !editor.full_3d {
        ui.horizontal(|ui| {
            caption(ui, "LIVE PREVIEW");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if editor.preview { "Hide" } else { "Show" };
                if ui.small_button(label).clicked() {
                    editor.preview = !editor.preview;
                }
            });
        });
        if editor.preview {
            let frame = Frame::new()
                .fill(SAND)
                .corner_radius(10)
                .stroke(Stroke::new(1.0, BORDER));
            let height = (ui.available_height() * 0.21).clamp(92., 154.);
            let preview = frame
                .show(ui, |ui| viewport_widget(ui, viewport, height, false))
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open 3D view");
            if ui.button("Open 3D view  ↗").clicked() || preview.clicked() {
                crate::levels_ui::view_mode(editor, true, false);
            }
        }
        ui.add_space(9.0);
        ui.separator();
    }
    let selected = !editor.selected.is_empty();
    egui::ScrollArea::vertical()
        .id_salt((
            "inspector",
            editor.full_3d,
            editor.selected.first().copied(),
        ))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if editor.selected.len() > 1 {
                ui.label(
                    RichText::new(format!("{} selected", editor.selected.len()))
                        .font(FontId::new(28., serif())),
                );
                ui.label("Drag the group or use arrow keys to move it.");
                selection_actions(ui, editor);
            } else if editor.draft.is_some() {
                crate::paint_ui::launch(ui, editor, catalog);
                object_inspector(ui, editor, catalog);
            }
            if editor.full_3d {
                if selected {
                    ui.separator();
                }
                camera_panel(ui, editor, viewport);
                ui.separator();
                egui::CollapsingHeader::new(RichText::new("Sky & lighting").strong())
                    .id_salt(("lighting", selected))
                    .default_open(!selected)
                    .show(ui, |ui| {
                        sky_panel(ui, editor);
                    });
                egui::CollapsingHeader::new(RichText::new("Ground & architecture").strong())
                    .id_salt(("architecture", selected))
                    .default_open(!selected)
                    .show(ui, |ui| {
                        architecture_panel(ui, editor, viewport);
                    });
            }
            if !selected {
                if matches!(editor.tool, Tool::Room | Tool::Wall) {
                    tool_inspector(ui, editor);
                    ui.separator();
                }
                if !editor.full_3d {
                    overview(ui, editor);
                }
            }
        });
}

fn sky_panel(ui: &mut Ui, editor: &mut Editor) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (label, hour) in lighting::TIME_PRESETS {
            let active = (editor.project.environment.time_of_day - hour).abs() < 0.45;
            if ui
                .add(Button::selectable(active, RichText::new(label).size(12.0)))
                .clicked()
            {
                editor.edit(|p| {
                    p.environment.time_of_day = hour;
                    Ok(())
                });
            }
        }
    });
    let mut tod = editor.project.environment.time_of_day;
    let tod_label = lighting::format_time(tod);
    let tod_resp = ui.add(
        egui::Slider::new(&mut tod, 0.0..=24.0)
            .text("Time")
            .custom_formatter(|v, _| lighting::format_time(v as f32)),
    );
    editor.edit_slider(&tod_resp, |p| p.environment.time_of_day = tod);
    let mut az = editor.project.environment.sun_azimuth;
    let az_resp = ui.add(
        egui::Slider::new(&mut az, -180.0..=180.0)
            .text("Sun")
            .suffix("°"),
    );
    editor.edit_slider(&az_resp, |p| p.environment.sun_azimuth = az);
    let mut lights_on = editor.project.environment.lights_on;
    if ui
        .checkbox(&mut lights_on, format!("Interior lights ({tod_label})"))
        .on_hover_text("Toggle all practical lamp fixtures in 3D and Cycles renders")
        .changed()
    {
        editor.edit(|p| {
            p.environment.lights_on = lights_on;
            Ok(())
        });
    }

    ui.add_space(5.0);
}

fn architecture_panel(ui: &mut Ui, editor: &mut Editor, viewport: &mut SceneViewport) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ground").size(12.5).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("ground_style")
                .selected_text(editor.project.environment.ground.label())
                .width(117.0)
                .show_ui(ui, |ui| {
                    for style in GroundStyle::ALL {
                        if ui
                            .selectable_label(
                                editor.project.environment.ground == style,
                                style.label(),
                            )
                            .clicked()
                        {
                            editor.edit(|p| {
                                p.environment.ground = style;
                                Ok(())
                            });
                        }
                    }
                });
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Ceilings").size(12.5).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for mode in CeilingMode::ALL.into_iter().rev() {
                let selected = editor.project.environment.ceilings && viewport.ceiling_mode == mode
                    || (!editor.project.environment.ceilings && mode == CeilingMode::Hide);
                if ui
                    .add(Button::selectable(
                        selected,
                        RichText::new(mode.label()).size(12.0),
                    ))
                    .on_hover_text(match mode {
                        CeilingMode::Auto => {
                            "Automatically show ceilings at eye-level and hide from above"
                        }
                        CeilingMode::Show => "Always show room ceilings",
                        CeilingMode::Hide => "Hide ceilings for an open dollhouse view",
                    })
                    .clicked()
                {
                    viewport.ceiling_mode = if mode == CeilingMode::Hide {
                        CeilingMode::Auto
                    } else {
                        mode
                    };
                    let enable = mode != CeilingMode::Hide;
                    if editor.project.environment.ceilings != enable {
                        editor.edit(|p| {
                            p.environment.ceilings = enable;
                            Ok(())
                        });
                    }
                }
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut viewport.show_walls, "Walls");
        let mut baseboards = editor.project.environment.baseboards;
        if ui.checkbox(&mut baseboards, "Baseboards").changed() {
            editor.edit(|p| {
                p.environment.baseboards = baseboards;
                Ok(())
            });
        }
        let mut crown = editor.project.environment.crown_molding;
        if ui.checkbox(&mut crown, "Crown trim").changed() {
            editor.edit(|p| {
                p.environment.crown_molding = crown;
                Ok(())
            });
        }
    });
}

fn camera_panel(ui: &mut Ui, editor: &mut Editor, viewport: &mut SceneViewport) {
    ui.label(
        RichText::new(if editor.whole_house {
            "Whole house"
        } else {
            "Camera"
        })
        .font(FontId::new(27., serif())),
    );
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Fit view")
            .on_hover_text("Frame the building · F")
            .clicked()
        {
            viewport.reset();
        }
        let mut target = None;
        let selected = match editor.selected.as_slice() {
            [crate::editor::Selection::Room(i)] => Some(*i),
            _ => None,
        };
        if editor.rooms.len() > 1 && selected.is_none() {
            ui.menu_button("Inside room…", |ui| {
                for (i, room) in editor.rooms.iter().enumerate() {
                    let name = editor
                        .project
                        .style(room)
                        .map(|s| s.name.clone())
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| format!("Room {}", i + 1));
                    if ui
                        .button(format!("{name}  ·  {:.1} m²", editor.floor_areas[i]))
                        .clicked()
                    {
                        target = Some(i);
                        ui.close();
                    }
                }
            });
        } else if !editor.rooms.is_empty()
            && ui
                .button("Inside room")
                .on_hover_text("Move the camera to eye level")
                .clicked()
        {
            target = Some(selected.unwrap_or(0));
        }
        if let Some(i) = target {
            viewport.inside(&editor.project, &editor.rooms[i]);
            editor.whole_house = false;
            editor.fit_scene = false;
        }
    });
    ui.horizontal(|ui| {
        ui.label("Frame");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let modes = [
                ("Fit window", None),
                ("Landscape · 3:2", Some(1.5)),
                ("Wide · 16:9", Some(16. / 9.)),
                ("Square · 1:1", Some(1.)),
                ("Portrait · 4:5", Some(0.8)),
            ];
            let label = modes
                .iter()
                .find(|(_, a)| *a == viewport.aspect)
                .map_or("Saved frame", |(name, _)| *name);
            egui::ComboBox::from_id_salt("camera_aspect")
                .selected_text(label)
                .width(146.)
                .show_ui(ui, |ui| {
                    for (name, aspect) in modes {
                        ui.selectable_value(&mut viewport.aspect, aspect, name);
                    }
                });
        });
    });
    let mut degrees = viewport.fov.to_degrees();
    if ui
        .add(
            egui::Slider::new(&mut degrees, 25.0..=90.0)
                .fixed_decimals(0)
                .text("Lens")
                .suffix("°"),
        )
        .on_hover_text("Widen the field of view to fit a small room")
        .changed()
    {
        viewport.fov = degrees.to_radians();
    }
    ui.add(
        egui::Slider::new(&mut viewport.exposure, -3.0..=3.0)
            .step_by(0.1)
            .fixed_decimals(1)
            .text("Exposure"),
    )
    .on_hover_text("Adjust brightness in stops for this camera. Zero uses the default lighting.");
    egui::CollapsingHeader::new(format!("Saved views ({})", editor.project.views.len()))
        .id_salt(("saved_views", editor.project.views.is_empty()))
        .default_open(!editor.project.views.is_empty() && editor.selected.is_empty())
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut editor.shot_name)
                        .hint_text("Name this view")
                        .char_limit(32)
                        .desired_width((ui.available_width() - 50.).max(60.)),
                );
                if ui.button("Add").clicked()
                    || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    let mut name = editor.shot_name.trim().to_owned();
                    if name.is_empty() {
                        name = format!("View {}", editor.project.views.len() + 1);
                    }
                    let saved = viewport.capture(name, editor.project.active, editor.whole_house);
                    if editor.edit(|p| {
                        p.views.push(saved);
                        Ok(())
                    }) {
                        editor.shot_name.clear();
                    }
                }
            });
            let mut action = None;
            for (index, view) in editor.project.views.iter().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized(
                                [ui.available_width() - 39., 26.],
                                Button::new(&view.name).truncate(),
                            )
                            .on_hover_text(format!(
                                "Go to {} · {}",
                                view.name,
                                editor.project.level_label(view.floor)
                            ))
                            .clicked()
                        {
                            action = Some((index, false));
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text("Remove saved view")
                            .clicked()
                        {
                            action = Some((index, true));
                        }
                    })
                });
            }
            if let Some((index, remove)) = action {
                if remove {
                    editor.edit(|p| {
                        p.views.remove(index);
                        Ok(())
                    });
                } else {
                    let view = editor.project.views[index].clone();
                    editor.switch_level(view.floor);
                    if editor.project.active == view.floor {
                        crate::levels_ui::view_mode(editor, true, view.house);
                        viewport.restore(&view);
                        editor.fit_scene = false;
                    }
                }
            }
        });
}

fn overview(ui: &mut Ui, editor: &mut Editor) {
    ui.label(RichText::new("Plan details").font(FontId::new(30.0, serif())));
    caption(ui, "PROJECT NAME");
    let name = ui.add(
        egui::TextEdit::singleline(&mut editor.name_draft)
            .desired_width(f32::INFINITY)
            .char_limit(120),
    );
    if name.lost_focus() {
        editor.commit_name();
    }
    ui.add_space(8.0);
    if !editor.rooms.is_empty() {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Floor area").color(MUTED))
                .on_hover_text("Inside walls, excluding floor openings and stairwells");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.strong(format!("{:.2} m²", editor.floor_areas.iter().sum::<f64>()));
            });
        });
    }
    let on_floor = editor.project.furniture.iter();
    let site = on_floor.clone().filter(|f| f.site().is_some()).count();
    let structural = on_floor.filter(|f| f.structural()).count();
    for (label, count) in [
        ("Rooms", editor.rooms.len()),
        ("Walls", editor.project.walls.len()),
        ("Openings", editor.project.openings.len()),
        (
            "Furniture",
            editor.project.furniture.len() - site - structural,
        ),
        ("Stairs & voids", structural),
        ("Outdoors", site),
    ] {
        if count == 0 && matches!(label, "Stairs & voids" | "Outdoors") {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(count.to_string()).strong());
            });
        });
    }
    if editor.project.walls.is_empty() {
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Use Draw room to place two corners, or Draw wall to sketch a custom layout.",
            )
            .color(MUTED),
        );
    }
}

fn tool_inspector(ui: &mut Ui, editor: &mut Editor) {
    ui.label(RichText::new(editor.tool.label()).font(FontId::new(30.0, serif())));
    match editor.tool {
        Tool::Room => {
            ui.checkbox(&mut editor.room_exact, "Use exact inside dimensions");
            if editor.room_exact {
                metres(ui, "Width", &mut editor.room_width, 0.35..=100.0);
                metres(ui, "Depth", &mut editor.room_depth, 0.35..=100.0);
            }
            ui.label(
                RichText::new(
                    "Click the first corner, then move toward the opposite corner and click again.",
                )
                .size(12.0)
                .color(MUTED),
            );
        }
        Tool::Wall => {
            metres(ui, "Fixed length", &mut editor.wall_length, 0.0..=100.0);
            ui.label(RichText::new("Leave at zero to draw freely. Click to start, then click each corner. Esc ends the chain.").size(12.0).color(MUTED));
        }
        _ => {}
    }
}

fn object_inspector(ui: &mut Ui, editor: &mut Editor, catalog: &Catalog) {
    let Some(draft) = editor.draft.as_mut() else {
        return;
    };
    ui.label(RichText::new(draft.title()).font(FontId::new(30.0, serif())));
    let model = match &*draft {
        Object::Furniture(item) if item.asset.contains(':') => Some(item.asset.as_str()),
        Object::Opening(opening) => opening.model.as_deref(),
        _ => None,
    };
    if let Some(id) = model
        && catalog.get(id).is_none_or(|entry| entry.model.is_empty())
    {
        ui.colored_label(
            ERROR,
            "Showing a placeholder. If the model doesn’t load, choose Fix models above.",
        );
    }
    let mut immediate = false;
    match draft {
        Object::Room(index, style, size) => {
            if let Some(room) = editor.rooms.get(*index) {
                let net = editor.floor_areas[*index];
                ui.label(format!("{net:.2} m² floor area"));
                if (room.area() - net).abs() > 0.005 {
                    ui.label(
                        RichText::new(format!("{:.2} m² including openings", room.area()))
                            .size(13.)
                            .color(MUTED),
                    );
                }
            }
            if let Some(size) = size {
                metres(ui, "Inside width", &mut size.x, 0.35..=249.);
                metres(ui, "Inside depth", &mut size.y, 0.35..=249.);
            }
            caption(ui, "ROOM NAME");
            ui.add(
                egui::TextEdit::singleline(&mut style.name)
                    .char_limit(90)
                    .desired_width(f32::INFINITY),
            );
            for (key, label, fallback) in [
                (crate::finishes::FLOOR, "Floor", &mut style.floor),
                (crate::finishes::CEILING, "Ceiling", &mut style.ceiling),
            ] {
                if let Some(finish) = style.finishes.get_mut(key) {
                    let mut tint = finish.swatch();
                    let before = tint;
                    color_edit(ui, &format!("{label} tint"), &mut tint);
                    if tint != before {
                        finish.colour = Some(tint);
                    }
                } else {
                    color_edit(ui, label, fallback);
                }
            }
            ui.label(
                RichText::new(
                    "Drag this room to move it with its furniture. Drag a wall to resize it.",
                )
                .size(12.)
                .color(MUTED),
            );
        }
        Object::Wall(wall) => {
            let mut length = wall.length();
            if metres(ui, "Length", &mut length, 0.05..=250.0) {
                wall.b = wall.point_at(length);
            }
            metres(ui, "Thickness", &mut wall.thickness, 0.02..=3.0);
            metres(ui, "Height", &mut wall.height, 0.1..=30.0);
            ui.separator();
            caption(ui, "START POINT");
            metres(ui, "X", &mut wall.a.x, -10000.0..=10000.0);
            metres(ui, "Y", &mut wall.a.y, -10000.0..=10000.0);
            caption(ui, "END POINT");
            metres(ui, "X", &mut wall.b.x, -10000.0..=10000.0);
            metres(ui, "Y", &mut wall.b.y, -10000.0..=10000.0);
            color_edit(ui, "Base colour", &mut wall.color);
        }
        Object::Opening(opening) => {
            metres(ui, "Width", &mut opening.width, 0.1..=8.0);
            metres(ui, "Height", &mut opening.height, 0.1..=8.0);
            metres(ui, "Wall offset", &mut opening.offset, 0.0..=1000.0);
            if let Some(id) = &opening.model {
                if let Some(item) = catalog.get(id) {
                    ui.label(RichText::new(&item.name).strong());
                }
                if opening.kind == crate::model::OpeningKind::Window {
                    metres(ui, "Sill height", &mut opening.sill, 0.0..=8.0);
                }
                ui.horizontal(|ui| {
                    if ui.button("Mirror").clicked() {
                        opening.hinge_right = !opening.hinge_right;
                        immediate = true;
                    }
                    if ui.button("Flip side").clicked() {
                        opening.reverse_swing = !opening.reverse_swing;
                        immediate = true;
                    }
                });
                let hint = "Replace the fixed model and finishes. Undo restores them.";
                if ui
                    .button("Use adjustable frame")
                    .on_hover_text(hint)
                    .clicked()
                {
                    opening.model = None;
                    opening.finishes.clear();
                    opening.angle = crate::model::default_door_angle();
                    immediate = true;
                }
            } else if opening.kind == crate::model::OpeningKind::Door {
                caption(ui, "DOOR SWING");
                ui.horizontal(|ui| {
                    if ui
                        .button("Flip hinge")
                        .on_hover_text("Move the hinge to the opposite jamb")
                        .clicked()
                    {
                        opening.hinge_right = !opening.hinge_right;
                        immediate = true;
                    }
                    if ui
                        .button("Flip swing")
                        .on_hover_text("Open on the other side of the wall")
                        .clicked()
                    {
                        opening.reverse_swing = !opening.reverse_swing;
                        immediate = true;
                    }
                });
                ui.add(
                    egui::Slider::new(&mut opening.angle, 0.0..=180.0)
                        .text("Open")
                        .suffix("°"),
                );
            } else {
                metres(ui, "Sill height", &mut opening.sill, 0.0..=8.0);
            }
        }
        Object::Furniture(item) if item.site().is_some() => {
            let kind = item.site().unwrap();
            let below = matches!(kind, crate::site::Kind::Pool | crate::site::Kind::Hollow);
            metres(
                ui,
                if kind.linear() { "Length" } else { "Width" },
                &mut item.width,
                0.1..=100.,
            );
            metres(
                ui,
                if kind.linear() { "Thickness" } else { "Length" },
                &mut item.depth,
                0.05..=100.,
            );
            metres(
                ui,
                if below { "Depth" } else { "Height" },
                &mut item.height,
                0.01..=30.,
            );
            metres(ui, "X", &mut item.position.x, -10000.0..=10000.);
            metres(ui, "Y", &mut item.position.y, -10000.0..=10000.);
            if let Some(angle) = angle_field(ui, "Angle", item.rotation) {
                item.rotation = angle;
            }
            if !kind.relief() {
                color_edit(ui, "Colour", &mut item.color);
            }
            if kind == crate::site::Kind::Balcony && ui.button("Flip entry side").clicked() {
                item.rotation += std::f64::consts::PI;
                immediate = true;
            }
        }
        Object::Furniture(item) if item.structural() => {
            if item.asset == crate::building::STAIRS {
                immediate |= crate::levels_ui::stair_settings(ui, item);
                color_edit(ui, "Timber", &mut item.color);
            } else {
                ui.label("Cuts this floor and the ceiling below.");
            }
            metres(ui, "Width", &mut item.width, 0.2..=30.);
            metres(ui, "Length", &mut item.depth, 0.2..=30.);
            metres(ui, "X", &mut item.position.x, -10000.0..=10000.);
            metres(ui, "Y", &mut item.position.y, -10000.0..=10000.);
            if let Some(angle) = angle_field(ui, "Angle", item.rotation) {
                item.rotation = angle;
            }
            if ui.button("Turn 90°").clicked() {
                item.rotation += std::f64::consts::FRAC_PI_2;
                immediate = true;
            }
        }
        Object::Furniture(item) => {
            let entry = catalog.get(&item.asset);
            if let Some(mut cfg) = lighting::effective_lamp(item, entry) {
                caption(ui, "LIGHTING");
                let mut changed = false;
                if ui.checkbox(&mut cfg.enabled, "Lamp switched on").changed() {
                    changed = true;
                    immediate = true;
                }
                if cfg.enabled {
                    if ui
                        .add(
                            egui::Slider::new(&mut cfg.intensity, 0.1..=3.5)
                                .text("Brightness")
                                .fixed_decimals(2),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        let [r, g, b] = lighting::kelvin_to_srgb(cfg.warmth);
                        let swatch = Color32::from_rgb(
                            (r * 255.0) as u8,
                            (g * 255.0) as u8,
                            (b * 255.0) as u8,
                        );
                        let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 6.0, swatch);
                        ui.painter()
                            .circle_stroke(dot.center(), 6.0, Stroke::new(1.0, BORDER));
                        if ui
                            .add(
                                egui::Slider::new(&mut cfg.warmth, 1800.0..=6500.0)
                                    .step_by(50.0)
                                    .text("Warmth")
                                    .suffix(" K"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                }
                if changed {
                    item.light = Some(cfg);
                }
                ui.separator();
            }
            caption(ui, "SIZE");
            metres(ui, "Width", &mut item.width, 0.01..=30.0);
            metres(ui, "Depth", &mut item.depth, 0.01..=30.0);
            metres(ui, "Height", &mut item.height, 0.008..=30.0);
            ui.separator();
            caption(ui, "PLACEMENT");
            metres(ui, "X", &mut item.position.x, -10000.0..=10000.0);
            metres(
                ui,
                if editor.full_3d { "Z" } else { "Y" },
                &mut item.position.y,
                -10000.0..=10000.0,
            );
            metres(ui, "Elevation", &mut item.elevation, 0.0..=100.0);
            if let Some(value) = angle_field(
                ui,
                if editor.full_3d { "Heading" } else { "Angle" },
                item.rotation,
            ) {
                item.rotation = value;
            }
            if editor.full_3d || item.tilted() {
                if let Some(value) = angle_field(ui, "Pitch (X)", f64::from(item.pose.pitch)) {
                    item.pose.pitch = value as f32;
                }
                if let Some(value) = angle_field(ui, "Roll (Z)", f64::from(item.pose.roll)) {
                    item.pose.roll = value as f32;
                }
            }
        }
    }
    ui.add_space(8.0);
    let released = ui.input(|i| i.pointer.any_released());
    let apply = ui.button("Apply properties").clicked();
    if immediate
        || (released && editor.draft_changed())
        || apply
        || ui.input(|i| i.key_pressed(Key::Enter))
    {
        editor.apply_draft();
    }
    selection_actions(ui, editor);
}

fn selection_actions(ui: &mut Ui, editor: &mut Editor) {
    use crate::{
        alignment::{Arrange, arrange},
        editor::Selection,
    };
    if editor.selected.len() >= 2
        && editor
            .selected
            .iter()
            .all(|s| matches!(s, Selection::Furniture(_)))
    {
        ui.separator();
        caption(ui, "ALIGN & SPACE");
        for (horizontal, labels) in [
            (true, ["Left", "Centre", "Right", "Space X"]),
            (false, ["Top", "Middle", "Bottom", "Space Y"]),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                for (action, label) in [
                    Arrange::Start,
                    Arrange::Middle,
                    Arrange::End,
                    Arrange::Space,
                ]
                .into_iter()
                .zip(labels)
                {
                    if matches!(action, Arrange::Space) && editor.selected.len() < 3 {
                        continue;
                    }
                    if ui.small_button(label).clicked() {
                        let selection = editor.selected.clone();
                        editor.edit(|p| arrange(p, &selection, horizontal, action));
                    }
                }
            });
        }
        ui.separator();
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button("Duplicate").on_hover_text("Ctrl+D").clicked() {
            editor.duplicate();
        }
        if editor
            .selected
            .iter()
            .all(|s| matches!(s, crate::editor::Selection::Furniture(_)))
            && ui.button("Rotate 45°").on_hover_text("R").clicked()
        {
            editor.rotate();
        }
        if ui
            .button(RichText::new("Delete").color(ERROR))
            .on_hover_text("Delete selection (undoable)")
            .clicked()
        {
            editor.remove();
        }
    });
}

fn color_edit(ui: &mut Ui, label: &str, value: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.color_edit_button_srgb(value);
        });
    });
}

fn angle_field(ui: &mut Ui, label: &str, radians: f64) -> Option<f64> {
    let mut degrees = radians.to_degrees();
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(&mut degrees).speed(1.).suffix("°"))
                .changed()
                .then(|| degrees.to_radians() % std::f64::consts::TAU)
        })
        .inner
    })
    .inner
}
