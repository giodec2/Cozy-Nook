//! Furniture uses a floor-plan heading and a centre pivot for 3D edits.
//! Elevation measures the clearance under the oriented bounding box.
use crate::model::{Furniture, Point};
use bevy::prelude::{EulerRot, Mat3, Quat, Transform, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pose {
    pub pitch: f32,
    pub roll: f32,
    pub mirror_x: bool,
    pub mirror_y: bool,
}

impl Furniture {
    pub fn orientation(&self) -> Quat {
        Quat::from_euler(
            EulerRot::YXZ,
            -self.rotation as f32,
            self.pose.pitch,
            self.pose.roll,
        )
    }

    pub fn set_orientation(&mut self, q: Quat) {
        let centre = self.centre();
        let (yaw, pitch, roll) = q.normalize().to_euler(EulerRot::YXZ);
        self.rotation = f64::from(-yaw);
        self.pose.pitch = pitch;
        self.pose.roll = roll;
        self.elevation =
            f64::from((centre.y - 0.008 - self.plan_extents().y * 0.5).clamp(0., 100.));
    }

    pub fn scale(&self) -> Vec3 {
        Vec3::new(
            self.width as f32 * if self.pose.mirror_x { -1. } else { 1. },
            self.height as f32 * if self.pose.mirror_y { -1. } else { 1. },
            self.depth as f32,
        )
    }

    /// The plan texture and resize/selection guides share this yaw-local frame.
    pub fn tilt(&self) -> Quat {
        Quat::from_rotation_x(self.pose.pitch) * Quat::from_rotation_z(self.pose.roll)
    }

    pub fn plan_extents(&self) -> Vec3 {
        Mat3::from_quat(self.tilt()).abs() * self.scale().abs()
    }

    pub fn tilted(&self) -> bool {
        self.pose.pitch.abs() > 0.00001 || self.pose.roll.abs() > 0.00001
    }

    pub fn centre(&self) -> Vec3 {
        Vec3::new(
            self.position.x as f32,
            self.elevation as f32 + 0.008 + self.plan_extents().y * 0.5,
            self.position.y as f32,
        )
    }

    pub fn transform(&self) -> Transform {
        let rotation = self.orientation();
        let scale = self.scale();
        Transform {
            translation: self.centre() - rotation * (Vec3::Y * scale.y * 0.5),
            rotation,
            scale,
        }
    }

    pub fn local_heights(&self) -> (f32, f32) {
        use crate::site::Kind;
        match self.site() {
            Some(Kind::Pool | Kind::Hollow) => (-1., 0.05),
            Some(Kind::Balcony) => (-0.13, 1.),
            _ if self.asset == crate::building::STAIRS
                && !self.stairs.unwrap_or_default().rails.sides().is_empty() =>
            {
                (0., 1. + 0.94 / self.height as f32)
            }
            _ => (0., 1.),
        }
    }

    pub fn corners(&self) -> [Vec3; 8] {
        let matrix = self.transform();
        let (bottom, top) = self.local_heights();
        std::array::from_fn(|i| {
            matrix.transform_point(Vec3::new(
                if i & 1 == 0 { -0.5 } else { 0.5 },
                if i & 2 == 0 { bottom } else { top },
                if i & 4 == 0 { -0.5 } else { 0.5 },
            ))
        })
    }

    pub fn floor_corners(&self) -> [Point; 8] {
        self.corners().map(|p| Point::new(p.x.into(), p.z.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;
    #[test]
    fn rotated_reflections_stay_pickable_and_roundtrip_in_old_and_new_plans() {
        let mut p = Project::demo();
        let mut old = serde_json::to_value(&p).unwrap();
        for f in old["furniture"].as_array_mut().unwrap() {
            f.as_object_mut().unwrap().remove("pose");
        }
        assert_eq!(serde_json::from_value::<Project>(old).unwrap(), p);
        let f = &mut p.furniture[0];
        f.elevation = 2.;
        let centre = f.centre();
        f.set_orientation(Quat::from_axis_angle(Vec3::X, 0.9) * f.orientation());
        f.pose.mirror_y = true;
        f.pose.mirror_x = true;
        let y_min = f
            .corners()
            .into_iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min);
        assert!(f.centre().distance(centre) < 1e-5);
        assert!((y_min - (f.elevation as f32 + 0.008)).abs() < 1e-5);
        assert!(crate::picking::Ray::above_item(f.position, f));
        let path = tempfile::tempdir().unwrap();
        let path = path.path().join("pose.nook");
        p.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap(), p);
    }
}
