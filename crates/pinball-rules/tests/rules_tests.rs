use pinball_rules::{
    run_all_scenarios, run_scenario, EventJournal, OperatorSettingsOverride, RulesEngine,
};
use pinball_schema::{
    CoilDef, CounterDef, Dimensions, FlipLockConfig, FlipperButtonBinding, FlipperSide,
    GamePhase, GeneralRulesSettings, HardwareCommand, InputEvent, LampDef, LampKind,
    LampStateTarget, LightShowDef, LightShowStep, MaterialDef, MechanismDef, ModeDef,
    ModeLightShowBinding, MultiballDef, MultiplierDef, PresetOverrides, RuleAction,
    RuleBindingDef, RuleCondition, RulePresetDef, RulesDef, ScenarioAction, ScenarioDef,
    ScenarioExpectations, ScenarioStep, ScoreRuleDef, SequenceDef, ShotDef, StateMachineDef,
    StateTransitionDef, SurfaceKind, SwitchDef, SwitchEvent, SwitchEventMapping, TableMeta,
    TablePackage, TimerDef, Vec3, VideoModeConfig, WiringDef, WizardRequirementDef,
    CURRENT_SCHEMA_VERSION, DT_MICROSECONDS, DT_SECONDS,
};
use std::collections::BTreeMap;

fn sw_event(time_us: u64, switch_id: &str, closed: bool) -> SwitchEvent {
    SwitchEvent {
        tick: time_us / DT_MICROSECONDS,
        time_us,
        switch_id: switch_id.to_string(),
        closed,
    }
}

fn step_rules(engine: &mut RulesEngine, time_us: &mut u64, duration_s: f64) -> Vec<HardwareCommand> {
    let ticks = (duration_s * 10_000.0).round() as u64;
    let mut cmds = Vec::new();
    for _ in 0..ticks {
        *time_us += DT_MICROSECONDS;
        cmds.extend(engine.tick(DT_SECONDS, *time_us));
    }
    cmds
}

fn build_reef_test_table() -> TablePackage {
    let mut wiz_comp = BTreeMap::new();
    wiz_comp.insert("mode_alpha".to_string(), 1);

    let mut sc_counters = BTreeMap::new();
    sc_counters.insert("boss_shield".to_string(), 80.0);

    TablePackage {
        schema_version: CURRENT_SCHEMA_VERSION,
        meta: TableMeta {
            id: "reef_test".to_string(),
            name: "Reef Test Table".to_string(),
            version: "1.0.0".to_string(),
            description: "Original IP-clean test table for rules verification".to_string(),
            is_showcase: true,
            author: "Pinball Contributors".to_string(),
            reference_code_version: "1.0".to_string(),
            legal_notice: "Original test fixture".to_string(),
        },
        dimensions: Dimensions::default(),
        materials: vec![MaterialDef {
            id: "mat_rubber".to_string(),
            e0: 0.78,
            k: 0.14,
            mu: 0.6,
            dispersion: 0.0,
            rolling_resistance: None,
            surface_kind: SurfaceKind::Rubber,
        }],
        colliders: Vec::new(),
        mechanisms: vec![
            MechanismDef::Flipper {
                id: "flipper_mini".to_string(),
                side: FlipperSide::Mini,
                pivot: Vec3::new(0.40, 0.55, 0.0),
                length: 0.045,
                base_radius: 0.008,
                tip_radius: 0.005,
                height: 0.02,
                rest_angle_rad: 2.6,
                active_angle_rad: 3.5,
                inertia: 6e-5,
                max_torque: 1.5,
                torque_curve: Vec::new(),
                return_spring_k: 0.8,
                damping: 0.02,
                stop_restitution: 0.15,
                stop_stiffness: 60.0,
                eos_angle_fraction: 0.9,
                material_id: "mat_rubber".to_string(),
                coil_id: "coil_flip_mini".to_string(),
                eos_switch_id: None,
                button_input: FlipperButtonBinding::Right,
                hold_lock_max_s: Some(20.0),
                color_hint: None,
            },
            MechanismDef::Plunger {
                id: "plunger_main".to_string(),
                pos: Vec3::new(0.492, 0.05, 0.0135),
                dir: Vec3::UNIT_Y,
                max_pull_m: 0.075,
                spring_k: 900.0,
                tip_mass: 0.04,
                tip_radius: 0.009,
                damping: 0.4,
                noise_std: 0.0,
                material_id: "mat_rubber".to_string(),
                shooter_lane_switch_id: Some("sw_shooter_lane".to_string()),
                auto_plunge_coil_id: Some("coil_auto".to_string()),
            },
            MechanismDef::Trough {
                id: "trough_main".to_string(),
                capacity: 4,
                drain_zone_min: Vec3::ZERO,
                drain_zone_max: Vec3::new(0.4, 0.04, 0.04),
                eject_pos: Vec3::new(0.492, 0.08, 0.0135),
                eject_vel: Vec3::new(0.0, 0.4, 0.0),
                eject_coil_id: "coil_trough".to_string(),
                jam_switch_id: None,
                slot_switch_ids: vec![
                    "sw_trough_1".to_string(),
                    "sw_trough_2".to_string(),
                    "sw_trough_3".to_string(),
                    "sw_trough_4".to_string(),
                ],
            },
        ],
        wiring: WiringDef {
            switches: vec![
                SwitchDef {
                    id: "sw_standup_1".to_string(),
                    number: 1,
                    name: "Standup 1".to_string(),
                    debounce_ms: 1.0,
                    latency_ms: 0.5,
                    normally_closed: false,
                },
                SwitchDef {
                    id: "sw_ramp_entry".to_string(),
                    number: 2,
                    name: "Ramp Entry".to_string(),
                    debounce_ms: 1.0,
                    latency_ms: 0.5,
                    normally_closed: false,
                },
                SwitchDef {
                    id: "sw_spinner".to_string(),
                    number: 3,
                    name: "Left Spinner".to_string(),
                    debounce_ms: 1.0,
                    latency_ms: 0.5,
                    normally_closed: false,
                },
                SwitchDef {
                    id: "sw_orbit_a".to_string(),
                    number: 4,
                    name: "Orbit A".to_string(),
                    debounce_ms: 1.0,
                    latency_ms: 0.5,
                    normally_closed: false,
                },
                SwitchDef {
                    id: "sw_orbit_b".to_string(),
                    number: 5,
                    name: "Orbit B".to_string(),
                    debounce_ms: 1.0,
                    latency_ms: 0.5,
                    normally_closed: false,
                },
                SwitchDef {
                    id: "sw_drain".to_string(),
                    number: 6,
                    name: "Outhole Drain".to_string(),
                    debounce_ms: 2.0,
                    latency_ms: 1.0,
                    normally_closed: false,
                },
            ],
            coils: vec![
                CoilDef {
                    id: "coil_flip_mini".to_string(),
                    number: 1,
                    name: "Mini Flipper".to_string(),
                    pulse_ms: 30.0,
                    hold_pwm: 0.4,
                    max_force: 25.0,
                    min_off_ms: 5.0,
                },
                CoilDef {
                    id: "coil_trough".to_string(),
                    number: 2,
                    name: "Trough Eject".to_string(),
                    pulse_ms: 25.0,
                    hold_pwm: 0.0,
                    max_force: 20.0,
                    min_off_ms: 50.0,
                },
                CoilDef {
                    id: "coil_auto".to_string(),
                    number: 3,
                    name: "Auto Plunge".to_string(),
                    pulse_ms: 30.0,
                    hold_pwm: 0.0,
                    max_force: 35.0,
                    min_off_ms: 50.0,
                },
                CoilDef {
                    id: "coil_diverter".to_string(),
                    number: 4,
                    name: "Diverter".to_string(),
                    pulse_ms: 20.0,
                    hold_pwm: 0.3,
                    max_force: 15.0,
                    min_off_ms: 10.0,
                },
            ],
            lamps: vec![
                LampDef {
                    id: "lamp_center".to_string(),
                    number: 1,
                    name: "Center Insert".to_string(),
                    pos: Vec3::new(0.25, 0.5, 0.0),
                    kind: LampKind::Insert,
                    rise_ms: 0.0,
                    default_color: [0.0, 0.5, 1.0],
                },
                LampDef {
                    id: "lamp_gi".to_string(),
                    number: 2,
                    name: "Playfield GI".to_string(),
                    pos: Vec3::new(0.25, 0.5, 0.05),
                    kind: LampKind::Gi,
                    rise_ms: 100.0,
                    default_color: [1.0, 0.95, 0.85],
                },
            ],
            motors: Vec::new(),
            shaker: None,
        },
        rules: RulesDef {
            general: GeneralRulesSettings {
                balls_per_game: 3,
                max_players: 4,
                ball_save_s: 5.0,
                extra_balls_enabled: true,
                max_extra_balls_per_ball: 2,
                tilt_warnings: 2,
                tilt_bob_sensitivity: 1.0,
                match_feature_enabled: true,
                match_probability: 0.10,
                bonus_base: 10_000,
            },
            presets: vec![
                RulePresetDef {
                    id: "factory".to_string(),
                    name: "Factory".to_string(),
                    is_tournament: false,
                    overrides: PresetOverrides::default(),
                },
                RulePresetDef {
                    id: "tournament".to_string(),
                    name: "Tournament".to_string(),
                    is_tournament: true,
                    overrides: PresetOverrides {
                        balls_per_game: Some(3),
                        ball_save_s: Some(3.0),
                        extra_balls_enabled: Some(false),
                        tilt_warnings: Some(1),
                        match_feature_enabled: Some(false),
                    },
                },
            ],
            multipliers: vec![
                MultiplierDef {
                    id: "mult_playfield".to_string(),
                    name: "Playfield Multiplier".to_string(),
                    initial_value: 2.0,
                    min_value: 1.0,
                    max_value: 8.0,
                    permanent_persistent_across_balls: true,
                    reset_on_ball_end: false,
                    reset_on_mode_fail: false,
                    temporary_duration_s: Some(10.0),
                    excluded_modes: vec!["mode_wizard".to_string()],
                    excluded_scoring_tags: vec!["bonus".to_string()],
                },
                MultiplierDef {
                    id: "mult_hurry".to_string(),
                    name: "Hurry Multiplier".to_string(),
                    initial_value: 1.0,
                    min_value: 1.0,
                    max_value: 6.0,
                    permanent_persistent_across_balls: false,
                    reset_on_ball_end: true,
                    reset_on_mode_fail: true,
                    temporary_duration_s: Some(5.0),
                    excluded_modes: Vec::new(),
                    excluded_scoring_tags: Vec::new(),
                },
            ],
            switch_events: vec![
                SwitchEventMapping {
                    switch_id: "sw_standup_1".to_string(),
                    on_close: true,
                    on_open: false,
                    event_name: "ev_standup_hit".to_string(),
                    min_interval_ms: 0.0,
                },
                SwitchEventMapping {
                    switch_id: "sw_spinner".to_string(),
                    on_close: true,
                    on_open: false,
                    event_name: "ev_spinner".to_string(),
                    min_interval_ms: 0.0,
                },
            ],
            shots: vec![
                ShotDef {
                    id: "shot_ramp".to_string(),
                    name: "Main Ramp".to_string(),
                    switches: vec!["sw_ramp_entry".to_string()],
                    window_s: None,
                    cancel_switches: Vec::new(),
                    event_name: "ev_ramp_shot".to_string(),
                    tags: vec!["ramp".to_string()],
                },
                ShotDef {
                    id: "shot_orbit".to_string(),
                    name: "Full Orbit".to_string(),
                    switches: vec!["sw_orbit_a".to_string(), "sw_orbit_b".to_string()],
                    window_s: Some(1.5),
                    cancel_switches: vec!["sw_standup_1".to_string()],
                    event_name: "ev_orbit_made".to_string(),
                    tags: vec!["orbit".to_string()],
                },
            ],
            sequences: vec![SequenceDef {
                id: "seq_combo".to_string(),
                name: "Standup Into Ramp".to_string(),
                steps: vec!["ev_standup_hit".to_string(), "ev_ramp_shot".to_string()],
                window_s: Some(3.0),
                reset_on_miss: true,
                event_name: "ev_combo_complete".to_string(),
            }],
            modes: vec![
                ModeDef {
                    id: "mode_base".to_string(),
                    name: "Base Playfield".to_string(),
                    priority: 10,
                    start_events: vec!["ev_ball_started".to_string()],
                    stop_events: Vec::new(),
                    block_events: Vec::new(),
                    persist_per_player: false,
                    timers: Vec::new(),
                    counters: Vec::new(),
                    state_machines: Vec::new(),
                    rules: vec![
                        RuleBindingDef {
                            on_event: "ev_extend_save".to_string(),
                            condition: None,
                            actions: vec![RuleAction::ExtendBallSave { seconds: 4.0 }],
                            consume_event: false,
                        },
                        RuleBindingDef {
                            on_event: "ev_grant_eb".to_string(),
                            condition: None,
                            actions: vec![RuleAction::AwardExtraBall { count: 1 }],
                            consume_event: false,
                        },
                        RuleBindingDef {
                            on_event: "ev_orbit_made".to_string(),
                            condition: None,
                            actions: vec![
                                RuleAction::AddScore {
                                    points: 50_000,
                                    multiplier_ids: vec!["mult_playfield".to_string()],
                                    tags: vec!["orbit".to_string()],
                                },
                                RuleAction::Hardware {
                                    command: HardwareCommand::CoilPulse {
                                        coil_id: "coil_diverter".to_string(),
                                        duration_ms: 25.0,
                                        power: 1.0,
                                    },
                                },
                            ],
                            consume_event: false,
                        },
                    ],
                    scoring: vec![
                        ScoreRuleDef {
                            on_event: "ev_spinner".to_string(),
                            base_points: 1_000,
                            multiplier_ids: Vec::new(),
                            counter_bonus_id: None,
                            counter_bonus_points: 0,
                            tags: vec!["spinner".to_string()],
                        },
                        ScoreRuleDef {
                            on_event: "ev_standup_hit".to_string(),
                            base_points: 5_000,
                            multiplier_ids: Vec::new(),
                            counter_bonus_id: None,
                            counter_bonus_points: 0,
                            tags: vec!["standup".to_string()],
                        },
                    ],
                    light_shows: Vec::new(),
                    script: None,
                },
                ModeDef {
                    id: "mode_alpha".to_string(),
                    name: "Alpha Encounter".to_string(),
                    priority: 100,
                    start_events: vec!["ev_combo_complete".to_string()],
                    stop_events: vec!["ev_alpha_expired".to_string(), "ev_alpha_stop".to_string()],
                    block_events: vec!["ev_spinner".to_string()],
                    persist_per_player: true,
                    timers: vec![TimerDef {
                        id: "t_alpha".to_string(),
                        duration_s: 15.0,
                        start_on_mode_start: true,
                        tick_event: None,
                        expire_event: "ev_alpha_expired".to_string(),
                        reset_events: vec!["ev_ramp_shot".to_string()],
                    }],
                    counters: vec![
                        CounterDef {
                            id: "boss_shield".to_string(),
                            initial: 100.0,
                            min: 0.0,
                            max: 100.0,
                            drain_per_sec: None,
                            regen_per_sec: Some(10.0),
                            persist_per_player: false,
                            on_zero_event: Some("ev_boss_defeated".to_string()),
                            on_max_event: None,
                        },
                        CounterDef {
                            id: "reef_progress".to_string(),
                            initial: 0.0,
                            min: 0.0,
                            max: 10.0,
                            drain_per_sec: None,
                            regen_per_sec: None,
                            persist_per_player: true,
                            on_zero_event: None,
                            on_max_event: Some("ev_reef_complete".to_string()),
                        },
                    ],
                    state_machines: vec![StateMachineDef {
                        id: "sm_phase".to_string(),
                        initial_state: "ready".to_string(),
                        states: vec!["ready".to_string(), "engaged".to_string()],
                        transitions: vec![StateTransitionDef {
                            from: "ready".to_string(),
                            event: "ev_ramp_shot".to_string(),
                            condition: Some(RuleCondition::ModeActive {
                                mode_id: "mode_alpha".to_string(),
                            }),
                            to: "engaged".to_string(),
                            actions: vec![
                                RuleAction::AddCounter {
                                    counter_id: "boss_shield".to_string(),
                                    delta: -20.0,
                                },
                                RuleAction::AddCounter {
                                    counter_id: "reef_progress".to_string(),
                                    delta: 3.0,
                                },
                            ],
                        }],
                    }],
                    rules: vec![
                        RuleBindingDef {
                            on_event: "ev_standup_hit".to_string(),
                            condition: None,
                            actions: vec![RuleAction::AddScore {
                                points: 50_000,
                                multiplier_ids: Vec::new(),
                                tags: vec!["mode".to_string()],
                            }],
                            consume_event: true,
                        },
                        RuleBindingDef {
                            on_event: "ev_boss_hit_heavy".to_string(),
                            condition: None,
                            actions: vec![RuleAction::AddCounter {
                                counter_id: "boss_shield".to_string(),
                                delta: -60.0,
                            }],
                            consume_event: false,
                        },
                        RuleBindingDef {
                            on_event: "ev_boss_defeated".to_string(),
                            condition: None,
                            actions: vec![
                                RuleAction::SetFlag {
                                    flag: "alpha_complete".to_string(),
                                    value: true,
                                },
                                RuleAction::StartLightShow {
                                    show_id: "show_flash".to_string(),
                                },
                            ],
                            consume_event: false,
                        },
                    ],
                    scoring: vec![ScoreRuleDef {
                        on_event: "ev_ramp_shot".to_string(),
                        base_points: 100_000,
                        multiplier_ids: vec!["mult_playfield".to_string()],
                        counter_bonus_id: None,
                        counter_bonus_points: 0,
                        tags: vec!["ramp".to_string()],
                    }],
                    light_shows: vec![ModeLightShowBinding {
                        show_id: "show_loop".to_string(),
                        on_event: None,
                        while_active: true,
                    }],
                    script: Some("on ev_script_ping: flag(\"script_ok\", true); score(2500)".to_string()),
                },
                ModeDef {
                    id: "mode_wizard".to_string(),
                    name: "Grand Reef Finale".to_string(),
                    priority: 500,
                    start_events: vec!["ev_wizard_ready".to_string()],
                    stop_events: Vec::new(),
                    block_events: Vec::new(),
                    persist_per_player: false,
                    timers: Vec::new(),
                    counters: Vec::new(),
                    state_machines: Vec::new(),
                    rules: vec![RuleBindingDef {
                        on_event: "ev_wizard_shot".to_string(),
                        condition: None,
                        actions: vec![RuleAction::AddScore {
                            points: 100_000,
                            multiplier_ids: vec!["mult_playfield".to_string()],
                            tags: vec!["wizard".to_string()],
                        }],
                        consume_event: false,
                    }],
                    scoring: Vec::new(),
                    light_shows: Vec::new(),
                    script: None,
                },
            ],
            light_shows: vec![
                LightShowDef {
                    id: "show_loop".to_string(),
                    duration_s: 1.0,
                    looping: true,
                    priority: 20,
                    steps: vec![
                        LightShowStep {
                            time_s: 0.0,
                            lamps: vec![LampStateTarget {
                                lamp_id: "lamp_center".to_string(),
                                color: [0.0, 0.2, 1.0],
                                intensity: 0.8,
                                fade_ms: 0.0,
                            }],
                        },
                        LightShowStep {
                            time_s: 0.5,
                            lamps: vec![LampStateTarget {
                                lamp_id: "lamp_center".to_string(),
                                color: [0.0, 0.8, 0.9],
                                intensity: 1.0,
                                fade_ms: 0.0,
                            }],
                        },
                    ],
                },
                LightShowDef {
                    id: "show_flash".to_string(),
                    duration_s: 0.5,
                    looping: false,
                    priority: 100,
                    steps: vec![LightShowStep {
                        time_s: 0.0,
                        lamps: vec![LampStateTarget {
                            lamp_id: "lamp_center".to_string(),
                            color: [1.0, 1.0, 0.0],
                            intensity: 1.5,
                            fade_ms: 0.0,
                        }],
                    }],
                },
            ],
            multiballs: vec![MultiballDef {
                id: "mb_reef".to_string(),
                name: "Reef Surge".to_string(),
                start_events: vec!["ev_boss_defeated".to_string()],
                ball_count: 3,
                ball_save_s: 10.0,
                add_a_ball_events: vec!["ev_add_ball".to_string()],
                end_at_ball_count: 1,
                end_event: Some("ev_mb_ended".to_string()),
                auto_launch_delay_ms: 0.0,
            }],
            flip_lock: Some(FlipLockConfig {
                enabled: true,
                mechanism_id: "flipper_mini".to_string(),
                trigger_input: "ActionButton".to_string(),
                max_hold_s: 20.0,
                cooldown_s: 2.0,
                require_ball_in_zone: false,
                active_event: Some("ev_fliplock_on".to_string()),
                release_event: Some("ev_fliplock_off".to_string()),
            }),
            video_modes: vec![VideoModeConfig {
                id: "vm_coral".to_string(),
                title: "Coral Defender".to_string(),
                start_events: vec!["ev_start_video".to_string()],
                duration_s: 10.0,
                lanes_or_width: 5,
                points_per_hit: 50_000,
                completion_bonus: 250_000,
                pause_physical_coils: true,
                end_event: "ev_video_done".to_string(),
            }],
            wizard_requirements: vec![WizardRequirementDef {
                id: "wiz_reef".to_string(),
                name: "Grand Reef".to_string(),
                required_events_or_flags: vec!["alpha_complete".to_string()],
                min_completions: wiz_comp,
                unlock_event: "ev_wizard_ready".to_string(),
                mode_id: Some("mode_wizard".to_string()),
            }],
            workshop_drills: Vec::new(),
            scenarios: vec![ScenarioDef {
                id: "sc_combo_alpha".to_string(),
                name: "Combo starts Alpha and scores ramp".to_string(),
                tournament: false,
                num_players: 1,
                steps: vec![
                    ScenarioStep {
                        dt_ms: 100,
                        action: ScenarioAction::Switch {
                            switch_id: "sw_standup_1".to_string(),
                            closed: true,
                        },
                    },
                    ScenarioStep {
                        dt_ms: 200,
                        action: ScenarioAction::Switch {
                            switch_id: "sw_ramp_entry".to_string(),
                            closed: true,
                        },
                    },
                ],
                expectations: ScenarioExpectations {
                    min_score: Some(205_000),
                    exact_score: Some(205_000),
                    active_modes: vec!["mode_alpha".to_string(), "mode_base".to_string()],
                    inactive_modes: vec!["mode_wizard".to_string()],
                    flags_set: Vec::new(),
                    counters: sc_counters,
                    balls_in_play: Some(1),
                    current_ball: Some(1),
                    current_player: Some(1),
                },
            }],
        },
        calibration: None,
        assets: None,
    }
}

#[test]
fn mode_priority_stacking_and_event_blocking() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let _ = engine.drain_pending_commands();

    let mut t = 10_000;
    // Only mode_base active: spinner gives 1,000; standup gives 5,000.
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    assert_eq!(engine.current_player_score(), 1_000);

    t += 100_000;
    engine.process_switch_events(&[sw_event(t, "sw_standup_1", true)], t);
    assert_eq!(engine.current_player_score(), 6_000);

    // Complete combo into ramp -> starts mode_alpha (priority 100) above mode_base (priority 10).
    // mode_alpha scores 100_000 * 2.0 (mult_playfield) = 200_000.
    t += 100_000;
    engine.process_switch_events(&[sw_event(t, "sw_ramp_entry", true)], t);
    assert_eq!(
        engine.active_modes(),
        vec!["mode_alpha".to_string(), "mode_base".to_string()]
    );
    assert_eq!(engine.current_player_score(), 206_000);

    // Spinner is listed in mode_alpha.block_events -> mode_base must NOT score!
    t += 100_000;
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    assert_eq!(engine.current_player_score(), 206_000);

    // Standup is consumed by mode_alpha (`consume_event: true`) -> awards 50_000 (not 50_000 + 5_000).
    t += 100_000;
    engine.process_switch_events(&[sw_event(t, "sw_standup_1", true)], t);
    assert_eq!(engine.current_player_score(), 256_000);

    // Stop mode_alpha -> spinner reaches mode_base again.
    t += 100_000;
    engine.stop_mode("mode_alpha", t);
    assert_eq!(engine.active_modes(), vec!["mode_base".to_string()]);
    t += 100_000;
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    assert_eq!(engine.current_player_score(), 257_000);
}

#[test]
fn multiplayer_persistence_extra_balls_tilt_bonus_and_presets() {
    let table = build_reef_test_table();

    // Verify Tournament preset disables extra balls and match, reduces ball save & tilt warnings.
    let tourney = RulesEngine::new(&table, 2, true);
    assert!(tourney.is_tournament());
    assert!(!tourney.effective_settings().extra_balls_enabled);
    assert!(!tourney.effective_settings().match_feature_enabled);
    assert_eq!(tourney.effective_settings().tilt_warnings, 1);
    assert!((tourney.effective_settings().ball_save_s - 3.0).abs() < 1e-6);

    // Verify operator override supports 5 balls.
    let mut engine = RulesEngine::new(&table, 2, false);
    engine.apply_operator_settings(OperatorSettingsOverride {
        balls_per_game: Some(5),
        ..Default::default()
    });
    engine.start_game(2, false);
    assert_eq!(engine.lcd_snapshot().balls_per_game, 5);

    // Run standard 2-player 3-ball game.
    let mut engine = RulesEngine::new(&table, 2, false);
    engine.start_game(2, false);
    let _ = engine.drain_pending_commands();
    let mut t = 0u64;

    // Expire Ball 1 save (5s).
    step_rules(&mut engine, &mut t, 5.5);

    // Player 1 activates mode_alpha (`persist_per_player: true`) and transitions sm_phase -> engaged,
    // sets persistent counter `reef_progress` = 3.0, and earns 1 Extra Ball.
    engine.process_switch_events(&[sw_event(t, "sw_standup_1", true)], t);
    t += 50_000;
    engine.process_switch_events(&[sw_event(t, "sw_ramp_entry", true)], t);
    assert_eq!(engine.counter_value("reef_progress"), Some(3.0));
    assert_eq!(engine.counter_value("boss_shield"), Some(80.0));

    t += 10_000;
    engine.trigger_event("ev_grant_eb", t);
    assert_eq!(engine.current_player_extra_balls(), 1);

    // Player 1 drains Ball 1 -> bonus awarded + Extra Ball keeps Player 1 on Ball 1!
    let score_before_drain = engine.current_player_score();
    t += 10_000;
    engine.notify_ball_drained(t);
    assert_eq!(engine.lcd_snapshot().current_player, 1);
    assert_eq!(engine.lcd_snapshot().current_ball, 1);
    assert_eq!(engine.current_player_extra_balls(), 0);
    assert!(engine.current_player_score() > score_before_drain);
    assert!(engine.active_modes().contains(&"mode_alpha".to_string()));
    assert_eq!(engine.counter_value("reef_progress"), Some(3.0));
    // Non-persistent counter `boss_shield` reset to initial 100.0 while persistent `reef_progress` stayed 3.0.
    assert_eq!(engine.counter_value("boss_shield"), Some(100.0));

    // Expire ball save, drain Player 1 again -> alternates to Player 2, Ball 1!
    step_rules(&mut engine, &mut t, 5.5);
    engine.notify_ball_drained(t);
    assert_eq!(engine.lcd_snapshot().current_player, 2);
    assert_eq!(engine.lcd_snapshot().current_ball, 1);
    assert_eq!(engine.current_player_score(), 0);
    // Player 1's persistent mode_alpha and reef_progress must NOT leak to Player 2!
    assert!(!engine.active_modes().contains(&"mode_alpha".to_string()));
    assert_eq!(engine.counter_value("reef_progress"), None);

    // Player 2 scores 1,000, then triggers 3 tilt warnings -> TILT!
    step_rules(&mut engine, &mut t, 5.5);
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    assert_eq!(engine.current_player_score(), 1_000);

    engine.notify_tilt_warning(t);
    assert!(!engine.is_tilted());
    engine.notify_tilt_warning(t + 10_000);
    assert!(!engine.is_tilted());
    let cmds = engine.notify_tilt_warning(t + 20_000);
    assert!(engine.is_tilted());
    assert!(cmds.contains(&HardwareCommand::FlippersEnable { enabled: false }));

    // Switches ignored while tilted.
    t += 50_000;
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    assert_eq!(engine.current_player_score(), 1_000);

    // Drain Player 2 while tilted -> bonus forfeited, advances to Player 1 Ball 2!
    t += 10_000;
    engine.notify_ball_drained(t);
    assert_eq!(engine.lcd_snapshot().current_player, 1);
    assert_eq!(engine.lcd_snapshot().current_ball, 2);
    assert_eq!(engine.player_scores()[1], 1_000); // Zero bonus added on tilt!

    // Player 1's persistent mode_alpha and reef_progress == 3.0 restored on Ball 2!
    assert!(engine.active_modes().contains(&"mode_alpha".to_string()));
    assert_eq!(engine.counter_value("reef_progress"), Some(3.0));

    // Finish remaining balls (P1 B2, P2 B2, P1 B3, P2 B3).
    for _ in 0..4 {
        step_rules(&mut engine, &mut t, 5.5);
        engine.notify_ball_drained(t);
    }
    assert_eq!(engine.game_phase(), GamePhase::GameOver);
    assert!(engine.match_result().is_some());
}

#[test]
fn ball_save_and_extend_ball_save() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let _ = engine.drain_pending_commands();
    let mut t = 0u64;

    // Trigger playfield activity so ball-save timer counts down.
    engine.process_switch_events(&[sw_event(t, "sw_spinner", true)], t);
    // Extend ball save by +4s (from ~5s to ~9s).
    engine.trigger_event("ev_extend_save", t);
    step_rules(&mut engine, &mut t, 6.0);
    assert!(engine.lcd_snapshot().ball_save_remaining_s > 2.5);

    // Drain at 6.0s -> SAVED! Still Ball 1!
    let cmds = engine.notify_ball_drained(t);
    assert_eq!(engine.lcd_snapshot().current_ball, 1);
    assert!(cmds
        .iter()
        .any(|c| matches!(c, HardwareCommand::LaunchBall { .. })));

    // Drain again immediately now that single-use ball save cleared -> advances to Ball 2.
    t += 10_000;
    engine.notify_ball_drained(t);
    assert_eq!(engine.lcd_snapshot().current_ball, 2);
}

#[test]
fn multiplier_exclusions_and_temporary_expiration() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let mut t = 0u64;

    // Start state: mult_playfield = 2.0, mult_hurry = 1.0.
    assert!((engine.multiplier_value("mult_playfield").unwrap() - 2.0).abs() < 1e-6);
    assert!((engine.multiplier_value("mult_hurry").unwrap() - 1.0).abs() < 1e-6);

    // Apply temporary +2.0 boost to mult_hurry for 3.0s -> 3.0x.
    engine.start_mode("mode_alpha", t);
    // Use direct multiplier adjustment via RuleAction inside an ad-hoc check, or test effective_multiplier_for_tags:
    let mult_normal = engine.effective_multiplier_for_tags(
        &["mult_playfield".to_string(), "mult_hurry".to_string()],
        &["ramp".to_string()],
        Some("mode_alpha"),
    );
    assert!((mult_normal - 2.0).abs() < 1e-6);

    // Tag "bonus" excludes `mult_playfield`!
    let mult_bonus = engine.effective_multiplier_for_tags(
        &["mult_playfield".to_string(), "mult_hurry".to_string()],
        &["bonus".to_string()],
        Some("mode_alpha"),
    );
    assert!((mult_bonus - 1.0).abs() < 1e-6);

    // When `mode_wizard` is active, `mult_playfield` is excluded (`excluded_modes: ["mode_wizard"]`)!
    engine.start_mode("mode_wizard", t);
    let score_before = engine.current_player_score();
    engine.trigger_event("ev_wizard_shot", t);
    // 100_000 * 1.0 (NOT 2.0) = 100_000!
    assert_eq!(engine.current_player_score() - score_before, 100_000);

    // Test temporary multiplier boost expiration + mode_fail reset.
    let mut table_temp = table.clone();
    table_temp.rules.modes[0].rules.push(RuleBindingDef {
        on_event: "ev_boost_temp".to_string(),
        condition: None,
        actions: vec![RuleAction::AdjustMultiplier {
            multiplier_id: "mult_hurry".to_string(),
            delta: 3.0,
            temporary_s: Some(2.0),
        }],
        consume_event: false,
    });
    let mut eng2 = RulesEngine::new(&table_temp, 1, false);
    eng2.start_game(1, false);
    t = 0;
    eng2.trigger_event("ev_boost_temp", t);
    assert!((eng2.multiplier_value("mult_hurry").unwrap() - 4.0).abs() < 1e-6);
    step_rules(&mut eng2, &mut t, 2.2);
    assert!((eng2.multiplier_value("mult_hurry").unwrap() - 1.0).abs() < 1e-6);
}

#[test]
fn regenerating_boss_counter_and_multiball_trigger() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let _ = engine.drain_pending_commands();
    let mut t = 0u64;

    engine.start_mode("mode_alpha", t);
    assert!((engine.counter_value("boss_shield").unwrap() - 100.0).abs() < 1e-6);

    // Hit boss for -60 -> 40.0.
    engine.trigger_event("ev_boss_hit_heavy", t);
    assert!((engine.counter_value("boss_shield").unwrap() - 40.0).abs() < 1e-6);

    // Wait 2.5s -> regen_per_sec = 10.0 adds +25.0 -> 65.0!
    step_rules(&mut engine, &mut t, 2.5);
    let val = engine.counter_value("boss_shield").unwrap();
    assert!((val - 65.0).abs() < 1e-3, "expected ~65.0, got {val}");

    // Two heavy hits (-60, -60) drop counter to 0 -> emits `ev_boss_defeated` -> starts 3-ball multiball!
    engine.trigger_event("ev_boss_hit_heavy", t);
    let cmds = engine.trigger_event("ev_boss_hit_heavy", t + 10_000);
    assert!((engine.counter_value("boss_shield").unwrap() - 0.0).abs() < 1e-6);
    assert!(engine.is_flag_set("alpha_complete"));
    assert_eq!(engine.balls_in_play(), 3);
    assert!(cmds
        .iter()
        .any(|c| matches!(c, HardwareCommand::KickTrough { count: 2, .. })));
}

#[test]
fn timed_flip_lock_engage_auto_release_and_cooldown() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let _ = engine.drain_pending_commands();
    let mut t = 0u64;

    // Press ActionButton -> engages flip-lock hold for 20s.
    let cmds = engine.process_input_event(InputEvent::ActionButton(true), t);
    assert!(engine.flip_lock_active());
    assert!(cmds.iter().any(|c| matches!(
        c,
        HardwareCommand::CoilHold { coil_id, .. } if coil_id == "coil_flip_mini"
    )));
    assert!(engine
        .journal()
        .emitted_event_names()
        .contains(&"ev_fliplock_on".to_string()));

    // Releasing ActionButton must NOT cancel the 20s timed lock.
    let cmds_up = engine.process_input_event(InputEvent::ActionButton(false), t + 20_000);
    assert!(engine.flip_lock_active());
    assert!(cmds_up.is_empty());

    // After 10s, still locked with ~10s remaining.
    step_rules(&mut engine, &mut t, 10.0);
    assert!(engine.flip_lock_active());
    assert!((engine.flip_lock_remaining_s() - 10.0).abs() < 0.1);

    // After another 10.1s -> auto-releases with CoilRelease + `ev_fliplock_off`!
    let rel_cmds = step_rules(&mut engine, &mut t, 10.1);
    assert!(!engine.flip_lock_active());
    assert!(rel_cmds.iter().any(|c| matches!(
        c,
        HardwareCommand::CoilRelease { coil_id } if coil_id == "coil_flip_mini"
    )));
    assert!(engine
        .journal()
        .emitted_event_names()
        .contains(&"ev_fliplock_off".to_string()));

    // During 2.0s cooldown, pressing ActionButton does not re-engage.
    engine.process_input_event(InputEvent::ActionButton(true), t);
    assert!(!engine.flip_lock_active());

    // After cooldown expires, re-engages cleanly.
    step_rules(&mut engine, &mut t, 2.2);
    engine.process_input_event(InputEvent::ActionButton(true), t);
    assert!(engine.flip_lock_active());
}

#[test]
fn event_journal_headless_replay_determinism() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 2, false);
    engine.start_game(2, false);
    let mut t = 0u64;

    step_rules(&mut engine, &mut t, 0.25);
    engine.process_switch_events(&[sw_event(t, "sw_standup_1", true)], t);
    step_rules(&mut engine, &mut t, 0.20);
    engine.process_switch_events(&[sw_event(t, "sw_ramp_entry", true)], t);
    step_rules(&mut engine, &mut t, 0.30);
    engine.process_switch_events(&[sw_event(t, "sw_orbit_a", true)], t);
    step_rules(&mut engine, &mut t, 0.20);
    engine.process_switch_events(&[sw_event(t, "sw_orbit_b", true)], t);
    engine.process_input_event(InputEvent::ActionButton(true), t);
    step_rules(&mut engine, &mut t, 6.0);
    engine.notify_ball_drained(t);

    let orig_hash = engine.rules_state_hash();
    let orig_scores = engine.player_scores();
    let orig_modes = engine.active_modes();

    // Roundtrip journal JSON and replay strictly headless without physics.
    let journal_json = engine.journal().to_json_string().unwrap();
    let decoded_journal = EventJournal::from_json_str(&journal_json).unwrap();
    let verify = RulesEngine::replay_journal(&table, &decoded_journal).unwrap();

    assert!(
        verify.exact_match,
        "replay mismatches: events={:?} scores={:?}",
        verify.event_mismatches, verify.score_mismatches
    );
    assert_eq!(verify.replayed_state_hash, orig_hash);
    assert_eq!(verify.final_scores, orig_scores);
    assert_eq!(verify.active_modes, orig_modes);
}

#[test]
fn video_mode_playable_controls_and_completion() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let _ = engine.drain_pending_commands();
    let mut t = 0u64;

    let cmds = engine.trigger_event("ev_start_video", t);
    assert_eq!(engine.game_phase(), GamePhase::VideoMode);
    assert!(cmds.contains(&HardwareCommand::FlippersEnable { enabled: false }));

    let snap = engine.lcd_snapshot().video_mode.expect("video mode active");
    assert_eq!(snap.title, "Coral Defender");
    assert!((0.0..=1.0).contains(&snap.player_x));
    assert!(!snap.targets.is_empty());

    // Aim at the first active target's normalized lane and fire.
    let target_x = snap.targets[0].lane_or_x;
    for _ in 0..5 {
        let cur_x = engine.lcd_snapshot().video_mode.unwrap().player_x;
        if (cur_x - target_x).abs() < 0.05 {
            break;
        }
        if cur_x < target_x {
            engine.process_input_event(InputEvent::RightFlipper(true), t);
            engine.process_input_event(InputEvent::RightFlipper(false), t + 1000);
        } else {
            engine.process_input_event(InputEvent::LeftFlipper(true), t);
            engine.process_input_event(InputEvent::LeftFlipper(false), t + 1000);
        }
        t += 2000;
    }
    engine.process_input_event(InputEvent::ActionButton(true), t);
    assert!(engine.current_player_score() >= 50_000);
    assert!(engine.lcd_snapshot().video_mode.unwrap().score >= 50_000);

    // Advance past 10s duration -> finishes video mode and re-enables coils.
    let end_cmds = step_rules(&mut engine, &mut t, 10.2);
    assert_eq!(engine.game_phase(), GamePhase::InProgress);
    assert!(engine.lcd_snapshot().video_mode.is_none());
    assert!(end_cmds.contains(&HardwareCommand::FlippersEnable { enabled: true }));
    assert!(engine
        .journal()
        .emitted_event_names()
        .contains(&"ev_video_done".to_string()));
}

#[test]
fn scenario_runner_and_script_and_wizard_unlock() {
    let table = build_reef_test_table();
    let reports = run_all_scenarios(&table);
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].passed,
        "scenario failed: {:?}",
        reports[0].failures
    );
    assert_eq!(reports[0].final_score, 205_000);

    // Negative expectation test produces diagnostic failure.
    let mut bad_sc = table.rules.scenarios[0].clone();
    bad_sc.expectations.exact_score = Some(999_999);
    let bad_report = run_scenario(&table, &bad_sc);
    assert!(!bad_report.passed);
    assert!(!bad_report.failures.is_empty());

    // Verify embedded script & wizard unlock when flag + mode completion both hold.
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let mut t = 0u64;
    engine.start_mode("mode_alpha", t);
    t += 10_000;
    engine.trigger_event("ev_script_ping", t);
    assert!(engine.is_flag_set("script_ok"));
    assert_eq!(engine.current_player_score(), 2_500);

    t += 10_000;
    engine.trigger_event("ev_boss_hit_heavy", t);
    t += 10_000;
    engine.trigger_event("ev_boss_hit_heavy", t);
    assert!(engine.is_flag_set("alpha_complete"));

    // Completing mode_alpha satisfies `min_completions: { mode_alpha: 1 }` -> unlocks `mode_wizard`!
    t += 10_000;
    engine.stop_mode("mode_alpha", t);
    assert!(engine.active_modes().contains(&"mode_wizard".to_string()));
}

#[test]
fn light_show_sequencer_priority_and_looping() {
    let table = build_reef_test_table();
    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let mut t = 0u64;

    // Starting mode_alpha starts looping `show_loop` (`priority: 20`).
    engine.start_mode("mode_alpha", t);
    step_rules(&mut engine, &mut t, 0.1);
    let lamp = engine
        .lamp_snapshots()
        .into_iter()
        .find(|l| l.id == "lamp_center")
        .unwrap();
    assert!((lamp.color[2] - 1.0).abs() < 1e-4);

    // Step past 0.5s -> second step of `show_loop`.
    step_rules(&mut engine, &mut t, 0.5);
    let lamp2 = engine
        .lamp_snapshots()
        .into_iter()
        .find(|l| l.id == "lamp_center")
        .unwrap();
    assert!((lamp2.color[1] - 0.8).abs() < 1e-4);

    // Triggering `ev_boss_defeated` starts high-priority `show_flash` (`priority: 100`, yellow `[1,1,0]`).
    engine.trigger_event("ev_boss_defeated", t);
    step_rules(&mut engine, &mut t, 0.05);
    let flash_lamp = engine
        .lamp_snapshots()
        .into_iter()
        .find(|l| l.id == "lamp_center")
        .unwrap();
    assert!((flash_lamp.color[0] - 1.0).abs() < 1e-4);
    assert!((flash_lamp.color[2] - 0.0).abs() < 1e-4);

    // After 0.5s flash completes, `show_loop` cleanly resumes control!
    step_rules(&mut engine, &mut t, 0.6);
    let resumed_lamp = engine
        .lamp_snapshots()
        .into_iter()
        .find(|l| l.id == "lamp_center")
        .unwrap();
    assert!(resumed_lamp.color[2] > 0.5);
}

#[test]
fn draining_counter_and_rule_condition_combinators() {
    let mut table = build_reef_test_table();
    table.rules.modes.push(ModeDef {
        id: "mode_gauge".to_string(),
        name: "Draining Gauge".to_string(),
        priority: 80,
        start_events: vec!["ev_start_gauge".to_string()],
        stop_events: vec!["ev_gauge_empty".to_string()],
        block_events: Vec::new(),
        persist_per_player: false,
        timers: Vec::new(),
        counters: vec![CounterDef {
            id: "fuel_gauge".to_string(),
            initial: 50.0,
            min: 0.0,
            max: 100.0,
            drain_per_sec: Some(20.0),
            regen_per_sec: None,
            persist_per_player: false,
            on_zero_event: Some("ev_gauge_empty".to_string()),
            on_max_event: Some("ev_gauge_full".to_string()),
        }],
        state_machines: Vec::new(),
        rules: vec![
            RuleBindingDef {
                on_event: "ev_refuel".to_string(),
                condition: Some(RuleCondition::All {
                    conditions: vec![
                        RuleCondition::CounterAtLeast {
                            counter_id: "fuel_gauge".to_string(),
                            value: 10.0,
                        },
                        RuleCondition::Any {
                            conditions: vec![
                                RuleCondition::FlagUnset {
                                    flag: "blocked".to_string(),
                                },
                                RuleCondition::BallsInPlayAtLeast { count: 2 },
                            ],
                        },
                    ],
                }),
                actions: vec![RuleAction::AddCounter {
                    counter_id: "fuel_gauge".to_string(),
                    delta: 80.0,
                }],
                consume_event: false,
            },
            RuleBindingDef {
                on_event: "ev_gauge_full".to_string(),
                condition: Some(RuleCondition::CounterAtMost {
                    counter_id: "fuel_gauge".to_string(),
                    value: 100.0,
                }),
                actions: vec![RuleAction::SetFlag {
                    flag: "gauge_maxed".to_string(),
                    value: true,
                }],
                consume_event: false,
            },
        ],
        scoring: Vec::new(),
        light_shows: Vec::new(),
        script: None,
    });

    let mut engine = RulesEngine::new(&table, 1, false);
    engine.start_game(1, false);
    let mut t = 0u64;

    engine.trigger_event("ev_start_gauge", t);
    assert!(engine.active_modes().contains(&"mode_gauge".to_string()));
    assert!((engine.counter_value("fuel_gauge").unwrap() - 50.0).abs() < 1e-6);

    // Drain for 1.0s -> 50 - 20 = 30.
    step_rules(&mut engine, &mut t, 1.0);
    let after_1s = engine.counter_value("fuel_gauge").unwrap();
    assert!((after_1s - 30.0).abs() < 1e-2, "expected ~30, got {after_1s}");

    // Refuel +80 -> capped at 100.0, triggers `ev_gauge_full`, sets flag `gauge_maxed`.
    engine.trigger_event("ev_refuel", t);
    assert!((engine.counter_value("fuel_gauge").unwrap() - 100.0).abs() < 1e-6);
    assert!(engine.is_flag_set("gauge_maxed"));

    // Drain 5.1s -> reaches 0.0, fires `ev_gauge_empty`, stops `mode_gauge`!
    step_rules(&mut engine, &mut t, 5.1);
    assert!(!engine.active_modes().contains(&"mode_gauge".to_string()));
    assert!(engine
        .journal()
        .emitted_event_names()
        .contains(&"ev_gauge_empty".to_string()));
}

