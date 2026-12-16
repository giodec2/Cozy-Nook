//! The host wall owns position and orientation, even for imported frames.
//! Only the model reference is stored. Both renderers and picking derive the same pose.
use crate::{
    catalog::CatalogItem,
    model::{Furniture, Opening, OpeningKind, Point, Project, Wall},
};

impl CatalogItem {
    pub fn opening_kind(&self) -> Option<OpeningKind> {
        match self.room.as_str() {
            "Doors" => Some(OpeningKind::Door),
            "Windows" => Some(OpeningKind::Window),
            _ => None,
        }
    }
}

impl Opening {
    pub fn propose(
        project: &Project,
        point: Point,
        kind: OpeningKind,
        model: Option<&CatalogItem>,
        reach: f64,
    ) -> Result<Self, String> {
        let wall = project
            .walls
            .iter()
            .filter_map(|w| {
                let t = w.offset_at(point).clamp(0., w.length());
                let d = w.point_at(t).dist(point);
                (d <= w.thickness / 2. + reach).then_some((w, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|pair| pair.0)
            .ok_or("Drop a door or window directly on a wall.")?;
        let mut opening = Self::on_wall(
            wall,
            project.next_id(),
            wall.offset_at(point),
            kind,
            model,
            [None; 2],
        );
        let margin = opening.width / 2. + 0.02;
        if wall.length() < margin * 2. || wall.height < opening.height {
            return Err(format!(
                "Choose a wall at least {:.2} m long and {:.2} m high.",
                margin * 2.,
                opening.height
            ));
        }
        opening.offset = opening.offset.clamp(margin, wall.length() - margin);
        if project.openings.iter().any(|o| {
            o.wall == wall.id
                && (o.offset - opening.offset).abs() < (o.width + opening.width) / 2. + 0.015
                && o.sill < opening.sill + opening.height
                && o.sill + o.height > opening.sill
        }) {
            return Err("That space is occupied. Choose a clear section of wall.".into());
        }
        Ok(opening)
    }

    pub fn on_wall(
        wall: &Wall,
        id: u64,
        offset: f64,
        kind: OpeningKind,
        model: Option<&CatalogItem>,
        size: [Option<f64>; 2],
    ) -> Self {
        let (width, height) = match (model, kind) {
            (Some(item), _) => (item.width, item.height),
            (_, OpeningKind::Door) => (0.9, 2.1),
            (_, OpeningKind::Window) => (1.2, 1.2),
        };
        let width = size[0].unwrap_or(width);
        let height = size[1].unwrap_or(height);
        let sill = if kind == OpeningKind::Door || height >= 1.95 {
            0.
        } else {
            0.87_f64.min((wall.height - height - 0.10).max(0.))
        };
        Self {
            id,
            wall: wall.id,
            kind,
            width,
            height,
            sill,
            offset,
            hinge_right: false,
            reverse_swing: false,
            finishes: Default::default(),
            model: model.map(|i| i.id.clone()),
            angle: if model.is_some() {
                0.
            } else {
                crate::model::default_door_angle()
            },
        }
    }

    pub fn fitted_model(&self, wall: &Wall, entry: &CatalogItem) -> Furniture {
        let d = wall.b - wall.a;
        let rotation = d.y.atan2(d.x)
            + if self.reverse_swing {
                std::f64::consts::PI
            } else {
                0.
            };
        Furniture {
            stairs: None,
            id: self.id,
            asset: entry.id.clone(),
            name: entry.name.clone(),
            position: wall.point_at(self.offset),
            rotation,
            pose: crate::pose::Pose {
                mirror_x: self.hinge_right ^ self.reverse_swing,
                ..Default::default()
            },
            elevation: self.sill - 0.008,
            width: self.width,
            height: self.height,
            depth: entry.depth.max(wall.thickness + 0.006),
            color: entry.color,
            finishes: self.finishes.clone(),
            light: None,
        }
    }
}
