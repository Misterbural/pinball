use pinball_schema::{
    gravity_for_slope_deg, playfield_to_3d, three_d_to_playfield, AudioChannel, AudioEvent,
    AudioEventKind, BallSnapshot, CalibrationParams, CalibrationRecord, CaptiveBallMode, CoilDef,
    ColliderDef, ColliderRole, ColliderShape, CounterDef, Dimensions, DrillStatus, DrillTechnique,
    EvalShotResult, EvalShotSpec, EvalSwitchHit, EvalTrajectoryRequest, EvalTrajectoryResult,
    FlipLockConfig, FlipperButtonBinding, FlipperSide, FlipperSnapshot, FrameSnapshot, GamePhase,
    GeneralRulesSettings, HardwareCommand, HeightMap, InputEvent, KickerKind, LampDef, LampKind,
    LampSnapshot, LampStateTarget, LcdSnapshot, LightShowDef, LightShowStep, MachineTuning,
    MaterialDef, MechanismDef, MechanismSnapshot, ModeDef, ModeLightShowBinding, MotorDef,
    MultiballDef, MultiplierDef, PresetOverrides, Quat, ReplayLog, ReplayStatus, RuleAction,
    RuleBindingDef, RuleCondition, RulePresetDef, RulesDef, ScenarioAction, ScenarioDef,
    ScenarioExpectations, ScenarioStep, SchemaError, ScoreRuleDef, SequenceDef, ShakerDef,
    ShotDef, SimCommand, StateMachineDef, StateTransitionDef, SurfaceKind, SwitchDef, SwitchEvent,
    SwitchEventMapping, SwitchSnapshot, TableAssetsDef, TableMeta, TablePackage, TimerDef,
    TimestampedInput, TrajectorySample, Vec3, VideoModeConfig, WiringDef, WizardRequirementDef,
    WorkshopDrillDef, WorkshopSnapshot, BALL_INERTIA_KG_M2, BALL_RADIUS_M, CURRENT_SCHEMA_VERSION,
    DT_MICROSECONDS, DT_SECONDS, STANDARD_LENGTH_M, STANDARD_WIDTH_M,
};
use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

fn build_full_sample_table() -> TablePackage {
    let materials = vec![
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
            dispersion: 0.02,
            rolling_resistance: None,
            surface_kind: SurfaceKind::Rubber,
        },
        MaterialDef {
            id: "mat_metal".into(),
            e0: 0.85,
            k: 0.03,
            mu: 0.12,
            dispersion: 0.01,
            rolling_resistance: None,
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
            rolling_resistance: None,
            surface_kind: SurfaceKind::Glass,
        },
    ];

    let wiring = WiringDef {
        switches: vec![
            SwitchDef {
                id: "sw_flip_l_eos".into(),
                number: 1,
                name: "Left Flipper EOS".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_sling_l".into(),
                number: 2,
                name: "Left Slingshot".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_pop_1".into(),
                number: 3,
                name: "Top Pop Bumper".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_scoop_1".into(),
                number: 4,
                name: "Center Scoop".into(),
                debounce_ms: 5.0,
                latency_ms: 2.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_post_up".into(),
                number: 5,
                name: "Inlane Post Up".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_post_down".into(),
                number: 6,
                name: "Inlane Post Down".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_standup_1".into(),
                number: 7,
                name: "Standup Target 1".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_drop_1".into(),
                number: 8,
                name: "Drop Target 1".into(),
                debounce_ms: 3.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_opto_1".into(),
                number: 9,
                name: "Spinning Optical Target".into(),
                debounce_ms: 0.5,
                latency_ms: 0.5,
                normally_closed: true,
            },
            SwitchDef {
                id: "sw_motor_low".into(),
                number: 10,
                name: "Motor Target Low".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_motor_high".into(),
                number: 11,
                name: "Motor Target High".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_motor_hit".into(),
                number: 12,
                name: "Motor Target Hit".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_vspin_1".into(),
                number: 13,
                name: "Left Vertical Spinner".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_hspin_1".into(),
                number: 14,
                name: "Horizontal Disc Spinner".into(),
                debounce_ms: 1.0,
                latency_ms: 0.5,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_gate_1".into(),
                number: 15,
                name: "Orbit Gate".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_diverter_1".into(),
                number: 16,
                name: "Ramp Diverter Sensor".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_captive_1".into(),
                number: 17,
                name: "Captive Ball Back Switch".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_shooter_lane".into(),
                number: 18,
                name: "Shooter Lane Switch".into(),
                debounce_ms: 5.0,
                latency_ms: 2.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_trough_jam".into(),
                number: 19,
                name: "Trough Jam".into(),
                debounce_ms: 5.0,
                latency_ms: 2.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_trough_1".into(),
                number: 20,
                name: "Trough Slot 1".into(),
                debounce_ms: 5.0,
                latency_ms: 2.0,
                normally_closed: false,
            },
            SwitchDef {
                id: "sw_ramp_entry".into(),
                number: 21,
                name: "Main Ramp Entry".into(),
                debounce_ms: 2.0,
                latency_ms: 1.0,
                normally_closed: false,
            },
        ],
        coils: vec![
            CoilDef {
                id: "coil_flip_l".into(),
                number: 1,
                name: "Left Flipper".into(),
                pulse_ms: 35.0,
                hold_pwm: 0.18,
                max_force: 45.0,
                min_off_ms: 5.0,
            },
            CoilDef {
                id: "coil_sling_l".into(),
                number: 2,
                name: "Left Slingshot".into(),
                pulse_ms: 22.0,
                hold_pwm: 0.0,
                max_force: 30.0,
                min_off_ms: 20.0,
            },
            CoilDef {
                id: "coil_pop_1".into(),
                number: 3,
                name: "Pop Bumper".into(),
                pulse_ms: 20.0,
                hold_pwm: 0.0,
                max_force: 35.0,
                min_off_ms: 25.0,
            },
            CoilDef {
                id: "coil_scoop_1".into(),
                number: 4,
                name: "Center Scoop Eject".into(),
                pulse_ms: 25.0,
                hold_pwm: 0.0,
                max_force: 25.0,
                min_off_ms: 50.0,
            },
            CoilDef {
                id: "coil_post_1".into(),
                number: 5,
                name: "Inlane Post".into(),
                pulse_ms: 30.0,
                hold_pwm: 0.25,
                max_force: 18.0,
                min_off_ms: 10.0,
            },
            CoilDef {
                id: "coil_drop_reset".into(),
                number: 6,
                name: "Drop Target Reset".into(),
                pulse_ms: 40.0,
                hold_pwm: 0.0,
                max_force: 28.0,
                min_off_ms: 50.0,
            },
            CoilDef {
                id: "coil_diverter_1".into(),
                number: 7,
                name: "Ramp Diverter".into(),
                pulse_ms: 30.0,
                hold_pwm: 0.30,
                max_force: 15.0,
                min_off_ms: 10.0,
            },
            CoilDef {
                id: "coil_auto_plunge".into(),
                number: 8,
                name: "Auto Plunger".into(),
                pulse_ms: 32.0,
                hold_pwm: 0.0,
                max_force: 40.0,
                min_off_ms: 100.0,
            },
            CoilDef {
                id: "coil_trough_eject".into(),
                number: 9,
                name: "Trough Eject".into(),
                pulse_ms: 28.0,
                hold_pwm: 0.0,
                max_force: 25.0,
                min_off_ms: 100.0,
            },
            CoilDef {
                id: "coil_magnet_1".into(),
                number: 10,
                name: "Center Magnet".into(),
                pulse_ms: 50.0,
                hold_pwm: 0.50,
                max_force: 12.0,
                min_off_ms: 20.0,
            },
        ],
        lamps: vec![LampDef {
            id: "lamp_center_arrow".into(),
            number: 1,
            name: "Center Arrow".into(),
            pos: Vec3::new(0.25, 0.50, 0.001),
            kind: LampKind::Insert,
            rise_ms: 8.0,
            default_color: [0.1, 0.7, 1.0],
        }],
        motors: vec![MotorDef {
            id: "motor_target_1".into(),
            number: 1,
            name: "Moving Target Drive".into(),
            max_speed: 0.25,
            max_force: 20.0,
        }],
        shaker: Some(ShakerDef {
            id: "shaker_main".into(),
            number: 1,
            name: "Cabinet Shaker".into(),
            max_amplitude: 1.0,
            frequency_hz: 24.0,
        }),
    };

    let colliders = vec![
        ColliderDef {
            id: "col_glass".into(),
            material_id: "mat_glass".into(),
            role: ColliderRole::Glass,
            color_hint: Some([0.9, 0.95, 1.0, 0.1]),
            shape: ColliderShape::Plane {
                point: Vec3::new(0.0, 0.0, 0.165),
                normal: Vec3::new(0.0, 0.0, -1.0),
                bounds_min: Some(Vec3::ZERO),
                bounds_max: Some(Vec3::new(STANDARD_WIDTH_M, STANDARD_LENGTH_M, 0.165)),
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "col_left_wall".into(),
            material_id: "mat_wood".into(),
            role: ColliderRole::Wall,
            color_hint: None,
            shape: ColliderShape::Box {
                center: Vec3::new(-0.01, 0.5, 0.02),
                half_extents: Vec3::new(0.01, 0.5, 0.025),
                rotation: Quat::IDENTITY,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "col_rail".into(),
            material_id: "mat_metal".into(),
            role: ColliderRole::Rail,
            color_hint: Some([0.8, 0.8, 0.85, 1.0]),
            shape: ColliderShape::Capsule {
                a: Vec3::new(0.05, 0.20, 0.014),
                b: Vec3::new(0.18, 0.12, 0.014),
                radius: 0.004,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "col_post".into(),
            material_id: "mat_rubber".into(),
            role: ColliderRole::Post,
            color_hint: None,
            shape: ColliderShape::Cylinder {
                base: Vec3::new(0.25, 0.65, 0.0),
                axis: Vec3::UNIT_Z,
                height: 0.03,
                radius: 0.008,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "col_sensor_disc".into(),
            material_id: "mat_wood".into(),
            role: ColliderRole::Sensor,
            color_hint: None,
            shape: ColliderShape::Disk {
                center: Vec3::new(0.25, 0.72, 0.001),
                normal: Vec3::UNIT_Z,
                radius: 0.015,
                thickness: 0.002,
            },
            is_sensor: true,
            switch_id: Some("sw_ramp_entry".into()),
            visible: false,
            layer_mask: 0xFFFF_FFFF,
        },
        ColliderDef {
            id: "col_ramp_mesh".into(),
            material_id: "mat_metal".into(),
            role: ColliderRole::Ramp,
            color_hint: Some([0.7, 0.75, 0.8, 0.6]),
            shape: ColliderShape::TriangleMesh {
                vertices: vec![
                    Vec3::new(0.20, 0.70, 0.002),
                    Vec3::new(0.26, 0.70, 0.002),
                    Vec3::new(0.26, 0.90, 0.050),
                    Vec3::new(0.20, 0.90, 0.050),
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
            id: "col_wireform".into(),
            material_id: "mat_wire".into(),
            role: ColliderRole::Wireform,
            color_hint: Some([0.9, 0.9, 0.95, 1.0]),
            shape: ColliderShape::WireformRail {
                path_a: vec![Vec3::new(0.21, 0.90, 0.05), Vec3::new(0.06, 0.35, 0.02)],
                path_b: vec![Vec3::new(0.25, 0.90, 0.05), Vec3::new(0.09, 0.35, 0.02)],
                wire_radius: 0.0025,
            },
            is_sensor: false,
            switch_id: None,
            visible: true,
            layer_mask: 0xFFFF_FFFF,
        },
    ];

    let mechanisms = vec![
        MechanismDef::Flipper {
            id: "flipper_left".into(),
            side: FlipperSide::Left,
            pivot: Vec3::new(0.155, 0.115, 0.0),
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
            stop_restitution: 0.18,
            stop_stiffness: 80.0,
            eos_angle_fraction: 0.9,
            material_id: "mat_rubber".into(),
            coil_id: "coil_flip_l".into(),
            eos_switch_id: Some("sw_flip_l_eos".into()),
            button_input: FlipperButtonBinding::Left,
            hold_lock_max_s: Some(20.0),
            color_hint: Some([1.0, 0.3, 0.2, 1.0]),
        },
        MechanismDef::Slingshot {
            id: "sling_left".into(),
            vertices: [
                Vec3::new(0.09, 0.22, 0.0),
                Vec3::new(0.14, 0.16, 0.0),
                Vec3::new(0.08, 0.16, 0.0),
            ],
            kick_dir: Vec3::new(0.75, 0.66, 0.0),
            post_radius: 0.007,
            height: 0.025,
            deflection_threshold_m: 0.0005,
            kick_impulse: 0.24,
            switch_delay_ms: 2.0,
            dispersion_rad: 0.04,
            material_id: "mat_rubber".into(),
            switch_id: "sw_sling_l".into(),
            coil_id: "coil_sling_l".into(),
        },
        MechanismDef::PopBumper {
            id: "pop_top".into(),
            center: Vec3::new(0.32, 0.78, 0.0),
            radius: 0.024,
            height: 0.032,
            impulse_min: 0.26,
            impulse_max: 0.32,
            dispersion_rad: 0.12,
            impulse_threshold: 0.02,
            cooldown_ms: 25.0,
            material_id: "mat_rubber".into(),
            switch_id: "sw_pop_1".into(),
            coil_id: "coil_pop_1".into(),
        },
        MechanismDef::Kicker {
            id: "kicker_center".into(),
            pos: Vec3::new(0.25, 0.58, 0.0),
            capture_radius: 0.015,
            max_capture_speed: Some(3.0),
            hold_ms: 400.0,
            eject_vel: Vec3::new(0.1, -1.8, 0.0),
            dispersion_rad: 0.05,
            eject_speed_jitter: 0.04,
            kind: KickerKind::Scoop,
            switch_id: "sw_scoop_1".into(),
            coil_id: "coil_scoop_1".into(),
        },
        MechanismDef::DropPost {
            id: "post_inlane_l".into(),
            pos: Vec3::new(0.075, 0.28, 0.0),
            radius: 0.006,
            height: 0.025,
            travel_speed_mps: 0.45,
            initially_up: false,
            material_id: "mat_rubber".into(),
            coil_id: "coil_post_1".into(),
            up_switch_id: Some("sw_post_up".into()),
            down_switch_id: Some("sw_post_down".into()),
        },
        MechanismDef::StandupTarget {
            id: "standup_1".into(),
            pos: Vec3::new(0.12, 0.55, 0.015),
            normal: Vec3::new(1.0, 0.0, 0.0),
            width: 0.028,
            height: 0.025,
            thickness: 0.005,
            impulse_threshold: 0.03,
            flex_stiffness: 1500.0,
            material_id: "mat_rubber".into(),
            switch_id: "sw_standup_1".into(),
        },
        MechanismDef::DropTarget {
            id: "drop_1".into(),
            pos: Vec3::new(0.07, 0.62, 0.015),
            normal: Vec3::new(1.0, -0.2, 0.0),
            width: 0.025,
            height: 0.028,
            thickness: 0.006,
            impulse_threshold: 0.04,
            bank_id: Some("left_bank".into()),
            initially_dropped: false,
            material_id: "mat_rubber".into(),
            switch_id: "sw_drop_1".into(),
            reset_coil_id: "coil_drop_reset".into(),
        },
        MechanismDef::OpticalTarget {
            id: "opto_wheel_1".into(),
            beam_start: Vec3::new(0.30, 0.60, 0.012),
            beam_end: Vec3::new(0.35, 0.60, 0.012),
            beam_radius: 0.003,
            rotation_speed_rad_s: std::f64::consts::PI,
            pivot: Some(Vec3::new(0.325, 0.60, 0.012)),
            collider_radius: None,
            material_id: None,
            switch_id: "sw_opto_1".into(),
        },
        MechanismDef::MotorizedTarget {
            id: "motor_target".into(),
            path: vec![Vec3::new(0.25, 0.50, -0.03), Vec3::new(0.25, 0.50, 0.02)],
            axis: Vec3::UNIT_Z,
            half_extents: Vec3::new(0.025, 0.020, 0.020),
            speed_mps: 0.18,
            accel_mps2: 1.5,
            jam_force_threshold: 18.0,
            initial_position: 0.0,
            material_id: "mat_rubber".into(),
            motor_id: "motor_target_1".into(),
            low_switch_id: Some("sw_motor_low".into()),
            high_switch_id: Some("sw_motor_high".into()),
            hit_switch_id: Some("sw_motor_hit".into()),
        },
        MechanismDef::VerticalSpinner {
            id: "vspin_left".into(),
            pivot: Vec3::new(0.08, 0.72, 0.020),
            axis: Vec3::UNIT_X,
            width: 0.032,
            height: 0.028,
            inertia: 1.2e-6,
            pivot_friction: 0.002,
            material_id: "mat_metal".into(),
            switch_id: "sw_vspin_1".into(),
        },
        MechanismDef::HorizontalSpinner {
            id: "hspin_center".into(),
            center: Vec3::new(0.36, 0.52, 0.002),
            radius: 0.030,
            thickness: 0.003,
            inertia: 8.0e-6,
            pivot_friction: 0.0015,
            contact_mu: 0.35,
            ticks_per_rev: 2,
            material_id: "mat_metal".into(),
            switch_id: "sw_hspin_1".into(),
        },
        MechanismDef::OneWayGate {
            id: "gate_orbit".into(),
            pivot: Vec3::new(0.11, 0.88, 0.02),
            width: 0.04,
            height: 0.025,
            allow_dir: Vec3::new(-1.0, 0.0, 0.0),
            spring_k: 0.05,
            inertia: 5e-7,
            material_id: "mat_metal".into(),
            switch_id: Some("sw_gate_1".into()),
        },
        MechanismDef::Diverter {
            id: "diverter_ramp".into(),
            pivot: Vec3::new(0.24, 0.85, 0.03),
            length: 0.05,
            height: 0.025,
            thickness: 0.003,
            inactive_angle_rad: 0.0,
            active_angle_rad: 0.45,
            transition_ms: 25.0,
            material_id: "mat_metal".into(),
            coil_id: "coil_diverter_1".into(),
            switch_id: Some("sw_diverter_1".into()),
        },
        MechanismDef::CaptiveBall {
            id: "captive_lane".into(),
            mode: CaptiveBallMode::Lane {
                start: Vec3::new(0.22, 0.46, BALL_RADIUS_M),
                end: Vec3::new(0.22, 0.54, BALL_RADIUS_M),
            },
            ball_radius: BALL_RADIUS_M,
            ball_mass: 0.080,
            restitution: 0.90,
            material_id: "mat_metal".into(),
            switch_id: Some("sw_captive_1".into()),
        },
        MechanismDef::Plunger {
            id: "plunger_main".into(),
            pos: Vec3::new(0.492, 0.06, BALL_RADIUS_M),
            dir: Vec3::UNIT_Y,
            max_pull_m: 0.075,
            spring_k: 950.0,
            tip_mass: 0.045,
            tip_radius: 0.009,
            damping: 0.5,
            noise_std: 0.01,
            material_id: "mat_rubber".into(),
            shooter_lane_switch_id: Some("sw_shooter_lane".into()),
            auto_plunge_coil_id: Some("coil_auto_plunge".into()),
        },
        MechanismDef::Trough {
            id: "trough_main".into(),
            capacity: 6,
            drain_zone_min: Vec3::new(0.10, -0.05, -0.02),
            drain_zone_max: Vec3::new(0.38, 0.03, 0.05),
            eject_pos: Vec3::new(0.492, 0.09, BALL_RADIUS_M),
            eject_vel: Vec3::new(0.0, 0.4, 0.0),
            eject_coil_id: "coil_trough_eject".into(),
            jam_switch_id: Some("sw_trough_jam".into()),
            slot_switch_ids: vec!["sw_trough_1".into()],
        },
        MechanismDef::Magnet {
            id: "magnet_center".into(),
            pos: Vec3::new(0.25, 0.48, 0.0),
            radius: 0.05,
            max_force: 10.0,
            falloff_power: 2.0,
            coil_id: "coil_magnet_1".into(),
            hold_center: true,
        },
    ];

    let mut min_comp = BTreeMap::new();
    min_comp.insert("mode_alpha".into(), 1);

    let mut expected_counters = BTreeMap::new();
    expected_counters.insert("target_hp".into(), 80.0);

    let rules = RulesDef {
        general: GeneralRulesSettings::default(),
        presets: vec![
            RulePresetDef {
                id: "factory".into(),
                name: "Factory Default".into(),
                is_tournament: false,
                overrides: PresetOverrides::default(),
            },
            RulePresetDef {
                id: "tournament".into(),
                name: "Tournament".into(),
                is_tournament: true,
                overrides: PresetOverrides {
                    balls_per_game: Some(3),
                    ball_save_s: Some(4.0),
                    extra_balls_enabled: Some(false),
                    tilt_warnings: Some(2),
                    match_feature_enabled: Some(false),
                },
            },
        ],
        multipliers: vec![MultiplierDef {
            id: "mult_playfield".into(),
            name: "Playfield Multiplier".into(),
            initial_value: 2.0,
            min_value: 1.0,
            max_value: 10.0,
            permanent_persistent_across_balls: false,
            reset_on_ball_end: true,
            reset_on_mode_fail: false,
            temporary_duration_s: Some(15.0),
            excluded_modes: vec!["mode_wizard".into()],
            excluded_scoring_tags: vec!["bonus".into()],
        }],
        switch_events: vec![SwitchEventMapping {
            switch_id: "sw_standup_1".into(),
            on_close: true,
            on_open: false,
            event_name: "ev_standup_hit".into(),
            min_interval_ms: 50.0,
        }],
        shots: vec![ShotDef {
            id: "shot_ramp".into(),
            name: "Main Ramp".into(),
            switches: vec!["sw_ramp_entry".into()],
            window_s: Some(1.5),
            cancel_switches: Vec::new(),
            event_name: "ev_ramp_shot".into(),
            tags: vec!["ramp".into()],
        }],
        sequences: vec![SequenceDef {
            id: "seq_combo".into(),
            name: "Two-Shot Combo".into(),
            steps: vec!["ev_standup_hit".into(), "ev_ramp_shot".into()],
            window_s: Some(4.0),
            reset_on_miss: true,
            event_name: "ev_combo_complete".into(),
        }],
        modes: vec![ModeDef {
            id: "mode_alpha".into(),
            name: "Alpha Hunt".into(),
            priority: 100,
            start_events: vec!["ev_combo_complete".into()],
            stop_events: vec!["ev_alpha_expired".into()],
            block_events: vec!["ev_low_priority_spinner".into()],
            persist_per_player: true,
            timers: vec![TimerDef {
                id: "t_alpha".into(),
                duration_s: 30.0,
                start_on_mode_start: true,
                tick_event: None,
                expire_event: "ev_alpha_expired".into(),
                reset_events: vec!["ev_ramp_shot".into()],
            }],
            counters: vec![CounterDef {
                id: "target_hp".into(),
                initial: 100.0,
                min: 0.0,
                max: 100.0,
                drain_per_sec: None,
                regen_per_sec: Some(2.5),
                persist_per_player: false,
                on_zero_event: Some("ev_target_defeated".into()),
                on_max_event: None,
            }],
            state_machines: vec![StateMachineDef {
                id: "sm_phase".into(),
                initial_state: "ready".into(),
                states: vec!["ready".into(), "lit".into(), "done".into()],
                transitions: vec![StateTransitionDef {
                    from: "ready".into(),
                    event: "ev_ramp_shot".into(),
                    condition: Some(RuleCondition::ModeActive {
                        mode_id: "mode_alpha".into(),
                    }),
                    to: "lit".into(),
                    actions: vec![RuleAction::AddCounter {
                        counter_id: "target_hp".into(),
                        delta: -20.0,
                    }],
                }],
            }],
            rules: vec![RuleBindingDef {
                on_event: "ev_target_defeated".into(),
                condition: None,
                actions: vec![
                    RuleAction::SetFlag {
                        flag: "alpha_complete".into(),
                        value: true,
                    },
                    RuleAction::StartLightShow {
                        show_id: "show_victory".into(),
                    },
                ],
                consume_event: true,
            }],
            scoring: vec![ScoreRuleDef {
                on_event: "ev_ramp_shot".into(),
                base_points: 250_000,
                multiplier_ids: vec!["mult_playfield".into()],
                counter_bonus_id: None,
                counter_bonus_points: 0,
                tags: vec!["ramp".into()],
            }],
            light_shows: vec![ModeLightShowBinding {
                show_id: "show_victory".into(),
                on_event: Some("ev_target_defeated".into()),
                while_active: false,
            }],
            script: None,
        }],
        light_shows: vec![LightShowDef {
            id: "show_victory".into(),
            duration_s: 1.0,
            looping: false,
            priority: 50,
            steps: vec![LightShowStep {
                time_s: 0.0,
                lamps: vec![LampStateTarget {
                    lamp_id: "lamp_center_arrow".into(),
                    color: [1.0, 0.8, 0.1],
                    intensity: 1.0,
                    fade_ms: 50.0,
                }],
            }],
        }],
        multiballs: vec![MultiballDef {
            id: "mb_main".into(),
            name: "Showcase Multiball".into(),
            start_events: vec!["ev_target_defeated".into()],
            ball_count: 3,
            ball_save_s: 15.0,
            add_a_ball_events: vec!["ev_extra_mb_ball".into()],
            end_at_ball_count: 1,
            end_event: Some("ev_mb_ended".into()),
            auto_launch_delay_ms: 500.0,
        }],
        flip_lock: Some(FlipLockConfig {
            enabled: true,
            mechanism_id: "flipper_left".into(),
            trigger_input: "ActionButton".into(),
            max_hold_s: 20.0,
            cooldown_s: 2.0,
            require_ball_in_zone: false,
            active_event: Some("ev_fliplock_on".into()),
            release_event: Some("ev_fliplock_off".into()),
        }),
        video_modes: vec![VideoModeConfig {
            id: "vm_target_gallery".into(),
            title: "Target Gallery".into(),
            start_events: vec!["ev_start_video".into()],
            duration_s: 25.0,
            lanes_or_width: 5,
            points_per_hit: 100_000,
            completion_bonus: 1_000_000,
            pause_physical_coils: true,
            end_event: "ev_video_done".into(),
        }],
        wizard_requirements: vec![WizardRequirementDef {
            id: "wiz_finale".into(),
            name: "Grand Finale".into(),
            required_events_or_flags: vec!["alpha_complete".into()],
            min_completions: min_comp,
            unlock_event: "ev_wizard_ready".into(),
            mode_id: Some("mode_wizard".into()),
        }],
        workshop_drills: vec![WorkshopDrillDef {
            id: "drill_cradle".into(),
            name: "Left Flipper Cradle".into(),
            technique: DrillTechnique::Cradle,
            description: "Hold the ball steady on the raised left flipper.".into(),
            ball_spawn_pos: Vec3::new(0.16, 0.30, BALL_RADIUS_M),
            ball_spawn_vel: Vec3::new(0.0, -0.8, 0.0),
            ball_spawn_omega: Vec3::ZERO,
            target_zone_min: Some(Vec3::new(0.13, 0.09, 0.0)),
            target_zone_max: Some(Vec3::new(0.22, 0.16, 0.04)),
            max_exit_speed_mps: Some(0.05),
            required_hold_s: 1.5,
            timeout_s: 8.0,
            success_switch_ids: Vec::new(),
        }],
        scenarios: vec![ScenarioDef {
            id: "sc_combo_alpha".into(),
            name: "Combo Starts Alpha Mode".into(),
            tournament: false,
            num_players: 1,
            steps: vec![
                ScenarioStep {
                    dt_ms: 100,
                    action: ScenarioAction::Switch {
                        switch_id: "sw_standup_1".into(),
                        closed: true,
                    },
                },
                ScenarioStep {
                    dt_ms: 200,
                    action: ScenarioAction::Switch {
                        switch_id: "sw_ramp_entry".into(),
                        closed: true,
                    },
                },
            ],
            expectations: ScenarioExpectations {
                min_score: Some(250_000),
                exact_score: None,
                active_modes: vec!["mode_alpha".into()],
                inactive_modes: Vec::new(),
                flags_set: Vec::new(),
                counters: expected_counters,
                balls_in_play: Some(1),
                current_ball: Some(1),
                current_player: Some(1),
            },
        }],
    };

    TablePackage {
        schema_version: CURRENT_SCHEMA_VERSION,
        meta: TableMeta {
            id: "showcase_demo".into(),
            name: "Showcase Pinball".into(),
            version: "1.0.0".into(),
            description: "Original public showcase table".into(),
            is_showcase: true,
            author: "Pinball Sim Contributors".into(),
            reference_code_version: "1.0".into(),
            legal_notice: "Original work; zero third-party IP.".into(),
        },
        dimensions: Dimensions {
            width: STANDARD_WIDTH_M,
            length: STANDARD_LENGTH_M,
            slope_deg: 6.5,
            glass_height: 0.165,
            playfield_z: 0.0,
            height_map: Some(HeightMap {
                origin_x: 0.0,
                origin_y: 0.0,
                cell_size_x: 0.1,
                cell_size_y: 0.1,
                cols: 2,
                rows: 2,
                heights_m: vec![0.0, 0.001, -0.001, 0.0],
            }),
        },
        materials,
        colliders,
        mechanisms,
        wiring,
        rules,
        calibration: Some(CalibrationRecord {
            calibrated_at: "2026-12-08T00:00:00Z".into(),
            source_sha256: "deadbeef".into(),
            rubber_state: "new".into(),
            wax_level: 0.5,
            params: CalibrationParams::default(),
        }),
        assets: Some(TableAssetsDef {
            audio_cues: vec![pinball_schema::table::AudioCueDef {
                id: "cue_start".into(),
                path: "audio/start.ogg".into(),
                channel: AudioChannel::Music,
                gain: 0.8,
            }],
            playfield_texture: Some("textures/playfield.png".into()),
            backglass_texture: None,
        }),
    }
}

#[test]
fn canonical_constants_and_coordinate_mapping() {
    assert!(approx_eq(DT_SECONDS, 0.0001, 1e-12));
    assert_eq!(DT_MICROSECONDS, 100);
    assert!(approx_eq(BALL_INERTIA_KG_M2, 5.832e-6, 1e-12));

    let g = gravity_for_slope_deg(6.5);
    assert!(approx_eq(g.x, 0.0, 1e-12));
    assert!(g.y < -1.10 && g.y > -1.12);
    assert!(g.z < -9.70 && g.z > -9.76);
    assert!(approx_eq(g.norm(), 9.80665, 1e-9));

    let p = Vec3::new(0.20, 0.75, 0.0135);
    let p3d = playfield_to_3d(p, STANDARD_WIDTH_M, STANDARD_LENGTH_M);
    let back = three_d_to_playfield(p3d, STANDARD_WIDTH_M, STANDARD_LENGTH_M);
    assert!(p.distance(back) < 1e-12);
}

#[test]
fn math_vec3_and_quat_operations_and_serde() {
    let a = Vec3::new(1.0, 2.0, 3.0);
    let b = Vec3::new(-4.0, 5.0, 6.0);
    assert!(approx_eq(a.dot(b), -4.0 + 10.0 + 18.0, 1e-12));
    let c = a.cross(b);
    assert!(approx_eq(c.dot(a), 0.0, 1e-12));
    assert!(approx_eq(c.dot(b), 0.0, 1e-12));

    let q = Quat::from_axis_angle(Vec3::UNIT_Z, FRAC_PI_2);
    let rotated = q.rotate_vec3(Vec3::UNIT_X);
    assert!(rotated.distance(Vec3::UNIT_Y) < 1e-12);

    let q_small = Quat::from_scaled_axis(Vec3::new(0.0, 0.0, 1e-6));
    assert!(approx_eq(q_small.norm(), 1.0, 1e-12));

    // Array and object deserialization compatibility
    let from_arr: Vec3 = serde_json::from_str("[0.1, 0.2, 0.3]").unwrap();
    let from_obj: Vec3 = serde_json::from_str(r#"{"x":0.1,"y":0.2,"z":0.3}"#).unwrap();
    assert_eq!(from_arr, from_obj);

    let q_arr: Quat = serde_json::from_str("[0.0, 0.0, 0.0, 1.0]").unwrap();
    assert_eq!(q_arr, Quat::IDENTITY);
}

#[test]
fn table_package_roundtrip_and_validation() {
    let table = build_full_sample_table();
    table.validate().expect("sample table should validate");
    assert_eq!(table.mechanisms.len(), 17);
    assert_eq!(table.colliders.len(), 7);

    let hm = table.dimensions.height_map.as_ref().unwrap();
    assert!(approx_eq(hm.sample(0.05, 0.05), 0.0, 1e-9));
    assert!(approx_eq(hm.sample(0.10, 0.00), 0.001, 1e-9));

    let json = table.to_bundle_json().unwrap();
    let decoded = TablePackage::from_json_str(&json).unwrap();
    assert_eq!(table, decoded);
}

#[test]
fn table_migration_and_validation_errors() {
    let mut bad_ver = build_full_sample_table();
    bad_ver.schema_version = 999;
    let err = bad_ver.migrate_to_latest().unwrap_err();
    assert!(matches!(
        err,
        SchemaError::UnsupportedSchemaVersion { found: 999, .. }
    ));

    let mut bad_ref = build_full_sample_table();
    bad_ref.colliders[0].material_id = "missing_mat".into();
    assert!(bad_ref.validate().is_err());

    let mut dup_mech = build_full_sample_table();
    dup_mech.mechanisms.push(dup_mech.mechanisms[0].clone());
    assert!(dup_mech.validate().is_err());
}

#[test]
fn load_from_dir_single_and_modular_manifests() {
    let table = build_full_sample_table();
    let base = std::env::temp_dir().join(format!(
        "pinball_schema_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);

    // 1. Single-file bundle.json
    let bundle_dir = base.join("bundle_only");
    std::fs::create_dir_all(&bundle_dir).unwrap();
    std::fs::write(
        bundle_dir.join("bundle.json"),
        table.to_bundle_json().unwrap(),
    )
    .unwrap();
    let loaded_bundle = TablePackage::load_from_dir(&bundle_dir).unwrap();
    assert_eq!(loaded_bundle, table);

    // 2. Modular split manifest (table.json -> geometry.json, mechanisms.json, wiring.json, rules.json)
    let mod_dir = base.join("modular");
    std::fs::create_dir_all(&mod_dir).unwrap();
    let manifest_json = serde_json::json!({
        "schema_version": CURRENT_SCHEMA_VERSION,
        "meta": table.meta,
        "calibration": table.calibration,
        "assets": table.assets,
        "files": {
            "geometry": "geometry.json",
            "mechanisms": "mechanisms.json",
            "wiring": "wiring.json",
            "rules": "rules.json"
        }
    });
    let geom_json = serde_json::json!({
        "dimensions": table.dimensions,
        "materials": table.materials,
        "colliders": table.colliders
    });
    std::fs::write(
        mod_dir.join("table.json"),
        serde_json::to_string_pretty(&manifest_json).unwrap(),
    )
    .unwrap();
    std::fs::write(
        mod_dir.join("geometry.json"),
        serde_json::to_string_pretty(&geom_json).unwrap(),
    )
    .unwrap();
    std::fs::write(
        mod_dir.join("mechanisms.json"),
        serde_json::to_string_pretty(&table.mechanisms).unwrap(),
    )
    .unwrap();
    std::fs::write(
        mod_dir.join("wiring.json"),
        serde_json::to_string_pretty(&table.wiring).unwrap(),
    )
    .unwrap();
    std::fs::write(
        mod_dir.join("rules.json"),
        serde_json::to_string_pretty(&table.rules).unwrap(),
    )
    .unwrap();

    let loaded_mod = TablePackage::load_from_dir(&mod_dir).unwrap();
    loaded_mod.validate().unwrap();
    assert_eq!(loaded_mod, table);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn frozen_eval_trajectory_cli_contract() {
    let params_json = r#"{
        "slope_deg": 6.5,
        "playfield_mu": 0.14,
        "rolling_resistance": 0.003,
        "rubber_e0": 0.72,
        "rubber_k": 0.14,
        "flipper_force_scale": 1.0
    }"#;
    let params: CalibrationParams = serde_json::from_str(params_json).unwrap();
    assert!(approx_eq(params.slope_deg, 6.5, 1e-12));

    let shots_json = r#"{
        "seed": 42,
        "shots": [{
            "id": "s1",
            "initial_pos": [0.25, 0.30, 0.0135],
            "initial_vel": [0.5, 2.4, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.8,
            "sample_hz": 240,
            "inputs": []
        }]
    }"#;
    let req: EvalTrajectoryRequest = serde_json::from_str(shots_json).unwrap();
    assert_eq!(req.seed, 42);
    assert_eq!(req.shots[0].initial_pos, Vec3::new(0.25, 0.30, 0.0135));

    let res = EvalTrajectoryResult {
        shots: vec![EvalShotResult {
            id: "s1".into(),
            samples: vec![TrajectorySample {
                t: 0.0,
                pos: Vec3::new(0.25, 0.30, 0.0135),
                vel: Vec3::new(0.5, 2.4, 0.0),
            }],
            switches: vec![EvalSwitchHit {
                t_us: 10_000,
                switch_id: "sw_standup_1".into(),
            }],
        }],
    };
    let val = serde_json::to_value(&res).unwrap();
    assert!(val["shots"][0]["samples"][0]["pos"].is_array());
    assert!(val["shots"][0]["samples"][0]["vel"].is_array());

    // Confirm round-trip of EvalShotSpec keeps arrays in serialized JSON
    let req_val = serde_json::to_value(&EvalTrajectoryRequest {
        seed: 42,
        shots: vec![EvalShotSpec {
            id: "s1".into(),
            initial_pos: Vec3::new(0.1, 0.2, 0.0135),
            initial_vel: Vec3::new(0.0, 1.0, 0.0),
            initial_omega: Vec3::ZERO,
            duration_s: 0.5,
            sample_hz: 240.0,
            inputs: vec![],
        }],
    })
    .unwrap();
    assert!(req_val["shots"][0]["initial_pos"].is_array());
}

#[test]
fn state_hardware_and_replay_roundtrip() {
    let cmd = HardwareCommand::CoilPulse {
        coil_id: "coil_flip_l".into(),
        duration_ms: 35.0,
        power: 1.0,
    };
    let cmd_rt: HardwareCommand =
        serde_json::from_str(&serde_json::to_string(&cmd).unwrap()).unwrap();
    assert_eq!(cmd, cmd_rt);

    let sim_cmd = SimCommand::PlaceBall {
        ball_index: Some(0),
        pos: Vec3::new(0.25, 0.40, BALL_RADIUS_M),
        vel: Vec3::new(0.0, -1.5, 0.0),
        omega: Vec3::ZERO,
    };
    let sim_cmd_rt: SimCommand =
        serde_json::from_str(&serde_json::to_string(&sim_cmd).unwrap()).unwrap();
    assert_eq!(sim_cmd, sim_cmd_rt);

    let snap = FrameSnapshot {
        tick: 100,
        time_us: 10_000,
        interp_alpha: 0.5,
        balls: vec![BallSnapshot {
            id: 1,
            pos: Vec3::new(0.25, 0.50, BALL_RADIUS_M),
            vel: Vec3::new(0.0, 1.0, 0.0),
            orientation: Quat::IDENTITY,
            omega: Vec3::ZERO,
            radius: BALL_RADIUS_M,
            in_play: true,
            slip_speed: 0.1,
        }],
        flippers: vec![FlipperSnapshot {
            id: "flipper_left".into(),
            angle_rad: 0.2,
            angular_vel: 10.0,
            active: true,
            eos_tripped: false,
            flip_lock_remaining_s: 0.0,
        }],
        mechanisms: vec![MechanismSnapshot {
            id: "motor_target".into(),
            kind: "MotorizedTarget".into(),
            position: 0.5,
            pos_3d: Some(Vec3::new(0.25, 0.50, 0.0)),
            angle_rad: 0.0,
            velocity: 0.1,
            active: true,
            jammed: false,
        }],
        lamps: vec![LampSnapshot {
            id: "lamp_center_arrow".into(),
            color: [1.0, 1.0, 1.0],
            intensity: 0.9,
        }],
        switches: vec![SwitchSnapshot {
            id: "sw_standup_1".into(),
            closed: true,
            last_change_us: 9_900,
        }],
        cabinet: Default::default(),
        lcd: LcdSnapshot {
            game_state: GamePhase::InProgress,
            current_player: 1,
            num_players: 2,
            current_ball: 1,
            balls_per_game: 3,
            scores: vec![125_000, 0],
            active_modes: vec!["mode_alpha".into()],
            ..Default::default()
        },
        debug: Default::default(),
        audio_events: vec![AudioEvent {
            kind: AudioEventKind::Impact,
            surface: Some(SurfaceKind::Rubber),
            pos: Vec3::new(0.1, 0.2, 0.0135),
            impulse: 0.15,
            speed: 2.0,
            cue_id: None,
            channel: AudioChannel::Mechanical,
        }],
        workshop: Some(WorkshopSnapshot {
            drill_id: "drill_cradle".into(),
            attempts: 3,
            successes: 2,
            success_rate: 2.0 / 3.0,
            status: DrillStatus::Running,
            message: "Keep holding".into(),
        }),
        replay_state: ReplayStatus::Recording { event_count: 1 },
        fault_alerts: Vec::new(),
        paused: false,
        slow_mo_scale: 1.0,
        state_hash: 0xCAFE_BABE,
    };
    let snap_rt: FrameSnapshot =
        serde_json::from_str(&serde_json::to_string(&snap).unwrap()).unwrap();
    assert_eq!(snap, snap_rt);

    let replay = ReplayLog {
        schema_version: CURRENT_SCHEMA_VERSION,
        table_id: "showcase_demo".into(),
        seed: 12345,
        tuning: MachineTuning::default(),
        tournament: true,
        num_players: 2,
        inputs: vec![
            TimestampedInput {
                tick: 10,
                time_us: 1000,
                input: InputEvent::Start,
            },
            TimestampedInput {
                tick: 500,
                time_us: 50_000,
                input: InputEvent::LeftFlipper(true),
            },
            TimestampedInput {
                tick: 600,
                time_us: 60_000,
                input: InputEvent::Nudge { fx: 1.2, fy: 0.4 },
            },
        ],
        final_state_hash: 0xDEAD_BEEF,
    };
    let replay_rt = ReplayLog::from_json_str(&replay.to_json_string().unwrap()).unwrap();
    assert_eq!(replay, replay_rt);

    let sw = SwitchEvent {
        tick: 42,
        time_us: 4200,
        switch_id: "sw_standup_1".into(),
        closed: true,
    };
    assert_eq!(sw.tick * DT_MICROSECONDS, sw.time_us);
}
