use crate::hardware::AudioEvent;
use crate::math::{Quat, Vec3};
use serde::{Deserialize, Serialize};

fn default_slope_deg() -> f64 {
    crate::DEFAULT_SLOPE_DEG
}

fn default_one() -> f64 {
    1.0
}

fn default_half() -> f64 {
    0.5
}

fn default_true() -> bool {
    true
}

/// Live machine condition / operator tuning parameters (UX-14, PH-16, RD-5).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MachineTuning {
    /// Playfield pitch angle in degrees (typically 6.0 .. 7.5).
    #[serde(default = "default_slope_deg")]
    pub slope_deg: f64,
    /// Rubber wear factor in [0.0, 1.0]: 0.0 = factory fresh, 1.0 = heavily worn.
    #[serde(default)]
    pub rubber_wear: f64,
    /// Flipper coil strength multiplier in [0.5, 1.5].
    #[serde(default = "default_one")]
    pub flipper_power: f64,
    /// Playfield wax level in [0.0, 1.0]: 0.0 = dry/slow, 1.0 = freshly waxed/fast.
    #[serde(default = "default_half")]
    pub wax_level: f64,
    /// Whether shaker motor pulses perturb the cabinet / playfield (PH-16).
    #[serde(default = "default_true")]
    pub shaker_perturbation: bool,
    /// Whether the playfield top glass collision plane is active.
    #[serde(default = "default_true")]
    pub glass_enabled: bool,
}

impl Default for MachineTuning {
    fn default() -> Self {
        Self {
            slope_deg: crate::DEFAULT_SLOPE_DEG,
            rubber_wear: 0.0,
            flipper_power: 1.0,
            wax_level: 0.5,
            shaker_perturbation: true,
            glass_enabled: true,
        }
    }
}

/// Player control inputs consumed directly by the 10 kHz simulation thread (UX-1 .. UX-3, RD-8).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum InputEvent {
    LeftFlipper(bool),
    RightFlipper(bool),
    ActionButton(bool),
    /// Normalized plunger pull position in [0.0, 1.0].
    PlungerPull(f64),
    PlungerRelease,
    /// Nudge impulse / force components (fx across playfield X, fy up playfield Y).
    Nudge {
        fx: f64,
        fy: f64,
    },
    Start,
    ExtraBall,
    ServiceKey,
    VideoLeft(bool),
    VideoRight(bool),
    VideoFire(bool),
}

/// Interactive debug, training, service, and replay commands (UX-8 .. UX-14, LM-6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SimCommand {
    PlaceBall {
        #[serde(default)]
        ball_index: Option<usize>,
        pos: Vec3,
        #[serde(default)]
        vel: Vec3,
        #[serde(default)]
        omega: Vec3,
    },
    LaunchBall {
        #[serde(default)]
        speed_mps: Option<f64>,
    },
    SetSlowMo {
        scale: f64,
    },
    SetPaused {
        paused: bool,
    },
    StepFrames {
        steps: u32,
    },
    StartMode {
        mode_id: String,
    },
    StartWorkshopDrill {
        drill_id: String,
    },
    UpdateTuning {
        tuning: MachineTuning,
    },
    ServiceFireCoil {
        coil_id: String,
        #[serde(default)]
        duration_ms: Option<f64>,
    },
    ServiceToggleLamp {
        lamp_id: String,
        #[serde(default)]
        on: Option<bool>,
        #[serde(default)]
        color: Option<[f32; 3]>,
    },
    ServiceTriggerSwitch {
        switch_id: String,
        closed: bool,
    },
    ExportReplay,
    ImportReplay {
        replay_json: String,
    },
    StartReplay,
    StopReplay,
    ResetBall,
    DrainBall {
        #[serde(default)]
        ball_index: Option<usize>,
    },
}

/// High-level game state reflected on the virtual display / LCD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GamePhase {
    #[default]
    Attract,
    InProgress,
    BallEnded,
    GameOver,
    VideoMode,
    ServiceMenu,
    Workshop,
}

/// State of a single simulated ball (PH-1, PH-2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BallSnapshot {
    pub id: u32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orientation: Quat,
    pub omega: Vec3,
    pub radius: f64,
    pub in_play: bool,
    #[serde(default)]
    pub slip_speed: f64,
}

/// State of a flipper rigid body (MC-1 .. MC-7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlipperSnapshot {
    pub id: String,
    pub angle_rad: f64,
    pub angular_vel: f64,
    pub active: bool,
    pub eos_tripped: bool,
    #[serde(default)]
    pub flip_lock_remaining_s: f64,
}

/// State of a playfield mechanism for rendering and telemetry (RD-6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MechanismSnapshot {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub pos_3d: Option<Vec3>,
    #[serde(default)]
    pub angle_rad: f64,
    #[serde(default)]
    pub velocity: f64,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub jammed: bool,
}

/// State of an illuminated RGB LED, GI strand, flasher, or accent light (LM-4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LampSnapshot {
    pub id: String,
    pub color: [f32; 3],
    pub intensity: f32,
}

/// State of a physical or optical switch (UX-13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchSnapshot {
    pub id: String,
    pub closed: bool,
    pub last_change_us: u64,
}

/// Cabinet mass-spring displacement, tilt pendulum, and shaker state (PH-14 .. PH-16).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CabinetSnapshot {
    pub offset: Vec3,
    pub vel: Vec3,
    pub tilt_bob_angle: [f64; 2],
    pub tilt_warnings: u8,
    pub tilted: bool,
    pub shaker_intensity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModeTimerSnapshot {
    pub mode_id: String,
    pub timer_id: String,
    pub remaining_s: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CounterSnapshot {
    pub id: String,
    pub value: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoTargetSnapshot {
    pub id: u32,
    pub lane_or_x: f64,
    pub y: f64,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoModeSnapshot {
    pub active: bool,
    pub title: String,
    pub score: u64,
    pub time_remaining_s: f64,
    pub player_x: f64,
    #[serde(default)]
    pub targets: Vec<VideoTargetSnapshot>,
}

/// State rendered to the dedicated game LCD window or backglass display (RD-7, UX-5).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LcdSnapshot {
    pub game_state: GamePhase,
    pub current_player: u8,
    pub num_players: u8,
    pub current_ball: u8,
    pub balls_per_game: u8,
    pub scores: Vec<u64>,
    #[serde(default)]
    pub active_modes: Vec<String>,
    #[serde(default)]
    pub banner_title: String,
    #[serde(default)]
    pub banner_subtitle: String,
    #[serde(default)]
    pub ball_save_remaining_s: f64,
    #[serde(default)]
    pub mode_timers: Vec<ModeTimerSnapshot>,
    #[serde(default)]
    pub counters: Vec<CounterSnapshot>,
    #[serde(default)]
    pub video_mode: Option<VideoModeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContactDebug {
    pub ball_id: u32,
    pub collider_id: String,
    pub point: Vec3,
    pub normal: Vec3,
    pub normal_impulse: f64,
    pub tangent_impulse: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpulseDebug {
    pub pos: Vec3,
    pub impulse: Vec3,
}

/// Physics diagnostic overlay data (UX-12).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DebugSnapshot {
    #[serde(default)]
    pub contacts: Vec<ContactDebug>,
    #[serde(default)]
    pub impulses: Vec<ImpulseDebug>,
    #[serde(default)]
    pub trajectory_preview: Vec<Vec3>,
    #[serde(default)]
    pub active_coils: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DrillStatus {
    #[default]
    Ready,
    Running,
    Passed,
    Failed,
}

/// Progress telemetry for guided technique workshop drills (UX-9).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorkshopSnapshot {
    pub drill_id: String,
    pub attempts: u32,
    pub successes: u32,
    pub success_rate: f64,
    pub status: DrillStatus,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state")]
pub enum ReplayStatus {
    #[default]
    Idle,
    Recording {
        event_count: usize,
    },
    Playing {
        current_tick: u64,
        total_ticks: u64,
    },
}

/// Hardware or mechanism jam fault alert (MC-23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultAlert {
    pub mechanism_id: String,
    pub message: String,
    pub time_us: u64,
}

/// Complete interpolated state snapshot exported to presentation and audio consumers (PH-2, AR-1).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FrameSnapshot {
    pub tick: u64,
    pub time_us: u64,
    pub interp_alpha: f64,
    pub balls: Vec<BallSnapshot>,
    pub flippers: Vec<FlipperSnapshot>,
    pub mechanisms: Vec<MechanismSnapshot>,
    pub lamps: Vec<LampSnapshot>,
    pub switches: Vec<SwitchSnapshot>,
    pub cabinet: CabinetSnapshot,
    pub lcd: LcdSnapshot,
    pub debug: DebugSnapshot,
    pub audio_events: Vec<AudioEvent>,
    #[serde(default)]
    pub workshop: Option<WorkshopSnapshot>,
    #[serde(default)]
    pub replay_state: ReplayStatus,
    #[serde(default)]
    pub fault_alerts: Vec<FaultAlert>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default = "default_one")]
    pub slow_mo_scale: f64,
    #[serde(default)]
    pub state_hash: u64,
}
