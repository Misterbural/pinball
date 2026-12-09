use pinball_core::{PhysicsWorld, ReplayPlayer, ReplayRecorder};
use pinball_schema::{
    CoilDef, ColliderDef, ColliderRole, ColliderShape, Dimensions, FlipperButtonBinding,
    FlipperSide, GeneralRulesSettings, InputEvent, MachineTuning, MaterialDef, MechanismDef, Quat,
    RulesDef, SurfaceKind, SwitchDef, TableMeta, TablePackage, Vec3, WiringDef, BALL_RADIUS_M,
    CURRENT_SCHEMA_VERSION, STANDARD_LENGTH_M, STANDARD_WIDTH_M,
};

pub struct PhysicsCheckRow {
    pub name: &'static str,
    pub passed: bool,
    pub metric: String,
    pub target: &'static str,
}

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

fn synthetic_bench(
    materials: Vec<MaterialDef>,
    colliders: Vec<ColliderDef>,
    mechanisms: Vec<MechanismDef>,
    wiring: WiringDef,
) -> TablePackage {
    TablePackage {
        schema_version: CURRENT_SCHEMA_VERSION,
        meta: TableMeta {
            id: "physics_verify_bench".into(),
            name: "Physics Verification Bench".into(),
            version: "1.0.0".into(),
            description: "Synthetic canonical physics validation table".into(),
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

fn check_five_sevenths_rolling() -> PhysicsCheckRow {
    let mut mats = base_materials();
    mats[0].mu = 0.14;
    mats[0].rolling_resistance = Some(0.0);
    let table = synthetic_bench(mats, Vec::new(), Vec::new(), WiringDef::default());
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
    let mut transition_ms = 0.0;
    for _ in 0..10_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if b.slip_speed < 1e-4 && world.tick() > 50 {
            roll_speed = Some(b.vel.y);
            roll_omega_x = b.omega.x;
            transition_ms = world.tick() as f64 * 0.1;
            break;
        }
    }

    if let Some(v_roll) = roll_speed {
        let ratio = v_roll / v0;
        let expected = 5.0 / 7.0;
        let ratio_err = (ratio - expected).abs();
        let spin_err = (roll_omega_x * BALL_RADIUS_M + v_roll).abs();
        let passed = ratio_err < 0.005 && spin_err < 1e-3;
        PhysicsCheckRow {
            name: "5/7 pure rolling transition",
            passed,
            metric: format!(
                "v_roll/v0={ratio:.5} (err={ratio_err:.5}, spin_err={spin_err:.2e}, t={transition_ms:.1}ms)"
            ),
            target: "|ratio - 5/7| < 0.005, |w*R+v| < 1e-3",
        }
    } else {
        PhysicsCheckRow {
            name: "5/7 pure rolling transition",
            passed: false,
            metric: "did not reach pure rolling within 1.0s".into(),
            target: "|ratio - 5/7| < 0.005",
        }
    }
}

fn check_velocity_dependent_restitution() -> PhysicsCheckRow {
    let mut mats = base_materials();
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

    let table = synthetic_bench(mats, vec![wall], Vec::new(), WiringDef::default());
    let tuning = MachineTuning {
        slope_deg: 0.0,
        ..MachineTuning::default()
    };

    let mut max_err = 0.0_f64;
    let mut bounced_all = true;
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
        if let Some(rebound) = v_out {
            let e_meas = rebound / v_before;
            let e_expected = 0.78 / (1.0 + 0.14 * v_before);
            max_err = max_err.max((e_meas - e_expected).abs());
        } else {
            bounced_all = false;
        }
    }

    // Low-velocity rest threshold (< 0.03 m/s -> e = 0)
    let mut world_low = PhysicsWorld::new(table, 1, tuning);
    world_low.place_ball(
        None,
        Vec3::new(0.25, 0.5764, BALL_RADIUS_M),
        Vec3::new(0.0, 0.02, 0.0),
        Vec3::ZERO,
    );
    for _ in 0..50 {
        world_low.step_tick();
    }
    let low_vy = world_low.balls()[0].vel.y;
    let low_rest_ok = low_vy >= -1e-4;
    let passed = bounced_all && max_err < 0.005 && low_rest_ok;

    PhysicsCheckRow {
        name: "e(v_n) restitution curve",
        passed,
        metric: format!("max_err={max_err:.5} across 1..14 m/s, low_v_vy={low_vy:.5}"),
        target: "max_err < 0.005 & rest clamp (<0.03 m/s)",
    }
}

fn check_swept_ccd_18_mps() -> PhysicsCheckRow {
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
    let table_a = synthetic_bench(mats.clone(), vec![thin_wall], Vec::new(), WiringDef::default());
    let mut world_a = PhysicsWorld::new(table_a, 7, MachineTuning::default());
    world_a.place_ball(
        None,
        Vec3::new(0.25, 0.45, BALL_RADIUS_M),
        Vec3::new(0.0, 18.0, 0.0),
        Vec3::ZERO,
    );
    let mut max_y_a = 0.0_f64;
    let mut wall_tunneled = false;
    for _ in 0..500 {
        world_a.step_tick();
        let y = world_a.balls()[0].pos.y;
        max_y_a = max_y_a.max(y);
        if y >= 0.60 {
            wall_tunneled = true;
        }
    }
    let wall_bounced = world_a.balls()[0].vel.y < -1.0;

    // Part B: 18 m/s into swinging flipper
    let (fl_mech, switches, coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    let table_b = synthetic_bench(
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
    let mut min_y_b = f64::INFINITY;
    let mut flipper_tunneled = false;
    let mut flipper_bounced = false;
    for _ in 0..400 {
        world_b.step_tick();
        let b = &world_b.balls()[0];
        min_y_b = min_y_b.min(b.pos.y);
        if b.pos.y <= 0.11 {
            flipper_tunneled = true;
        }
        if b.vel.y > 1.0 {
            flipper_bounced = true;
        }
    }

    let passed = !wall_tunneled && wall_bounced && !flipper_tunneled && flipper_bounced;
    PhysicsCheckRow {
        name: "18 m/s swept CCD zero-tunneling",
        passed,
        metric: format!(
            "wall_max_y={max_y_a:.4}m (<0.60), flip_min_y={min_y_b:.4}m (>0.11), bounced={}",
            wall_bounced && flipper_bounced
        ),
        target: "0 tunnels on 1mm wall & swinging flipper",
    }
}

fn check_flipper_rise_and_eos_flex() -> PhysicsCheckRow {
    let mats = base_materials();
    let (fl_mech, switches, coils) = standard_left_flipper(Vec3::new(0.155, 0.145, 0.0));
    let table = synthetic_bench(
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

    let Some(rise_ms) = eos_ms else {
        return PhysicsCheckRow {
            name: "Flipper rise & EOS PWM flex",
            passed: false,
            metric: "flipper never tripped EOS".into(),
            target: "rise 20..45ms, flex > 0.01 rad",
        };
    };

    let pwm_ok = world
        .hardware()
        .coil(0)
        .is_some_and(|c| !c.is_pulsing() && c.is_energized());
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
    let recovery_err = (world.flippers()[0].angle_rad - held_angle).abs();
    let passed = (20.0..=45.0).contains(&rise_ms)
        && pwm_ok
        && held_angle > 0.54
        && deflection > 0.01
        && recovery_err < 0.015;

    PhysicsCheckRow {
        name: "Flipper rise & EOS PWM flex",
        passed,
        metric: format!(
            "rise={rise_ms:.1}ms, pwm_hold={pwm_ok}, flex={deflection:.4}rad, rec_err={recovery_err:.4}rad"
        ),
        target: "20..45ms rise, flex>0.01rad, rec<0.015rad",
    }
}

fn check_bit_exact_determinism() -> PhysicsCheckRow {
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

    let table = synthetic_bench(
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
        let mut rec = ReplayRecorder::new(
            "physics_verify_bench",
            seed,
            world.tuning(),
            false,
            1,
        );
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
        let json = rec.export_json(hash).expect("replay export");
        (hash, json)
    };

    let (hash_a, replay_json) = run_sim(0xDEAD_BEEF_1234_5678);
    let (hash_b, _) = run_sim(0xDEAD_BEEF_1234_5678);
    let (hash_other, _) = run_sim(999);

    let mut player = ReplayPlayer::from_json_str(&replay_json).expect("replay parse");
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
    let replay_hash = world_r.state_hash();
    let passed = hash_a == hash_b && hash_a != hash_other && player.verify_final_hash(replay_hash);

    PhysicsCheckRow {
        name: "Bit-exact replay determinism",
        passed,
        metric: format!("hash=0x{hash_a:016x} == replay=0x{replay_hash:016x}"),
        target: "hash_a == hash_b == replay_hash != other_seed",
    }
}

pub fn run_verify_physics() -> bool {
    let rows = vec![
        check_five_sevenths_rolling(),
        check_velocity_dependent_restitution(),
        check_swept_ccd_18_mps(),
        check_flipper_rise_and_eos_flex(),
        check_bit_exact_determinism(),
    ];

    println!("=== Pinball Physics Verification Suite (10 kHz / f64) ===");
    println!(
        "{:<32} | {:<6} | {:<48} | {}",
        "Check", "Status", "Measured", "Target"
    );
    println!("{:-<32}-+-{:-<6}-+-{:-<48}-+-{:-<36}", "", "", "", "");

    let mut all_ok = true;
    for r in &rows {
        let status = if r.passed { "PASS" } else { "FAIL" };
        if !r.passed {
            all_ok = false;
        }
        println!(
            "{:<32} | {:<6} | {:<48} | {}",
            r.name, status, r.metric, r.target
        );
    }

    let passed_count = rows.iter().filter(|r| r.passed).count();
    println!(
        "Summary: {}/{} physics checks PASSED",
        passed_count,
        rows.len()
    );
    all_ok
}
