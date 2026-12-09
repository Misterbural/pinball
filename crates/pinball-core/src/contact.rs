use crate::rng::Xoshiro256PlusPlus;
use pinball_schema::{
    Quat, SurfaceKind, Vec3, AIR_DENSITY_KG_M3, BALL_DRAG_CD, BALL_INERTIA_KG_M2, BALL_MASS_KG,
    BALL_RADIUS_M,
};

/// Impacts with approaching normal speed below `0.03 m/s` resolve with zero restitution
/// so cradled and stacked balls settle stably without micro-bouncing (PH-6).
pub const LOW_VELOCITY_REST_THRESHOLD_MPS: f64 = 0.03;

/// Number of sequential impulse iterations per tick for simultaneous multi-contacts (PH-6).
pub const SOLVER_ITERATIONS: usize = 8;

/// Velocity-dependent restitution `e(v_n) = e0 / (1 + k * |v_n|)` with low-velocity rest clamp.
#[inline]
pub fn compute_restitution(v_n_approach: f64, e0: f64, k: f64) -> f64 {
    let vn = v_n_approach.abs();
    if vn < LOW_VELOCITY_REST_THRESHOLD_MPS {
        0.0
    } else {
        (e0 / (1.0 + k.max(0.0) * vn)).clamp(0.0, 0.999)
    }
}

/// Quadratic aerodynamic drag acceleration for a sphere (`rho = 1.225`, `Cd = 0.47`, PH-11).
#[inline]
pub fn aerodynamic_drag_accel(vel: Vec3, radius: f64, mass: f64) -> Vec3 {
    let speed = vel.norm();
    if speed <= 1e-12 || mass <= 0.0 {
        return Vec3::ZERO;
    }
    let area = core::f64::consts::PI * radius * radius;
    let coeff = 0.5 * AIR_DENSITY_KG_M3 * BALL_DRAG_CD * area / mass;
    vel * (-coeff * speed)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuntimeMaterial {
    pub e0: f64,
    pub k: f64,
    pub mu: f64,
    pub dispersion: f64,
    pub rolling_resistance: f64,
    pub surface_kind: SurfaceKind,
}

impl Default for RuntimeMaterial {
    fn default() -> Self {
        Self {
            e0: 0.45,
            k: 0.05,
            mu: 0.14,
            dispersion: 0.0,
            rolling_resistance: 0.003,
            surface_kind: SurfaceKind::Wood,
        }
    }
}

/// Dynamic rigid-body state of a single pinball sphere (PH-1, PH-2).
#[derive(Debug, Clone, PartialEq)]
pub struct BallState {
    pub id: u32,
    pub pos: Vec3,
    pub prev_pos: Vec3,
    pub vel: Vec3,
    pub orientation: Quat,
    pub prev_orientation: Quat,
    pub omega: Vec3,
    pub radius: f64,
    pub mass: f64,
    pub inv_mass: f64,
    pub inertia: f64,
    pub inv_inertia: f64,
    pub in_play: bool,
    pub slip_speed: f64,
    pub captured_by: Option<usize>,
    /// Surface kind of the strongest contact this tick (for rolling audio synthesis).
    pub last_surface: Option<SurfaceKind>,
}

impl BallState {
    pub fn new(id: u32, pos: Vec3, vel: Vec3, omega: Vec3, in_play: bool) -> Self {
        Self {
            id,
            pos,
            prev_pos: pos,
            vel,
            orientation: Quat::IDENTITY,
            prev_orientation: Quat::IDENTITY,
            omega,
            radius: BALL_RADIUS_M,
            mass: BALL_MASS_KG,
            inv_mass: 1.0 / BALL_MASS_KG,
            inertia: BALL_INERTIA_KG_M2,
            inv_inertia: 1.0 / BALL_INERTIA_KG_M2,
            in_play,
            slip_speed: 0.0,
            captured_by: None,
            last_surface: None,
        }
    }

    #[inline]
    pub fn save_prev(&mut self) {
        self.prev_pos = self.pos;
        self.prev_orientation = self.orientation;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotationalMechKind {
    Flipper,
    OneWayGate,
    Diverter,
    HorizontalSpinner,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ContactTarget {
    Static {
        v_surface: Vec3,
    },
    Ball(usize),
    Rotational {
        kind: RotationalMechKind,
        mech_idx: usize,
        pivot: Vec3,
        axis: Vec3,
        angular_vel: f64,
        inv_inertia: f64,
    },
    CaptiveBall {
        mech_idx: usize,
        center: Vec3,
        vel: Vec3,
        dof_dir: Vec3,
        inv_mass: f64,
    },
}

/// Origin of an active contact for diagnostics and mechanism callbacks (zero allocation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactSource {
    Playfield,
    Glass,
    Ball(usize),
    Collider(usize),
    Flipper(usize),
    Mechanism(usize),
}

/// Active contact gathered for the 8-iteration sequential impulse solver.
#[derive(Debug, Clone, Copy)]
pub struct ActiveContact {
    pub ball_a: usize,
    pub target: ContactTarget,
    pub toi: f64,
    pub point: Vec3,
    pub normal: Vec3,
    pub penetration: f64,
    pub r_a: Vec3,
    pub r_b: Vec3,
    pub mu: f64,
    pub e0: f64,
    pub k: f64,
    pub c_rr: f64,
    pub dispersion: f64,
    pub surface_kind: SurfaceKind,
    pub source: ContactSource,
    // Solver state:
    pub v_n_init: f64,
    pub v_n_target: f64,
    pub j_n_accum: f64,
    pub j_t_accum: Vec3,
    pub k_n: f64,
}

impl ActiveContact {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn new(
        ball_a: usize,
        balls: &[BallState],
        target: ContactTarget,
        toi: f64,
        point: Vec3,
        normal: Vec3,
        penetration: f64,
        mat: RuntimeMaterial,
        source: ContactSource,
    ) -> Self {
        let ba = &balls[ball_a];
        let r_a = point - ba.pos;
        let r_b = match target {
            ContactTarget::Static { .. } => Vec3::ZERO,
            ContactTarget::Ball(b_idx) => point - balls[b_idx].pos,
            ContactTarget::Rotational { pivot, .. } => point - pivot,
            ContactTarget::CaptiveBall { center, .. } => point - center,
        };

        let k_n = effective_mass_inv(ba, r_a, normal, &target, balls, r_b);
        let v_a = ba.vel + ba.omega.cross(r_a);
        let v_b = target_velocity_at(&target, balls, r_b);
        let v_c = v_a - v_b;
        let v_n_init = v_c.dot(normal);

        let v_n_target = if v_n_init < 0.0 {
            let e = compute_restitution(-v_n_init, mat.e0, mat.k);
            -e * v_n_init
        } else {
            0.0
        };

        Self {
            ball_a,
            target,
            toi,
            point,
            normal,
            penetration,
            r_a,
            r_b,
            mu: mat.mu,
            e0: mat.e0,
            k: mat.k,
            c_rr: mat.rolling_resistance,
            dispersion: mat.dispersion,
            surface_kind: mat.surface_kind,
            source,
            v_n_init,
            v_n_target,
            j_n_accum: 0.0,
            j_t_accum: Vec3::ZERO,
            k_n: k_n.max(1e-12),
        }
    }
}

#[inline]
fn target_velocity_at(target: &ContactTarget, balls: &[BallState], r_b: Vec3) -> Vec3 {
    match *target {
        ContactTarget::Static { v_surface } => v_surface,
        ContactTarget::Ball(b_idx) => {
            let bb = &balls[b_idx];
            bb.vel + bb.omega.cross(r_b)
        }
        ContactTarget::Rotational {
            axis, angular_vel, ..
        } => (axis * angular_vel).cross(r_b),
        ContactTarget::CaptiveBall { vel, .. } => vel,
    }
}

#[inline]
fn effective_mass_inv(
    ba: &BallState,
    r_a: Vec3,
    dir: Vec3,
    target: &ContactTarget,
    balls: &[BallState],
    r_b: Vec3,
) -> f64 {
    let ra_x_d = r_a.cross(dir);
    let term_a = ba.inv_mass + ra_x_d.norm_sq() * ba.inv_inertia;
    let term_b = match *target {
        ContactTarget::Static { .. } => 0.0,
        ContactTarget::Ball(b_idx) => {
            let bb = &balls[b_idx];
            let rb_x_d = r_b.cross(dir);
            bb.inv_mass + rb_x_d.norm_sq() * bb.inv_inertia
        }
        ContactTarget::Rotational {
            axis, inv_inertia, ..
        } => {
            let lever = r_b.cross(dir).dot(axis);
            lever * lever * inv_inertia
        }
        ContactTarget::CaptiveBall {
            dof_dir, inv_mass, ..
        } => {
            let proj = dir.dot(dof_dir);
            proj * proj * inv_mass
        }
    };
    term_a + term_b
}

/// Output delta-velocities accumulated onto non-ball mechanisms during the sequential solve.
#[derive(Debug, Clone, Copy)]
pub struct MechImpulseFeedback {
    pub kind: MechFeedbackKind,
    pub mech_idx: usize,
    pub delta_val: f64,
    pub impulse_vec: Vec3,
    pub contact_point: Vec3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MechFeedbackKind {
    Rotational(RotationalMechKind),
    CaptiveBall,
}

/// Solves a batch of simultaneous contacts using 8-iteration sequential impulse + Coulomb
/// friction + spin/english + rolling resistance + position penetration relaxation (PH-6 .. PH-11).
pub fn solve_contacts(
    balls: &mut [BallState],
    contacts: &mut [ActiveContact],
    dt: f64,
    rng: &mut Xoshiro256PlusPlus,
    rotational_delta_w: &mut Vec<(RotationalMechKind, usize, f64)>,
    captive_delta_v: &mut Vec<(usize, f64)>,
) {
    if contacts.is_empty() {
        return;
    }

    for b in balls.iter_mut() {
        b.slip_speed = 0.0;
    }

    // Track per-rotational/captive-ball accumulated velocity delta locally across iterations
    // so multi-contacts against the same flipper/captive ball couple accurately!
    for _iter in 0..SOLVER_ITERATIONS {
        for c in contacts.iter_mut() {
            let n = c.normal;
            let ba = &balls[c.ball_a];
            let v_a = ba.vel + ba.omega.cross(c.r_a);
            let mut v_b = target_velocity_at(&c.target, balls, c.r_b);
            match c.target {
                ContactTarget::Rotational {
                    kind,
                    mech_idx,
                    axis,
                    ..
                } => {
                    for &(rk, idx, dw) in rotational_delta_w.iter() {
                        if rk == kind && idx == mech_idx {
                            v_b += (axis * dw).cross(c.r_b);
                        }
                    }
                }
                ContactTarget::CaptiveBall {
                    mech_idx, dof_dir, ..
                } => {
                    for &(idx, dv) in captive_delta_v.iter() {
                        if idx == mech_idx {
                            v_b += dof_dir * dv;
                        }
                    }
                }
                _ => {}
            }

            let v_c = v_a - v_b;
            let v_n = v_c.dot(n);
            let delta_j_n = (c.v_n_target - v_n) / c.k_n;
            let j_n_old = c.j_n_accum;
            let j_n_new = (j_n_old + delta_j_n).max(0.0);
            let d_j_n = j_n_new - j_n_old;
            c.j_n_accum = j_n_new;

            if d_j_n.abs() > 1e-18 {
                let imp_n = n * d_j_n;
                apply_impulse_pair(
                    balls,
                    c.ball_a,
                    c.r_a,
                    &c.target,
                    c.r_b,
                    imp_n,
                    rotational_delta_w,
                    captive_delta_v,
                );
            }

            // Recompute relative velocity for tangential Coulomb friction
            let ba = &balls[c.ball_a];
            let v_a2 = ba.vel + ba.omega.cross(c.r_a);
            let mut v_b2 = target_velocity_at(&c.target, balls, c.r_b);
            match c.target {
                ContactTarget::Rotational {
                    kind,
                    mech_idx,
                    axis,
                    ..
                } => {
                    for &(rk, idx, dw) in rotational_delta_w.iter() {
                        if rk == kind && idx == mech_idx {
                            v_b2 += (axis * dw).cross(c.r_b);
                        }
                    }
                }
                ContactTarget::CaptiveBall {
                    mech_idx, dof_dir, ..
                } => {
                    for &(idx, dv) in captive_delta_v.iter() {
                        if idx == mech_idx {
                            v_b2 += dof_dir * dv;
                        }
                    }
                }
                _ => {}
            }

            let v_c2 = v_a2 - v_b2;
            let v_t = v_c2 - n * v_c2.dot(n);
            let slip_len = v_t.norm();
            if slip_len > 1e-12 && c.mu > 0.0 && c.j_n_accum > 0.0 {
                let u = v_t / slip_len;
                let k_t = effective_mass_inv(ba, c.r_a, u, &c.target, balls, c.r_b).max(1e-12);
                let delta_j_t = -v_t / k_t;
                let cand = c.j_t_accum + delta_j_t;
                let max_t = c.mu * c.j_n_accum;
                let j_t_new = cand.clamp_length(max_t);
                let d_j_t = j_t_new - c.j_t_accum;
                c.j_t_accum = j_t_new;

                if d_j_t.norm_sq() > 1e-30 {
                    apply_impulse_pair(
                        balls,
                        c.ball_a,
                        c.r_a,
                        &c.target,
                        c.r_b,
                        d_j_t,
                        rotational_delta_w,
                        captive_delta_v,
                    );
                }
            }
        }
    }

    // Post-solve: update slip_speed, rolling resistance, spin ("english") damping,
    // surface material dispersion, and gentle split-impulse positional correction.
    for c in contacts.iter_mut() {
        if c.j_n_accum <= 0.0 && c.penetration <= 1e-6 {
            continue;
        }
        let n = c.normal;
        let ba = &mut balls[c.ball_a];
        if c.j_n_accum > 0.0 {
            ba.last_surface = Some(c.surface_kind);
        }

        // Compute remaining slip speed
        let v_a = ba.vel + ba.omega.cross(c.r_a);
        let v_b = match c.target {
            ContactTarget::Static { v_surface } => v_surface,
            ContactTarget::Rotational {
                axis, angular_vel, ..
            } => (axis * angular_vel).cross(c.r_b),
            ContactTarget::CaptiveBall { vel, .. } => vel,
            ContactTarget::Ball(_) => Vec3::ZERO,
        };
        let v_c = if let ContactTarget::Ball(b_idx) = c.target {
            let bb = &balls[b_idx];
            v_a - (bb.vel + bb.omega.cross(c.r_b))
        } else {
            v_a - v_b
        };
        let ba = &mut balls[c.ball_a];
        let slip_t = (v_c - n * v_c.dot(n)).norm();
        if slip_t > ba.slip_speed {
            ba.slip_speed = slip_t;
        }

        if c.j_n_accum > 0.0 {
            // 1. Vertical/normal spin ("english") gentle damping while pressing on surface (PH-10)
            let w_n = ba.omega.dot(n);
            if w_n.abs() > 1e-9 {
                let damp = (-1.2 * dt).exp();
                ba.omega -= n * (w_n * (1.0 - damp));
            }

            // 2. Rolling resistance along surface tangent preserving no-slip v + omega x r_c = 0 (PH-11)
            if c.c_rr > 0.0 && slip_t < 0.05 {
                let v_surf_t = v_b - n * v_b.dot(n);
                let v_rel_t = (ba.vel - n * ba.vel.dot(n)) - v_surf_t;
                let speed_t = v_rel_t.norm();
                if speed_t > 1e-6 {
                    let decel = (5.0 / 7.0) * c.c_rr * (c.j_n_accum * ba.inv_mass);
                    let dv_mag = decel.min(speed_t);
                    let dv = -(v_rel_t / speed_t) * dv_mag;
                    ba.vel += dv;
                    // Adjust angular velocity by (n x dv) / R so v + omega x (-n*R) stays invariant
                    ba.omega += n.cross(dv) / ba.radius;
                }
            }

            // 3. Optional material angular dispersion on non-trivial rebounds (PH-8)
            if c.dispersion > 0.0 && -c.v_n_init > 0.25 && c.v_n_target > 0.05 {
                let angle = rng.gen_symmetric(c.dispersion);
                let (s, cs) = angle.sin_cos();
                let v_par = n * ba.vel.dot(n);
                let v_perp = ba.vel - v_par;
                // Rotate velocity slightly around an axis in the tangent plane / vertical
                let spin_axis = if n.z.abs() < 0.7 {
                    Vec3::UNIT_Z
                } else {
                    Vec3::UNIT_X
                };
                let rot_v = ba.vel * cs + spin_axis.cross(ba.vel) * s;
                // Preserve outward normal velocity component >= 0
                if rot_v.dot(n) > 0.0 {
                    let _ = (v_par, v_perp);
                    ba.vel = rot_v;
                }
            }
        }
    }

    // 3-pass split-impulse positional penetration correction (prevents sinking/jitter in cradles)
    for _pass in 0..3 {
        for c in contacts.iter_mut() {
            if c.penetration <= 1e-6 {
                continue;
            }
            let corr_mag = (c.penetration - 1e-6) * 0.5;
            c.penetration -= corr_mag;
            match c.target {
                ContactTarget::Ball(b_idx) => {
                    let inv_sum = balls[c.ball_a].inv_mass + balls[b_idx].inv_mass;
                    if inv_sum > 0.0 {
                        let w_a = balls[c.ball_a].inv_mass / inv_sum;
                        let w_b = balls[b_idx].inv_mass / inv_sum;
                        balls[c.ball_a].pos += c.normal * (corr_mag * w_a);
                        balls[b_idx].pos -= c.normal * (corr_mag * w_b);
                    }
                }
                _ => {
                    balls[c.ball_a].pos += c.normal * corr_mag;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn apply_impulse_pair(
    balls: &mut [BallState],
    ball_a: usize,
    r_a: Vec3,
    target: &ContactTarget,
    r_b: Vec3,
    impulse: Vec3,
    rotational_delta_w: &mut Vec<(RotationalMechKind, usize, f64)>,
    captive_delta_v: &mut Vec<(usize, f64)>,
) {
    let ba = &mut balls[ball_a];
    ba.vel += impulse * ba.inv_mass;
    ba.omega += r_a.cross(impulse) * ba.inv_inertia;

    match *target {
        ContactTarget::Static { .. } => {}
        ContactTarget::Ball(b_idx) => {
            let bb = &mut balls[b_idx];
            bb.vel -= impulse * bb.inv_mass;
            bb.omega -= r_b.cross(impulse) * bb.inv_inertia;
        }
        ContactTarget::Rotational {
            kind,
            mech_idx,
            axis,
            inv_inertia,
            ..
        } => {
            if inv_inertia > 0.0 {
                let dw = (r_b.cross(-impulse)).dot(axis) * inv_inertia;
                if let Some(entry) = rotational_delta_w
                    .iter_mut()
                    .find(|e| e.0 == kind && e.1 == mech_idx)
                {
                    entry.2 += dw;
                } else {
                    rotational_delta_w.push((kind, mech_idx, dw));
                }
            }
        }
        ContactTarget::CaptiveBall {
            mech_idx,
            dof_dir,
            inv_mass,
            ..
        } => {
            if inv_mass > 0.0 {
                let dv = (-impulse).dot(dof_dir) * inv_mass;
                if let Some(entry) = captive_delta_v.iter_mut().find(|e| e.0 == mech_idx) {
                    entry.1 += dv;
                } else {
                    captive_delta_v.push((mech_idx, dv));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restitution_curve_and_rest_threshold() {
        assert_eq!(compute_restitution(0.02, 0.78, 0.14), 0.0);
        let e = compute_restitution(5.0, 0.78, 0.14);
        assert!((e - (0.78 / (1.0 + 0.14 * 5.0))).abs() < 1e-12);
    }

    #[test]
    fn aerodynamic_drag_magnitude_at_5_mps() {
        let a = aerodynamic_drag_accel(Vec3::new(0.0, 5.0, 0.0), BALL_RADIUS_M, BALL_MASS_KG);
        // ~0.0515 m/s^2 opposing motion (~4.6% of 6.5 deg slope gravity 1.11 m/s^2)
        assert!(a.y < -0.045 && a.y > -0.058);
    }
}
