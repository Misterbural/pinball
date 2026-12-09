use crate::hardware::{AudioChannel, HardwareCommand};
use crate::math::{Quat, Vec3};
use crate::replay::TimestampedInput;
use crate::state::InputEvent;
use crate::SchemaError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn default_true() -> bool {
    true
}

fn default_one() -> f64 {
    1.0
}

fn default_one_u8() -> u8 {
    1
}

fn default_three_u8() -> u8 {
    3
}

fn default_four_u8() -> u8 {
    4
}

fn default_full_mask() -> u32 {
    0xFFFF_FFFF
}

fn default_width() -> f64 {
    crate::STANDARD_WIDTH_M
}

fn default_length() -> f64 {
    crate::STANDARD_LENGTH_M
}

fn default_slope_deg() -> f64 {
    crate::DEFAULT_SLOPE_DEG
}

fn default_glass_height() -> f64 {
    crate::DEFAULT_GLASS_HEIGHT_M
}

fn default_ball_radius() -> f64 {
    crate::BALL_RADIUS_M
}

fn default_ball_mass() -> f64 {
    crate::BALL_MASS_KG
}

fn default_unit_z() -> Vec3 {
    Vec3::UNIT_Z
}

fn default_playfield_mu() -> f64 {
    0.14
}

fn default_rolling_resistance() -> f64 {
    0.003
}

fn default_rubber_e0() -> f64 {
    0.72
}

fn default_rubber_k() -> f64 {
    0.14
}

fn default_sample_hz() -> f64 {
    240.0
}

fn default_banner_s() -> f64 {
    2.5
}

fn default_ball_save_s() -> f64 {
    10.0
}

fn default_tilt_warnings() -> u8 {
    2
}

fn default_tilt_bob_sensitivity() -> f64 {
    1.0
}

fn default_match_probability() -> f64 {
    0.10
}

fn default_ticks_per_rev() -> u32 {
    1
}

/// Complete data-driven definition of a pinball table (PI-1, NF-2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TablePackage {
    pub schema_version: u32,
    pub meta: TableMeta,
    pub dimensions: Dimensions,
    #[serde(default)]
    pub materials: Vec<MaterialDef>,
    #[serde(default)]
    pub colliders: Vec<ColliderDef>,
    #[serde(default)]
    pub mechanisms: Vec<MechanismDef>,
    #[serde(default)]
    pub wiring: WiringDef,
    #[serde(default)]
    pub rules: RulesDef,
    #[serde(default)]
    pub calibration: Option<CalibrationRecord>,
    #[serde(default)]
    pub assets: Option<TableAssetsDef>,
}

impl TablePackage {
    /// Parses a complete self-contained `TablePackage` JSON string purely in memory (WASM-safe).
    pub fn from_json_str(s: &str) -> Result<Self, SchemaError> {
        let pkg: Self = serde_json::from_str(s)?;
        pkg.migrate_to_latest()
    }

    /// Serializes this `TablePackage` to a single-file bundle JSON string.
    pub fn to_bundle_json(&self) -> Result<String, SchemaError> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Upgrades older supported schema versions to `CURRENT_SCHEMA_VERSION` and rejects unknown versions.
    pub fn migrate_to_latest(mut self) -> Result<Self, SchemaError> {
        if self.schema_version == 0 || self.schema_version > crate::CURRENT_SCHEMA_VERSION {
            return Err(SchemaError::UnsupportedSchemaVersion {
                found: self.schema_version,
                max_supported: crate::CURRENT_SCHEMA_VERSION,
            });
        }
        // Future migrations go here: while self.schema_version < CURRENT_SCHEMA_VERSION { ... }
        self.schema_version = crate::CURRENT_SCHEMA_VERSION;
        Ok(self)
    }

    /// Validates dimensions, ID uniqueness, and internal cross-references.
    pub fn validate(&self) -> Result<(), SchemaError> {
        if self.meta.id.trim().is_empty() {
            return Err(SchemaError::InvalidTable("meta.id must not be empty".into()));
        }
        if self.dimensions.width <= 0.0 || !self.dimensions.width.is_finite() {
            return Err(SchemaError::InvalidTable(
                "dimensions.width must be positive and finite".into(),
            ));
        }
        if self.dimensions.length <= 0.0 || !self.dimensions.length.is_finite() {
            return Err(SchemaError::InvalidTable(
                "dimensions.length must be positive and finite".into(),
            ));
        }
        if self.dimensions.glass_height <= 0.0 || !self.dimensions.glass_height.is_finite() {
            return Err(SchemaError::InvalidTable(
                "dimensions.glass_height must be positive and finite".into(),
            ));
        }
        if let Some(hm) = &self.dimensions.height_map {
            let expected = hm.cols.saturating_mul(hm.rows);
            if hm.heights_m.len() != expected {
                return Err(SchemaError::InvalidTable(format!(
                    "height_map heights_m length {} does not match cols*rows {}",
                    hm.heights_m.len(),
                    expected
                )));
            }
            if hm.cell_size_x <= 0.0 || hm.cell_size_y <= 0.0 {
                return Err(SchemaError::InvalidTable(
                    "height_map cell sizes must be positive".into(),
                ));
            }
        }

        let mut material_ids = BTreeSet::new();
        for mat in &self.materials {
            if !material_ids.insert(mat.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate material id '{}'",
                    mat.id
                )));
            }
            if mat.e0 < 0.0 || mat.k < 0.0 || mat.mu < 0.0 {
                return Err(SchemaError::InvalidTable(format!(
                    "material '{}' has negative physics parameter",
                    mat.id
                )));
            }
        }

        let mut switch_ids = BTreeSet::new();
        for sw in &self.wiring.switches {
            if !switch_ids.insert(sw.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate switch id '{}'",
                    sw.id
                )));
            }
        }

        let mut coil_ids = BTreeSet::new();
        for coil in &self.wiring.coils {
            if !coil_ids.insert(coil.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate coil id '{}'",
                    coil.id
                )));
            }
        }

        let mut lamp_ids = BTreeSet::new();
        for lamp in &self.wiring.lamps {
            if !lamp_ids.insert(lamp.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate lamp id '{}'",
                    lamp.id
                )));
            }
        }

        let mut motor_ids = BTreeSet::new();
        for motor in &self.wiring.motors {
            if !motor_ids.insert(motor.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate motor id '{}'",
                    motor.id
                )));
            }
        }

        let mut collider_ids = BTreeSet::new();
        for col in &self.colliders {
            if !collider_ids.insert(col.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate collider id '{}'",
                    col.id
                )));
            }
            if !material_ids.contains(col.material_id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "collider '{}' references unknown material '{}'",
                    col.id, col.material_id
                )));
            }
            if let Some(sw) = &col.switch_id {
                if !switch_ids.contains(sw.as_str()) {
                    return Err(SchemaError::InvalidTable(format!(
                        "collider '{}' references unknown switch '{}'",
                        col.id, sw
                    )));
                }
            }
        }

        let mut mech_ids = BTreeSet::new();
        for mech in &self.mechanisms {
            let id = mech.id();
            if !mech_ids.insert(id) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate mechanism id '{}'",
                    id
                )));
            }
            if let Some(mat_id) = mech.material_id() {
                if !material_ids.contains(mat_id) {
                    return Err(SchemaError::InvalidTable(format!(
                        "mechanism '{}' references unknown material '{}'",
                        id, mat_id
                    )));
                }
            }
            for sw_id in mech.referenced_switches() {
                if !switch_ids.contains(sw_id) {
                    return Err(SchemaError::InvalidTable(format!(
                        "mechanism '{}' references unknown switch '{}'",
                        id, sw_id
                    )));
                }
            }
            for coil_id in mech.referenced_coils() {
                if !coil_ids.contains(coil_id) {
                    return Err(SchemaError::InvalidTable(format!(
                        "mechanism '{}' references unknown coil '{}'",
                        id, coil_id
                    )));
                }
            }
            for motor_id in mech.referenced_motors() {
                if !motor_ids.contains(motor_id) {
                    return Err(SchemaError::InvalidTable(format!(
                        "mechanism '{}' references unknown motor '{}'",
                        id, motor_id
                    )));
                }
            }
        }

        let mut mode_ids = BTreeSet::new();
        for mode in &self.rules.modes {
            if !mode_ids.insert(mode.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate mode id '{}'",
                    mode.id
                )));
            }
        }

        let mut scenario_ids = BTreeSet::new();
        for sc in &self.rules.scenarios {
            if !scenario_ids.insert(sc.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate scenario id '{}'",
                    sc.id
                )));
            }
        }

        let mut drill_ids = BTreeSet::new();
        for drill in &self.rules.workshop_drills {
            if !drill_ids.insert(drill.id.as_str()) {
                return Err(SchemaError::InvalidTable(format!(
                    "duplicate workshop drill id '{}'",
                    drill.id
                )));
            }
        }

        Ok(())
    }

    /// Loads a table from a directory supporting both single-file (`table.json` / `bundle.json`)
    /// and modular split files (`table.json` manifest referencing `geometry.json`, `mechanisms.json`,
    /// `wiring.json`, `rules.json`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_dir(dir: &std::path::Path) -> Result<Self, SchemaError> {
        let table_path = dir.join("table.json");
        let bundle_path = dir.join("bundle.json");

        if !table_path.exists() {
            if bundle_path.exists() {
                let raw = std::fs::read_to_string(&bundle_path)?;
                return Self::from_json_str(&raw);
            }
            return Err(SchemaError::InvalidTable(format!(
                "neither table.json nor bundle.json exists in {}",
                dir.display()
            )));
        }

        let raw = std::fs::read_to_string(&table_path)?;
        let value: serde_json::Value = serde_json::from_str(&raw)?;

        // Detect modular manifest if `files` or `*_file` keys are present, or if inline sections
        // are omitted while split files exist alongside `table.json`.
        let is_manifest = value.get("files").is_some()
            || value.get("geometry_file").is_some()
            || value.get("mechanisms_file").is_some()
            || value.get("wiring_file").is_some()
            || value.get("rules_file").is_some()
            || (value.get("colliders").is_none() && dir.join("geometry.json").exists())
            || (value.get("mechanisms").is_none() && dir.join("mechanisms.json").exists())
            || (value.get("wiring").is_none() && dir.join("wiring.json").exists())
            || (value.get("rules").is_none() && dir.join("rules.json").exists());

        if !is_manifest {
            let pkg: Self = serde_json::from_value(value)?;
            return pkg.migrate_to_latest();
        }

        let manifest: TableManifest = serde_json::from_value(value)?;

        let geom_rel = manifest
            .files
            .as_ref()
            .and_then(|f| f.geometry.as_deref())
            .or(manifest.geometry_file.as_deref())
            .or_else(|| dir.join("geometry.json").exists().then_some("geometry.json"));

        let mech_rel = manifest
            .files
            .as_ref()
            .and_then(|f| f.mechanisms.as_deref())
            .or(manifest.mechanisms_file.as_deref())
            .or_else(|| {
                dir.join("mechanisms.json")
                    .exists()
                    .then_some("mechanisms.json")
            });

        let wiring_rel = manifest
            .files
            .as_ref()
            .and_then(|f| f.wiring.as_deref())
            .or(manifest.wiring_file.as_deref())
            .or_else(|| dir.join("wiring.json").exists().then_some("wiring.json"));

        let rules_rel = manifest
            .files
            .as_ref()
            .and_then(|f| f.rules.as_deref())
            .or(manifest.rules_file.as_deref())
            .or_else(|| dir.join("rules.json").exists().then_some("rules.json"));

        let mut dimensions = manifest.dimensions;
        let mut materials = manifest.materials;
        let mut colliders = manifest.colliders;

        if let Some(rel) = geom_rel {
            let geom_path = resolve_rel_path(dir, rel)?;
            let geom_raw = std::fs::read_to_string(&geom_path)?;
            let geom: GeometryFile = serde_json::from_str(&geom_raw)?;
            if dimensions.is_none() {
                dimensions = geom.dimensions;
            }
            if !geom.materials.is_empty() {
                materials = geom.materials;
            }
            if !geom.colliders.is_empty() {
                colliders = geom.colliders;
            }
        }

        let mechanisms = if let Some(rel) = mech_rel {
            let mech_path = resolve_rel_path(dir, rel)?;
            let mech_raw = std::fs::read_to_string(&mech_path)?;
            let parsed: MechanismsFile = serde_json::from_str(&mech_raw)?;
            parsed.into_vec()
        } else {
            manifest.mechanisms
        };

        let wiring = if let Some(rel) = wiring_rel {
            let wiring_path = resolve_rel_path(dir, rel)?;
            let wiring_raw = std::fs::read_to_string(&wiring_path)?;
            let parsed: WiringFile = serde_json::from_str(&wiring_raw)?;
            parsed.into_wiring()
        } else {
            manifest.wiring.unwrap_or_default()
        };

        let rules = if let Some(rel) = rules_rel {
            let rules_path = resolve_rel_path(dir, rel)?;
            let rules_raw = std::fs::read_to_string(&rules_path)?;
            let parsed: RulesFile = serde_json::from_str(&rules_raw)?;
            parsed.into_rules()
        } else {
            manifest.rules.unwrap_or_default()
        };

        let pkg = Self {
            schema_version: manifest.schema_version,
            meta: manifest.meta,
            dimensions: dimensions.unwrap_or_default(),
            materials,
            colliders,
            mechanisms,
            wiring,
            rules,
            calibration: manifest.calibration,
            assets: manifest.assets,
        };
        pkg.migrate_to_latest()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_rel_path(dir: &std::path::Path, rel: &str) -> Result<std::path::PathBuf, SchemaError> {
    let p = std::path::Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(SchemaError::InvalidTable(format!(
            "table manifest path '{}' must be relative without '..'",
            rel
        )));
    }
    Ok(dir.join(p))
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
struct TableManifestFiles {
    geometry: Option<String>,
    mechanisms: Option<String>,
    wiring: Option<String>,
    rules: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
struct TableManifest {
    schema_version: u32,
    meta: TableMeta,
    #[serde(default)]
    dimensions: Option<Dimensions>,
    #[serde(default)]
    materials: Vec<MaterialDef>,
    #[serde(default)]
    colliders: Vec<ColliderDef>,
    #[serde(default)]
    mechanisms: Vec<MechanismDef>,
    #[serde(default)]
    wiring: Option<WiringDef>,
    #[serde(default)]
    rules: Option<RulesDef>,
    #[serde(default)]
    calibration: Option<CalibrationRecord>,
    #[serde(default)]
    assets: Option<TableAssetsDef>,
    #[serde(default)]
    files: Option<TableManifestFiles>,
    #[serde(default)]
    geometry_file: Option<String>,
    #[serde(default)]
    mechanisms_file: Option<String>,
    #[serde(default)]
    wiring_file: Option<String>,
    #[serde(default)]
    rules_file: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
struct GeometryFile {
    #[serde(default)]
    dimensions: Option<Dimensions>,
    #[serde(default)]
    materials: Vec<MaterialDef>,
    #[serde(default)]
    colliders: Vec<ColliderDef>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MechanismsFile {
    Wrapped { mechanisms: Vec<MechanismDef> },
    Direct(Vec<MechanismDef>),
}

#[cfg(not(target_arch = "wasm32"))]
impl MechanismsFile {
    fn into_vec(self) -> Vec<MechanismDef> {
        match self {
            Self::Wrapped { mechanisms } => mechanisms,
            Self::Direct(v) => v,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum WiringFile {
    Wrapped { wiring: WiringDef },
    Direct(WiringDef),
}

#[cfg(not(target_arch = "wasm32"))]
impl WiringFile {
    fn into_wiring(self) -> WiringDef {
        match self {
            Self::Wrapped { wiring } => wiring,
            Self::Direct(w) => w,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RulesFile {
    Wrapped { rules: RulesDef },
    Direct(RulesDef),
}

#[cfg(not(target_arch = "wasm32"))]
impl RulesFile {
    fn into_rules(self) -> RulesDef {
        match self {
            Self::Wrapped { rules } => rules,
            Self::Direct(r) => r,
        }
    }
}

/// Descriptive table metadata (PI-1 .. PI-4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub is_showcase: bool,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub reference_code_version: String,
    #[serde(default)]
    pub legal_notice: String,
}

/// Playfield spatial dimensions and optional surface height map (PH-12, PH-13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dimensions {
    #[serde(default = "default_width")]
    pub width: f64,
    #[serde(default = "default_length")]
    pub length: f64,
    #[serde(default = "default_slope_deg")]
    pub slope_deg: f64,
    #[serde(default = "default_glass_height")]
    pub glass_height: f64,
    #[serde(default)]
    pub playfield_z: f64,
    #[serde(default)]
    pub height_map: Option<HeightMap>,
}

impl Default for Dimensions {
    fn default() -> Self {
        Self {
            width: crate::STANDARD_WIDTH_M,
            length: crate::STANDARD_LENGTH_M,
            slope_deg: crate::DEFAULT_SLOPE_DEG,
            glass_height: crate::DEFAULT_GLASS_HEIGHT_M,
            playfield_z: 0.0,
            height_map: None,
        }
    }
}

/// Optional micro-topography grid on the main playfield surface (PH-13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeightMap {
    pub origin_x: f64,
    pub origin_y: f64,
    pub cell_size_x: f64,
    pub cell_size_y: f64,
    pub cols: usize,
    pub rows: usize,
    pub heights_m: Vec<f64>,
}

impl HeightMap {
    /// Bilinearly samples height offset in meters at `(x, y)` (returns 0.0 outside grid).
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        if self.cols < 2 || self.rows < 2 || self.heights_m.len() != self.cols * self.rows {
            return 0.0;
        }
        let gx = (x - self.origin_x) / self.cell_size_x;
        let gy = (y - self.origin_y) / self.cell_size_y;
        if gx < 0.0 || gy < 0.0 || gx > (self.cols - 1) as f64 || gy > (self.rows - 1) as f64 {
            return 0.0;
        }
        let x0 = (gx.floor() as usize).min(self.cols - 2);
        let y0 = (gy.floor() as usize).min(self.rows - 2);
        let tx = gx - x0 as f64;
        let ty = gy - y0 as f64;
        let h00 = self.heights_m[y0 * self.cols + x0];
        let h10 = self.heights_m[y0 * self.cols + (x0 + 1)];
        let h01 = self.heights_m[(y0 + 1) * self.cols + x0];
        let h11 = self.heights_m[(y0 + 1) * self.cols + (x0 + 1)];
        let a = h00 + (h10 - h00) * tx;
        let b = h01 + (h11 - h01) * tx;
        a + (b - a) * ty
    }
}

/// Surface material classification for contact physics and audio synthesis (PH-8, AU-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceKind {
    Wood,
    Rubber,
    Metal,
    Plastic,
    Glass,
    Wireform,
}

/// Contact material parameters `e(v_n) = e0 / (1 + k * |v_n|)` and Coulomb friction `mu` (PH-8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialDef {
    pub id: String,
    pub e0: f64,
    pub k: f64,
    pub mu: f64,
    #[serde(default)]
    pub dispersion: f64,
    #[serde(default)]
    pub rolling_resistance: Option<f64>,
    pub surface_kind: SurfaceKind,
}

/// Semantic role of a collider for rendering and tooling hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ColliderRole {
    #[default]
    Wall,
    Playfield,
    Post,
    Guide,
    Rail,
    Ramp,
    Wireform,
    UpperPlayfield,
    Glass,
    Apron,
    Toy,
    Sensor,
    ShooterLane,
    Arch,
    Custom,
}

/// Exact geometric primitive or triangle mesh in playfield local coordinates (PH-4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ColliderShape {
    Plane {
        point: Vec3,
        normal: Vec3,
        #[serde(default)]
        bounds_min: Option<Vec3>,
        #[serde(default)]
        bounds_max: Option<Vec3>,
    },
    Box {
        center: Vec3,
        half_extents: Vec3,
        #[serde(default)]
        rotation: Quat,
    },
    Capsule {
        a: Vec3,
        b: Vec3,
        radius: f64,
    },
    Cylinder {
        base: Vec3,
        #[serde(default = "default_unit_z")]
        axis: Vec3,
        height: f64,
        radius: f64,
    },
    Disk {
        center: Vec3,
        normal: Vec3,
        radius: f64,
        #[serde(default)]
        thickness: f64,
    },
    TriangleMesh {
        vertices: Vec<Vec3>,
        indices: Vec<[u32; 3]>,
        #[serde(default)]
        double_sided: bool,
    },
    WireformRail {
        path_a: Vec<Vec3>,
        path_b: Vec<Vec3>,
        wire_radius: f64,
    },
}

/// Static collider or trigger volume on the playfield or upper playfield (PH-4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColliderDef {
    pub id: String,
    pub material_id: String,
    #[serde(default)]
    pub role: ColliderRole,
    #[serde(default)]
    pub color_hint: Option<[f32; 4]>,
    pub shape: ColliderShape,
    #[serde(default)]
    pub is_sensor: bool,
    #[serde(default)]
    pub switch_id: Option<String>,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default = "default_full_mask")]
    pub layer_mask: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlipperSide {
    Left,
    Right,
    UpperLeft,
    UpperRight,
    Mini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FlipperButtonBinding {
    Left,
    Right,
    ActionButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum KickerKind {
    #[default]
    Saucer,
    Scoop,
    Vuk,
    LaneKicker,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum CaptiveBallMode {
    Lane {
        start: Vec3,
        end: Vec3,
    },
    Pendulum {
        anchor: Vec3,
        length: f64,
        swing_axis: Vec3,
        max_angle_rad: f64,
    },
}

/// Data-driven mechanical element simulated from physical causes (MC-1 .. MC-24).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum MechanismDef {
    Flipper {
        id: String,
        side: FlipperSide,
        pivot: Vec3,
        length: f64,
        base_radius: f64,
        tip_radius: f64,
        height: f64,
        rest_angle_rad: f64,
        active_angle_rad: f64,
        inertia: f64,
        max_torque: f64,
        #[serde(default)]
        torque_curve: Vec<[f64; 2]>,
        return_spring_k: f64,
        damping: f64,
        stop_restitution: f64,
        stop_stiffness: f64,
        eos_angle_fraction: f64,
        material_id: String,
        coil_id: String,
        #[serde(default)]
        eos_switch_id: Option<String>,
        button_input: FlipperButtonBinding,
        #[serde(default)]
        hold_lock_max_s: Option<f64>,
        #[serde(default)]
        color_hint: Option<[f32; 4]>,
    },
    Slingshot {
        id: String,
        vertices: [Vec3; 3],
        kick_dir: Vec3,
        post_radius: f64,
        height: f64,
        deflection_threshold_m: f64,
        kick_impulse: f64,
        switch_delay_ms: f64,
        #[serde(default)]
        dispersion_rad: f64,
        material_id: String,
        switch_id: String,
        coil_id: String,
    },
    PopBumper {
        id: String,
        center: Vec3,
        radius: f64,
        height: f64,
        impulse_min: f64,
        impulse_max: f64,
        #[serde(default)]
        dispersion_rad: f64,
        #[serde(default)]
        impulse_threshold: f64,
        #[serde(default)]
        cooldown_ms: f64,
        material_id: String,
        switch_id: String,
        coil_id: String,
    },
    Kicker {
        id: String,
        pos: Vec3,
        capture_radius: f64,
        #[serde(default)]
        max_capture_speed: Option<f64>,
        hold_ms: f64,
        eject_vel: Vec3,
        #[serde(default)]
        dispersion_rad: f64,
        #[serde(default)]
        eject_speed_jitter: f64,
        #[serde(default)]
        kind: KickerKind,
        switch_id: String,
        coil_id: String,
    },
    DropPost {
        id: String,
        pos: Vec3,
        radius: f64,
        height: f64,
        travel_speed_mps: f64,
        #[serde(default)]
        initially_up: bool,
        material_id: String,
        coil_id: String,
        #[serde(default)]
        up_switch_id: Option<String>,
        #[serde(default)]
        down_switch_id: Option<String>,
    },
    StandupTarget {
        id: String,
        pos: Vec3,
        normal: Vec3,
        width: f64,
        height: f64,
        thickness: f64,
        impulse_threshold: f64,
        #[serde(default)]
        flex_stiffness: f64,
        material_id: String,
        switch_id: String,
    },
    DropTarget {
        id: String,
        pos: Vec3,
        normal: Vec3,
        width: f64,
        height: f64,
        thickness: f64,
        impulse_threshold: f64,
        #[serde(default)]
        bank_id: Option<String>,
        #[serde(default)]
        initially_dropped: bool,
        material_id: String,
        switch_id: String,
        reset_coil_id: String,
    },
    OpticalTarget {
        id: String,
        beam_start: Vec3,
        beam_end: Vec3,
        #[serde(default)]
        beam_radius: f64,
        #[serde(default)]
        rotation_speed_rad_s: f64,
        #[serde(default)]
        pivot: Option<Vec3>,
        #[serde(default)]
        collider_radius: Option<f64>,
        #[serde(default)]
        material_id: Option<String>,
        switch_id: String,
    },
    MotorizedTarget {
        id: String,
        #[serde(default)]
        path: Vec<Vec3>,
        axis: Vec3,
        half_extents: Vec3,
        speed_mps: f64,
        accel_mps2: f64,
        jam_force_threshold: f64,
        #[serde(default)]
        initial_position: f64,
        material_id: String,
        motor_id: String,
        #[serde(default)]
        low_switch_id: Option<String>,
        #[serde(default)]
        high_switch_id: Option<String>,
        #[serde(default)]
        hit_switch_id: Option<String>,
    },
    VerticalSpinner {
        id: String,
        pivot: Vec3,
        axis: Vec3,
        width: f64,
        height: f64,
        inertia: f64,
        pivot_friction: f64,
        material_id: String,
        switch_id: String,
    },
    HorizontalSpinner {
        id: String,
        center: Vec3,
        radius: f64,
        thickness: f64,
        inertia: f64,
        pivot_friction: f64,
        contact_mu: f64,
        #[serde(default = "default_ticks_per_rev")]
        ticks_per_rev: u32,
        material_id: String,
        switch_id: String,
    },
    OneWayGate {
        id: String,
        pivot: Vec3,
        width: f64,
        height: f64,
        allow_dir: Vec3,
        spring_k: f64,
        inertia: f64,
        material_id: String,
        #[serde(default)]
        switch_id: Option<String>,
    },
    Diverter {
        id: String,
        pivot: Vec3,
        length: f64,
        height: f64,
        thickness: f64,
        inactive_angle_rad: f64,
        active_angle_rad: f64,
        transition_ms: f64,
        material_id: String,
        coil_id: String,
        #[serde(default)]
        switch_id: Option<String>,
    },
    CaptiveBall {
        id: String,
        mode: CaptiveBallMode,
        #[serde(default = "default_ball_radius")]
        ball_radius: f64,
        #[serde(default = "default_ball_mass")]
        ball_mass: f64,
        restitution: f64,
        material_id: String,
        #[serde(default)]
        switch_id: Option<String>,
    },
    Plunger {
        id: String,
        pos: Vec3,
        dir: Vec3,
        max_pull_m: f64,
        spring_k: f64,
        tip_mass: f64,
        tip_radius: f64,
        damping: f64,
        #[serde(default)]
        noise_std: f64,
        material_id: String,
        #[serde(default)]
        shooter_lane_switch_id: Option<String>,
        #[serde(default)]
        auto_plunge_coil_id: Option<String>,
    },
    Trough {
        id: String,
        capacity: u8,
        drain_zone_min: Vec3,
        drain_zone_max: Vec3,
        eject_pos: Vec3,
        eject_vel: Vec3,
        eject_coil_id: String,
        #[serde(default)]
        jam_switch_id: Option<String>,
        #[serde(default)]
        slot_switch_ids: Vec<String>,
    },
    Magnet {
        id: String,
        pos: Vec3,
        radius: f64,
        max_force: f64,
        falloff_power: f64,
        coil_id: String,
        #[serde(default)]
        hold_center: bool,
    },
}

impl MechanismDef {
    pub fn id(&self) -> &str {
        match self {
            Self::Flipper { id, .. }
            | Self::Slingshot { id, .. }
            | Self::PopBumper { id, .. }
            | Self::Kicker { id, .. }
            | Self::DropPost { id, .. }
            | Self::StandupTarget { id, .. }
            | Self::DropTarget { id, .. }
            | Self::OpticalTarget { id, .. }
            | Self::MotorizedTarget { id, .. }
            | Self::VerticalSpinner { id, .. }
            | Self::HorizontalSpinner { id, .. }
            | Self::OneWayGate { id, .. }
            | Self::Diverter { id, .. }
            | Self::CaptiveBall { id, .. }
            | Self::Plunger { id, .. }
            | Self::Trough { id, .. }
            | Self::Magnet { id, .. } => id,
        }
    }

    pub fn material_id(&self) -> Option<&str> {
        match self {
            Self::Flipper { material_id, .. }
            | Self::Slingshot { material_id, .. }
            | Self::PopBumper { material_id, .. }
            | Self::DropPost { material_id, .. }
            | Self::StandupTarget { material_id, .. }
            | Self::DropTarget { material_id, .. }
            | Self::MotorizedTarget { material_id, .. }
            | Self::VerticalSpinner { material_id, .. }
            | Self::HorizontalSpinner { material_id, .. }
            | Self::OneWayGate { material_id, .. }
            | Self::Diverter { material_id, .. }
            | Self::CaptiveBall { material_id, .. }
            | Self::Plunger { material_id, .. } => Some(material_id),
            Self::OpticalTarget { material_id, .. } => material_id.as_deref(),
            Self::Kicker { .. } | Self::Trough { .. } | Self::Magnet { .. } => None,
        }
    }

    pub fn referenced_switches(&self) -> Vec<&str> {
        let mut out = Vec::new();
        match self {
            Self::Flipper { eos_switch_id, .. } => {
                if let Some(s) = eos_switch_id {
                    out.push(s.as_str());
                }
            }
            Self::Slingshot { switch_id, .. }
            | Self::PopBumper { switch_id, .. }
            | Self::Kicker { switch_id, .. }
            | Self::StandupTarget { switch_id, .. }
            | Self::DropTarget { switch_id, .. }
            | Self::OpticalTarget { switch_id, .. }
            | Self::VerticalSpinner { switch_id, .. }
            | Self::HorizontalSpinner { switch_id, .. } => out.push(switch_id.as_str()),
            Self::DropPost {
                up_switch_id,
                down_switch_id,
                ..
            } => {
                if let Some(s) = up_switch_id {
                    out.push(s.as_str());
                }
                if let Some(s) = down_switch_id {
                    out.push(s.as_str());
                }
            }
            Self::MotorizedTarget {
                low_switch_id,
                high_switch_id,
                hit_switch_id,
                ..
            } => {
                if let Some(s) = low_switch_id {
                    out.push(s.as_str());
                }
                if let Some(s) = high_switch_id {
                    out.push(s.as_str());
                }
                if let Some(s) = hit_switch_id {
                    out.push(s.as_str());
                }
            }
            Self::OneWayGate { switch_id, .. }
            | Self::Diverter { switch_id, .. }
            | Self::CaptiveBall { switch_id, .. } => {
                if let Some(s) = switch_id {
                    out.push(s.as_str());
                }
            }
            Self::Plunger {
                shooter_lane_switch_id,
                ..
            } => {
                if let Some(s) = shooter_lane_switch_id {
                    out.push(s.as_str());
                }
            }
            Self::Trough {
                jam_switch_id,
                slot_switch_ids,
                ..
            } => {
                if let Some(s) = jam_switch_id {
                    out.push(s.as_str());
                }
                for s in slot_switch_ids {
                    out.push(s.as_str());
                }
            }
            Self::Magnet { .. } => {}
        }
        out
    }

    pub fn referenced_coils(&self) -> Vec<&str> {
        let mut out = Vec::new();
        match self {
            Self::Flipper { coil_id, .. }
            | Self::Slingshot { coil_id, .. }
            | Self::PopBumper { coil_id, .. }
            | Self::Kicker { coil_id, .. }
            | Self::DropPost { coil_id, .. }
            | Self::Diverter { coil_id, .. }
            | Self::Magnet { coil_id, .. } => out.push(coil_id.as_str()),
            Self::DropTarget { reset_coil_id, .. } => out.push(reset_coil_id.as_str()),
            Self::Plunger {
                auto_plunge_coil_id,
                ..
            } => {
                if let Some(c) = auto_plunge_coil_id {
                    out.push(c.as_str());
                }
            }
            Self::Trough { eject_coil_id, .. } => out.push(eject_coil_id.as_str()),
            _ => {}
        }
        out
    }

    pub fn referenced_motors(&self) -> Vec<&str> {
        match self {
            Self::MotorizedTarget { motor_id, .. } => vec![motor_id.as_str()],
            _ => Vec::new(),
        }
    }
}

/// Complete switch/coil/lamp/motor/shaker wiring map (LM-1 .. LM-6).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WiringDef {
    #[serde(default)]
    pub switches: Vec<SwitchDef>,
    #[serde(default)]
    pub coils: Vec<CoilDef>,
    #[serde(default)]
    pub lamps: Vec<LampDef>,
    #[serde(default)]
    pub motors: Vec<MotorDef>,
    #[serde(default)]
    pub shaker: Option<ShakerDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchDef {
    pub id: String,
    pub number: u16,
    pub name: String,
    #[serde(default)]
    pub debounce_ms: f64,
    #[serde(default)]
    pub latency_ms: f64,
    #[serde(default)]
    pub normally_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoilDef {
    pub id: String,
    pub number: u16,
    pub name: String,
    pub pulse_ms: f64,
    pub hold_pwm: f64,
    pub max_force: f64,
    #[serde(default)]
    pub min_off_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LampKind {
    #[default]
    Insert,
    Gi,
    Flasher,
    Accent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LampDef {
    pub id: String,
    pub number: u16,
    pub name: String,
    pub pos: Vec3,
    pub kind: LampKind,
    #[serde(default)]
    pub rise_ms: f64,
    #[serde(default)]
    pub default_color: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotorDef {
    pub id: String,
    pub number: u16,
    pub name: String,
    pub max_speed: f64,
    pub max_force: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShakerDef {
    pub id: String,
    pub number: u16,
    pub name: String,
    pub max_amplitude: f64,
    pub frequency_hz: f64,
}

/// Complete data-driven rules, modes, light shows, drills, and scenarios (RG-1 .. RG-10, LM-7 .. LM-13).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RulesDef {
    #[serde(default)]
    pub general: GeneralRulesSettings,
    #[serde(default)]
    pub presets: Vec<RulePresetDef>,
    #[serde(default)]
    pub multipliers: Vec<MultiplierDef>,
    #[serde(default)]
    pub switch_events: Vec<SwitchEventMapping>,
    #[serde(default)]
    pub shots: Vec<ShotDef>,
    #[serde(default)]
    pub sequences: Vec<SequenceDef>,
    #[serde(default)]
    pub modes: Vec<ModeDef>,
    #[serde(default)]
    pub light_shows: Vec<LightShowDef>,
    #[serde(default)]
    pub multiballs: Vec<MultiballDef>,
    #[serde(default)]
    pub flip_lock: Option<FlipLockConfig>,
    #[serde(default)]
    pub video_modes: Vec<VideoModeConfig>,
    #[serde(default)]
    pub wizard_requirements: Vec<WizardRequirementDef>,
    #[serde(default)]
    pub workshop_drills: Vec<WorkshopDrillDef>,
    #[serde(default)]
    pub scenarios: Vec<ScenarioDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneralRulesSettings {
    #[serde(default = "default_three_u8")]
    pub balls_per_game: u8,
    #[serde(default = "default_four_u8")]
    pub max_players: u8,
    #[serde(default = "default_ball_save_s")]
    pub ball_save_s: f64,
    #[serde(default = "default_true")]
    pub extra_balls_enabled: bool,
    #[serde(default = "default_one_u8")]
    pub max_extra_balls_per_ball: u8,
    #[serde(default = "default_tilt_warnings")]
    pub tilt_warnings: u8,
    #[serde(default = "default_tilt_bob_sensitivity")]
    pub tilt_bob_sensitivity: f64,
    #[serde(default = "default_true")]
    pub match_feature_enabled: bool,
    #[serde(default = "default_match_probability")]
    pub match_probability: f64,
    #[serde(default)]
    pub bonus_base: u64,
}

impl Default for GeneralRulesSettings {
    fn default() -> Self {
        Self {
            balls_per_game: 3,
            max_players: 4,
            ball_save_s: 10.0,
            extra_balls_enabled: true,
            max_extra_balls_per_ball: 1,
            tilt_warnings: 2,
            tilt_bob_sensitivity: 1.0,
            match_feature_enabled: true,
            match_probability: 0.10,
            bonus_base: 50_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PresetOverrides {
    #[serde(default)]
    pub balls_per_game: Option<u8>,
    #[serde(default)]
    pub ball_save_s: Option<f64>,
    #[serde(default)]
    pub extra_balls_enabled: Option<bool>,
    #[serde(default)]
    pub tilt_warnings: Option<u8>,
    #[serde(default)]
    pub match_feature_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulePresetDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub is_tournament: bool,
    #[serde(default)]
    pub overrides: PresetOverrides,
}

/// Configurable score multiplier with persistence and exclusions (RG-5 .. RG-7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiplierDef {
    pub id: String,
    pub name: String,
    #[serde(default = "default_one")]
    pub initial_value: f64,
    #[serde(default = "default_one")]
    pub min_value: f64,
    pub max_value: f64,
    #[serde(default)]
    pub permanent_persistent_across_balls: bool,
    #[serde(default)]
    pub reset_on_ball_end: bool,
    #[serde(default)]
    pub reset_on_mode_fail: bool,
    #[serde(default)]
    pub temporary_duration_s: Option<f64>,
    #[serde(default)]
    pub excluded_modes: Vec<String>,
    #[serde(default)]
    pub excluded_scoring_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwitchEventMapping {
    pub switch_id: String,
    #[serde(default = "default_true")]
    pub on_close: bool,
    #[serde(default)]
    pub on_open: bool,
    pub event_name: String,
    #[serde(default)]
    pub min_interval_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShotDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub switches: Vec<String>,
    #[serde(default)]
    pub window_s: Option<f64>,
    #[serde(default)]
    pub cancel_switches: Vec<String>,
    pub event_name: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SequenceDef {
    pub id: String,
    pub name: String,
    pub steps: Vec<String>,
    #[serde(default)]
    pub window_s: Option<f64>,
    #[serde(default)]
    pub reset_on_miss: bool,
    pub event_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimerDef {
    pub id: String,
    pub duration_s: f64,
    #[serde(default = "default_true")]
    pub start_on_mode_start: bool,
    #[serde(default)]
    pub tick_event: Option<String>,
    pub expire_event: String,
    #[serde(default)]
    pub reset_events: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CounterDef {
    pub id: String,
    pub initial: f64,
    #[serde(default)]
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub drain_per_sec: Option<f64>,
    #[serde(default)]
    pub regen_per_sec: Option<f64>,
    #[serde(default)]
    pub persist_per_player: bool,
    #[serde(default)]
    pub on_zero_event: Option<String>,
    #[serde(default)]
    pub on_max_event: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RuleCondition {
    ModeActive {
        mode_id: String,
    },
    ModeInactive {
        mode_id: String,
    },
    StateIs {
        mode_id: String,
        machine_id: String,
        state: String,
    },
    FlagSet {
        flag: String,
    },
    FlagUnset {
        flag: String,
    },
    CounterAtLeast {
        counter_id: String,
        value: f64,
    },
    CounterAtMost {
        counter_id: String,
        value: f64,
    },
    BallsInPlayAtLeast {
        count: u8,
    },
    All {
        conditions: Vec<RuleCondition>,
    },
    Any {
        conditions: Vec<RuleCondition>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RuleAction {
    AddScore {
        points: u64,
        #[serde(default)]
        multiplier_ids: Vec<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    AddCounter {
        counter_id: String,
        delta: f64,
    },
    SetCounter {
        counter_id: String,
        value: f64,
    },
    SetFlag {
        flag: String,
        value: bool,
    },
    EmitEvent {
        event_name: String,
    },
    StartMode {
        mode_id: String,
    },
    StopMode {
        mode_id: String,
    },
    StartMultiball {
        multiball_id: String,
    },
    AddABall {
        multiball_id: String,
    },
    AwardExtraBall {
        #[serde(default = "default_one_u8")]
        count: u8,
    },
    AdjustMultiplier {
        multiplier_id: String,
        delta: f64,
        #[serde(default)]
        temporary_s: Option<f64>,
    },
    SetMultiplier {
        multiplier_id: String,
        value: f64,
    },
    StartLightShow {
        show_id: String,
    },
    StopLightShow {
        show_id: String,
    },
    DisplayBanner {
        title: String,
        #[serde(default)]
        subtitle: String,
        #[serde(default = "default_banner_s")]
        duration_s: f64,
    },
    Hardware {
        command: HardwareCommand,
    },
    StartVideoMode {
        video_mode_id: String,
    },
    ExtendBallSave {
        seconds: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateTransitionDef {
    pub from: String,
    pub event: String,
    #[serde(default)]
    pub condition: Option<RuleCondition>,
    pub to: String,
    #[serde(default)]
    pub actions: Vec<RuleAction>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateMachineDef {
    pub id: String,
    pub initial_state: String,
    #[serde(default)]
    pub states: Vec<String>,
    #[serde(default)]
    pub transitions: Vec<StateTransitionDef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleBindingDef {
    pub on_event: String,
    #[serde(default)]
    pub condition: Option<RuleCondition>,
    #[serde(default)]
    pub actions: Vec<RuleAction>,
    #[serde(default)]
    pub consume_event: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreRuleDef {
    pub on_event: String,
    pub base_points: u64,
    #[serde(default)]
    pub multiplier_ids: Vec<String>,
    #[serde(default)]
    pub counter_bonus_id: Option<String>,
    #[serde(default)]
    pub counter_bonus_points: u64,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeLightShowBinding {
    pub show_id: String,
    #[serde(default)]
    pub on_event: Option<String>,
    #[serde(default)]
    pub while_active: bool,
}

/// Stacked rule mode with priority, event masking, timers, counters, and state machines (LM-8, LM-9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeDef {
    pub id: String,
    pub name: String,
    pub priority: i32,
    #[serde(default)]
    pub start_events: Vec<String>,
    #[serde(default)]
    pub stop_events: Vec<String>,
    #[serde(default)]
    pub block_events: Vec<String>,
    #[serde(default)]
    pub persist_per_player: bool,
    #[serde(default)]
    pub timers: Vec<TimerDef>,
    #[serde(default)]
    pub counters: Vec<CounterDef>,
    #[serde(default)]
    pub state_machines: Vec<StateMachineDef>,
    #[serde(default)]
    pub rules: Vec<RuleBindingDef>,
    #[serde(default)]
    pub scoring: Vec<ScoreRuleDef>,
    #[serde(default)]
    pub light_shows: Vec<ModeLightShowBinding>,
    #[serde(default)]
    pub script: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LampStateTarget {
    pub lamp_id: String,
    pub color: [f32; 3],
    pub intensity: f32,
    #[serde(default)]
    pub fade_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightShowStep {
    pub time_s: f64,
    pub lamps: Vec<LampStateTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightShowDef {
    pub id: String,
    #[serde(default)]
    pub duration_s: f64,
    #[serde(default)]
    pub looping: bool,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub steps: Vec<LightShowStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiballDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub start_events: Vec<String>,
    pub ball_count: u8,
    #[serde(default)]
    pub ball_save_s: f64,
    #[serde(default)]
    pub add_a_ball_events: Vec<String>,
    #[serde(default = "default_one_u8")]
    pub end_at_ball_count: u8,
    #[serde(default)]
    pub end_event: Option<String>,
    #[serde(default)]
    pub auto_launch_delay_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlipLockConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub mechanism_id: String,
    #[serde(default)]
    pub trigger_input: String,
    pub max_hold_s: f64,
    #[serde(default)]
    pub cooldown_s: f64,
    #[serde(default)]
    pub require_ball_in_zone: bool,
    #[serde(default)]
    pub active_event: Option<String>,
    #[serde(default)]
    pub release_event: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoModeConfig {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub start_events: Vec<String>,
    pub duration_s: f64,
    pub lanes_or_width: u32,
    pub points_per_hit: u64,
    #[serde(default)]
    pub completion_bonus: u64,
    #[serde(default = "default_true")]
    pub pause_physical_coils: bool,
    #[serde(default)]
    pub end_event: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WizardRequirementDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub required_events_or_flags: Vec<String>,
    #[serde(default)]
    pub min_completions: BTreeMap<String, u32>,
    pub unlock_event: String,
    #[serde(default)]
    pub mode_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DrillTechnique {
    Cradle,
    DeadFlip,
    PostPass,
    TapPass,
    LiveCatch,
    DropCatch,
    NudgePass,
    BackhandShot,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkshopDrillDef {
    pub id: String,
    pub name: String,
    pub technique: DrillTechnique,
    #[serde(default)]
    pub description: String,
    pub ball_spawn_pos: Vec3,
    pub ball_spawn_vel: Vec3,
    #[serde(default)]
    pub ball_spawn_omega: Vec3,
    #[serde(default)]
    pub target_zone_min: Option<Vec3>,
    #[serde(default)]
    pub target_zone_max: Option<Vec3>,
    #[serde(default)]
    pub max_exit_speed_mps: Option<f64>,
    #[serde(default)]
    pub required_hold_s: f64,
    pub timeout_s: f64,
    #[serde(default)]
    pub success_switch_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ScenarioAction {
    Switch { switch_id: String, closed: bool },
    Input { input: InputEvent },
    WaitMs { ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioStep {
    #[serde(default)]
    pub dt_ms: u64,
    pub action: ScenarioAction,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ScenarioExpectations {
    #[serde(default)]
    pub min_score: Option<u64>,
    #[serde(default)]
    pub exact_score: Option<u64>,
    #[serde(default)]
    pub active_modes: Vec<String>,
    #[serde(default)]
    pub inactive_modes: Vec<String>,
    #[serde(default)]
    pub flags_set: Vec<String>,
    #[serde(default)]
    pub counters: BTreeMap<String, f64>,
    #[serde(default)]
    pub balls_in_play: Option<u8>,
    #[serde(default)]
    pub current_ball: Option<u8>,
    #[serde(default)]
    pub current_player: Option<u8>,
}

/// Scripted switch/input sequence test for rules verification (LM-13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tournament: bool,
    #[serde(default = "default_one_u8")]
    pub num_players: u8,
    #[serde(default)]
    pub steps: Vec<ScenarioStep>,
    #[serde(default)]
    pub expectations: ScenarioExpectations,
}

/// Optional calibration provenance record attached to a table package (AC-5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationRecord {
    pub calibrated_at: String,
    #[serde(default)]
    pub source_sha256: String,
    #[serde(default)]
    pub rubber_state: String,
    #[serde(default)]
    pub wax_level: f64,
    pub params: CalibrationParams,
}

/// Data-driven audio/visual asset manifest owned by the table package (PI-1, AU-5).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TableAssetsDef {
    #[serde(default)]
    pub audio_cues: Vec<AudioCueDef>,
    #[serde(default)]
    pub playfield_texture: Option<String>,
    #[serde(default)]
    pub backglass_texture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioCueDef {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub channel: AudioChannel,
    #[serde(default = "default_one")]
    pub gain: f64,
}

/// Physics parameters optimized by the calibration pipeline (`pinball-cli eval-trajectory`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CalibrationParams {
    #[serde(default = "default_slope_deg")]
    pub slope_deg: f64,
    #[serde(default = "default_playfield_mu")]
    pub playfield_mu: f64,
    #[serde(default = "default_rolling_resistance")]
    pub rolling_resistance: f64,
    #[serde(default = "default_rubber_e0")]
    pub rubber_e0: f64,
    #[serde(default = "default_rubber_k")]
    pub rubber_k: f64,
    #[serde(default = "default_one")]
    pub flipper_force_scale: f64,
}

impl Default for CalibrationParams {
    fn default() -> Self {
        Self {
            slope_deg: crate::DEFAULT_SLOPE_DEG,
            playfield_mu: default_playfield_mu(),
            rolling_resistance: default_rolling_resistance(),
            rubber_e0: default_rubber_e0(),
            rubber_k: default_rubber_k(),
            flipper_force_scale: 1.0,
        }
    }
}

/// Frozen CLI contract input (`shots.json`) for `pinball-cli eval-trajectory`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalTrajectoryRequest {
    #[serde(default)]
    pub seed: u64,
    pub shots: Vec<EvalShotSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalShotSpec {
    pub id: String,
    #[serde(with = "crate::math::vec3_array")]
    pub initial_pos: Vec3,
    #[serde(with = "crate::math::vec3_array")]
    pub initial_vel: Vec3,
    #[serde(default, with = "crate::math::vec3_array")]
    pub initial_omega: Vec3,
    pub duration_s: f64,
    #[serde(default = "default_sample_hz")]
    pub sample_hz: f64,
    #[serde(default)]
    pub inputs: Vec<TimestampedInput>,
}

/// Frozen CLI contract output (`out.json`) for `pinball-cli eval-trajectory`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalTrajectoryResult {
    pub shots: Vec<EvalShotResult>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalShotResult {
    pub id: String,
    pub samples: Vec<TrajectorySample>,
    #[serde(default)]
    pub switches: Vec<EvalSwitchHit>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrajectorySample {
    pub t: f64,
    #[serde(with = "crate::math::vec3_array")]
    pub pos: Vec3,
    #[serde(with = "crate::math::vec3_array")]
    pub vel: Vec3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalSwitchHit {
    pub t_us: u64,
    pub switch_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_action_hardware_roundtrip() {
        let action = RuleAction::Hardware {
            command: HardwareCommand::MotorMoveTo {
                motor_id: "motor_target".into(),
                target_pos: 0.75,
            },
        };

        let json = serde_json::to_string(&action).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let obj = value.as_object().unwrap();
        assert_eq!(obj.len(), 2);
        assert_eq!(value["type"], "Hardware");
        assert_eq!(value["command"]["type"], "MotorMoveTo");
        assert_eq!(value["command"]["motor_id"], "motor_target");
        assert_eq!(value["command"]["target_pos"], 0.75);

        let roundtrip: RuleAction = serde_json::from_str(&json).unwrap();
        assert_eq!(action, roundtrip);

        let from_literal: RuleAction = serde_json::from_str(
            r#"{"type":"Hardware","command":{"type":"MotorMoveTo","motor_id":"motor_target","target_pos":0.75}}"#,
        )
        .unwrap();
        assert_eq!(action, from_literal);
    }
}
