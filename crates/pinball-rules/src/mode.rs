use crate::events::{EventBus, EventSource, GameEvent};
use crate::player::PlayerState;
use pinball_schema::{
    CounterDef, FlipLockConfig, HardwareCommand, MechanismDef, ModeDef, MultiballDef,
    RuleAction, RuleCondition, RulesDef, SequenceDef, ShotDef, StateMachineDef, SwitchEventMapping,
    TablePackage, TimerDef, WizardRequirementDef,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone)]
pub struct SwitchMappingRuntime {
    pub def: SwitchEventMapping,
    pub last_fired_us: Option<u64>,
}

impl SwitchMappingRuntime {
    pub fn new(def: SwitchEventMapping) -> Self {
        Self {
            def,
            last_fired_us: None,
        }
    }

    pub fn try_fire(&mut self, closed: bool, time_us: u64) -> Option<String> {
        let edge_matches = (closed && self.def.on_close) || (!closed && self.def.on_open);
        if !edge_matches {
            return None;
        }
        let min_us = (self.def.min_interval_ms.max(0.0) * 1000.0).round() as u64;
        if let Some(prev) = self.last_fired_us {
            if time_us.saturating_sub(prev) < min_us {
                return None;
            }
        }
        self.last_fired_us = Some(time_us);
        Some(self.def.event_name.clone())
    }
}

#[derive(Debug, Clone)]
pub struct ShotTracker {
    pub def: ShotDef,
    pub step_idx: usize,
    pub started_us: u64,
}

impl ShotTracker {
    pub fn new(def: ShotDef) -> Self {
        Self {
            def,
            step_idx: 0,
            started_us: 0,
        }
    }

    pub fn reset(&mut self) {
        self.step_idx = 0;
        self.started_us = 0;
    }

    pub fn on_switch_closed(&mut self, switch_id: &str, time_us: u64) -> Option<String> {
        if self.def.switches.is_empty() {
            return None;
        }
        if self.def.cancel_switches.iter().any(|s| s == switch_id) {
            self.reset();
            return None;
        }
        if self.step_idx > 0 {
            if let Some(w_s) = self.def.window_s {
                let win_us = (w_s.max(0.0) * 1_000_000.0).round() as u64;
                if time_us.saturating_sub(self.started_us) > win_us {
                    self.reset();
                }
            }
        }
        if self.def.switches[self.step_idx] == switch_id {
            if self.step_idx == 0 {
                self.started_us = time_us;
            }
            self.step_idx += 1;
            if self.step_idx >= self.def.switches.len() {
                self.step_idx = 0;
                return Some(self.def.event_name.clone());
            }
        } else if self.step_idx > 0 && self.def.switches[0] == switch_id {
            self.step_idx = 1;
            self.started_us = time_us;
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct SequenceTracker {
    pub def: SequenceDef,
    pub step_idx: usize,
    pub last_step_us: u64,
}

impl SequenceTracker {
    pub fn new(def: SequenceDef) -> Self {
        Self {
            def,
            step_idx: 0,
            last_step_us: 0,
        }
    }

    pub fn reset(&mut self) {
        self.step_idx = 0;
        self.last_step_us = 0;
    }

    pub fn on_event(&mut self, ev: &GameEvent, reset_suppressed: bool) -> Option<String> {
        if self.def.steps.is_empty() {
            return None;
        }
        if self.step_idx > 0 {
            if let Some(w_s) = self.def.window_s {
                let win_us = (w_s.max(0.0) * 1_000_000.0).round() as u64;
                if ev.time_us.saturating_sub(self.last_step_us) > win_us {
                    self.reset();
                }
            }
        }

        if ev.name == self.def.steps[self.step_idx] {
            self.last_step_us = ev.time_us;
            self.step_idx += 1;
            if self.step_idx >= self.def.steps.len() {
                self.step_idx = 0;
                return Some(self.def.event_name.clone());
            }
            return None;
        }

        if self.step_idx > 0 && ev.name == self.def.steps[0] {
            self.step_idx = 1;
            self.last_step_us = ev.time_us;
            return None;
        }

        if self.def.reset_on_miss && !reset_suppressed {
            if matches!(ev.source, EventSource::Shot(_) | EventSource::Switch(_)) {
                self.reset();
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimerRuntime {
    pub def: TimerDef,
    pub remaining_s: f64,
    pub running: bool,
    pub last_whole_sec: i64,
}

impl TimerRuntime {
    pub fn new(def: TimerDef) -> Self {
        let remaining_s = def.duration_s.max(0.0);
        let running = def.start_on_mode_start && remaining_s > 0.0;
        let last_whole_sec = remaining_s.ceil() as i64;
        Self {
            def,
            remaining_s,
            running,
            last_whole_sec,
        }
    }

    pub fn reset(&mut self) {
        self.remaining_s = self.def.duration_s.max(0.0);
        self.running = self.remaining_s > 0.0;
        self.last_whole_sec = self.remaining_s.ceil() as i64;
    }

    pub fn tick(&mut self, dt_s: f64) -> (bool, bool) {
        if !self.running {
            return (false, false);
        }
        self.remaining_s = (self.remaining_s - dt_s).max(0.0);
        let whole = self.remaining_s.ceil() as i64;
        let ticked = whole < self.last_whole_sec && self.remaining_s > 0.0;
        self.last_whole_sec = whole;
        if self.remaining_s <= 0.0 {
            self.running = false;
            (ticked, true)
        } else {
            (ticked, false)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CounterRuntime {
    pub def: CounterDef,
    pub owner_mode_id: String,
    pub value: f64,
    pub was_zero: bool,
    pub was_max: bool,
}

impl CounterRuntime {
    pub fn new(def: CounterDef, owner_mode_id: impl Into<String>, initial_override: Option<f64>) -> Self {
        let lo = def.min.min(def.max);
        let hi = def.max.max(def.min);
        let value = initial_override.unwrap_or(def.initial).clamp(lo, hi);
        let was_zero = value <= lo + 1e-9;
        let was_max = value >= hi - 1e-9;
        Self {
            def,
            owner_mode_id: owner_mode_id.into(),
            value,
            was_zero,
            was_max,
        }
    }

    pub fn set_value(&mut self, new_value: f64) -> Option<String> {
        let lo = self.def.min.min(self.def.max);
        let hi = self.def.max.max(self.def.min);
        self.value = new_value.clamp(lo, hi);
        self.check_thresholds(lo, hi)
    }

    pub fn add_delta(&mut self, delta: f64) -> Option<String> {
        self.set_value(self.value + delta)
    }

    pub fn tick(&mut self, dt_s: f64) -> Option<String> {
        let drain = self.def.drain_per_sec.unwrap_or(0.0);
        let regen = self.def.regen_per_sec.unwrap_or(0.0);
        let net = regen - drain;
        if net.abs() <= 1e-12 {
            return None;
        }
        self.add_delta(net * dt_s)
    }

    fn check_thresholds(&mut self, lo: f64, hi: f64) -> Option<String> {
        let mut emitted = None;
        if self.value <= lo + 1e-9 {
            if !self.was_zero {
                self.was_zero = true;
                emitted = self.def.on_zero_event.clone();
            }
        } else {
            self.was_zero = false;
        }

        if self.value >= hi - 1e-9 {
            if !self.was_max {
                self.was_max = true;
                if emitted.is_none() {
                    emitted = self.def.on_max_event.clone();
                }
            }
        } else {
            self.was_max = false;
        }
        emitted
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateMachineRuntime {
    pub def: StateMachineDef,
    pub current_state: String,
}

impl StateMachineRuntime {
    pub fn new(def: StateMachineDef, saved_state: Option<String>) -> Self {
        let current_state = saved_state.unwrap_or_else(|| def.initial_state.clone());
        Self { def, current_state }
    }
}

#[derive(Debug, Clone)]
pub struct ActiveModeRuntime {
    pub def: ModeDef,
    pub timers: BTreeMap<String, TimerRuntime>,
    pub timer_order: Vec<String>,
    pub state_machines: BTreeMap<String, StateMachineRuntime>,
    pub active_order: u64,
    pub blocked_set: BTreeSet<String>,
}

impl ActiveModeRuntime {
    pub fn new(
        def: ModeDef,
        active_order: u64,
        saved_sm_states: Option<&BTreeMap<String, String>>,
    ) -> Self {
        let mut timers = BTreeMap::new();
        let mut timer_order = Vec::with_capacity(def.timers.len());
        for t in &def.timers {
            timer_order.push(t.id.clone());
            timers.insert(t.id.clone(), TimerRuntime::new(t.clone()));
        }

        let mut state_machines = BTreeMap::new();
        for sm in &def.state_machines {
            let saved = saved_sm_states.and_then(|m| m.get(&sm.id)).cloned();
            state_machines.insert(sm.id.clone(), StateMachineRuntime::new(sm.clone(), saved));
        }

        let blocked_set = def.block_events.iter().cloned().collect();
        Self {
            def,
            timers,
            timer_order,
            state_machines,
            active_order,
            blocked_set,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MultiballRuntime {
    pub def: MultiballDef,
    pub active: bool,
    pub ball_save_remaining_s: f64,
    pub pending_auto_launches: u8,
    pub auto_launch_timer_s: f64,
}

impl MultiballRuntime {
    pub fn new(def: MultiballDef) -> Self {
        Self {
            def,
            active: false,
            ball_save_remaining_s: 0.0,
            pending_auto_launches: 0,
            auto_launch_timer_s: 0.0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FlipLockOutcome {
    pub commands: Vec<HardwareCommand>,
    pub event: Option<String>,
}

/// Data-driven timed flipper coil hold activated by Action Button or configured input (`MC-7`, `RG`).
#[derive(Debug, Clone)]
pub struct FlipLockRuntime {
    pub config: FlipLockConfig,
    pub coil_id: String,
    pub hold_pwm: f64,
    pub max_hold_s: f64,
    pub active: bool,
    pub hold_remaining_s: f64,
    pub cooldown_remaining_s: f64,
    pub toggle_debounce_s: f64,
}

impl FlipLockRuntime {
    pub fn from_table(config: FlipLockConfig, table: &TablePackage) -> Self {
        let mut coil_id = format!("coil_{}", config.mechanism_id);
        let mut mech_max_s = config.max_hold_s;
        for mech in &table.mechanisms {
            if let MechanismDef::Flipper {
                id,
                coil_id: cid,
                hold_lock_max_s,
                ..
            } = mech
            {
                if id == &config.mechanism_id {
                    coil_id = cid.clone();
                    if let Some(limit) = hold_lock_max_s {
                        if *limit > 0.0 {
                            mech_max_s = mech_max_s.min(*limit);
                        }
                    }
                    break;
                }
            }
        }
        let hold_pwm = table
            .wiring
            .coils
            .iter()
            .find(|c| c.id == coil_id)
            .map(|c| c.hold_pwm.max(0.25))
            .unwrap_or(0.35);

        Self {
            config,
            coil_id,
            hold_pwm,
            max_hold_s: mech_max_s.max(0.05),
            active: false,
            hold_remaining_s: 0.0,
            cooldown_remaining_s: 0.0,
            toggle_debounce_s: 0.0,
        }
    }

    pub fn trigger(
        &mut self,
        input_name: &str,
        switch_states: &BTreeMap<String, bool>,
        tilted: bool,
    ) -> FlipLockOutcome {
        if !self.config.enabled || tilted || input_name != self.config.trigger_input {
            return FlipLockOutcome::default();
        }
        if self.active {
            if self.toggle_debounce_s <= 0.0 {
                return self.release();
            }
            return FlipLockOutcome::default();
        }
        if self.cooldown_remaining_s > 0.0 {
            return FlipLockOutcome::default();
        }
        if self.config.require_ball_in_zone && !Self::ball_in_zone_from_switches(switch_states) {
            return FlipLockOutcome::default();
        }

        self.active = true;
        self.hold_remaining_s = self.max_hold_s;
        self.toggle_debounce_s = 0.05;
        FlipLockOutcome {
            commands: vec![
                HardwareCommand::CoilPulse {
                    coil_id: self.coil_id.clone(),
                    duration_ms: 40.0,
                    power: 1.0,
                },
                HardwareCommand::CoilHold {
                    coil_id: self.coil_id.clone(),
                    pwm: self.hold_pwm,
                },
            ],
            event: self.config.active_event.clone(),
        }
    }

    pub fn tick(&mut self, dt_s: f64) -> FlipLockOutcome {
        if self.toggle_debounce_s > 0.0 {
            self.toggle_debounce_s = (self.toggle_debounce_s - dt_s).max(0.0);
        }
        if self.cooldown_remaining_s > 0.0 {
            self.cooldown_remaining_s = (self.cooldown_remaining_s - dt_s).max(0.0);
        }
        if self.active {
            self.hold_remaining_s -= dt_s;
            if self.hold_remaining_s <= 0.0 {
                return self.release();
            }
        }
        FlipLockOutcome::default()
    }

    pub fn release(&mut self) -> FlipLockOutcome {
        if !self.active {
            return FlipLockOutcome::default();
        }
        self.active = false;
        self.hold_remaining_s = 0.0;
        self.cooldown_remaining_s = self.config.cooldown_s.max(0.0);
        FlipLockOutcome {
            commands: vec![HardwareCommand::CoilRelease {
                coil_id: self.coil_id.clone(),
            }],
            event: self.config.release_event.clone(),
        }
    }

    fn ball_in_zone_from_switches(switch_states: &BTreeMap<String, bool>) -> bool {
        let mut saw_zone_switch = false;
        for (sw, &closed) in switch_states {
            if sw.contains("flip_lock") || sw.contains("fliplock") || sw.contains("mini_zone") {
                saw_zone_switch = true;
                if closed {
                    return true;
                }
            }
        }
        !saw_zone_switch
    }
}

/// Evaluates declarative `RuleCondition` expressions against mode & player state.
pub fn eval_condition(
    cond: &RuleCondition,
    active_modes: &[ActiveModeRuntime],
    counters: &BTreeMap<String, CounterRuntime>,
    player: &PlayerState,
    balls_in_play: u8,
) -> bool {
    match cond {
        RuleCondition::ModeActive { mode_id } => {
            active_modes.iter().any(|m| &m.def.id == mode_id)
        }
        RuleCondition::ModeInactive { mode_id } => {
            !active_modes.iter().any(|m| &m.def.id == mode_id)
        }
        RuleCondition::StateIs {
            mode_id,
            machine_id,
            state,
        } => active_modes
            .iter()
            .find(|m| &m.def.id == mode_id)
            .and_then(|m| m.state_machines.get(machine_id))
            .map(|sm| &sm.current_state == state)
            .unwrap_or(false),
        RuleCondition::FlagSet { flag } => player.flags.contains(flag),
        RuleCondition::FlagUnset { flag } => !player.flags.contains(flag),
        RuleCondition::CounterAtLeast { counter_id, value } => {
            let cur = counters
                .get(counter_id)
                .map(|c| c.value)
                .or_else(|| player.persistent_counters.get(counter_id).copied())
                .unwrap_or(0.0);
            cur + 1e-9 >= *value
        }
        RuleCondition::CounterAtMost { counter_id, value } => {
            let cur = counters
                .get(counter_id)
                .map(|c| c.value)
                .or_else(|| player.persistent_counters.get(counter_id).copied())
                .unwrap_or(0.0);
            cur <= *value + 1e-9
        }
        RuleCondition::BallsInPlayAtLeast { count } => balls_in_play >= *count,
        RuleCondition::All { conditions } => conditions
            .iter()
            .all(|c| eval_condition(c, active_modes, counters, player, balls_in_play)),
        RuleCondition::Any { conditions } => conditions
            .iter()
            .any(|c| eval_condition(c, active_modes, counters, player, balls_in_play)),
    }
}

/// Lightweight deterministic embedded script parser for `ModeDef.script` (`LM-9`).
///
/// Supported syntax per line:
/// `on <event_name>: <stmt>; <stmt>`
/// where `<stmt>` may be `score(<u64>)`, `emit(<event>)`, `flag(<name>, true|false)`,
/// `counter(<id>, <delta>)`, `start_mode(<id>)`, `stop_mode(<id>)`, `banner(<title>, <subtitle>)`.
pub fn parse_script_actions_for_event(script: &str, event_name: &str) -> Vec<RuleAction> {
    let mut actions = Vec::new();
    for raw_line in script.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let body = if let Some(rest) = line.strip_prefix("on ") {
            let Some((ev_part, act_part)) = rest.split_once(':') else {
                continue;
            };
            if ev_part.trim() != event_name {
                continue;
            }
            act_part
        } else if event_name == "__on_mode_start" {
            line
        } else {
            continue;
        };

        for stmt in body.split(';') {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            if let Some(arg) = strip_call(s, "score") {
                if let Ok(pts) = arg.trim().parse::<u64>() {
                    actions.push(RuleAction::AddScore {
                        points: pts,
                        multiplier_ids: Vec::new(),
                        tags: Vec::new(),
                    });
                }
            } else if let Some(arg) = strip_call(s, "emit") {
                actions.push(RuleAction::EmitEvent {
                    event_name: unquote(arg),
                });
            } else if let Some(arg) = strip_call(s, "flag") {
                if let Some((f, v)) = arg.split_once(',') {
                    let val = v.trim().eq_ignore_ascii_case("true");
                    actions.push(RuleAction::SetFlag {
                        flag: unquote(f),
                        value: val,
                    });
                }
            } else if let Some(arg) = strip_call(s, "counter") {
                if let Some((cid, d)) = arg.split_once(',') {
                    if let Ok(delta) = d.trim().parse::<f64>() {
                        actions.push(RuleAction::AddCounter {
                            counter_id: unquote(cid),
                            delta,
                        });
                    }
                }
            } else if let Some(arg) = strip_call(s, "start_mode") {
                actions.push(RuleAction::StartMode {
                    mode_id: unquote(arg),
                });
            } else if let Some(arg) = strip_call(s, "stop_mode") {
                actions.push(RuleAction::StopMode {
                    mode_id: unquote(arg),
                });
            } else if let Some(arg) = strip_call(s, "banner") {
                let (title, sub) = arg.split_once(',').unwrap_or((arg, ""));
                actions.push(RuleAction::DisplayBanner {
                    title: unquote(title),
                    subtitle: unquote(sub),
                    duration_s: 2.5,
                });
            }
        }
    }
    actions
}

fn strip_call<'a>(s: &'a str, fn_name: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(fn_name)?.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner)
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// Manages stacked declarative modes, shots, sequences, counters, multiballs, flip-lock, and wizard unlocks.
#[derive(Debug, Clone)]
pub struct ModeStack {
    pub mode_defs: BTreeMap<String, ModeDef>,
    pub mode_order: Vec<String>,
    pub active_modes: Vec<ActiveModeRuntime>,
    pub counters: BTreeMap<String, CounterRuntime>,
    pub counter_order: Vec<String>,
    pub switch_mappings: Vec<SwitchMappingRuntime>,
    pub shot_trackers: Vec<ShotTracker>,
    pub sequence_trackers: Vec<SequenceTracker>,
    pub multiballs: BTreeMap<String, MultiballRuntime>,
    pub multiball_order: Vec<String>,
    pub flip_lock: Option<FlipLockRuntime>,
    pub wizard_requirements: Vec<WizardRequirementDef>,
    next_active_order: u64,
}

impl ModeStack {
    pub fn from_table(table: &TablePackage) -> Self {
        let rules: &RulesDef = &table.rules;
        let mut mode_defs = BTreeMap::new();
        let mut mode_order = Vec::with_capacity(rules.modes.len());
        for m in &rules.modes {
            mode_order.push(m.id.clone());
            mode_defs.insert(m.id.clone(), m.clone());
        }

        let switch_mappings = rules
            .switch_events
            .iter()
            .cloned()
            .map(SwitchMappingRuntime::new)
            .collect();
        let shot_trackers = rules.shots.iter().cloned().map(ShotTracker::new).collect();
        let sequence_trackers = rules
            .sequences
            .iter()
            .cloned()
            .map(SequenceTracker::new)
            .collect();

        let mut multiballs = BTreeMap::new();
        let mut multiball_order = Vec::with_capacity(rules.multiballs.len());
        for mb in &rules.multiballs {
            multiball_order.push(mb.id.clone());
            multiballs.insert(mb.id.clone(), MultiballRuntime::new(mb.clone()));
        }

        let flip_lock = rules
            .flip_lock
            .clone()
            .map(|cfg| FlipLockRuntime::from_table(cfg, table));

        Self {
            mode_defs,
            mode_order,
            active_modes: Vec::new(),
            counters: BTreeMap::new(),
            counter_order: Vec::new(),
            switch_mappings,
            shot_trackers,
            sequence_trackers,
            multiballs,
            multiball_order,
            flip_lock,
            wizard_requirements: rules.wizard_requirements.clone(),
            next_active_order: 1,
        }
    }

    pub fn reset_all(&mut self) {
        self.active_modes.clear();
        self.counters.clear();
        self.counter_order.clear();
        for sw in &mut self.switch_mappings {
            sw.last_fired_us = None;
        }
        for s in &mut self.shot_trackers {
            s.reset();
        }
        for seq in &mut self.sequence_trackers {
            seq.reset();
        }
        for mb in self.multiballs.values_mut() {
            mb.active = false;
            mb.ball_save_remaining_s = 0.0;
            mb.pending_auto_launches = 0;
            mb.auto_launch_timer_s = 0.0;
        }
        if let Some(fl) = &mut self.flip_lock {
            fl.active = false;
            fl.hold_remaining_s = 0.0;
            fl.cooldown_remaining_s = 0.0;
            fl.toggle_debounce_s = 0.0;
        }
        self.next_active_order = 1;
    }

    pub fn is_mode_active(&self, mode_id: &str) -> bool {
        self.active_modes.iter().any(|m| m.def.id == mode_id)
    }

    pub fn active_mode_ids(&self) -> Vec<String> {
        self.active_modes.iter().map(|m| m.def.id.clone()).collect()
    }

    pub fn sort_modes(&mut self) {
        self.active_modes.sort_by(|a, b| {
            b.def
                .priority
                .cmp(&a.def.priority)
                .then_with(|| a.active_order.cmp(&b.active_order))
        });
    }

    pub fn activate_mode(
        &mut self,
        mode_id: &str,
        player: &mut PlayerState,
    ) -> Option<ModeDef> {
        if self.is_mode_active(mode_id) {
            return None;
        }
        let def = self.mode_defs.get(mode_id)?.clone();
        let saved_sm = player
            .persistent_mode_data
            .get(mode_id)
            .map(|p| &p.state_machines);
        let order = self.next_active_order;
        self.next_active_order = self.next_active_order.saturating_add(1);

        // Initialize counters owned by this mode.
        for c_def in &def.counters {
            let initial_override = if c_def.persist_per_player {
                player.persistent_counters.get(&c_def.id).copied()
            } else {
                None
            };
            if !self.counter_order.iter().any(|id| id == &c_def.id) {
                self.counter_order.push(c_def.id.clone());
            }
            self.counters.insert(
                c_def.id.clone(),
                CounterRuntime::new(c_def.clone(), mode_id, initial_override),
            );
        }

        if def.persist_per_player {
            player.persistent_active_modes.insert(def.id.clone());
        }

        let runtime = ActiveModeRuntime::new(def.clone(), order, saved_sm);
        self.active_modes.push(runtime);
        self.sort_modes();
        Some(def)
    }

    pub fn deactivate_mode(&mut self, mode_id: &str, player: &mut PlayerState) -> Option<ModeDef> {
        let pos = self.active_modes.iter().position(|m| m.def.id == mode_id)?;
        let removed = self.active_modes.remove(pos);

        if removed.def.persist_per_player {
            player.persistent_active_modes.remove(mode_id);
            let mut sm_map = BTreeMap::new();
            for (k, sm) in &removed.state_machines {
                sm_map.insert(k.clone(), sm.current_state.clone());
            }
            player
                .persistent_mode_data
                .entry(mode_id.to_string())
                .or_default()
                .state_machines = sm_map;
        }

        // Persist counters marked `persist_per_player`; remove non-persistent ones owned by this mode.
        let mut to_remove = Vec::new();
        for (cid, c) in &self.counters {
            if c.owner_mode_id == mode_id {
                if c.def.persist_per_player {
                    player.persistent_counters.insert(cid.clone(), c.value);
                } else {
                    to_remove.push(cid.clone());
                }
            }
        }
        for cid in to_remove {
            self.counters.remove(&cid);
            self.counter_order.retain(|x| x != &cid);
        }

        *player
            .mode_completions
            .entry(mode_id.to_string())
            .or_insert(0) += 1;

        Some(removed.def)
    }

    /// Saves current player's persistent mode state and resets runtime stack for ball end / player switch.
    pub fn save_and_reset_for_ball_end(&mut self, player: &mut PlayerState) {
        player.persistent_active_modes.clear();
        for m in &self.active_modes {
            if m.def.persist_per_player {
                player.persistent_active_modes.insert(m.def.id.clone());
                let entry = player
                    .persistent_mode_data
                    .entry(m.def.id.clone())
                    .or_default();
                entry.state_machines.clear();
                for (sm_id, sm) in &m.state_machines {
                    entry.state_machines.insert(sm_id.clone(), sm.current_state.clone());
                }
            }
        }
        for (cid, c) in &self.counters {
            if c.def.persist_per_player {
                player.persistent_counters.insert(cid.clone(), c.value);
            }
        }

        self.active_modes.clear();
        self.counters.clear();
        self.counter_order.clear();
        for s in &mut self.shot_trackers {
            s.reset();
        }
        for seq in &mut self.sequence_trackers {
            seq.reset();
        }
        for mb in self.multiballs.values_mut() {
            mb.active = false;
            mb.ball_save_remaining_s = 0.0;
            mb.pending_auto_launches = 0;
            mb.auto_launch_timer_s = 0.0;
        }
        if let Some(fl) = &mut self.flip_lock {
            fl.active = false;
            fl.hold_remaining_s = 0.0;
            fl.cooldown_remaining_s = 0.0;
        }
    }

    /// Restores persistent modes/counters when a player begins their next ball (`LM-10`).
    pub fn restore_for_player_ball_start(&mut self, player: &mut PlayerState) -> Vec<ModeDef> {
        let persistent_ids: Vec<String> = player.persistent_active_modes.iter().cloned().collect();
        let mut started = Vec::new();
        for mode_id in persistent_ids {
            if let Some(def) = self.activate_mode(&mode_id, player) {
                started.push(def);
            }
        }
        started
    }

    pub fn tick_timers_and_counters(&mut self, dt_s: f64, time_us: u64, bus: &mut EventBus) {
        // Tick active mode timers in deterministic priority order.
        for m in &mut self.active_modes {
            let mode_id = m.def.id.clone();
            for tid in &m.timer_order {
                if let Some(timer) = m.timers.get_mut(tid) {
                    let (ticked, expired) = timer.tick(dt_s);
                    if ticked {
                        if let Some(ev) = &timer.def.tick_event {
                            bus.push(GameEvent::new(
                                time_us,
                                ev.clone(),
                                EventSource::Timer {
                                    mode_id: mode_id.clone(),
                                    timer_id: tid.clone(),
                                },
                            ));
                        }
                    }
                    if expired && !timer.def.expire_event.is_empty() {
                        bus.push(GameEvent::new(
                            time_us,
                            timer.def.expire_event.clone(),
                            EventSource::Timer {
                                mode_id: mode_id.clone(),
                                timer_id: tid.clone(),
                            },
                        ));
                    }
                }
            }
        }

        // Tick regenerating/draining counters (`drain_per_sec` / `regen_per_sec`).
        for cid in &self.counter_order {
            if let Some(counter) = self.counters.get_mut(cid) {
                if let Some(ev) = counter.tick(dt_s) {
                    bus.push(GameEvent::new(
                        time_us,
                        ev,
                        EventSource::Counter {
                            mode_id: counter.owner_mode_id.clone(),
                            counter_id: cid.clone(),
                        },
                    ));
                }
            }
        }

        // Tick active multiball ball-save timers.
        for mb in self.multiballs.values_mut() {
            if mb.active && mb.ball_save_remaining_s > 0.0 {
                mb.ball_save_remaining_s = (mb.ball_save_remaining_s - dt_s).max(0.0);
            }
        }
    }

    pub fn highest_blocking_priority(&self, event_name: &str) -> Option<i32> {
        self.active_modes
            .iter()
            .find(|m| m.blocked_set.contains(event_name))
            .map(|m| m.def.priority)
    }

    pub fn check_wizard_unlocks(
        &self,
        player: &mut PlayerState,
        observed_events: &BTreeSet<String>,
        time_us: u64,
        bus: &mut EventBus,
    ) {
        for wiz in &self.wizard_requirements {
            if player.unlocked_wizards.contains(&wiz.id) {
                continue;
            }
            let req_ok = wiz
                .required_events_or_flags
                .iter()
                .all(|req| player.flags.contains(req) || observed_events.contains(req));
            if !req_ok {
                continue;
            }
            let comp_ok = wiz.min_completions.iter().all(|(mode_id, min_cnt)| {
                player.mode_completions.get(mode_id).copied().unwrap_or(0) >= *min_cnt
            });
            if comp_ok {
                player.unlocked_wizards.insert(wiz.id.clone());
                if !wiz.unlock_event.is_empty() {
                    bus.push(GameEvent::new(
                        time_us,
                        wiz.unlock_event.clone(),
                        EventSource::Wizard(wiz.id.clone()),
                    ));
                }
            }
        }
    }
}
