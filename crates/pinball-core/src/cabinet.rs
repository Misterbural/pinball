use pinball_schema::{CabinetSnapshot, Vec3, GRAVITY_MPS2};

/// Damped mass-spring cabinet frame, simulated tilt bob pendulum, and shaker perturbation
/// (PH-14, PH-15, PH-16, UX-3).
#[derive(Debug, Clone, PartialEq)]
pub struct CabinetState {
    pub offset: Vec3,
    pub prev_offset: Vec3,
    pub vel: Vec3,
    pub stiffness: f64,
    pub damping: f64,
    /// Queued shove acceleration impulse (`m/s` remaining to inject smoothly over `shove_timer_s`).
    shove_vel_pending: Vec3,
    shove_timer_s: f64,
    /// Simulated 2D tilt bob pendulum angles `(theta_x, theta_y)` in radians.
    pub tilt_bob_angle: [f64; 2],
    pub tilt_bob_vel: [f64; 2],
    pub tilt_bob_length_m: f64,
    pub tilt_bob_damping: f64,
    pub tilt_bob_sensitivity: f64,
    pub max_tilt_warnings: u8,
    pub tilt_warnings: u8,
    pub tilted: bool,
    pub ring_cooldown_s: f64,
    /// Edge flags set for the current tick (consumed by `PhysicsWorld`).
    pub warned_this_tick: bool,
    pub tilted_this_tick: bool,
    /// Active shaker motor state (PH-16).
    pub shaker_remaining_s: f64,
    pub shaker_intensity: f64,
    pub shaker_frequency_hz: f64,
    pub shaker_max_amplitude: f64,
    shaker_phase_rad: f64,
}

impl Default for CabinetState {
    fn default() -> Self {
        Self::new(1.0, 2, 24.0, 1.0)
    }
}

impl CabinetState {
    pub fn new(
        tilt_bob_sensitivity: f64,
        max_tilt_warnings: u8,
        shaker_frequency_hz: f64,
        shaker_max_amplitude: f64,
    ) -> Self {
        Self {
            offset: Vec3::ZERO,
            prev_offset: Vec3::ZERO,
            vel: Vec3::ZERO,
            stiffness: 180.0,
            damping: 10.0,
            shove_vel_pending: Vec3::ZERO,
            shove_timer_s: 0.0,
            tilt_bob_angle: [0.0, 0.0],
            tilt_bob_vel: [0.0, 0.0],
            tilt_bob_length_m: 0.14,
            tilt_bob_damping: 0.35,
            tilt_bob_sensitivity: tilt_bob_sensitivity.max(0.1),
            max_tilt_warnings,
            tilt_warnings: 0,
            tilted: false,
            ring_cooldown_s: 0.0,
            warned_this_tick: false,
            tilted_this_tick: false,
            shaker_remaining_s: 0.0,
            shaker_intensity: 0.0,
            shaker_frequency_hz: shaker_frequency_hz.max(1.0),
            shaker_max_amplitude: shaker_max_amplitude.max(0.0),
            shaker_phase_rad: 0.0,
        }
    }

    /// Resets tilt warnings and settles the pendulum for a new ball.
    pub fn reset_for_new_ball(&mut self) {
        self.tilt_warnings = 0;
        self.tilted = false;
        self.tilt_bob_angle = [0.0, 0.0];
        self.tilt_bob_vel = [0.0, 0.0];
        self.ring_cooldown_s = 0.0;
        self.warned_this_tick = false;
        self.tilted_this_tick = false;
    }

    /// Applies a player nudge command (`fx` across +X, `fy` up +Y).
    pub fn apply_nudge(&mut self, fx: f64, fy: f64) {
        if !fx.is_finite() || !fy.is_finite() {
            return;
        }
        // Standard nudge gain: `fx = 1.0` imparts ~0.24 m/s over a crisp 10 ms shove,
        // enough to execute a nudge pass without immediate tilt, while stacked/hard nudges trip the bob.
        const NUDGE_VEL_GAIN: f64 = 0.24;
        const SHOVE_DURATION_S: f64 = 0.010;
        let dv = Vec3::new(fx * NUDGE_VEL_GAIN, fy * NUDGE_VEL_GAIN, 0.0);
        self.shove_vel_pending += dv;
        self.shove_timer_s = SHOVE_DURATION_S;
    }

    /// Triggers a shaker motor burst (PH-16).
    pub fn trigger_shaker(&mut self, duration_ms: f64, intensity: f64) {
        if duration_ms > 0.0 && intensity > 0.0 {
            self.shaker_remaining_s = self.shaker_remaining_s.max(duration_ms * 0.001);
            self.shaker_intensity = intensity.clamp(0.0, 1.0);
        }
    }

    /// Advances cabinet spring-damper, tilt bob pendulum, and shaker by `dt`.
    ///
    /// Returns the **inertial acceleration** `-a_cabinet` experienced by balls in the
    /// playfield local frame.
    pub fn step(&mut self, dt: f64, shaker_perturbation_enabled: bool) -> Vec3 {
        self.prev_offset = self.offset;
        self.warned_this_tick = false;
        self.tilted_this_tick = false;

        // 1. Shove force during active nudge impulse
        let a_shove = if self.shove_timer_s > 0.0 {
            let step_t = self.shove_timer_s.min(dt);
            let frac = step_t / self.shove_timer_s;
            let dv_step = self.shove_vel_pending * frac;
            self.shove_vel_pending -= dv_step;
            self.shove_timer_s = (self.shove_timer_s - dt).max(0.0);
            dv_step / dt
        } else {
            self.shove_vel_pending = Vec3::ZERO;
            Vec3::ZERO
        };

        // 2. Shaker sinusoidal cabinet excitation (PH-16)
        let mut a_shaker = Vec3::ZERO;
        if self.shaker_remaining_s > 0.0 {
            self.shaker_remaining_s = (self.shaker_remaining_s - dt).max(0.0);
            self.shaker_phase_rad =
                (self.shaker_phase_rad + core::f64::consts::TAU * self.shaker_frequency_hz * dt)
                    % core::f64::consts::TAU;
            if shaker_perturbation_enabled {
                let amp = self.shaker_intensity * self.shaker_max_amplitude * 1.8;
                a_shaker = Vec3::new(
                    amp * self.shaker_phase_rad.sin(),
                    amp * 0.65 * self.shaker_phase_rad.cos(),
                    0.0,
                );
            }
            if self.shaker_remaining_s <= 0.0 {
                self.shaker_intensity = 0.0;
            }
        }

        // 3. Mass-spring damped cabinet dynamics
        let a_cab = a_shove + a_shaker - self.offset * self.stiffness - self.vel * self.damping;
        self.vel += a_cab * dt;
        self.offset += self.vel * dt;
        // Clamp physical excursion to realistic cabinet leg sway play
        self.offset.x = self.offset.x.clamp(-0.045, 0.045);
        self.offset.y = self.offset.y.clamp(-0.045, 0.045);
        self.offset.z = 0.0;

        // 4. Simulated tilt bob pendulum (only driven by nudge/cabinet motion, not shaker)
        let a_tilt_drive = a_shove - self.offset * self.stiffness - self.vel * self.damping;
        let l = self.tilt_bob_length_m.max(0.05);
        let omega_sq = GRAVITY_MPS2 / l;

        let alpha_x = -omega_sq * self.tilt_bob_angle[0]
            - self.tilt_bob_damping * self.tilt_bob_vel[0]
            - a_tilt_drive.x / l;
        let alpha_y = -omega_sq * self.tilt_bob_angle[1]
            - self.tilt_bob_damping * self.tilt_bob_vel[1]
            - a_tilt_drive.y / l;

        self.tilt_bob_vel[0] += alpha_x * dt;
        self.tilt_bob_vel[1] += alpha_y * dt;
        self.tilt_bob_angle[0] += self.tilt_bob_vel[0] * dt;
        self.tilt_bob_angle[1] += self.tilt_bob_vel[1] * dt;

        if self.ring_cooldown_s > 0.0 {
            self.ring_cooldown_s = (self.ring_cooldown_s - dt).max(0.0);
        }

        // Check pendulum collision against the surrounding metal tilt ring
        let ring_limit = 0.18 / self.tilt_bob_sensitivity.max(0.1);
        let r_ang = self.tilt_bob_angle[0].hypot(self.tilt_bob_angle[1]);
        if r_ang >= ring_limit && r_ang > 1e-12 {
            let nx = self.tilt_bob_angle[0] / r_ang;
            let ny = self.tilt_bob_angle[1] / r_ang;
            // Clamp inside ring
            self.tilt_bob_angle[0] = nx * ring_limit;
            self.tilt_bob_angle[1] = ny * ring_limit;
            // Reflect outward radial velocity with metal ring restitution
            let v_rad = self.tilt_bob_vel[0] * nx + self.tilt_bob_vel[1] * ny;
            if v_rad > 0.0 {
                let bounce = 1.35 * v_rad;
                self.tilt_bob_vel[0] -= bounce * nx;
                self.tilt_bob_vel[1] -= bounce * ny;
            }
            if self.ring_cooldown_s <= 0.0 && !self.tilted {
                self.ring_cooldown_s = 0.22;
                if self.tilt_warnings < self.max_tilt_warnings {
                    self.tilt_warnings += 1;
                    self.warned_this_tick = true;
                } else {
                    self.tilted = true;
                    self.tilted_this_tick = true;
                }
            }
        }

        // Inertial acceleration in playfield local frame (`-a_cabinet`)
        Vec3::new(-a_cab.x, -a_cab.y, 0.0)
    }

    pub fn snapshot(&self, interp_alpha: f64) -> CabinetSnapshot {
        let a = interp_alpha.clamp(0.0, 1.0);
        CabinetSnapshot {
            offset: self.prev_offset.lerp(self.offset, a),
            vel: self.vel,
            tilt_bob_angle: self.tilt_bob_angle,
            tilt_warnings: self.tilt_warnings,
            tilted: self.tilted,
            shaker_intensity: self.shaker_intensity,
        }
    }
}
