use crate::math::Vec3;
use crate::table::SurfaceKind;
use serde::{Deserialize, Serialize};

fn default_one() -> f64 {
    1.0
}

fn default_one_f32() -> f32 {
    1.0
}

fn default_one_u8() -> u8 {
    1
}

fn default_true() -> bool {
    true
}

/// Physical switch transition reported by virtual hardware to the rules engine (LM-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchEvent {
    pub tick: u64,
    pub time_us: u64,
    pub switch_id: String,
    pub closed: bool,
}

/// Audio mixing bus / channel (AU-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AudioChannel {
    #[default]
    Mechanical,
    Music,
    Voice,
    Sfx,
}

/// Classification of an audio event emitted by physics or rules (AU-1 .. AU-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioEventKind {
    Impact,
    Roll,
    Mechanism,
    Coil,
    Switch,
    Cue,
    StopCue,
}

/// Spatialized audio event sent lock-free to the audio thread (AR-1, AU-1 .. AU-5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEvent {
    pub kind: AudioEventKind,
    #[serde(default)]
    pub surface: Option<SurfaceKind>,
    pub pos: Vec3,
    #[serde(default)]
    pub impulse: f64,
    #[serde(default)]
    pub speed: f64,
    #[serde(default)]
    pub cue_id: Option<String>,
    #[serde(default)]
    pub channel: AudioChannel,
}

/// Command sent from the rules engine (or service test menu) to virtual hardware drivers (LM-2 .. LM-5).
///
/// The rules engine never reads or mutates ball state directly; all physical effects cross this boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HardwareCommand {
    CoilPulse {
        coil_id: String,
        duration_ms: f64,
        #[serde(default = "default_one")]
        power: f64,
    },
    CoilHold {
        coil_id: String,
        pwm: f64,
    },
    CoilRelease {
        coil_id: String,
    },
    DropTargetReset {
        #[serde(default)]
        bank_id: Option<String>,
        #[serde(default)]
        target_ids: Vec<String>,
    },
    DropPostSet {
        mechanism_id: String,
        up: bool,
    },
    MotorMoveTo {
        motor_id: String,
        target_pos: f64,
    },
    LampSet {
        lamp_id: String,
        color: [f32; 3],
        intensity: f32,
        #[serde(default)]
        fade_ms: f64,
    },
    ShakerPulse {
        duration_ms: f64,
        intensity: f64,
    },
    FlippersEnable {
        enabled: bool,
    },
    LaunchBall {
        #[serde(default)]
        trough_id: Option<String>,
        #[serde(default = "default_true")]
        auto_plunge: bool,
    },
    KickTrough {
        trough_id: String,
        #[serde(default = "default_one_u8")]
        count: u8,
    },
    AudioTrigger {
        cue_id: String,
        #[serde(default)]
        channel: AudioChannel,
        #[serde(default = "default_one_f32")]
        gain: f32,
        #[serde(default)]
        loop_sound: bool,
    },
}
