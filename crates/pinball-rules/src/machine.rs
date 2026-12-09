use crate::RulesEngine;
use pinball_core::{PhysicsWorld, ReplayPlayer, ReplayRecorder};
use pinball_schema::{
    AudioEvent, DrillStatus, DrillTechnique, FrameSnapshot, GamePhase, HardwareCommand,
    InputEvent, LampSnapshot, MachineTuning, MechanismDef, SimCommand, SwitchEvent,
    TablePackage, Vec3, WorkshopDrillDef, WorkshopSnapshot, DT_MICROSECONDS, DT_SECONDS,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_BUFFERED_AUDIO_EVENTS: usize = 512;

#[derive(Debug, Clone, Default)]
struct DrillRecord {
    attempts: u32,
    successes: u32,
}

#[derive(Debug, Clone)]
struct ActiveDrillSession {
    def: WorkshopDrillDef,
    status: DrillStatus,
    elapsed_s: f64,
    hold_accum_s: f64,
    hit_switches: BTreeSet<String>,
    flipper_presses: u32,
    nudge_count: u32,
    message: String,
}

/// Guided flipper/nudge technique drill evaluator (`UX-9`, `PI-1`).
///
/// Supports all `DrillTechnique` variants (`Cradle`, `DeadFlip`, `PostPass`, `TapPass`,
/// `LiveCatch`, `DropCatch`, `NudgePass`, `BackhandShot`, `Custom`) purely from
/// `TablePackage.rules.workshop_drills`.
#[derive(Debug, Clone)]
pub struct WorkshopEvaluator {
    drills: BTreeMap<String, WorkshopDrillDef>,
    history: BTreeMap<String, DrillRecord>,
    active: Option<ActiveDrillSession>,
}

impl WorkshopEvaluator {
    pub fn new(table: &TablePackage) -> Self {
        let mut drills = BTreeMap::new();
        for d in &table.rules.workshop_drills {
            drills.insert(d.id.clone(), d.clone());
        }
        Self {
            drills,
            history: BTreeMap::new(),
            active: None,
        }
    }

    pub fn get_drill(&self, drill_id: &str) -> Option<&WorkshopDrillDef> {
        self.drills.get(drill_id)
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_running(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|s| s.status == DrillStatus::Running)
    }

    pub fn clear(&mut self) {
        self.active = None;
    }

    pub fn start_drill(&mut self, def: WorkshopDrillDef) {
        let prompt = technique_prompt(def.technique, &def);
        self.active = Some(ActiveDrillSession {
            def,
            status: DrillStatus::Running,
            elapsed_s: 0.0,
            hold_accum_s: 0.0,
            hit_switches: BTreeSet::new(),
            flipper_presses: 0,
            nudge_count: 0,
            message: prompt,
        });
    }

    pub fn restart_current_drill(&mut self, world: &mut PhysicsWorld) -> bool {
        let Some(def) = self.active.as_ref().map(|s| s.def.clone()) else {
            return false;
        };
        world.reset_balls();
        world.reset_tilt_for_new_ball();
        world.place_ball(
            Some(0),
            def.ball_spawn_pos,
            def.ball_spawn_vel,
            def.ball_spawn_omega,
        );
        self.start_drill(def);
        true
    }

    pub fn record_input(&mut self, input: InputEvent) {
        let Some(session) = self.active.as_mut() else {
            return;
        };
        if session.status != DrillStatus::Running {
            return;
        }
        match input {
            InputEvent::LeftFlipper(true)
            | InputEvent::RightFlipper(true)
            | InputEvent::ActionButton(true) => {
                session.flipper_presses = session.flipper_presses.saturating_add(1);
            }
            InputEvent::Nudge { .. } => {
                session.nudge_count = session.nudge_count.saturating_add(1);
            }
            _ => {}
        }
    }

    pub fn update(&mut self, world: &PhysicsWorld, switch_events: &[SwitchEvent], dt_s: f64) {
        let outcome: Option<(bool, String)> = {
            let Some(session) = self.active.as_mut() else {
                return;
            };
            if session.status != DrillStatus::Running {
                return;
            }

            session.elapsed_s += dt_s;
            for ev in switch_events {
                if ev.closed {
                    session.hit_switches.insert(ev.switch_id.clone());
                }
            }

            let switches_ok = session.def.success_switch_ids.is_empty()
                || session
                    .def
                    .success_switch_ids
                    .iter()
                    .all(|sw| session.hit_switches.contains(sw));

            if let Some(ball) = world.balls().iter().find(|b| b.in_play) {
                // Detect drain before trough capture if ball crosses below flipper drain line.
                let min_zone_y = session.def.target_zone_min.map_or(0.08, |v| v.y.min(0.08));
                if ball.pos.y < (min_zone_y - 0.045).max(0.02) && ball.vel.y < 0.0 {
                    Some((false, fail_drain_message(session.def.technique, &session.def)))
                } else {
                    let speed = ball.vel.norm();
                    let speed_ok = session
                        .def
                        .max_exit_speed_mps
                        .is_none_or(|max_s| speed <= max_s);

                    let has_zone =
                        session.def.target_zone_min.is_some() && session.def.target_zone_max.is_some();
                    let in_zone = match (session.def.target_zone_min, session.def.target_zone_max) {
                        (Some(zmin), Some(zmax)) => point_in_aabb(ball.pos, zmin, zmax),
                        _ => true,
                    };

                    if has_zone {
                        if in_zone && speed_ok {
                            session.hold_accum_s += dt_s;
                            if session.def.required_hold_s > 0.0 {
                                session.message = format!(
                                    "{}: holding steady ({:.2}/{:.2}s)",
                                    session.def.name,
                                    session.hold_accum_s.min(session.def.required_hold_s),
                                    session.def.required_hold_s
                                );
                            }
                        } else {
                            session.hold_accum_s = 0.0;
                        }

                        if in_zone
                            && speed_ok
                            && switches_ok
                            && session.hold_accum_s >= session.def.required_hold_s
                        {
                            Some((true, success_message(session.def.technique, &session.def)))
                        } else if session.elapsed_s >= session.def.timeout_s.max(0.1) {
                            Some((
                                false,
                                format!(
                                    "{}: timed out after {:.1}s",
                                    session.def.name, session.def.timeout_s
                                ),
                            ))
                        } else {
                            None
                        }
                    } else if !session.def.success_switch_ids.is_empty() {
                        if switches_ok && speed_ok {
                            session.hold_accum_s += dt_s;
                            if session.hold_accum_s >= session.def.required_hold_s {
                                Some((true, success_message(session.def.technique, &session.def)))
                            } else {
                                None
                            }
                        } else if session.elapsed_s >= session.def.timeout_s.max(0.1) {
                            Some((
                                false,
                                format!(
                                    "{}: timed out after {:.1}s",
                                    session.def.name, session.def.timeout_s
                                ),
                            ))
                        } else {
                            None
                        }
                    } else if speed_ok {
                        session.hold_accum_s += dt_s;
                        if session.hold_accum_s >= session.def.required_hold_s {
                            Some((true, success_message(session.def.technique, &session.def)))
                        } else if session.elapsed_s >= session.def.timeout_s.max(0.1) {
                            Some((
                                false,
                                format!(
                                    "{}: timed out after {:.1}s",
                                    session.def.name, session.def.timeout_s
                                ),
                            ))
                        } else {
                            None
                        }
                    } else {
                        session.hold_accum_s = 0.0;
                        if session.elapsed_s >= session.def.timeout_s.max(0.1) {
                            Some((
                                false,
                                format!(
                                    "{}: timed out after {:.1}s",
                                    session.def.name, session.def.timeout_s
                                ),
                            ))
                        } else {
                            None
                        }
                    }
                }
            } else {
                Some((false, fail_drain_message(session.def.technique, &session.def)))
            }
        };

        if let Some((passed, msg)) = outcome {
            self.finish_attempt(passed, msg);
        }
    }

    fn finish_attempt(&mut self, passed: bool, message: String) {
        let Some(session) = self.active.as_mut() else {
            return;
        };
        session.status = if passed {
            DrillStatus::Passed
        } else {
            DrillStatus::Failed
        };
        session.message = message;

        let rec = self.history.entry(session.def.id.clone()).or_default();
        rec.attempts = rec.attempts.saturating_add(1);
        if passed {
            rec.successes = rec.successes.saturating_add(1);
        }
    }

    pub fn snapshot(&self) -> Option<WorkshopSnapshot> {
        let session = self.active.as_ref()?;
        let rec = self.history.get(&session.def.id).cloned().unwrap_or_default();
        let success_rate = if rec.attempts > 0 {
            (rec.successes as f64) / (rec.attempts as f64)
        } else {
            0.0
        };
        Some(WorkshopSnapshot {
            drill_id: session.def.id.clone(),
            attempts: rec.attempts,
            successes: rec.successes,
            success_rate,
            status: session.status,
            message: session.message.clone(),
        })
    }
}

#[inline]
fn point_in_aabb(p: Vec3, min: Vec3, max: Vec3) -> bool {
    let lo = min.min(max);
    let hi = min.max(max);
    p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y && p.z >= lo.z && p.z <= hi.z
}

fn technique_prompt(tech: DrillTechnique, def: &WorkshopDrillDef) -> String {
    match tech {
        DrillTechnique::Cradle => {
            format!("{}: hold the flipper up to trap and stabilize the ball.", def.name)
        }
        DrillTechnique::DeadFlip => {
            format!("{}: leave the flipper down so the ball dead-bounces across.", def.name)
        }
        DrillTechnique::PostPass => {
            format!("{}: softly bounce the ball off the post across to the opposite flipper.", def.name)
        }
        DrillTechnique::TapPass => {
            format!("{}: tap the flipper lightly to pop the ball across to the opposite flipper.", def.name)
        }
        DrillTechnique::LiveCatch => {
            format!("{}: raise the flipper synchronously to absorb ball momentum.", def.name)
        }
        DrillTechnique::DropCatch => {
            format!("{}: release the raised flipper right at impact to kill bounce.", def.name)
        }
        DrillTechnique::NudgePass => {
            format!("{}: nudge laterally to steer the ball safely onto the flipper.", def.name)
        }
        DrillTechnique::BackhandShot => {
            format!("{}: shoot cleanly from a cradled or late flipper position.", def.name)
        }
        DrillTechnique::Custom => {
            if def.description.is_empty() {
                format!("{}: complete the drill target.", def.name)
            } else {
                format!("{}: {}", def.name, def.description)
            }
        }
    }
}

fn success_message(tech: DrillTechnique, def: &WorkshopDrillDef) -> String {
    match tech {
        DrillTechnique::Cradle => format!("{}: clean cradle — ball trapped steadily.", def.name),
        DrillTechnique::DeadFlip => format!("{}: clean dead flip pass across.", def.name),
        DrillTechnique::PostPass => format!("{}: clean post pass to opposite flipper.", def.name),
        DrillTechnique::TapPass => format!("{}: clean tap pass across center gap.", def.name),
        DrillTechnique::LiveCatch => format!("{}: clean live catch — momentum absorbed.", def.name),
        DrillTechnique::DropCatch => format!("{}: clean drop catch — bounce killed.", def.name),
        DrillTechnique::NudgePass => format!("{}: clean nudge save onto flipper.", def.name),
        DrillTechnique::BackhandShot => format!("{}: backhand shot hit target!", def.name),
        DrillTechnique::Custom => format!("{}: drill completed!", def.name),
    }
}

fn fail_drain_message(tech: DrillTechnique, def: &WorkshopDrillDef) -> String {
    match tech {
        DrillTechnique::NudgePass => {
            format!("{}: ball drained — nudge earlier to steer onto the flipper.", def.name)
        }
        DrillTechnique::DeadFlip => {
            format!("{}: ball drained — keep the receiving flipper relaxed.", def.name)
        }
        _ => format!("{}: ball drained before drill completed.", def.name),
    }
}

/// Complete deterministic 10 kHz pinball machine combining `PhysicsWorld`, `RulesEngine`,
/// `ReplayRecorder`/`ReplayPlayer`, and `WorkshopEvaluator` (`AR-1`, `PH-1 .. PH-3`, `LM-1 .. LM-12`).
pub struct PinballMachine {
    table: TablePackage,
    seed: u64,
    world: PhysicsWorld,
    rules: RulesEngine,
    recorder: ReplayRecorder,
    player: Option<ReplayPlayer>,
    workshop: WorkshopEvaluator,

    paused: bool,
    slow_mo_scale: f64,
    slow_mo_accum_us: f64,

    pending_audio_events: Vec<AudioEvent>,
    replay_inputs_scratch: Vec<InputEvent>,

    prev_rules_tilt_warnings: u8,
    prev_rules_tilted: bool,
    prev_player: u8,
    prev_ball: u8,

    auto_plunge_coil_id: Option<String>,
    plunger_pos: Option<Vec3>,
    service_lamp_overrides: BTreeMap<String, ([f32; 3], f32)>,
}

impl PinballMachine {
    pub fn new(table: TablePackage, seed: u64, tuning: MachineTuning) -> Self {
        let (auto_plunge_coil_id, plunger_pos) = find_plunger_info(&table);
        let mut world = PhysicsWorld::new(table.clone(), seed, tuning);
        let rules = RulesEngine::new(&table, 1, false);
        let recorder = ReplayRecorder::new(&table.meta.id, seed, tuning, false, 1);
        let workshop = WorkshopEvaluator::new(&table);

        // Sync initial lamp levels (e.g. GI lamps) into virtual hardware.
        sync_lamps_into_world(&rules.lamp_snapshots(), &mut world);

        Self {
            table,
            seed,
            world,
            rules,
            recorder,
            player: None,
            workshop,
            paused: false,
            slow_mo_scale: 1.0,
            slow_mo_accum_us: 0.0,
            pending_audio_events: Vec::new(),
            replay_inputs_scratch: Vec::with_capacity(8),
            prev_rules_tilt_warnings: 0,
            prev_rules_tilted: false,
            prev_player: 1,
            prev_ball: 1,
            auto_plunge_coil_id,
            plunger_pos,
            service_lamp_overrides: BTreeMap::new(),
        }
    }

    pub fn start_game(&mut self, num_players: u8, tournament: bool) {
        let tuning = self.world.tuning();
        self.world = PhysicsWorld::new(self.table.clone(), self.seed, tuning);
        self.rules = RulesEngine::new(&self.table, num_players, tournament);
        self.rules.start_game(num_players, tournament);

        if let Some(p) = &mut self.player {
            p.stop();
        }
        self.workshop.clear();
        self.service_lamp_overrides.clear();
        self.paused = false;
        self.slow_mo_accum_us = 0.0;
        self.pending_audio_events.clear();

        let cmds = self.rules.drain_pending_commands();
        self.apply_rules_commands(cmds);
        sync_lamps_into_world(&self.rules.lamp_snapshots(), &mut self.world);

        self.collect_drained_audio();

        let lcd = self.rules.lcd_snapshot();
        self.prev_rules_tilt_warnings = self.rules.tilt_warnings();
        self.prev_rules_tilted = self.rules.is_tilted();
        self.prev_player = lcd.current_player;
        self.prev_ball = lcd.current_ball;

        self.recorder
            .reset_metadata(&self.table.meta.id, self.seed, tuning, tournament, num_players);
        self.recorder.start();
    }

    #[inline]
    pub fn is_replaying(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.is_playing())
    }

    pub fn push_input(&mut self, input: InputEvent) {
        if self.recorder.is_recording() && !self.is_replaying() {
            self.recorder
                .record_input(self.world.tick(), self.world.time_us(), input);
        }
        self.apply_input_internal(input);
    }

    fn apply_input_internal(&mut self, input: InputEvent) {
        let time_us = self.world.time_us();
        let prev_phase = self.rules.game_phase();

        self.world.push_input(input);
        self.workshop.record_input(input);

        let rules_input = if prev_phase == GamePhase::VideoMode {
            match input {
                InputEvent::LeftFlipper(b) => InputEvent::VideoLeft(b),
                InputEvent::RightFlipper(b) => InputEvent::VideoRight(b),
                InputEvent::ActionButton(b) => InputEvent::VideoFire(b),
                other => other,
            }
        } else {
            input
        };

        let cmds = self.rules.process_input_event(rules_input, time_us);
        if prev_phase == GamePhase::ServiceMenu && self.rules.game_phase() != GamePhase::ServiceMenu {
            self.service_lamp_overrides.clear();
        }
        if (prev_phase == GamePhase::Attract || prev_phase == GamePhase::GameOver)
            && self.rules.game_phase() == GamePhase::InProgress
        {
            self.world.reset_tilt_for_new_ball();
            self.workshop.clear();
        }
        self.apply_rules_commands(cmds);
        self.collect_drained_audio();
    }

    /// Advances the integrated simulation by 1 fixed `100 µs` tick (if not paused).
    pub fn step_tick(&mut self) {
        if self.paused {
            return;
        }
        self.step_one_tick();
    }

    /// Advances up to `dt_us` microseconds (scaled by `slow_mo_scale`) unless paused.
    /// Returns the actual number of 10 kHz ticks executed.
    pub fn step_us(&mut self, dt_us: u64) -> u64 {
        if self.paused {
            return 0;
        }
        let ticks = if (self.slow_mo_scale - 1.0).abs() < 1e-12 && self.slow_mo_accum_us == 0.0 {
            dt_us / DT_MICROSECONDS
        } else {
            self.slow_mo_accum_us += (dt_us as f64) * self.slow_mo_scale;
            let t = (self.slow_mo_accum_us / (DT_MICROSECONDS as f64)).floor() as u64;
            self.slow_mo_accum_us -= (t * DT_MICROSECONDS) as f64;
            t
        };
        for _ in 0..ticks {
            self.step_one_tick();
        }
        ticks
    }

    fn step_one_tick(&mut self) {
        // 1. Replay input playback at the current tick before physics consumes `pending_inputs`.
        if self.is_replaying() {
            let cur_tick = self.world.tick();
            self.replay_inputs_scratch.clear();
            if let Some(p) = &mut self.player {
                p.collect_inputs_for_tick(cur_tick, &mut self.replay_inputs_scratch);
            }
            let mut inputs = core::mem::take(&mut self.replay_inputs_scratch);
            for ev in inputs.drain(..) {
                self.apply_input_internal(ev);
            }
            self.replay_inputs_scratch = inputs;
        }

        // 2. Advance rigid-body physics and virtual hardware by 100 µs.
        self.world.step_tick();
        let time_us = self.world.time_us();

        // 3. Drain SwitchEvents and deliver across strict boundary to RulesEngine.
        let switches = self.world.drain_switch_events();
        let mut cmds = self.rules.process_switch_events(&switches, time_us);

        // If RulesEngine transitioned to a new ball/player/game, reset cabinet tilt cleanly.
        let lcd_now = self.rules.lcd_snapshot();
        let ball_changed = matches!(
            self.rules.game_phase(),
            GamePhase::InProgress | GamePhase::VideoMode
        ) && (lcd_now.current_player != self.prev_player
            || lcd_now.current_ball != self.prev_ball);
        let tilt_cleared = (self.prev_rules_tilted && !self.rules.is_tilted())
            || (self.rules.tilt_warnings() < self.prev_rules_tilt_warnings);
        if ball_changed || tilt_cleared {
            self.world.reset_tilt_for_new_ball();
        }

        // 4. Sync cabinet tilt warnings / tilted state to RulesEngine.
        if matches!(
            self.rules.game_phase(),
            GamePhase::InProgress | GamePhase::VideoMode
        ) {
            let cab_warnings = self.world.cabinet().tilt_warnings;
            let cab_tilted = self.world.cabinet().tilted;
            while self.rules.tilt_warnings() < cab_warnings && !self.rules.is_tilted() {
                cmds.extend(self.rules.notify_tilt_warning(time_us));
            }
            if cab_tilted && !self.rules.is_tilted() {
                cmds.extend(self.rules.notify_tilted(time_us));
            }
        }

        // 5. Step RulesEngine timers, counters, temporary multipliers, multiballs, and light shows.
        cmds.extend(self.rules.tick(DT_SECONDS, time_us));

        let lcd_after = self.rules.lcd_snapshot();
        self.prev_rules_tilt_warnings = self.rules.tilt_warnings();
        self.prev_rules_tilted = self.rules.is_tilted();
        self.prev_player = lcd_after.current_player;
        self.prev_ball = lcd_after.current_ball;

        // 6. Apply resulting HardwareCommands to PhysicsWorld.
        self.apply_rules_commands(cmds);

        // 7. Sync RulesEngine lamp states into PhysicsWorld virtual hardware LEDs.
        sync_lamps_into_world(&self.rules.lamp_snapshots(), &mut self.world);

        // 8. Buffer drained AudioEvents from both physics and rules for the next snapshot.
        self.collect_drained_audio();

        // 9. Update WorkshopEvaluator if a drill is active.
        self.workshop.update(&self.world, &switches, DT_SECONDS);
    }

    pub fn apply_command(&mut self, cmd: SimCommand) -> Result<Option<String>, String> {
        match cmd {
            SimCommand::PlaceBall {
                ball_index,
                pos,
                vel,
                omega,
            } => {
                if !pos.is_finite() || !vel.is_finite() || !omega.is_finite() {
                    return Err("PlaceBall requires finite position, velocity, and omega".into());
                }
                self.world.place_ball(ball_index, pos, vel, omega);
                Ok(None)
            }
            SimCommand::LaunchBall { speed_mps } => {
                if let Some(spd) = speed_mps {
                    if !spd.is_finite() {
                        return Err("LaunchBall speed_mps must be finite".into());
                    }
                }
                self.world.launch_ball(speed_mps);
                Ok(None)
            }
            SimCommand::SetSlowMo { scale } => {
                if !scale.is_finite() || scale <= 0.0 {
                    return Err("SetSlowMo scale must be finite and > 0".into());
                }
                self.slow_mo_scale = scale.clamp(0.01, 4.0);
                if (self.slow_mo_scale - 1.0).abs() < 1e-12 {
                    self.slow_mo_accum_us = 0.0;
                }
                Ok(None)
            }
            SimCommand::SetPaused { paused } => {
                self.paused = paused;
                Ok(None)
            }
            SimCommand::StepFrames { steps } => {
                for _ in 0..steps {
                    self.step_one_tick();
                }
                Ok(None)
            }
            SimCommand::StartMode { mode_id } => {
                if !self.table.rules.modes.iter().any(|m| m.id == mode_id) {
                    return Err(format!("unknown mode '{mode_id}'"));
                }
                let time_us = self.world.time_us();
                let cmds = self.rules.start_mode(&mode_id, time_us);
                self.apply_rules_commands(cmds);
                sync_lamps_into_world(&self.rules.lamp_snapshots(), &mut self.world);
                self.collect_drained_audio();
                Ok(None)
            }
            SimCommand::StartWorkshopDrill { drill_id } => {
                let Some(drill) = self.workshop.get_drill(&drill_id).cloned() else {
                    return Err(format!("unknown workshop drill '{drill_id}'"));
                };
                if let Some(p) = &mut self.player {
                    p.stop();
                }
                self.recorder.stop();
                self.world.reset_balls();
                self.world.reset_tilt_for_new_ball();
                self.world.place_ball(
                    Some(0),
                    drill.ball_spawn_pos,
                    drill.ball_spawn_vel,
                    drill.ball_spawn_omega,
                );
                self.rules.set_workshop_phase(true);
                self.workshop.start_drill(drill);
                Ok(None)
            }
            SimCommand::UpdateTuning { tuning } => {
                if !tuning.slope_deg.is_finite()
                    || !tuning.rubber_wear.is_finite()
                    || !tuning.flipper_power.is_finite()
                    || !tuning.wax_level.is_finite()
                {
                    return Err("MachineTuning parameters must be finite".into());
                }
                self.world.set_tuning(tuning);
                Ok(None)
            }
            SimCommand::ServiceFireCoil {
                coil_id,
                duration_ms,
            } => {
                if let Some(d) = duration_ms {
                    if !d.is_finite() || d < 0.0 {
                        return Err("ServiceFireCoil duration_ms must be finite and >= 0".into());
                    }
                }
                let tick = self.world.tick();
                if !self
                    .world
                    .hardware_mut()
                    .service_fire_coil(&coil_id, duration_ms, tick)
                {
                    return Err(format!("unknown coil '{coil_id}'"));
                }
                self.collect_drained_audio();
                Ok(None)
            }
            SimCommand::ServiceToggleLamp { lamp_id, on, color } => {
                let Some(lamp_idx) = self.world.hardware().lamp_index(&lamp_id) else {
                    return Err(format!("unknown lamp '{lamp_id}'"));
                };
                let cur_on = self
                    .service_lamp_overrides
                    .get(&lamp_id)
                    .map(|(_, i)| *i > 0.05)
                    .unwrap_or_else(|| self.world.hardware().lamps()[lamp_idx].current_intensity > 0.05);
                let next_on = on.unwrap_or(!cur_on);
                let lamp_cmd = self.rules.service_toggle_lamp(&lamp_id, Some(next_on), color);
                if let HardwareCommand::LampSet {
                    color: col,
                    intensity,
                    ..
                } = &lamp_cmd
                {
                    if *intensity > 0.05 {
                        self.service_lamp_overrides
                            .insert(lamp_id.clone(), (*col, *intensity));
                    } else {
                        self.service_lamp_overrides
                            .insert(lamp_id.clone(), (*col, 0.0));
                    }
                }
                self.world.apply_hardware_command(lamp_cmd);
                sync_lamps_into_world(&self.rules.lamp_snapshots(), &mut self.world);
                Ok(None)
            }
            SimCommand::ServiceTriggerSwitch { switch_id, closed } => {
                let tick = self.world.tick();
                let time_us = self.world.time_us();
                if !self
                    .world
                    .hardware_mut()
                    .service_trigger_switch(&switch_id, closed, tick)
                {
                    return Err(format!("unknown switch '{switch_id}'"));
                }
                let evs = self.world.drain_switch_events();
                if !evs.is_empty() {
                    let cmds = self.rules.process_switch_events(&evs, time_us);
                    self.apply_rules_commands(cmds);
                    self.workshop.update(&self.world, &evs, 0.0);
                }
                self.collect_drained_audio();
                Ok(None)
            }
            SimCommand::ExportReplay => {
                let json = self
                    .recorder
                    .export_json(self.state_hash())
                    .map_err(|e| e.to_string())?;
                Ok(Some(json))
            }
            SimCommand::ImportReplay { replay_json } => {
                let player = ReplayPlayer::from_json_str(&replay_json).map_err(|e| e.to_string())?;
                if player.log().table_id != self.table.meta.id {
                    return Err(format!(
                        "replay table_id '{}' does not match loaded table '{}'",
                        player.log().table_id,
                        self.table.meta.id
                    ));
                }
                self.player = Some(player);
                Ok(None)
            }
            SimCommand::StartReplay => {
                let Some(mut player) = self.player.take() else {
                    return Err("no replay imported".into());
                };
                let log = player.log().clone();
                self.recorder.stop();
                self.workshop.clear();
                self.service_lamp_overrides.clear();
                self.paused = false;
                self.slow_mo_accum_us = 0.0;
                self.pending_audio_events.clear();

                self.seed = log.seed;
                self.world = PhysicsWorld::new(self.table.clone(), log.seed, log.tuning);
                self.rules = RulesEngine::new(&self.table, log.num_players, log.tournament);
                self.rules.start_game(log.num_players, log.tournament);

                let cmds = self.rules.drain_pending_commands();
                self.apply_rules_commands(cmds);
                sync_lamps_into_world(&self.rules.lamp_snapshots(), &mut self.world);
                self.collect_drained_audio();

                let lcd = self.rules.lcd_snapshot();
                self.prev_rules_tilt_warnings = self.rules.tilt_warnings();
                self.prev_rules_tilted = self.rules.is_tilted();
                self.prev_player = lcd.current_player;
                self.prev_ball = lcd.current_ball;

                player.start();
                self.player = Some(player);
                Ok(None)
            }
            SimCommand::StopReplay => {
                if let Some(player) = &mut self.player {
                    player.stop();
                }
                Ok(None)
            }
            SimCommand::ResetBall => {
                if self.rules.game_phase() == GamePhase::Workshop
                    && self.workshop.restart_current_drill(&mut self.world)
                {
                    return Ok(None);
                }
                self.world.reset_balls();
                self.world.reset_tilt_for_new_ball();
                self.world
                    .apply_hardware_command(HardwareCommand::KickTrough {
                        trough_id: String::new(),
                        count: 1,
                    });
                if self.world.active_ball_count() == 0 {
                    self.world.launch_ball(Some(0.0));
                }
                Ok(None)
            }
            SimCommand::DrainBall { ball_index } => {
                let drained = self.world.drain_ball(ball_index);
                if drained
                    && matches!(
                        self.rules.game_phase(),
                        GamePhase::InProgress | GamePhase::VideoMode
                    )
                {
                    let time_us = self.world.time_us();
                    let cmds = self.rules.notify_ball_drained(time_us);
                    self.apply_rules_commands(cmds);
                    let tilt_cleared = (self.prev_rules_tilted && !self.rules.is_tilted())
                        || (self.rules.tilt_warnings() < self.prev_rules_tilt_warnings);
                    if tilt_cleared {
                        self.world.reset_tilt_for_new_ball();
                    }
                    let lcd = self.rules.lcd_snapshot();
                    self.prev_rules_tilt_warnings = self.rules.tilt_warnings();
                    self.prev_rules_tilted = self.rules.is_tilted();
                    self.prev_player = lcd.current_player;
                    self.prev_ball = lcd.current_ball;
                    self.collect_drained_audio();
                }
                Ok(None)
            }
        }
    }

    pub fn snapshot(&mut self, interp_alpha: f64) -> FrameSnapshot {
        self.collect_drained_audio();
        let mut snap = self.world.build_frame_snapshot(interp_alpha);
        snap.lcd = self.rules.lcd_snapshot();

        let rules_lamps = self.rules.lamp_snapshots();
        if !rules_lamps.is_empty() {
            let mut merged = rules_lamps;
            for (i, lamp) in merged.iter_mut().enumerate() {
                if let Some((ov_col, ov_int)) = self.service_lamp_overrides.get(&lamp.id) {
                    lamp.color = *ov_col;
                    lamp.intensity = *ov_int;
                } else if let Some(hw_lamp) = self.world.hardware().lamps().get(i) {
                    if hw_lamp.def.id == lamp.id {
                        if let Some((ov_col, ov_int)) = hw_lamp.service_override {
                            lamp.color = ov_col;
                            lamp.intensity = ov_int;
                        }
                    }
                }
            }
            snap.lamps = merged;
        }

        snap.audio_events = core::mem::take(&mut self.pending_audio_events);
        snap.workshop = self.workshop.snapshot();
        snap.replay_state = if let Some(p) = &self.player {
            if p.is_playing() {
                p.status(self.world.tick())
            } else {
                self.recorder.status()
            }
        } else {
            self.recorder.status()
        };
        snap.paused = self.paused;
        snap.slow_mo_scale = self.slow_mo_scale;
        snap.state_hash = self.state_hash();
        snap
    }

    #[inline]
    pub fn world(&self) -> &PhysicsWorld {
        &self.world
    }

    #[inline]
    pub fn world_mut(&mut self) -> &mut PhysicsWorld {
        &mut self.world
    }

    #[inline]
    pub fn rules(&self) -> &RulesEngine {
        &self.rules
    }

    #[inline]
    pub fn rules_mut(&mut self) -> &mut RulesEngine {
        &mut self.rules
    }

    #[inline]
    pub fn table(&self) -> &TablePackage {
        &self.table
    }

    #[inline]
    pub fn state_hash(&self) -> u64 {
        let mut h = self.world.state_hash();
        h ^= self.rules.rules_state_hash();
        h = h.wrapping_mul(0x0100_0000_01b3);
        h ^ (h >> 32)
    }

    #[inline]
    pub fn tick(&self) -> u64 {
        self.world.tick()
    }

    #[inline]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    #[inline]
    pub fn slow_mo_scale(&self) -> f64 {
        self.slow_mo_scale
    }

    #[inline]
    pub fn workshop(&self) -> &WorkshopEvaluator {
        &self.workshop
    }

    fn apply_rules_commands(&mut self, cmds: Vec<HardwareCommand>) {
        for cmd in cmds {
            match cmd {
                HardwareCommand::LaunchBall {
                    trough_id,
                    auto_plunge,
                } => {
                    // Avoid double-spawning when RulesEngine emits KickTrough + LaunchBall
                    // for multiball, add-a-ball, or ball save while the ball is already in the shooter lane.
                    let shooter_has_ball = self.has_ball_in_shooter_lane();
                    let active_ok =
                        self.world.active_ball_count() >= self.rules.balls_in_play() as usize;
                    if shooter_has_ball || active_ok {
                        if auto_plunge {
                            if let Some(coil_id) = &self.auto_plunge_coil_id {
                                self.world.apply_hardware_command(HardwareCommand::CoilPulse {
                                    coil_id: coil_id.clone(),
                                    duration_ms: 32.0,
                                    power: 1.0,
                                });
                            } else {
                                self.world.launch_ball(None);
                            }
                        }
                    } else {
                        self.world.apply_hardware_command(HardwareCommand::LaunchBall {
                            trough_id,
                            auto_plunge,
                        });
                    }
                }
                other => {
                    self.world.apply_hardware_command(other);
                }
            }
        }
    }

    fn has_ball_in_shooter_lane(&self) -> bool {
        let Some(p_pos) = self.plunger_pos else {
            return false;
        };
        self.world.balls().iter().any(|b| {
            b.in_play
                && b.captured_by.is_none()
                && (b.pos.x - p_pos.x).abs() <= 0.030
                && b.pos.y >= p_pos.y - 0.02
                && b.pos.y <= p_pos.y + 0.16
        })
    }

    fn collect_drained_audio(&mut self) {
        let mut phys = self.world.drain_audio_events();
        let mut rule = self.rules.drain_audio_events();
        if phys.is_empty() && rule.is_empty() {
            return;
        }
        self.pending_audio_events.append(&mut phys);
        self.pending_audio_events.append(&mut rule);
        if self.pending_audio_events.len() > MAX_BUFFERED_AUDIO_EVENTS {
            let excess = self.pending_audio_events.len() - MAX_BUFFERED_AUDIO_EVENTS;
            self.pending_audio_events.drain(0..excess);
        }
    }
}

fn find_plunger_info(table: &TablePackage) -> (Option<String>, Option<Vec3>) {
    for mech in &table.mechanisms {
        if let MechanismDef::Plunger {
            pos,
            auto_plunge_coil_id,
            ..
        } = mech
        {
            return (auto_plunge_coil_id.clone(), Some(*pos));
        }
    }
    (None, None)
}

fn sync_lamps_into_world(lamps: &[LampSnapshot], world: &mut PhysicsWorld) {
    let tick = world.tick();
    let hw = world.hardware_mut();
    for lamp in lamps {
        if let Some(idx) = hw.lamp_index(&lamp.id) {
            let cur = &hw.lamps()[idx];
            if cur.service_override.is_some() {
                continue;
            }
            let changed = (cur.target_intensity - lamp.intensity).abs() > 1e-4
                || (cur.target_color[0] - lamp.color[0]).abs() > 1e-4
                || (cur.target_color[1] - lamp.color[1]).abs() > 1e-4
                || (cur.target_color[2] - lamp.color[2]).abs() > 1e-4;
            if changed {
                hw.apply_command(
                    &HardwareCommand::LampSet {
                        lamp_id: lamp.id.clone(),
                        color: lamp.color,
                        intensity: lamp.intensity,
                        fade_ms: 0.01,
                    },
                    tick,
                );
            }
        }
    }
}
