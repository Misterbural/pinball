pub mod bot;
pub mod events;
pub mod machine;
pub mod mode;
pub mod player;
pub mod scenarios;
pub mod shows;
pub mod video_mode;

pub use bot::{run_bot_games, BotConfig, BotStats};
pub use events::{EventBus, EventJournal, EventSource, GameEvent, JournalEntry, JournalPayload, ReplayVerification};
pub use machine::{PinballMachine, WorkshopEvaluator};
pub use mode::{
    eval_condition, parse_script_actions_for_event, ActiveModeRuntime, CounterRuntime,
    FlipLockRuntime, ModeStack, MultiballRuntime, SequenceTracker, ShotTracker,
    StateMachineRuntime, TimerRuntime,
};
pub use player::{
    BallAdvanceOutcome, BonusBreakdown, EffectiveSettings, MatchResult, MultiplierRuntime,
    OperatorSettingsOverride, PlayerManager, PlayerState,
};
pub use scenarios::{run_all_scenarios, run_scenario, ScenarioReport};
pub use shows::LightShowSequencer;
pub use video_mode::VideoModeRunner;

use pinball_core as _;
use pinball_schema::{
    AudioChannel, AudioEvent, AudioEventKind, CounterSnapshot, GamePhase, HardwareCommand,
    InputEvent, LampSnapshot, LcdSnapshot, MechanismDef, ModeTimerSnapshot, RuleAction, RulesDef,
    SwitchEvent, TablePackage, Vec3, DT_MICROSECONDS, DT_SECONDS,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_EVENTS_PER_STEP: usize = 256;

fn event_matches(configured: &str, emitted: &str) -> bool {
    if configured == emitted {
        return true;
    }
    matches!(
        (configured, emitted),
        ("game_started", "ev_game_started")
            | ("ball_started", "ev_ball_started")
            | ("ball_ended", "ev_ball_ended")
            | ("ball_saved", "ev_ball_saved")
            | ("tilt_warning", "ev_tilt_warning")
            | ("tilted", "ev_tilted")
            | ("extra_ball_awarded", "ev_extra_ball_awarded")
            | ("match_won", "ev_match_won")
            | ("game_over", "ev_game_over")
    )
}

/// Data-driven rules engine strictly isolated behind the virtual hardware boundary (`LM-7 .. LM-12`, `PI-1`).
///
/// Consumes only `SwitchEvent`s, `InputEvent`s, and simulation time `time_us` (`u64`),
/// never reading physics ball positions or velocities.
///
/// WASM compatibility: uses zero `std::time::Instant`, `std::fs`, `std::thread`, or OS RNG.
pub struct RulesEngine {
    table_id: String,
    rules: RulesDef,
    trough_id: Option<String>,
    trough_capacity: u8,
    trough_slot_switches: Vec<String>,
    shooter_lane_switches: BTreeSet<String>,
    game_state: GamePhase,
    pre_service_phase: GamePhase,
    players: PlayerManager,
    mode_stack: ModeStack,
    shows: LightShowSequencer,
    video_mode: VideoModeRunner,
    bus: EventBus,
    journal: EventJournal,
    switch_states: BTreeMap<String, bool>,
    observed_events: BTreeSet<String>,
    pending_commands: Vec<HardwareCommand>,
    pending_audio: Vec<AudioEvent>,
    banner_title: String,
    banner_subtitle: String,
    banner_remaining_s: f64,
    last_time_us: u64,
    trough_eject_grace_s: f64,
    saw_playfield_activity: bool,
    operator_overrides: Option<OperatorSettingsOverride>,
}

impl RulesEngine {
    pub fn new(table: &TablePackage, num_players: u8, tournament: bool) -> Self {
        let mut trough_id = None;
        let mut trough_capacity = 0;
        let mut trough_slot_switches = Vec::new();
        let mut shooter_lane_switches = BTreeSet::new();

        for mech in &table.mechanisms {
            match mech {
                MechanismDef::Trough {
                    id,
                    capacity,
                    slot_switch_ids,
                    ..
                } => {
                    trough_id = Some(id.clone());
                    trough_capacity = *capacity;
                    trough_slot_switches = slot_switch_ids.clone();
                }
                MechanismDef::Plunger {
                    shooter_lane_switch_id: Some(sw),
                    ..
                } => {
                    shooter_lane_switches.insert(sw.clone());
                }
                _ => {}
            }
        }

        let players = PlayerManager::new(&table.rules, num_players, tournament);
        let mode_stack = ModeStack::from_table(table);
        let shows = LightShowSequencer::new(&table.wiring.lamps, &table.rules.light_shows);
        let video_mode = VideoModeRunner::new(&table.rules.video_modes);
        let journal = EventJournal::new(&table.meta.id);

        Self {
            table_id: table.meta.id.clone(),
            rules: table.rules.clone(),
            trough_id,
            trough_capacity,
            trough_slot_switches,
            shooter_lane_switches,
            game_state: GamePhase::Attract,
            pre_service_phase: GamePhase::Attract,
            players,
            mode_stack,
            shows,
            video_mode,
            bus: EventBus::new(),
            journal,
            switch_states: BTreeMap::new(),
            observed_events: BTreeSet::new(),
            pending_commands: Vec::new(),
            pending_audio: Vec::new(),
            banner_title: table.meta.name.clone(),
            banner_subtitle: "PRESS START".to_string(),
            banner_remaining_s: 0.0,
            last_time_us: 0,
            trough_eject_grace_s: 0.0,
            saw_playfield_activity: false,
            operator_overrides: None,
        }
    }

    pub fn table_id(&self) -> &str {
        &self.table_id
    }

    pub fn start_game(&mut self, num_players: u8, tournament: bool) {
        let time_us = self.last_time_us;
        self.journal.clear();
        self.journal.record(
            time_us,
            JournalPayload::StartGame {
                num_players,
                tournament,
            },
        );
        self.players
            .reset_for_new_game(&self.rules, num_players, tournament);
        if let Some(ov) = &self.operator_overrides {
            self.players.settings.apply_operator_overrides(ov);
            self.players.ball_save_remaining_s = self.players.settings.ball_save_s;
        }
        self.mode_stack.reset_all();
        self.shows.stop_all_shows();
        self.shows.clear_service_overrides();
        self.video_mode.cancel();
        self.bus.clear();
        self.observed_events.clear();
        self.pending_commands.clear();
        self.pending_audio.clear();
        self.saw_playfield_activity = false;
        self.trough_eject_grace_s = 0.35;

        self.game_state = GamePhase::InProgress;
        self.pre_service_phase = GamePhase::InProgress;
        self.set_banner("PLAYER 1", "BALL 1", 2.5);

        self.pending_commands
            .push(HardwareCommand::FlippersEnable { enabled: true });
        if let Some(tid) = &self.trough_id {
            self.pending_commands.push(HardwareCommand::KickTrough {
                trough_id: tid.clone(),
                count: 1,
            });
        }

        self.journal.record(
            time_us,
            JournalPayload::BallChanged {
                player: self.players.current_player_number(),
                ball: self.players.current_ball,
                balls_in_play: self.players.balls_in_play,
            },
        );

        self.bus
            .push(GameEvent::new(time_us, "ev_game_started", EventSource::System));
        self.bus
            .push(GameEvent::new(time_us, "ev_ball_started", EventSource::System));
        self.pump_events();
    }

    pub fn is_tournament(&self) -> bool {
        self.players.settings.tournament
    }

    pub fn game_phase(&self) -> GamePhase {
        self.game_state
    }

    pub fn drain_pending_commands(&mut self) -> Vec<HardwareCommand> {
        core::mem::take(&mut self.pending_commands)
    }

    pub fn drain_audio_events(&mut self) -> Vec<AudioEvent> {
        core::mem::take(&mut self.pending_audio)
    }

    pub fn process_switch_events(
        &mut self,
        events: &[SwitchEvent],
        time_us: u64,
    ) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        if events.is_empty() && self.bus.is_empty() {
            return self.drain_pending_commands();
        }
        for ev in events {
            self.journal.record(ev.time_us, JournalPayload::Switch(ev.clone()));
            let prev_closed = self.switch_states.insert(ev.switch_id.clone(), ev.closed);
            let rising_edge = ev.closed && prev_closed != Some(true);

            // Shooter lane switch leaving opens ball-save countdown; other closed switches also arm it.
            if self.shooter_lane_switches.contains(&ev.switch_id) {
                if !ev.closed && prev_closed == Some(true) && self.game_state == GamePhase::InProgress
                {
                    self.players.start_ball_save_countdown();
                    self.saw_playfield_activity = true;
                }
            } else if ev.closed && self.game_state == GamePhase::InProgress {
                let is_trough = self
                    .trough_slot_switches
                    .iter()
                    .any(|s| s == &ev.switch_id);
                if !is_trough {
                    self.players.start_ball_save_countdown();
                    self.saw_playfield_activity = true;
                }
            }

            if self.game_state == GamePhase::Attract || self.game_state == GamePhase::GameOver {
                if ev.switch_id == "sw_start" && rising_edge {
                    self.start_game(1, self.is_tournament());
                }
                continue;
            }
            if self.game_state == GamePhase::ServiceMenu {
                continue;
            }

            // While tilted, ignore scoring switches (still detect ball drain).
            if !self.players.tilted {
                // Check ShotDef completions on switch close first.
                let mut completed_shots = Vec::new();
                if rising_edge {
                    for shot in &mut self.mode_stack.shot_trackers {
                        if let Some(ev_name) = shot.on_switch_closed(&ev.switch_id, ev.time_us) {
                            completed_shots.push((shot.def.id.clone(), ev_name));
                        }
                    }
                }
                for (shot_id, ev_name) in completed_shots {
                    self.bus.push(GameEvent::new(
                        ev.time_us,
                        ev_name,
                        EventSource::Shot(shot_id),
                    ));
                }

                // Check SwitchEventMapping transitions.
                let mut mapped_events = Vec::new();
                for mapping in &mut self.mode_stack.switch_mappings {
                    if mapping.def.switch_id == ev.switch_id {
                        if let Some(ev_name) = mapping.try_fire(ev.closed, ev.time_us) {
                            mapped_events.push(ev_name);
                        }
                    }
                }
                for ev_name in mapped_events {
                    self.bus.push(GameEvent::new(
                        ev.time_us,
                        ev_name,
                        EventSource::Switch(ev.switch_id.clone()),
                    ));
                }

                // Check standard hardware-wiring conventions if not explicitly mapped.
                if rising_edge {
                    match ev.switch_id.as_str() {
                        "sw_start" => {
                            if self.players.add_player_if_allowed() {
                                let n = self.players.num_players();
                                self.set_banner(
                                    format!("PLAYER {n} ADDED"),
                                    format!("{n} PLAYERS"),
                                    2.0,
                                );
                            }
                        }
                        "sw_tilt" | "sw_tilt_bob" => {
                            self.handle_tilt_warning_internal(ev.time_us);
                        }
                        "sw_drain" => {
                            self.handle_ball_drained_internal(ev.time_us);
                        }
                        _ => {}
                    }
                }
            }

            // Detect ball drain via trough slot switch occupancy when all slots are wired.
            if rising_edge
                && self.saw_playfield_activity
                && self.trough_eject_grace_s <= 0.0
                && self.trough_capacity > 0
                && self.trough_slot_switches.len() == self.trough_capacity as usize
                && self.trough_slot_switches.iter().any(|s| s == &ev.switch_id)
            {
                let closed_slots = self
                    .trough_slot_switches
                    .iter()
                    .filter(|id| self.switch_states.get(*id).copied().unwrap_or(false))
                    .count() as u8;
                let expected_in_trough = self
                    .trough_capacity
                    .saturating_sub(self.players.balls_in_play);
                if closed_slots > expected_in_trough {
                    self.handle_ball_drained_internal(ev.time_us);
                }
            }
        }

        self.pump_events();
        self.drain_pending_commands()
    }

    /// Processes a player button/control input (`Start`, `ActionButton`, `ExtraBall`, `ServiceKey`, `Video*`, etc.).
    pub fn process_input_event(&mut self, input: InputEvent, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(time_us, JournalPayload::Input(input));

        match input {
            InputEvent::ServiceKey => {
                let next = self.game_state != GamePhase::ServiceMenu;
                self.set_service_menu(next);
                return self.drain_pending_commands();
            }
            InputEvent::Start => {
                if self.game_state == GamePhase::Attract || self.game_state == GamePhase::GameOver
                {
                    self.start_game(1, self.is_tournament());
                } else if self.game_state == GamePhase::InProgress
                    && self.players.add_player_if_allowed()
                {
                    let n = self.players.num_players();
                    self.set_banner(format!("PLAYER {n} ADDED"), format!("{n} PLAYERS"), 2.0);
                }
                return self.drain_pending_commands();
            }
            InputEvent::ExtraBall => {
                if self.game_state == GamePhase::InProgress {
                    let granted = self.players.award_extra_ball(1);
                    if granted > 0 {
                        self.set_banner("EXTRA BALL", "SHOOT AGAIN", 2.5);
                        self.bus.push(GameEvent::new(
                            time_us,
                            "ev_extra_ball_awarded",
                            EventSource::System,
                        ));
                    }
                }
                self.pump_events();
                return self.drain_pending_commands();
            }
            _ => {}
        }

        if self.game_state == GamePhase::VideoMode || self.video_mode.is_active() {
            let pts = self.video_mode.handle_input(input);
            if pts > 0 {
                let active_ids = self.mode_stack.active_mode_ids();
                let new_score = self.players.current_player_mut().add_score(
                    pts,
                    &[],
                    &["video_mode".to_string()],
                    None,
                    &active_ids,
                );
                let pnum = self.players.current_player_number();
                self.journal.record(
                    time_us,
                    JournalPayload::ScoreChanged {
                        player: pnum,
                        score: new_score,
                    },
                );
                self.pending_audio.push(AudioEvent {
                    kind: AudioEventKind::Cue,
                    surface: None,
                    pos: Vec3::ZERO,
                    impulse: 0.0,
                    speed: 0.0,
                    cue_id: Some("video_hit".to_string()),
                    channel: AudioChannel::Sfx,
                });
            }
            return self.drain_pending_commands();
        }

        if self.game_state == GamePhase::InProgress && !self.players.tilted {
            let input_name = match input {
                InputEvent::ActionButton(true) => Some("ActionButton"),
                InputEvent::LeftFlipper(true) => Some("LeftFlipper"),
                InputEvent::RightFlipper(true) => Some("RightFlipper"),
                _ => None,
            };

            if let Some(name) = input_name {
                if let Some(fl) = &mut self.mode_stack.flip_lock {
                    let out = fl.trigger(name, &self.switch_states, self.players.tilted);
                    self.pending_commands.extend(out.commands);
                    if let Some(ev_name) = out.event {
                        self.bus.push(GameEvent::new(
                            time_us,
                            ev_name,
                            EventSource::FlipLock,
                        ));
                    }
                }
                if matches!(input, InputEvent::ActionButton(true)) {
                    self.bus.push(GameEvent::new(
                        time_us,
                        "ev_action_button",
                        EventSource::System,
                    ));
                }
            }
        }

        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn tick(&mut self, dt_s: f64, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        let dt_us = (dt_s.max(0.0) * 1_000_000.0).round() as u64;
        if dt_us > 0 {
            self.journal
                .record(time_us, JournalPayload::Tick { dt_us });
        }

        if self.trough_eject_grace_s > 0.0 {
            self.trough_eject_grace_s = (self.trough_eject_grace_s - dt_s).max(0.0);
        }

        if self.banner_remaining_s > 0.0 {
            self.banner_remaining_s = (self.banner_remaining_s - dt_s).max(0.0);
            if self.banner_remaining_s <= 0.0 && self.game_state == GamePhase::InProgress {
                self.banner_title.clear();
                self.banner_subtitle.clear();
            }
        }

        if self.game_state == GamePhase::InProgress || self.game_state == GamePhase::VideoMode {
            // Tick video mode if active.
            if self.video_mode.is_active() {
                let res = self.video_mode.tick(dt_s);
                if res.ended_event.is_some() || res.ended_title.is_some() {
                    if res.reenable_coils && !self.players.tilted {
                        self.pending_commands
                            .push(HardwareCommand::FlippersEnable { enabled: true });
                    }
                    self.game_state = GamePhase::InProgress;
                    self.pre_service_phase = GamePhase::InProgress;
                    if let Some(title) = res.ended_title {
                        self.set_banner(title, "COMPLETE", 2.0);
                    }
                    if let Some(ev) = res.ended_event {
                        self.bus.push(GameEvent::new(
                            time_us,
                            ev.clone(),
                            EventSource::VideoMode(ev),
                        ));
                    }
                }
            }

            if !self.players.tilted {
                if self.game_state == GamePhase::InProgress && !self.in_shooter_lane() {
                    self.players.start_ball_save_countdown();
                }
                self.players.tick(dt_s);
                self.mode_stack
                    .tick_timers_and_counters(dt_s, time_us, &mut self.bus);

                // Tick flip-lock timed coil hold.
                if let Some(fl) = &mut self.mode_stack.flip_lock {
                    let out = fl.tick(dt_s);
                    self.pending_commands.extend(out.commands);
                    if let Some(ev_name) = out.event {
                        self.bus.push(GameEvent::new(
                            time_us,
                            ev_name,
                            EventSource::FlipLock,
                        ));
                    }
                }

                // Tick pending multiball staggered auto-launches.
                let tid = self.trough_id.clone();
                for mb in self.mode_stack.multiballs.values_mut() {
                    if mb.pending_auto_launches > 0 {
                        mb.auto_launch_timer_s -= dt_s;
                        if mb.auto_launch_timer_s <= 0.0 {
                            mb.pending_auto_launches -= 1;
                            mb.auto_launch_timer_s = (mb.def.auto_launch_delay_ms / 1000.0).max(0.05);
                            self.pending_commands.push(HardwareCommand::LaunchBall {
                                trough_id: tid.clone(),
                                auto_plunge: true,
                            });
                        }
                    }
                }
            }
        }

        self.pump_events();
        let lamp_cmds = self.shows.tick(dt_s);
        self.pending_commands.extend(lamp_cmds);
        self.drain_pending_commands()
    }

    pub fn start_mode(&mut self, mode_id: &str, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(
            time_us,
            JournalPayload::StartMode {
                mode_id: mode_id.to_string(),
            },
        );
        self.start_mode_internal(mode_id, time_us);
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn stop_mode(&mut self, mode_id: &str, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(
            time_us,
            JournalPayload::StopMode {
                mode_id: mode_id.to_string(),
            },
        );
        self.stop_mode_internal(mode_id, time_us, false);
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn trigger_event(&mut self, event_name: &str, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(
            time_us,
            JournalPayload::TriggerEvent {
                event_name: event_name.to_string(),
            },
        );
        self.bus
            .push(GameEvent::new(time_us, event_name, EventSource::System));
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn notify_ball_drained(&mut self, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(time_us, JournalPayload::BallDrained);
        self.handle_ball_drained_internal(time_us);
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn notify_tilt_warning(&mut self, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(time_us, JournalPayload::TiltWarning);
        self.handle_tilt_warning_internal(time_us);
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn notify_tilted(&mut self, time_us: u64) -> Vec<HardwareCommand> {
        self.last_time_us = self.last_time_us.max(time_us);
        self.journal.record(time_us, JournalPayload::Tilted);
        if self.players.force_tilt() {
            self.apply_tilt_lockout(time_us);
        }
        self.pump_events();
        self.drain_pending_commands()
    }

    pub fn set_service_menu(&mut self, active: bool) {
        if active && self.game_state != GamePhase::ServiceMenu {
            self.pre_service_phase = self.game_state;
            self.game_state = GamePhase::ServiceMenu;
            self.pending_commands
                .push(HardwareCommand::FlippersEnable { enabled: false });
            self.set_banner("SERVICE MENU", "OPERATOR SETTINGS", 0.0);
        } else if !active && self.game_state == GamePhase::ServiceMenu {
            self.game_state = self.pre_service_phase;
            if self.game_state == GamePhase::InProgress && !self.players.tilted {
                self.pending_commands
                    .push(HardwareCommand::FlippersEnable { enabled: true });
            }
            self.shows.clear_service_overrides();
            self.banner_title.clear();
            self.banner_subtitle.clear();
        }
    }

    pub fn set_workshop_phase(&mut self, active: bool) {
        if active {
            self.game_state = GamePhase::Workshop;
            self.pre_service_phase = GamePhase::Workshop;
        } else if self.game_state == GamePhase::Workshop {
            self.game_state = GamePhase::Attract;
            self.pre_service_phase = GamePhase::Attract;
        }
    }

    pub fn apply_operator_settings(&mut self, overrides: OperatorSettingsOverride) {
        self.players.settings.apply_operator_overrides(&overrides);
        self.operator_overrides = Some(overrides);
    }

    pub fn apply_preset(&mut self, preset_id: &str) -> bool {
        if let Some(p) = self.rules.presets.iter().find(|p| p.id == preset_id) {
            self.players.settings.apply_preset(p);
            true
        } else {
            false
        }
    }

    pub fn service_toggle_lamp(
        &mut self,
        lamp_id: &str,
        on: Option<bool>,
        color: Option<[f32; 3]>,
    ) -> HardwareCommand {
        self.shows.toggle_lamp_service(lamp_id, on, color)
    }

    pub fn lcd_snapshot(&self) -> LcdSnapshot {
        let mut mode_timers = Vec::new();
        for m in &self.mode_stack.active_modes {
            for tid in &m.timer_order {
                if let Some(t) = m.timers.get(tid) {
                    if t.running {
                        mode_timers.push(ModeTimerSnapshot {
                            mode_id: m.def.id.clone(),
                            timer_id: tid.clone(),
                            remaining_s: t.remaining_s,
                        });
                    }
                }
            }
        }

        let counters = self
            .mode_stack
            .counter_order
            .iter()
            .filter_map(|cid| self.mode_stack.counters.get(cid))
            .map(|c| CounterSnapshot {
                id: c.def.id.clone(),
                value: c.value,
                max: c.def.max,
            })
            .collect();

        LcdSnapshot {
            game_state: self.game_state,
            current_player: self.players.current_player_number(),
            num_players: self.players.num_players(),
            current_ball: self.players.current_ball,
            balls_per_game: self.players.settings.balls_per_game,
            scores: self.players.scores(),
            active_modes: self.mode_stack.active_mode_ids(),
            banner_title: self.banner_title.clone(),
            banner_subtitle: self.banner_subtitle.clone(),
            ball_save_remaining_s: self.players.ball_save_remaining_s,
            mode_timers,
            counters,
            video_mode: self.video_mode.snapshot(),
        }
    }

    pub fn lamp_snapshots(&self) -> Vec<LampSnapshot> {
        self.shows.lamp_snapshots()
    }

    pub fn active_modes(&self) -> Vec<String> {
        self.mode_stack.active_mode_ids()
    }

    pub fn balls_in_play(&self) -> u8 {
        self.players.balls_in_play
    }

    pub fn current_player_score(&self) -> u64 {
        self.players.current_player().score
    }

    pub fn player_scores(&self) -> Vec<u64> {
        self.players.scores()
    }

    pub fn current_player_extra_balls(&self) -> u8 {
        self.players.current_player().extra_balls
    }

    pub fn multiplier_value(&self, multiplier_id: &str) -> Option<f64> {
        self.players
            .current_player()
            .multipliers
            .get(multiplier_id)
            .map(|m| m.effective_value())
    }

    pub fn effective_multiplier_for_tags(
        &self,
        multiplier_ids: &[String],
        tags: &[String],
        source_mode: Option<&str>,
    ) -> f64 {
        let active = self.active_modes();
        self.players
            .current_player()
            .effective_multiplier(multiplier_ids, tags, source_mode, &active)
    }

    pub fn counter_value(&self, counter_id: &str) -> Option<f64> {
        self.mode_stack
            .counters
            .get(counter_id)
            .map(|c| c.value)
            .or_else(|| {
                self.players
                    .current_player()
                    .persistent_counters
                    .get(counter_id)
                    .copied()
            })
    }

    pub fn is_flag_set(&self, flag: &str) -> bool {
        self.players.current_player().flags.contains(flag)
    }

    pub fn is_tilted(&self) -> bool {
        self.players.tilted
    }

    pub fn tilt_warnings(&self) -> u8 {
        self.players.tilt_warnings
    }

    pub fn flip_lock_active(&self) -> bool {
        self.mode_stack
            .flip_lock
            .as_ref()
            .map(|fl| fl.active)
            .unwrap_or(false)
    }

    pub fn flip_lock_remaining_s(&self) -> f64 {
        self.mode_stack
            .flip_lock
            .as_ref()
            .map(|fl| fl.hold_remaining_s)
            .unwrap_or(0.0)
    }

    pub fn active_light_shows(&self) -> Vec<String> {
        self.shows.active_show_ids()
    }

    pub fn match_result(&self) -> Option<&MatchResult> {
        self.players.match_result.as_ref()
    }

    pub fn last_bonus(&self) -> Option<&BonusBreakdown> {
        self.players.current_player().last_bonus.as_ref()
    }

    pub fn effective_settings(&self) -> &EffectiveSettings {
        &self.players.settings
    }

    pub fn journal(&self) -> &EventJournal {
        &self.journal
    }

    pub fn set_journal_recording(&mut self, enabled: bool) {
        self.journal.record_enabled = enabled;
    }

    /// Deterministic FNV-1a hash over rules state (scores, modes, counters, flags, multipliers).
    pub fn rules_state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, v: u64| {
            *hash ^= v;
            *hash = hash.wrapping_mul(0x0100_0000_01b3);
        };
        let mix_str = |hash: &mut u64, s: &str| {
            for b in s.as_bytes() {
                mix(hash, *b as u64);
            }
            mix(hash, 0xFF);
        };

        mix(&mut h, self.game_state as u64);
        mix(&mut h, self.players.current_player_number() as u64);
        mix(&mut h, self.players.current_ball as u64);
        mix(&mut h, self.players.balls_in_play as u64);
        mix(&mut h, self.players.tilted as u64);
        mix(&mut h, self.players.tilt_warnings as u64);
        mix(&mut h, self.players.ball_save_remaining_s.to_bits());

        for p in &self.players.players {
            mix(&mut h, p.score);
            mix(&mut h, p.extra_balls as u64);
            mix(&mut h, p.bonus_value);
            mix(&mut h, p.bonus_multiplier);
            for f in &p.flags {
                mix_str(&mut h, f);
            }
            for (mid, mult) in &p.multipliers {
                mix_str(&mut h, mid);
                mix(&mut h, mult.effective_value().to_bits());
            }
        }
        for m in &self.mode_stack.active_modes {
            mix_str(&mut h, &m.def.id);
            for (sm_id, sm) in &m.state_machines {
                mix_str(&mut h, sm_id);
                mix_str(&mut h, &sm.current_state);
            }
        }
        for cid in &self.mode_stack.counter_order {
            if let Some(c) = self.mode_stack.counters.get(cid) {
                mix_str(&mut h, cid);
                mix(&mut h, c.value.to_bits());
            }
        }
        h
    }

    /// Replays a recorded `EventJournal` headless through a fresh `RulesEngine` (no physics)
    /// and verifies identical emitted events, scores, and deterministic rules state (`LM-11`).
    pub fn replay_journal(
        table: &TablePackage,
        journal: &EventJournal,
    ) -> Result<ReplayVerification, String> {
        if journal.table_id != table.meta.id {
            return Err(format!(
                "journal table_id '{}' does not match table '{}'",
                journal.table_id, table.meta.id
            ));
        }

        let mut engine = Self::new(table, 1, false);
        for entry in journal.input_entries() {
            match &entry.payload {
                JournalPayload::StartGame {
                    num_players,
                    tournament,
                } => {
                    engine.last_time_us = entry.time_us;
                    engine.start_game(*num_players, *tournament);
                }
                JournalPayload::Switch(sw) => {
                    engine.process_switch_events(std::slice::from_ref(sw), entry.time_us);
                }
                JournalPayload::Input(input) => {
                    engine.process_input_event(*input, entry.time_us);
                }
                JournalPayload::Tick { dt_us } => {
                    let mut remaining = *dt_us;
                    let mut cur_t = entry.time_us.saturating_sub(*dt_us);
                    while remaining >= DT_MICROSECONDS {
                        cur_t = cur_t.saturating_add(DT_MICROSECONDS);
                        engine.tick(DT_SECONDS, cur_t);
                        remaining -= DT_MICROSECONDS;
                    }
                    if remaining > 0 {
                        let dt_s = (remaining as f64) * 1e-6;
                        engine.tick(dt_s, entry.time_us);
                    }
                }
                JournalPayload::TriggerEvent { event_name } => {
                    engine.trigger_event(event_name, entry.time_us);
                }
                JournalPayload::StartMode { mode_id } => {
                    engine.start_mode(mode_id, entry.time_us);
                }
                JournalPayload::StopMode { mode_id } => {
                    engine.stop_mode(mode_id, entry.time_us);
                }
                JournalPayload::BallDrained => {
                    engine.notify_ball_drained(entry.time_us);
                }
                JournalPayload::TiltWarning => {
                    engine.notify_tilt_warning(entry.time_us);
                }
                JournalPayload::Tilted => {
                    engine.notify_tilted(entry.time_us);
                }
                _ => {}
            }
        }

        let expected_events = journal.emitted_event_names();
        let actual_events = engine.journal().emitted_event_names();
        let mut event_mismatches = Vec::new();
        if expected_events != actual_events {
            event_mismatches.push(format!(
                "emitted event sequence mismatch: expected {:?}, got {:?}",
                expected_events, actual_events
            ));
        }

        let expected_scores = journal.score_history();
        let actual_scores = engine.journal().score_history();
        let mut score_mismatches = Vec::new();
        if expected_scores != actual_scores {
            score_mismatches.push(format!(
                "score history mismatch: expected {:?}, got {:?}",
                expected_scores, actual_scores
            ));
        }

        let exact_match = event_mismatches.is_empty() && score_mismatches.is_empty();
        Ok(ReplayVerification {
            exact_match,
            final_scores: engine.player_scores(),
            active_modes: engine.active_modes(),
            replayed_state_hash: engine.rules_state_hash(),
            event_mismatches,
            score_mismatches,
        })
    }

    fn set_banner(
        &mut self,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        duration_s: f64,
    ) {
        self.banner_title = title.into();
        self.banner_subtitle = subtitle.into();
        self.banner_remaining_s = if duration_s > 0.0 { duration_s } else { 9999.0 };
    }

    fn pump_events(&mut self) {
        let mut processed = 0usize;
        while let Some(ev) = self.bus.pop_front() {
            processed += 1;
            if processed > MAX_EVENTS_PER_STEP {
                self.bus.clear();
                break;
            }
            self.dispatch_single_event(ev);
        }
    }

    fn dispatch_single_event(&mut self, ev: GameEvent) {
        self.journal
            .record(ev.time_us, JournalPayload::EmittedEvent(ev.clone()));
        self.observed_events.insert(ev.name.clone());

        let blocking_prio = self.mode_stack.highest_blocking_priority(&ev.name);

        // 1. Evaluate SequenceDef progressions first; if a sequence completes, emit and immediately
        //    start any mode triggered by the sequence completion so the initiating shot also scores
        //    inside the newly activated mode (`sc_combo_alpha` contract).
        let mut seq_completed = Vec::new();
        let mut any_seq_advanced = false;
        for seq in &mut self.mode_stack.sequence_trackers {
            let prev = seq.step_idx;
            if let Some(ev_name) = seq.on_event(&ev, any_seq_advanced) {
                any_seq_advanced = true;
                seq_completed.push((seq.def.id.clone(), ev_name));
            } else if seq.step_idx > prev {
                any_seq_advanced = true;
            }
        }
        for (seq_id, comp_ev_name) in seq_completed {
            let comp_ev = GameEvent::new(ev.time_us, comp_ev_name.clone(), EventSource::Sequence(seq_id));
            self.journal
                .record(ev.time_us, JournalPayload::EmittedEvent(comp_ev.clone()));
            self.observed_events.insert(comp_ev_name.clone());
            self.process_mode_lifecycle_for_event(&comp_ev_name, ev.time_us, blocking_prio);
        }

        // 2. Check lifecycle start/stop events on modes for `ev.name`.
        self.process_mode_lifecycle_for_event(&ev.name, ev.time_us, blocking_prio);

        // 3. Dispatch event down the priority-sorted active mode stack (`LM-8`).
        let mut consumed_by_priority: Option<i32> = None;
        let active_ids_snapshot = self.mode_stack.active_mode_ids();
        let dispatch_order: Vec<(String, i32, bool)> = self
            .mode_stack
            .active_modes
            .iter()
            .map(|m| {
                (
                    m.def.id.clone(),
                    m.def.priority,
                    m.blocked_set.contains(&ev.name),
                )
            })
            .collect();

        for (mode_id, mode_prio, blocks_ev) in dispatch_order {
            // Blocked by a strictly higher-priority mode's `block_events` or `consume_event`?
            if let Some(bp) = blocking_prio {
                if mode_prio < bp {
                    continue;
                }
            }
            if let Some(cp) = consumed_by_priority {
                if mode_prio < cp {
                    continue;
                }
            }

            let Some(idx) = self
                .mode_stack
                .active_modes
                .iter()
                .position(|m| m.def.id == mode_id)
            else {
                continue;
            };

            // Reset mode timers listening to `ev.name`.
            if let Some(m) = self.mode_stack.active_modes.get_mut(idx) {
                for tid in &m.timer_order {
                    if let Some(timer) = m.timers.get_mut(tid) {
                        if timer.def.reset_events.iter().any(|r| r == &ev.name) {
                            timer.reset();
                        }
                    }
                }
            }

            // Evaluate state machine transitions.
            let mut pending_actions: Vec<RuleAction> = Vec::new();
            let sm_count = self.mode_stack.active_modes[idx].def.state_machines.len();
            for sm_i in 0..sm_count {
                let sm_id = self.mode_stack.active_modes[idx].def.state_machines[sm_i]
                    .id
                    .clone();
                let current_state = self.mode_stack.active_modes[idx]
                    .state_machines
                    .get(&sm_id)
                    .map(|s| s.current_state.clone())
                    .unwrap_or_default();
                let transitions = self.mode_stack.active_modes[idx].def.state_machines[sm_i]
                    .transitions
                    .clone();

                for tr in transitions {
                    if (tr.from == current_state || tr.from == "*") && tr.event == ev.name {
                        let cond_ok = match &tr.condition {
                            Some(c) => eval_condition(
                                c,
                                &self.mode_stack.active_modes,
                                &self.mode_stack.counters,
                                self.players.current_player(),
                                self.players.balls_in_play,
                            ),
                            None => true,
                        };
                        if cond_ok {
                            if let Some(sm) = self.mode_stack.active_modes[idx]
                                .state_machines
                                .get_mut(&sm_id)
                            {
                                sm.current_state = tr.to;
                            }
                            pending_actions.extend(tr.actions);
                            break;
                        }
                    }
                }
            }

            // Evaluate ScoreRuleDef entries.
            let scoring_defs = self.mode_stack.active_modes[idx].def.scoring.clone();
            for sr in scoring_defs {
                if sr.on_event == ev.name {
                    let counter_bonus = if let Some(cid) = &sr.counter_bonus_id {
                        let val = self.counter_value(cid).unwrap_or(0.0).max(0.0).floor() as u64;
                        val.saturating_mul(sr.counter_bonus_points)
                    } else {
                        0
                    };
                    let total_base = sr.base_points.saturating_add(counter_bonus);
                    let new_score = self.players.current_player_mut().add_score(
                        total_base,
                        &sr.multiplier_ids,
                        &sr.tags,
                        Some(&mode_id),
                        &active_ids_snapshot,
                    );
                    self.players.current_player_mut().shots_made += 1;
                    self.players.current_player_mut().bonus_value = self
                        .players
                        .current_player()
                        .bonus_value
                        .saturating_add((total_base / 10).max(1000));
                    let pnum = self.players.current_player_number();
                    self.journal.record(
                        ev.time_us,
                        JournalPayload::ScoreChanged {
                            player: pnum,
                            score: new_score,
                        },
                    );
                }
            }

            // Evaluate ModeLightShowBinding on_event triggers.
            let light_bindings = self.mode_stack.active_modes[idx].def.light_shows.clone();
            for lb in light_bindings {
                if lb.on_event.as_deref() == Some(ev.name.as_str()) {
                    self.shows.start_show(&lb.show_id);
                }
            }

            // Evaluate RuleBindingDef entries.
            let rule_bindings = self.mode_stack.active_modes[idx].def.rules.clone();
            let mut consumed = false;
            for rb in rule_bindings {
                if rb.on_event != ev.name {
                    continue;
                }
                let cond_ok = match &rb.condition {
                    Some(c) => eval_condition(
                        c,
                        &self.mode_stack.active_modes,
                        &self.mode_stack.counters,
                        self.players.current_player(),
                        self.players.balls_in_play,
                    ),
                    None => true,
                };
                if cond_ok {
                    pending_actions.extend(rb.actions);
                    if rb.consume_event {
                        consumed = true;
                    }
                }
            }

            // Evaluate optional embedded script hooks for `ev.name`.
            if let Some(script) = &self.mode_stack.active_modes[idx].def.script {
                pending_actions.extend(parse_script_actions_for_event(script, &ev.name));
            }

            for action in pending_actions {
                self.execute_action(action, Some(&mode_id), ev.time_us);
            }

            if (consumed || blocks_ev) && consumed_by_priority.is_none() {
                consumed_by_priority = Some(mode_prio);
            }
        }

        // 4. Table-level multiball & video mode triggers (if not blocked by a higher mode).
        let mb_ids = self.mode_stack.multiball_order.clone();
        for mb_id in mb_ids {
            let should_start = self
                .mode_stack
                .multiballs
                .get(&mb_id)
                .map(|mb| !mb.active && mb.def.start_events.iter().any(|s| s == &ev.name))
                .unwrap_or(false);
            if should_start {
                self.start_multiball_internal(&mb_id, ev.time_us);
            } else {
                let add_ball = self
                    .mode_stack
                    .multiballs
                    .get(&mb_id)
                    .map(|mb| mb.active && mb.def.add_a_ball_events.iter().any(|s| s == &ev.name))
                    .unwrap_or(false);
                if add_ball {
                    self.add_a_ball_internal(&mb_id, ev.time_us);
                }
            }
        }

        if let Some((vm_id, pause_coils)) = self.video_mode.start_for_event(&ev.name, ev.time_us) {
            self.enter_video_mode(&vm_id, pause_coils);
        }

        // 5. Evaluate WizardRequirementDef unlocks.
        let player = self.players.current_player_mut();
        self.mode_stack.check_wizard_unlocks(
            player,
            &self.observed_events,
            ev.time_us,
            &mut self.bus,
        );
    }

    fn process_mode_lifecycle_for_event(
        &mut self,
        event_name: &str,
        time_us: u64,
        blocking_prio: Option<i32>,
    ) {
        // Stop active modes matching `stop_events`.
        let to_stop: Vec<String> = self
            .mode_stack
            .active_modes
            .iter()
            .filter(|m| m.def.stop_events.iter().any(|s| event_matches(s, event_name)))
            .map(|m| m.def.id.clone())
            .collect();
        for id in to_stop {
            let is_timeout_fail = event_name.contains("expired") || event_name.contains("fail");
            self.stop_mode_internal(&id, time_us, is_timeout_fail);
        }

        // Start inactive modes matching `start_events` (unless blocked by a higher-priority mode).
        let candidates: Vec<(String, i32)> = self
            .mode_stack
            .mode_order
            .iter()
            .filter_map(|id| self.mode_stack.mode_defs.get(id))
            .filter(|def| def.start_events.iter().any(|s| event_matches(s, event_name)))
            .map(|def| (def.id.clone(), def.priority))
            .collect();
        for (id, prio) in candidates {
            if let Some(bp) = blocking_prio {
                if prio < bp {
                    continue;
                }
            }
            self.start_mode_internal(&id, time_us);
        }
    }

    fn start_mode_internal(&mut self, mode_id: &str, time_us: u64) {
        let player = self.players.current_player_mut();
        if let Some(def) = self.mode_stack.activate_mode(mode_id, player) {
            self.journal.record(
                time_us,
                JournalPayload::ModeChanged {
                    mode_id: def.id.clone(),
                    active: true,
                },
            );
            for lb in &def.light_shows {
                if lb.while_active {
                    self.shows.start_show(&lb.show_id);
                }
            }
            if let Some(script) = &def.script {
                for action in parse_script_actions_for_event(script, "__on_mode_start") {
                    self.execute_action(action, Some(&def.id), time_us);
                }
            }
        }
    }

    fn stop_mode_internal(&mut self, mode_id: &str, time_us: u64, reset_fail_multipliers: bool) {
        let player = self.players.current_player_mut();
        if let Some(def) = self.mode_stack.deactivate_mode(mode_id, player) {
            self.journal.record(
                time_us,
                JournalPayload::ModeChanged {
                    mode_id: def.id.clone(),
                    active: false,
                },
            );
            for lb in &def.light_shows {
                if lb.while_active {
                    self.shows.stop_show(&lb.show_id);
                }
            }
            if reset_fail_multipliers {
                for mult in self.players.current_player_mut().multipliers.values_mut() {
                    mult.on_mode_fail();
                }
            }
            let player = self.players.current_player_mut();
            self.mode_stack.check_wizard_unlocks(
                player,
                &self.observed_events,
                time_us,
                &mut self.bus,
            );
        }
    }

    fn execute_action(
        &mut self,
        action: RuleAction,
        source_mode: Option<&str>,
        time_us: u64,
    ) {
        match action {
            RuleAction::AddScore {
                points,
                multiplier_ids,
                tags,
            } => {
                let active_ids = self.mode_stack.active_mode_ids();
                let new_score = self.players.current_player_mut().add_score(
                    points,
                    &multiplier_ids,
                    &tags,
                    source_mode,
                    &active_ids,
                );
                let pnum = self.players.current_player_number();
                self.journal.record(
                    time_us,
                    JournalPayload::ScoreChanged {
                        player: pnum,
                        score: new_score,
                    },
                );
            }
            RuleAction::AddCounter { counter_id, delta } => {
                if let Some(c) = self.mode_stack.counters.get_mut(&counter_id) {
                    if let Some(ev_name) = c.add_delta(delta) {
                        self.bus.push(GameEvent::new(
                            time_us,
                            ev_name,
                            EventSource::Counter {
                                mode_id: c.owner_mode_id.clone(),
                                counter_id,
                            },
                        ));
                    }
                }
            }
            RuleAction::SetCounter { counter_id, value } => {
                if let Some(c) = self.mode_stack.counters.get_mut(&counter_id) {
                    if let Some(ev_name) = c.set_value(value) {
                        self.bus.push(GameEvent::new(
                            time_us,
                            ev_name,
                            EventSource::Counter {
                                mode_id: c.owner_mode_id.clone(),
                                counter_id,
                            },
                        ));
                    }
                }
            }
            RuleAction::SetFlag { flag, value } => {
                let flags = &mut self.players.current_player_mut().flags;
                if value {
                    flags.insert(flag);
                } else {
                    flags.remove(&flag);
                }
            }
            RuleAction::EmitEvent { event_name } => {
                let src = source_mode
                    .map(|m| EventSource::ModeAction(m.to_string()))
                    .unwrap_or(EventSource::System);
                self.bus.push(GameEvent::new(time_us, event_name, src));
            }
            RuleAction::StartMode { mode_id } => {
                self.start_mode_internal(&mode_id, time_us);
            }
            RuleAction::StopMode { mode_id } => {
                self.stop_mode_internal(&mode_id, time_us, false);
            }
            RuleAction::StartMultiball { multiball_id } => {
                self.start_multiball_internal(&multiball_id, time_us);
            }
            RuleAction::AddABall { multiball_id } => {
                self.add_a_ball_internal(&multiball_id, time_us);
            }
            RuleAction::AwardExtraBall { count } => {
                let granted = self.players.award_extra_ball(count);
                if granted > 0 {
                    self.set_banner("EXTRA BALL", "SHOOT AGAIN", 2.5);
                    self.bus.push(GameEvent::new(
                        time_us,
                        "ev_extra_ball_awarded",
                        EventSource::System,
                    ));
                }
            }
            RuleAction::AdjustMultiplier {
                multiplier_id,
                delta,
                temporary_s,
            } => {
                if let Some(m) = self
                    .players
                    .current_player_mut()
                    .multipliers
                    .get_mut(&multiplier_id)
                {
                    m.adjust(delta, temporary_s);
                }
            }
            RuleAction::SetMultiplier {
                multiplier_id,
                value,
            } => {
                if let Some(m) = self
                    .players
                    .current_player_mut()
                    .multipliers
                    .get_mut(&multiplier_id)
                {
                    m.set_value(value);
                }
            }
            RuleAction::StartLightShow { show_id } => {
                self.shows.start_show(&show_id);
            }
            RuleAction::StopLightShow { show_id } => {
                self.shows.stop_show(&show_id);
            }
            RuleAction::DisplayBanner {
                title,
                subtitle,
                duration_s,
            } => {
                self.set_banner(title, subtitle, duration_s);
            }
            RuleAction::Hardware { command: cmd } => {
                if let HardwareCommand::LampSet {
                    lamp_id,
                    color,
                    intensity,
                    fade_ms,
                } = &cmd
                {
                    self.shows
                        .set_lamp_direct(lamp_id, *color, *intensity, *fade_ms);
                }
                self.pending_commands.push(cmd);
            }
            RuleAction::StartVideoMode { video_mode_id } => {
                if let Some(pause_coils) = self.video_mode.start(&video_mode_id, time_us) {
                    self.enter_video_mode(&video_mode_id, pause_coils);
                }
            }
            RuleAction::ExtendBallSave { seconds } => {
                self.players.extend_ball_save(seconds);
            }
        }
    }

    fn in_shooter_lane(&self) -> bool {
        self.shooter_lane_switches
            .iter()
            .any(|sw| self.switch_states.get(sw).copied().unwrap_or(false))
    }

    fn enter_video_mode(&mut self, _vm_id: &str, pause_coils: bool) {
        self.game_state = GamePhase::VideoMode;
        self.pre_service_phase = GamePhase::VideoMode;
        if pause_coils {
            self.pending_commands
                .push(HardwareCommand::FlippersEnable { enabled: false });
        }
        if let Some(title) = self.video_mode.active_title() {
            let t = title.to_string();
            self.set_banner(t, "FLIPPERS MOVE - ACTION FIRES", 3.0);
        }
    }

    fn start_multiball_internal(&mut self, multiball_id: &str, time_us: u64) {
        let current_bip = self.players.balls_in_play;
        let (target_balls, needed, mb_name, mb_ball_save_s, delay_ms) = {
            let Some(mb) = self.mode_stack.multiballs.get_mut(multiball_id) else {
                return;
            };
            if mb.active {
                return;
            }
            mb.active = true;
            mb.ball_save_remaining_s = mb.def.ball_save_s.max(0.0);
            let target_balls = mb.def.ball_count.max(2);
            let needed = target_balls.saturating_sub(current_bip);
            let delay_ms = mb.def.auto_launch_delay_ms;
            if needed > 0 && delay_ms > 0.0 {
                mb.pending_auto_launches = needed;
                mb.auto_launch_timer_s = 0.01;
            }
            (
                target_balls,
                needed,
                mb.def.name.clone(),
                mb.def.ball_save_s,
                delay_ms,
            )
        };

        self.players.balls_in_play = self.players.balls_in_play.max(target_balls);
        self.players.extend_ball_save(mb_ball_save_s);
        self.players.start_ball_save_countdown();
        self.set_banner(mb_name, format!("{target_balls}-BALL MULTIBALL"), 3.0);

        if needed > 0 {
            if let Some(tid) = &self.trough_id {
                self.pending_commands.push(HardwareCommand::KickTrough {
                    trough_id: tid.clone(),
                    count: needed,
                });
            }
            if delay_ms <= 0.0 {
                for _ in 0..needed {
                    self.pending_commands.push(HardwareCommand::LaunchBall {
                        trough_id: self.trough_id.clone(),
                        auto_plunge: true,
                    });
                }
            }
        }

        self.journal.record(
            time_us,
            JournalPayload::BallChanged {
                player: self.players.current_player_number(),
                ball: self.players.current_ball,
                balls_in_play: self.players.balls_in_play,
            },
        );
    }

    fn add_a_ball_internal(&mut self, multiball_id: &str, time_us: u64) {
        let mb_name = {
            let Some(mb) = self.mode_stack.multiballs.get(multiball_id) else {
                return;
            };
            if !mb.active {
                return;
            }
            mb.def.name.clone()
        };
        let cap = if self.trough_capacity > 0 {
            self.trough_capacity
        } else {
            6
        };
        if self.players.balls_in_play < cap {
            self.players.balls_in_play += 1;
            if let Some(tid) = &self.trough_id {
                self.pending_commands.push(HardwareCommand::KickTrough {
                    trough_id: tid.clone(),
                    count: 1,
                });
            }
            self.pending_commands.push(HardwareCommand::LaunchBall {
                trough_id: self.trough_id.clone(),
                auto_plunge: true,
            });
            self.set_banner("ADD-A-BALL", mb_name, 2.0);
            self.journal.record(
                time_us,
                JournalPayload::BallChanged {
                    player: self.players.current_player_number(),
                    ball: self.players.current_ball,
                    balls_in_play: self.players.balls_in_play,
                },
            );
        }
    }

    fn handle_tilt_warning_internal(&mut self, time_us: u64) {
        let (warnings, newly_tilted) = self.players.register_tilt_warning();
        if newly_tilted {
            self.apply_tilt_lockout(time_us);
        } else {
            let max_w = self.players.settings.tilt_warnings;
            self.set_banner("DANGER", format!("WARNING {warnings}/{max_w}"), 1.8);
            self.bus
                .push(GameEvent::new(time_us, "ev_tilt_warning", EventSource::System));
        }
    }

    fn apply_tilt_lockout(&mut self, time_us: u64) {
        self.pending_commands
            .push(HardwareCommand::FlippersEnable { enabled: false });
        if let Some(fl) = &mut self.mode_stack.flip_lock {
            let out = fl.release();
            self.pending_commands.extend(out.commands);
        }
        if self.video_mode.cancel() {
            self.game_state = GamePhase::InProgress;
        }
        self.set_banner("TILT", "BONUS FORFEITED", 3.5);
        self.bus
            .push(GameEvent::new(time_us, "ev_tilted", EventSource::System));
    }

    fn handle_ball_drained_internal(&mut self, time_us: u64) {
        if self.game_state != GamePhase::InProgress && self.game_state != GamePhase::VideoMode {
            return;
        }
        if self.players.balls_in_play == 0 {
            return;
        }

        // Multiball drain handling.
        if self.players.balls_in_play > 1 {
            let mb_save = self
                .mode_stack
                .multiballs
                .values()
                .any(|mb| mb.active && mb.ball_save_remaining_s > 0.0);
            if mb_save && !self.players.tilted {
                self.trough_eject_grace_s = 0.35;
                if let Some(tid) = &self.trough_id {
                    self.pending_commands.push(HardwareCommand::KickTrough {
                        trough_id: tid.clone(),
                        count: 1,
                    });
                }
                self.pending_commands.push(HardwareCommand::LaunchBall {
                    trough_id: self.trough_id.clone(),
                    auto_plunge: true,
                });
                self.set_banner("MULTIBALL SAVE", "BALL RELAUNCHED", 1.8);
                return;
            }

            self.players.balls_in_play -= 1;
            let bip = self.players.balls_in_play;
            let mut ended_events = Vec::new();
            for mb in self.mode_stack.multiballs.values_mut() {
                if mb.active && bip <= mb.def.end_at_ball_count {
                    mb.active = false;
                    mb.pending_auto_launches = 0;
                    if let Some(ev) = &mb.def.end_event {
                        ended_events.push((mb.def.id.clone(), ev.clone()));
                    }
                }
            }
            for (mb_id, ev) in ended_events {
                self.bus.push(GameEvent::new(
                    time_us,
                    ev,
                    EventSource::Multiball(mb_id),
                ));
            }
            self.journal.record(
                time_us,
                JournalPayload::BallChanged {
                    player: self.players.current_player_number(),
                    ball: self.players.current_ball,
                    balls_in_play: self.players.balls_in_play,
                },
            );
            return;
        }

        // Single-ball ball save check.
        if !self.players.tilted && self.players.ball_save_remaining_s > 0.0 {
            self.players.ball_save_remaining_s = 0.0;
            self.players.ball_save_counting = false;
            self.trough_eject_grace_s = 0.35;
            self.saw_playfield_activity = false;
            if let Some(tid) = &self.trough_id {
                self.pending_commands.push(HardwareCommand::KickTrough {
                    trough_id: tid.clone(),
                    count: 1,
                });
            }
            self.pending_commands.push(HardwareCommand::LaunchBall {
                trough_id: self.trough_id.clone(),
                auto_plunge: true,
            });
            self.set_banner("BALL SAVED", "SHOOT AGAIN", 2.5);
            self.bus
                .push(GameEvent::new(time_us, "ev_ball_saved", EventSource::System));
            return;
        }

        // End of ball for current player.
        if let Some(fl) = &mut self.mode_stack.flip_lock {
            let out = fl.release();
            self.pending_commands.extend(out.commands);
        }
        if self.video_mode.cancel() {
            self.game_state = GamePhase::InProgress;
        }

        self.bus
            .push(GameEvent::new(time_us, "ev_ball_ended", EventSource::System));
        self.pump_events();

        // Persist current player's modes/counters and clear non-persistent modes.
        self.mode_stack
            .save_and_reset_for_ball_end(self.players.current_player_mut());
        self.shows.stop_all_shows();
        self.saw_playfield_activity = false;

        let outcome = self.players.advance_after_ball_end(time_us);
        match outcome {
            BallAdvanceOutcome::ExtraBall {
                bonus,
                player,
                ball,
            } => {
                self.journal.record(
                    time_us,
                    JournalPayload::ScoreChanged {
                        player,
                        score: self.players.current_player().score,
                    },
                );
                let restored = self
                    .mode_stack
                    .restore_for_player_ball_start(self.players.current_player_mut());
                self.enable_restored_mode_shows(&restored);
                self.begin_next_ball(
                    player,
                    ball,
                    "SHOOT AGAIN",
                    format!("BONUS +{}", bonus.total),
                    time_us,
                );
            }
            BallAdvanceOutcome::NextPlayer {
                bonus: _,
                player,
                ball,
            }
            | BallAdvanceOutcome::NextBall {
                bonus: _,
                player,
                ball,
            } => {
                let restored = self
                    .mode_stack
                    .restore_for_player_ball_start(self.players.current_player_mut());
                self.enable_restored_mode_shows(&restored);
                self.begin_next_ball(
                    player,
                    ball,
                    format!("PLAYER {player}"),
                    format!("BALL {ball}"),
                    time_us,
                );
            }
            BallAdvanceOutcome::GameOver {
                bonus: _,
                match_result,
            } => {
                self.game_state = GamePhase::GameOver;
                self.pre_service_phase = GamePhase::GameOver;
                self.pending_commands
                    .push(HardwareCommand::FlippersEnable { enabled: false });
                if let Some(m) = match_result {
                    let sub = if m.winning_players.is_empty() {
                        format!("MATCH {:02}", m.drawn_digits)
                    } else {
                        self.bus.push(GameEvent::new(
                            time_us,
                            "ev_match_won",
                            EventSource::System,
                        ));
                        format!("MATCH {:02} WINNER!", m.drawn_digits)
                    };
                    self.set_banner("GAME OVER", sub, 0.0);
                } else {
                    self.set_banner("GAME OVER", "PRESS START", 0.0);
                }
                self.bus
                    .push(GameEvent::new(time_us, "ev_game_over", EventSource::System));
            }
        }
    }

    fn enable_restored_mode_shows(&mut self, restored: &[pinball_schema::ModeDef]) {
        for def in restored {
            for lb in &def.light_shows {
                if lb.while_active {
                    self.shows.start_show(&lb.show_id);
                }
            }
        }
    }

    fn begin_next_ball(
        &mut self,
        player: u8,
        ball: u8,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        time_us: u64,
    ) {
        self.game_state = GamePhase::InProgress;
        self.pre_service_phase = GamePhase::InProgress;
        self.trough_eject_grace_s = 0.35;
        self.pending_commands
            .push(HardwareCommand::FlippersEnable { enabled: true });
        if let Some(tid) = &self.trough_id {
            self.pending_commands.push(HardwareCommand::KickTrough {
                trough_id: tid.clone(),
                count: 1,
            });
        }
        self.set_banner(title, subtitle, 2.5);
        self.journal.record(
            time_us,
            JournalPayload::BallChanged {
                player,
                ball,
                balls_in_play: self.players.balls_in_play,
            },
        );
        self.bus
            .push(GameEvent::new(time_us, "ev_ball_started", EventSource::System));
    }
}
