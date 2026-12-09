use pinball_schema::{InputEvent, SwitchEvent, CURRENT_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Origin classification for a logical game event on the rules event bus (`LM-7`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventSource {
    Switch(String),
    Shot(String),
    Sequence(String),
    Timer { mode_id: String, timer_id: String },
    Counter { mode_id: String, counter_id: String },
    ModeAction(String),
    System,
    Wizard(String),
    VideoMode(String),
    FlipLock,
    Multiball(String),
    Script(String),
}

/// Logical event circulating through the rules engine (`LM-7`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEvent {
    pub time_us: u64,
    pub name: String,
    pub source: EventSource,
}

impl GameEvent {
    pub fn new(time_us: u64, name: impl Into<String>, source: EventSource) -> Self {
        Self {
            time_us,
            name: name.into(),
            source,
        }
    }
}

/// Deterministic FIFO event bus used during a simulation step (`LM-7`).
#[derive(Debug, Clone, Default)]
pub struct EventBus {
    queue: VecDeque<GameEvent>,
}

impl EventBus {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
        }
    }

    pub fn push(&mut self, event: GameEvent) {
        self.queue.push_back(event);
    }

    pub fn pop_front(&mut self) -> Option<GameEvent> {
        self.queue.pop_front()
    }

    pub fn clear(&mut self) {
        self.queue.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }
}

/// Input or deterministic output entry recorded in the switch/game event journal (`LM-11`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum JournalPayload {
    StartGame {
        num_players: u8,
        tournament: bool,
    },
    Switch(SwitchEvent),
    Input(InputEvent),
    Tick {
        dt_us: u64,
    },
    TriggerEvent {
        event_name: String,
    },
    StartMode {
        mode_id: String,
    },
    StopMode {
        mode_id: String,
    },
    BallDrained,
    TiltWarning,
    Tilted,
    EmittedEvent(GameEvent),
    ModeChanged {
        mode_id: String,
        active: bool,
    },
    ScoreChanged {
        player: u8,
        score: u64,
    },
    BallChanged {
        player: u8,
        ball: u8,
        balls_in_play: u8,
    },
}

impl JournalPayload {
    pub fn is_input(&self) -> bool {
        matches!(
            self,
            Self::StartGame { .. }
                | Self::Switch(_)
                | Self::Input(_)
                | Self::Tick { .. }
                | Self::TriggerEvent { .. }
                | Self::StartMode { .. }
                | Self::StopMode { .. }
                | Self::BallDrained
                | Self::TiltWarning
                | Self::Tilted
        )
    }
}

/// Timestamped entry in the headless rules event journal (`LM-11`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub seq: u64,
    pub time_us: u64,
    pub payload: JournalPayload,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

/// Deterministic switch and game event journal replayable without physics or rendering (`LM-11`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventJournal {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub table_id: String,
    pub entries: Vec<JournalEntry>,
    #[serde(default = "default_true")]
    pub record_enabled: bool,
    #[serde(skip)]
    next_seq: u64,
}

impl EventJournal {
    pub fn new(table_id: impl Into<String>) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            table_id: table_id.into(),
            entries: Vec::new(),
            record_enabled: true,
            next_seq: 1,
        }
    }

    pub fn record(&mut self, time_us: u64, payload: JournalPayload) {
        if !self.record_enabled {
            return;
        }
        // Coalesce consecutive Tick entries with identical dt/adjacent time to keep journals compact
        // while preserving exact cumulative elapsed microseconds.
        if let JournalPayload::Tick { dt_us } = payload {
            if let Some(last) = self.entries.last_mut() {
                if let JournalPayload::Tick { dt_us: prev_dt } = &mut last.payload {
                    *prev_dt = prev_dt.saturating_add(dt_us);
                    last.time_us = time_us;
                    return;
                }
            }
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        self.entries.push(JournalEntry {
            seq,
            time_us,
            payload,
        });
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.next_seq = 1;
    }

    pub fn input_entries(&self) -> impl Iterator<Item = &JournalEntry> {
        self.entries.iter().filter(|e| e.payload.is_input())
    }

    pub fn emitted_events(&self) -> Vec<GameEvent> {
        self.entries
            .iter()
            .filter_map(|e| match &e.payload {
                JournalPayload::EmittedEvent(ev) => Some(ev.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn emitted_event_names(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| match &e.payload {
                JournalPayload::EmittedEvent(ev) => Some(ev.name.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn score_history(&self) -> Vec<(u8, u64)> {
        self.entries
            .iter()
            .filter_map(|e| match &e.payload {
                JournalPayload::ScoreChanged { player, score } => Some((*player, *score)),
                _ => None,
            })
            .collect()
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json_str(s: &str) -> Result<Self, serde_json::Error> {
        let mut journal: Self = serde_json::from_str(s)?;
        journal.next_seq = journal.entries.last().map_or(1, |e| e.seq.saturating_add(1));
        Ok(journal)
    }
}

/// Verification result returned when replaying an `EventJournal` headless through `RulesEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayVerification {
    pub exact_match: bool,
    pub final_scores: Vec<u64>,
    pub active_modes: Vec<String>,
    pub replayed_state_hash: u64,
    pub event_mismatches: Vec<String>,
    pub score_mismatches: Vec<String>,
}
