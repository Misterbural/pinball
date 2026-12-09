use crate::RulesEngine;
use pinball_core::{PhysicsWorld, Xoshiro256PlusPlus};
use pinball_schema::{
    FlipperButtonBinding, GamePhase, HardwareCommand, InputEvent, MachineTuning, MechanismDef,
    TablePackage, Vec3, BALL_RADIUS_M, DT_SECONDS,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotConfig {
    pub games: u32,
    pub max_ticks_per_game: u64,
    pub seed: u64,
    pub tournament: bool,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            games: 10,
            max_ticks_per_game: 300_000,
            seed: 42,
            tournament: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct BotStats {
    pub games_played: u32,
    pub total_ticks: u64,
    pub total_balls_played: u64,
    pub avg_ball_duration_s: f64,
    pub min_score: u64,
    pub max_score: u64,
    pub mean_score: f64,
    pub tunnel_escapes: u64,
    pub nan_events: u64,
    pub stuck_recoveries: u64,
}

#[derive(Debug, Clone, Copy)]
struct FlipperZone {
    pivot_x: f64,
    pivot_y: f64,
    rest_tip_x: f64,
    rest_tip_y: f64,
    reach_sq: f64,
    z_min: f64,
    z_max: f64,
    button: FlipperButtonBinding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlungerPhase {
    Idle,
    Pulling(u64),
    Cooldown(u64),
}

#[derive(Debug, Clone, Copy, Default)]
struct ButtonTimer {
    pressed: bool,
    delay_ticks: u64,
    hold_ticks: u64,
    cooldown_ticks: u64,
}

#[derive(Debug, Clone, Copy)]
struct BallTracker {
    was_in_play: bool,
    anchor_pos: Vec3,
    stall_ticks: u64,
    nudged: bool,
    escaped_counted: bool,
}

impl Default for BallTracker {
    fn default() -> Self {
        Self {
            was_in_play: false,
            anchor_pos: Vec3::ZERO,
            stall_ticks: 0,
            nudged: false,
            escaped_counted: false,
        }
    }
}

/// Runs deterministic headless soak-test games using an automated seeded pinball bot (`PI-1`, `WASM-safe`).
pub fn run_bot_games(table: &TablePackage, cfg: BotConfig) -> BotStats {
    if cfg.games == 0 {
        return BotStats::default();
    }

    let width = table.dimensions.width;
    let length = table.dimensions.length;
    let glass_height = table.dimensions.glass_height;

    let mut plunger_pos: Option<Vec3> = None;
    let mut auto_plunge_coil_id: Option<String> = None;
    let mut flipper_zones = Vec::new();

    for mech in &table.mechanisms {
        match mech {
            MechanismDef::Plunger {
                pos,
                auto_plunge_coil_id: coil_id,
                ..
            } => {
                if plunger_pos.is_none() {
                    plunger_pos = Some(*pos);
                    auto_plunge_coil_id = coil_id.clone();
                }
            }
            MechanismDef::Flipper {
                pivot,
                length: fl_len,
                base_radius,
                tip_radius,
                height,
                rest_angle_rad,
                button_input,
                ..
            } => {
                let (s, c) = rest_angle_rad.sin_cos();
                let reach = base_radius.max(*tip_radius) + BALL_RADIUS_M + 0.024;
                flipper_zones.push(FlipperZone {
                    pivot_x: pivot.x,
                    pivot_y: pivot.y,
                    rest_tip_x: pivot.x + fl_len * c,
                    rest_tip_y: pivot.y + fl_len * s,
                    reach_sq: reach * reach,
                    z_min: pivot.z - 0.015,
                    z_max: pivot.z + height + BALL_RADIUS_M + 0.020,
                    button: *button_input,
                });
            }
            _ => {}
        }
    }

    let mut total_ticks: u64 = 0;
    let mut total_balls_played: u64 = 0;
    let mut min_score = u64::MAX;
    let mut max_score = 0u64;
    let mut sum_scores: u128 = 0;
    let mut tunnel_escapes: u64 = 0;
    let mut nan_events: u64 = 0;
    let mut stuck_recoveries: u64 = 0;

    let mut trackers: Vec<BallTracker> = Vec::with_capacity(8);

    for game_idx in 0..cfg.games {
        let game_seed = cfg.seed
            ^ (game_idx as u64)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(1);
        let mut rng = Xoshiro256PlusPlus::from_seed(game_seed);

        let mut world = PhysicsWorld::new(table.clone(), game_seed, MachineTuning::default());
        world.set_debug_capture(false);

        let mut rules = RulesEngine::new(table, 1, cfg.tournament);
        rules.set_journal_recording(false);
        rules.start_game(1, cfg.tournament);

        let init_cmds = rules.drain_pending_commands();
        apply_bot_commands(
            &mut world,
            &rules,
            init_cmds,
            plunger_pos,
            auto_plunge_coil_id.as_deref(),
        );

        let mut plunger_phase = PlungerPhase::Idle;
        let mut left_btn = ButtonTimer::default();
        let mut right_btn = ButtonTimer::default();
        let mut action_btn = ButtonTimer::default();

        let mut prev_ball_num = rules.lcd_snapshot().current_ball;
        let mut prev_extra_balls = rules.current_player_extra_balls();
        let mut balls_this_game: u64 = 1;
        let mut empty_playfield_ticks: u64 = 0;
        let mut game_ticks: u64 = 0;
        let mut prev_tilted = rules.is_tilted();
        let mut prev_warnings = rules.tilt_warnings();

        trackers.clear();

        while game_ticks < cfg.max_ticks_per_game && rules.game_phase() != GamePhase::GameOver {
            game_ticks += 1;

            // 1. Handle VideoMode if active
            if rules.game_phase() == GamePhase::VideoMode && game_ticks % 250 == 0 {
                let r = rng.next_u64() % 3;
                let ev = match r {
                    0 => InputEvent::VideoLeft(true),
                    1 => InputEvent::VideoRight(true),
                    _ => InputEvent::VideoFire(true),
                };
                let cmds = rules.process_input_event(ev, world.time_us());
                apply_bot_commands(
                    &mut world,
                    &rules,
                    cmds,
                    plunger_pos,
                    auto_plunge_coil_id.as_deref(),
                );
            }

            // 2. Shooter lane plunger automation
            match plunger_phase {
                PlungerPhase::Idle => {
                    if let Some(p_pos) = plunger_pos {
                        let in_lane = world.balls().iter().any(|b| {
                            b.in_play
                                && b.captured_by.is_none()
                                && (b.pos.x - p_pos.x).abs() <= 0.030
                                && b.pos.y >= p_pos.y - 0.02
                                && b.pos.y <= p_pos.y + 0.065
                                && b.vel.y <= 0.10
                                && b.vel.norm() < 0.45
                        });
                        if in_lane {
                            let pull = 0.84 + rng.next_f64() * 0.16;
                            let hold = 1750 + (rng.next_u64() % 550);
                            world.push_input(InputEvent::PlungerPull(pull));
                            plunger_phase = PlungerPhase::Pulling(hold);
                        }
                    } else if game_ticks == 50 && world.active_ball_count() == 0 {
                        world.launch_ball(Some(3.5));
                        plunger_phase = PlungerPhase::Cooldown(4000);
                    }
                }
                PlungerPhase::Pulling(rem) => {
                    if rem <= 1 {
                        world.push_input(InputEvent::PlungerRelease);
                        plunger_phase = PlungerPhase::Cooldown(4500);
                    } else {
                        plunger_phase = PlungerPhase::Pulling(rem - 1);
                    }
                }
                PlungerPhase::Cooldown(rem) => {
                    if rem <= 1 {
                        plunger_phase = PlungerPhase::Idle;
                    } else {
                        plunger_phase = PlungerPhase::Cooldown(rem - 1);
                    }
                }
            }

            // 3. Flipper zone monitoring with seeded timing jitter
            let mut want_left = false;
            let mut want_right = false;
            let mut want_action = false;

            for b in world.balls() {
                if !b.in_play || b.captured_by.is_some() {
                    continue;
                }
                if is_in_shooter_lane(b.pos, plunger_pos) {
                    continue;
                }
                for fz in &flipper_zones {
                    if b.pos.z < fz.z_min || b.pos.z > fz.z_max {
                        continue;
                    }
                    if b.vel.y > 1.25 && b.pos.y > fz.pivot_y + 0.04 {
                        continue;
                    }
                    if dist_sq_point_segment_2d(
                        b.pos.x,
                        b.pos.y,
                        fz.pivot_x,
                        fz.pivot_y,
                        fz.rest_tip_x,
                        fz.rest_tip_y,
                    ) <= fz.reach_sq
                    {
                        match fz.button {
                            FlipperButtonBinding::Left => want_left = true,
                            FlipperButtonBinding::Right => want_right = true,
                            FlipperButtonBinding::ActionButton => want_action = true,
                        }
                    }
                }
            }

            step_button_timer(
                &mut left_btn,
                want_left,
                &mut rng,
                InputEvent::LeftFlipper,
                &mut world,
                &mut rules,
                plunger_pos,
                auto_plunge_coil_id.as_deref(),
            );
            step_button_timer(
                &mut right_btn,
                want_right,
                &mut rng,
                InputEvent::RightFlipper,
                &mut world,
                &mut rules,
                plunger_pos,
                auto_plunge_coil_id.as_deref(),
            );
            step_button_timer(
                &mut action_btn,
                want_action,
                &mut rng,
                InputEvent::ActionButton,
                &mut world,
                &mut rules,
                plunger_pos,
                auto_plunge_coil_id.as_deref(),
            );

            // 4. Advance physics tick
            world.step_tick();
            let time_us = world.time_us();

            // 5. Inspect balls for NaN, tunneling, under-apron drain drops, or stalled/stuck recovery
            let n_balls = world.balls().len();
            if trackers.len() < n_balls {
                trackers.resize(n_balls, BallTracker::default());
            }
            let mut recover_indices: Vec<(usize, bool)> = Vec::new();
            let mut drain_indices: Vec<usize> = Vec::new();
            let mut pending_nudge_fx: Option<f64> = None;
            let mut active_count = 0usize;

            for (idx, b) in world.balls().iter().enumerate() {
                let tr = &mut trackers[idx];

                let non_finite = !b.pos.is_finite() || !b.vel.is_finite() || !b.omega.is_finite();
                if non_finite {
                    nan_events += 1;
                    recover_indices.push((idx, false));
                    tr.stall_ticks = 0;
                    tr.nudged = false;
                    tr.was_in_play = true;
                    continue;
                }

                // Intentional drain drop occurs past `y < -0.005` inside the bottom apron/cabinet.
                let in_drain_pit = b.pos.x >= -0.02
                    && b.pos.x <= width + 0.02
                    && b.pos.y >= -0.05
                    && b.pos.y < 0.02
                    && b.pos.z < -0.04;

                let oob = b.pos.x < -0.04
                    || b.pos.x > width + 0.04
                    || b.pos.y < -0.06
                    || b.pos.y > length + 0.04
                    || (b.pos.y >= 0.02 && b.pos.z < -0.05)
                    || b.pos.z > glass_height + 0.05;

                if b.in_play {
                    active_count += 1;
                    if in_drain_pit {
                        drain_indices.push(idx);
                        tr.was_in_play = false;
                        tr.stall_ticks = 0;
                        tr.nudged = false;
                    } else if oob && !tr.escaped_counted {
                        tunnel_escapes += 1;
                        tr.escaped_counted = true;
                        recover_indices.push((idx, false));
                        tr.stall_ticks = 0;
                        tr.nudged = false;
                    } else if !oob {
                        tr.escaped_counted = false;
                        if !tr.was_in_play {
                            tr.anchor_pos = b.pos;
                            tr.stall_ticks = 0;
                            tr.nudged = false;
                        } else if b.captured_by.is_some()
                            || is_in_shooter_lane(b.pos, plunger_pos)
                        {
                            tr.anchor_pos = b.pos;
                            tr.stall_ticks = 0;
                            tr.nudged = false;
                        } else if b.pos.distance(tr.anchor_pos) > 0.012 {
                            tr.anchor_pos = b.pos;
                            tr.stall_ticks = 0;
                            tr.nudged = false;
                        } else {
                            tr.stall_ticks += 1;
                            if tr.stall_ticks == 12_000 && !tr.nudged {
                                tr.nudged = true;
                                let fx = if rng.next_u64() % 2 == 0 { 0.65 } else { -0.65 };
                                pending_nudge_fx = Some(fx);
                            } else if tr.stall_ticks >= 35_000 {
                                stuck_recoveries += 1;
                                recover_indices.push((idx, true));
                                tr.stall_ticks = 0;
                                tr.nudged = false;
                            }
                        }
                    }
                    tr.was_in_play = !in_drain_pit;
                } else {
                    if tr.was_in_play && (b.pos.y < -0.12 || (b.pos.y >= 0.02 && b.pos.z < -0.20)) && !tr.escaped_counted
                    {
                        tunnel_escapes += 1;
                        tr.escaped_counted = true;
                    }
                    tr.was_in_play = false;
                    tr.stall_ticks = 0;
                    tr.nudged = false;
                }
            }

            if let Some(fx) = pending_nudge_fx {
                world.push_input(InputEvent::Nudge { fx, fy: 0.35 });
            }

            for idx in drain_indices {
                world.drain_ball(Some(idx));
            }

            for (idx, _was_stuck) in recover_indices {
                let vx = (rng.next_f64() - 0.5) * 0.8;
                world.place_ball(
                    Some(idx),
                    Vec3::new(width * 0.5, length * 0.48, BALL_RADIUS_M),
                    Vec3::new(vx, -0.75, 0.0),
                    Vec3::ZERO,
                );
                if let Some(tr) = trackers.get_mut(idx) {
                    tr.anchor_pos = Vec3::new(width * 0.5, length * 0.48, BALL_RADIUS_M);
                    tr.escaped_counted = false;
                }
            }

            // 6. Step rules from SwitchEvents & tick (rules ticked at 1 kHz for fast headless throughput)
            let switches = world.drain_switch_events();
            let mut cmds = if !switches.is_empty() {
                rules.process_switch_events(&switches, time_us)
            } else {
                Vec::new()
            };

            if game_ticks % 10 == 0 {
                let lcd_mid = rules.lcd_snapshot();
                let cur_eb = rules.current_player_extra_balls();
                if rules.game_phase() == GamePhase::InProgress
                    && (lcd_mid.current_ball != prev_ball_num || cur_eb < prev_extra_balls)
                {
                    balls_this_game += 1;
                    prev_ball_num = lcd_mid.current_ball;
                }
                prev_extra_balls = cur_eb;

                if (prev_tilted && !rules.is_tilted()) || (rules.tilt_warnings() < prev_warnings) {
                    world.reset_tilt_for_new_ball();
                }

                if matches!(
                    rules.game_phase(),
                    GamePhase::InProgress | GamePhase::VideoMode
                ) {
                    let cab_w = world.cabinet().tilt_warnings;
                    let cab_t = world.cabinet().tilted;
                    while rules.tilt_warnings() < cab_w && !rules.is_tilted() {
                        cmds.extend(rules.notify_tilt_warning(time_us));
                    }
                    if cab_t && !rules.is_tilted() {
                        cmds.extend(rules.notify_tilted(time_us));
                    }
                }

                cmds.extend(rules.tick(DT_SECONDS * 10.0, time_us));
                prev_tilted = rules.is_tilted();
                prev_warnings = rules.tilt_warnings();
            }

            if !cmds.is_empty() {
                apply_bot_commands(
                    &mut world,
                    &rules,
                    cmds,
                    plunger_pos,
                    auto_plunge_coil_id.as_deref(),
                );
            }

            if active_count == 0 && rules.game_phase() == GamePhase::InProgress {
                empty_playfield_ticks += 1;
                if empty_playfield_ticks >= 2_500 {
                    empty_playfield_ticks = 0;
                    stuck_recoveries += 1;
                    let drain_cmds = rules.notify_ball_drained(time_us);
                    apply_bot_commands(
                        &mut world,
                        &rules,
                        drain_cmds,
                        plunger_pos,
                        auto_plunge_coil_id.as_deref(),
                    );
                    if rules.game_phase() == GamePhase::InProgress
                        && world.active_ball_count() == 0
                    {
                        world.apply_hardware_command(HardwareCommand::KickTrough {
                            trough_id: String::new(),
                            count: 1,
                        });
                    }
                }
            } else {
                empty_playfield_ticks = 0;
            }
        }

        let score = rules.current_player_score();
        total_ticks += game_ticks;
        total_balls_played += balls_this_game;
        min_score = min_score.min(score);
        max_score = max_score.max(score);
        sum_scores += score as u128;
    }

    let games_played = cfg.games;
    let mean_score = (sum_scores as f64) / (games_played as f64);
    let avg_ball_duration_s = if total_balls_played > 0 {
        (total_ticks as f64 * DT_SECONDS) / (total_balls_played as f64)
    } else {
        0.0
    };

    BotStats {
        games_played,
        total_ticks,
        total_balls_played,
        avg_ball_duration_s,
        min_score: if min_score == u64::MAX { 0 } else { min_score },
        max_score,
        mean_score,
        tunnel_escapes,
        nan_events,
        stuck_recoveries,
    }
}

#[allow(clippy::too_many_arguments)]
fn step_button_timer<F>(
    btn: &mut ButtonTimer,
    want_press: bool,
    rng: &mut Xoshiro256PlusPlus,
    make_ev: F,
    world: &mut PhysicsWorld,
    rules: &mut RulesEngine,
    plunger_pos: Option<Vec3>,
    auto_plunge_coil_id: Option<&str>,
) where
    F: Fn(bool) -> InputEvent,
{
    if btn.cooldown_ticks > 0 {
        btn.cooldown_ticks -= 1;
    }

    if btn.pressed {
        if btn.hold_ticks > 0 {
            btn.hold_ticks -= 1;
        }
        if btn.hold_ticks == 0 {
            btn.pressed = false;
            btn.cooldown_ticks = 550 + (rng.next_u64() % 450);
            let ev = make_ev(false);
            world.push_input(ev);
            let cmds = rules.process_input_event(ev, world.time_us());
            if !cmds.is_empty() {
                apply_bot_commands(world, rules, cmds, plunger_pos, auto_plunge_coil_id);
            }
        }
    } else if btn.delay_ticks > 0 {
        btn.delay_ticks -= 1;
        if btn.delay_ticks == 0 {
            btn.pressed = true;
            btn.hold_ticks = 750 + (rng.next_u64() % 650);
            let ev = make_ev(true);
            world.push_input(ev);
            let cmds = rules.process_input_event(ev, world.time_us());
            if !cmds.is_empty() {
                apply_bot_commands(world, rules, cmds, plunger_pos, auto_plunge_coil_id);
            }
        }
    } else if want_press && btn.cooldown_ticks == 0 {
        btn.delay_ticks = 1 + (rng.next_u64() % 220);
    }
}

fn apply_bot_commands(
    world: &mut PhysicsWorld,
    rules: &RulesEngine,
    cmds: Vec<HardwareCommand>,
    plunger_pos: Option<Vec3>,
    auto_plunge_coil_id: Option<&str>,
) {
    for cmd in cmds {
        match cmd {
            // Skip LampSet in headless bot runs for maximum throughput.
            HardwareCommand::LampSet { .. } => {}
            HardwareCommand::LaunchBall {
                trough_id,
                auto_plunge,
            } => {
                let shooter_has_ball = plunger_pos.is_some_and(|p_pos| {
                    world.balls().iter().any(|b| {
                        b.in_play
                            && b.captured_by.is_none()
                            && (b.pos.x - p_pos.x).abs() <= 0.030
                            && b.pos.y >= p_pos.y - 0.02
                            && b.pos.y <= p_pos.y + 0.16
                    })
                });
                let active_ok = world.active_ball_count() >= rules.balls_in_play() as usize;
                if shooter_has_ball || active_ok {
                    if auto_plunge {
                        if let Some(coil_id) = auto_plunge_coil_id {
                            world.apply_hardware_command(HardwareCommand::CoilPulse {
                                coil_id: coil_id.to_string(),
                                duration_ms: 32.0,
                                power: 1.0,
                            });
                        } else {
                            world.launch_ball(None);
                        }
                    }
                } else {
                    world.apply_hardware_command(HardwareCommand::LaunchBall {
                        trough_id,
                        auto_plunge,
                    });
                }
            }
            other => {
                world.apply_hardware_command(other);
            }
        }
    }
}

#[inline]
fn is_in_shooter_lane(pos: Vec3, plunger_pos: Option<Vec3>) -> bool {
    let Some(p) = plunger_pos else {
        return false;
    };
    (pos.x - p.x).abs() <= 0.026 && pos.y >= p.y - 0.03 && pos.y <= p.y + 0.25
}

#[inline]
fn dist_sq_point_segment_2d(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        let dx = px - ax;
        let dy = py - ay;
        return dx * dx + dy * dy;
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0);
    let cx = ax + abx * t;
    let cy = ay + aby * t;
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}
