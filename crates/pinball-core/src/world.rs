use crate::bvh::Bvh;
use crate::cabinet::CabinetState;
use crate::collision::{
    swept_sphere_vs_moving_sphere, swept_sphere_vs_playfield, CompiledCollider,
};
use crate::contact::{
    aerodynamic_drag_accel, solve_contacts, ActiveContact, BallState, ContactSource,
    ContactTarget, RotationalMechKind, RuntimeMaterial,
};
use crate::hardware::VirtualHardware;
use crate::mechanisms::{
    gather_mechanism_contacts, process_mechanism_post_solve, step_mechanisms_kinematics,
    FlipperRuntime, MechanismKind, MechanismRuntime,
};
use crate::rng::Xoshiro256PlusPlus;
use pinball_schema::{
    gravity_for_slope_deg, AudioChannel, AudioEvent, AudioEventKind, BallSnapshot, ColliderRole,
    ContactDebug, DebugSnapshot, FaultAlert, FlipperButtonBinding, FrameSnapshot, HardwareCommand,
    ImpulseDebug, InputEvent, MachineTuning, Quat, ReplayStatus, SurfaceKind, SwitchEvent,
    TablePackage, Vec3, BALL_RADIUS_M, DT_MICROSECONDS, DT_SECONDS,
};
use std::collections::BTreeMap;

/// Deterministic 10 kHz rigid-body physics and virtual hardware simulation world (PH-1 .. PH-16).
pub struct PhysicsWorld {
    table: TablePackage,
    seed: u64,
    tuning: MachineTuning,
    tick: u64,
    rng: Xoshiro256PlusPlus,

    base_materials: Vec<RuntimeMaterial>,
    tuned_materials: Vec<RuntimeMaterial>,
    playfield_material_idx: usize,
    glass_material_idx: usize,
    has_explicit_glass_collider: bool,

    colliders: Vec<CompiledCollider>,
    bvh_collider_indices: Vec<usize>,
    unbounded_plane_indices: Vec<usize>,
    static_bvh: Bvh,

    flippers: Vec<FlipperRuntime>,
    mechanisms: Vec<MechanismRuntime>,
    hardware: VirtualHardware,
    cabinet: CabinetState,

    balls: Vec<BallState>,
    next_ball_id: u32,
    pending_inputs: Vec<InputEvent>,

    // Optional cached tilt switches if defined in table wiring
    sw_tilt_warning_idx: Option<usize>,
    sw_tilt_idx: Option<usize>,

    // Diagnostics & bounded snapshots
    debug_capture_enabled: bool,
    trajectory_preview_enabled: bool,
    last_contacts_raw: Vec<(u32, ContactSource, Vec3, Vec3, f64, f64)>,
    last_impulses_debug: Vec<ImpulseDebug>,
    recent_fault_alerts: Vec<FaultAlert>,

    // Pre-allocated hot-loop scratch buffers (zero allocations per tick)
    bvh_scratch: Vec<u32>,
    tri_scratch: Vec<u32>,
    contacts_scratch: Vec<ActiveContact>,
    mech_contacts_scratch: Vec<ActiveContact>,
    rot_delta_scratch: Vec<(RotationalMechKind, usize, f64)>,
    cap_delta_scratch: Vec<(usize, f64)>,
    sensor_hit_flags: Vec<bool>,
}

impl PhysicsWorld {
    pub fn new(table: TablePackage, seed: u64, tuning: MachineTuning) -> Self {
        let mut hardware = VirtualHardware::from_wiring(&table.wiring);

        let mut base_materials = Vec::with_capacity(table.materials.len() + 2);
        let mut material_idx = BTreeMap::new();
        let mut first_wood = None;
        let mut first_glass = None;

        for mat in &table.materials {
            let idx = base_materials.len();
            material_idx.insert(mat.id.clone(), idx);
            if mat.surface_kind == SurfaceKind::Wood && first_wood.is_none() {
                first_wood = Some(idx);
            }
            if mat.surface_kind == SurfaceKind::Glass && first_glass.is_none() {
                first_glass = Some(idx);
            }
            base_materials.push(RuntimeMaterial {
                e0: mat.e0,
                k: mat.k,
                mu: mat.mu,
                dispersion: mat.dispersion,
                rolling_resistance: mat.rolling_resistance.unwrap_or(0.003),
                surface_kind: mat.surface_kind,
            });
        }

        let playfield_material_idx = first_wood.unwrap_or_else(|| {
            let idx = base_materials.len();
            base_materials.push(RuntimeMaterial {
                e0: 0.45,
                k: 0.05,
                mu: 0.14,
                dispersion: 0.0,
                rolling_resistance: 0.003,
                surface_kind: SurfaceKind::Wood,
            });
            idx
        });

        let glass_material_idx = first_glass.unwrap_or_else(|| {
            let idx = base_materials.len();
            base_materials.push(RuntimeMaterial {
                e0: 0.60,
                k: 0.05,
                mu: 0.08,
                dispersion: 0.0,
                rolling_resistance: 0.0,
                surface_kind: SurfaceKind::Glass,
            });
            idx
        });

        let mut explicit_pf_mat = None;
        let mut has_explicit_glass_collider = false;
        let mut colliders = Vec::with_capacity(table.colliders.len());
        let mut bvh_aabbs = Vec::new();
        let mut bvh_collider_indices = Vec::new();
        let mut unbounded_plane_indices = Vec::new();

        for col_def in &table.colliders {
            let m_idx = material_idx
                .get(&col_def.material_id)
                .copied()
                .unwrap_or(playfield_material_idx);
            let sw_idx = col_def
                .switch_id
                .as_deref()
                .and_then(|s| hardware.switch_index(s));
            if !col_def.is_sensor && col_def.role == ColliderRole::Playfield {
                explicit_pf_mat = Some(m_idx);
                // Handled by swept_sphere_vs_playfield so HeightMap also applies without duplicate plane
                continue;
            }
            if !col_def.is_sensor && col_def.role == ColliderRole::Glass {
                has_explicit_glass_collider = true;
            }
            let compiled = CompiledCollider::compile(col_def, m_idx, sw_idx);
            let col_idx = colliders.len();
            if let Some(aabb) = compiled.aabb {
                bvh_aabbs.push(aabb);
                bvh_collider_indices.push(col_idx);
            } else {
                unbounded_plane_indices.push(col_idx);
            }
            colliders.push(compiled);
        }

        let playfield_material_idx = explicit_pf_mat.unwrap_or(playfield_material_idx);
        let static_bvh = Bvh::build(&bvh_aabbs);

        let mat_lookup = |id: &str| -> usize {
            material_idx
                .get(id)
                .copied()
                .unwrap_or(playfield_material_idx)
        };

        let mut flippers = Vec::new();
        let mut mechanisms = Vec::new();
        for mech_def in &table.mechanisms {
            match MechanismRuntime::from_def(mech_def, &mat_lookup, &hardware) {
                Err(fl) => flippers.push(fl),
                Ok(m) => mechanisms.push(m),
            }
        }

        // Initialize trough slot switch states right away
        for mech in &mechanisms {
            if let MechanismKind::Trough {
                slot_switch_idxs,
                balls_in_trough,
                ..
            } = &mech.kind
            {
                for (i, sw_opt) in slot_switch_idxs.iter().enumerate() {
                    if let Some(sw) = *sw_opt {
                        hardware.set_raw_switch(sw, (i as u8) < *balls_in_trough);
                    }
                }
            }
        }

        let (shaker_freq, shaker_amp) = table
            .wiring
            .shaker
            .as_ref()
            .map_or((24.0, 1.0), |s| (s.frequency_hz, s.max_amplitude));
        let cabinet = CabinetState::new(
            table.rules.general.tilt_bob_sensitivity,
            table.rules.general.tilt_warnings,
            shaker_freq,
            shaker_amp,
        );

        let sw_tilt_warning_idx = hardware.switch_index("sw_tilt_warning");
        let sw_tilt_idx = hardware.switch_index("sw_tilt");

        let sensor_hit_flags = vec![false; colliders.len()];
        let tuned_materials = compute_tuned_materials(&base_materials, tuning);

        Self {
            table,
            seed,
            tuning,
            tick: 0,
            rng: Xoshiro256PlusPlus::from_seed(seed),
            base_materials,
            tuned_materials,
            playfield_material_idx,
            glass_material_idx,
            has_explicit_glass_collider,
            colliders,
            bvh_collider_indices,
            unbounded_plane_indices,
            static_bvh,
            flippers,
            mechanisms,
            hardware,
            cabinet,
            balls: Vec::with_capacity(8),
            next_ball_id: 0,
            pending_inputs: Vec::with_capacity(8),
            sw_tilt_warning_idx,
            sw_tilt_idx,
            debug_capture_enabled: true,
            trajectory_preview_enabled: false,
            last_contacts_raw: Vec::with_capacity(32),
            last_impulses_debug: Vec::with_capacity(32),
            recent_fault_alerts: Vec::new(),
            bvh_scratch: Vec::with_capacity(32),
            tri_scratch: Vec::with_capacity(32),
            contacts_scratch: Vec::with_capacity(32),
            mech_contacts_scratch: Vec::with_capacity(16),
            rot_delta_scratch: Vec::with_capacity(8),
            cap_delta_scratch: Vec::with_capacity(8),
            sensor_hit_flags,
        }
    }

    #[inline]
    pub fn table(&self) -> &TablePackage {
        &self.table
    }

    #[inline]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    #[inline]
    pub fn tuning(&self) -> MachineTuning {
        self.tuning
    }

    pub fn set_tuning(&mut self, tuning: MachineTuning) {
        self.tuning = tuning;
        self.tuned_materials = compute_tuned_materials(&self.base_materials, tuning);
    }

    #[inline]
    pub fn tick(&self) -> u64 {
        self.tick
    }

    #[inline]
    pub fn time_us(&self) -> u64 {
        self.tick.saturating_mul(DT_MICROSECONDS)
    }

    #[inline]
    pub fn balls(&self) -> &[BallState] {
        &self.balls
    }

    #[inline]
    pub fn active_ball_count(&self) -> usize {
        self.balls.iter().filter(|b| b.in_play).count()
    }

    #[inline]
    pub fn flippers(&self) -> &[FlipperRuntime] {
        &self.flippers
    }

    #[inline]
    pub fn mechanisms(&self) -> &[MechanismRuntime] {
        &self.mechanisms
    }

    #[inline]
    pub fn cabinet(&self) -> &CabinetState {
        &self.cabinet
    }

    #[inline]
    pub fn cabinet_mut(&mut self) -> &mut CabinetState {
        &mut self.cabinet
    }

    #[inline]
    pub fn hardware(&self) -> &VirtualHardware {
        &self.hardware
    }

    #[inline]
    pub fn hardware_mut(&mut self) -> &mut VirtualHardware {
        &mut self.hardware
    }

    pub fn set_debug_capture(&mut self, enabled: bool) {
        self.debug_capture_enabled = enabled;
        if !enabled {
            self.last_contacts_raw.clear();
            self.last_impulses_debug.clear();
        }
    }

    pub fn set_trajectory_preview_enabled(&mut self, enabled: bool) {
        self.trajectory_preview_enabled = enabled;
    }

    pub fn reset_tilt_for_new_ball(&mut self) {
        self.cabinet.reset_for_new_ball();
        self.hardware.flippers_enabled = true;
    }

    pub fn trough_balls_remaining(&self) -> u8 {
        self.mechanisms
            .iter()
            .filter_map(|m| match m.kind {
                MechanismKind::Trough {
                    balls_in_trough, ..
                } => Some(balls_in_trough),
                _ => None,
            })
            .sum()
    }

    /// Places or repositions a ball at `(pos, vel, omega)` for training/testing (UX-8).
    pub fn place_ball(
        &mut self,
        ball_index: Option<usize>,
        pos: Vec3,
        vel: Vec3,
        omega: Vec3,
    ) -> usize {
        if let Some(idx) = ball_index {
            if let Some(b) = self.balls.get_mut(idx) {
                b.pos = pos;
                b.prev_pos = pos;
                b.vel = vel;
                b.omega = omega;
                b.orientation = Quat::IDENTITY;
                b.prev_orientation = Quat::IDENTITY;
                b.in_play = true;
                b.captured_by = None;
                return idx;
            }
        }
        // Reuse an out-of-play ball slot if available
        if let Some((idx, b)) = self
            .balls
            .iter_mut()
            .enumerate()
            .find(|(_, b)| !b.in_play)
        {
            b.pos = pos;
            b.prev_pos = pos;
            b.vel = vel;
            b.omega = omega;
            b.orientation = Quat::IDENTITY;
            b.prev_orientation = Quat::IDENTITY;
            b.in_play = true;
            b.captured_by = None;
            return idx;
        }
        let id = self.next_ball_id;
        self.next_ball_id += 1;
        let idx = self.balls.len();
        self.balls.push(BallState::new(id, pos, vel, omega, true));
        idx
    }

    /// Launches a ball from shooter lane or spawns one from the trough if needed.
    pub fn launch_ball(&mut self, speed_mps: Option<f64>) -> bool {
        let launch_spd = speed_mps.unwrap_or(2.65);
        // Check if an in-play ball is near the plunger / shooter lane
        let mut plunger_pos_dir = None;
        for mech in &self.mechanisms {
            if let MechanismKind::Plunger { pos, dir, .. } = mech.kind {
                plunger_pos_dir = Some((pos, dir));
                break;
            }
        }

        if let Some((p_pos, p_dir)) = plunger_pos_dir {
            for b in &mut self.balls {
                if b.in_play && b.captured_by.is_none() && (b.pos - p_pos).norm() < 0.08 {
                    b.vel = p_dir * launch_spd;
                    return true;
                }
            }
        }

        // Otherwise eject from trough or spawn at default shooter lane
        if self.eject_from_trough(Some(launch_spd)) {
            return true;
        }
        let spawn_pos = plunger_pos_dir
            .map(|(p, d)| p + d * 0.03)
            .unwrap_or_else(|| Vec3::new(0.492, 0.120, BALL_RADIUS_M));
        let dir = plunger_pos_dir.map(|(_, d)| d).unwrap_or(Vec3::UNIT_Y);
        self.place_ball(None, spawn_pos, dir * launch_spd, Vec3::ZERO);
        true
    }

    pub fn drain_ball(&mut self, ball_index: Option<usize>) -> bool {
        let target = if let Some(idx) = ball_index {
            self.balls.get_mut(idx).filter(|b| b.in_play)
        } else {
            self.balls.iter_mut().find(|b| b.in_play)
        };
        if let Some(b) = target {
            b.in_play = false;
            b.vel = Vec3::ZERO;
            b.omega = Vec3::ZERO;
            b.captured_by = None;
            for mech in &mut self.mechanisms {
                if let MechanismKind::Trough {
                    capacity,
                    balls_in_trough,
                    ..
                } = &mut mech.kind
                {
                    if *balls_in_trough < *capacity {
                        *balls_in_trough += 1;
                    }
                    break;
                }
            }
            true
        } else {
            false
        }
    }

    pub fn reset_balls(&mut self) {
        for b in &mut self.balls {
            b.in_play = false;
            b.vel = Vec3::ZERO;
            b.omega = Vec3::ZERO;
            b.captured_by = None;
        }
        for mech in &mut self.mechanisms {
            match &mut mech.kind {
                MechanismKind::Trough {
                    capacity,
                    balls_in_trough,
                    ..
                } => *balls_in_trough = *capacity,
                MechanismKind::Kicker { captured_ball, .. } => *captured_ball = None,
                _ => {}
            }
        }
    }

    fn eject_from_trough(&mut self, override_speed: Option<f64>) -> bool {
        let mut spawned = None;
        for mech in &mut self.mechanisms {
            if let MechanismKind::Trough {
                eject_pos,
                eject_vel,
                balls_in_trough,
                ..
            } = &mut mech.kind
            {
                if *balls_in_trough > 0 {
                    *balls_in_trough -= 1;
                    let vel = if let Some(spd) = override_speed {
                        eject_vel.normalize_or(Vec3::UNIT_Y) * spd
                    } else {
                        *eject_vel
                    };
                    spawned = Some((*eject_pos, vel));
                    break;
                }
            }
        }
        if let Some((pos, vel)) = spawned {
            self.place_ball(None, pos, vel, Vec3::ZERO);
            true
        } else {
            false
        }
    }

    pub fn push_input(&mut self, input: InputEvent) {
        self.pending_inputs.push(input);
    }

    pub fn apply_hardware_command(&mut self, cmd: HardwareCommand) {
        self.hardware.apply_command(&cmd, self.tick);

        match cmd {
            HardwareCommand::DropTargetReset {
                bank_id,
                target_ids,
            } => {
                let now_us = self.time_us();
                for mech in &mut self.mechanisms {
                    if let MechanismKind::DropTarget {
                        bank_id: t_bank,
                        pos,
                        width,
                        thickness,
                        dropped,
                        ..
                    } = &mut mech.kind
                    {
                        let matches_bank = bank_id
                            .as_ref()
                            .is_some_and(|bid| t_bank.as_ref() == Some(bid));
                        let matches_id = target_ids.iter().any(|id| id == &mech.id);
                        let reset_all = bank_id.is_none() && target_ids.is_empty();
                        if (matches_bank || matches_id || reset_all) && *dropped {
                            if crate::mechanisms::is_drop_target_blocked(
                                &self.balls,
                                *pos,
                                *width,
                                *thickness,
                            ) {
                                let alert = FaultAlert {
                                    mechanism_id: mech.id.clone(),
                                    message: "Drop target reset blocked by ball on top".to_string(),
                                    time_us: now_us,
                                };
                                self.hardware.push_fault(alert);
                            } else {
                                *dropped = false;
                            }
                        }
                    }
                }
                for fault in self.hardware.drain_fault_alerts() {
                    self.push_recent_fault(fault);
                }
            }
            HardwareCommand::DropPostSet { mechanism_id, up } => {
                for mech in &mut self.mechanisms {
                    if mech.id == mechanism_id {
                        if let MechanismKind::DropPost { target_up, .. } = &mut mech.kind {
                            *target_up = up;
                        }
                    }
                }
            }
            HardwareCommand::ShakerPulse {
                duration_ms,
                intensity,
            } => {
                self.cabinet.trigger_shaker(duration_ms, intensity);
            }
            HardwareCommand::KickTrough { trough_id, count } => {
                for _ in 0..count {
                    let mut spawned = None;
                    for mech in &mut self.mechanisms {
                        if mech.id == trough_id || trough_id.is_empty() {
                            if let MechanismKind::Trough {
                                eject_pos,
                                eject_vel,
                                balls_in_trough,
                                ..
                            } = &mut mech.kind
                            {
                                if *balls_in_trough > 0 {
                                    *balls_in_trough -= 1;
                                    spawned = Some((*eject_pos, *eject_vel));
                                    break;
                                }
                            }
                        }
                    }
                    if let Some((p, v)) = spawned {
                        self.place_ball(None, p, v, Vec3::ZERO);
                    }
                }
            }
            HardwareCommand::LaunchBall {
                trough_id,
                auto_plunge,
            } => {
                let mut spawned = None;
                for mech in &mut self.mechanisms {
                    let id_ok = trough_id.as_ref().map_or(true, |tid| tid == &mech.id);
                    if id_ok {
                        if let MechanismKind::Trough {
                            eject_pos,
                            eject_vel,
                            balls_in_trough,
                            ..
                        } = &mut mech.kind
                        {
                            if *balls_in_trough > 0 {
                                *balls_in_trough -= 1;
                                spawned = Some((*eject_pos, *eject_vel));
                                break;
                            }
                        }
                    }
                }
                if let Some((p, v)) = spawned {
                    self.place_ball(None, p, v, Vec3::ZERO);
                }
                if auto_plunge {
                    for mech in &mut self.mechanisms {
                        if let MechanismKind::Plunger {
                            auto_plunge_coil_idx: Some(ci),
                            ..
                        } = mech.kind
                        {
                            self.hardware.fire_coil_idx(ci, None, 1.0, Vec3::ZERO);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub fn step_us(&mut self, dt_us: u64) -> u64 {
        let ticks = dt_us / DT_MICROSECONDS;
        for _ in 0..ticks {
            self.step_tick();
        }
        ticks
    }

    /// Advances the entire physics and virtual hardware simulation by one fixed `100 µs` tick (10 kHz).
    pub fn step_tick(&mut self) {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;

        // 1. Apply queued player inputs immediately (LM-3: < 1 ms latency)
        for i in 0..self.pending_inputs.len() {
            let ev = self.pending_inputs[i];
            match ev {
                InputEvent::LeftFlipper(pressed) => {
                    for fl in &mut self.flippers {
                        if fl.button_input == FlipperButtonBinding::Left {
                            fl.button_pressed = pressed;
                        }
                    }
                }
                InputEvent::RightFlipper(pressed) => {
                    for fl in &mut self.flippers {
                        if fl.button_input == FlipperButtonBinding::Right {
                            fl.button_pressed = pressed;
                        }
                    }
                }
                InputEvent::ActionButton(pressed) => {
                    for fl in &mut self.flippers {
                        if fl.button_input == FlipperButtonBinding::ActionButton {
                            fl.button_pressed = pressed;
                        }
                    }
                }
                InputEvent::PlungerPull(norm) => {
                    let clamped = norm.clamp(0.0, 1.0);
                    for mech in &mut self.mechanisms {
                        if let MechanismKind::Plunger {
                            max_pull_m,
                            target_pull_m,
                            released,
                            ..
                        } = &mut mech.kind
                        {
                            *target_pull_m = clamped * *max_pull_m;
                            *released = false;
                        }
                    }
                }
                InputEvent::PlungerRelease => {
                    for mech in &mut self.mechanisms {
                        if let MechanismKind::Plunger { released, .. } = &mut mech.kind {
                            *released = true;
                        }
                    }
                }
                InputEvent::Nudge { fx, fy } => {
                    self.cabinet.apply_nudge(fx, fy);
                }
                _ => {}
            }
        }
        self.pending_inputs.clear();

        // 2. Step cabinet mass-spring, tilt bob pendulum, and shaker
        let a_inertial = self
            .cabinet
            .step(DT_SECONDS, self.tuning.shaker_perturbation);
        if self.cabinet.warned_this_tick {
            if let Some(sw) = self.sw_tilt_warning_idx {
                self.hardware.pulse_switch(sw, tick, 8_000);
            }
        }
        if self.cabinet.tilted_this_tick {
            if let Some(sw) = self.sw_tilt_idx {
                self.hardware.pulse_switch(sw, tick, 12_000);
            }
        }

        // 3. Step virtual hardware timers & switch debounce/scan queues
        self.hardware.step(DT_SECONDS, tick);

        // 4. Step flippers
        for fl in &mut self.flippers {
            fl.step(
                DT_SECONDS,
                self.tuning.flipper_power,
                self.cabinet.tilted,
                &mut self.hardware,
                tick,
            );
        }

        // 5. Step mechanism kinematics & handle trough ejects
        let slope_rad = self.tuning.slope_deg.to_radians();
        let spawns = step_mechanisms_kinematics(
            &mut self.mechanisms,
            &mut self.balls,
            &mut self.hardware,
            &mut self.rng,
            DT_SECONDS,
            tick,
            slope_rad,
            self.cabinet.tilted,
        );
        for t_idx in spawns {
            if let MechanismKind::Trough {
                eject_pos,
                eject_vel,
                ..
            } = self.mechanisms[t_idx].kind
            {
                self.place_ball(None, eject_pos, eject_vel, Vec3::ZERO);
            }
        }

        // 6. Save prev state and integrate external forces onto free in-play balls
        let a_grav = gravity_for_slope_deg(self.tuning.slope_deg);
        for b in &mut self.balls {
            b.save_prev();
            b.last_surface = None;
            if b.in_play && b.captured_by.is_none() {
                let a_drag = aerodynamic_drag_accel(b.vel, b.radius, b.mass);
                b.vel += (a_grav + a_drag + a_inertial) * DT_SECONDS;
            }
        }

        // Clear sensor flags for this tick
        for flag in &mut self.sensor_hit_flags {
            *flag = false;
        }
        if self.debug_capture_enabled {
            self.last_contacts_raw.clear();
            self.last_impulses_debug.clear();
        }

        // 7 & 8. Single-pass Continuous Swept-Sphere CCD + Simultaneous Resting Contacts (PH-5, PH-6)
        // For 99.8% of ticks (no mid-step TOI > 1e-6), zero duplicate BVH/mechanism queries occur!
        self.contacts_scratch.clear();
        let n_balls = self.balls.len();
        for b_idx in 0..n_balls {
            if !self.balls[b_idx].in_play || self.balls[b_idx].captured_by.is_some() {
                continue;
            }
            let mut rem_dt = DT_SECONDS;
            let mut bounced = false;
            for _sub in 0..3 {
                if rem_dt <= 1e-9 {
                    break;
                }
                let p0 = self.balls[b_idx].pos;
                let p1 = p0 + self.balls[b_idx].vel * rem_dt;
                let r = self.balls[b_idx].radius;

                let ball_contacts_start = self.contacts_scratch.len();
                let mut earliest_toi = f64::INFINITY;
                let mut earliest_contact: Option<ActiveContact> = None;

                // A) Playfield wood + heightmap
                if let Some(hit) = swept_sphere_vs_playfield(
                    p0,
                    p1,
                    r,
                    self.table.dimensions.width,
                    self.table.dimensions.length,
                    self.table.dimensions.playfield_z,
                    self.table.dimensions.height_map.as_ref(),
                ) {
                    let mat = self.tuned_materials[self.playfield_material_idx];
                    let contact = ActiveContact::new(
                        b_idx,
                        &self.balls,
                        ContactTarget::Static {
                            v_surface: Vec3::ZERO,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Playfield,
                    );
                    if hit.toi > 1e-6 {
                        if hit.toi < earliest_toi {
                            earliest_toi = hit.toi;
                            earliest_contact = Some(contact);
                        }
                    } else {
                        self.contacts_scratch.push(contact);
                    }
                }

                // B) Synthesized glass ceiling if no explicit glass collider
                if self.tuning.glass_enabled && !self.has_explicit_glass_collider {
                    if let Some(hit) = crate::collision::swept_sphere_vs_plane(
                        p0,
                        p1,
                        r,
                        Vec3::new(0.0, 0.0, self.table.dimensions.glass_height),
                        -Vec3::UNIT_Z,
                        Some(Vec3::new(0.0, 0.0, self.table.dimensions.glass_height)),
                        Some(Vec3::new(
                            self.table.dimensions.width,
                            self.table.dimensions.length,
                            self.table.dimensions.glass_height,
                        )),
                    ) {
                        let mat = self.tuned_materials[self.glass_material_idx];
                        let contact = ActiveContact::new(
                            b_idx,
                            &self.balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Glass,
                        );
                        if hit.toi > 1e-6 {
                            if hit.toi < earliest_toi {
                                earliest_toi = hit.toi;
                                earliest_contact = Some(contact);
                            }
                        } else {
                            self.contacts_scratch.push(contact);
                        }
                    }
                }

                // C) Unbounded static planes + BVH static colliders
                self.bvh_scratch.clear();
                self.static_bvh
                    .query_swept_sphere(p0, p1, r + 1e-4, &mut self.bvh_scratch);

                for &col_idx in self.unbounded_plane_indices.iter().chain(
                    self.bvh_scratch
                        .iter()
                        .map(|&bi| &self.bvh_collider_indices[bi as usize]),
                ) {
                    let col = &self.colliders[col_idx];
                    if col.role == ColliderRole::Glass && !self.tuning.glass_enabled {
                        continue;
                    }
                    let hits = col.swept_sphere(p0, p1, r, &mut self.tri_scratch);
                    if col.is_sensor {
                        if hits[0].is_some() || hits[1].is_some() {
                            self.sensor_hit_flags[col_idx] = true;
                        }
                        continue;
                    }
                    for hit in hits.into_iter().flatten() {
                        let mat = self.tuned_materials[col.material_idx];
                        let contact = ActiveContact::new(
                            b_idx,
                            &self.balls,
                            ContactTarget::Static {
                                v_surface: Vec3::ZERO,
                            },
                            hit.toi,
                            hit.point,
                            hit.normal,
                            hit.penetration,
                            mat,
                            ContactSource::Collider(col_idx),
                        );
                        if hit.toi > 1e-6 {
                            if hit.toi < earliest_toi {
                                earliest_toi = hit.toi;
                                earliest_contact = Some(contact);
                            }
                        } else {
                            self.contacts_scratch.push(contact);
                        }
                    }
                }

                // D) Dynamic flippers and mechanisms
                self.mech_contacts_scratch.clear();
                gather_mechanism_contacts(
                    b_idx,
                    p0,
                    p1,
                    &self.balls,
                    &self.flippers,
                    &self.mechanisms,
                    &self.tuned_materials,
                    &mut self.mech_contacts_scratch,
                );
                for &c in &self.mech_contacts_scratch {
                    if c.toi > 1e-6 {
                        if c.toi < earliest_toi {
                            earliest_toi = c.toi;
                            earliest_contact = Some(c);
                        }
                    } else {
                        self.contacts_scratch.push(c);
                    }
                }

                if let Some(mut contact) = earliest_contact {
                    bounced = true;
                    // Discard resting contacts collected before the bounce; solve the swept impact
                    self.contacts_scratch.truncate(ball_contacts_start);
                    let adv = earliest_toi.clamp(0.0, 1.0);
                    let p_hit = p0 + (p1 - p0) * adv;
                    self.balls[b_idx].pos = p_hit;
                    contact.r_a = contact.point - p_hit;

                    self.mech_contacts_scratch.clear();
                    self.mech_contacts_scratch.push(contact);
                    self.rot_delta_scratch.clear();
                    self.cap_delta_scratch.clear();

                    solve_contacts(
                        &mut self.balls,
                        &mut self.mech_contacts_scratch,
                        rem_dt * adv,
                        &mut self.rng,
                        &mut self.rot_delta_scratch,
                        &mut self.cap_delta_scratch,
                    );
                    self.record_contact_effects(true);
                    process_mechanism_post_solve(
                        &self.mech_contacts_scratch,
                        &self.rot_delta_scratch,
                        &self.cap_delta_scratch,
                        &mut self.flippers,
                        &mut self.mechanisms,
                        &mut self.balls,
                        &mut self.hardware,
                        &mut self.rng,
                        rem_dt * adv,
                        tick,
                        self.cabinet.tilted,
                    );
                    rem_dt *= 1.0 - adv;
                } else {
                    self.balls[b_idx].pos = p1;
                    rem_dt = 0.0;
                    break;
                }
            }

            if bounced {
                if rem_dt > 1e-9 {
                    let dp = self.balls[b_idx].vel * rem_dt;
                    self.balls[b_idx].pos += dp;
                }
                // Gather final resting contacts at post-bounce position
                let p = self.balls[b_idx].pos;
                let r = self.balls[b_idx].radius;
                if let Some(hit) = swept_sphere_vs_playfield(
                    p,
                    p,
                    r,
                    self.table.dimensions.width,
                    self.table.dimensions.length,
                    self.table.dimensions.playfield_z,
                    self.table.dimensions.height_map.as_ref(),
                ) {
                    let mat = self.tuned_materials[self.playfield_material_idx];
                    self.contacts_scratch.push(ActiveContact::new(
                        b_idx,
                        &self.balls,
                        ContactTarget::Static {
                            v_surface: Vec3::ZERO,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        mat,
                        ContactSource::Playfield,
                    ));
                }
            }
        }

        // Ball-ball pairs (`j > b_idx`)
        for b_idx in 0..n_balls {
            if !self.balls[b_idx].in_play || self.balls[b_idx].captured_by.is_some() {
                continue;
            }
            for j in (b_idx + 1)..n_balls {
                if !self.balls[j].in_play || self.balls[j].captured_by.is_some() {
                    continue;
                }
                if let Some(hit) = swept_sphere_vs_moving_sphere(
                    self.balls[b_idx].prev_pos,
                    self.balls[b_idx].pos,
                    self.balls[b_idx].radius,
                    self.balls[j].prev_pos,
                    self.balls[j].pos,
                    self.balls[j].radius,
                ) {
                    let steel_mat = RuntimeMaterial {
                        e0: 0.90,
                        k: 0.01,
                        mu: 0.08,
                        dispersion: 0.0,
                        rolling_resistance: 0.0,
                        surface_kind: SurfaceKind::Metal,
                    };
                    self.contacts_scratch.push(ActiveContact::new(
                        b_idx,
                        &self.balls,
                        ContactTarget::Ball(j),
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        steel_mat,
                        ContactSource::Ball(j),
                    ));
                }
            }
        }

        // Solve all simultaneous multi-contacts (8 iterations)
        self.rot_delta_scratch.clear();
        self.cap_delta_scratch.clear();
        solve_contacts(
            &mut self.balls,
            &mut self.contacts_scratch,
            DT_SECONDS,
            &mut self.rng,
            &mut self.rot_delta_scratch,
            &mut self.cap_delta_scratch,
        );
        self.record_contact_effects(false);
        process_mechanism_post_solve(
            &self.contacts_scratch,
            &self.rot_delta_scratch,
            &self.cap_delta_scratch,
            &mut self.flippers,
            &mut self.mechanisms,
            &mut self.balls,
            &mut self.hardware,
            &mut self.rng,
            DT_SECONDS,
            tick,
            self.cabinet.tilted,
        );

        // 9. Update sensor switches & physical collider switches
        for (col_idx, col) in self.colliders.iter().enumerate() {
            if col.is_sensor {
                if let Some(sw_idx) = col.switch_idx {
                    self.hardware
                        .set_raw_switch(sw_idx, self.sensor_hit_flags[col_idx]);
                }
            }
        }

        // 10. Integrate ball orientation quaternions + throttled continuous rolling audio
        for b in &mut self.balls {
            if !b.in_play || b.captured_by.is_some() {
                continue;
            }
            if b.pos.y < -0.15 || b.pos.z < -0.25 {
                b.in_play = false;
                b.vel = Vec3::ZERO;
                b.omega = Vec3::ZERO;
                continue;
            }
            let dq = Quat::from_scaled_axis(b.omega * DT_SECONDS);
            b.orientation = (dq * b.orientation).normalize();

            if tick % 50 == 0 {
                if let Some(surf) = b.last_surface {
                    let spd = b.vel.norm();
                    if spd > 0.08 {
                        self.hardware.push_audio(AudioEvent {
                            kind: AudioEventKind::Roll,
                            surface: Some(surf),
                            pos: b.pos,
                            impulse: 0.0,
                            speed: spd,
                            cue_id: None,
                            channel: AudioChannel::Mechanical,
                        });
                    }
                }
            }
        }

        // Collect any newly generated fault alerts for Snapshot display
        for fault in self.hardware.drain_fault_alerts() {
            self.push_recent_fault(fault);
        }
    }

    fn record_contact_effects(&mut self, from_mech_scratch: bool) {
        let slice = if from_mech_scratch {
            &self.mech_contacts_scratch
        } else {
            &self.contacts_scratch
        };
        for c in slice {
            if let ContactSource::Collider(col_idx) = c.source {
                if let Some(sw_idx) = self.colliders[col_idx].switch_idx {
                    if c.j_n_accum >= 0.01 {
                        self.hardware.pulse_switch(sw_idx, self.tick, 8_000);
                    }
                }
            }

            if c.j_n_accum >= 0.008 && -c.v_n_init >= 0.25 {
                self.hardware.push_audio(AudioEvent {
                    kind: AudioEventKind::Impact,
                    surface: Some(c.surface_kind),
                    pos: c.point,
                    impulse: c.j_n_accum,
                    speed: -c.v_n_init,
                    cue_id: None,
                    channel: AudioChannel::Mechanical,
                });
            }

            if self.debug_capture_enabled && self.last_contacts_raw.len() < 32 {
                self.last_contacts_raw.push((
                    self.balls[c.ball_a].id,
                    c.source,
                    c.point,
                    c.normal,
                    c.j_n_accum,
                    c.j_t_accum.norm(),
                ));
                let total_imp = c.normal * c.j_n_accum + c.j_t_accum;
                if total_imp.norm_sq() > 1e-10 {
                    self.last_impulses_debug.push(ImpulseDebug {
                        pos: c.point,
                        impulse: total_imp,
                    });
                }
            }
        }
    }

    fn push_recent_fault(&mut self, alert: FaultAlert) {
        if self.recent_fault_alerts.len() >= 16 {
            self.recent_fault_alerts.remove(0);
        }
        self.recent_fault_alerts.push(alert);
    }

    pub fn drain_switch_events(&mut self) -> Vec<SwitchEvent> {
        self.hardware.drain_switch_events()
    }

    pub fn drain_audio_events(&mut self) -> Vec<AudioEvent> {
        self.hardware.drain_audio_events()
    }

    pub fn drain_fault_alerts(&mut self) -> Vec<FaultAlert> {
        core::mem::take(&mut self.recent_fault_alerts)
    }

    /// Computes a non-mutating predicted trajectory preview for `ball_index` (UX-12).
    pub fn predict_trajectory(
        &self,
        ball_index: usize,
        horizon_s: f64,
        sample_step_s: f64,
    ) -> Vec<Vec3> {
        let Some(src_ball) = self.balls.get(ball_index) else {
            return Vec::new();
        };
        if !src_ball.in_play {
            return Vec::new();
        }
        let dt = DT_SECONDS;
        let total_steps = ((horizon_s.max(0.0) / dt).round() as usize).min(20_000);
        let sample_every = ((sample_step_s.max(dt) / dt).round() as usize).max(1);
        let a_grav = gravity_for_slope_deg(self.tuning.slope_deg);

        let mut pts = Vec::with_capacity(total_steps / sample_every + 2);
        pts.push(src_ball.pos);

        let mut local_rng = self.rng.clone();
        let mut bvh_s = Vec::with_capacity(16);
        let mut tri_s = Vec::with_capacity(16);
        let mut rot_s = Vec::new();
        let mut cap_s = Vec::new();
        let mut ball_slice = [src_ball.clone()];

        for step in 1..=total_steps {
            let (p0, p1, b_radius) = {
                let b = &mut ball_slice[0];
                b.save_prev();
                let a_drag = aerodynamic_drag_accel(b.vel, b.radius, b.mass);
                b.vel += (a_grav + a_drag) * dt;
                let p0 = b.pos;
                let p1 = p0 + b.vel * dt;
                b.pos = p1;
                (p0, p1, b.radius)
            };

            let mut contacts = Vec::new();
            if let Some(hit) = swept_sphere_vs_playfield(
                p0,
                p1,
                b_radius,
                self.table.dimensions.width,
                self.table.dimensions.length,
                self.table.dimensions.playfield_z,
                self.table.dimensions.height_map.as_ref(),
            ) {
                contacts.push(ActiveContact::new(
                    0,
                    &ball_slice,
                    ContactTarget::Static {
                        v_surface: Vec3::ZERO,
                    },
                    hit.toi,
                    hit.point,
                    hit.normal,
                    hit.penetration,
                    self.tuned_materials[self.playfield_material_idx],
                    ContactSource::Playfield,
                ));
            }
            bvh_s.clear();
            self.static_bvh
                .query_swept_sphere(p0, p1, b_radius, &mut bvh_s);
            for &bi in &bvh_s {
                let col_idx = self.bvh_collider_indices[bi as usize];
                let col = &self.colliders[col_idx];
                if col.is_sensor || (col.role == ColliderRole::Glass && !self.tuning.glass_enabled)
                {
                    continue;
                }
                for hit in col
                    .swept_sphere(p0, p1, b_radius, &mut tri_s)
                    .into_iter()
                    .flatten()
                {
                    contacts.push(ActiveContact::new(
                        0,
                        &ball_slice,
                        ContactTarget::Static {
                            v_surface: Vec3::ZERO,
                        },
                        hit.toi,
                        hit.point,
                        hit.normal,
                        hit.penetration,
                        self.tuned_materials[col.material_idx],
                        ContactSource::Collider(col_idx),
                    ));
                }
            }
            if !contacts.is_empty() {
                rot_s.clear();
                cap_s.clear();
                solve_contacts(
                    &mut ball_slice,
                    &mut contacts,
                    dt,
                    &mut local_rng,
                    &mut rot_s,
                    &mut cap_s,
                );
            }

            if step % sample_every == 0 {
                pts.push(ball_slice[0].pos);
            }
        }
        pts
    }

    /// Deterministic FNV-1a 64-bit state hash across PRNG, balls, flippers, mechanisms,
    /// cabinet state, and switches (PH-3).
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        fnv_u64(&mut h, self.tick);
        for w in self.rng.state() {
            fnv_u64(&mut h, w);
        }
        fnv_u64(&mut h, self.balls.len() as u64);
        for b in &self.balls {
            fnv_u64(&mut h, b.id as u64);
            fnv_u64(&mut h, b.in_play as u64);
            fnv_vec3(&mut h, b.pos);
            fnv_vec3(&mut h, b.vel);
            fnv_f64(&mut h, b.orientation.x);
            fnv_f64(&mut h, b.orientation.y);
            fnv_f64(&mut h, b.orientation.z);
            fnv_f64(&mut h, b.orientation.w);
            fnv_vec3(&mut h, b.omega);
        }
        for fl in &self.flippers {
            fnv_f64(&mut h, fl.angle_rad);
            fnv_f64(&mut h, fl.angular_vel);
            fnv_u64(&mut h, fl.energized as u64);
            fnv_u64(&mut h, fl.eos_tripped as u64);
        }
        for mech in &self.mechanisms {
            match &mech.kind {
                MechanismKind::DropPost { extension, .. } => fnv_f64(&mut h, *extension),
                MechanismKind::DropTarget {
                    dropped,
                    height_frac,
                    ..
                } => {
                    fnv_u64(&mut h, *dropped as u64);
                    fnv_f64(&mut h, *height_frac);
                }
                MechanismKind::MotorizedTarget {
                    u, jammed, center, ..
                } => {
                    fnv_f64(&mut h, *u);
                    fnv_u64(&mut h, *jammed as u64);
                    fnv_vec3(&mut h, *center);
                }
                MechanismKind::VerticalSpinner {
                    angle_rad,
                    angular_vel,
                    ..
                }
                | MechanismKind::HorizontalSpinner {
                    angle_rad,
                    angular_vel,
                    ..
                }
                | MechanismKind::OneWayGate {
                    angle_rad,
                    angular_vel,
                    ..
                }
                | MechanismKind::Diverter {
                    angle_rad,
                    angular_vel,
                    ..
                } => {
                    fnv_f64(&mut h, *angle_rad);
                    fnv_f64(&mut h, *angular_vel);
                }
                MechanismKind::CaptiveBall { pos_u, vel_u, .. } => {
                    fnv_f64(&mut h, *pos_u);
                    fnv_f64(&mut h, *vel_u);
                }
                MechanismKind::Plunger {
                    tip_disp_m,
                    tip_vel_mps,
                    ..
                } => {
                    fnv_f64(&mut h, *tip_disp_m);
                    fnv_f64(&mut h, *tip_vel_mps);
                }
                MechanismKind::Trough {
                    balls_in_trough, ..
                } => fnv_u64(&mut h, *balls_in_trough as u64),
                MechanismKind::Kicker {
                    captured_ball,
                    hold_elapsed_s,
                    ..
                } => {
                    fnv_u64(&mut h, captured_ball.map_or(u64::MAX, |i| i as u64));
                    fnv_f64(&mut h, *hold_elapsed_s);
                }
                MechanismKind::StandupTarget { flex_offset, .. } => fnv_f64(&mut h, *flex_offset),
                MechanismKind::PopBumper { skirt_offset, .. } => fnv_f64(&mut h, *skirt_offset),
                MechanismKind::Slingshot { cooldown_s, .. } => fnv_f64(&mut h, *cooldown_s),
                MechanismKind::OpticalTarget { angle_rad, .. } => fnv_f64(&mut h, *angle_rad),
                MechanismKind::Magnet { active, .. } => fnv_u64(&mut h, *active as u64),
            }
        }
        fnv_vec3(&mut h, self.cabinet.offset);
        fnv_vec3(&mut h, self.cabinet.vel);
        fnv_f64(&mut h, self.cabinet.tilt_bob_angle[0]);
        fnv_f64(&mut h, self.cabinet.tilt_bob_angle[1]);
        fnv_u64(&mut h, self.cabinet.tilt_warnings as u64);
        fnv_u64(&mut h, self.cabinet.tilted as u64);
        for sw in self.hardware.switches() {
            fnv_u64(&mut h, sw.reported_closed as u64);
        }
        h
    }

    /// Builds an interpolated `FrameSnapshot` for presentation & audio consumers (PH-2).
    pub fn build_frame_snapshot(&self, interp_alpha: f64) -> FrameSnapshot {
        let a = interp_alpha.clamp(0.0, 1.0);
        let balls = self
            .balls
            .iter()
            .map(|b| BallSnapshot {
                id: b.id,
                pos: b.prev_pos.lerp(b.pos, a),
                vel: b.vel,
                orientation: b.prev_orientation.slerp(b.orientation, a),
                omega: b.omega,
                radius: b.radius,
                in_play: b.in_play,
                slip_speed: b.slip_speed,
            })
            .collect();

        let flippers = self.flippers.iter().map(|f| f.snapshot(a)).collect();
        let mechanisms = self.mechanisms.iter().map(|m| m.snapshot(a)).collect();
        let trajectory_preview = if self.trajectory_preview_enabled {
            self.predict_trajectory(0, 0.35, 0.01)
        } else {
            Vec::new()
        };

        let contacts = self
            .last_contacts_raw
            .iter()
            .map(
                |&(ball_id, src, point, normal, normal_impulse, tangent_impulse)| {
                    let collider_id = match src {
                        ContactSource::Playfield => "playfield".to_string(),
                        ContactSource::Glass => "glass".to_string(),
                        ContactSource::Ball(_) => "ball".to_string(),
                        ContactSource::Collider(i) => self.colliders[i].id.clone(),
                        ContactSource::Flipper(i) => self.flippers[i].id.clone(),
                        ContactSource::Mechanism(i) => self.mechanisms[i].id.clone(),
                    };
                    ContactDebug {
                        ball_id,
                        collider_id,
                        point,
                        normal,
                        normal_impulse,
                        tangent_impulse,
                    }
                },
            )
            .collect();

        FrameSnapshot {
            tick: self.tick,
            time_us: self.time_us(),
            interp_alpha: a,
            balls,
            flippers,
            mechanisms,
            lamps: self.hardware.lamp_snapshots(),
            switches: self.hardware.switch_snapshots(),
            cabinet: self.cabinet.snapshot(a),
            lcd: Default::default(),
            debug: DebugSnapshot {
                contacts,
                impulses: self.last_impulses_debug.clone(),
                trajectory_preview,
                active_coils: self.hardware.active_coils(),
            },
            audio_events: self.hardware.pending_audio_events().to_vec(),
            workshop: None,
            replay_state: ReplayStatus::Idle,
            fault_alerts: self.recent_fault_alerts.clone(),
            paused: false,
            slow_mo_scale: 1.0,
            state_hash: self.state_hash(),
        }
    }

    #[inline]
    pub fn snapshot(&self, interp_alpha: f64) -> FrameSnapshot {
        self.build_frame_snapshot(interp_alpha)
    }
}

fn compute_tuned_materials(
    base: &[RuntimeMaterial],
    tuning: MachineTuning,
) -> Vec<RuntimeMaterial> {
    let wax = tuning.wax_level.clamp(0.0, 1.0);
    let wear = tuning.rubber_wear.clamp(0.0, 1.0);
    // At default wax = 0.5 => scale = 1.0; at default wear = 0.0 => scale = 1.0.
    let wood_mu_scale = 1.20 - 0.40 * wax;
    let wood_crr_scale = 1.30 - 0.60 * wax;
    let rubber_e0_scale = 1.0 - 0.22 * wear;
    let rubber_mu_scale = 1.0 - 0.20 * wear;

    base.iter()
        .map(|m| {
            let mut out = *m;
            match m.surface_kind {
                SurfaceKind::Wood => {
                    out.mu *= wood_mu_scale;
                    out.rolling_resistance *= wood_crr_scale;
                }
                SurfaceKind::Rubber => {
                    out.e0 *= rubber_e0_scale;
                    out.mu *= rubber_mu_scale;
                }
                _ => {}
            }
            out
        })
        .collect()
}

#[inline]
fn fnv_u64(hash: &mut u64, v: u64) {
    *hash ^= v;
    *hash = hash.wrapping_mul(0x0100_0000_01b3);
}

#[inline]
fn fnv_f64(hash: &mut u64, v: f64) {
    let norm = if v == 0.0 { 0.0 } else { v };
    fnv_u64(hash, norm.to_bits());
}

#[inline]
fn fnv_vec3(hash: &mut u64, v: Vec3) {
    fnv_f64(hash, v.x);
    fnv_f64(hash, v.y);
    fnv_f64(hash, v.z);
}
