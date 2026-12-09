use pinball_rules::{run_bot_games, BotConfig, PinballMachine, WorkshopEvaluator};
use pinball_schema::{
    DrillStatus, DrillTechnique, FrameSnapshot, GamePhase, InputEvent, MachineTuning, ReplayLog,
    ReplayStatus, SimCommand, TablePackage, Vec3, WorkshopDrillDef, BALL_RADIUS_M, DT_MICROSECONDS,
};
use std::path::PathBuf;
use std::time::Instant;

fn load_table(rel_dir: &str) -> TablePackage {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = manifest_dir.parent().unwrap().parent().unwrap().join(rel_dir);
    TablePackage::load_from_dir(&dir).unwrap_or_else(|e| panic!("failed to load {rel_dir}: {e}"))
}

fn plunge_and_play_ticks(machine: &mut PinballMachine, max_ticks: u64) {
    let mut elapsed = 0u64;
    let mut plunger_pulling = false;
    let mut plunger_hold_ticks = 0u64;
    let mut plunger_cooldown = 0u64;
    let mut left_hold = 0u64;
    let mut right_hold = 0u64;

    while elapsed < max_ticks {
        machine.step_us(200 * DT_MICROSECONDS);
        elapsed += 200;

        if plunger_cooldown > 0 {
            plunger_cooldown = plunger_cooldown.saturating_sub(200);
        }
        if plunger_pulling {
            plunger_hold_ticks += 200;
            if plunger_hold_ticks >= 220_000 / DT_MICROSECONDS {
                machine.push_input(InputEvent::PlungerRelease);
                plunger_pulling = false;
                plunger_hold_ticks = 0;
                plunger_cooldown = 5_000;
            }
        } else if plunger_cooldown == 0 {
            let ball_on_plunger = machine.world().balls().iter().any(|b| {
                b.in_play
                    && b.pos.x > 0.47
                    && b.pos.y < 0.13
                    && b.vel.y <= 0.10
                    && b.vel.norm() < 0.4
            });
            if ball_on_plunger {
                machine.push_input(InputEvent::PlungerPull(0.95));
                plunger_pulling = true;
                plunger_hold_ticks = 0;
            }
        }

        let want_left = machine.world().balls().iter().any(|b| {
            b.in_play && b.pos.x < 0.25 && b.pos.y > 0.11 && b.pos.y < 0.21
        });
        let want_right = machine.world().balls().iter().any(|b| {
            b.in_play && b.pos.x >= 0.23 && b.pos.x < 0.46 && b.pos.y > 0.11 && b.pos.y < 0.21
        });

        if want_left && left_hold == 0 {
            machine.push_input(InputEvent::LeftFlipper(true));
            left_hold = 1_200;
        } else if left_hold > 0 {
            left_hold = left_hold.saturating_sub(200);
            if left_hold == 0 {
                machine.push_input(InputEvent::LeftFlipper(false));
            }
        }

        if want_right && right_hold == 0 {
            machine.push_input(InputEvent::RightFlipper(true));
            right_hold = 1_200;
        } else if right_hold > 0 {
            right_hold = right_hold.saturating_sub(200);
            if right_hold == 0 {
                machine.push_input(InputEvent::RightFlipper(false));
            }
        }

        if elapsed >= 40_000 && machine.rules().current_player_score() > 0 {
            break;
        }
    }
    if left_hold > 0 {
        machine.push_input(InputEvent::LeftFlipper(false));
    }
    if right_hold > 0 {
        machine.push_input(InputEvent::RightFlipper(false));
    }
}

#[test]
fn full_machine_lifecycle_all_authored_tables() {
    for rel in ["tables/test-bench", "tables/showcase-reef", "tables/jaws-premium"] {
        let table = load_table(rel);
        let mut machine = PinballMachine::new(table.clone(), 42, MachineTuning::default());

        machine.start_game(1, false);
        assert_eq!(machine.rules().game_phase(), GamePhase::InProgress);
        assert_eq!(machine.world().active_ball_count(), 1);
        assert!(matches!(
            machine.snapshot(0.0).replay_state,
            ReplayStatus::Recording { .. }
        ));

        plunge_and_play_ticks(&mut machine, 150_000);

        let snap: FrameSnapshot = machine.snapshot(0.5);
        assert_eq!(snap.tick, machine.tick());
        assert!(snap.tick >= 40_000);
        assert_eq!(snap.state_hash, machine.state_hash());
        assert_eq!(snap.lcd.current_player, 1);
        assert!(!snap.flippers.is_empty());
        assert!(!snap.audio_events.is_empty(), "{rel}: expected audio events");

        // Audio events should drain on snapshot so a second immediate snapshot has none.
        let snap2 = machine.snapshot(0.5);
        assert!(snap2.audio_events.is_empty());

        for b in &snap.balls {
            assert!(
                b.pos.is_finite() && b.vel.is_finite() && b.omega.is_finite(),
                "{rel}: non-finite ball state"
            );
        }

        assert!(
            machine.rules().current_player_score() > 0,
            "{rel}: expected score > 0 after plunge & flipper play, got {}",
            machine.rules().current_player_score()
        );

        // Verify light shows propagated into PhysicsWorld virtual hardware LEDs.
        let any_lit_in_world = machine
            .world()
            .hardware()
            .lamps()
            .iter()
            .any(|l| l.current_intensity > 0.01);
        assert!(
            any_lit_in_world,
            "{rel}: expected RulesEngine light shows/GI to illuminate PhysicsWorld LEDs"
        );
    }
}

#[test]
fn replay_export_import_playback_bit_exact_state_hash() {
    let table = load_table("tables/showcase-reef");
    let tuning = MachineTuning {
        slope_deg: 6.7,
        wax_level: 0.6,
        ..MachineTuning::default()
    };

    let mut m1 = PinballMachine::new(table.clone(), 0xCAFE_BABE_1234_5678, tuning);
    m1.start_game(1, false);

    m1.push_input(InputEvent::PlungerPull(0.92));
    m1.step_us(210_000);
    m1.push_input(InputEvent::PlungerRelease);
    m1.step_us(1_500_000);
    m1.push_input(InputEvent::LeftFlipper(true));
    m1.step_us(120_000);
    m1.push_input(InputEvent::LeftFlipper(false));
    m1.step_us(400_000);
    m1.push_input(InputEvent::RightFlipper(true));
    m1.step_us(110_000);
    m1.push_input(InputEvent::RightFlipper(false));
    m1.push_input(InputEvent::Nudge { fx: 0.7, fy: 0.25 });
    m1.step_us(800_000);

    let total_ticks = m1.tick();
    let expected_hash = m1.state_hash();
    let expected_score = m1.rules().current_player_score();

    let replay_json = m1
        .apply_command(SimCommand::ExportReplay)
        .expect("export should succeed")
        .expect("export should return json");
    let parsed_log = ReplayLog::from_json_str(&replay_json).expect("valid replay json");
    assert_eq!(parsed_log.final_state_hash, expected_hash);
    assert!(!parsed_log.inputs.is_empty());

    // Replay into a fresh machine with a completely different initial seed & tuning.
    let mut m2 = PinballMachine::new(table, 999, MachineTuning::default());
    m2.apply_command(SimCommand::ImportReplay {
        replay_json: replay_json.clone(),
    })
    .expect("import replay");
    m2.apply_command(SimCommand::StartReplay)
        .expect("start replay");

    let snap_playing = m2.snapshot(0.0);
    assert!(matches!(
        snap_playing.replay_state,
        ReplayStatus::Playing { .. }
    ));

    m2.step_us(total_ticks * DT_MICROSECONDS);
    assert_eq!(m2.tick(), total_ticks);
    assert_eq!(
        m2.state_hash(),
        expected_hash,
        "replayed state_hash must be bit-exact"
    );
    assert_eq!(m2.rules().current_player_score(), expected_score);

    // StopReplay transitions replay_state back to Idle.
    m2.apply_command(SimCommand::StopReplay).unwrap();
    assert_eq!(m2.snapshot(0.0).replay_state, ReplayStatus::Idle);

    // Mismatched table_id import returns Err.
    let other_table = load_table("tables/test-bench");
    let mut m3 = PinballMachine::new(other_table, 1, MachineTuning::default());
    assert!(m3
        .apply_command(SimCommand::ImportReplay { replay_json })
        .is_err());
}

#[test]
fn sim_commands_and_video_mode_and_tilt_sync() {
    let table = load_table("tables/showcase-reef");
    let mut machine = PinballMachine::new(table, 77, MachineTuning::default());
    machine.start_game(1, false);

    // 1. PlaceBall & LaunchBall
    machine
        .apply_command(SimCommand::PlaceBall {
            ball_index: Some(0),
            pos: Vec3::new(0.25, 0.50, BALL_RADIUS_M),
            vel: Vec3::new(0.0, 0.2, 0.0),
            omega: Vec3::ZERO,
        })
        .unwrap();
    assert!((machine.world().balls()[0].pos.x - 0.25).abs() < 1e-6);

    machine
        .apply_command(SimCommand::LaunchBall {
            speed_mps: Some(3.2),
        })
        .unwrap();

    // 2. SetPaused + StepFrames + SetSlowMo
    machine
        .apply_command(SimCommand::SetPaused { paused: true })
        .unwrap();
    assert!(machine.is_paused());
    let t0 = machine.tick();
    assert_eq!(machine.step_us(50_000), 0);
    machine.step_tick();
    assert_eq!(machine.tick(), t0);

    machine
        .apply_command(SimCommand::StepFrames { steps: 15 })
        .unwrap();
    assert_eq!(machine.tick(), t0 + 15);

    machine
        .apply_command(SimCommand::SetPaused { paused: false })
        .unwrap();
    machine
        .apply_command(SimCommand::SetSlowMo { scale: 0.5 })
        .unwrap();
    assert!((machine.slow_mo_scale() - 0.5).abs() < 1e-9);
    let executed = machine.step_us(10_000);
    assert_eq!(executed, 50);
    machine
        .apply_command(SimCommand::SetSlowMo { scale: 1.0 })
        .unwrap();

    // 3. StartMode + lamp sync
    machine
        .apply_command(SimCommand::StartMode {
            mode_id: "mode_kelp_dive".into(),
        })
        .unwrap();
    assert!(machine
        .rules()
        .active_modes()
        .contains(&"mode_kelp_dive".to_string()));
    machine.step_us(5_000);
    assert!(machine
        .world()
        .hardware()
        .lamps()
        .iter()
        .any(|l| l.current_intensity > 0.05));

    // 4. UpdateTuning
    let new_tuning = MachineTuning {
        slope_deg: 7.0,
        rubber_wear: 0.25,
        flipper_power: 1.15,
        wax_level: 0.85,
        shaker_perturbation: false,
        glass_enabled: false,
    };
    machine
        .apply_command(SimCommand::UpdateTuning { tuning: new_tuning })
        .unwrap();
    assert_eq!(machine.world().tuning(), new_tuning);

    // 5. ServiceFireCoil, ServiceToggleLamp, ServiceTriggerSwitch
    machine
        .apply_command(SimCommand::ServiceFireCoil {
            coil_id: "coil_flip_l".into(),
            duration_ms: Some(25.0),
        })
        .unwrap();
    assert!(machine
        .snapshot(0.0)
        .debug
        .active_coils
        .contains(&"coil_flip_l".to_string()));

    machine
        .apply_command(SimCommand::ServiceToggleLamp {
            lamp_id: "lamp_tidal_surge".into(),
            on: Some(true),
            color: Some([1.0, 0.25, 0.1]),
        })
        .unwrap();
    let toggled_lamp = machine
        .snapshot(0.0)
        .lamps
        .into_iter()
        .find(|l| l.id == "lamp_tidal_surge")
        .expect("lamp exists");
    assert!((toggled_lamp.intensity - 1.0).abs() < 1e-4);
    assert!((toggled_lamp.color[0] - 1.0).abs() < 1e-4);

    machine
        .apply_command(SimCommand::ServiceTriggerSwitch {
            switch_id: "sw_top_lane_1".into(),
            closed: true,
        })
        .unwrap();
    let sw = machine
        .snapshot(0.0)
        .switches
        .into_iter()
        .find(|s| s.id == "sw_top_lane_1")
        .unwrap();
    assert!(sw.closed);
    machine
        .apply_command(SimCommand::ServiceTriggerSwitch {
            switch_id: "sw_top_lane_1".into(),
            closed: false,
        })
        .unwrap();

    // 6. VideoMode input mapping (LeftFlipper/RightFlipper/ActionButton -> VideoLeft/Right/Fire)
    let now_us = machine.world().time_us();
    machine.rules_mut().trigger_event("ev_start_reef_patrol", now_us);
    assert_eq!(machine.rules().game_phase(), GamePhase::VideoMode);
    let x_before = machine
        .snapshot(0.0)
        .lcd
        .video_mode
        .expect("video mode active")
        .player_x;
    machine.push_input(InputEvent::LeftFlipper(true));
    machine.push_input(InputEvent::LeftFlipper(false));
    let x_after = machine
        .snapshot(0.0)
        .lcd
        .video_mode
        .expect("video mode active")
        .player_x;
    assert!(x_after < x_before, "LeftFlipper must move VideoMode left");
    machine.push_input(InputEvent::RightFlipper(true));
    machine.push_input(InputEvent::RightFlipper(false));
    machine.push_input(InputEvent::ActionButton(true));
    machine.push_input(InputEvent::ActionButton(false));

    // Cancel video mode via DrainBall or wait for end; verify ResetBall & DrainBall work cleanly.
    machine.start_game(1, false);
    // Heavy nudges trigger cabinet tilt warnings & tilt -> synced to RulesEngine.
    for _ in 0..10 {
        machine.push_input(InputEvent::Nudge { fx: 2.5, fy: 0.5 });
        machine.step_us(240_000);
    }
    assert!(machine.world().cabinet().tilted);
    assert!(machine.rules().is_tilted());

    // DrainBall moves to Ball 2 and resets cabinet tilt for Ball 2!
    machine
        .apply_command(SimCommand::DrainBall { ball_index: None })
        .unwrap();
    assert_eq!(machine.snapshot(0.0).lcd.current_ball, 2);
    assert!(!machine.rules().is_tilted());
    assert!(!machine.world().cabinet().tilted);

    machine.apply_command(SimCommand::ResetBall).unwrap();
    assert_eq!(machine.world().active_ball_count(), 1);
}

#[test]
fn workshop_drill_evaluator_cradle_fail_and_all_techniques() {
    let table = load_table("tables/test-bench");
    let mut machine = PinballMachine::new(table.clone(), 123, MachineTuning::default());

    // Pass drill_cradle by holding the left flipper up so the inlane ball traps cleanly.
    machine
        .apply_command(SimCommand::StartWorkshopDrill {
            drill_id: "drill_cradle".into(),
        })
        .unwrap();
    assert_eq!(machine.rules().game_phase(), GamePhase::Workshop);

    machine.push_input(InputEvent::LeftFlipper(true));
    machine.step_us(3_500_000); // 3.5 s

    let ws = machine.snapshot(0.0).workshop.expect("workshop active");
    assert_eq!(ws.drill_id, "drill_cradle");
    assert_eq!(ws.status, DrillStatus::Passed, "msg: {}", ws.message);
    assert_eq!(ws.attempts, 1);
    assert_eq!(ws.successes, 1);
    assert!((ws.success_rate - 1.0).abs() < 1e-9);

    // Run drill_nudge_pass without nudging -> ball drains -> Failed, attempts increments.
    machine
        .apply_command(SimCommand::StartWorkshopDrill {
            drill_id: "drill_nudge_pass".into(),
        })
        .unwrap();
    machine.push_input(InputEvent::LeftFlipper(false));
    machine.step_us(2_000_000);

    let ws_fail = machine.snapshot(0.0).workshop.expect("workshop active");
    assert_eq!(ws_fail.drill_id, "drill_nudge_pass");
    assert_eq!(ws_fail.status, DrillStatus::Failed);
    assert_eq!(ws_fail.attempts, 1);
    assert_eq!(ws_fail.successes, 0);

    // Verify WorkshopEvaluator handles ALL 9 DrillTechnique variants cleanly.
    let all_techniques = [
        DrillTechnique::Cradle,
        DrillTechnique::DeadFlip,
        DrillTechnique::PostPass,
        DrillTechnique::TapPass,
        DrillTechnique::LiveCatch,
        DrillTechnique::DropCatch,
        DrillTechnique::NudgePass,
        DrillTechnique::BackhandShot,
        DrillTechnique::Custom,
    ];
    let mut custom_table = table;
    custom_table.rules.workshop_drills = all_techniques
        .iter()
        .enumerate()
        .map(|(i, &tech)| WorkshopDrillDef {
            id: format!("tech_{i}"),
            name: format!("Tech {tech:?}"),
            technique: tech,
            description: "Synthetic technique check".into(),
            ball_spawn_pos: Vec3::new(0.25, 0.50, BALL_RADIUS_M),
            ball_spawn_vel: Vec3::ZERO,
            ball_spawn_omega: Vec3::ZERO,
            target_zone_min: Some(Vec3::new(0.20, 0.40, 0.0)),
            target_zone_max: Some(Vec3::new(0.30, 0.60, 0.05)),
            max_exit_speed_mps: Some(0.5),
            required_hold_s: 0.05,
            timeout_s: 1.0,
            success_switch_ids: Vec::new(),
        })
        .collect();

    let eval = WorkshopEvaluator::new(&custom_table);
    let mut m_custom = PinballMachine::new(custom_table.clone(), 5, MachineTuning::default());
    for (i, _) in all_techniques.iter().enumerate() {
        let id = format!("tech_{i}");
        m_custom
            .apply_command(SimCommand::StartWorkshopDrill {
                drill_id: id.clone(),
            })
            .unwrap();
        m_custom.step_us(80_000);
        let snap = m_custom.snapshot(0.0).workshop.unwrap();
        assert_eq!(snap.status, DrillStatus::Passed, "drill {id} failed: {}", snap.message);
        assert!(eval.get_drill(&id).is_some());
    }
}

#[test]
fn run_bot_games_smoke_and_determinism() {
    let mut results = Vec::new();
    for rel in ["tables/showcase-reef", "tables/jaws-premium"] {
        let table = load_table(rel);
        let cfg = BotConfig {
            games: 10,
            max_ticks_per_game: 150_000,
            seed: 2026,
            tournament: false,
        };
        let stats = run_bot_games(&table, cfg);
        eprintln!(
            "[bot-smoke] {rel}: games={}, ticks={}, balls={}, avg_ball_s={:.2}, min={}, max={}, mean={:.0}, tunnels={}, nans={}, stuck={}",
            stats.games_played,
            stats.total_ticks,
            stats.total_balls_played,
            stats.avg_ball_duration_s,
            stats.min_score,
            stats.max_score,
            stats.mean_score,
            stats.tunnel_escapes,
            stats.nan_events,
            stats.stuck_recoveries
        );
        let stats_repeat = run_bot_games(&table, cfg);
        assert_eq!(stats, stats_repeat, "{rel}: bot run must be deterministic");
        results.push((rel, stats));
    }

    for (rel, stats) in results {
        assert_eq!(stats.games_played, 10);
        assert!(stats.total_balls_played >= 10);
        assert!(stats.avg_ball_duration_s > 0.0);
        assert_eq!(stats.nan_events, 0, "{rel}: unexpected NaN event");
        assert!(stats.max_score > 0, "{rel}: expected max_score > 0");
        assert!(stats.mean_score > 0.0, "{rel}: expected mean_score > 0");
        assert_eq!(stats.tunnel_escapes, 0, "{rel}: unexpected tunnel escape");
    }
}

#[test]
fn bot_500_games_throughput_release() {
    if cfg!(debug_assertions) {
        return;
    }
    let table = load_table("tables/test-bench");
    let t0 = Instant::now();
    let stats = run_bot_games(
        &table,
        BotConfig {
            games: 500,
            max_ticks_per_game: 12_000,
            seed: 99,
            tournament: true,
        },
    );
    let elapsed_s = t0.elapsed().as_secs_f64();
    eprintln!(
        "[bot-perf] 500 games ({} ticks, mean score {:.0}) in {:.3}s",
        stats.total_ticks, stats.mean_score, elapsed_s
    );
    assert_eq!(stats.games_played, 500);
    assert_eq!(stats.tunnel_escapes, 0);
    assert_eq!(stats.nan_events, 0);
}
