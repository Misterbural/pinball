mod physics_checks;
mod techniques;

use pinball_core::PhysicsWorld;
use pinball_rules::bot::{run_bot_games, BotConfig};
use pinball_rules::{run_scenario, PinballMachine};
use pinball_schema::{
    CalibrationParams, EvalShotResult, EvalSwitchHit, EvalTrajectoryRequest, EvalTrajectoryResult,
    FlipperButtonBinding, HardwareCommand, InputEvent, MachineTuning, MaterialDef, MechanismDef, ReplayLog, ScenarioDef, SimCommand, SurfaceKind, TablePackage, TrajectorySample,
    Vec3, DT_MICROSECONDS, DT_SECONDS,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

fn print_usage() {
    eprintln!(
        "pinball-cli — deterministic 10 kHz pinball simulation & verification tool\n\
         \n\
         Subcommands:\n  \
           verify-physics\n  \
           verify-techniques [--table <dir|file>]\n  \
           bench-10khz [--table <dir|file>] [--seconds <f64>]\n  \
           test-rules --table <dir>\n  \
           run-bot --table <dir> [--games <N>] [--seed <S>] [--max-ticks <T>] [--tournament]\n  \
           replay-check --table <dir|file> [--seed <S>]\n  \
           eval-trajectory --table <dir|file> --params <params.json> --shots <shots.json> --out <out.json>"
    );
}

fn load_table(path: &Path) -> Result<TablePackage, String> {
    if path.is_dir() {
        TablePackage::load_from_dir(path)
            .map_err(|e| format!("failed to load table dir '{}': {e}", path.display()))
    } else {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read table file '{}': {e}", path.display()))?;
        TablePackage::from_json_str(&raw)
            .map_err(|e| format!("failed to parse table '{}': {e}", path.display()))
    }
}

fn parse_flag_value(args: &[String], flag: &str) -> Result<Option<String>, String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            let val = args
                .get(i + 1)
                .ok_or_else(|| format!("missing value after {flag}"))?;
            return Ok(Some(val.clone()));
        }
        if let Some(rest) = args[i].strip_prefix(&format!("{flag}=")) {
            return Ok(Some(rest.to_string()));
        }
        i += 1;
    }
    Ok(None)
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn cmd_verify_physics() -> Result<bool, String> {
    Ok(physics_checks::run_verify_physics())
}

fn cmd_verify_techniques(args: &[String]) -> Result<bool, String> {
    let table_arg =
        parse_flag_value(args, "--table")?.unwrap_or_else(|| "tables/test-bench".to_string());
    let table = load_table(Path::new(&table_arg))?;
    techniques::run_verify_techniques(&table)
}

fn cmd_bench_10khz(args: &[String]) -> Result<bool, String> {
    let table_arg =
        parse_flag_value(args, "--table")?.unwrap_or_else(|| "tables/showcase-reef".to_string());
    let seconds: f64 = match parse_flag_value(args, "--seconds")? {
        Some(s) => s
            .parse()
            .map_err(|_| format!("invalid --seconds value '{s}'"))?,
        None => 2.0,
    };
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err("--seconds must be positive and finite".into());
    }

    let table = load_table(Path::new(&table_arg))?;
    let total_ticks = (seconds * 10_000.0).round().max(1.0) as u64;
    let w = table.dimensions.width;
    let l = table.dimensions.length;
    let z = table.dimensions.playfield_z + pinball_schema::BALL_RADIUS_M;

    let mut world = PhysicsWorld::new(table.clone(), 77, MachineTuning::default());
    world.set_debug_capture(false);

    let spawn_slots = [
        (Vec3::new(0.20 * w, 0.35 * l, z), Vec3::new(1.1, 2.8, 0.0)),
        (Vec3::new(0.38 * w, 0.48 * l, z), Vec3::new(-1.4, 2.4, 0.0)),
        (Vec3::new(0.56 * w, 0.62 * l, z), Vec3::new(0.9, -1.9, 0.0)),
        (Vec3::new(0.72 * w, 0.42 * l, z), Vec3::new(-0.8, 3.1, 0.0)),
        (Vec3::new(0.30 * w, 0.72 * l, z), Vec3::new(1.6, -1.5, 0.0)),
        (Vec3::new(0.65 * w, 0.78 * l, z), Vec3::new(-1.2, -2.2, 0.0)),
    ];

    for (idx, (pos, vel)) in spawn_slots.iter().enumerate() {
        world.place_ball(Some(idx), *pos, *vel, Vec3::new(0.0, 0.0, 10.0));
    }

    let motor_ids: Vec<String> = table.wiring.motors.iter().map(|m| m.id.clone()).collect();
    let drop_post_ids: Vec<String> = table
        .mechanisms
        .iter()
        .filter_map(|m| match m {
            MechanismDef::DropPost { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();

    let t0 = Instant::now();
    for tick in 0..total_ticks {
        let phase = tick % 2500;
        if phase == 200 {
            world.push_input(InputEvent::LeftFlipper(true));
        } else if phase == 900 {
            world.push_input(InputEvent::LeftFlipper(false));
        } else if phase == 1100 {
            world.push_input(InputEvent::RightFlipper(true));
        } else if phase == 1800 {
            world.push_input(InputEvent::RightFlipper(false));
        } else if phase == 2000 {
            world.push_input(InputEvent::ActionButton(true));
        } else if phase == 2300 {
            world.push_input(InputEvent::ActionButton(false));
        }

        if tick % 5000 == 2500 {
            let up = (tick / 5000) % 2 == 0;
            let target = if up { 1.0 } else { 0.0 };
            for mid in &motor_ids {
                world.apply_hardware_command(HardwareCommand::MotorMoveTo {
                    motor_id: mid.clone(),
                    target_pos: target,
                });
            }
            for pid in &drop_post_ids {
                world.apply_hardware_command(HardwareCommand::DropPostSet {
                    mechanism_id: pid.clone(),
                    up,
                });
            }
        }

        world.step_tick();
        if tick % 64 == 0 {
            let _ = world.drain_switch_events();
            let _ = world.drain_audio_events();
        }

        // Keep all 6 balls active on the playfield for the entire benchmark
        if tick % 200 == 0 {
            for idx in 0..6 {
                let needs_relaunch = world
                    .balls()
                    .get(idx)
                    .is_some_and(|b| !b.in_play);
                if needs_relaunch {
                    let (pos, vel) = spawn_slots[idx];
                    world.place_ball(Some(idx), pos, vel, Vec3::new(0.0, 0.0, 8.0));
                }
            }
        }
    }
    let elapsed_s = t0.elapsed().as_secs_f64();
    let elapsed_ms = elapsed_s * 1000.0;
    let ticks_per_144hz_frame = 10_000.0 / 144.0;
    let ms_per_tick = elapsed_ms / (total_ticks as f64);
    let ms_per_144hz_frame = ms_per_tick * ticks_per_144hz_frame;
    let realtime_x = seconds / elapsed_s.max(1e-12);

    let mut all_finite = true;
    for b in world.balls() {
        if !b.pos.is_finite() || !b.vel.is_finite() || !b.omega.is_finite() {
            all_finite = false;
        }
    }

    let under_budget = ms_per_144hz_frame < 2.0;
    let passed = all_finite && under_budget;

    println!("=== 10 kHz 6-Ball Stress Benchmark ===");
    println!("Table:               {} ({})", table.meta.name, table.meta.id);
    println!("Simulated duration:  {seconds:.2} s ({total_ticks} ticks @ 10 kHz)");
    println!("Active balls:        6 (colliders: {}, mechanisms: {})", table.colliders.len(), table.mechanisms.len());
    println!("Elapsed wall time:   {elapsed_ms:.2} ms ({realtime_x:.2}x realtime)");
    println!(
        "CPU per 144Hz frame: {ms_per_144hz_frame:.4} ms/frame ({ticks_per_144hz_frame:.3} ticks/frame)"
    );
    println!("All states finite:   {all_finite}");
    println!(
        "Budget (< 2.0 ms):   {}",
        if passed { "PASS" } else { "FAIL" }
    );

    Ok(passed)
}

fn cmd_test_rules(args: &[String]) -> Result<bool, String> {
    let table_arg = parse_flag_value(args, "--table")?
        .ok_or_else(|| "test-rules requires --table <dir>".to_string())?;
    let table_path = Path::new(&table_arg);
    let table = load_table(table_path)?;
    table
        .validate()
        .map_err(|e| format!("table validation failed: {e}"))?;

    let mut scenarios: Vec<ScenarioDef> = Vec::new();
    let mut loaded_ids: BTreeSet<String> = BTreeSet::new();

    if table_path.is_dir() {
        let scenarios_dir = table_path.join("scenarios");
        if scenarios_dir.is_dir() {
            let mut files: Vec<PathBuf> = fs::read_dir(&scenarios_dir)
                .map_err(|e| format!("failed to read '{}': {e}", scenarios_dir.display()))?
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                .collect();
            files.sort();
            for file in files {
                let raw = fs::read_to_string(&file)
                    .map_err(|e| format!("failed to read scenario '{}': {e}", file.display()))?;
                let sc: ScenarioDef = serde_json::from_str(&raw)
                    .map_err(|e| format!("failed to parse scenario '{}': {e}", file.display()))?;
                loaded_ids.insert(sc.id.clone());
                scenarios.push(sc);
            }
        }
    }

    for sc in &table.rules.scenarios {
        if !loaded_ids.contains(&sc.id) {
            scenarios.push(sc.clone());
        }
    }

    if scenarios.is_empty() {
        return Err(format!(
            "no scenarios found in '{}/scenarios/' or inline table rules",
            table_path.display()
        ));
    }

    println!(
        "=== Rules Scenario Verification on '{}' ({}) ===",
        table.meta.name, table.meta.id
    );
    let mut all_passed = true;
    let mut pass_count = 0usize;

    for sc in &scenarios {
        let rep = run_scenario(&table, sc);
        let status = if rep.passed {
            pass_count += 1;
            "PASS"
        } else {
            all_passed = false;
            "FAIL"
        };
        println!(
            "[{status}] {} ({}) | score={} | active_modes={:?}",
            rep.scenario_id, rep.scenario_name, rep.final_score, rep.active_modes
        );
        if !rep.passed {
            for f in &rep.failures {
                println!("       failure: {f}");
            }
        }
    }

    println!(
        "Summary: {}/{} scenarios PASSED",
        pass_count,
        scenarios.len()
    );
    Ok(all_passed)
}

fn cmd_run_bot(args: &[String]) -> Result<bool, String> {
    let table_arg = parse_flag_value(args, "--table")?
        .ok_or_else(|| "run-bot requires --table <dir>".to_string())?;
    let games: u32 = match parse_flag_value(args, "--games")? {
        Some(s) => s.parse().map_err(|_| format!("invalid --games '{s}'"))?,
        None => 500,
    };
    let seed: u64 = match parse_flag_value(args, "--seed")? {
        Some(s) => s.parse().map_err(|_| format!("invalid --seed '{s}'"))?,
        None => 1,
    };
    let max_ticks_per_game: u64 = match parse_flag_value(args, "--max-ticks")? {
        Some(s) => s
            .parse()
            .map_err(|_| format!("invalid --max-ticks '{s}'"))?,
        None => 20_000,
    };
    let tournament = has_flag(args, "--tournament");

    let table = load_table(Path::new(&table_arg))?;
    let cfg = BotConfig {
        games,
        max_ticks_per_game,
        seed,
        tournament,
    };

    let t0 = Instant::now();
    let stats = run_bot_games(&table, cfg);
    let elapsed_s = t0.elapsed().as_secs_f64();

    let games_per_s = (stats.games_played as f64) / elapsed_s.max(1e-9);
    let ticks_per_s = (stats.total_ticks as f64) / elapsed_s.max(1e-9);

    println!("=== Automated Bot Soak Test ===");
    println!("Table:             {} ({})", table.meta.name, table.meta.id);
    println!("Games / Seed:      {} games (seed={seed}, max_ticks/game={max_ticks_per_game}, tournament={tournament})", stats.games_played);
    println!("Wall time:         {elapsed_s:.3} s");
    println!("Throughput:        {games_per_s:.2} games/s | {ticks_per_s:.0} ticks/s ({} total ticks)", stats.total_ticks);
    println!(
        "Balls played:      {} (avg duration: {:.2} s/ball)",
        stats.total_balls_played, stats.avg_ball_duration_s
    );
    println!(
        "Scores (min/mean/max): {} / {:.0} / {}",
        stats.min_score, stats.mean_score, stats.max_score
    );
    println!(
        "Safety counters:   tunnel_escapes={}, nan_events={}, stuck_recoveries={}",
        stats.tunnel_escapes, stats.nan_events, stats.stuck_recoveries
    );

    let passed = stats.tunnel_escapes == 0 && stats.nan_events == 0;
    println!("Result:            {}", if passed { "PASS" } else { "FAIL" });
    Ok(passed)
}

fn cmd_replay_check(args: &[String]) -> Result<bool, String> {
    let table_arg = parse_flag_value(args, "--table")?
        .ok_or_else(|| "replay-check requires --table <dir|file>".to_string())?;
    let seed: u64 = match parse_flag_value(args, "--seed")? {
        Some(s) => s.parse().map_err(|_| format!("invalid --seed '{s}'"))?,
        None => 777,
    };

    let table = load_table(Path::new(&table_arg))?;
    let plunger_pos = table.mechanisms.iter().find_map(|m| match m {
        MechanismDef::Plunger { pos, .. } => Some(*pos),
        _ => None,
    });
    let mut left_zones = Vec::new();
    let mut right_zones = Vec::new();
    for m in &table.mechanisms {
        if let MechanismDef::Flipper {
            pivot,
            length,
            button_input,
            ..
        } = m
        {
            match button_input {
                FlipperButtonBinding::Left => left_zones.push((*pivot, *length)),
                FlipperButtonBinding::Right => right_zones.push((*pivot, *length)),
                FlipperButtonBinding::ActionButton => {}
            }
        }
    }

    let mut rec_machine = PinballMachine::new(table.clone(), seed, MachineTuning::default());
    rec_machine.start_game(1, false);

    // Deterministic reactive & scripted ball session exercising plunger, flippers, nudge
    let max_ticks = 60_000_u64;
    let step_chunk = 200_u64;
    let mut plunger_pulling = false;
    let mut plunger_hold = 0_u64;
    let mut plunger_cooldown = 0_u64;
    let mut left_hold = 0_u64;
    let mut right_hold = 0_u64;
    let mut nudged = false;

    while rec_machine.tick() < max_ticks {
        rec_machine.step_us(step_chunk * DT_MICROSECONDS);

        if plunger_cooldown > 0 {
            plunger_cooldown = plunger_cooldown.saturating_sub(step_chunk);
        }
        if plunger_pulling {
            plunger_hold += step_chunk;
            if plunger_hold >= 2100 {
                rec_machine.push_input(InputEvent::PlungerRelease);
                plunger_pulling = false;
                plunger_hold = 0;
                plunger_cooldown = 5000;
            }
        } else if plunger_cooldown == 0 {
            let ball_on_plunger = plunger_pos.is_some_and(|p| {
                rec_machine.world().balls().iter().any(|b| {
                    b.in_play
                        && (b.pos.x - p.x).abs() < 0.03
                        && b.pos.y >= p.y - 0.02
                        && b.pos.y <= p.y + 0.08
                        && b.vel.y <= 0.10
                        && b.vel.norm() < 0.45
                })
            });
            if ball_on_plunger {
                rec_machine.push_input(InputEvent::PlungerPull(0.94));
                plunger_pulling = true;
                plunger_hold = 0;
            }
        }

        let want_left = rec_machine.world().balls().iter().any(|b| {
            b.in_play
                && left_zones.iter().any(|(pv, len)| {
                    (b.pos.x - pv.x).abs() <= *len + 0.035 && (b.pos.y - pv.y).abs() <= 0.055
                })
        });
        let want_right = rec_machine.world().balls().iter().any(|b| {
            b.in_play
                && right_zones.iter().any(|(pv, len)| {
                    (b.pos.x - pv.x).abs() <= *len + 0.035 && (b.pos.y - pv.y).abs() <= 0.055
                })
        });

        if want_left && left_hold == 0 {
            rec_machine.push_input(InputEvent::LeftFlipper(true));
            left_hold = 1200;
        } else if left_hold > 0 {
            left_hold = left_hold.saturating_sub(step_chunk);
            if left_hold == 0 {
                rec_machine.push_input(InputEvent::LeftFlipper(false));
            }
        }

        if want_right && right_hold == 0 {
            rec_machine.push_input(InputEvent::RightFlipper(true));
            right_hold = 1200;
        } else if right_hold > 0 {
            right_hold = right_hold.saturating_sub(step_chunk);
            if right_hold == 0 {
                rec_machine.push_input(InputEvent::RightFlipper(false));
            }
        }

        if !nudged && rec_machine.tick() >= 25_000 {
            rec_machine.push_input(InputEvent::Nudge { fx: 0.75, fy: 0.25 });
            nudged = true;
        }
    }

    let total_ticks = rec_machine.tick();
    let recorded_hash = rec_machine.state_hash();
    let recorded_score = rec_machine.rules().current_player_score();

    let replay_json = rec_machine
        .apply_command(SimCommand::ExportReplay)?
        .ok_or_else(|| "ExportReplay returned None".to_string())?;
    let log = ReplayLog::from_json_str(&replay_json)
        .map_err(|e| format!("ReplayLog parse error: {e}"))?;

    let mut replay_hashes = Vec::with_capacity(2);
    let mut replay_scores = Vec::with_capacity(2);
    for run_idx in 0..2_u64 {
        let mut m = PinballMachine::new(
            table.clone(),
            seed.wrapping_add(run_idx + 1),
            MachineTuning::default(),
        );
        m.apply_command(SimCommand::ImportReplay {
            replay_json: replay_json.clone(),
        })?;
        m.apply_command(SimCommand::StartReplay)?;
        m.step_us(total_ticks * DT_MICROSECONDS);
        if m.tick() != total_ticks {
            return Err(format!(
                "replay {} tick mismatch: expected {total_ticks}, got {}",
                run_idx + 1,
                m.tick()
            ));
        }
        replay_hashes.push(m.state_hash());
        replay_scores.push(m.rules().current_player_score());
    }

    let passed = log.final_state_hash == recorded_hash
        && replay_hashes[0] == recorded_hash
        && replay_hashes[1] == recorded_hash
        && replay_scores[0] == recorded_score
        && replay_scores[1] == recorded_score;

    println!("=== Bit-Exact Replay Verification (PH-3) ===");
    println!("Table:           {} ({})", table.meta.name, table.meta.id);
    println!("Seed / Ticks:    {seed} / {total_ticks} ({:.2} sim-s)", total_ticks as f64 * DT_SECONDS);
    println!("Recorded inputs: {}", log.inputs.len());
    println!("Recorded score:  {recorded_score} (replay1={}, replay2={})", replay_scores[0], replay_scores[1]);
    println!("Recorded hash:   0x{recorded_hash:016x}");
    println!("Replay 1 hash:   0x{:016x}", replay_hashes[0]);
    println!("Replay 2 hash:   0x{:016x}", replay_hashes[1]);
    println!("Bit-exact match: {}", if passed { "PASS" } else { "FAIL" });

    Ok(passed)
}

fn apply_calibration_params(base: &TablePackage, params: &CalibrationParams) -> (TablePackage, MachineTuning) {
    let mut pkg = base.clone();
    pkg.dimensions.slope_deg = params.slope_deg;

    let mut has_wood = false;
    let mut has_rubber = false;
    for mat in &mut pkg.materials {
        match mat.surface_kind {
            SurfaceKind::Wood => {
                has_wood = true;
                mat.mu = params.playfield_mu;
                mat.rolling_resistance = Some(params.rolling_resistance);
            }
            SurfaceKind::Rubber => {
                has_rubber = true;
                mat.e0 = params.rubber_e0;
                mat.k = params.rubber_k;
            }
            _ => {}
        }
    }
    if !has_wood {
        pkg.materials.push(MaterialDef {
            id: "mat_wood_cal".into(),
            e0: 0.45,
            k: 0.05,
            mu: params.playfield_mu,
            dispersion: 0.0,
            rolling_resistance: Some(params.rolling_resistance),
            surface_kind: SurfaceKind::Wood,
        });
    }
    if !has_rubber {
        pkg.materials.push(MaterialDef {
            id: "mat_rubber_cal".into(),
            e0: params.rubber_e0,
            k: params.rubber_k,
            mu: 0.65,
            dispersion: 0.0,
            rolling_resistance: None,
            surface_kind: SurfaceKind::Rubber,
        });
    }

    let tuning = MachineTuning {
        slope_deg: params.slope_deg,
        rubber_wear: 0.0,
        flipper_power: params.flipper_force_scale,
        wax_level: 0.5,
        shaker_perturbation: true,
        glass_enabled: true,
    };

    (pkg, tuning)
}

fn cmd_eval_trajectory(args: &[String]) -> Result<bool, String> {
    let table_arg = parse_flag_value(args, "--table")?
        .ok_or_else(|| "eval-trajectory requires --table <dir|file>".to_string())?;
    let params_arg = parse_flag_value(args, "--params")?
        .ok_or_else(|| "eval-trajectory requires --params <params.json>".to_string())?;
    let shots_arg = parse_flag_value(args, "--shots")?
        .ok_or_else(|| "eval-trajectory requires --shots <shots.json>".to_string())?;
    let out_arg = parse_flag_value(args, "--out")?
        .ok_or_else(|| "eval-trajectory requires --out <out.json>".to_string())?;

    let base_table = load_table(Path::new(&table_arg))?;
    let params_raw = fs::read_to_string(&params_arg)
        .map_err(|e| format!("failed to read params '{params_arg}': {e}"))?;
    let params: CalibrationParams = serde_json::from_str(&params_raw)
        .map_err(|e| format!("failed to parse params '{params_arg}': {e}"))?;

    let shots_raw = fs::read_to_string(&shots_arg)
        .map_err(|e| format!("failed to read shots '{shots_arg}': {e}"))?;
    let req: EvalTrajectoryRequest = serde_json::from_str(&shots_raw)
        .map_err(|e| format!("failed to parse shots '{shots_arg}': {e}"))?;

    let (cal_table, tuning) = apply_calibration_params(&base_table, &params);
    let nc_switches: BTreeMap<String, bool> = cal_table
        .wiring
        .switches
        .iter()
        .map(|s| (s.id.clone(), s.normally_closed))
        .collect();

    let mut out_shots = Vec::with_capacity(req.shots.len());

    for shot in &req.shots {
        let mut world = PhysicsWorld::new(cal_table.clone(), req.seed, tuning);
        world.set_debug_capture(false);
        world.place_ball(
            Some(0),
            shot.initial_pos,
            shot.initial_vel,
            shot.initial_omega,
        );

        let mut inputs = shot.inputs.clone();
        inputs.sort_by_key(|e| (e.tick, e.time_us));
        let mut inp_cursor = 0usize;

        let sample_hz = shot.sample_hz.max(1.0);
        let sample_period_s = 1.0 / sample_hz;
        let duration_s = shot.duration_s.max(0.0);
        let total_ticks = (duration_s / DT_SECONDS).ceil() as u64;

        let mut samples = Vec::with_capacity((duration_s * sample_hz).ceil() as usize + 2);
        samples.push(TrajectorySample {
            t: 0.0,
            pos: shot.initial_pos,
            vel: shot.initial_vel,
        });
        let mut next_sample_idx: u64 = 1;
        let mut switches = Vec::new();

        for tick_idx in 0..total_ticks {
            while inp_cursor < inputs.len() {
                let entry = &inputs[inp_cursor];
                let entry_tick = if entry.tick > 0 || entry.time_us == 0 {
                    entry.tick
                } else {
                    entry.time_us / DT_MICROSECONDS
                };
                if entry_tick <= tick_idx {
                    world.push_input(entry.input);
                    inp_cursor += 1;
                } else {
                    break;
                }
            }

            world.step_tick();
            let t_prev = (tick_idx as f64) * DT_SECONDS;
            let t_now = ((tick_idx + 1) as f64) * DT_SECONDS;

            for sw in world.drain_switch_events() {
                let nc = nc_switches.get(&sw.switch_id).copied().unwrap_or(false);
                if sw.closed != nc {
                    switches.push(EvalSwitchHit {
                        t_us: sw.time_us,
                        switch_id: sw.switch_id,
                    });
                }
            }

            let b = &world.balls()[0];
            loop {
                let t_target = (next_sample_idx as f64) * sample_period_s;
                if t_target > duration_s + 1e-9 || t_target > t_now + 1e-12 {
                    break;
                }
                let alpha = ((t_target - t_prev) / DT_SECONDS).clamp(0.0, 1.0);
                let pos = b.prev_pos.lerp(b.pos, alpha);
                samples.push(TrajectorySample {
                    t: (t_target * 1e9).round() * 1e-9,
                    pos,
                    vel: b.vel,
                });
                next_sample_idx += 1;
            }
        }

        out_shots.push(EvalShotResult {
            id: shot.id.clone(),
            samples,
            switches,
        });
    }

    let result = EvalTrajectoryResult { shots: out_shots };
    let json = serde_json::to_string_pretty(&result)
        .map_err(|e| format!("failed to serialize output JSON: {e}"))?;
    if let Some(parent) = Path::new(&out_arg).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "failed to create output directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
    }
    fs::write(&out_arg, json)
        .map_err(|e| format!("failed to write output '{out_arg}': {e}"))?;
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1] == "--help" || args[1] == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    let sub_args = &args[2..];
    let res = match args[1].as_str() {
        "verify-physics" => cmd_verify_physics(),
        "verify-techniques" => cmd_verify_techniques(sub_args),
        "bench-10khz" => cmd_bench_10khz(sub_args),
        "test-rules" => cmd_test_rules(sub_args),
        "run-bot" => cmd_run_bot(sub_args),
        "replay-check" => cmd_replay_check(sub_args),
        "eval-trajectory" => cmd_eval_trajectory(sub_args),
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            return ExitCode::FAILURE;
        }
    };

    match res {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn cli_verify_physics_passes() {
        assert!(physics_checks::run_verify_physics());
    }

    #[test]
    fn cli_verify_techniques_passes_on_test_bench() {
        let bench_dir = workspace_root().join("tables/test-bench");
        let table = load_table(&bench_dir).expect("load test-bench");
        assert!(techniques::run_verify_techniques(&table).expect("verify-techniques"));
    }

    #[test]
    fn cli_eval_trajectory_contract_roundtrip() {
        let bench_dir = workspace_root().join("tables/test-bench");
        let tmp = std::env::temp_dir().join("pinball_cli_unit_eval");
        fs::create_dir_all(&tmp).unwrap();
        let params_path = tmp.join("params.json");
        let shots_path = tmp.join("shots.json");
        let out_path = tmp.join("out.json");

        fs::write(
            &params_path,
            r#"{"slope_deg":6.5,"playfield_mu":0.14,"rolling_resistance":0.003,"rubber_e0":0.72,"rubber_k":0.14,"flipper_force_scale":1.0}"#,
        )
        .unwrap();
        fs::write(
            &shots_path,
            r#"{"seed":42,"shots":[{"id":"s1","initial_pos":[0.20,0.30,0.0135],"initial_vel":[0.2,1.8,0.0],"initial_omega":[0,0,0],"duration_s":0.3,"sample_hz":240,"inputs":[]}]}"#,
        )
        .unwrap();

        let args = vec![
            "--table".to_string(),
            bench_dir.to_string_lossy().into_owned(),
            "--params".to_string(),
            params_path.to_string_lossy().into_owned(),
            "--shots".to_string(),
            shots_path.to_string_lossy().into_owned(),
            "--out".to_string(),
            out_path.to_string_lossy().into_owned(),
        ];
        assert!(cmd_eval_trajectory(&args).expect("eval-trajectory"));

        let out_raw = fs::read_to_string(&out_path).unwrap();
        let parsed: EvalTrajectoryResult = serde_json::from_str(&out_raw).unwrap();
        assert_eq!(parsed.shots.len(), 1);
        assert_eq!(parsed.shots[0].id, "s1");
        assert!(parsed.shots[0].samples.len() >= 70);
        let _ = fs::remove_dir_all(&tmp);
    }
}

