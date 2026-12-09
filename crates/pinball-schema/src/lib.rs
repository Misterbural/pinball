pub mod hardware;
pub mod math;
pub mod replay;
pub mod state;
pub mod table;

use core::fmt;

pub use hardware::{AudioChannel, AudioEvent, AudioEventKind, HardwareCommand, SwitchEvent};
pub use math::{Quat, Vec3};
pub use replay::{ReplayLog, TimestampedInput};
pub use state::{
    BallSnapshot, CabinetSnapshot, ContactDebug, CounterSnapshot, DebugSnapshot, DrillStatus,
    FaultAlert, FlipperSnapshot, FrameSnapshot, GamePhase, ImpulseDebug, InputEvent, LampSnapshot,
    LcdSnapshot, MachineTuning, MechanismSnapshot, ModeTimerSnapshot, ReplayStatus, SimCommand,
    SwitchSnapshot, VideoModeSnapshot, VideoTargetSnapshot, WorkshopSnapshot,
};
pub use table::{
    CalibrationParams, CalibrationRecord, CaptiveBallMode, CoilDef, ColliderDef, ColliderRole,
    ColliderShape, CounterDef, Dimensions, DrillTechnique, EvalShotResult, EvalShotSpec,
    EvalSwitchHit, EvalTrajectoryRequest, EvalTrajectoryResult, FlipLockConfig,
    FlipperButtonBinding, FlipperSide, GeneralRulesSettings, HeightMap, KickerKind, LampDef,
    LampKind, LampStateTarget, LightShowDef, LightShowStep, MaterialDef, MechanismDef, ModeDef,
    ModeLightShowBinding, MotorDef, MultiballDef, MultiplierDef, PresetOverrides, RuleAction,
    RuleBindingDef, RuleCondition, RulePresetDef, RulesDef, ScenarioAction, ScenarioDef,
    ScenarioExpectations, ScenarioStep, ScoreRuleDef, SequenceDef, ShakerDef, ShotDef,
    StateMachineDef, StateTransitionDef, SurfaceKind, SwitchDef, SwitchEventMapping,
    TableAssetsDef, TableMeta, TablePackage, TimerDef, TrajectorySample, VideoModeConfig,
    WiringDef, WizardRequirementDef, WorkshopDrillDef,
};

/// Current table and replay schema version.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Fixed simulation timestep in seconds (`100 µs` = 10 kHz).
pub const DT_SECONDS: f64 = 0.0001;

/// Fixed simulation timestep in microseconds.
pub const DT_MICROSECONDS: u64 = 100;

/// Simulation tick rate in Hz.
pub const SIM_HZ: u64 = 10_000;

/// Canonical standard playfield width in meters (20.25").
pub const STANDARD_WIDTH_M: f64 = 0.51435;

/// Canonical standard playfield length in meters (42").
pub const STANDARD_LENGTH_M: f64 = 1.0668;

/// Shooter lane X bounds in meters.
pub const SHOOTER_LANE_X_MIN_M: f64 = 0.470;
pub const SHOOTER_LANE_X_MAX_M: f64 = 0.514;

/// Default playfield pitch angle in degrees.
pub const DEFAULT_SLOPE_DEG: f64 = 6.5;

/// Default glass clearance height above playfield wood surface (`z = 0.0`) in meters.
pub const DEFAULT_GLASS_HEIGHT_M: f64 = 0.165;

/// Standard gravitational acceleration in m/s^2.
pub const GRAVITY_MPS2: f64 = 9.80665;

/// Pinball sphere diameter in meters (`27.0 mm`).
pub const BALL_DIAMETER_M: f64 = 0.027;

/// Pinball sphere radius in meters (`13.5 mm`).
pub const BALL_RADIUS_M: f64 = 0.0135;

/// Pinball sphere mass in kilograms (`80 g`).
pub const BALL_MASS_KG: f64 = 0.080;

/// Solid sphere moment of inertia `I = 0.4 * m * r^2 = 5.832e-6 kg*m^2`.
pub const BALL_INERTIA_KG_M2: f64 = 0.4 * BALL_MASS_KG * BALL_RADIUS_M * BALL_RADIUS_M;

/// Standard sea-level air density in kg/m^3.
pub const AIR_DENSITY_KG_M3: f64 = 1.225;

/// Aerodynamic drag coefficient for a smooth sphere.
pub const BALL_DRAG_CD: f64 = 0.47;

/// Computes gravity vector in the playfield local frame for a given slope angle in degrees.
#[inline]
pub fn gravity_for_slope_deg(slope_deg: f64) -> Vec3 {
    let theta = slope_deg.to_radians();
    Vec3::new(
        0.0,
        -GRAVITY_MPS2 * theta.sin(),
        -GRAVITY_MPS2 * theta.cos(),
    )
}

/// Converts a playfield-local position `(px, py, pz)` into Three.js / Godot right-handed 3D
/// coordinates (`X_3d = px - W/2`, `Y_3d = pz`, `Z_3d = L/2 - py`, `det = +1`).
#[inline]
pub fn playfield_to_3d(p: Vec3, width: f64, length: f64) -> Vec3 {
    Vec3::new(p.x - 0.5 * width, p.z, 0.5 * length - p.y)
}

/// Converts a Three.js / Godot right-handed 3D coordinate back to playfield-local coordinates.
#[inline]
pub fn three_d_to_playfield(p_3d: Vec3, width: f64, length: f64) -> Vec3 {
    Vec3::new(p_3d.x + 0.5 * width, 0.5 * length - p_3d.z, p_3d.y)
}

/// Errors produced while parsing, migrating, loading, or validating schemas.
#[derive(Debug)]
pub enum SchemaError {
    Json(serde_json::Error),
    #[cfg(not(target_arch = "wasm32"))]
    Io(std::io::Error),
    UnsupportedSchemaVersion {
        found: u32,
        max_supported: u32,
    },
    InvalidTable(String),
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(err) => write!(f, "JSON error: {err}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::UnsupportedSchemaVersion {
                found,
                max_supported,
            } => write!(
                f,
                "unsupported schema_version {found} (supported: 1..={max_supported})"
            ),
            Self::InvalidTable(msg) => write!(f, "invalid table schema: {msg}"),
        }
    }
}

impl std::error::Error for SchemaError {}

impl From<serde_json::Error> for SchemaError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<std::io::Error> for SchemaError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
