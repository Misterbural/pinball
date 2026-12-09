use crate::state::{InputEvent, MachineTuning};
use crate::SchemaError;
use serde::{Deserialize, Serialize};

fn default_schema_version() -> u32 {
    crate::CURRENT_SCHEMA_VERSION
}

fn default_num_players() -> u8 {
    1
}

/// A deterministic, tick-accurate player input event recorded for replay (PH-3, UX-11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimestampedInput {
    pub tick: u64,
    pub time_us: u64,
    pub input: InputEvent,
}

/// Exportable deterministic game replay log (PH-3, UX-11, NF-4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayLog {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub table_id: String,
    pub seed: u64,
    #[serde(default)]
    pub tuning: MachineTuning,
    #[serde(default)]
    pub tournament: bool,
    #[serde(default = "default_num_players")]
    pub num_players: u8,
    pub inputs: Vec<TimestampedInput>,
    #[serde(default)]
    pub final_state_hash: u64,
}

impl ReplayLog {
    pub fn from_json_str(s: &str) -> Result<Self, SchemaError> {
        let log: Self = serde_json::from_str(s)?;
        if log.schema_version == 0 || log.schema_version > crate::CURRENT_SCHEMA_VERSION {
            return Err(SchemaError::UnsupportedSchemaVersion {
                found: log.schema_version,
                max_supported: crate::CURRENT_SCHEMA_VERSION,
            });
        }
        Ok(log)
    }

    pub fn to_json_string(&self) -> Result<String, SchemaError> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}
