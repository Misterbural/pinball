use pinball_schema::{
    InputEvent, MachineTuning, ReplayLog, ReplayStatus, SchemaError, TimestampedInput,
    CURRENT_SCHEMA_VERSION, DT_MICROSECONDS,
};

/// Deterministic input recorder producing exportable `ReplayLog` files (PH-3, UX-11).
#[derive(Debug, Clone)]
pub struct ReplayRecorder {
    table_id: String,
    seed: u64,
    tuning: MachineTuning,
    tournament: bool,
    num_players: u8,
    inputs: Vec<TimestampedInput>,
    recording: bool,
}

impl ReplayRecorder {
    pub fn new(
        table_id: impl Into<String>,
        seed: u64,
        tuning: MachineTuning,
        tournament: bool,
        num_players: u8,
    ) -> Self {
        Self {
            table_id: table_id.into(),
            seed,
            tuning,
            tournament,
            num_players,
            inputs: Vec::new(),
            recording: false,
        }
    }

    pub fn start(&mut self) {
        self.inputs.clear();
        self.recording = true;
    }

    pub fn stop(&mut self) {
        self.recording = false;
    }

    #[inline]
    pub fn is_recording(&self) -> bool {
        self.recording
    }

    pub fn reset_metadata(
        &mut self,
        table_id: impl Into<String>,
        seed: u64,
        tuning: MachineTuning,
        tournament: bool,
        num_players: u8,
    ) {
        self.table_id = table_id.into();
        self.seed = seed;
        self.tuning = tuning;
        self.tournament = tournament;
        self.num_players = num_players;
        self.inputs.clear();
    }

    #[inline]
    pub fn record_input(&mut self, tick: u64, time_us: u64, input: InputEvent) {
        if self.recording {
            self.inputs.push(TimestampedInput {
                tick,
                time_us,
                input,
            });
        }
    }

    #[inline]
    pub fn event_count(&self) -> usize {
        self.inputs.len()
    }

    pub fn build_log(&self, final_state_hash: u64) -> ReplayLog {
        ReplayLog {
            schema_version: CURRENT_SCHEMA_VERSION,
            table_id: self.table_id.clone(),
            seed: self.seed,
            tuning: self.tuning,
            tournament: self.tournament,
            num_players: self.num_players,
            inputs: self.inputs.clone(),
            final_state_hash,
        }
    }

    pub fn export_json(&self, final_state_hash: u64) -> Result<String, SchemaError> {
        self.build_log(final_state_hash).to_json_string()
    }

    pub fn status(&self) -> ReplayStatus {
        if self.recording {
            ReplayStatus::Recording {
                event_count: self.inputs.len(),
            }
        } else {
            ReplayStatus::Idle
        }
    }
}

/// Deterministic tick-accurate `ReplayLog` player (PH-3, UX-11).
#[derive(Debug, Clone)]
pub struct ReplayPlayer {
    log: ReplayLog,
    cursor: usize,
    playing: bool,
    total_ticks: u64,
}

impl ReplayPlayer {
    pub fn from_log(mut log: ReplayLog) -> Self {
        log.inputs.sort_by_key(|e| (e.tick, e.time_us));
        let total_ticks = log
            .inputs
            .last()
            .map(|e| e.tick.max(e.time_us / DT_MICROSECONDS))
            .unwrap_or(0);
        Self {
            log,
            cursor: 0,
            playing: false,
            total_ticks,
        }
    }

    pub fn from_json_str(json: &str) -> Result<Self, SchemaError> {
        let log = ReplayLog::from_json_str(json)?;
        Ok(Self::from_log(log))
    }

    pub fn start(&mut self) {
        self.cursor = 0;
        self.playing = true;
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    #[inline]
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    #[inline]
    pub fn log(&self) -> &ReplayLog {
        &self.log
    }

    #[inline]
    pub fn total_ticks(&self) -> u64 {
        self.total_ticks
    }

    #[inline]
    pub fn is_finished(&self) -> bool {
        self.cursor >= self.log.inputs.len()
    }

    /// Appends all recorded inputs scheduled for `tick` into `out` without allocating when idle.
    #[inline]
    pub fn collect_inputs_for_tick(&mut self, tick: u64, out: &mut Vec<InputEvent>) {
        if !self.playing {
            return;
        }
        while self.cursor < self.log.inputs.len() {
            let entry = &self.log.inputs[self.cursor];
            let entry_tick = if entry.tick > 0 || entry.time_us == 0 {
                entry.tick
            } else {
                entry.time_us / DT_MICROSECONDS
            };
            if entry_tick <= tick {
                out.push(entry.input);
                self.cursor += 1;
            } else {
                break;
            }
        }
    }

    pub fn verify_final_hash(&self, actual_hash: u64) -> bool {
        self.log.final_state_hash == 0 || self.log.final_state_hash == actual_hash
    }

    pub fn status(&self, current_tick: u64) -> ReplayStatus {
        if self.playing {
            ReplayStatus::Playing {
                current_tick,
                total_ticks: self.total_ticks,
            }
        } else {
            ReplayStatus::Idle
        }
    }
}
