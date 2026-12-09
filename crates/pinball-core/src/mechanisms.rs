use crate::collision::{
    swept_sphere_intersects_segment, swept_sphere_vs_box, swept_sphere_vs_capsule,
    swept_sphere_vs_cylinder, swept_sphere_vs_flipper, swept_sphere_vs_moving_box,
};
use crate::contact::{
    BallState, ContactSource, ContactTarget, RotationalMechKind, RuntimeMaterial,
};
use crate::hardware::VirtualHardware;
use crate::rng::Xoshiro256PlusPlus;
use pinball_schema::{
    AudioChannel, AudioEvent, AudioEventKind, CaptiveBallMode, FaultAlert, FlipperButtonBinding,
    FlipperSide, FlipperSnapshot, KickerKind, MechanismDef, MechanismSnapshot, Quat, Vec3,
    BALL_RADIUS_M, DT_MICROSECONDS, GRAVITY_MPS2,
};

#[derive(Debug, Clone)]
pub struct FlipperRuntime {
    pub id: String,
    pub side: FlipperSide,
    pub pivot: Vec3,
    pub length: f64,
    pub base_radius: f64,
    pub tip_radius: f64,
    pub height: f64,
    pub rest_angle_rad: f64,
    pub active_angle_rad: f64,
    pub inertia: f64,
    pub max_torque: f64,
    pub torque_curve: Vec<[f64; 2]>,
    pub return_spring_k: f64,
    pub damping: f64,
    pub stop_restitution: f64,
    pub stop_stiffness: f64,
    pub eos_angle_fraction: f64,
    pub material_idx: usize,
    pub coil_idx: Option<usize>,
    pub eos_switch_idx: Option<usize>,
    pub button_input: FlipperButtonBinding,
    pub hold_lock_max_s: Option<f64>,

    // Dynamic state
    pub angle_rad: f64,
    pub prev_angle_rad: f64,
    pub angular_vel: f64,
    pub coil_current: f64,
    pub energized: bool,
    pub eos_tripped: bool,
    pub button_pressed: bool,
    pub prev_button_pressed: bool,
    pub flip_lock_remaining_s: f64,
}

impl FlipperRuntime {
    #[inline]
    pub fn stroke_dir(&self) -> f64 {
        if self.active_angle_rad >= self.rest_angle_rad {
            1.0
        } else {
            -1.0
        }
    }

    #[inline]
    pub fn stroke_fraction(&self) -> f64 {
        let span = self.active_angle_rad - self.rest_angle_rad;
        if span.abs() < 1e-9 {
            0.0
        } else {
            ((self.angle_rad - self.rest_angle_rad) / span).clamp(0.0, 1.0)
        }
    }

    fn eval_torque_curve(&self, s: f64) -> f64 {
        if self.torque_curve.is_empty() {
            return 1.0;
        }
        let s = s.clamp(0.0, 1.0);
        if s <= self.torque_curve[0][0] {
            return self.torque_curve[0][1];
        }
        for w in self.torque_curve.windows(2) {
            let s0 = w[0][0];
            let s1 = w[1][0];
            if s <= s1 {
                let t = if (s1 - s0).abs() > 1e-9 {
                    (s - s0) / (s1 - s0)
                } else {
                    0.0
                };
                return w[0][1] + (w[1][1] - w[0][1]) * t;
            }
        }
        self.torque_curve.last().map_or(1.0, |p| p[1])
    }

    pub fn step(
        &mut self,
        dt: f64,
        flipper_power: f64,
        tilted: bool,
        hw: &mut VirtualHardware,
        tick: u64,
    ) {
        self.prev_angle_rad = self.angle_rad;

        if self.flip_lock_remaining_s > 0.0 {
            self.flip_lock_remaining_s = (self.flip_lock_remaining_s - dt).max(0.0);
        }

        let local_allowed = hw.flippers_enabled && !tilted;
        let local_pressed = local_allowed && self.button_pressed;

        // Edge-trigger local hardware coil pulse & EOS -> PWM hold transition (LM-3, MC-3)
        if let Some(c_idx) = self.coil_idx {
            if local_pressed && !self.prev_button_pressed {
                hw.fire_coil_idx(c_idx, None, 1.0, self.pivot);
                if let Some(hold_pwm) = hw.coil(c_idx).map(|c| c.def.hold_pwm) {
                    hw.hold_coil_idx(c_idx, hold_pwm);
                }
            } else if !local_pressed && self.prev_button_pressed && self.flip_lock_remaining_s <= 0.0
            {
                hw.release_coil_idx(c_idx);
            }
        }
        self.prev_button_pressed = local_pressed;

        let dir = self.stroke_dir();
        let s = self.stroke_fraction();
        let prev_eos = self.eos_tripped;
        self.eos_tripped = s >= self.eos_angle_fraction;

        if self.eos_tripped && !prev_eos && local_pressed {
            if let Some(c_idx) = self.coil_idx {
                hw.end_coil_pulse_idx(c_idx);
                if let Some(hold_pwm) = hw.coil(c_idx).map(|c| c.def.hold_pwm) {
                    hw.hold_coil_idx(c_idx, hold_pwm);
                }
            }
        }

        if let Some(sw_idx) = self.eos_switch_idx {
            hw.set_raw_switch(sw_idx, self.eos_tripped);
        }

        let (coil_energized, coil_pulsing, coil_hold_pwm, coil_pulse_power) =
            if let Some(c_idx) = self.coil_idx {
                if let Some(c) = hw.coil(c_idx) {
                    (
                        c.is_energized(),
                        c.is_pulsing(),
                        c.hold_pwm.max(c.def.hold_pwm),
                        c.pulse_power,
                    )
                } else {
                    (false, false, 0.18, 0.0)
                }
            } else {
                (false, false, 0.18, 0.0)
            };

        self.energized =
            local_pressed || (hw.flippers_enabled && !tilted && coil_energized);

        // Solenoid electrical rise/fall time constant (~4 ms L/R)
        let target_current = if self.energized { 1.0 } else { 0.0 };
        let tau_lr = if self.energized { 0.004 } else { 0.002 };
        self.coil_current += (target_current - self.coil_current) * (1.0 - (-dt / tau_lr).exp());

        let curve_mult = self.eval_torque_curve(s);
        let tau_coil = if self.energized {
            if !self.eos_tripped || (coil_pulsing && s < self.eos_angle_fraction) {
                let pwr = if local_pressed {
                    1.0_f64.max(coil_pulse_power)
                } else {
                    coil_pulse_power.max(0.8)
                };
                dir * self.coil_current * self.max_torque * curve_mult * flipper_power * pwr
            } else {
                // EOS PWM hold: magnetic reluctance seating amplification near zero air gap (MC-3)
                let seat_start = (self.eos_angle_fraction - 0.15).max(0.0);
                let seat_t = ((s - seat_start) / (1.0 - seat_start).max(1e-6)).clamp(0.0, 1.0);
                let reluctance_boost = 1.0 + 4.8 * seat_t;
                let hold_eff = (coil_hold_pwm.max(0.18) * reluctance_boost).min(1.15);
                dir * self.coil_current * self.max_torque * curve_mult * flipper_power * hold_eff
            }
        } else {
            0.0
        };

        let tau_spring = -self.return_spring_k * (self.angle_rad - self.rest_angle_rad);
        let tau_damp = -self.damping * self.angular_vel;
        let alpha = (tau_coil + tau_spring + tau_damp) / self.inertia.max(1e-7);

        self.angular_vel += alpha * dt;
        self.angle_rad += self.angular_vel * dt;

        // End-stop rubber limits (MC-4)
        let min_a = self.rest_angle_rad.min(self.active_angle_rad);
        let max_a = self.rest_angle_rad.max(self.active_angle_rad);
        if self.angle_rad <= min_a {
            self.angle_rad = min_a;
            if self.angular_vel < 0.0 {
                let bounced = -self.angular_vel * self.stop_restitution;
                self.angular_vel = if bounced < 0.15 { 0.0 } else { bounced };
            }
        } else if self.angle_rad >= max_a {
            self.angle_rad = max_a;
            if self.angular_vel > 0.0 {
                let bounced = -self.angular_vel * self.stop_restitution;
                self.angular_vel = if bounced.abs() < 0.15 { 0.0 } else { bounced };
            }
        }
        let _ = tick;
    }

    pub fn snapshot(&self, interp_alpha: f64) -> FlipperSnapshot {
        let a = interp_alpha.clamp(0.0, 1.0);
        FlipperSnapshot {
            id: self.id.clone(),
            angle_rad: self.prev_angle_rad + (self.angle_rad - self.prev_angle_rad) * a,
            angular_vel: self.angular_vel,
            active: self.energized,
            eos_tripped: self.eos_tripped,
            flip_lock_remaining_s: self.flip_lock_remaining_s,
        }
    }
}

#[derive(Debug, Clone)]
pub enum MechanismKind {
    Slingshot {
        vertices: [Vec3; 3],
        kick_dir: Vec3,
        post_radius: f64,
        height: f64,
        deflection_threshold_m: f64,
        kick_impulse: f64,
        switch_delay_ms: f64,
        dispersion_rad: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        coil_idx: Option<usize>,
        pending_kick_s: Option<f64>,
        cooldown_s: f64,
        active_flash_s: f64,
    },
    PopBumper {
        center: Vec3,
        radius: f64,
        height: f64,
        impulse_min: f64,
        impulse_max: f64,
        dispersion_rad: f64,
        impulse_threshold: f64,
        cooldown_ms: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        coil_idx: Option<usize>,
        cooldown_s: f64,
        skirt_offset: f64,
    },
    Kicker {
        pos: Vec3,
        capture_radius: f64,
        max_capture_speed: Option<f64>,
        hold_ms: f64,
        eject_vel: Vec3,
        dispersion_rad: f64,
        eject_speed_jitter: f64,
        kind: KickerKind,
        switch_idx: Option<usize>,
        coil_idx: Option<usize>,
        captured_ball: Option<usize>,
        hold_elapsed_s: f64,
        eject_cooldown_s: f64,
    },
    DropPost {
        pos: Vec3,
        radius: f64,
        height: f64,
        travel_speed_mps: f64,
        material_idx: usize,
        coil_idx: Option<usize>,
        up_switch_idx: Option<usize>,
        down_switch_idx: Option<usize>,
        target_up: bool,
        extension: f64,
        prev_extension: f64,
    },
    StandupTarget {
        pos: Vec3,
        normal: Vec3,
        width: f64,
        height: f64,
        thickness: f64,
        impulse_threshold: f64,
        flex_stiffness: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        flex_offset: f64,
        flex_vel: f64,
    },
    DropTarget {
        pos: Vec3,
        normal: Vec3,
        width: f64,
        height: f64,
        thickness: f64,
        impulse_threshold: f64,
        bank_id: Option<String>,
        material_idx: usize,
        switch_idx: Option<usize>,
        reset_coil_idx: Option<usize>,
        dropped: bool,
        height_frac: f64,
        prev_height_frac: f64,
    },
    OpticalTarget {
        base_start: Vec3,
        base_end: Vec3,
        beam_start: Vec3,
        beam_end: Vec3,
        beam_radius: f64,
        rotation_speed_rad_s: f64,
        pivot: Option<Vec3>,
        collider_radius: Option<f64>,
        material_idx: Option<usize>,
        switch_idx: Option<usize>,
        angle_rad: f64,
        prev_angle_rad: f64,
    },
    MotorizedTarget {
        path: Vec<Vec3>,
        axis: Vec3,
        half_extents: Vec3,
        speed_mps: f64,
        accel_mps2: f64,
        jam_force_threshold: f64,
        material_idx: usize,
        motor_idx: Option<usize>,
        low_switch_idx: Option<usize>,
        high_switch_idx: Option<usize>,
        hit_switch_idx: Option<usize>,
        u: f64,
        prev_u: f64,
        speed_u: f64,
        center: Vec3,
        prev_center: Vec3,
        vel_3d: Vec3,
        jammed: bool,
        stall_accum_s: f64,
        blocked_impulse_accum: f64,
        max_blocked_pen: f64,
        last_target_u: f64,
    },
    VerticalSpinner {
        pivot: Vec3,
        axis: Vec3,
        width: f64,
        height: f64,
        inertia: f64,
        pivot_friction: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        angle_rad: f64,
        prev_angle_rad: f64,
        angular_vel: f64,
        rev_accum_rad: f64,
    },
    HorizontalSpinner {
        center: Vec3,
        radius: f64,
        thickness: f64,
        inertia: f64,
        pivot_friction: f64,
        contact_mu: f64,
        ticks_per_rev: u32,
        material_idx: usize,
        switch_idx: Option<usize>,
        angle_rad: f64,
        prev_angle_rad: f64,
        angular_vel: f64,
        rev_accum_rad: f64,
    },
    OneWayGate {
        pivot: Vec3,
        width: f64,
        height: f64,
        allow_dir: Vec3,
        spring_k: f64,
        inertia: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        angle_rad: f64,
        prev_angle_rad: f64,
        angular_vel: f64,
    },
    Diverter {
        pivot: Vec3,
        length: f64,
        height: f64,
        thickness: f64,
        inactive_angle_rad: f64,
        active_angle_rad: f64,
        transition_ms: f64,
        material_idx: usize,
        coil_idx: Option<usize>,
        switch_idx: Option<usize>,
        angle_rad: f64,
        prev_angle_rad: f64,
        angular_vel: f64,
    },
    CaptiveBall {
        mode: CaptiveBallMode,
        ball_radius: f64,
        ball_mass: f64,
        restitution: f64,
        material_idx: usize,
        switch_idx: Option<usize>,
        // State along DOF: for Lane `pos_u` in [0, len], for Pendulum `pos_u` = angle_rad
        pos_u: f64,
        prev_pos_u: f64,
        vel_u: f64,
        center: Vec3,
        prev_center: Vec3,
        vel_3d: Vec3,
        dof_dir: Vec3,
    },
    Plunger {
        pos: Vec3,
        dir: Vec3,
        max_pull_m: f64,
        spring_k: f64,
        tip_mass: f64,
        tip_radius: f64,
        damping: f64,
        noise_std: f64,
        material_idx: usize,
        shooter_lane_switch_idx: Option<usize>,
        auto_plunge_coil_idx: Option<usize>,
        pull_m: f64,
        target_pull_m: f64,
        tip_disp_m: f64,
        prev_tip_disp_m: f64,
        tip_vel_mps: f64,
        released: bool,
    },
    Trough {
        capacity: u8,
        drain_zone_min: Vec3,
        drain_zone_max: Vec3,
        eject_pos: Vec3,
        eject_vel: Vec3,
        eject_coil_idx: Option<usize>,
        jam_switch_idx: Option<usize>,
        slot_switch_idxs: Vec<Option<usize>>,
        balls_in_trough: u8,
        eject_cooldown_s: f64,
    },
    Magnet {
        pos: Vec3,
        radius: f64,
        max_force: f64,
        falloff_power: f64,
        coil_idx: Option<usize>,
        hold_center: bool,
        active: bool,
    },
}

#[derive(Debug, Clone)]
pub struct MechanismRuntime {
    pub id: String,
    pub kind_label: &'static str,
    pub kind: MechanismKind,
}

impl MechanismRuntime {
    pub fn from_def(
        def: &MechanismDef,
        mat_lookup: &dyn Fn(&str) -> usize,
        hw: &VirtualHardware,
    ) -> Result<Self, FlipperRuntime> {
        match def {
            MechanismDef::Flipper {
                id,
                side,
                pivot,
                length,
                base_radius,
                tip_radius,
                height,
                rest_angle_rad,
                active_angle_rad,
                inertia,
                max_torque,
                torque_curve,
                return_spring_k,
                damping,
                stop_restitution,
                stop_stiffness,
                eos_angle_fraction,
                material_id,
                coil_id,
                eos_switch_id,
                button_input,
                hold_lock_max_s,
                ..
            } => Err(FlipperRuntime {
                id: id.clone(),
                side: *side,
                pivot: *pivot,
                length: *length,
                base_radius: *base_radius,
                tip_radius: *tip_radius,
                height: *height,
                rest_angle_rad: *rest_angle_rad,
                active_angle_rad: *active_angle_rad,
                inertia: *inertia,
                max_torque: *max_torque,
                torque_curve: torque_curve.clone(),
                return_spring_k: *return_spring_k,
                damping: *damping,
                stop_restitution: *stop_restitution,
                stop_stiffness: *stop_stiffness,
                eos_angle_fraction: *eos_angle_fraction,
                material_idx: mat_lookup(material_id),
                coil_idx: hw.coil_index(coil_id),
                eos_switch_idx: eos_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                button_input: *button_input,
                hold_lock_max_s: *hold_lock_max_s,
                angle_rad: *rest_angle_rad,
                prev_angle_rad: *rest_angle_rad,
                angular_vel: 0.0,
                coil_current: 0.0,
                energized: false,
                eos_tripped: false,
                button_pressed: false,
                prev_button_pressed: false,
                flip_lock_remaining_s: 0.0,
            }),
            MechanismDef::Slingshot {
                id,
                vertices,
                kick_dir,
                post_radius,
                height,
                deflection_threshold_m,
                kick_impulse,
                switch_delay_ms,
                dispersion_rad,
                material_id,
                switch_id,
                coil_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Slingshot",
                kind: MechanismKind::Slingshot {
                    vertices: *vertices,
                    kick_dir: kick_dir.normalize_or(Vec3::UNIT_Y),
                    post_radius: *post_radius,
                    height: *height,
                    deflection_threshold_m: *deflection_threshold_m,
                    kick_impulse: *kick_impulse,
                    switch_delay_ms: *switch_delay_ms,
                    dispersion_rad: *dispersion_rad,
                    material_idx: mat_lookup(material_id),
                    switch_idx: hw.switch_index(switch_id),
                    coil_idx: hw.coil_index(coil_id),
                    pending_kick_s: None,
                    cooldown_s: 0.0,
                    active_flash_s: 0.0,
                },
            }),
            MechanismDef::PopBumper {
                id,
                center,
                radius,
                height,
                impulse_min,
                impulse_max,
                dispersion_rad,
                impulse_threshold,
                cooldown_ms,
                material_id,
                switch_id,
                coil_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "PopBumper",
                kind: MechanismKind::PopBumper {
                    center: *center,
                    radius: *radius,
                    height: *height,
                    impulse_min: *impulse_min,
                    impulse_max: *impulse_max,
                    dispersion_rad: *dispersion_rad,
                    impulse_threshold: *impulse_threshold,
                    cooldown_ms: *cooldown_ms,
                    material_idx: mat_lookup(material_id),
                    switch_idx: hw.switch_index(switch_id),
                    coil_idx: hw.coil_index(coil_id),
                    cooldown_s: 0.0,
                    skirt_offset: 0.0,
                },
            }),
            MechanismDef::Kicker {
                id,
                pos,
                capture_radius,
                max_capture_speed,
                hold_ms,
                eject_vel,
                dispersion_rad,
                eject_speed_jitter,
                kind,
                switch_id,
                coil_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Kicker",
                kind: MechanismKind::Kicker {
                    pos: *pos,
                    capture_radius: *capture_radius,
                    max_capture_speed: *max_capture_speed,
                    hold_ms: *hold_ms,
                    eject_vel: *eject_vel,
                    dispersion_rad: *dispersion_rad,
                    eject_speed_jitter: *eject_speed_jitter,
                    kind: *kind,
                    switch_idx: hw.switch_index(switch_id),
                    coil_idx: hw.coil_index(coil_id),
                    captured_ball: None,
                    hold_elapsed_s: 0.0,
                    eject_cooldown_s: 0.0,
                },
            }),
            MechanismDef::DropPost {
                id,
                pos,
                radius,
                height,
                travel_speed_mps,
                initially_up,
                material_id,
                coil_id,
                up_switch_id,
                down_switch_id,
            } => {
                let ext = if *initially_up { 1.0 } else { 0.0 };
                Ok(Self {
                    id: id.clone(),
                    kind_label: "DropPost",
                    kind: MechanismKind::DropPost {
                        pos: *pos,
                        radius: *radius,
                        height: *height,
                        travel_speed_mps: *travel_speed_mps,
                        material_idx: mat_lookup(material_id),
                        coil_idx: hw.coil_index(coil_id),
                        up_switch_idx: up_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        down_switch_idx: down_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        target_up: *initially_up,
                        extension: ext,
                        prev_extension: ext,
                    },
                })
            }
            MechanismDef::StandupTarget {
                id,
                pos,
                normal,
                width,
                height,
                thickness,
                impulse_threshold,
                flex_stiffness,
                material_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "StandupTarget",
                kind: MechanismKind::StandupTarget {
                    pos: *pos,
                    normal: normal.normalize_or(Vec3::UNIT_Y),
                    width: *width,
                    height: *height,
                    thickness: *thickness,
                    impulse_threshold: *impulse_threshold,
                    flex_stiffness: if *flex_stiffness > 0.0 {
                        *flex_stiffness
                    } else {
                        1500.0
                    },
                    material_idx: mat_lookup(material_id),
                    switch_idx: hw.switch_index(switch_id),
                    flex_offset: 0.0,
                    flex_vel: 0.0,
                },
            }),
            MechanismDef::DropTarget {
                id,
                pos,
                normal,
                width,
                height,
                thickness,
                impulse_threshold,
                bank_id,
                initially_dropped,
                material_id,
                switch_id,
                reset_coil_id,
            } => {
                let hf = if *initially_dropped { 0.0 } else { 1.0 };
                Ok(Self {
                    id: id.clone(),
                    kind_label: "DropTarget",
                    kind: MechanismKind::DropTarget {
                        pos: *pos,
                        normal: normal.normalize_or(Vec3::UNIT_Y),
                        width: *width,
                        height: *height,
                        thickness: *thickness,
                        impulse_threshold: *impulse_threshold,
                        bank_id: bank_id.clone(),
                        material_idx: mat_lookup(material_id),
                        switch_idx: hw.switch_index(switch_id),
                        reset_coil_idx: hw.coil_index(reset_coil_id),
                        dropped: *initially_dropped,
                        height_frac: hf,
                        prev_height_frac: hf,
                    },
                })
            }
            MechanismDef::OpticalTarget {
                id,
                beam_start,
                beam_end,
                beam_radius,
                rotation_speed_rad_s,
                pivot,
                collider_radius,
                material_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "OpticalTarget",
                kind: MechanismKind::OpticalTarget {
                    base_start: *beam_start,
                    base_end: *beam_end,
                    beam_start: *beam_start,
                    beam_end: *beam_end,
                    beam_radius: beam_radius.max(0.001),
                    rotation_speed_rad_s: *rotation_speed_rad_s,
                    pivot: *pivot,
                    collider_radius: *collider_radius,
                    material_idx: material_id.as_deref().map(mat_lookup),
                    switch_idx: hw.switch_index(switch_id),
                    angle_rad: 0.0,
                    prev_angle_rad: 0.0,
                },
            }),
            MechanismDef::MotorizedTarget {
                id,
                path,
                axis,
                half_extents,
                speed_mps,
                accel_mps2,
                jam_force_threshold,
                initial_position,
                material_id,
                motor_id,
                low_switch_id,
                high_switch_id,
                hit_switch_id,
            } => {
                let u = initial_position.clamp(0.0, 1.0);
                let center = eval_path(path, *axis, u);
                Ok(Self {
                    id: id.clone(),
                    kind_label: "MotorizedTarget",
                    kind: MechanismKind::MotorizedTarget {
                        path: path.clone(),
                        axis: axis.normalize_or(Vec3::UNIT_Z),
                        half_extents: *half_extents,
                        speed_mps: *speed_mps,
                        accel_mps2: *accel_mps2,
                        jam_force_threshold: *jam_force_threshold,
                        material_idx: mat_lookup(material_id),
                        motor_idx: hw.motor_index(motor_id),
                        low_switch_idx: low_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        high_switch_idx: high_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        hit_switch_idx: hit_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        u,
                        prev_u: u,
                        speed_u: 0.0,
                        center,
                        prev_center: center,
                        vel_3d: Vec3::ZERO,
                        jammed: false,
                        stall_accum_s: 0.0,
                        blocked_impulse_accum: 0.0,
                        max_blocked_pen: 0.0,
                        last_target_u: u,
                    },
                })
            }
            MechanismDef::VerticalSpinner {
                id,
                pivot,
                axis,
                width,
                height,
                inertia,
                pivot_friction,
                material_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "VerticalSpinner",
                kind: MechanismKind::VerticalSpinner {
                    pivot: *pivot,
                    axis: axis.normalize_or(Vec3::UNIT_X),
                    width: *width,
                    height: *height,
                    inertia: inertia.max(1e-7),
                    pivot_friction: *pivot_friction,
                    material_idx: mat_lookup(material_id),
                    switch_idx: hw.switch_index(switch_id),
                    angle_rad: 0.0,
                    prev_angle_rad: 0.0,
                    angular_vel: 0.0,
                    rev_accum_rad: 0.0,
                },
            }),
            MechanismDef::HorizontalSpinner {
                id,
                center,
                radius,
                thickness,
                inertia,
                pivot_friction,
                contact_mu,
                ticks_per_rev,
                material_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "HorizontalSpinner",
                kind: MechanismKind::HorizontalSpinner {
                    center: *center,
                    radius: *radius,
                    thickness: *thickness,
                    inertia: inertia.max(1e-7),
                    pivot_friction: *pivot_friction,
                    contact_mu: *contact_mu,
                    ticks_per_rev: (*ticks_per_rev).max(1),
                    material_idx: mat_lookup(material_id),
                    switch_idx: hw.switch_index(switch_id),
                    angle_rad: 0.0,
                    prev_angle_rad: 0.0,
                    angular_vel: 0.0,
                    rev_accum_rad: 0.0,
                },
            }),
            MechanismDef::OneWayGate {
                id,
                pivot,
                width,
                height,
                allow_dir,
                spring_k,
                inertia,
                material_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "OneWayGate",
                kind: MechanismKind::OneWayGate {
                    pivot: *pivot,
                    width: *width,
                    height: *height,
                    allow_dir: allow_dir.normalize_or(Vec3::UNIT_Y),
                    spring_k: *spring_k,
                    inertia: inertia.max(1e-7),
                    material_idx: mat_lookup(material_id),
                    switch_idx: switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                    angle_rad: 0.0,
                    prev_angle_rad: 0.0,
                    angular_vel: 0.0,
                },
            }),
            MechanismDef::Diverter {
                id,
                pivot,
                length,
                height,
                thickness,
                inactive_angle_rad,
                active_angle_rad,
                transition_ms,
                material_id,
                coil_id,
                switch_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Diverter",
                kind: MechanismKind::Diverter {
                    pivot: *pivot,
                    length: *length,
                    height: *height,
                    thickness: *thickness,
                    inactive_angle_rad: *inactive_angle_rad,
                    active_angle_rad: *active_angle_rad,
                    transition_ms: transition_ms.max(1.0),
                    material_idx: mat_lookup(material_id),
                    coil_idx: hw.coil_index(coil_id),
                    switch_idx: switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                    angle_rad: *inactive_angle_rad,
                    prev_angle_rad: *inactive_angle_rad,
                    angular_vel: 0.0,
                },
            }),
            MechanismDef::CaptiveBall {
                id,
                mode,
                ball_radius,
                ball_mass,
                restitution,
                material_id,
                switch_id,
            } => {
                let (center, dof_dir) = match mode {
                    CaptiveBallMode::Lane { start, end } => {
                        (*start, (*end - *start).normalize_or(Vec3::UNIT_Y))
                    }
                    CaptiveBallMode::Pendulum {
                        anchor,
                        length,
                        swing_axis,
                        ..
                    } => {
                        let c = *anchor - Vec3::UNIT_Z * *length;
                        let dir = swing_axis.cross(-Vec3::UNIT_Z).normalize_or(Vec3::UNIT_Y);
                        (c, dir)
                    }
                };
                Ok(Self {
                    id: id.clone(),
                    kind_label: "CaptiveBall",
                    kind: MechanismKind::CaptiveBall {
                        mode: mode.clone(),
                        ball_radius: *ball_radius,
                        ball_mass: ball_mass.max(0.01),
                        restitution: *restitution,
                        material_idx: mat_lookup(material_id),
                        switch_idx: switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                        pos_u: 0.0,
                        prev_pos_u: 0.0,
                        vel_u: 0.0,
                        center,
                        prev_center: center,
                        vel_3d: Vec3::ZERO,
                        dof_dir,
                    },
                })
            }
            MechanismDef::Plunger {
                id,
                pos,
                dir,
                max_pull_m,
                spring_k,
                tip_mass,
                tip_radius,
                damping,
                noise_std,
                material_id,
                shooter_lane_switch_id,
                auto_plunge_coil_id,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Plunger",
                kind: MechanismKind::Plunger {
                    pos: *pos,
                    dir: dir.normalize_or(Vec3::UNIT_Y),
                    max_pull_m: *max_pull_m,
                    spring_k: *spring_k,
                    tip_mass: tip_mass.max(0.01),
                    tip_radius: *tip_radius,
                    damping: *damping,
                    noise_std: *noise_std,
                    material_idx: mat_lookup(material_id),
                    shooter_lane_switch_idx: shooter_lane_switch_id
                        .as_deref()
                        .and_then(|s| hw.switch_index(s)),
                    auto_plunge_coil_idx: auto_plunge_coil_id
                        .as_deref()
                        .and_then(|c| hw.coil_index(c)),
                    pull_m: 0.0,
                    target_pull_m: 0.0,
                    tip_disp_m: 0.0,
                    prev_tip_disp_m: 0.0,
                    tip_vel_mps: 0.0,
                    released: false,
                },
            }),
            MechanismDef::Trough {
                id,
                capacity,
                drain_zone_min,
                drain_zone_max,
                eject_pos,
                eject_vel,
                eject_coil_id,
                jam_switch_id,
                slot_switch_ids,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Trough",
                kind: MechanismKind::Trough {
                    capacity: *capacity,
                    drain_zone_min: *drain_zone_min,
                    drain_zone_max: *drain_zone_max,
                    eject_pos: *eject_pos,
                    eject_vel: *eject_vel,
                    eject_coil_idx: hw.coil_index(eject_coil_id),
                    jam_switch_idx: jam_switch_id.as_deref().and_then(|s| hw.switch_index(s)),
                    slot_switch_idxs: slot_switch_ids
                        .iter()
                        .map(|s| hw.switch_index(s))
                        .collect(),
                    balls_in_trough: *capacity,
                    eject_cooldown_s: 0.0,
                },
            }),
            MechanismDef::Magnet {
                id,
                pos,
                radius,
                max_force,
                falloff_power,
                coil_id,
                hold_center,
            } => Ok(Self {
                id: id.clone(),
                kind_label: "Magnet",
                kind: MechanismKind::Magnet {
                    pos: *pos,
                    radius: *radius,
                    max_force: *max_force,
                    falloff_power: *falloff_power,
                    coil_idx: hw.coil_index(coil_id),
                    hold_center: *hold_center,
                    active: false,
                },
            }),
        }
    }

    pub fn snapshot(&self, interp_alpha: f64) -> MechanismSnapshot {
        let a = interp_alpha.clamp(0.0, 1.0);
        match &self.kind {
            MechanismKind::Slingshot {
                vertices,
                active_flash_s,
                ..
            } => {
                let c = (vertices[0] + vertices[1] + vertices[2]) / 3.0;
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: 0.0,
                    pos_3d: Some(c),
                    angle_rad: 0.0,
                    velocity: 0.0,
                    active: *active_flash_s > 0.0,
                    jammed: false,
                }
            }
            MechanismKind::PopBumper {
                center,
                skirt_offset,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: *skirt_offset,
                pos_3d: Some(*center),
                angle_rad: 0.0,
                velocity: 0.0,
                active: *skirt_offset > 0.001,
                jammed: false,
            },
            MechanismKind::Kicker {
                pos,
                captured_ball,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: if captured_ball.is_some() { 1.0 } else { 0.0 },
                pos_3d: Some(*pos),
                angle_rad: 0.0,
                velocity: 0.0,
                active: captured_ball.is_some(),
                jammed: false,
            },
            MechanismKind::DropPost {
                pos,
                extension,
                prev_extension,
                ..
            } => {
                let ext = prev_extension + (extension - prev_extension) * a;
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: ext,
                    pos_3d: Some(*pos),
                    angle_rad: 0.0,
                    velocity: 0.0,
                    active: ext > 0.5,
                    jammed: false,
                }
            }
            MechanismKind::StandupTarget {
                pos,
                normal,
                flex_offset,
                flex_vel,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: *flex_offset,
                pos_3d: Some(*pos - *normal * *flex_offset),
                angle_rad: 0.0,
                velocity: *flex_vel,
                active: flex_offset.abs() > 1e-4,
                jammed: false,
            },
            MechanismKind::DropTarget {
                pos,
                height_frac,
                prev_height_frac,
                dropped,
                ..
            } => {
                let hf = prev_height_frac + (height_frac - prev_height_frac) * a;
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: hf,
                    pos_3d: Some(*pos),
                    angle_rad: 0.0,
                    velocity: 0.0,
                    active: !*dropped,
                    jammed: false,
                }
            }
            MechanismKind::OpticalTarget {
                pivot,
                beam_start,
                beam_end,
                angle_rad,
                prev_angle_rad,
                rotation_speed_rad_s,
                ..
            } => {
                let c = pivot.unwrap_or((*beam_start + *beam_end) * 0.5);
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: 0.0,
                    pos_3d: Some(c),
                    angle_rad: prev_angle_rad + (angle_rad - prev_angle_rad) * a,
                    velocity: *rotation_speed_rad_s,
                    active: true,
                    jammed: false,
                }
            }
            MechanismKind::MotorizedTarget {
                u,
                prev_u,
                center,
                prev_center,
                vel_3d,
                jammed,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: prev_u + (u - prev_u) * a,
                pos_3d: Some(prev_center.lerp(*center, a)),
                angle_rad: 0.0,
                velocity: vel_3d.norm(),
                active: vel_3d.norm() > 1e-4,
                jammed: *jammed,
            },
            MechanismKind::VerticalSpinner {
                pivot,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: 0.0,
                pos_3d: Some(*pivot),
                angle_rad: prev_angle_rad + (angle_rad - prev_angle_rad) * a,
                velocity: *angular_vel,
                active: angular_vel.abs() > 0.1,
                jammed: false,
            },
            MechanismKind::HorizontalSpinner {
                center,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: 0.0,
                pos_3d: Some(*center),
                angle_rad: prev_angle_rad + (angle_rad - prev_angle_rad) * a,
                velocity: *angular_vel,
                active: angular_vel.abs() > 0.1,
                jammed: false,
            },
            MechanismKind::OneWayGate {
                pivot,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: 0.0,
                pos_3d: Some(*pivot),
                angle_rad: prev_angle_rad + (angle_rad - prev_angle_rad) * a,
                velocity: *angular_vel,
                active: angle_rad.abs() > 0.05,
                jammed: false,
            },
            MechanismKind::Diverter {
                pivot,
                angle_rad,
                prev_angle_rad,
                active_angle_rad,
                angular_vel,
                ..
            } => {
                let ang = prev_angle_rad + (angle_rad - prev_angle_rad) * a;
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: 0.0,
                    pos_3d: Some(*pivot),
                    angle_rad: ang,
                    velocity: *angular_vel,
                    active: (ang - active_angle_rad).abs() < 0.05,
                    jammed: false,
                }
            }
            MechanismKind::CaptiveBall {
                pos_u,
                prev_pos_u,
                center,
                prev_center,
                vel_u,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: prev_pos_u + (pos_u - prev_pos_u) * a,
                pos_3d: Some(prev_center.lerp(*center, a)),
                angle_rad: 0.0,
                velocity: *vel_u,
                active: vel_u.abs() > 0.05,
                jammed: false,
            },
            MechanismKind::Plunger {
                pos,
                dir,
                tip_disp_m,
                prev_tip_disp_m,
                tip_vel_mps,
                ..
            } => {
                let disp = prev_tip_disp_m + (tip_disp_m - prev_tip_disp_m) * a;
                MechanismSnapshot {
                    id: self.id.clone(),
                    kind: self.kind_label.to_string(),
                    position: disp,
                    pos_3d: Some(*pos + *dir * disp),
                    angle_rad: 0.0,
                    velocity: *tip_vel_mps,
                    active: disp < -0.001 || tip_vel_mps.abs() > 0.05,
                    jammed: false,
                }
            }
            MechanismKind::Trough {
                eject_pos,
                balls_in_trough,
                ..
            } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: *balls_in_trough as f64,
                pos_3d: Some(*eject_pos),
                angle_rad: 0.0,
                velocity: 0.0,
                active: *balls_in_trough > 0,
                jammed: false,
            },
            MechanismKind::Magnet { pos, active, .. } => MechanismSnapshot {
                id: self.id.clone(),
                kind: self.kind_label.to_string(),
                position: if *active { 1.0 } else { 0.0 },
                pos_3d: Some(*pos),
                angle_rad: 0.0,
                velocity: 0.0,
                active: *active,
                jammed: false,
            },
        }
    }
}

#[inline]
pub fn eval_path(path: &[Vec3], axis: Vec3, u: f64) -> Vec3 {
    let u = u.clamp(0.0, 1.0);
    if path.is_empty() {
        return axis.normalize_or(Vec3::UNIT_Z) * (0.05 * u);
    }
    if path.len() == 1 {
        return path[0] + axis.normalize_or(Vec3::UNIT_Z) * (0.05 * u);
    }
    let segs = path.len() - 1;
    let scaled = u * segs as f64;
    let idx = (scaled.floor() as usize).min(segs - 1);
    let local_t = scaled - idx as f64;
    path[idx].lerp(path[idx + 1], local_t)
}

#[inline]
pub fn path_tangent(path: &[Vec3], axis: Vec3, u: f64) -> (Vec3, f64) {
    if path.len() < 2 {
        return (axis.normalize_or(Vec3::UNIT_Z), 0.05);
    }
    let segs = path.len() - 1;
    let scaled = u.clamp(0.0, 1.0) * segs as f64;
    let idx = (scaled.floor() as usize).min(segs - 1);
    let delta = path[idx + 1] - path[idx];
    let seg_len = delta.norm();
    let total_approx = seg_len * segs as f64;
    (
        delta.normalize_or(axis.normalize_or(Vec3::UNIT_Z)),
        total_approx.max(1e-4),
    )
}

#[inline]
pub fn orientation_from_normal(normal: Vec3) -> Quat {
    let n = normal.normalize_or(Vec3::UNIT_Y);
    let angle = n.y.atan2(n.x);
    Quat::from_rotation_z(angle)
}

/// Steps mechanism pre-physics kinematics (motors, drop posts, drop targets, diverters,
/// spinners, captive balls, plungers, optical beams, magnets).
pub fn step_mechanisms_kinematics(
    mechs: &mut [MechanismRuntime],
    balls: &mut [BallState],
    hw: &mut VirtualHardware,
    rng: &mut Xoshiro256PlusPlus,
    dt: f64,
    tick: u64,
    slope_rad: f64,
    tilted: bool,
) -> Vec<usize> {
    let mut spawn_from_troughs: Vec<usize> = Vec::new();
    let g_tang = GRAVITY_MPS2 * slope_rad.sin();
    let now_us = tick.saturating_mul(DT_MICROSECONDS);

    for (m_idx, mech) in mechs.iter_mut().enumerate() {
        match &mut mech.kind {
            MechanismKind::Slingshot {
                vertices,
                kick_dir,
                post_radius,
                dispersion_rad,
                kick_impulse,
                coil_idx,
                pending_kick_s,
                cooldown_s,
                active_flash_s,
                ..
            } => {
                if *cooldown_s > 0.0 {
                    *cooldown_s = (*cooldown_s - dt).max(0.0);
                }
                if *active_flash_s > 0.0 {
                    *active_flash_s = (*active_flash_s - dt).max(0.0);
                }

                let mut fire_now = false;
                if let Some(rem) = pending_kick_s {
                    *rem -= dt;
                    if *rem <= 0.0 {
                        *pending_kick_s = None;
                        fire_now = !tilted;
                    }
                }
                if !fire_now {
                    if let Some(c_idx) = *coil_idx {
                        if hw.coil(c_idx).is_some_and(|c| c.pulsed_this_tick) {
                            fire_now = true;
                        }
                    }
                }

                if fire_now {
                    if let Some(c_idx) = *coil_idx {
                        let center = (vertices[0] + vertices[1] + vertices[2]) / 3.0;
                        hw.fire_coil_idx(c_idx, None, 1.0, center);
                    }
                    *cooldown_s = 0.035;
                    *active_flash_s = 0.06;
                    let ang = rng.gen_symmetric(*dispersion_rad);
                    let dir = kick_dir.rotate_z(ang).normalize_or(*kick_dir);
                    // Apply kicker impulse to any ball near the active rubber face
                    for b in balls.iter_mut() {
                        if !b.in_play || b.captured_by.is_some() {
                            continue;
                        }
                        if near_triangle_perimeter(b.pos, *vertices, *post_radius + b.radius + 0.012)
                        {
                            b.vel += dir * (*kick_impulse * b.inv_mass);
                        }
                    }
                }
            }
            MechanismKind::PopBumper {
                cooldown_s,
                skirt_offset,
                ..
            } => {
                if *cooldown_s > 0.0 {
                    *cooldown_s = (*cooldown_s - dt).max(0.0);
                }
                if *skirt_offset > 0.0 {
                    *skirt_offset = (*skirt_offset - 0.12 * dt).max(0.0);
                }
            }
            MechanismKind::Kicker {
                pos,
                capture_radius,
                max_capture_speed,
                hold_ms,
                eject_vel,
                dispersion_rad,
                eject_speed_jitter,
                switch_idx,
                coil_idx,
                captured_ball,
                hold_elapsed_s,
                eject_cooldown_s,
                ..
            } => {
                if *eject_cooldown_s > 0.0 {
                    *eject_cooldown_s = (*eject_cooldown_s - dt).max(0.0);
                }

                if let Some(b_idx) = *captured_ball {
                    if b_idx >= balls.len() || !balls[b_idx].in_play {
                        *captured_ball = None;
                        if let Some(sw) = *switch_idx {
                            hw.set_raw_switch(sw, false);
                        }
                    } else {
                        *hold_elapsed_s += dt;
                        let rest_z = if pos.z < BALL_RADIUS_M * 0.5 {
                            pos.z + BALL_RADIUS_M
                        } else {
                            pos.z
                        };
                        balls[b_idx].pos = Vec3::new(pos.x, pos.y, rest_z);
                        balls[b_idx].vel = Vec3::ZERO;
                        balls[b_idx].omega = Vec3::ZERO;

                        let coil_pulsed = coil_idx
                            .and_then(|ci| hw.coil(ci))
                            .is_some_and(|c| c.pulsed_this_tick)
                            && *hold_elapsed_s >= 0.020;
                        let dwell_done = *hold_ms > 0.0 && *hold_elapsed_s >= (*hold_ms * 0.001);

                        if coil_pulsed || dwell_done {
                            if !coil_pulsed {
                                if let Some(ci) = *coil_idx {
                                    hw.fire_coil_idx(ci, None, 1.0, *pos);
                                }
                            }
                            let ang = rng.gen_symmetric(*dispersion_rad);
                            let spd_scale = 1.0 + rng.gen_symmetric(*eject_speed_jitter);
                            let v_out = eject_vel.rotate_z(ang) * spd_scale;
                            balls[b_idx].vel = v_out;
                            balls[b_idx].captured_by = None;
                            *captured_ball = None;
                            *hold_elapsed_s = 0.0;
                            *eject_cooldown_s = 0.25;
                            if let Some(sw) = *switch_idx {
                                hw.set_raw_switch(sw, false);
                            }
                        }
                    }
                } else if *eject_cooldown_s <= 0.0 {
                    for (b_idx, b) in balls.iter_mut().enumerate() {
                        if !b.in_play || b.captured_by.is_some() {
                            continue;
                        }
                        let dx = b.pos.x - pos.x;
                        let dy = b.pos.y - pos.y;
                        let dz = (b.pos.z - (pos.z + BALL_RADIUS_M)).abs();
                        if dx * dx + dy * dy <= *capture_radius * *capture_radius
                            && dz <= BALL_RADIUS_M * 1.8
                        {
                            let speed_ok =
                                max_capture_speed.map_or(true, |ms| b.vel.norm() <= ms);
                            if speed_ok {
                                *captured_ball = Some(b_idx);
                                *hold_elapsed_s = 0.0;
                                b.captured_by = Some(m_idx);
                                b.vel = Vec3::ZERO;
                                b.omega = Vec3::ZERO;
                                if let Some(sw) = *switch_idx {
                                    hw.set_raw_switch(sw, true);
                                }
                                break;
                            }
                        }
                    }
                }
            }
            MechanismKind::DropPost {
                height,
                travel_speed_mps,
                coil_idx,
                up_switch_idx,
                down_switch_idx,
                target_up,
                extension,
                prev_extension,
                ..
            } => {
                *prev_extension = *extension;
                if let Some(ci) = *coil_idx {
                    if let Some(c) = hw.coil(ci) {
                        if c.hold_pwm > 0.05 {
                            *target_up = true;
                        }
                    }
                }
                let tgt = if *target_up { 1.0 } else { 0.0 };
                let rate = (*travel_speed_mps / height.max(0.005)) * dt;
                let diff = tgt - *extension;
                if diff.abs() <= rate {
                    *extension = tgt;
                } else {
                    *extension += diff.signum() * rate;
                }
                if let Some(sw) = *up_switch_idx {
                    hw.set_raw_switch(sw, *extension >= 0.99);
                }
                if let Some(sw) = *down_switch_idx {
                    hw.set_raw_switch(sw, *extension <= 0.01);
                }
            }
            MechanismKind::StandupTarget {
                flex_stiffness,
                flex_offset,
                flex_vel,
                ..
            } => {
                // Spring-damper blade oscillation
                const TARGET_MASS: f64 = 0.015;
                let acc = (-(*flex_stiffness) * *flex_offset - 12.0 * *flex_vel) / TARGET_MASS;
                *flex_vel += acc * dt;
                *flex_offset = (*flex_offset + *flex_vel * dt).clamp(-0.006, 0.006);
            }
            MechanismKind::DropTarget {
                dropped,
                height_frac,
                prev_height_frac,
                reset_coil_idx,
                pos,
                width,
                thickness,
                ..
            } => {
                *prev_height_frac = *height_frac;
                if let Some(ci) = *reset_coil_idx {
                    if hw.coil(ci).is_some_and(|c| c.pulsed_this_tick) && *dropped {
                        let blocked = is_drop_target_blocked(balls, *pos, *width, *thickness);
                        if blocked {
                            hw.push_fault(FaultAlert {
                                mechanism_id: mech.id.clone(),
                                message: "Drop target reset blocked by ball on top".to_string(),
                                time_us: now_us,
                            });
                        } else {
                            *dropped = false;
                        }
                    }
                }
                let tgt = if *dropped { 0.0 } else { 1.0 };
                let diff = tgt - *height_frac;
                let max_step = 20.0 * dt;
                if diff.abs() <= max_step {
                    *height_frac = tgt;
                } else {
                    *height_frac += diff.signum() * max_step;
                }
            }
            MechanismKind::OpticalTarget {
                base_start,
                base_end,
                beam_start,
                beam_end,
                beam_radius,
                rotation_speed_rad_s,
                pivot,
                switch_idx,
                angle_rad,
                prev_angle_rad,
                ..
            } => {
                *prev_angle_rad = *angle_rad;
                if rotation_speed_rad_s.abs() > 1e-9 {
                    *angle_rad = (*angle_rad + *rotation_speed_rad_s * dt) % core::f64::consts::TAU;
                    let pvt = pivot.unwrap_or((*base_start + *base_end) * 0.5);
                    *beam_start = pvt + (*base_start - pvt).rotate_z(*angle_rad);
                    *beam_end = pvt + (*base_end - pvt).rotate_z(*angle_rad);
                }
                if let Some(sw) = *switch_idx {
                    let mut beam_broken = false;
                    for b in balls.iter() {
                        if !b.in_play {
                            continue;
                        }
                        if swept_sphere_intersects_segment(
                            b.prev_pos,
                            b.pos,
                            b.radius,
                            *beam_start,
                            *beam_end,
                            *beam_radius,
                        ) {
                            beam_broken = true;
                            break;
                        }
                    }
                    hw.set_raw_switch(sw, beam_broken);
                }
            }
            MechanismKind::MotorizedTarget {
                path,
                axis,
                speed_mps,
                accel_mps2,
                motor_idx,
                low_switch_idx,
                high_switch_idx,
                u,
                prev_u,
                speed_u,
                center,
                prev_center,
                vel_3d,
                jammed,
                last_target_u,
                stall_accum_s,
                blocked_impulse_accum,
                max_blocked_pen,
                ..
            } => {
                *prev_u = *u;
                *prev_center = *center;
                let target_u = motor_idx.map_or(*u, |mi| hw.motor_target(mi));
                if (target_u - *last_target_u).abs() > 1e-4 {
                    // New motion target clears previous jam latch so motor can retry
                    *jammed = false;
                    *stall_accum_s = 0.0;
                    *blocked_impulse_accum = 0.0;
                    *max_blocked_pen = 0.0;
                    *last_target_u = target_u;
                }

                if *jammed {
                    *speed_u = 0.0;
                    *vel_3d = Vec3::ZERO;
                } else {
                    let (tang, total_len) = path_tangent(path, *axis, *u);
                    let max_u_speed = *speed_mps / total_len;
                    let max_u_accel = *accel_mps2 / total_len;
                    let diff = target_u - *u;
                    if diff.abs() < 1e-5 && speed_u.abs() < 1e-4 {
                        *u = target_u;
                        *speed_u = 0.0;
                    } else {
                        let desired_v = (diff / dt.max(1e-6)).clamp(-max_u_speed, max_u_speed);
                        let dv = (desired_v - *speed_u).clamp(-max_u_accel * dt, max_u_accel * dt);
                        *speed_u += dv;
                        let next_u = (*u + *speed_u * dt).clamp(0.0, 1.0);
                        if (next_u - target_u).signum() != diff.signum() && diff.abs() < 0.01 {
                            *u = target_u;
                            *speed_u = 0.0;
                        } else {
                            *u = next_u;
                        }
                    }
                    *center = eval_path(path, *axis, *u);
                    *vel_3d = tang * (*speed_u * total_len);
                }

                if let Some(sw) = *low_switch_idx {
                    hw.set_raw_switch(sw, *u <= 0.02);
                }
                if let Some(sw) = *high_switch_idx {
                    hw.set_raw_switch(sw, *u >= 0.98);
                }
            }
            MechanismKind::VerticalSpinner {
                pivot,
                axis,
                width,
                height,
                inertia,
                pivot_friction,
                switch_idx,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                rev_accum_rad,
                ..
            } => {
                *prev_angle_rad = *angle_rad;
                // Detect balls passing through spinner paddle aperture
                let flow_dir = axis.cross(Vec3::UNIT_Z).normalize_or(Vec3::UNIT_Y);
                let hw_w = 0.5 * *width;
                let hh = 0.5 * *height;
                for b in balls.iter_mut() {
                    if !b.in_play {
                        continue;
                    }
                    let d0 = (b.prev_pos - *pivot).dot(flow_dir);
                    let d1 = (b.pos - *pivot).dot(flow_dir);
                    if (d0 < 0.0 && d1 >= 0.0) || (d0 > 0.0 && d1 <= 0.0) {
                        let lateral = (b.pos - *pivot).dot(*axis).abs();
                        let vert = (b.pos.z - pivot.z).abs();
                        if lateral <= hw_w + b.radius && vert <= hh + b.radius {
                            let v_flow = b.vel.dot(flow_dir);
                            let arm = hh * 0.65;
                            let eff_spin_mass = *inertia / (arm * arm).max(1e-6);
                            let transfer_frac =
                                eff_spin_mass / (b.mass + eff_spin_mass);
                            let target_w = v_flow / arm.max(0.005);
                            *angular_vel += (target_w - *angular_vel) * 0.85;
                            b.vel -= flow_dir * (v_flow * transfer_frac * 0.35);
                        }
                    }
                }

                // Integrate damped paddle rotation
                if angular_vel.abs() > 1e-4 {
                    let sign = angular_vel.signum();
                    let decel = (*pivot_friction / *inertia) + 2.5 * angular_vel.abs();
                    let dw = decel * dt;
                    if angular_vel.abs() <= dw {
                        *angular_vel = 0.0;
                    } else {
                        *angular_vel -= sign * dw;
                    }
                    let dtheta = *angular_vel * dt;
                    *angle_rad = (*angle_rad + dtheta) % core::f64::consts::TAU;
                    *rev_accum_rad += dtheta.abs();
                    if *rev_accum_rad >= core::f64::consts::TAU {
                        *rev_accum_rad -= core::f64::consts::TAU;
                        if let Some(sw) = *switch_idx {
                            hw.pulse_switch(sw, tick, 4_000);
                        }
                        hw.push_audio(AudioEvent {
                            kind: AudioEventKind::Mechanism,
                            surface: None,
                            pos: *pivot,
                            impulse: angular_vel.abs() * 0.01,
                            speed: angular_vel.abs(),
                            cue_id: Some(mech.id.clone()),
                            channel: AudioChannel::Mechanical,
                        });
                    }
                }
            }
            MechanismKind::HorizontalSpinner {
                inertia,
                pivot_friction,
                ticks_per_rev,
                switch_idx,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                rev_accum_rad,
                ..
            } => {
                *prev_angle_rad = *angle_rad;
                if angular_vel.abs() > 1e-4 {
                    let sign = angular_vel.signum();
                    let decel = (*pivot_friction / *inertia) + 1.4 * angular_vel.abs();
                    let dw = decel * dt;
                    if angular_vel.abs() <= dw {
                        *angular_vel = 0.0;
                    } else {
                        *angular_vel -= sign * dw;
                    }
                    let dtheta = *angular_vel * dt;
                    *angle_rad = (*angle_rad + dtheta) % core::f64::consts::TAU;
                    *rev_accum_rad += dtheta.abs();
                    let step_rad = core::f64::consts::TAU / (*ticks_per_rev as f64);
                    if *rev_accum_rad >= step_rad {
                        *rev_accum_rad -= step_rad;
                        if let Some(sw) = *switch_idx {
                            hw.pulse_switch(sw, tick, 4_000);
                        }
                    }
                }
            }
            MechanismKind::OneWayGate {
                pivot,
                width,
                height,
                allow_dir,
                spring_k,
                inertia,
                switch_idx,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                ..
            } => {
                *prev_angle_rad = *angle_rad;
                let gate_axis = allow_dir.cross(Vec3::UNIT_Z).normalize_or(Vec3::UNIT_X);
                for b in balls.iter() {
                    if !b.in_play {
                        continue;
                    }
                    let d0 = (b.prev_pos - *pivot).dot(*allow_dir);
                    let d1 = (b.pos - *pivot).dot(*allow_dir);
                    if d0 <= 0.0 && d1 > 0.0 && b.vel.dot(*allow_dir) > 0.0 {
                        let lat = (b.pos - *pivot).dot(gate_axis).abs();
                        let vert = (b.pos.z - pivot.z).abs();
                        if lat <= 0.5 * *width + b.radius && vert <= 0.5 * *height + b.radius {
                            let speed = b.vel.dot(*allow_dir);
                            *angular_vel = (*angular_vel).max((speed / width.max(0.01)) * 0.8);
                        }
                    }
                }
                let alpha = (-*spring_k * *angle_rad - 0.002 * *angular_vel) / *inertia;
                *angular_vel += alpha * dt;
                *angle_rad += *angular_vel * dt;
                if *angle_rad < 0.0 {
                    *angle_rad = 0.0;
                    if *angular_vel < 0.0 {
                        *angular_vel = 0.0;
                    }
                } else if *angle_rad > 1.45 {
                    *angle_rad = 1.45;
                    if *angular_vel > 0.0 {
                        *angular_vel = 0.0;
                    }
                }
                if let Some(sw) = *switch_idx {
                    hw.set_raw_switch(sw, *angle_rad > 0.15);
                }
            }
            MechanismKind::Diverter {
                inactive_angle_rad,
                active_angle_rad,
                transition_ms,
                coil_idx,
                switch_idx,
                angle_rad,
                prev_angle_rad,
                angular_vel,
                ..
            } => {
                *prev_angle_rad = *angle_rad;
                let energized = coil_idx
                    .and_then(|ci| hw.coil(ci))
                    .is_some_and(|c| c.is_energized());
                let target_a = if energized {
                    *active_angle_rad
                } else {
                    *inactive_angle_rad
                };
                let speed = (*active_angle_rad - *inactive_angle_rad).abs()
                    / (*transition_ms * 0.001).max(0.001);
                let diff = target_a - *angle_rad;
                let max_da = speed * dt;
                if diff.abs() <= max_da {
                    *angular_vel = (target_a - *angle_rad) / dt;
                    *angle_rad = target_a;
                } else {
                    *angular_vel = diff.signum() * speed;
                    *angle_rad += *angular_vel * dt;
                }
                if let Some(sw) = *switch_idx {
                    hw.set_raw_switch(sw, energized);
                }
            }
            MechanismKind::CaptiveBall {
                mode,
                restitution,
                switch_idx,
                pos_u,
                prev_pos_u,
                vel_u,
                center,
                prev_center,
                vel_3d,
                dof_dir,
                ..
            } => {
                *prev_pos_u = *pos_u;
                *prev_center = *center;
                match mode {
                    CaptiveBallMode::Lane { start, end } => {
                        let span = *end - *start;
                        let len = span.norm().max(1e-6);
                        let dir = span / len;
                        *dof_dir = dir;
                        // Gravity along lane + light rolling friction
                        let g_proj = Vec3::new(0.0, -g_tang, 0.0).dot(dir);
                        *vel_u += (g_proj - 0.5 * *vel_u) * dt;
                        *pos_u += *vel_u * dt;
                        if *pos_u <= 0.0 {
                            *pos_u = 0.0;
                            if *vel_u < 0.0 {
                                *vel_u = -*vel_u * *restitution;
                                if vel_u.abs() < 0.03 {
                                    *vel_u = 0.0;
                                }
                            }
                        } else if *pos_u >= len {
                            *pos_u = len;
                            if *vel_u > 0.0 {
                                *vel_u = -*vel_u * *restitution;
                                if vel_u.abs() < 0.03 {
                                    *vel_u = 0.0;
                                }
                            }
                            if let Some(sw) = *switch_idx {
                                hw.pulse_switch(sw, tick, 8_000);
                            }
                        }
                        *center = *start + dir * *pos_u;
                        *vel_3d = dir * *vel_u;
                    }
                    CaptiveBallMode::Pendulum {
                        anchor,
                        length,
                        swing_axis,
                        max_angle_rad,
                    } => {
                        let len = length.max(0.02);
                        let axis = swing_axis.normalize_or(Vec3::UNIT_X);
                        let alpha = -(GRAVITY_MPS2 / len) * pos_u.sin() - 0.4 * *vel_u;
                        *vel_u += alpha * dt;
                        *pos_u += *vel_u * dt;
                        if pos_u.abs() >= *max_angle_rad {
                            *pos_u = pos_u.signum() * *max_angle_rad;
                            *vel_u = -*vel_u * *restitution;
                        }
                        let arm_rot = Quat::from_axis_angle(axis, *pos_u);
                        let arm = arm_rot * Vec3::new(0.0, 0.0, -len);
                        *center = *anchor + arm;
                        *dof_dir = axis.cross(arm).normalize_or(Vec3::UNIT_Y);
                        *vel_3d = (axis * *vel_u).cross(arm);
                        if let Some(sw) = *switch_idx {
                            hw.set_raw_switch(sw, pos_u.abs() >= 0.7 * *max_angle_rad);
                        }
                    }
                }
            }
            MechanismKind::Plunger {
                pos,
                dir,
                max_pull_m,
                spring_k,
                tip_mass,
                tip_radius,
                damping,
                noise_std,
                shooter_lane_switch_idx,
                auto_plunge_coil_idx,
                pull_m,
                target_pull_m,
                tip_disp_m,
                prev_tip_disp_m,
                tip_vel_mps,
                released,
                ..
            } => {
                *prev_tip_disp_m = *tip_disp_m;

                // Auto-plunge coil fires tip forward instantaneously at full spring impulse
                if let Some(ci) = *auto_plunge_coil_idx {
                    if hw.coil(ci).is_some_and(|c| c.pulsed_this_tick) {
                        *released = true;
                        *pull_m = *max_pull_m;
                        *tip_disp_m = -(*max_pull_m);
                        let v_launch = ((*spring_k / *tip_mass).sqrt() * *max_pull_m).min(12.0);
                        *tip_vel_mps = v_launch;
                    }
                }

                if !*released {
                    // Track manual analog pull smoothly
                    let diff = *target_pull_m - *pull_m;
                    let step = 0.5 * dt;
                    if diff.abs() <= step {
                        *pull_m = *target_pull_m;
                    } else {
                        *pull_m += diff.signum() * step;
                    }
                    *tip_disp_m = -*pull_m;
                    *tip_vel_mps = 0.0;
                } else {
                    // Hooke spring release F = -k * x - c * v + slight variability
                    let noise = if *noise_std > 0.0 && tip_disp_m.abs() > 0.002 {
                        rng.next_normal() * *noise_std * 5.0
                    } else {
                        0.0
                    };
                    let force = -(*spring_k) * *tip_disp_m - (*damping) * *tip_vel_mps + noise;
                    let acc = force / *tip_mass;
                    *tip_vel_mps += acc * dt;
                    *tip_disp_m += *tip_vel_mps * dt;
                    if *tip_disp_m >= 0.008 {
                        *tip_disp_m = 0.008;
                        if *tip_vel_mps > 0.0 {
                            *tip_vel_mps = -*tip_vel_mps * 0.2;
                        }
                    }
                    if tip_disp_m.abs() < 0.001 && tip_vel_mps.abs() < 0.05 && *target_pull_m < 0.001
                    {
                        *tip_disp_m = 0.0;
                        *tip_vel_mps = 0.0;
                        *pull_m = 0.0;
                        *released = false;
                    }
                }

                // Check shooter lane switch occupancy
                if let Some(sw) = *shooter_lane_switch_idx {
                    let lane_pt = *pos + *dir * (*tip_radius + BALL_RADIUS_M + 0.015);
                    let occupied = balls.iter().any(|b| {
                        b.in_play
                            && b.captured_by.is_none()
                            && (b.pos - lane_pt).norm() <= 0.032
                    });
                    hw.set_raw_switch(sw, occupied);
                }
            }
            MechanismKind::Trough {
                capacity,
                drain_zone_min,
                drain_zone_max,
                eject_coil_idx,
                jam_switch_idx,
                slot_switch_idxs,
                balls_in_trough,
                eject_cooldown_s,
                ..
            } => {
                if *eject_cooldown_s > 0.0 {
                    *eject_cooldown_s = (*eject_cooldown_s - dt).max(0.0);
                }
                // Check for balls entering drain zone
                for b in balls.iter_mut() {
                    if !b.in_play || b.captured_by.is_some() {
                        continue;
                    }
                    if b.pos.x >= drain_zone_min.x
                        && b.pos.x <= drain_zone_max.x
                        && b.pos.y >= drain_zone_min.y
                        && b.pos.y <= drain_zone_max.y
                        && b.pos.z >= drain_zone_min.z
                        && b.pos.z <= drain_zone_max.z
                    {
                        b.in_play = false;
                        b.vel = Vec3::ZERO;
                        b.omega = Vec3::ZERO;
                        if *balls_in_trough < *capacity {
                            *balls_in_trough += 1;
                        }
                    }
                }

                // Check eject coil
                if *eject_cooldown_s <= 0.0 {
                    if let Some(ci) = *eject_coil_idx {
                        if hw.coil(ci).is_some_and(|c| c.pulsed_this_tick) && *balls_in_trough > 0
                        {
                            *balls_in_trough -= 1;
                            *eject_cooldown_s = 0.15;
                            spawn_from_troughs.push(m_idx);
                        }
                    }
                }

                for (slot_i, sw_opt) in slot_switch_idxs.iter().enumerate() {
                    if let Some(sw) = *sw_opt {
                        hw.set_raw_switch(sw, (slot_i as u8) < *balls_in_trough);
                    }
                }
                if let Some(sw) = *jam_switch_idx {
                    hw.set_raw_switch(sw, false);
                }
            }
            MechanismKind::Magnet {
                pos,
                radius,
                max_force,
                falloff_power,
                coil_idx,
                hold_center,
                active,
            } => {
                *active = coil_idx
                    .and_then(|ci| hw.coil(ci))
                    .is_some_and(|c| c.is_energized());
                if *active && *radius > 1e-6 {
                    for b in balls.iter_mut() {
                        if !b.in_play || b.captured_by.is_some() {
                            continue;
                        }
                        let d_vec = Vec3::new(pos.x - b.pos.x, pos.y - b.pos.y, 0.0);
                        let dist = d_vec.norm();
                        if dist < *radius && dist > 1e-9 {
                            let norm_f = (1.0 - dist / *radius).powf((*falloff_power).max(0.1));
                            let force = d_vec / dist * (*max_force * norm_f);
                            b.vel += force * (b.inv_mass * dt);
                            if *hold_center && dist < 0.012 {
                                b.vel *= (-15.0 * dt).exp();
                            }
                        }
                    }
                }
            }
        }
    }

    spawn_from_troughs
}

/// Gathers swept/overlapping contacts against all flippers and physical mechanisms.
#[allow(clippy::too_many_arguments)]
pub fn gather_mechanism_contacts(
    ball_idx: usize,
    p0: Vec3,
    p1: Vec3,
    balls: &[BallState],
    flippers: &[FlipperRuntime],
    mechs: &[MechanismRuntime],
    materials: &[RuntimeMaterial],
    out_contacts: &mut Vec<crate::contact::ActiveContact>,
) {
    let ba = &balls[ball_idx];
    let r = ba.radius;
    let s_min = p0.min(p1) - Vec3::splat(r + 0.002);
    let s_max = p0.max(p1) + Vec3::splat(r + 0.002);

    // 1. Flippers
    for (fl_idx, fl) in flippers.iter().enumerate() {
        let reach = fl.length + fl.base_radius.max(fl.tip_radius);
        if s_max.x < fl.pivot.x - reach
            || s_min.x > fl.pivot.x + reach
            || s_max.y < fl.pivot.y - reach
            || s_min.y > fl.pivot.y + reach
        {
            continue;
        }
        if let Some(hit) = swept_sphere_vs_flipper(
            p0,
            p1,
            r,
            fl.pivot,
            fl.prev_angle_rad,
            fl.angle_rad,
            fl.length,
            fl.base_radius,
            fl.tip_radius,
            fl.height,
        ) {
            let eff_inertia = if fl.energized && fl.eos_tripped {
                fl.inertia * 6.0
            } else {
                fl.inertia * 3.0
            };
            let mat = materials[fl.material_idx];
            out_contacts.push(crate::contact::ActiveContact::new(
                ball_idx,
                balls,
                ContactTarget::Rotational {
                    kind: RotationalMechKind::Flipper,
                    mech_idx: fl_idx,
                    pivot: fl.pivot,
                    axis: Vec3::UNIT_Z,
                    angular_vel: fl.angular_vel,
                    inv_inertia: 1.0 / eff_inertia.max(1e-7),
                },
                hit.toi,
                hit.point,
                hit.normal,
                hit.penetration,
                mat,
                ContactSource::Flipper(fl_idx),
            ));
        }
    }

    // 2. Physical mechanisms
    for (m_idx, mech) in mechs.iter().enumerate() {
        match &mech.kind {
            MechanismKind::Slingshot {
                vertices,
                post_radius,
                height,
                material_idx,
                ..
            } => {
                let min_x = vertices[0].x.min(vertices[1].x).min(vertices[2].x) - *post_radius;
                let max_x = vertices[0].x.max(vertices[1].x).max(vertices[2].x) + *post_radius;
                let min_y = vertices[0].y.min(vertices[1].y).min(vertices[2].y) - *post_radius;
                let max_y = vertices[0].y.max(vertices[1].y).max(vertices[2].y) + *post_radius;
                if s_max.x < min_x || s_min.x > max_x || s_max.y < min_y || s_min.y > max_y {
                    continue;
                }
                let mat = materials[*material_idx];
                let mid_z = vertices[0].z + 0.5 * *height;
                for &v in vertices {
                    let base = Vec3::new(v.x, v.y, vertices[0].z);
                    if let Some(hit) =
                        swept_sphere_vs_cylinder(p0, p1, r, base, Vec3::UNIT_Z, *height, *post_radius)
                    {
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
                for (a, b) in [
                    (vertices[0], vertices[1]),
                    (vertices[1], vertices[2]),
                    (vertices[2], vertices[0]),
                ] {
                    let ca = Vec3::new(a.x, a.y, mid_z);
                    let cb = Vec3::new(b.x, b.y, mid_z);
                    if let Some(hit) = swept_sphere_vs_capsule(p0, p1, r, ca, cb, *post_radius) {
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
            }
            MechanismKind::PopBumper {
                center,
                radius,
                height,
                material_idx,
                ..
            } => {
                if s_max.x < center.x - *radius
                    || s_min.x > center.x + *radius
                    || s_max.y < center.y - *radius
                    || s_min.y > center.y + *radius
                {
                    continue;
                }
                if let Some(hit) = swept_sphere_vs_cylinder(
                    p0,
                    p1,
                    r,
                    *center,
                    Vec3::UNIT_Z,
                    *height,
                    *radius,
                ) {
                    let mat = materials[*material_idx];
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::Static {
                            v_surface: Vec3::ZERO,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::DropPost {
                pos,
                radius,
                height,
                material_idx,
                extension,
                ..
            } => {
                if *extension > 0.05 {
                    let cur_h = *height * *extension;
                    if let Some(hit) =
                        swept_sphere_vs_cylinder(p0, p1, r, *pos, Vec3::UNIT_Z, cur_h, *radius)
                    {
                        let mat = materials[*material_idx];
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
            }
            MechanismKind::StandupTarget {
                pos,
                normal,
                width,
                height,
                thickness,
                material_idx,
                flex_offset,
                ..
            } => {
                let c = *pos - *normal * *flex_offset;
                let rot = orientation_from_normal(*normal);
                let he = Vec3::new(0.5 * *thickness, 0.5 * *width, 0.5 * *height);
                if let Some(hit) = swept_sphere_vs_box(p0, p1, r, c, he, rot) {
                    let mat = materials[*material_idx];
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::Static {
                            v_surface: Vec3::ZERO,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::DropTarget {
                pos,
                normal,
                width,
                height,
                thickness,
                material_idx,
                height_frac,
                dropped,
                ..
            } => {
                if !*dropped && *height_frac > 0.15 {
                    let rot = orientation_from_normal(*normal);
                    let cur_h = *height * *height_frac;
                    let c = Vec3::new(pos.x, pos.y, pos.z - 0.5 * (*height - cur_h));
                    let he = Vec3::new(0.5 * *thickness, 0.5 * *width, 0.5 * cur_h);
                    if let Some(hit) = swept_sphere_vs_box(p0, p1, r, c, he, rot) {
                        let mat = materials[*material_idx];
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
            }
            MechanismKind::OpticalTarget {
                pivot,
                collider_radius,
                material_idx,
                ..
            } => {
                if let (Some(pvt), Some(cr), Some(mi)) = (*pivot, *collider_radius, *material_idx) {
                    let base = Vec3::new(pvt.x, pvt.y, 0.0);
                    if let Some(hit) =
                        swept_sphere_vs_cylinder(p0, p1, r, base, Vec3::UNIT_Z, 0.03, cr)
                    {
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            materials[mi],
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
            }
            MechanismKind::MotorizedTarget {
                half_extents,
                material_idx,
                center,
                prev_center,
                vel_3d,
                ..
            } => {
                if let Some(hit) = swept_sphere_vs_moving_box(
                    p0,
                    p1,
                    r,
                    *prev_center,
                    *center,
                    *half_extents,
                    Quat::IDENTITY,
                ) {
                    let mat = materials[*material_idx];
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::Static { v_surface: *vel_3d },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::OneWayGate {
                pivot,
                width,
                height,
                allow_dir,
                material_idx,
                angle_rad,
                ..
            } => {
                let approach_dot = (p1 - p0).dot(*allow_dir);
                if approach_dot < 0.0 && *angle_rad < 0.15 {
                    let gate_axis = allow_dir.cross(Vec3::UNIT_Z).normalize_or(Vec3::UNIT_X);
                    let a = *pivot - gate_axis * (0.5 * *width);
                    let b = *pivot + gate_axis * (0.5 * *width);
                    if let Some(hit) = swept_sphere_vs_capsule(p0, p1, r, a, b, 0.002) {
                        if (hit.point.z - pivot.z).abs() <= 0.5 * *height + r {
                            out_contacts.push(crate::contact::ActiveContact::new(
                                ball_idx,
                                balls,
                                ContactTarget::Static {
                                    v_surface: Vec3::ZERO,
                                },
                                hit.toi,
                                hit.point,
                                hit.normal,
                                hit.penetration,
                                materials[*material_idx],
                                ContactSource::Mechanism(m_idx),
                            ));
                        }
                    }
                }
            }
            MechanismKind::Diverter {
                pivot,
                length,
                height,
                thickness,
                material_idx,
                prev_angle_rad,
                angle_rad,
                angular_vel,
                ..
            } => {
                if let Some(hit) = swept_sphere_vs_flipper(
                    p0,
                    p1,
                    r,
                    Vec3::new(pivot.x, pivot.y, pivot.z - 0.5 * *height),
                    *prev_angle_rad,
                    *angle_rad,
                    *length,
                    0.5 * *thickness,
                    0.5 * *thickness,
                    *height,
                ) {
                    let mat = materials[*material_idx];
                    let arm = hit.point - *pivot;
                    let v_surf = Vec3::new(0.0, 0.0, *angular_vel).cross(arm);
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::Static { v_surface: v_surf },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::CaptiveBall {
                ball_radius,
                ball_mass,
                restitution,
                material_idx,
                center,
                prev_center,
                vel_3d,
                dof_dir,
                ..
            } => {
                if let Some(hit) = crate::collision::swept_sphere_vs_moving_sphere(
                    p0,
                    p1,
                    r,
                    *prev_center,
                    *center,
                    *ball_radius,
                ) {
                    let mut mat = materials[*material_idx];
                    mat.e0 = *restitution;
                    mat.k = 0.02;
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::CaptiveBall {
                            mech_idx: m_idx,
                            center: *center,
                            vel: *vel_3d,
                            dof_dir: *dof_dir,
                            inv_mass: 1.0 / *ball_mass,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::Plunger {
                pos,
                dir,
                tip_radius,
                material_idx,
                tip_disp_m,
                prev_tip_disp_m,
                tip_vel_mps,
                ..
            } => {
                let c0 = *pos + *dir * *prev_tip_disp_m;
                let c1 = *pos + *dir * *tip_disp_m;
                if let Some(hit) =
                    crate::collision::swept_sphere_vs_moving_sphere(p0, p1, r, c0, c1, *tip_radius)
                {
                    let mat = materials[*material_idx];
                    out_contacts.push(crate::contact::ActiveContact::new(
                        ball_idx,
                        balls,
                        ContactTarget::Static {
                            v_surface: *dir * *tip_vel_mps,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Mechanism(m_idx),
                    ));
                }
            }
            MechanismKind::HorizontalSpinner {
                center,
                radius,
                thickness,
                inertia,
                contact_mu,
                material_idx,
                angular_vel,
                ..
            } => {
                let disk_top = center.z + 0.5 * *thickness;
                if p0.z <= disk_top + r + 1e-4 && p0.z >= center.z - 0.5 * *thickness {
                    let dx = p0.x - center.x;
                    let dy = p0.y - center.y;
                    let reach = *radius + 0.004;
                    if dx * dx + dy * dy <= reach * reach && p0.z > disk_top {
                        let mut mat = materials[*material_idx];
                        mat.mu = *contact_mu;
                        out_contacts.push(crate::contact::ActiveContact::new(
                            ball_idx,
                            balls,
                            ContactTarget::Rotational {
                                kind: RotationalMechKind::HorizontalSpinner,
                                mech_idx: m_idx,
                                pivot: *center,
                                axis: Vec3::UNIT_Z,
                                angular_vel: *angular_vel,
                                inv_inertia: 1.0 / *inertia,
                            },
                            0.0,
                            Vec3::new(p0.x, p0.y, disk_top),
                            Vec3::UNIT_Z,
                            (disk_top + r - p0.z).max(0.0),
                            mat,
                            ContactSource::Mechanism(m_idx),
                        ));
                    }
                }
            }
            MechanismKind::VerticalSpinner { .. }
            | MechanismKind::Kicker { .. }
            | MechanismKind::Trough { .. }
            | MechanismKind::Magnet { .. } => {}
        }
    }
}

/// Applies post-solve impulse triggers and feedback onto mechanisms (slingshots, pop bumpers,
/// standup targets, drop targets, motorized target jam detection, one-way gates, flippers, captive balls).
#[allow(clippy::too_many_arguments)]
pub fn process_mechanism_post_solve(
    contacts: &[crate::contact::ActiveContact],
    rotational_delta_w: &[(RotationalMechKind, usize, f64)],
    captive_delta_v: &[(usize, f64)],
    flippers: &mut [FlipperRuntime],
    mechs: &mut [MechanismRuntime],
    balls: &mut [BallState],
    hw: &mut VirtualHardware,
    rng: &mut Xoshiro256PlusPlus,
    dt: f64,
    tick: u64,
    tilted: bool,
) {
    let now_us = tick.saturating_mul(DT_MICROSECONDS);

    // 1. Apply rotational back-coupling to flippers and horizontal spinners (MC-3, MC-17)
    for &(kind, idx, dw) in rotational_delta_w {
        match kind {
            RotationalMechKind::Flipper => {
                if let Some(fl) = flippers.get_mut(idx) {
                    fl.angular_vel += dw;
                }
            }
            RotationalMechKind::HorizontalSpinner => {
                if let Some(mech) = mechs.get_mut(idx) {
                    if let MechanismKind::HorizontalSpinner { angular_vel, .. } = &mut mech.kind {
                        *angular_vel += dw;
                    }
                }
            }
            _ => {}
        }
    }

    // 2. Apply captive ball momentum transfer (MC-21)
    for &(m_idx, dv) in captive_delta_v {
        if let Some(mech) = mechs.get_mut(m_idx) {
            if let MechanismKind::CaptiveBall { vel_u, .. } = &mut mech.kind {
                *vel_u += dv;
            }
        }
    }

    // 3. Process contact-triggered mechanisms & jam detection (zero allocations)
    let mut motor_blocked_flags = [false; 64];
    for c in contacts {
        let ContactSource::Mechanism(m_idx) = c.source else {
            continue;
        };
        if c.j_n_accum <= 0.0 && c.penetration <= 0.0 {
            continue;
        }
        let mech = &mut mechs[m_idx];
        match &mut mech.kind {
            MechanismKind::Slingshot {
                kick_dir,
                deflection_threshold_m,
                switch_delay_ms,
                switch_idx,
                pending_kick_s,
                cooldown_s,
                ..
            } => {
                if *cooldown_s <= 0.0 && pending_kick_s.is_none() {
                    if c.normal.dot(*kick_dir) > 0.25 {
                        // Estimated rubber deflection from impact speed (`k_rubber ~ 4500 N/m`)
                        let speed_in = (-c.v_n_init).max(0.0);
                        let est_deflection = speed_in * (0.080 / 4500.0_f64).sqrt();
                        if est_deflection >= *deflection_threshold_m {
                            if let Some(sw) = *switch_idx {
                                hw.pulse_switch(sw, tick, 6_000);
                            }
                            *pending_kick_s = Some((*switch_delay_ms * 0.001).max(dt));
                        }
                    }
                }
            }
            MechanismKind::PopBumper {
                center,
                impulse_min,
                impulse_max,
                dispersion_rad,
                impulse_threshold,
                cooldown_ms,
                switch_idx,
                coil_idx,
                cooldown_s,
                skirt_offset,
                ..
            } => {
                if *cooldown_s <= 0.0 && c.j_n_accum >= *impulse_threshold {
                    if let Some(sw) = *switch_idx {
                        hw.pulse_switch(sw, tick, 6_000);
                    }
                    *cooldown_s = (*cooldown_ms * 0.001).max(0.015);
                    *skirt_offset = 0.005;
                    if !tilted {
                        if let Some(ci) = *coil_idx {
                            hw.fire_coil_idx(ci, None, 1.0, *center);
                        }
                        let b = &mut balls[c.ball_a];
                        let radial = Vec3::new(b.pos.x - center.x, b.pos.y - center.y, 0.0)
                            .normalize_or(Vec3::new(c.normal.x, c.normal.y, 0.0));
                        let ang = rng.gen_symmetric(*dispersion_rad);
                        let dir = radial.rotate_z(ang).normalize_or(radial);
                        let imp = rng.gen_range_f64(*impulse_min, *impulse_max);
                        b.vel += dir * (imp * b.inv_mass);
                    }
                }
            }
            MechanismKind::StandupTarget {
                normal,
                impulse_threshold,
                switch_idx,
                flex_vel,
                ..
            } => {
                if c.j_n_accum >= *impulse_threshold {
                    if let Some(sw) = *switch_idx {
                        hw.pulse_switch(sw, tick, 10_000);
                    }
                    if c.normal.dot(*normal) > 0.2 {
                        *flex_vel += (c.j_n_accum / 0.015).min(1.2);
                    }
                }
            }
            MechanismKind::DropTarget {
                impulse_threshold,
                switch_idx,
                dropped,
                ..
            } => {
                if !*dropped && c.j_n_accum >= *impulse_threshold {
                    *dropped = true;
                    if let Some(sw) = *switch_idx {
                        hw.pulse_switch(sw, tick, 12_000);
                    }
                    hw.push_audio(AudioEvent {
                        kind: AudioEventKind::Mechanism,
                        surface: None,
                        pos: c.point,
                        impulse: c.j_n_accum,
                        speed: 0.0,
                        cue_id: Some(mech.id.clone()),
                        channel: AudioChannel::Mechanical,
                    });
                }
            }
            MechanismKind::MotorizedTarget {
                hit_switch_idx,
                vel_3d,
                blocked_impulse_accum,
                max_blocked_pen,
                ..
            } => {
                if c.j_n_accum >= 0.02 {
                    if let Some(sw) = *hit_switch_idx {
                        hw.pulse_switch(sw, tick, 8_000);
                    }
                }
                if vel_3d.norm_sq() > 1e-8 {
                    let motion_dir = vel_3d.normalize_or(Vec3::UNIT_Z);
                    // c.normal points from target surface toward ball; positive dot means target is pushing into ball
                    let oppose = c.normal.dot(motion_dir);
                    if oppose > 0.3 {
                        if m_idx < motor_blocked_flags.len() {
                            motor_blocked_flags[m_idx] = true;
                        }
                        *blocked_impulse_accum += c.j_n_accum * oppose;
                        *max_blocked_pen = max_blocked_pen.max(c.penetration);
                    }
                }
            }
            _ => {}
        }
    }

    // Check motorized target jam conditions (MC-23)
    for (m_idx, mech) in mechs.iter_mut().enumerate() {
        if let MechanismKind::MotorizedTarget {
            jam_force_threshold,
            jammed,
            stall_accum_s,
            blocked_impulse_accum,
            max_blocked_pen,
            vel_3d,
            speed_u,
            ..
        } = &mut mech.kind
        {
            if *jammed {
                continue;
            }
            let was_blocked = m_idx < motor_blocked_flags.len() && motor_blocked_flags[m_idx];
            if was_blocked {
                *stall_accum_s += dt;
                if *stall_accum_s >= 0.0025 {
                    let avg_force =
                        (*blocked_impulse_accum / *stall_accum_s) + (*max_blocked_pen * 45_000.0);
                    if avg_force >= *jam_force_threshold {
                        *jammed = true;
                        *vel_3d = Vec3::ZERO;
                        *speed_u = 0.0;
                        hw.push_fault(FaultAlert {
                            mechanism_id: mech.id.clone(),
                            message: format!(
                                "Motorized target jammed (opposing force {:.1} N >= {:.1} N)",
                                avg_force, *jam_force_threshold
                            ),
                            time_us: now_us,
                        });
                    }
                }
            } else {
                *stall_accum_s = 0.0;
                *blocked_impulse_accum = 0.0;
                *max_blocked_pen = 0.0;
            }
        }
    }
}

/// Checks if a ball rests on top of or overlaps a drop target's rising column (MC-13).
#[inline]
pub fn is_drop_target_blocked(balls: &[BallState], pos: Vec3, width: f64, thickness: f64) -> bool {
    let half_w = 0.5 * width + BALL_RADIUS_M * 0.85;
    let half_t = 0.5 * thickness + BALL_RADIUS_M * 0.85;
    let reach = half_w.max(half_t);
    for b in balls {
        if !b.in_play {
            continue;
        }
        let dx = (b.pos.x - pos.x).abs();
        let dy = (b.pos.y - pos.y).abs();
        if dx <= reach && dy <= reach && b.pos.z <= pos.z + 0.045 {
            return true;
        }
    }
    false
}

#[inline]
fn near_triangle_perimeter(p: Vec3, v: [Vec3; 3], max_dist: f64) -> bool {
    let min_x = v[0].x.min(v[1].x).min(v[2].x) - max_dist;
    let max_x = v[0].x.max(v[1].x).max(v[2].x) + max_dist;
    let min_y = v[0].y.min(v[1].y).min(v[2].y) - max_dist;
    let max_y = v[0].y.max(v[1].y).max(v[2].y) + max_dist;
    p.x >= min_x && p.x <= max_x && p.y >= min_y && p.y <= max_y
}
