//! A vector sheet per floor. All geometry and dimension labels use plan metres.
use crate::{
    catalog::Catalog,
    model::{Furniture, OpeningKind, Point, Project, Storey},
    plan::{DimensionSide, exterior_spans},
};
use pdf_writer::{
    Content, Filter, Finish, Name, Pdf, Rect, Ref, Str,
    types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap},
};
use std::{collections::BTreeMap, path::Path};

const FONT: Name<'static> = Name(b"DM");
const INK: [f32; 3] = [0.14, 0.22, 0.19];
const MOSS: [f32; 3] = [0.23, 0.39, 0.31];
const LINE: [f32; 3] = [0.4, 0.47, 0.43];
const WHITE: [f32; 3] = [1.; 3];
const MM: f64 = 72. / 25.4;
const FONT_DATA: &[u8] = include_bytes!("../assets/fonts/DM-Sans.ttf");

struct Type {
    face: ttf_parser::Face<'static>,
    chars: BTreeMap<u16, char>,
}
impl Type {
    fn new() -> Self {
        Self {
            face: ttf_parser::Face::parse(FONT_DATA, 0).expect("bundled DM Sans"),
            chars: BTreeMap::new(),
        }
    }
    fn width(&self, id: u16) -> f32 {
        f32::from(
            self.face
                .glyph_hor_advance(ttf_parser::GlyphId(id))
                .unwrap_or_default(),
        ) / f32::from(self.face.units_per_em())
    }
    fn encode(&mut self, text: &str) -> (Vec<u8>, f32) {
        let mut bytes = Vec::new();
        let mut width = 0.;
        for c in text.chars() {
            let id = self
                .face
                .glyph_index(c)
                .or_else(|| self.face.glyph_index('?'))
                .unwrap_or(ttf_parser::GlyphId(0))
                .0;
            width += self.width(id);
            bytes.extend(id.to_be_bytes());
            self.chars.entry(id).or_insert(c);
        }
        (bytes, width)
    }
    fn embed(&self, pdf: &mut Pdf) {
        let name = Name(b"DMSans-Regular");
        let system = SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        };
        pdf.type0_font(Ref::new(3))
            .base_font(name)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(Ref::new(4))
            .to_unicode(Ref::new(7));
        let mut cid = pdf.cid_font(Ref::new(4));
        cid.subtype(CidFontType::Type2)
            .base_font(name)
            .system_info(system)
            .font_descriptor(Ref::new(5))
            .cid_to_gid_map_predefined(Name(b"Identity"));
        cid.widths().consecutive(
            0,
            (0..self.face.number_of_glyphs()).map(|g| self.width(g) * 1000.),
        );
        cid.finish();
        let bounds = self.face.global_bounding_box();
        let units = |n: i16| f32::from(n) * 1000. / f32::from(self.face.units_per_em());
        pdf.font_descriptor(Ref::new(5))
            .name(name)
            .flags(FontFlags::SYMBOLIC)
            .bbox(Rect::new(
                units(bounds.x_min),
                units(bounds.y_min),
                units(bounds.x_max),
                units(bounds.y_max),
            ))
            .italic_angle(0.)
            .ascent(units(self.face.ascender()))
            .descent(units(self.face.descender()))
            .cap_height(units(
                self.face.capital_height().unwrap_or(self.face.ascender()),
            ))
            .stem_v(85.)
            .font_file2(Ref::new(6));
        pdf.stream(Ref::new(6), FONT_DATA)
            .pair(Name(b"Length1"), FONT_DATA.len() as i32);
        let mut cmap = UnicodeCmap::new(Name(b"CozyNook"), system);
        for (&g, &c) in &self.chars {
            cmap.pair(g, c);
        }
        pdf.stream(Ref::new(7), &cmap.finish());
    }
}

// Render each distinct furniture finish/pose just once, even on a sheet with
// many copies. Walls, annotations, stair symbols and dimensions remain vectors.
type Symbols = BTreeMap<u64, (String, Ref)>;

fn symbols(pdf: &mut Pdf, catalog: &Catalog, floor: &Storey, next: &mut Ref) -> Symbols {
    let mut rendered = BTreeMap::new();
    let mut symbols = Symbols::new();
    for piece in &floor.furniture {
        let Some(model) = catalog.get(&piece.asset).filter(|m| !m.model.is_empty()) else {
            continue;
        };
        let key = serde_json::to_string(&(
            &piece.asset,
            piece.pose,
            piece.width,
            piece.depth,
            piece.height,
            &piece.finishes,
        ))
        .expect("validated furniture");
        let reference = *rendered.entry(key).or_insert_with(|| {
            let view = crate::top_view::render(model, Some(piece));
            let (width, height) = (view.width() as i32, view.height() as i32);
            let mut rgb = Vec::with_capacity(view.pixels.len() * 3);
            let mut alpha = Vec::with_capacity(view.pixels.len());
            for p in view.pixels {
                rgb.extend([p.r(), p.g(), p.b()]);
                alpha.push(p.a());
            }
            let image = next.bump();
            let mask = next.bump();
            let data = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 3);
            let mut xobject = pdf.image_xobject(image, &data);
            xobject
                .width(width)
                .height(height)
                .bits_per_component(8)
                .s_mask(mask);
            xobject.filter(Filter::FlateDecode);
            xobject.color_space().device_rgb();
            xobject.finish();
            let data = miniz_oxide::deflate::compress_to_vec_zlib(&alpha, 3);
            let mut xobject = pdf.image_xobject(mask, &data);
            xobject.width(width).height(height).bits_per_component(8);
            xobject.filter(Filter::FlateDecode);
            xobject.color_space().device_gray();
            image
        });
        symbols.insert(piece.id, (format!("object{}", piece.id), reference));
    }
    symbols
}

struct Layout {
    bounds: [Point; 2],
    w: f32,
    h: f32,
    denominator: f64,
    centre: Point,
}
impl Layout {
    fn new(project: &Project, index: usize) -> Self {
        let floor = project.level(index);
        let mut points = floor
            .walls
            .iter()
            .flat_map(|w| floor.wall_corners(w))
            .chain(floor.furniture.iter().flat_map(Furniture::floor_corners))
            .chain(project.apertures(index).into_iter().flatten())
            .collect::<Vec<_>>();
        for door in floor
            .openings
            .iter()
            .filter(|o| o.kind == OpeningKind::Door)
        {
            if let Some(w) = floor.walls.iter().find(|w| w.id == door.wall) {
                let (offset, v) = door.leaf();
                let pivot = w.point_at(door.offset + offset);
                let d = (w.b - w.a) / w.length();
                let normal = Point::new(-d.y, d.x);
                points.push(pivot + (d * v.x + normal * v.y) * door.width);
                if door.angle > 90. {
                    points.push(
                        pivot
                            + normal
                                * door
                                    .width
                                    .copysign(if door.reverse_swing { 1. } else { -1. }),
                    );
                }
            }
        }
        let (a, b) =
            points
                .first()
                .copied()
                .map_or((Point::default(), Point::new(5., 3.)), |first| {
                    points.iter().fold((first, first), |(a, b), p| {
                        (
                            Point::new(a.x.min(p.x), a.y.min(p.y)),
                            Point::new(b.x.max(p.x), b.y.max(p.y)),
                        )
                    })
                });
        let available = b - a;
        let (w, h) = if available.x >= available.y {
            (297. * MM, 210. * MM)
        } else {
            (210. * MM, 297. * MM)
        };
        let needed = 1000. * MM * (available.x / (w - 175.)).max(available.y / (h - 200.));
        let denominator = [
            10., 20., 25., 50., 75., 100., 125., 150., 200., 250., 500., 1000.,
        ]
        .into_iter()
        .find(|&v| v >= needed)
        .unwrap_or_else(|| needed.ceil());
        Self {
            bounds: [a, b],
            w: w as f32,
            h: h as f32,
            denominator,
            centre: a.midpoint(b),
        }
    }
    fn scale(&self) -> f64 {
        1000. * MM / self.denominator
    }
    fn xy(&self, p: Point) -> (f32, f32) {
        let d = (p - self.centre) * self.scale();
        (self.w / 2. + d.x as f32, self.h / 2. - d.y as f32)
    }
}

struct Sheet<'a> {
    c: Content,
    layout: Layout,
    font: &'a mut Type,
}

impl Sheet<'_> {
    fn fill(&mut self, [r, g, b]: [f32; 3]) {
        self.c.set_fill_rgb(r, g, b);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, [r, g, blue]: [f32; 3]) {
        self.c
            .set_line_width(width)
            .set_stroke_rgb(r, g, blue)
            .move_to(a.0, a.1)
            .line_to(b.0, b.1)
            .stroke();
    }

    fn polygon(&mut self, points: &[Point], color: [f32; 3], outline: bool) {
        self.fill(color);
        for (i, p) in points.iter().enumerate() {
            let (x, y) = self.layout.xy(*p);
            if i == 0 {
                self.c.move_to(x, y);
            } else {
                self.c.line_to(x, y);
            }
        }
        self.c.close_path();
        if outline {
            self.c
                .set_line_width(0.55)
                .set_stroke_rgb(0.34, 0.40, 0.36)
                .fill_nonzero_and_stroke();
        } else {
            self.c.fill_nonzero();
        }
    }

    fn text(
        &mut self,
        s: &str,
        at: (f32, f32),
        size: f32,
        max_width: f32,
        center: bool,
        vertical: bool,
    ) {
        let (bytes, width) = self.font.encode(s);
        let size = size.min(max_width / width.max(0.01));
        let dx = if center { -width * size / 2. } else { 0. };
        self.c.save_state();
        if vertical {
            self.c.transform([0., 1., -1., 0., at.0, at.1]);
        } else {
            self.c.transform([1., 0., 0., 1., at.0, at.1]);
        }
        if center {
            self.fill(WHITE);
            self.c
                .rect(dx - 2., -size * 0.56, width * size + 4., size * 1.12)
                .fill_nonzero();
        }
        self.fill(INK);
        self.c
            .begin_text()
            .set_font(FONT, size)
            .next_line(dx, -size * 0.34)
            .show(Str(&bytes))
            .end_text();
        self.c.restore_state();
    }

    fn dimension(&mut self, side: DimensionSide, a: f64, b: f64, base: f64, distance: f64) {
        if (b - a) * self.layout.scale() < 23. {
            return;
        }
        let xy = |x, y| self.layout.xy(side.world(x, y));
        let ((x, y), (u, v)) = (xy(a, distance), xy(b, distance));
        let extension = [xy(a, base), xy(b, base)];
        self.line((x, y), (u, v), 0.55, INK);
        for ((x, y), p) in [(x, y), (u, v)].into_iter().zip(extension) {
            self.line(p, (x, y), 0.3, LINE);
            self.line((x - 2., y - 2.), (x + 2., y + 2.), 0.8, INK);
        }
        self.text(
            &format!("{:.2} m", b - a),
            ((x + u) * 0.5, (y + v) * 0.5),
            8.5,
            (x - u).abs() + (y - v).abs() - 6.,
            true,
            side != DimensionSide::Bottom,
        );
    }

    fn scale_bar(&mut self) {
        let start = self.layout.w * 0.73;
        let half = (self.layout.scale() * self.layout.denominator / 200.) as f32;
        let width = half * 2.;
        self.fill(INK);
        self.c.rect(start, 26., half, 4.).fill_nonzero();
        self.c
            .set_line_width(0.55)
            .set_stroke_rgb(INK[0], INK[1], INK[2])
            .rect(start, 26., width, 4.)
            .stroke();
        self.text(
            &format!("{} m", self.layout.denominator / 100.),
            (start + width + 4., 28.),
            8.,
            40.,
            false,
            false,
        );
    }

    fn furniture(&mut self, item: &Furniture, name: &str) {
        let size = item.plan_extents();
        let delta = |x, z| crate::editing::rotate(Point::new(x, z), item.rotation);
        let width = delta(f64::from(size.x), 0.);
        let height = delta(0., -f64::from(size.z));
        let origin = self.layout.xy(item.position - (width + height) * 0.5);
        let m = self.layout.scale();
        self.c
            .save_state()
            .transform([
                (width.x * m) as f32,
                (-width.y * m) as f32,
                (height.x * m) as f32,
                (-height.y * m) as f32,
                origin.0,
                origin.1,
            ])
            .x_object(Name(name.as_bytes()))
            .restore_state();
    }

    fn stairs(&mut self, item: &Furniture, up: bool) {
        let points = item.footprint();
        self.polygon(&points, if up { [0.93, 0.89, 0.80] } else { WHITE }, true);
        let at = |a: Point, b: Point, t: f64| a + (b - a) * t;
        for i in 1..item.step_count() {
            let t = i as f64 / item.step_count() as f64;
            self.line(
                self.layout.xy(at(points[0], points[3], t)),
                self.layout.xy(at(points[1], points[2], t)),
                0.4,
                LINE,
            );
        }
        let from = points[2].midpoint(points[3]);
        let to = points[0].midpoint(points[1]);
        let (from, to) = if up { (from, to) } else { (to, from) };
        let end = at(from, to, 0.90);
        self.line(
            self.layout.xy(at(from, to, 0.19)),
            self.layout.xy(end),
            0.9,
            INK,
        );
        for side in [-1., 1.] {
            let at = at(from, to, 0.81) + (points[1] - points[0]) * (0.14 * side);
            self.line(self.layout.xy(at), self.layout.xy(end), 0.9, INK);
        }
        self.text(
            if up { "UP" } else { "DN" },
            self.layout.xy(at(from, to, 0.18)),
            7.,
            (item.width * self.layout.scale() * 0.8) as f32,
            true,
            false,
        );
    }

    fn site_shape(&mut self, f: &Furniture) {
        use crate::site::Kind;
        let at = |x: f64, z: f64| {
            f.position + crate::editing::rotate(Point::new(x * f.width, z * f.depth), f.rotation)
        };
        let tint = f
            .color
            .map(|channel| 0.63 + f32::from(channel) / 255. * 0.37);
        let ellipse = |r: f64| {
            (0..36)
                .map(|i| {
                    let angle = i as f64 * std::f64::consts::TAU / 36.;
                    at(angle.cos() * r, angle.sin() * r)
                })
                .collect::<Vec<_>>()
        };
        let rect = |r: f64| [at(-r, -r), at(r, -r), at(r, r), at(-r, r)];
        match f.site() {
            Some(Kind::Tree) => {
                self.polygon(&ellipse(0.48), tint, true);
                for i in 0..7 {
                    let a = i as f64 * 2.4;
                    self.line(
                        self.layout.xy(f.position),
                        self.layout.xy(at(0.37 * a.cos(), 0.37 * a.sin())),
                        0.4,
                        MOSS,
                    );
                }
                self.polygon(&ellipse(0.045), MOSS, false);
            }
            Some(Kind::Hollow | Kind::Mound) => {
                for r in [0.48, 0.36, 0.23, 0.1] {
                    self.polygon(&ellipse(r), tint, true);
                }
            }
            Some(Kind::Pool) => {
                self.polygon(&rect(0.5), WHITE, true);
                self.polygon(&rect(0.46), tint, true);
                for i in -2..=2 {
                    let z = i as f64 * 0.13;
                    self.line(
                        self.layout.xy(at(-0.2, z)),
                        self.layout.xy(at(0.2, z)),
                        0.9,
                        WHITE,
                    );
                }
            }
            Some(Kind::Balcony) => {
                self.polygon(&rect(0.5), tint, true);
                for i in 1..4 {
                    let points = rect(0.46);
                    self.line(
                        self.layout.xy(points[i]),
                        self.layout.xy(points[(i + 1) % 4]),
                        1.2,
                        MOSS,
                    );
                }
            }
            _ => self.polygon(&rect(0.5), tint, true),
        }
    }

    fn draw(&mut self, p: &Project, index: usize, symbols: &Symbols) {
        let level = p.level(index);
        let rooms = level.faces();
        let areas = p.floor_areas(index, &rooms);
        let (w, h) = (self.layout.w, self.layout.h);
        self.text(&p.name, (30., h - 32.), 19., w * 0.48, false, false);
        self.text(
            &p.level_label(index),
            (w * 0.56, h - 32.),
            14.,
            w * 0.24,
            false,
            false,
        );
        self.text(
            &format!("{:.1} m²", areas.iter().sum::<f64>()),
            (w * 0.83, h - 32.),
            13.,
            w * 0.12,
            false,
            false,
        );
        self.line((30., h - 54.), (w - 30., h - 54.), 1.3, MOSS);
        self.line((30., 47.), (w - 30., 47.), 0.75, MOSS);
        self.text(
            "COZY NOOK    /    FLOOR PLAN",
            (30., 28.),
            9.,
            145.,
            false,
            false,
        );
        self.text(
            &format!(
                "1:{:.0}   ·   A4 at 100%   ·   Metres",
                self.layout.denominator
            ),
            (w * 0.40, 28.),
            9.,
            w * 0.32,
            false,
            false,
        );
        self.text(
            &format!("{}  /  {}", index + 1, p.level_count()),
            (w - 65., 28.),
            10.,
            40.,
            false,
            false,
        );
        self.scale_bar();
        for f in level.furniture.iter().filter(|f| f.site().is_some()) {
            self.site_shape(f);
        }
        for r in &rooms {
            self.polygon(&r.polygon, [0.97, 0.96, 0.93], false);
        }
        if index > 0 {
            for item in p
                .level(index - 1)
                .furniture
                .iter()
                .filter(|item| item.asset == crate::building::STAIRS)
            {
                self.stairs(item, false);
            }
        }
        let mut corners = vec![];
        for wall in &level.walls {
            let pts = level.wall_corners(wall);
            self.polygon(&pts, INK, false);
            corners.extend(pts);
        }
        for o in &level.openings {
            let Some(wall) = level.walls.iter().find(|w| w.id == o.wall) else {
                continue;
            };
            let a = wall.point_at(o.offset - o.width / 2.);
            let b = wall.point_at(o.offset + o.width / 2.);
            let d = (wall.b - wall.a) / wall.length();
            let n = Point::new(-d.y, d.x);
            let half = n * (wall.thickness / 2.);
            self.polygon(
                &[a - half, b - half, b + half, a + half],
                if o.kind == OpeningKind::Window {
                    [0.77, 0.9, 0.93]
                } else {
                    WHITE
                },
                true,
            );
            if o.kind == OpeningKind::Window {
                self.line(self.layout.xy(a), self.layout.xy(b), 0.7, MOSS);
            } else {
                let (offset, dir) = o.leaf();
                let pivot = wall.point_at(o.offset + offset);
                let tip = pivot + (d * dir.x + n * dir.y) * o.width;
                self.line(self.layout.xy(pivot), self.layout.xy(tip), 1., INK);
                let mut prev = if o.hinge_right { a } else { b };
                for i in 1..=16 {
                    let t = o.angle.to_radians() * i as f64 / 16.;
                    let next = pivot
                        + (d * t.cos() * (if o.hinge_right { -1. } else { 1. })
                            + n * t.sin().copysign(if o.reverse_swing { 1. } else { -1. }))
                            * o.width;
                    self.line(self.layout.xy(prev), self.layout.xy(next), 0.3, LINE);
                    prev = next;
                }
            }
        }
        let mut occupied: Vec<_> = level.furniture.iter().map(crate::plan::bounds_2d).collect();
        if index > 0 {
            occupied.extend(
                p.level(index - 1)
                    .furniture
                    .iter()
                    .filter(|f| f.asset == crate::building::STAIRS)
                    .map(crate::plan::bounds_2d),
            );
        }
        for item in crate::plan::plan_order(level)
            .into_iter()
            .filter(|item| item.site().is_none())
        {
            if let Some((name, _)) = symbols.get(&item.id) {
                self.furniture(item, name);
            } else if item.asset == crate::building::STAIRS {
                self.stairs(item, true);
            } else {
                let points = item.footprint();
                let color = item
                    .color
                    .map(|channel| 0.69 + f32::from(channel) / 255. * 0.31);
                if item.asset == crate::building::VOID {
                    self.polygon(&points, WHITE, true);
                    for i in [0, 1] {
                        self.line(
                            self.layout.xy(points[i]),
                            self.layout.xy(points[i + 2]),
                            0.4,
                            LINE,
                        );
                    }
                } else if item.asset.contains(':') {
                    self.polygon(&points, [1., 0.92, 0.75], true);
                    self.text(
                        "?",
                        self.layout.xy(item.position),
                        9.,
                        (item.width * self.layout.scale() * 0.9) as f32,
                        true,
                        false,
                    );
                } else {
                    self.polygon(&points, color, true);
                }
            }
        }
        for (i, r) in rooms.iter().enumerate() {
            let name = level
                .style(r)
                .map(|s| s.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Room {}", i + 1));
            let width = (self.font.encode(&name).1 * 10.).max(40.) + 8.;
            let size = Point::new(f64::from(width), 30.) / self.layout.scale();
            let (x, y) = self
                .layout
                .xy(crate::plan::label_centre(r, size, &occupied));
            let max = (r.rectangular_size().map_or(r.area().sqrt(), |s| s.x)
                * self.layout.scale()
                * 0.9) as f32;
            self.text(&name, (x, y + 6.), 10., max, true, false);
            self.text(
                &format!("{:.2} m²", areas[i]),
                (x, y - 6.),
                9.,
                max,
                true,
                false,
            );
        }
        if corners.is_empty() {
            return;
        }
        for side in [
            DimensionSide::Bottom,
            DimensionSide::Left,
            DimensionSide::Right,
        ] {
            let mut out = f64::NEG_INFINITY;
            let mut start = f64::INFINITY;
            let mut end = f64::NEG_INFINITY;
            for &point in &corners {
                let (a, b) = side.local(point);
                start = start.min(a);
                end = end.max(a);
                out = out.max(b);
            }
            let scale = self.layout.scale();
            let edge = out;
            for &point in &self.layout.bounds {
                out = out.max(side.local(point).1);
            }
            for (a, b, base) in exterior_spans(&rooms, side) {
                self.dimension(side, a, b, base, out + 20. / scale);
            }
            if side != DimensionSide::Right {
                self.dimension(side, start, end, edge, out + 39. / scale);
            }
        }
    }
}

pub fn plans(project: &Project, catalog: &Catalog) -> Result<Vec<u8>, String> {
    project.validate()?;
    let mut font = Type::new();
    let mut pdf = Pdf::new();
    let tree = Ref::new(2);
    let mut ids = Vec::new();
    let mut next = Ref::new(100);
    for (index, level) in project.levels().enumerate() {
        let id = Ref::new(10 + 2 * index as i32);
        let stream = Ref::new(11 + 2 * index as i32);
        ids.push(id);
        let layout = Layout::new(project, index);
        let symbols = symbols(&mut pdf, catalog, level, &mut next);
        let mut page = pdf.page(id);
        page.media_box(Rect::new(0., 0., layout.w, layout.h))
            .parent(tree)
            .contents(stream);
        {
            let mut resources = page.resources();
            resources.fonts().pair(FONT, Ref::new(3));
            let mut objects = resources.x_objects();
            for (name, reference) in symbols.values() {
                objects.pair(Name(name.as_bytes()), *reference);
            }
        }
        page.finish();
        let mut sheet = Sheet {
            c: Content::new(),
            layout,
            font: &mut font,
        };
        sheet.draw(project, index, &symbols);
        pdf.stream(stream, &sheet.c.finish());
    }
    font.embed(&mut pdf);
    pdf.catalog(Ref::new(1)).pages(tree);
    pdf.pages(tree).count(ids.len() as i32).kids(ids);
    Ok(pdf.finish())
}

pub fn save(project: &Project, catalog: &Catalog, path: &Path) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    crate::storage::atomic_write(dir, path, &plans(project, catalog)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dimensioned_pdf_covers_each_floor_and_uses_a_printable_scale() {
        let mut p = Project::demo();
        p.name = "Casa città".into();
        p.add_level(crate::model::NewLevel::Shell).unwrap();
        let data = plans(&p, &Catalog::default()).unwrap();
        assert!(data.starts_with(b"%PDF-"));
        assert!(data.windows(8).any(|s| s == b"/Count 2"));
        assert_eq!(Layout::new(&p, 0).denominator, 50.);
        if let Some(dir) = std::env::var_os("COZY_NOOK_QA_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(Path::new(&dir).join("plans.pdf"), data).unwrap();
        }
    }
}
