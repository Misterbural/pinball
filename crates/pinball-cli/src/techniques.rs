use pinball_core::PhysicsWorld;
use pinball_schema::{
    ColliderRole, ColliderShape, FlipperButtonBinding, FlipperSide, InputEvent, MachineTuning,
    MechanismDef, TablePackage, Vec3, BALL_RADIUS_M, DT_SECONDS, GRAVITY_MPS2,
};

#[derive(Debug, Clone)]
struct FlipperGeom {
    id: String,
    pivot: Vec3,
    length: f64,
    base_radius: f64,
    tip_radius: f64,
    rest_angle_rad: f64,
    active_angle_rad: f64,
    button_input: FlipperButtonBinding,
    rise_time_s: f64,
}

impl FlipperGeom {
    fn dir(&self, angle: f64) -> Vec3 {
        Vec3::new(angle.cos(), angle.sin(), 0.0)
    }

    fn up_normal(&self, angle: f64) -> Vec3 {
        let d = self.dir(angle);
        let n = Vec3::new(-d.y, d.x, 0.0);
        if n.y >= 0.0 {
            n
        } else {
            -n
        }
    }

    fn radius_at(&self, t: f64) -> f64 {
        self.base_radius + t.clamp(0.0, 1.0) * (self.tip_radius - self.base_radius)
    }

    fn axis_pt(&self, t: f64, angle: f64) -> Vec3 {
        self.pivot + self.dir(angle) * (t.clamp(0.0, 1.0) * self.length)
    }

    fn surface_pt(&self, t: f64, angle: f64, extra_clearance: f64) -> Vec3 {
        let p = self.axis_pt(t, angle);
        let n = self.up_normal(angle);
        let r = self.radius_at(t) + BALL_RADIUS_M + extra_clearance;
        Vec3::new(
            p.x + n.x * r,
            p.y + n.y * r,
            self.pivot.z + BALL_RADIUS_M,
        )
    }

    fn input_event(&self, pressed: bool) -> InputEvent {
        match self.button_input {
            FlipperButtonBinding::Left => InputEvent::LeftFlipper(pressed),
            FlipperButtonBinding::Right => InputEvent::RightFlipper(pressed),
            FlipperButtonBinding::ActionButton => InputEvent::ActionButton(pressed),
        }
    }
}

#[derive(Debug, Clone)]
struct RampGeom {
    entry_center_x: f64,
    entry_left_x: f64,
    #[allow(dead_code)]
    entry_right_x: f64,
    entry_y: f64,
    bed_max_y: f64,
    bed_max_z: f64,
    flank_post_left: Option<(Vec3, f64)>,
}

#[derive(Debug, Clone)]
struct TableGeom {
    slope_deg: f64,
    left_fl: FlipperGeom,
    right_fl: FlipperGeom,
    gap_center_x: f64,
    inlane_left_spawn: Vec3,
    lower_post_left: Option<(Vec3, f64)>,
    min_clear_drop_x: f64,
    ramp: Option<RampGeom>,
}

impl TableGeom {
    fn extract(table: &TablePackage) -> Result<Self, String> {
        let mut best_left: Option<FlipperGeom> = None;
        let mut best_right: Option<FlipperGeom> = None;
        let mut slingshots: Vec<([Vec3; 3], f64)> = Vec::new();

        for mech in &table.mechanisms {
            match mech {
                MechanismDef::Flipper {
                    id,
                    side,
                    pivot,
                    length,
                    base_radius,
                    tip_radius,
                    rest_angle_rad,
                    active_angle_rad,
                    button_input,
                    ..
                } => {
                    let fg = FlipperGeom {
                        id: id.clone(),
                        pivot: *pivot,
                        length: *length,
                        base_radius: *base_radius,
                        tip_radius: *tip_radius,
                        rest_angle_rad: *rest_angle_rad,
                        active_angle_rad: *active_angle_rad,
                        button_input: *button_input,
                        rise_time_s: 0.028,
                    };
                    match side {
                        FlipperSide::Left => {
                            if best_left
                                .as_ref()
                                .is_none_or(|cur| fg.pivot.y < cur.pivot.y)
                            {
                                best_left = Some(fg);
                            }
                        }
                        FlipperSide::Right => {
                            if best_right
                                .as_ref()
                                .is_none_or(|cur| fg.pivot.y < cur.pivot.y)
                            {
                                best_right = Some(fg);
                            }
                        }
                        _ => {}
                    }
                }
                MechanismDef::Slingshot {
                    vertices,
                    post_radius,
                    ..
                } => {
                    slingshots.push((*vertices, *post_radius));
                }
                _ => {}
            }
        }

        let mut left_fl =
            best_left.ok_or_else(|| "table has no lower Left flipper".to_string())?;
        let mut right_fl =
            best_right.ok_or_else(|| "table has no lower Right flipper".to_string())?;

        // Measure dynamic rise time directly from PhysicsWorld
        left_fl.rise_time_s = measure_flipper_rise_s(table, &left_fl);
        right_fl.rise_time_s = measure_flipper_rise_s(table, &right_fl);

        let l_tip_rest = left_fl.axis_pt(1.0, left_fl.rest_angle_rad);
        let r_tip_rest = right_fl.axis_pt(1.0, right_fl.rest_angle_rad);
        let gap_center_x = 0.5 * (l_tip_rest.x + r_tip_rest.x);

        let sling_tris: Vec<[Vec3; 3]> = slingshots.iter().map(|(v, _)| *v).collect();
        // Extract left inlane guide geometry
        let inlane_left_spawn = extract_inlane_spawn(table, &left_fl, &sling_tris);

        // Compute minimum x clearing any left-side slingshot posts above the left flipper
        let mut min_clear_drop_x = left_fl.pivot.x + left_fl.base_radius + BALL_RADIUS_M;
        for (verts, pr) in &slingshots {
            let cx = (verts[0].x + verts[1].x + verts[2].x) / 3.0;
            if cx < gap_center_x {
                let max_vx = verts[0].x.max(verts[1].x).max(verts[2].x);
                min_clear_drop_x = min_clear_drop_x.max(max_vx + *pr + BALL_RADIUS_M + 0.010);
            }
        }

        // Extract any lower Post cylinder near the left flipper (if present)
        let mut lower_post_left: Option<(Vec3, f64)> = None;
        for col in &table.colliders {
            if col.role == ColliderRole::Post {
                if let ColliderShape::Cylinder { base, radius, .. } = col.shape {
                    if base.x >= left_fl.pivot.x - 0.04
                        && base.x <= gap_center_x
                        && base.y >= left_fl.pivot.y - 0.01
                        && base.y <= left_fl.pivot.y + 0.14
                    {
                        if lower_post_left
                            .is_none_or(|(b, _)| (base - left_fl.pivot).norm() < (b - left_fl.pivot).norm())
                        {
                            lower_post_left = Some((base, radius));
                        }
                    }
                }
            }
        }

        let ramp = extract_primary_ramp(table);

        Ok(Self {
            slope_deg: table.dimensions.slope_deg,
            left_fl,
            right_fl,
            gap_center_x,
            inlane_left_spawn,
            lower_post_left,
            min_clear_drop_x,
            ramp,
        })
    }
}

fn measure_flipper_rise_s(table: &TablePackage, fl: &FlipperGeom) -> f64 {
    let mut world = PhysicsWorld::new(table.clone(), 1, MachineTuning::default());
    world.set_debug_capture(false);
    world.push_input(fl.input_event(true));
    for tick in 1..=1000 {
        world.step_tick();
        if let Some(f) = world.flippers().iter().find(|f| f.id == fl.id) {
            if f.eos_tripped {
                return tick as f64 * DT_SECONDS;
            }
        }
    }
    0.028
}

fn extract_inlane_spawn(
    table: &TablePackage,
    left_fl: &FlipperGeom,
    slingshots: &[[Vec3; 3]],
) -> Vec3 {
    // Look for diagonal/vertical rail or guide ending near left_fl.pivot
    let mut rail_pts: Vec<(Vec3, Vec3, f64)> = Vec::new();
    for col in &table.colliders {
        if matches!(col.role, ColliderRole::Guide | ColliderRole::Rail) {
            if let ColliderShape::Capsule { a, b, radius } = col.shape {
                if (a.z - left_fl.pivot.z - BALL_RADIUS_M).abs() <= 0.01
                    && a.x < left_fl.pivot.x
                    && b.x <= left_fl.pivot.x + 0.01
                {
                    let d_min = (a - left_fl.pivot)
                        .norm()
                        .min((b - left_fl.pivot).norm());
                    if d_min < 0.08 && a.y.max(b.y) > left_fl.pivot.y + 0.03 {
                        rail_pts.push((a, b, radius));
                    }
                }
            }
        }
    }

    if let Some((a, b, r_rail)) = rail_pts.first() {
        let p_hi = if a.y >= b.y { *a } else { *b };
        // Look for left slingshot outer wall to find channel midpoint
        let left_sling_x = slingshots
            .iter()
            .filter(|verts| {
                let cx = (verts[0].x + verts[1].x + verts[2].x) / 3.0;
                cx < left_fl.pivot.x + 0.04 && cx > p_hi.x
            })
            .map(|verts| verts[0].x.min(verts[1].x).min(verts[2].x))
            .fold(f64::INFINITY, f64::min);

        let x_spawn = if left_sling_x.is_finite() && left_sling_x > p_hi.x + 2.0 * BALL_RADIUS_M {
            0.5 * (p_hi.x + left_sling_x)
        } else {
            p_hi.x + r_rail + BALL_RADIUS_M + 0.006
        };
        return Vec3::new(x_spawn, p_hi.y + 0.06, left_fl.pivot.z + BALL_RADIUS_M);
    }

    left_fl.surface_pt(0.25, left_fl.active_angle_rad, 0.015)
}

fn extract_primary_ramp(table: &TablePackage) -> Option<RampGeom> {
    #[derive(Clone)]
    struct MeshBounds {
        verts: Vec<Vec3>,
        x_min: f64,
        x_max: f64,
        y_min: f64,
        y_max: f64,
        z_min: f64,
        z_max: f64,
    }

    let mut ramp_meshes = Vec::new();
    for col in &table.colliders {
        if col.role == ColliderRole::Ramp {
            if let ColliderShape::TriangleMesh { vertices, .. } = &col.shape {
                if vertices.is_empty() {
                    continue;
                }
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut y_min = f64::INFINITY;
                let mut y_max = f64::NEG_INFINITY;
                let mut z_min = f64::INFINITY;
                let mut z_max = f64::NEG_INFINITY;
                for v in vertices {
                    x_min = x_min.min(v.x);
                    x_max = x_max.max(v.x);
                    y_min = y_min.min(v.y);
                    y_max = y_max.max(v.y);
                    z_min = z_min.min(v.z);
                    z_max = z_max.max(v.z);
                }
                ramp_meshes.push(MeshBounds {
                    verts: vertices.clone(),
                    x_min,
                    x_max,
                    y_min,
                    y_max,
                    z_min,
                    z_max,
                });
            }
        }
    }

    // Pick lowest playfield-level ramp entry (z_min < 0.008)
    let entry_idx = ramp_meshes
        .iter()
        .enumerate()
        .filter(|(_, m)| m.z_min < 0.008 && m.y_max > m.y_min + 0.01)
        .min_by(|a, b| a.1.z_min.total_cmp(&b.1.z_min))
        .map(|(i, _)| i)?;

    let entry_mesh = &ramp_meshes[entry_idx];
    let y_entry = entry_mesh.y_min;

    // Collect floor vertices near entrance to determine exact entrance width
    let mut entry_floor_xs = Vec::new();
    for v in &entry_mesh.verts {
        if v.y <= y_entry + 0.03 && v.z <= entry_mesh.z_min + 0.005 {
            entry_floor_xs.push(v.x);
        }
    }
    if entry_floor_xs.is_empty() {
        entry_floor_xs.push(entry_mesh.x_min);
        entry_floor_xs.push(entry_mesh.x_max);
    }
    let entry_left_x = entry_floor_xs.iter().copied().fold(f64::INFINITY, f64::min);
    let entry_right_x = entry_floor_xs
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let entry_center_x = 0.5 * (entry_left_x + entry_right_x);

    // Cluster connected ramp bed meshes continuing from the entry mesh
    let mut cluster = vec![entry_mesh.clone()];
    let mut changed = true;
    while changed {
        changed = false;
        for m in &ramp_meshes {
            let already = cluster.iter().any(|c| {
                (c.y_min - m.y_min).abs() < 1e-6
                    && (c.y_max - m.y_max).abs() < 1e-6
                    && (c.x_min - m.x_min).abs() < 1e-6
            });
            if already {
                continue;
            }
            let touches = cluster.iter().any(|c| {
                m.x_min <= c.x_max + 0.02
                    && m.x_max >= c.x_min - 0.02
                    && m.y_min <= c.y_max + 0.02
                    && m.y_max >= c.y_min - 0.02
                    && m.z_min <= c.z_max + 0.02
            });
            if touches {
                cluster.push(m.clone());
                changed = true;
            }
        }
    }

    let mut bed_max_y = y_entry;
    let mut bed_max_z = entry_mesh.z_min;
    for m in &cluster {
        if m.y_max > bed_max_y {
            bed_max_y = m.y_max;
        }
    }
    // Find lowest z among vertices near bed_max_y (to measure bed surface rather than side wall top)
    let mut top_floor_z = f64::INFINITY;
    for m in &cluster {
        for v in &m.verts {
            if v.y >= bed_max_y - 0.03 {
                top_floor_z = top_floor_z.min(v.z);
            }
        }
    }
    if top_floor_z.is_finite() {
        bed_max_z = top_floor_z;
    } else {
        for m in &cluster {
            bed_max_z = bed_max_z.max(m.z_max);
        }
    }

    // Look for flanking post on the left of the ramp entrance
    let mut flank_post_left = None;
    for col in &table.colliders {
        if col.role == ColliderRole::Post {
            if let ColliderShape::Cylinder { base, radius, .. } = col.shape {
                if base.x < entry_center_x
                    && (base.x - entry_left_x).abs() < 0.025
                    && (base.y - y_entry).abs() < 0.035
                {
                    flank_post_left = Some((base, radius));
                }
            }
        }
    }

    Some(RampGeom {
        entry_center_x,
        entry_left_x,
        entry_right_x,
        entry_y: y_entry,
        bed_max_y,
        bed_max_z,
        flank_post_left,
    })
}

pub struct TechniqueReport {
    pub name: &'static str,
    pub passed: bool,
    pub metrics: String,
}

fn new_world(table: &TablePackage, seed: u64) -> PhysicsWorld {
    let mut w = PhysicsWorld::new(table.clone(), seed, MachineTuning::default());
    w.set_debug_capture(false);
    w
}

fn test_cradle_1_ball(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let mut world = new_world(table, 101);
    world.push_input(geom.left_fl.input_event(true));
    world.step_us(60_000);

    world.place_ball(None, geom.inlane_left_spawn, Vec3::new(0.0, -0.45, 0.0), Vec3::ZERO);

    let active_tip_x = geom.left_fl.axis_pt(1.0, geom.left_fl.active_angle_rad).x;
    let mut hold_s = 0.0;
    let mut min_speed_held = f64::INFINITY;
    for _ in 0..25_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        let spd = b.vel.norm();
        let in_pocket = b.pos.x >= geom.left_fl.pivot.x - geom.left_fl.base_radius - 0.01
            && b.pos.x <= active_tip_x + 0.025
            && b.pos.y >= geom.left_fl.pivot.y - geom.left_fl.base_radius - 0.005
            && b.pos.y <= geom.left_fl.pivot.y + geom.left_fl.length + 0.025;
        if in_pocket && spd < 0.06 {
            hold_s += DT_SECONDS;
            min_speed_held = min_speed_held.min(spd);
        } else {
            hold_s = 0.0;
        }
    }

    let b = &world.balls()[0];
    let final_spd = b.vel.norm();
    let passed = b.in_play && hold_s >= 0.8 && final_spd < 0.05;
    TechniqueReport {
        name: "cradle_1_ball",
        passed,
        metrics: format!(
            "hold={hold_s:.2}s, final_v={final_spd:.4}m/s, pos=({:.3},{:.3})",
            b.pos.x, b.pos.y
        ),
    }
}

fn test_cradle_2_balls(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let mut world = new_world(table, 102);
    world.push_input(geom.left_fl.input_event(true));
    world.step_us(60_000);

    let p0 = geom
        .left_fl
        .surface_pt(0.28, geom.left_fl.active_angle_rad, 0.002);
    world.place_ball(None, p0, Vec3::new(-0.05, -0.15, 0.0), Vec3::ZERO);
    world.step_us(800_000);

    let dir_act = geom.left_fl.dir(geom.left_fl.active_angle_rad);
    let p1 = geom
        .left_fl
        .surface_pt(0.75, geom.left_fl.active_angle_rad, 0.004);
    world.place_ball(None, p1, -dir_act * 0.14 + Vec3::new(0.0, -0.08, 0.0), Vec3::ZERO);

    let mut hold_both_s = 0.0;
    for _ in 0..15_000 {
        world.step_tick();
        let b0 = &world.balls()[0];
        let b1 = &world.balls()[1];
        if !b0.in_play || !b1.in_play {
            break;
        }
        if b0.vel.norm() < 0.06
            && b1.vel.norm() < 0.06
            && b0.pos.y > geom.left_fl.pivot.y - 0.015
            && b1.pos.y > geom.left_fl.pivot.y - 0.015
        {
            hold_both_s += DT_SECONDS;
        } else {
            hold_both_s = 0.0;
        }
    }

    let b0 = &world.balls()[0];
    let b1 = &world.balls()[1];
    let sep = b0.pos.distance(b1.pos);
    let passed = b0.in_play
        && b1.in_play
        && hold_both_s >= 0.6
        && b0.vel.norm() < 0.06
        && b1.vel.norm() < 0.06
        && sep >= 2.0 * BALL_RADIUS_M - 0.002;
    TechniqueReport {
        name: "cradle_2_balls",
        passed,
        metrics: format!(
            "hold={hold_both_s:.2}s, v0={:.4}m/s, v1={:.4}m/s, sep={:.1}mm",
            b0.vel.norm(),
            b1.vel.norm(),
            sep * 1000.0
        ),
    }
}

fn test_dead_flip(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let mut world = new_world(table, 103);

    // Ball falls ballistically onto resting left flipper at t=0.60 so it rebounds across gap to right flipper
    let p_target = geom
        .left_fl
        .surface_pt(0.60, geom.left_fl.rest_angle_rad, 0.0);
    let p_start = p_target + Vec3::new(0.085, 0.220, 0.0);
    let flight_t = 0.16;
    let g_y = -GRAVITY_MPS2 * geom.slope_deg.to_radians().sin();
    let vx0 = (p_target.x - p_start.x) / flight_t;
    let vy0 = ((p_target.y - p_start.y) - 0.5 * g_y * flight_t * flight_t) / flight_t;

    world.place_ball(None, p_start, Vec3::new(vx0, vy0, 0.0), Vec3::ZERO);

    let mut impact_speed = 0.0;
    let mut post_bounce_speed = 0.0;
    let mut bounced = false;
    let mut max_x = p_start.x;
    let mut reached_right_side = false;
    let right_zone_x = geom.right_fl.pivot.x - geom.right_fl.length - 0.005;

    let mut prev_vy = vy0;
    for _ in 0..12_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        if !bounced && prev_vy < -0.2 && b.vel.y > -0.1 && b.pos.y < p_target.y + 0.04 {
            bounced = true;
            impact_speed = Vec3::new(vx0, prev_vy, 0.0).norm();
            post_bounce_speed = b.vel.norm();
        }
        if bounced {
            max_x = max_x.max(b.pos.x);
            if b.pos.x >= right_zone_x && b.pos.y >= geom.right_fl.pivot.y - 0.04 {
                reached_right_side = true;
            }
        }
        prev_vy = b.vel.y;
    }

    let damping_ratio = if impact_speed > 1e-6 {
        post_bounce_speed / impact_speed
    } else {
        1.0
    };
    let flippers_resting = !world.flippers().iter().any(|f| f.energized);
    let passed = bounced
        && flippers_resting
        && damping_ratio < 0.90
        && max_x > geom.gap_center_x
        && reached_right_side;

    TechniqueReport {
        name: "dead_flip",
        passed,
        metrics: format!(
            "v_in={impact_speed:.2}->v_out={post_bounce_speed:.2}m/s (ratio={damping_ratio:.2}), max_x={max_x:.3}m (right_zone>={right_zone_x:.3})"
        ),
    }
}

fn test_post_pass(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let mut world = new_world(table, 104);
    // Hold right flipper ready to catch the passed ball
    world.push_input(geom.right_fl.input_event(true));
    world.step_us(60_000);

    // Rebound off lower rubber post (if present) or left flipper base rubber onto opposite flipper
    let (p_target, init_offset, flight_t) = if let Some((post_base, post_r)) = geom.lower_post_left
    {
        // Aim at right-upper rubber shoulder (~40 deg from +X) of the lower post
        let ang = 0.68_f64;
        let n = Vec3::new(ang.cos(), ang.sin(), 0.0);
        let hit_c = Vec3::new(
            post_base.x + n.x * (post_r + BALL_RADIUS_M),
            post_base.y + n.y * (post_r + BALL_RADIUS_M),
            geom.left_fl.pivot.z + BALL_RADIUS_M,
        );
        (hit_c, Vec3::new(0.035, 0.14, 0.0), 0.14)
    } else {
        // Aim softly onto inner base rubber of resting left flipper (t=0.18 near pivot rubber)
        let hit_c = geom
            .left_fl
            .surface_pt(0.18, geom.left_fl.rest_angle_rad, 0.0);
        (hit_c, Vec3::new(0.015, 0.14, 0.0), 0.14)
    };

    let p_start = p_target + init_offset;
    let g_y = -GRAVITY_MPS2 * geom.slope_deg.to_radians().sin();
    let vx0 = (p_target.x - p_start.x) / flight_t;
    let vy0 = ((p_target.y - p_start.y) - 0.5 * g_y * flight_t * flight_t) / flight_t;
    world.place_ball(None, p_start, Vec3::new(vx0, vy0, 0.0), Vec3::ZERO);

    let mut bounced_across = false;
    let mut max_x = p_start.x;
    let right_zone_x = geom.right_fl.pivot.x - geom.right_fl.length;
    let mut prev_vx = vx0;

    for _ in 0..16_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        if prev_vx <= 0.1 && b.vel.x > 0.20 {
            bounced_across = true;
        }
        max_x = max_x.max(b.pos.x);
        prev_vx = b.vel.x;
    }

    let b = &world.balls()[0];
    let reached_right = max_x >= right_zone_x && max_x > geom.gap_center_x;
    let passed = bounced_across && reached_right && b.in_play && b.pos.y >= geom.right_fl.pivot.y - 0.025;

    TechniqueReport {
        name: "post_pass",
        passed,
        metrics: format!(
            "rebounded={bounced_across}, max_x={max_x:.3}m (gap={:.3}), end_pos=({:.3},{:.3})",
            geom.gap_center_x, b.pos.x, b.pos.y
        ),
    }
}

fn test_tap_pass(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    // Search micro-tap duration (scaled from flipper rise_time_s) so ball pops softly across gap
    let right_zone_x = geom.right_fl.pivot.x - geom.right_fl.length;
    let mut best_report: Option<TechniqueReport> = None;

    for frac in [0.22_f64, 0.26, 0.30, 0.34, 0.38] {
        let mut world = new_world(table, 105);
        // Hold right flipper ready to catch the tap-passed ball
        world.push_input(geom.right_fl.input_event(true));
        world.step_us(50_000);

        let p_rest = geom
            .left_fl
            .surface_pt(0.28, geom.left_fl.rest_angle_rad, 0.001);
        world.place_ball(None, p_rest, Vec3::new(0.02, -0.02, 0.0), Vec3::ZERO);
        world.step_us(15_000);

        let tap_us = ((geom.left_fl.rise_time_s * frac) * 1_000_000.0)
            .round()
            .clamp(3_000.0, 10_000.0) as u64;
        world.push_input(geom.left_fl.input_event(true));
        world.step_us(tap_us);
        world.push_input(geom.left_fl.input_event(false));

        let mut max_x = p_rest.x;
        let mut max_y = p_rest.y;
        let mut crossed_gap = false;
        let mut max_vx = 0.0_f64;

        for _ in 0..18_000 {
            world.step_tick();
            let b = &world.balls()[0];
            if !b.in_play {
                break;
            }
            max_x = max_x.max(b.pos.x);
            max_y = max_y.max(b.pos.y);
            max_vx = max_vx.max(b.vel.x);
            if b.pos.x >= right_zone_x && b.pos.y >= geom.right_fl.pivot.y - 0.025 {
                crossed_gap = true;
            }
        }

        let b = &world.balls()[0];
        let soft_arc = max_y < geom.left_fl.pivot.y + 0.28;
        let passed = crossed_gap && soft_arc && b.in_play && b.pos.y >= geom.right_fl.pivot.y - 0.025;
        let rep = TechniqueReport {
            name: "tap_pass",
            passed,
            metrics: format!(
                "tap={:.1}ms, peak_y={max_y:.3}m, max_x={max_x:.3}m, end_pos=({:.3},{:.3})",
                tap_us as f64 / 1000.0,
                b.pos.x,
                b.pos.y
            ),
        };
        if passed {
            return rep;
        }
        best_report = Some(rep);
    }

    best_report.unwrap()
}

fn find_clear_blade_t(geom: &TableGeom, angle: f64, preferred_t: f64) -> f64 {
    let mut t = preferred_t;
    while t <= 0.86 {
        let p = geom.left_fl.surface_pt(t, angle, 0.0);
        if p.x >= geom.min_clear_drop_x {
            return t;
        }
        t += 0.04;
    }
    preferred_t.max(0.70)
}

fn test_live_catch(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let blade_t = find_clear_blade_t(geom, geom.left_fl.active_angle_rad, 0.72);
    let p_target = geom
        .left_fl
        .surface_pt(blade_t, geom.left_fl.active_angle_rad, 0.0);
    let drop_h = 0.22;
    let p_start = Vec3::new(p_target.x + 0.004, p_target.y + drop_h, p_target.z);
    let v_y0 = -1.65;
    let g_y = -GRAVITY_MPS2 * geom.slope_deg.to_radians().sin();

    // Solve y(t) = p_start.y + v_y0*t + 0.5*g_y*t^2 == p_target.y
    let a = 0.5 * g_y;
    let b_coef = v_y0;
    let c = p_start.y - p_target.y;
    let disc = (b_coef * b_coef - 4.0 * a * c).max(0.0);
    let t_impact = (-b_coef - disc.sqrt()) / (2.0 * a);

    // Time press so flipper reaches full apex / enters PWM hold right at ball contact
    let t_press = (t_impact - (geom.left_fl.rise_time_s + 0.008)).max(0.0);
    let press_ticks = (t_press / DT_SECONDS).round() as u64;

    let mut world = new_world(table, 106);
    world.place_ball(None, p_start, Vec3::new(-0.04, v_y0, 0.0), Vec3::ZERO);

    let mut pressed = false;
    let mut peak_post_y = 0.0_f64;
    let mut impact_vy = 0.0_f64;
    let mut hit_seen = false;
    let mut prev_vy = v_y0;

    for tick in 0..25_000_u64 {
        if !pressed && tick >= press_ticks {
            world.push_input(geom.left_fl.input_event(true));
            pressed = true;
        }
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        if !hit_seen && prev_vy < -0.5 && b.vel.y > prev_vy + 0.4 && b.pos.y < p_target.y + 0.04 {
            hit_seen = true;
            impact_vy = prev_vy;
        }
        if hit_seen {
            peak_post_y = peak_post_y.max(b.pos.y);
        }
        prev_vy = b.vel.y;
    }

    let b = &world.balls()[0];
    let final_spd = b.vel.norm();
    let bounce_height = (peak_post_y - p_target.y).max(0.0);
    let passed = hit_seen
        && b.in_play
        && bounce_height < 0.08
        && final_spd < 0.14
        && b.pos.y >= geom.left_fl.pivot.y - 0.02;

    TechniqueReport {
        name: "live_catch",
        passed,
        metrics: format!(
            "t_press={:.1}ms, v_in={impact_vy:.2}m/s, bounce_h={:.1}mm, final_v={final_spd:.4}m/s",
            t_press * 1000.0,
            bounce_height * 1000.0
        ),
    }
}

fn test_drop_catch(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    // Choose blade position clearing left slingshot posts by margin
    let blade_t = find_clear_blade_t(geom, geom.left_fl.active_angle_rad, 0.65);
    let p_target = geom
        .left_fl
        .surface_pt(blade_t, geom.left_fl.active_angle_rad, 0.0);
    let drop_h = 0.20;
    let p_start = Vec3::new(p_target.x + 0.002, p_target.y + drop_h, p_target.z);
    let v_y0 = -1.45;
    let g_y = -GRAVITY_MPS2 * geom.slope_deg.to_radians().sin();

    let a = 0.5 * g_y;
    let b_coef = v_y0;
    let c = p_start.y - p_target.y;
    let disc = (b_coef * b_coef - 4.0 * a * c).max(0.0);
    let t_impact = (-b_coef - disc.sqrt()) / (2.0 * a);

    // Baseline: flipper stays rigidly held up -> ball rebounds upward
    let mut world_rigid = new_world(table, 107);
    world_rigid.push_input(geom.left_fl.input_event(true));
    world_rigid.step_us(60_000);
    world_rigid.place_ball(None, p_start, Vec3::new(-0.02, v_y0, 0.0), Vec3::ZERO);
    let mut rigid_max_vy = f64::NEG_INFINITY;
    let t_hit_tick = (t_impact / DT_SECONDS).round() as u64;
    for tick in 0..4_000_u64 {
        world_rigid.step_tick();
        let b = &world_rigid.balls()[0];
        if tick >= t_hit_tick.saturating_sub(50) {
            rigid_max_vy = rigid_max_vy.max(b.vel.y);
        }
    }

    // Drop catch: hold flipper raised, release right at impact (~3 ms prior) so descending blade deadens ball
    let mut world = new_world(table, 107);
    world.push_input(geom.left_fl.input_event(true));
    world.step_us(60_000);
    world.place_ball(None, p_start, Vec3::new(-0.02, v_y0, 0.0), Vec3::ZERO);

    let release_tick = ((t_impact - 0.003).max(0.0) / DT_SECONDS).round() as u64;
    let mut drop_max_vy = f64::NEG_INFINITY;
    let mut post_impact_speed = f64::INFINITY;

    for tick in 0..2_500_u64 {
        if tick == release_tick {
            world.push_input(geom.left_fl.input_event(false));
        }
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        if tick >= release_tick + 30 && tick <= release_tick + 1_200 {
            drop_max_vy = drop_max_vy.max(b.vel.y);
        }
        if tick == release_tick + 400 {
            post_impact_speed = b.vel.norm();
        }
    }

    let b = &world.balls()[0];
    let bounce_killed = drop_max_vy < rigid_max_vy * 0.5 && drop_max_vy < 0.25;
    let passed = b.in_play && bounce_killed && post_impact_speed < 0.45;

    TechniqueReport {
        name: "drop_catch",
        passed,
        metrics: format!(
            "drop_vy={drop_max_vy:.3}m/s vs rigid_vy={rigid_max_vy:.3}m/s, post_40ms_v={post_impact_speed:.3}m/s"
        ),
    }
}

fn test_nudge_pass(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    // Ball falling through the center gap just outside the raised right flipper's tip reach
    // so without a nudge it misses the tip and drains.
    let r_tip_active = geom.right_fl.axis_pt(1.0, geom.right_fl.active_angle_rad);
    let r_tip_reach_left = r_tip_active.x - geom.right_fl.tip_radius - BALL_RADIUS_M;
    let safe_gap_x = (r_tip_reach_left - 0.004).max(geom.gap_center_x + 0.004);
    let p_start = Vec3::new(
        safe_gap_x,
        geom.left_fl.pivot.y + 0.115,
        geom.left_fl.pivot.z + BALL_RADIUS_M,
    );
    let v_start = Vec3::new(0.0, -0.75, 0.0);

    // 1) Baseline without nudge -> falls straight past the flipper line into drain zone
    let mut w_no_nudge = new_world(table, 108);
    w_no_nudge.push_input(geom.right_fl.input_event(true));
    w_no_nudge.step_us(60_000);
    w_no_nudge.place_ball(None, p_start, v_start, Vec3::ZERO);
    let mut base_min_y = p_start.y;
    let mut base_drained = false;
    for _ in 0..15_000 {
        w_no_nudge.step_tick();
        let b_base = &w_no_nudge.balls()[0];
        if !b_base.in_play {
            base_drained = true;
            break;
        }
        base_min_y = base_min_y.min(b_base.pos.y);
    }
    let baseline_drained = base_drained || base_min_y < geom.left_fl.pivot.y - 0.035;

    // 2) Slap cabinet left (fx < 0) right before ball passes flipper line so ball shifts +X onto right flipper
    let mut world = new_world(table, 108);
    world.push_input(geom.right_fl.input_event(true));
    world.step_us(60_000);
    world.place_ball(None, p_start, v_start, Vec3::ZERO);
    world.step_us(65_000);
    world.push_input(InputEvent::Nudge { fx: -1.40, fy: 0.10 });

    let mut max_x = p_start.x;
    let mut nudged_min_y = p_start.y;
    for _ in 0..16_000 {
        world.step_tick();
        let b = &world.balls()[0];
        if !b.in_play {
            break;
        }
        max_x = max_x.max(b.pos.x);
        nudged_min_y = nudged_min_y.min(b.pos.y);
    }

    let b = &world.balls()[0];
    let tilted = world.cabinet().tilted;
    let dx_mm = (max_x - p_start.x) * 1000.0;
    let saved_on_right = b.in_play
        && nudged_min_y >= geom.right_fl.pivot.y - 0.020
        && b.pos.y >= geom.right_fl.pivot.y - 0.025
        && max_x > r_tip_active.x;
    let passed = baseline_drained && saved_on_right && !tilted;

    TechniqueReport {
        name: "nudge_pass",
        passed,
        metrics: format!(
            "no_nudge_min_y={base_min_y:.3}m(drained={baseline_drained}), dx=+{dx_mm:.1}mm, nudged_min_y={nudged_min_y:.3}m, saved={saved_on_right}, tilted={tilted}"
        ),
    }
}

fn test_backhand_and_forehand(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    // Same spawn rolling down left flipper; early flip vs late flip yields distinct angles & speeds
    let p_spawn = geom
        .left_fl
        .surface_pt(0.30, geom.left_fl.rest_angle_rad, 0.002);
    let dir_rest = geom.left_fl.dir(geom.left_fl.rest_angle_rad);
    let v_spawn = dir_rest * 0.45;

    let run_timed_shot = |delay_ms: u64| -> (f64, f64, Vec3) {
        let mut world = new_world(table, 109);
        world.place_ball(None, p_spawn, v_spawn, Vec3::ZERO);
        world.step_us(delay_ms * 1000);
        world.push_input(geom.left_fl.input_event(true));

        let mut best_vel = Vec3::ZERO;
        let mut best_speed = 0.0_f64;
        for _ in 0..1_200 {
            world.step_tick();
            let b = &world.balls()[0];
            if b.vel.y > 0.8 && b.vel.norm() > best_speed {
                best_speed = b.vel.norm();
                best_vel = b.vel;
            }
        }
        let angle_deg = best_vel.y.atan2(best_vel.x).to_degrees();
        (angle_deg, best_speed, best_vel)
    };

    // Early flip catches ball nearer the base / high in stroke -> shoots left/up (backhand)
    // Late flip catches ball further down blade / earlier in stroke -> shoots right/cross (forehand)
    let (ang_early, spd_early, vel_early) = run_timed_shot(25);
    let (ang_late, spd_late, vel_late) = run_timed_shot(80);

    let angle_diff_deg = (ang_early - ang_late).abs();
    let passed = vel_early.y > 1.0
        && vel_late.y > 1.0
        && spd_early > 1.2
        && spd_late > 1.2
        && angle_diff_deg > 12.0;

    TechniqueReport {
        name: "backhand_and_forehand",
        passed,
        metrics: format!(
            "early=({ang_early:.1}deg, {spd_early:.2}m/s), late=({ang_late:.1}deg, {spd_late:.2}m/s), delta={angle_diff_deg:.1}deg"
        ),
    }
}

fn test_ramp_reject(table: &TablePackage, geom: &TableGeom) -> TechniqueReport {
    let Some(ramp) = &geom.ramp else {
        return TechniqueReport {
            name: "ramp_reject",
            passed: false,
            metrics: "no Ramp TriangleMesh found in TablePackage".into(),
        };
    };

    let y_spawn = ramp.entry_y - 0.06;
    let z_spawn = BALL_RADIUS_M;

    // 1. Slow ball: climbs part of ramp, loses momentum, rolls back below entry_y
    let mut w_slow = new_world(table, 110);
    w_slow.place_ball(
        None,
        Vec3::new(ramp.entry_center_x, y_spawn, z_spawn),
        Vec3::new(0.0, 1.05, 0.0),
        Vec3::ZERO,
    );
    let mut slow_peak_z = z_spawn;
    let mut slow_peak_y = y_spawn;
    let mut slow_reversed = false;
    for _ in 0..15_000 {
        w_slow.step_tick();
        let b = &w_slow.balls()[0];
        slow_peak_z = slow_peak_z.max(b.pos.z);
        slow_peak_y = slow_peak_y.max(b.pos.y);
        if b.vel.y < -0.15 && slow_peak_y > ramp.entry_y {
            slow_reversed = true;
        }
    }
    let slow_final_y = w_slow.balls()[0].pos.y;
    let slow_ok = slow_peak_z > z_spawn + 0.002 && slow_reversed && slow_final_y < ramp.entry_y;

    // 2. Fast ball: climbs all the way up the ramp bed
    let mut w_fast = new_world(table, 111);
    w_fast.place_ball(
        None,
        Vec3::new(ramp.entry_center_x, y_spawn, z_spawn),
        Vec3::new(0.0, 3.25, 0.0),
        Vec3::ZERO,
    );
    let mut fast_peak_z = z_spawn;
    let mut fast_peak_y = y_spawn;
    for _ in 0..10_000 {
        w_fast.step_tick();
        let b = &w_fast.balls()[0];
        fast_peak_z = fast_peak_z.max(b.pos.z);
        fast_peak_y = fast_peak_y.max(b.pos.y);
    }
    let fast_ok = fast_peak_z >= ramp.bed_max_z + BALL_RADIUS_M * 0.35
        && fast_peak_y >= ramp.bed_max_y - 0.08;

    // 3. Lip grazing: ball shot slightly off-center strikes ramp lip wall or flanking post and deflects
    let graze_x = if let Some((post_base, post_r)) = ramp.flank_post_left {
        post_base.x + post_r + BALL_RADIUS_M * 0.35
    } else {
        ramp.entry_left_x - BALL_RADIUS_M * 0.25
    };
    let mut w_graze = new_world(table, 112);
    w_graze.place_ball(
        None,
        Vec3::new(graze_x, y_spawn, z_spawn),
        Vec3::new(0.0, 2.40, 0.0),
        Vec3::ZERO,
    );
    let mut graze_peak_z = z_spawn;
    let mut graze_max_vx = 0.0_f64;
    for _ in 0..4_000 {
        w_graze.step_tick();
        let b = &w_graze.balls()[0];
        graze_peak_z = graze_peak_z.max(b.pos.z);
        graze_max_vx = graze_max_vx.max(b.vel.x.abs());
    }
    let graze_ok = graze_max_vx > 0.25 && graze_peak_z < ramp.bed_max_z * 0.65;

    let passed = slow_ok && fast_ok && graze_ok;
    TechniqueReport {
        name: "ramp_reject",
        passed,
        metrics: format!(
            "slow_z={:.3}m->y={slow_final_y:.3}({slow_ok}), fast_z={fast_peak_z:.3}m/y={fast_peak_y:.3}({fast_ok}), graze_vx={graze_max_vx:.2}m/s({graze_ok})",
            slow_peak_z
        ),
    }
}

pub fn run_verify_techniques(table: &TablePackage) -> Result<bool, String> {
    let geom = TableGeom::extract(table)?;
    let reports = vec![
        test_cradle_1_ball(table, &geom),
        test_cradle_2_balls(table, &geom),
        test_dead_flip(table, &geom),
        test_post_pass(table, &geom),
        test_tap_pass(table, &geom),
        test_live_catch(table, &geom),
        test_drop_catch(table, &geom),
        test_nudge_pass(table, &geom),
        test_backhand_and_forehand(table, &geom),
        test_ramp_reject(table, &geom),
    ];

    println!(
        "=== Pinball Technique Verification on '{}' ({}) ===",
        table.meta.name, table.meta.id
    );
    println!("{:<22} | {:<6} | {}", "Technique", "Status", "Metrics");
    println!("{:-<22}-+-{:-<6}-+-{:-<64}", "", "", "");

    let mut all_ok = true;
    for r in &reports {
        let status = if r.passed { "PASS" } else { "FAIL" };
        if !r.passed {
            all_ok = false;
        }
        println!("{:<22} | {:<6} | {}", r.name, status, r.metrics);
    }

    let passed_count = reports.iter().filter(|r| r.passed).count();
    println!(
        "Summary: {}/{} techniques PASSED",
        passed_count,
        reports.len()
    );
    Ok(all_ok)
}
