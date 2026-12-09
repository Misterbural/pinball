use pinball_core::{PhysicsWorld, ReplayPlayer, ReplayRecorder};
use pinball_schema::{
    CaptiveBallMode, CoilDef, ColliderDef, ColliderRole, ColliderShape, Dimensions,
    FlipperButtonBinding, FlipperSide, GeneralRulesSettings, HardwareCommand, InputEvent,
    MachineTuning, MaterialDef, MechanismDef, MotorDef, Quat, RulesDef, SurfaceKind, SwitchDef,
    TableMeta, TablePackage, Vec3, WiringDef, BALL_RADIUS_M, CURRENT_SCHEMA_VERSION,
    STANDARD_LENGTH_M, STANDARD_WIDTH_M,
};
use std::time::Instant;

fn base_materials() -> Vec<MaterialDef> {
    vec![
        MaterialDef {
            id: "mat_wood".into(),
            e0: 0.45,
            k: 0.05,
            mu: 0.14,
            dispersion: 0.0,
            rolling_resistance: Some(0.003),
            surface_kind: SurfaceKind::Wood,
        },
        MaterialDef {
            id: "mat_rubber".into(),
            e0: 0.78,
            k: 0.14,
            mu: 0.65,
            dispersion: 0.0,
            rolling_resistance: Some(0.0),
            surface_kind: SurfaceKind::Rubber,
        },
        MaterialDef {
            id: "mat_metal".into(),
            e0: 0.85,
            k: 0.03,
            mu: 0.12,
            dispersion: 0.0,
            rolling_resistance: Some(0.0),
            surface_kind: SurfaceKind::Metal,
        },
        MaterialDef {
            id: "mat_wire".into(),
            e0: 0.80,
            k: 0.04,
            mu: 0.10,
            dispersion: 0.0,
            rolling_resistance: Some(0.002),
            surface_kind: SurfaceKind::Wireform,
        },
        MaterialDef {
            id: "mat_glass".into(),
            e0: 0.60,
            k: 0.05,
            mu: 0.08,
            dispersion: 0.0,
            rolling_resistance: Some(0.0),
            surface_kind: SurfaceKind::Glass,
        },
    ]
}

fn empty_table_with(
    materials: Vec<MaterialDef>,
    colliders: Vec<ColliderDef>,
    mechanisms: Vec<MechanismDef>,
    wiring: WiringDef,
) -> TablePackage {
    TablePackage {
        schema_version: CURRENT_SCHEMA_VERSION,
        meta: TableMeta {
            id: "validation_bench".into(),
            name: "Physics Validation Bench".into(),
            version: "1.0.0".into(),
            description: String::new(),
            is_showcase: true,
            author: String::new(),
            reference_code_version: String::new(),
            legal_notice: String::new(),
        },
        dimensions: Dimensions {
            width: STANDARD_WIDTH_M,
            length: STANDARD_LENGTH_M,
            slope_deg: 6.5,
            glass_height: 0.165,
            playfield_z: 0.0,
            height_map: None,
        },
        materials,
        colliders,
        mechanisms,
        wiring,
        rules: RulesDef {
            general: GeneralRulesSettings::default(),
            ..RulesDef::default()
        },
        calibration: None,
        assets: None,
    }
}

fn standard_left_flipper(pivot: Vec3) -> (MechanismDef, Vec<SwitchDef>, Vec<CoilDef>) {
    let mech = MechanismDef::Flipper {
        id: "flipper_left".into(),
        side: FlipperSide::Left,
        pivot,
        length: 0.076,
        base_radius: 0.011,
        tip_radius: 0.006,
        height: 0.025,
        rest_angle_rad: -0.49,
        active_angle_rad: 0.56,
        inertia: 1.2e-4,
        max_torque: 2.2,
        torque_curve: vec![[0.0, 0.75], [0.5, 1.0], [1.0, 1.2]],
        return_spring_k: 0.9,
        damping: 0.02,
        stop_restitution: 0.15,
        stop_stiffness: 80.0,
        eos_angle_fraction: 0.90,
        material_id: "mat_rubber".into(),
        coil_id: "coil_flip_l".into(),
        eos_switch_id: Some("sw_flip_l_eos".into()),
        button_input: FlipperButtonBinding::Left,
        hold_lock_max_s: Some(20.0),
        color_hint: None,
    };
    let switches = vec![SwitchDef {
        id: "sw_flip_l_eos".into(),
        number: 1,
        name: "Left Flipper EOS".into(),
        debounce_ms: 0.5,
        latency_ms: 0.0,
        normally_closed: false,
    }];
    let coils = vec![CoilDef {
        id: "coil_flip_l".into(),
        number: 1,
        name: "Left Flipper".into(),
        pulse_ms: 35.0,
        hold_pwm: 0.18,
        max_force: 45.0,
        min_off_ms: 2.0,
    }];
    (mech, switches, coils)
}

#[test]
fn test_1_five_sevenths_rolling_transition() {
    let mut mats = base_materials();
    mats[0].mu = 0.14;
    mats[0].rolling_resistance = Some(0.0);
    let table = empty_table_with(mats, Vec::new(), Vec::new(), WiringDef::default());
    let tuning = MachineTuning {
        slope_deg: 0.0,
        wax_level: 0.5,
        ..MachineTuning::default()
    };
    let mut world = PhysicsWorld::new(table, 42, tuning);

    let v0 = 2.0;
    world.place_ball(
        None,
        Vec3::new(0.25, 0.20, BALL_RADIUS_M),
        Vec3::new(0.0, v0, 0.0),
        Vec3::ZERO,
    );

    let mut roll_speed = None;
    let mut roll_omega_x = 0.0;
    for _tick in 0..10_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if b.slip_speed < 1e-4 && world.tick() > 50 {
            roll_speed = Some(b.vel.y);
            roll_omega_x = b.omega.x;
            break;
        }
    }

    let v_roll = roll_speed.expect("ball must transition to pure rolling");
    let expected = (5.0 / 7.0) * v0;
    let ratio_err = (v_roll / v0 - 5.0 / 7.0).abs();
    assert!(
        ratio_err < 0.005,
        "expected v_roll/v0 ~= 5/7 ({expected:.5}), got {v_roll:.5} (err {ratio_err:.6})"
    );
    assert!(
        (roll_omega_x * BALL_RADIUS_M + v_roll).abs() < 1e-3,
        "rolling angular velocity mismatch: wx*r={}, v={}",
        roll_omega_x * BALL_RADIUS_M,
        v_roll
    );
}

#[test]
fn test_2_velocity_dependent_restitution() {
    let mut mats = base_materials();
    // Use zero friction wall with e0 = 0.78, k = 0.14, zero dispersion
    mats[1] = MaterialDef {
        id: "mat_rubber".into(),
        e0: 0.78,
        k: 0.14,
        mu: 0.0,
        dispersion: 0.0,
        rolling_resistance: Some(0.0),
        surface_kind: SurfaceKind::Rubber,
    };
    mats[0].mu = 0.0;
    mats[0].rolling_resistance = Some(0.0);

    let wall = ColliderDef {
        id: "wall_test".into(),
        material_id: "mat_rubber".into(),
        role: ColliderRole::Wall,
        color_hint: None,
        shape: ColliderShape::Box {
            center: Vec3::new(0.25, 0.60, 0.02),
            half_extents: Vec3::new(0.20, 0.01, 0.04),
            rotation: Quat::IDENTITY,
        },
        is_sensor: false,
        switch_id: None,
        visible: true,
        layer_mask: 0xFFFF_FFFF,
    };

    let table = empty_table_with(mats, vec![wall], Vec::new(), WiringDef::default());
    let tuning = MachineTuning {
        slope_deg: 0.0,
        ..MachineTuning::default()
    };

    for v_in in [1.0, 2.5, 5.0, 9.0, 14.0] {
        let mut world = PhysicsWorld::new(table.clone(), 1, tuning);
        world.place_ball(
            None,
            Vec3::new(0.25, 0.55, BALL_RADIUS_M),
            Vec3::new(0.0, v_in, 0.0),
            Vec3::ZERO,
        );
        let mut v_before = v_in;
        let mut v_out = None;
        for _ in 0..1000 {
            let prev_vy = world.balls()[0].vel.y;
            world.step_tick();
            let cur_vy = world.balls()[0].vel.y;
            if prev_vy > 0.0 && cur_vy < 0.0 {
                v_before = prev_vy;
                v_out = Some(-cur_vy);
                break;
            }
        }
        let rebound = v_out.expect("ball must bounce off wall");
        let e_meas = rebound / v_before;
        let e_expected = 0.78 / (1.0 + 0.14 * v_before);
        assert!(
            (e_meas - e_expected).abs() < 0.005,
            "at v_in={v_in}: measured e={e_meas:.5} vs expected {e_expected:.5}"
        );
    }

    // Low-velocity rest threshold (< 0.03 m/s -> e = 0)
    let mut world = PhysicsWorld::new(table, 1, tuning);
    world.place_ball(
        None,
        Vec3::new(0.25, 0.5764, BALL_RADIUS_M),
        Vec3::new(0.0, 0.02, 0.0),
        Vec3::ZERO,
    );
    for _ in 0..50 {
        world.step_tick();
    }
    assert!(
        world.balls()[0].vel.y >= -1e-4,
        "impact < 0.03 m/s must have e=0 (got vy={})",
        world.balls()[0].vel.y
    );
}

#[test]
fn test_3_swept_ccd_zero_tunneling_at_18_mps() {
    // Part A: 1 mm thin wall at y = 0.60, ball shot at 18 m/s
    let mats = base_materials();
    let thin_wall = ColliderDef {
        id: "thin_wall".into(),
        material_id: "mat_metal".into(),
        role: ColliderRole::Wall,
        color_hint: None,
        shape: ColliderShape::Box {
            center: Vec3::new(0.25, 0.60, 0.02),
            half_extents: Vec3::new(0.20, 0.0005, 0.04),
            rotation: Quat::IDENTITY,
        },
        is_sensor: false,
        switch_id: None,
        visible: true,
        layer_mask: 0xFFFF_FFFF,
    };
    let table_a = empty_table_with(mats.clone(), vec![thin_wall], Vec::new(), WiringDef::default());
    let mut world_a = PhysicsWorld::new(table_a, 7, MachineTuning::default());
    world_a.place_ball(
        None,
        Vec3::new(0.25, 0.45, BALL_RADIUS_M),
        Vec3::new(0.0, 18.0, 0.0),
        Vec3::ZERO,
    );
    for _ in 0..500 {
        world_a.step_tick();
        assert!(
            world_a.balls()[0].pos.y < 0.60,
            "ball tunneled past thin wall! y={}",
            world_a.balls()[0].pos.y
        );
    }
    assert!(world_a.balls()[0].vel.y < -1.0);

    // Part B: 18 m/s ball fired straight into an actively swinging flipper
    let (fl_mech, switches, coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    let table_b = empty_table_with(
        mats,
        Vec::new(),
        vec![fl_mech],
        WiringDef {
            switches,
            coils,
            ..WiringDef::default()
        },
    );
    let mut world_b = PhysicsWorld::new(table_b, 9, MachineTuning::default());
    world_b.place_ball(
        None,
        Vec3::new(0.195, 0.45, BALL_RADIUS_M),
        Vec3::new(0.0, -18.0, 0.0),
        Vec3::ZERO,
    );
    world_b.push_input(InputEvent::LeftFlipper(true));
    let mut bounced_up = false;
    for _ in 0..400 {
        world_b.step_tick();
        assert!(
            world_b.balls()[0].pos.y > 0.11,
            "ball tunneled through swinging flipper! y={}",
            world_b.balls()[0].pos.y
        );
        if world_b.balls()[0].vel.y > 1.0 {
            bounced_up = true;
        }
    }
    assert!(bounced_up, "ball should bounce cleanly off swinging flipper");
}

#[test]
fn test_4_flipper_rise_time_eos_and_heavy_ball_deflection() {
    let mats = base_materials();
    let (fl_mech, switches, coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    let table = empty_table_with(
        mats,
        Vec::new(),
        vec![fl_mech],
        WiringDef {
            switches,
            coils,
            ..WiringDef::default()
        },
    );

    let mut world = PhysicsWorld::new(table, 11, MachineTuning::default());
    world.push_input(InputEvent::LeftFlipper(true));

    let mut eos_ms = None;
    for tick in 1..=1000 {
        world.step_tick();
        if eos_ms.is_none() && world.flippers()[0].eos_tripped {
            eos_ms = Some(tick as f64 * 0.1);
        }
    }
    let rise_ms = eos_ms.expect("flipper must reach EOS");
    assert!(
        (20.0..=45.0).contains(&rise_ms),
        "flipper rise time {rise_ms:.2} ms outside 20..45 ms target"
    );

    // After 100 ms, initial 35 ms coil pulse has finished and coil is in PWM hold
    let coil = world.hardware().coil(0).unwrap();
    assert!(!coil.is_pulsing());
    assert!(coil.is_energized());
    assert!(world.flippers()[0].angle_rad > 0.54);

    // Fire heavy fast ball (10 m/s) onto outer blade of held flipper
    let held_angle = world.flippers()[0].angle_rad;
    world.place_ball(
        None,
        Vec3::new(0.195, 0.220, BALL_RADIUS_M),
        Vec3::new(0.0, -10.0, 0.0),
        Vec3::ZERO,
    );
    let mut min_angle = held_angle;
    for _ in 0..1000 {
        world.step_tick();
        min_angle = min_angle.min(world.flippers()[0].angle_rad);
    }
    let deflection = held_angle - min_angle;
    assert!(
        deflection > 0.01,
        "held flipper must flex slightly on heavy 10 m/s impact (flex={deflection:.5} rad)"
    );
    assert!(
        (world.flippers()[0].angle_rad - held_angle).abs() < 0.015,
        "held flipper must recover cleanly to EOS hold angle"
    );
}

#[test]
fn test_5_stable_one_and_two_ball_cradle() {
    let mats = base_materials();
    let (fl_mech, switches, coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    let inlane_guide = ColliderDef {
        id: "inlane_guide_l".into(),
        material_id: "mat_metal".into(),
        role: ColliderRole::Guide,
        color_hint: None,
        shape: ColliderShape::Capsule {
            a: Vec3::new(0.115, 0.300, BALL_RADIUS_M),
            b: Vec3::new(0.147, 0.156, BALL_RADIUS_M),
            radius: 0.005,
        },
        is_sensor: false,
        switch_id: None,
        visible: true,
        layer_mask: 0xFFFF_FFFF,
    };

    let table = empty_table_with(
        mats,
        vec![inlane_guide],
        vec![fl_mech],
        WiringDef {
            switches,
            coils,
            ..WiringDef::default()
        },
    );
    let mut world = PhysicsWorld::new(table, 3, MachineTuning::default());
    world.push_input(InputEvent::LeftFlipper(true));
    world.step_us(60_000); // Flipper held steadily at EOS

    // 1-ball cradle
    world.place_ball(
        None,
        Vec3::new(0.165, 0.180, BALL_RADIUS_M),
        Vec3::new(0.0, -0.2, 0.0),
        Vec3::ZERO,
    );
    world.step_us(1_500_000); // 1.5 s
    let b0 = &world.balls()[0];
    assert!(
        b0.pos.y > 0.14 && b0.pos.y < 0.25 && b0.vel.norm() < 0.03,
        "1-ball cradle unstable: pos={:?}, vel={:?}",
        b0.pos,
        b0.vel
    );

    // 2-ball cradle: drop 2nd ball just behind the first cradled ball
    world.place_ball(
        None,
        Vec3::new(0.188, 0.220, BALL_RADIUS_M),
        Vec3::new(-0.05, -0.3, 0.0),
        Vec3::ZERO,
    );
    world.step_us(1_500_000); // 1.5 s
    let b0 = &world.balls()[0];
    let b1 = &world.balls()[1];
    assert!(
        b0.pos.y > 0.14 && b0.vel.norm() < 0.05,
        "2-ball cradle ball 0 unstable: pos={:?}, vel={:?}",
        b0.pos,
        b0.vel
    );
    assert!(
        b1.pos.y > 0.14 && b1.vel.norm() < 0.05,
        "2-ball cradle ball 1 unstable: pos={:?}, vel={:?}",
        b1.pos,
        b1.vel
    );
}

#[test]
fn test_6_mechanisms_and_tilt_bob() {
    let mats = base_materials();
    let wiring = WiringDef {
        switches: vec![
            SwitchDef {
                id: "sw_captive".into(),
                number: 1,
                name: "Captive".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_motor_low".into(),
                number: 2,
                name: "Motor Low".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_motor_high".into(),
                number: 3,
                name: "Motor High".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_drop".into(),
                number: 4,
                name: "Drop".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_hspin".into(),
                number: 5,
                name: "HSpin".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_flip_l_eos".into(),
                number: 6,
                name: "Flip EOS".into(),
                debounce_ms: 0.5,
                latency_ms: 0.0,
                normally_closed: false,
            },
        ],
        coils: vec![
            CoilDef {
                id: "coil_drop_reset".into(),
                number: 1,
                name: "Drop Reset".into(),
                pulse_ms: 30.0,
                hold_pwm: 0.0,
                max_force: 25.0,
                min_off_ms: 10.0,
            },
            CoilDef {
                id: "coil_flip_l".into(),
                number: 2,
                name: "Flipper".into(),
                pulse_ms: 35.0,
                hold_pwm: 0.18,
                max_force: 45.0,
                min_off_ms: 2.0,
            },
        ],
        motors: vec![MotorDef {
            id: "motor_pop".into(),
            number: 1,
            name: "Pop Target".into(),
            max_speed: 0.25,
            max_force: 20.0,
        }],
        ..WiringDef::default()
    };

    // 6A: Captive ball momentum transfer
    {
        let cap = MechanismDef::CaptiveBall {
            id: "captive_lane".into(),
            mode: CaptiveBallMode::Lane {
                start: Vec3::new(0.22, 0.50, BALL_RADIUS_M),
                end: Vec3::new(0.22, 0.58, BALL_RADIUS_M),
            },
            ball_radius: BALL_RADIUS_M,
            ball_mass: 0.080,
            restitution: 0.90,
            material_id: "mat_metal".into(),
            switch_id: Some("sw_captive".into()),
        };
        let table = empty_table_with(mats.clone(), Vec::new(), vec![cap], wiring.clone());
        let mut world = PhysicsWorld::new(table, 1, MachineTuning::default());
        world.place_ball(
            None,
            Vec3::new(0.22, 0.44, BALL_RADIUS_M),
            Vec3::new(0.0, 2.5, 0.0),
            Vec3::ZERO,
        );
        let mut hit_sw = false;
        let mut max_cap_pos = 0.0_f64;
        for _ in 0..1500 {
            world.step_tick();
            for ev in world.drain_switch_events() {
                if ev.switch_id == "sw_captive" && ev.closed {
                    hit_sw = true;
                }
            }
            let snap = world.mechanisms()[0].snapshot(1.0);
            max_cap_pos = max_cap_pos.max(snap.position);
        }
        assert!(hit_sw, "captive ball should strike end switch via momentum transfer");
        assert!(max_cap_pos > 0.05);
        assert!(world.balls()[0].vel.y < 1.0, "playfield ball must transfer momentum");
    }

    // 6B: Motorized target jam detection when blocked by trapped ball
    {
        let m_tgt = MechanismDef::MotorizedTarget {
            id: "motor_tgt".into(),
            path: vec![
                Vec3::new(0.25, 0.50, -0.025),
                Vec3::new(0.25, 0.50, 0.025),
            ],
            axis: Vec3::UNIT_Z,
            half_extents: Vec3::new(0.025, 0.020, 0.015),
            speed_mps: 0.20,
            accel_mps2: 4.0,
            jam_force_threshold: 15.0,
            initial_position: 0.0,
            material_id: "mat_rubber".into(),
            motor_id: "motor_pop".into(),
            low_switch_id: Some("sw_motor_low".into()),
            high_switch_id: Some("sw_motor_high".into()),
            hit_switch_id: None,
        };
        // Low ceiling right above the ball so the ball pins the rising motorized target
        let ceiling = ColliderDef {
            id: "pin_ceiling".into(),
            material_id: "mat_metal".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(0.25, 0.50, 0.037),
                half_extents: Vec3::new(0.05, 0.05, 0.005),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        };
        let table = empty_table_with(mats.clone(), vec![ceiling], vec![m_tgt], wiring.clone());
        let mut world = PhysicsWorld::new(table, 2, MachineTuning::default());
        world.place_ball(
            None,
            Vec3::new(0.25, 0.50, BALL_RADIUS_M),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        world.apply_hardware_command(HardwareCommand::MotorMoveTo {
            motor_id: "motor_pop".into(),
            target_pos: 1.0,
        });
        world.step_us(200_000);
        let snap = world.mechanisms()[0].snapshot(1.0);
        assert!(snap.jammed, "motorized target blocked by ball must detect jam");
        let faults = world.drain_fault_alerts();
        assert!(!faults.is_empty(), "jam must produce FaultAlert");
    }

    // 6C: Drop target blocked-reset detection
    {
        let dt = MechanismDef::DropTarget {
            id: "drop_1".into(),
            pos: Vec3::new(0.25, 0.50, 0.015),
            normal: Vec3::new(0.0, -1.0, 0.0),
            width: 0.028,
            height: 0.028,
            thickness: 0.006,
            impulse_threshold: 0.03,
            bank_id: Some("bank_a".into()),
            initially_dropped: false,
            material_id: "mat_rubber".into(),
            switch_id: "sw_drop".into(),
            reset_coil_id: "coil_drop_reset".into(),
        };
        let table = empty_table_with(mats.clone(), Vec::new(), vec![dt], wiring.clone());
        let mut world = PhysicsWorld::new(table, 3, MachineTuning::default());
        world.place_ball(
            None,
            Vec3::new(0.25, 0.45, BALL_RADIUS_M),
            Vec3::new(0.0, 3.0, 0.0),
            Vec3::ZERO,
        );
        world.step_us(40_000);
        assert!(!world.mechanisms()[0].snapshot(1.0).active, "drop target should drop on hit");

        // Place ball directly on top of dropped target and try resetting
        world.place_ball(
            Some(0),
            Vec3::new(0.25, 0.50, BALL_RADIUS_M),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        world.apply_hardware_command(HardwareCommand::DropTargetReset {
            bank_id: Some("bank_a".into()),
            target_ids: Vec::new(),
        });
        world.step_us(20_000);
        assert!(
            !world.mechanisms()[0].snapshot(1.0).active,
            "drop target reset must be blocked when ball is resting on top"
        );
        assert!(!world.drain_fault_alerts().is_empty());

        // Move ball away and reset cleanly
        world.place_ball(
            Some(0),
            Vec3::new(0.10, 0.80, BALL_RADIUS_M),
            Vec3::ZERO,
            Vec3::ZERO,
        );
        world.apply_hardware_command(HardwareCommand::DropTargetReset {
            bank_id: Some("bank_a".into()),
            target_ids: Vec::new(),
        });
        world.step_us(80_000);
        assert!(world.mechanisms()[0].snapshot(1.0).active, "drop target should reset when clear");
    }

    // 6D: Horizontal spinner deflection
    {
        let hspin = MechanismDef::HorizontalSpinner {
            id: "hspin_1".into(),
            center: Vec3::new(0.25, 0.50, 0.001),
            radius: 0.035,
            thickness: 0.002,
            inertia: 4.0e-6,
            pivot_friction: 0.0005,
            contact_mu: 0.55,
            ticks_per_rev: 2,
            material_id: "mat_metal".into(),
            switch_id: "sw_hspin".into(),
        };
        let table = empty_table_with(mats.clone(), Vec::new(), vec![hspin], wiring.clone());
        let mut world = PhysicsWorld::new(table, 4, MachineTuning::default());
        // Ball 1 strikes edge off-center to spin up disk
        world.place_ball(
            None,
            Vec3::new(0.275, 0.45, BALL_RADIUS_M),
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::ZERO,
        );
        world.step_us(20_000);
        // Ball 2 enters lower-right quadrant of spinning disk and gets deflected laterally
        world.place_ball(
            Some(0),
            Vec3::new(0.265, 0.47, BALL_RADIUS_M),
            Vec3::new(0.0, 1.2, 0.0),
            Vec3::ZERO,
        );
        world.step_us(25_000);
        let vx = world.balls()[0].vel.x;
        assert!(
            vx.abs() > 0.04,
            "spinning horizontal disk must deflect ball laterally (got vx={vx:.4})"
        );
    }

    // 6E: Tilt bob pendulum warning & tilt
    {
        let (fl_mech, _, _) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
        let table = empty_table_with(mats, Vec::new(), vec![fl_mech], wiring);
        let mut world = PhysicsWorld::new(table, 5, MachineTuning::default());

        // Single normal nudge: bob swings but stays below ring -> no warning/tilt
        world.push_input(InputEvent::Nudge { fx: 1.0, fy: 0.0 });
        world.step_us(150_000);
        assert_eq!(world.cabinet().tilt_warnings, 0);
        assert!(!world.cabinet().tilted);

        // Rapid heavy stacked nudges trigger warnings then tilt
        for _ in 0..6 {
            world.push_input(InputEvent::Nudge { fx: 2.2, fy: 0.5 });
            world.step_us(260_000);
        }
        assert!(world.cabinet().tilted, "stacked hard nudges must tilt the machine");

        // Flipper coils must be disabled after tilt
        world.push_input(InputEvent::LeftFlipper(true));
        world.step_us(40_000);
        assert!(
            !world.flippers()[0].energized,
            "flippers must stay disabled when tilted"
        );
    }
}

#[test]
fn test_7_bit_exact_determinism() {
    let mats = base_materials();
    let (fl_mech, mut switches, mut coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    switches.push(SwitchDef {
        id: "sw_pop_1".into(),
        number: 2,
        name: "Pop 1".into(),
        debounce_ms: 1.0,
        latency_ms: 0.5,
        normally_closed: false,
    });
    coils.push(CoilDef {
        id: "coil_pop_1".into(),
        number: 2,
        name: "Pop Coil".into(),
        pulse_ms: 20.0,
        hold_pwm: 0.0,
        max_force: 30.0,
        min_off_ms: 20.0,
    });
    let pop = MechanismDef::PopBumper {
        id: "pop_1".into(),
        center: Vec3::new(0.25, 0.65, 0.0),
        radius: 0.024,
        height: 0.032,
        impulse_min: 0.25,
        impulse_max: 0.35,
        dispersion_rad: 0.25,
        impulse_threshold: 0.01,
        cooldown_ms: 20.0,
        material_id: "mat_rubber".into(),
        switch_id: "sw_pop_1".into(),
        coil_id: "coil_pop_1".into(),
    };

    let walls = vec![
        ColliderDef {
            id: "w_left".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(-0.01, 0.53, 0.02),
                half_extents: Vec3::new(0.01, 0.55, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "w_right".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(STANDARD_WIDTH_M + 0.01, 0.53, 0.02),
                half_extents: Vec3::new(0.01, 0.55, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
    ];

    let table = empty_table_with(
        mats,
        walls,
        vec![fl_mech, pop],
        WiringDef {
            switches,
            coils,
            ..WiringDef::default()
        },
    );

    let run_sim = |seed: u64| -> (u64, String) {
        let mut world = PhysicsWorld::new(table.clone(), seed, MachineTuning::default());
        let mut rec = ReplayRecorder::new("validation_bench", seed, world.tuning(), false, 1);
        rec.start();
        world.place_ball(
            None,
            Vec3::new(0.24, 0.50, BALL_RADIUS_M),
            Vec3::new(0.3, 2.2, 0.0),
            Vec3::new(0.0, 0.0, 12.0),
        );
        for tick in 0..10_000_u64 {
            if tick == 1500 {
                let ev = InputEvent::LeftFlipper(true);
                rec.record_input(tick, tick * 100, ev);
                world.push_input(ev);
            } else if tick == 3000 {
                let ev = InputEvent::LeftFlipper(false);
                rec.record_input(tick, tick * 100, ev);
                world.push_input(ev);
            } else if tick == 4500 {
                let ev = InputEvent::Nudge { fx: 0.8, fy: 0.3 };
                rec.record_input(tick, tick * 100, ev);
                world.push_input(ev);
            }
            world.step_tick();
        }
        let hash = world.state_hash();
        let json = rec.export_json(hash).unwrap();
        (hash, json)
    };

    let (hash_a, replay_json) = run_sim(0xDEAD_BEEF_1234_5678);
    let (hash_b, _) = run_sim(0xDEAD_BEEF_1234_5678);
    let (hash_other_seed, _) = run_sim(999);
    assert_eq!(hash_a, hash_b, "identical seeds & inputs must yield bit-identical state_hash");
    assert_ne!(hash_a, hash_other_seed);

    // Verify ReplayPlayer reproduces the exact same final state_hash
    let mut player = ReplayPlayer::from_json_str(&replay_json).unwrap();
    player.start();
    let mut world_r = PhysicsWorld::new(table, player.log().seed, player.log().tuning);
    world_r.place_ball(
        None,
        Vec3::new(0.24, 0.50, BALL_RADIUS_M),
        Vec3::new(0.3, 2.2, 0.0),
        Vec3::new(0.0, 0.0, 12.0),
    );
    let mut buf = Vec::new();
    for tick in 0..10_000_u64 {
        buf.clear();
        player.collect_inputs_for_tick(tick, &mut buf);
        for ev in buf.drain(..) {
            world_r.push_input(ev);
        }
        world_r.step_tick();
    }
    assert!(player.verify_final_hash(world_r.state_hash()));
}

#[test]
fn test_8_performance_6_balls_10khz_under_budget() {
    let mats = base_materials();
    let (fl_mech, mut switches, mut coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    switches.push(SwitchDef {
        id: "sw_pop_1".into(),
        number: 2,
        name: "Pop".into(),
        debounce_ms: 1.0,
        latency_ms: 0.5,
        normally_closed: false,
    });
    coils.push(CoilDef {
        id: "coil_pop_1".into(),
        number: 2,
        name: "Pop".into(),
        pulse_ms: 20.0,
        hold_pwm: 0.0,
        max_force: 30.0,
        min_off_ms: 20.0,
    });

    let pop = MechanismDef::PopBumper {
        id: "pop_1".into(),
        center: Vec3::new(0.26, 0.72, 0.0),
        radius: 0.024,
        height: 0.032,
        impulse_min: 0.24,
        impulse_max: 0.30,
        dispersion_rad: 0.1,
        impulse_threshold: 0.01,
        cooldown_ms: 25.0,
        material_id: "mat_rubber".into(),
        switch_id: "sw_pop_1".into(),
        coil_id: "coil_pop_1".into(),
    };

    let colliders = vec![
        ColliderDef {
            id: "w_left".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(-0.01, 0.53, 0.02),
                half_extents: Vec3::new(0.01, 0.55, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "w_right".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(STANDARD_WIDTH_M + 0.01, 0.53, 0.02),
                half_extents: Vec3::new(0.01, 0.55, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "w_top".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(0.25, STANDARD_LENGTH_M + 0.01, 0.02),
                half_extents: Vec3::new(0.28, 0.01, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "w_bot".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(0.25, 0.04, 0.02),
                half_extents: Vec3::new(0.28, 0.01, 0.03),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "ramp_test".into(),
            material_id: "mat_metal".into(),
            role: ColliderRole::Ramp,
            color_hint: None,
            shape: ColliderShape::TriangleMesh {
                vertices: vec![
                    Vec3::new(0.10, 0.70, 0.002),
                    Vec3::new(0.16, 0.70, 0.002),
                    Vec3::new(0.16, 0.90, 0.045),
                    Vec3::new(0.10, 0.90, 0.045),
                ],
                indices: vec![[0, 1, 2], [0, 2, 3]],
                double_sided: true,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "wf_test".into(),
            material_id: "mat_wire".into(),
            role: ColliderRole::Wireform,
            color_hint: None,
            shape: ColliderShape::WireformRail {
                path_a: vec![Vec3::new(0.11, 0.90, 0.045), Vec3::new(0.06, 0.35, 0.02)],
                path_b: vec![Vec3::new(0.15, 0.90, 0.045), Vec3::new(0.09, 0.35, 0.02)],
                wire_radius: 0.0025,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
    ];

    let table = empty_table_with(
        mats,
        colliders,
        vec![fl_mech, pop],
        WiringDef {
            switches,
            coils,
            ..WiringDef::default()
        },
    );
    let mut world = PhysicsWorld::new(table, 77, MachineTuning::default());
    for i in 0..6 {
        let x = 0.08 + i as f64 * 0.065;
        let y = 0.25 + (i % 3) as f64 * 0.18;
        world.place_ball(
            None,
            Vec3::new(x, y, BALL_RADIUS_M),
            Vec3::new((i as f64 - 2.5) * 0.8, 3.2 - (i % 2) as f64 * 1.4, 0.0),
            Vec3::new(0.0, 0.0, 8.0),
        );
    }

    let t0 = Instant::now();
    for tick in 0..10_000 {
        if tick == 1000 || tick == 5000 {
            world.push_input(InputEvent::LeftFlipper(true));
        } else if tick == 2000 || tick == 6000 {
            world.push_input(InputEvent::LeftFlipper(false));
        }
        world.step_tick();
        let _ = world.drain_switch_events();
        let _ = world.drain_audio_events();
    }
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let ms_per_144hz_frame = elapsed_ms / 144.0;
    eprintln!(
        "[perf] 6 balls + mechanisms 10,000 ticks (1.0 sim-s): {elapsed_ms:.2} ms total ({ms_per_144hz_frame:.3} ms / 144Hz frame)"
    );

    for b in world.balls() {
        assert!(b.pos.is_finite() && b.vel.is_finite() && b.omega.is_finite());
    }
    if !cfg!(debug_assertions) {
        assert!(
            elapsed_ms < 288.0,
            "10 kHz 6-ball budget exceeded: {elapsed_ms:.2} ms >= 288 ms ({ms_per_144hz_frame:.3} ms/frame)"
        );
    }
}

#[test]
fn test_9_wireform_opto_heightmap_and_authored_tables() {
    use pinball_schema::HeightMap;

    // 9A: Dual-rail WireformRail 2-point cradling & OpticalTarget normally-closed beam break
    let mats = base_materials();
    let wireform = ColliderDef {
        id: "wf_cradle".into(),
        material_id: "mat_wire".into(),
        role: ColliderRole::Wireform,
        color_hint: None,
        shape: ColliderShape::WireformRail {
            path_a: vec![Vec3::new(0.190, 0.80, 0.060), Vec3::new(0.190, 0.40, 0.030)],
            path_b: vec![Vec3::new(0.210, 0.80, 0.060), Vec3::new(0.210, 0.40, 0.030)],
            wire_radius: 0.0025,
        },
        is_sensor: false,
        switch_id: None,
        visible: true,
        layer_mask: 0xFFFF_FFFF,
    };
    let opto = MechanismDef::OpticalTarget {
        id: "opto_1".into(),
        beam_start: Vec3::new(0.180, 0.55, 0.045),
        beam_end: Vec3::new(0.220, 0.55, 0.045),
        beam_radius: 0.003,
        rotation_speed_rad_s: 0.0,
        pivot: None,
        collider_radius: None,
        material_id: None,
        switch_id: "sw_opto_1".into(),
    };
    let wiring = WiringDef {
        switches: vec![SwitchDef {
            id: "sw_opto_1".into(),
            number: 1,
            name: "Opto 1".into(),
            debounce_ms: 0.5,
            latency_ms: 0.0,
            normally_closed: true,
        }],
        ..WiringDef::default()
    };

    let mut table = empty_table_with(mats, vec![wireform], vec![opto], wiring);
    // Add subtle HeightMap depression to confirm HeightMap sampling runs cleanly
    table.dimensions.height_map = Some(HeightMap {
        origin_x: 0.0,
        origin_y: 0.0,
        cell_size_x: 0.05,
        cell_size_y: 0.05,
        cols: 12,
        rows: 22,
        heights_m: vec![0.0; 12 * 22],
    });

    let mut world = PhysicsWorld::new(table, 17, MachineTuning::default());
    // Settle normally-closed opto initial state
    world.step_us(2_000);
    assert!(
        world.hardware().switch_is_closed("sw_opto_1"),
        "normally_closed opto should read closed when unobstructed"
    );

    // Place ball onto dual-rail wireform above the opto beam
    world.place_ball(
        None,
        Vec3::new(0.200, 0.72, 0.068),
        Vec3::new(0.0, -0.4, 0.0),
        Vec3::ZERO,
    );
    let mut beam_broken = false;
    for _ in 0..5_000 {
        world.step_tick();
        if !world.hardware().switch_is_closed("sw_opto_1") {
            beam_broken = true;
        }
    }
    assert!(beam_broken, "ball riding wireform must break optical beam");
    // Ball must remain centered around x=0.200 while cradled between the two wires
    assert!((world.balls()[0].pos.x - 0.200).abs() < 0.015);

    // 9B: Load & step all 3 authored tables (`test-bench`, `showcase-reef`, `jaws-premium`) if present
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent().unwrap().parent().unwrap();
    for rel in [
        "tables/test-bench/bundle.json",
        "tables/showcase-reef/bundle.json",
        "tables/jaws-premium/bundle.json",
    ] {
        let path = root.join(rel);
        if path.exists() {
            let json = std::fs::read_to_string(&path).expect("read bundle");
            let pkg = TablePackage::from_json_str(&json).expect("parse TablePackage");
            let mut w = PhysicsWorld::new(pkg, 42, MachineTuning::default());
            w.launch_ball(Some(3.8));
            w.push_input(InputEvent::LeftFlipper(true));
            w.step_us(300_000);
            w.push_input(InputEvent::LeftFlipper(false));
            w.step_us(300_000);
            for b in w.balls() {
                assert!(b.pos.is_finite() && b.vel.is_finite() && b.omega.is_finite());
            }
            let snap = w.build_frame_snapshot(0.5);
            assert_eq!(snap.tick, w.tick());
        }
    }
}

