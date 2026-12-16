//! A calibrated, portable plan underlay. No references to the original file path.
use crate::{
    editor::{BuildPage, Editor, Tool},
    model::Point,
    ui::{ACCENT, ERROR, MUTED, TINT, serif},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bevy_egui::egui::{self, FontId, RichText, Ui};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blueprint {
    // Compressed once at import. Undo, copy floor and autosave share the same bytes.
    jpeg: Arc<String>,
    aspect: f64,
    width: f64,
    centre: Point,
    opacity: f32,
    turns: u8,
    pub visible: bool,
}

fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Use a plan image under 32 MiB.".into());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err("Choose a PNG or JPEG floor plan.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|e| format!("Cannot decode this image. {e}"))
}

impl Blueprint {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut img = decode(bytes)?;
        if img.width().max(img.height()) > 3072 {
            img = img.thumbnail(3072, 3072);
        }
        let mut rgba = img.to_rgba8();
        for p in rgba.pixels_mut() {
            let alpha = u32::from(p.0[3]);
            for channel in &mut p.0[..3] {
                *channel = ((u32::from(*channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
            }
        }
        let mut jpeg = Vec::new();
        let pixels = image::DynamicImage::ImageRgba8(rgba).into_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 93)
            .encode_image(&pixels)
            .map_err(|e| e.to_string())?;
        let aspect = f64::from(pixels.height()) / f64::from(pixels.width());
        let plan = Self {
            jpeg: Arc::new(STANDARD.encode(jpeg)),
            aspect,
            width: 15.0 / aspect.max(1.),
            centre: Point::default(),
            opacity: 0.66,
            turns: 0,
            visible: true,
        };
        if !plan.valid() {
            return Err("Use a smaller plan image with a conventional aspect ratio.".into());
        }
        Ok(plan)
    }

    pub fn valid(&self) -> bool {
        self.turns < 4
            && (0.01..=100.).contains(&self.aspect)
            && (0.1..=1000.).contains(&self.width)
            && self.height() <= 1000.
            && self.centre.x.abs() <= 100000.
            && self.centre.y.abs() <= 100000.
            && (0.0..=1.).contains(&self.opacity)
            && self.jpeg.len() < 12 * 1024 * 1024
    }

    fn height(&self) -> f64 {
        self.width * self.aspect
    }

    pub fn bounds(&self) -> (Point, Point) {
        let span = if self.turns.is_multiple_of(2) {
            Point::new(self.width, self.height())
        } else {
            Point::new(self.height(), self.width)
        };
        (self.centre - span * 0.5, self.centre + span * 0.5)
    }

    fn calibrate(&mut self, a: Point, b: Point, metres: f64) -> Result<(), String> {
        if a.dist(b) < 0.001 {
            return Err("Choose two distinct points.".into());
        }
        let scale = metres / a.dist(b);
        self.centre = a + (self.centre - a) * scale;
        self.width *= scale;
        if !self.valid() {
            return Err("This scale would make the plan too large or small.".into());
        }
        Ok(())
    }

    pub fn encoded_len(&self) -> usize {
        self.jpeg.len()
    }

    pub fn pixels(&self) -> Option<egui::ColorImage> {
        let jpeg = STANDARD.decode(self.jpeg.as_bytes()).ok()?;
        let img = decode(&jpeg).ok()?.to_rgb8();
        if img.width().max(img.height()) > 3072 {
            return None;
        }
        Some(egui::ColorImage::from_rgb(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ))
    }
}

#[derive(Default)]
pub struct Trace {
    texture: Option<(Arc<String>, Option<egui::TextureHandle>)>,
    calibrating: bool,
    marks: Vec<Point>,
    metres: f64,
    moving: bool,
    offset: Point,
}
impl Trace {
    pub fn capturing(&self) -> bool {
        self.calibrating || self.moving
    }
    pub fn cancel(&mut self) {
        self.moving = false;
        self.calibrating = false;
        self.marks.clear();
        self.offset = Point::default();
    }
}

pub fn import(editor: &mut Editor) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Floor plan image", &["png", "jpg", "jpeg"])
        .pick_file()
    else {
        return;
    };
    import_path(editor, &path);
}

pub fn import_path(editor: &mut Editor, path: &std::path::Path) {
    use std::{fs::File, io::Read};
    let mut bytes = Vec::new();
    let result = File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())
        .and_then(|_| Blueprint::read(&bytes));
    match result {
        Ok(b) => {
            if editor.screen == crate::editor::Screen::Home {
                editor.perform(crate::editor::Action::New, None);
            } else if !editor.apply_draft() || !editor.commit_name() {
                return;
            }
            editor.paint.open = false;
            editor.shelf = crate::editor::Shelf::Build;
            editor.build_page = Some(BuildPage::Trace);
            editor.set_tool(Tool::Select);
            editor.full_3d = false;
            editor.whole_house = false;
            if editor.edit(|p| {
                p.blueprint = Some(b);
                Ok(())
            }) {
                editor.fit_plan = true;
                editor.trace.calibrating = true;
                editor.trace.metres = 1.;
                editor.notify("Mark two points with a known distance.", false);
            }
        }
        Err(e) => editor.notify(e, true),
    }
}

pub fn panel(ui: &mut Ui, editor: &mut Editor) {
    ui.horizontal(|ui| {
        if ui.button("‹ Back").clicked() {
            editor.build_page = None;
            editor.trace.cancel();
        }
        ui.label(RichText::new("Trace plan").font(FontId::new(25., serif())));
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("trace_options")
        .show(ui, |ui| {
            controls(ui, editor);
        });
}

fn calibration(ui: &mut Ui, editor: &mut Editor) {
    let t = &mut editor.trace;
    ui.label(
        RichText::new(match t.marks.len() {
            0 => "1. Click the start of a known length.",
            1 => "2. Click the other end.",
            _ => "3. Enter the actual distance.",
        })
        .strong()
        .color(ACCENT),
    );
    if let [a, b] = t.marks.as_slice() {
        let (a, b) = (*a, *b);
        ui.add(
            egui::DragValue::new(&mut t.metres)
                .range(0.01..=500.)
                .speed(0.01)
                .fixed_decimals(3)
                .suffix(" m"),
        );
        if ui.button("Apply scale").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let value = editor.trace.metres;
            if (a.dist(b) - value).abs() < 1e-8
                || editor.edit(|p| p.blueprint.as_mut().unwrap().calibrate(a, b, value))
            {
                editor.trace.cancel();
                editor.fit_plan = true;
                editor.notify("Scale set. Draw walls or rooms over the image.", false);
            }
        }
    }
    if ui.button("Cancel").clicked() {
        editor.trace.cancel();
    }
}

fn controls(ui: &mut Ui, editor: &mut Editor) {
    let Some(mut b) = editor.project.blueprint.clone() else {
        ui.label("Use a PNG or JPEG as a guide. Set its scale, then trace rooms and walls on top.");
        if ui.button("Choose plan image…").clicked() {
            import(editor);
        }
        return;
    };
    if ui.checkbox(&mut b.visible, "Show reference").changed() {
        editor.trace.cancel();
        editor.edit(|p| {
            p.blueprint.as_mut().unwrap().visible = b.visible;
            Ok(())
        });
    }
    ui.add_enabled_ui(b.visible, |ui| {
        let r = ui.add(
            egui::Slider::new(&mut b.opacity, 0.06..=1.)
                .text("Opacity")
                .fixed_decimals(2),
        );
        editor.edit_slider(&r, |p| p.blueprint.as_mut().unwrap().opacity = b.opacity);
        let (a, z) = b.bounds();
        ui.label(RichText::new(format!("{:.2} × {:.2} m", z.x - a.x, z.y - a.y)).color(MUTED));
        ui.separator();
        if editor.trace.calibrating {
            calibration(ui, editor);
        } else {
            if ui
                .add(egui::Button::new("Calibrate distance").fill(TINT))
                .clicked()
            {
                editor.trace.cancel();
                editor.trace.calibrating = true;
                editor.trace.metres = 1.;
            }
            if ui
                .selectable_label(editor.trace.moving, "Move image")
                .clicked()
            {
                editor.trace.moving = !editor.trace.moving;
            }
            if editor.trace.moving {
                ui.label("Drag the image into position. Esc finishes.");
            }
            if ui.button("Rotate 90°").clicked() {
                editor.edit(|p| {
                    p.blueprint.as_mut().unwrap().turns = (b.turns + 1) % 4;
                    Ok(())
                });
                editor.fit_plan = true;
            }
            ui.separator();
            ui.label("Trace with the regular drawing tools. Hold Shift to ignore snapping.");
            ui.horizontal(|ui| {
                for (tool, text) in [(Tool::Wall, "Draw walls"), (Tool::Room, "Draw room")] {
                    if ui.button(text).clicked() {
                        editor.build_page = None;
                        editor.set_tool(tool);
                    }
                }
            });
        }
    });
    ui.separator();
    if ui.button("Replace image…").clicked() {
        import(editor);
    }
    if ui
        .button(RichText::new("Remove reference").color(ERROR))
        .clicked()
    {
        editor.trace.cancel();
        editor.edit(|p| {
            p.blueprint = None;
            Ok(())
        });
    }
}

pub fn draw(
    ui: &Ui,
    painter: &egui::Painter,
    editor: &mut Editor,
    response: &egui::Response,
    hover: Option<Point>,
    screen: impl Fn(Point) -> egui::Pos2,
    pan: bool,
) {
    let Some(b) = editor.project.blueprint.as_ref().filter(|b| b.visible) else {
        return;
    };
    let t = &mut editor.trace;
    if t.texture
        .as_ref()
        .is_none_or(|(jpeg, _)| !Arc::ptr_eq(jpeg, &b.jpeg))
    {
        t.texture = Some((
            b.jpeg.clone(),
            b.pixels().map(|pixels| {
                ui.ctx()
                    .load_texture("underlay", pixels, egui::TextureOptions::LINEAR)
            }),
        ));
    }
    let done = t.moving && response.drag_stopped_by(egui::PointerButton::Primary);
    if t.moving && !pan && (response.dragged_by(egui::PointerButton::Primary) || done) {
        let d = response.drag_delta() / editor.camera.scale;
        t.offset = t.offset + Point::new(d.x as f64, d.y as f64);
    }
    if let Some((_, Some(texture))) = &t.texture {
        let mut mesh = egui::Mesh::with_texture(texture.id());
        let angle = b.turns as f64 * std::f64::consts::FRAC_PI_2;
        for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
            let at = b.centre
                + t.offset
                + crate::editing::rotate(
                    Point::new((u - 0.5) * b.width, (v - 0.5) * b.height()),
                    angle,
                );
            mesh.vertices.push(egui::epaint::Vertex {
                pos: screen(at),
                uv: egui::pos2(u as f32, v as f32),
                color: egui::Color32::from_white_alpha((b.opacity * 255.) as u8),
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(egui::Shape::mesh(mesh));
    }
    if t.calibrating {
        if !pan
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = hover
        {
            if t.marks.len() >= 2 {
                t.marks.clear();
            }
            t.marks.push(p);
        }
        if let Some(a) = t.marks.first() {
            painter.circle_filled(screen(*a), 5., ACCENT);
            if let Some(b) = t.marks.get(1).copied().or(hover) {
                painter.line_segment([screen(*a), screen(b)], egui::Stroke::new(2., ACCENT));
                painter.circle_filled(screen(b), 5., ACCENT);
            }
        }
    }
    if done {
        let delta = std::mem::take(&mut t.offset);
        editor.edit(|p| {
            let b = p.blueprint.as_mut().unwrap();
            b.centre = b.centre + delta;
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;
    #[test]
    fn calibration_pins_the_first_mark_and_the_underlay_travels_with_the_plan() {
        let png = crate::storage::encode_png(&image::RgbaImage::new(200, 100));
        let mut b = Blueprint::read(&png).unwrap();
        b.width = 10.;
        b.centre = Point::new(3., 1.);
        b.calibrate(Point::new(1., 1.), Point::new(4., 1.), 6.)
            .unwrap();
        assert_eq!(b.width, 20.);
        assert_eq!(b.centre, Point::new(5., 1.));
        assert_eq!(b.height(), 10.);
        let mut p = Project::default();
        p.blueprint = Some(b);
        assert_eq!(
            Project::from_json_bytes(&p.to_json_bytes().unwrap()).unwrap(),
            p
        );
        assert!(Blueprint::read(b"not an image").is_err());
    }
}
