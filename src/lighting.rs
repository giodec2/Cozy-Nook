//! Environment lighting, solar sky model, architectural flags, and practical lamp fixtures.
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    catalog::{Catalog, CatalogItem},
    model::{Furniture, Project},
};

const DEFAULT_TIME_OF_DAY: f32 = 11.5;
pub const DEFAULT_SUN_AZIMUTH: f32 = -128.0;
pub const DEFAULT_CEILING_COLOR: [u8; 3] = [245, 242, 236];

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema,
)]
pub enum GroundStyle {
    #[default]
    Studio,
    Grass,
    Stone,
}

impl GroundStyle {
    pub const ALL: [Self; 3] = [Self::Studio, Self::Grass, Self::Stone];

    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Grass => "Lawn grass",
            Self::Stone => "Courtyard stone",
        }
    }

    pub fn cycles_name(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Grass => "grass",
            Self::Stone => "stone",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CeilingMode {
    #[default]
    Auto,
    Show,
    Hide,
}

impl CeilingMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Show, Self::Hide];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Show => "On",
            Self::Hide => "Off",
        }
    }
}

fn legacy_time_of_day() -> f32 {
    10.5
}
fn default_sun_azimuth() -> f32 {
    DEFAULT_SUN_AZIMUTH
}
fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    /// Local solar time in hours (`0.0..=24.0`).
    #[serde(default = "legacy_time_of_day")]
    pub time_of_day: f32,
    /// Compass orientation offset for the sun path in degrees (`-180.0..=180.0`).
    #[serde(default = "default_sun_azimuth")]
    pub sun_azimuth: f32,
    /// Exterior ground surface around the plan.
    #[serde(default)]
    pub ground: GroundStyle,
    /// Generate enclosed room ceiling slabs (shown in interior/eye-level views or when forced on).
    #[serde(default = "default_true")]
    pub ceilings: bool,
    /// Generate architectural baseboards (skirting boards) along floor-touching wall faces.
    #[serde(default = "default_true")]
    pub baseboards: bool,
    /// Generate crown molding along upper wall edges.
    #[serde(default)]
    pub crown_molding: bool,
    /// Master switch for practical interior lamp lights.
    #[serde(default = "default_true")]
    pub lights_on: bool,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            time_of_day: DEFAULT_TIME_OF_DAY,
            sun_azimuth: DEFAULT_SUN_AZIMUTH,
            ground: GroundStyle::Studio,
            ceilings: true,
            baseboards: true,
            crown_molding: false,
            lights_on: true,
        }
    }
}

impl Environment {
    pub fn valid(&self) -> bool {
        self.time_of_day.is_finite()
            && (0.0..=24.0).contains(&self.time_of_day)
            && self.sun_azimuth.is_finite()
            && (-360.0..=360.0).contains(&self.sun_azimuth)
    }

    // Older plans omitted the environment when it matched the original 10:30 settings.
    pub fn file_default() -> Self {
        Self {
            time_of_day: legacy_time_of_day(),
            ..Self::default()
        }
    }

    pub fn is_file_default(&self) -> bool {
        *self == Self::file_default()
    }
}

/// Optional practical light configuration attached to a furniture piece (typically a lamp).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LampConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Relative brightness multiplier (`0.0..=5.0`, `1.0` ≈ realistic household lamp).
    #[serde(default = "default_lamp_intensity")]
    pub intensity: f32,
    /// Color temperature in Kelvin (`1800.0..=6500.0`).
    #[serde(default = "default_lamp_warmth")]
    pub warmth: f32,
}

fn default_lamp_intensity() -> f32 {
    1.0
}
fn default_lamp_warmth() -> f32 {
    2700.0
}

impl Default for LampConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            warmth: 2700.0,
        }
    }
}

impl LampConfig {
    pub fn valid(self) -> bool {
        self.intensity.is_finite()
            && (0.0..=5.0).contains(&self.intensity)
            && self.warmth.is_finite()
            && (1800.0..=6500.0).contains(&self.warmth)
    }
}

/// Light emitter position parsed from a catalog asset (in normalized local unit space:
/// `X in [-0.5, 0.5]`, `Y in [0.0, 1.0]`, `Z in [-0.5, 0.5]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSource {
    pub local: [f32; 3],
    pub diameter: f32,
}

/// Quick time-of-day presets for UI buttons.
pub const TIME_PRESETS: [(&str, f32); 5] = [
    ("Dawn", 6.5),
    ("Day", DEFAULT_TIME_OF_DAY),
    ("Golden", 18.0),
    ("Dusk", 19.6),
    ("Night", 22.5),
];

/// Format decimal hours (`0.0..=24.0`) as `HH:MM`.
pub fn format_time(hours: f32) -> String {
    let total_minutes = (hours.clamp(0.0, 24.0) * 60.0).round() as u32;
    let h = (total_minutes / 60) % 24;
    let m = total_minutes % 60;
    format!("{h:02}:{m:02}")
}

/// Computed solar & atmospheric lighting parameters shared between Bevy and Blender Cycles.
#[derive(Clone, Copy, Debug)]
pub struct SolarState {
    /// Sun elevation above the horizon in degrees (`-45.0..=58.0`).
    pub elevation_deg: f32,
    /// Horizontal direction angle in radians (Bevy world XZ plane).
    pub azimuth_rad: f32,
    /// Unit vector pointing FROM the scene TOWARD the sun (or moon at night).
    pub light_from_dir: Vec3,
    pub is_night: bool,
    pub sun_color: [f32; 3],
    pub sun_illuminance: f32,
    pub fill_color: [f32; 3],
    pub fill_illuminance: f32,
    pub ambient_color: [f32; 3],
    pub ambient_brightness: f32,
    pub sky_clear_color: [f32; 3],
    /// Recommended Cycles exposure (in EV stops) matched to time of day.
    pub cycles_exposure: f32,
}

impl SolarState {
    pub fn compute(time_of_day: f32, sun_azimuth_deg: f32, ground: GroundStyle) -> Self {
        let hour = time_of_day.rem_euclid(24.0);
        // Solar noon around 13:00 (peaks at ~56°), sunrise ~6:00, sunset ~20:00.
        let phase = (hour - 13.0) / 12.0 * std::f32::consts::PI;
        // Shift slightly upward so day lasts ~14h (spring/summer architectural daylight).
        let raw_sin = phase.cos();
        let elevation_deg = (raw_sin * 50.0 + 8.0).clamp(-42.0, 58.0);
        // Sun sweeps smoothly across the sky from East to West around the user compass angle.
        let sweep_deg = (hour - 13.0) * 14.5;
        let azimuth_rad = (sun_azimuth_deg + sweep_deg).to_radians();

        let is_night = elevation_deg < -4.5;
        let daylight = smoothstep(-6.0, 14.0, elevation_deg);
        let golden = smoothstep(-3.0, 22.0, elevation_deg);

        let (light_elev_rad, light_az_rad) = if is_night {
            // Subtle high moon opposite the sun path so exterior silhouettes read gently at night.
            (38.0_f32.to_radians(), azimuth_rad + 2.4)
        } else {
            (elevation_deg.max(3.5).to_radians(), azimuth_rad)
        };
        let (se, ce) = light_elev_rad.sin_cos();
        let (sa, ca) = light_az_rad.sin_cos();
        let light_from_dir = Vec3::new(ce * ca, se, ce * sa).normalize();

        let sun_color = if is_night {
            [0.58, 0.70, 0.96]
        } else {
            // Warm amber near horizon -> crisp warm white at midday
            lerp3([1.0, 0.62, 0.34], [1.0, 0.97, 0.92], golden)
        };
        let sun_illuminance = if is_night {
            240.0
        } else {
            lerp(900.0, 10_400.0, daylight)
        };

        let fill_color = if is_night {
            [0.53, 0.62, 0.85]
        } else {
            lerp3([0.62, 0.58, 0.78], [0.80, 0.90, 1.0], golden)
        };
        let fill_illuminance = if is_night {
            300.0
        } else {
            lerp(600.0, 1_900.0, daylight)
        };

        let ambient_color = if is_night {
            [0.71, 0.76, 0.96]
        } else {
            lerp3([0.82, 0.70, 0.66], [0.91, 0.96, 1.0], golden)
        };
        let ambient_brightness = if is_night {
            100.0
        } else {
            lerp(130.0, 550.0, daylight)
        };

        let day_sky = match ground {
            GroundStyle::Studio => [220.0 / 255.0, 231.0 / 255.0, 225.0 / 255.0],
            GroundStyle::Grass | GroundStyle::Stone => [0.69, 0.82, 0.95],
        };
        let twilight_sky = if elevation_deg >= -1.0 {
            [0.86, 0.63, 0.52]
        } else {
            [0.18, 0.24, 0.42]
        };
        let night_sky = [0.045, 0.065, 0.125];
        let sky_clear_color = if elevation_deg < -6.0 {
            night_sky
        } else if elevation_deg < 10.0 {
            let t = smoothstep(-6.0, 10.0, elevation_deg);
            if t < 0.45 {
                lerp3(night_sky, twilight_sky, t / 0.45)
            } else {
                lerp3(twilight_sky, day_sky, (t - 0.45) / 0.55)
            }
        } else {
            day_sky
        };

        // Cycles exposure calibration: balanced midday foliage/walls, dramatic golden hour, cozy moody night.
        let cycles_exposure = if elevation_deg < -6.0 {
            0.05
        } else if elevation_deg < 8.0 {
            lerp(0.05, -0.45, smoothstep(-6.0, 8.0, elevation_deg))
        } else {
            lerp(-0.45, -1.05, smoothstep(8.0, 48.0, elevation_deg))
        };

        Self {
            elevation_deg,
            azimuth_rad,
            light_from_dir,
            is_night,
            sun_color,
            sun_illuminance,
            fill_color,
            fill_illuminance,
            ambient_color,
            ambient_brightness,
            sky_clear_color,
            cycles_exposure,
        }
    }
}

/// Approximate blackbody color temperature (`1800K..=6500K`) as linear-friendly sRGB `[0..1]`.
pub fn kelvin_to_srgb(kelvin: f32) -> [f32; 3] {
    let temp = kelvin.clamp(1500.0, 12000.0) / 100.0;
    let r = if temp <= 66.0 {
        255.0
    } else {
        329.69873 * (temp - 60.0).powf(-0.13320476)
    };
    let g = if temp <= 66.0 {
        99.4708 * temp.ln() - 161.11957
    } else {
        288.12216 * (temp - 60.0).powf(-0.07551485)
    };
    let b = if temp >= 66.0 {
        255.0
    } else if temp <= 19.0 {
        0.0
    } else {
        138.51773 * (temp - 10.0).ln() - 305.0448
    };
    [
        (r / 255.0).clamp(0.0, 1.0),
        (g / 255.0).clamp(0.0, 1.0),
        (b / 255.0).clamp(0.0, 1.0),
    ]
}

/// Determine whether a furniture item is a practical lighting fixture.
pub fn is_lamp(item: &Furniture, entry: Option<&CatalogItem>) -> bool {
    if item.light.is_some() {
        return true;
    }
    if let Some(e) = entry {
        if !e.light_sources.is_empty() {
            return true;
        }
        if crate::taxonomy::family(&e.category) == "Lighting" {
            return true;
        }
    }
    if item.asset == "floor-lamp" {
        return true;
    }
    let lower = item.name.to_lowercase();
    ["lamp", "chandelier", "sconce", "lantern", "candle"]
        .iter()
        .any(|k| lower.contains(k))
}

/// Effective lamp configuration for a furniture item (returns `None` for non-lamps).
pub fn effective_lamp(item: &Furniture, entry: Option<&CatalogItem>) -> Option<LampConfig> {
    if let Some(cfg) = item.light {
        return Some(cfg);
    }
    if !is_lamp(item, entry) {
        return None;
    }
    let category = entry.map_or("", |e| e.category.as_str());
    let (intensity, warmth) = match category {
        "Candles" => (0.35, 2200.0),
        "Ceiling lights" => (1.5, 3200.0),
        "Outdoor lighting" => (1.4, 3500.0),
        "Wall lights" => (0.85, 2900.0),
        "Table lamps" => (0.8, 2900.0),
        "Lanterns" => (0.7, 2500.0),
        _ => (1.15, 2950.0),
    };
    Some(LampConfig {
        enabled: true,
        intensity,
        warmth,
    })
}

/// Practical light source resolved from a placed furniture lamp.
#[derive(Clone, Debug)]
pub struct ResolvedLamp {
    pub position: Vec3,
    pub color: [f32; 3],
    /// Bevy PointLight luminous power in lumens.
    pub lumens: f32,
    /// Blender Cycles physical light power in Watts.
    pub watts: f32,
    pub radius: f32,
    pub range: f32,
}

/// Compute local bulb positions for a lamp fixture.
pub fn local_light_sources(item: &Furniture, entry: Option<&CatalogItem>) -> Vec<LightSource> {
    if let Some(e) = entry
        && !e.light_sources.is_empty()
    {
        return e.light_sources.clone();
    }
    if item.asset == "floor-lamp" {
        return vec![LightSource {
            local: [0.0, 0.86, 0.0],
            diameter: 0.08,
        }];
    }
    let category = entry.map_or("", |e| e.category.as_str());
    let local = match category {
        "Ceiling lights" => [0.0, 0.25, 0.0],
        "Candles" => [0.0, 0.94, 0.0],
        "Table lamps" => [0.0, 0.72, 0.0],
        "Wall lights" => [0.0, 0.62, 0.12],
        "Outdoor lighting" => [0.0, 0.86, 0.0],
        "Lanterns" => [0.0, 0.55, 0.0],
        _ => [0.0, 0.84, 0.0],
    };
    vec![LightSource {
        local,
        diameter: 0.07,
    }]
}

/// Resolve all currently turned-on practical lights in the project.
pub fn resolve_lamps(project: &Project, catalog: &Catalog, visible: usize) -> Vec<ResolvedLamp> {
    if !project.environment.lights_on {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (index, level) in project.levels().enumerate().take(visible) {
        let y = (project.elevation(index) - project.elevation(project.active)) as f32;
        for item in &level.furniture {
            let entry = catalog.get(&item.asset);
            let Some(cfg) = effective_lamp(item, entry) else {
                continue;
            };
            if !cfg.enabled || cfg.intensity <= 0.001 {
                continue;
            }
            let transform = item.transform();
            for mut lamp in fixture_lights(item, entry, cfg) {
                lamp.position = transform.transform_point(lamp.position) + Vec3::Y * y;
                out.push(lamp);
            }
        }
    }
    out
}

/// Bulb coordinates in the fixture's own local frame.
pub fn fixture_lights(
    item: &Furniture,
    entry: Option<&CatalogItem>,
    cfg: LampConfig,
) -> Vec<ResolvedLamp> {
    let mut out = Vec::new();
    let sources = local_light_sources(item, entry);
    let count = sources.len().max(1) as f32;
    let color = kelvin_to_srgb(cfg.warmth);
    let category = entry.map_or("", |e| e.category.as_str());
    let (base_watts, base_lumens, range) = match category {
        "Candles" => (15.0, 22_000.0, 4.5),
        "Ceiling lights" => (135.0, 260_000.0, 14.0),
        "Outdoor lighting" => (150.0, 300_000.0, 16.0),
        "Table lamps" => (68.0, 110_000.0, 8.5),
        "Wall lights" => (75.0, 125_000.0, 9.5),
        _ => (95.0, 175_000.0, 11.0),
    };
    for src in sources {
        let position = Vec3::from_array(src.local);
        out.push(ResolvedLamp {
            position,
            color,
            lumens: (base_lumens * cfg.intensity) / count,
            watts: (base_watts * cfg.intensity) / count,
            radius: src.diameter.clamp(0.03, 0.25) * 0.5,
            range: range * (0.75 + 0.25 * cfg.intensity),
        });
    }
    out
}

/// Heuristic identifying whether a part of a lamp mesh is its shade, bulb, glass, or diffuser
/// so we can make it warmly glow / transmit light when the lamp is ON.
pub fn is_lamp_glow_part(slot_name: &str, positions: &[[f32; 3]]) -> bool {
    let lower = slot_name.to_lowercase();
    if [
        "shade",
        "lining",
        "bulb",
        "bombeta",
        "tela",
        "cristal",
        "glass",
        "whitesop",
        "diffuser",
        "flame",
        "glow",
        "multilamps",
        "lamp_tile",
        "paper",
        "fabric",
        "light",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return true;
    }
    if [
        "iron", "metal", "wood", "base", "post", "stand", "cable", "cord", "negro", "black",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return false;
    }
    // Fallback: if part sits cleanly in the upper luminous zone of a lamp
    if positions.is_empty() {
        return false;
    }
    let min_y = positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let max_y = positions
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    min_y > 0.65 && max_y > 0.85
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_plans_and_templates_start_at_day_without_relighting_saved_plans() {
        let catalog = Catalog::default();
        let (_, day) = TIME_PRESETS
            .into_iter()
            .find(|(name, _)| *name == "Day")
            .unwrap();
        for plan in [
            Project::default(),
            catalog.example(),
            crate::samples::linden(&catalog),
        ] {
            assert_eq!(plan.environment.time_of_day, day, "{}", plan.name);
            assert_eq!(
                Project::from_json_bytes(&plan.to_json_bytes().unwrap()).unwrap(),
                plan
            );
        }

        let mut plan = Project::default();
        plan.environment.time_of_day = 19.25;
        assert_eq!(
            Project::from_json_bytes(&plan.to_json_bytes().unwrap()).unwrap(),
            plan
        );
        let mut old = serde_json::to_value(&plan).unwrap();
        old.as_object_mut().unwrap().remove("environment");
        assert_eq!(
            serde_json::from_value::<Project>(old)
                .unwrap()
                .environment
                .time_of_day,
            10.5
        );
    }

    #[test]
    fn solar_state_transitions_cleanly_between_day_golden_and_night() {
        let noon = SolarState::compute(13.0, -128.0, GroundStyle::Grass);
        let golden = SolarState::compute(18.5, -128.0, GroundStyle::Grass);
        let night = SolarState::compute(23.0, -128.0, GroundStyle::Grass);
        assert!(!noon.is_night && noon.elevation_deg > 45.0);
        assert!(!golden.is_night && golden.elevation_deg < noon.elevation_deg);
        assert!(golden.sun_color[0] > golden.sun_color[2]);
        assert!(night.is_night && night.elevation_deg < -10.0);
        assert!(night.ambient_brightness < noon.ambient_brightness * 0.2);
        assert!(night.cycles_exposure > noon.cycles_exposure);
    }

    #[test]
    fn kelvin_warmth_goes_from_warm_amber_to_cool_white() {
        let candle = kelvin_to_srgb(2000.0);
        let daylight = kelvin_to_srgb(6500.0);
        assert!(candle[0] > candle[1] && candle[1] > candle[2]);
        assert!((daylight[0] - daylight[2]).abs() < 0.08);
    }

    #[test]
    fn elm_apartment_floor_lamp_resolves_as_active_light_source() {
        let catalog = Catalog::default();
        let project = catalog.example();
        let lamps = resolve_lamps(&project, &catalog, 1);
        assert_eq!(lamps.len(), 1);
        let lamp = &lamps[0];
        assert!(lamp.position.y > 1.0 && lamp.position.y < 1.6);
        assert!(lamp.watts > 20.0 && lamp.lumens > 200.0);

        let mut dark = project.clone();
        dark.environment.lights_on = false;
        assert!(resolve_lamps(&dark, &catalog, 1).is_empty());
    }
}
