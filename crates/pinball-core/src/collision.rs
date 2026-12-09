use crate::bvh::{Aabb, Bvh};
use pinball_schema::{ColliderDef, ColliderRole, ColliderShape, HeightMap, Quat, Vec3};

/// Result of a continuous swept-sphere collision query (`t in [0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SweptHit {
    /// Normalized time of impact in `[0.0, 1.0]`; `0.0` indicates overlap at start.
    pub toi: f64,
    /// Contact point on the collider surface in world coordinates.
    pub point: Vec3,
    /// Unit contact normal pointing from collider surface toward the ball center.
    pub normal: Vec3,
    /// Penetration depth (`> 0.0` when overlapping at `t = 0.0`, `0.0` for clean swept TOI).
    pub penetration: f64,
}

#[derive(Debug, Clone)]
pub struct CompiledMesh {
    pub vertices: Vec<Vec3>,
    pub indices: Vec<[u32; 3]>,
    pub face_normals: Vec<Vec3>,
    pub double_sided: bool,
    pub bvh: Bvh,
}

impl CompiledMesh {
    pub fn new(vertices: Vec<Vec3>, indices: Vec<[u32; 3]>, double_sided: bool) -> Self {
        let mut face_normals = Vec::with_capacity(indices.len());
        let mut tri_aabbs = Vec::with_capacity(indices.len());
        for &[i0, i1, i2] in &indices {
            let v0 = vertices.get(i0 as usize).copied().unwrap_or(Vec3::ZERO);
            let v1 = vertices.get(i1 as usize).copied().unwrap_or(Vec3::ZERO);
            let v2 = vertices.get(i2 as usize).copied().unwrap_or(Vec3::ZERO);
            let n = (v1 - v0).cross(v2 - v0).normalize_or(Vec3::UNIT_Z);
            face_normals.push(n);
            tri_aabbs.push(Aabb::from_points(&[v0, v1, v2]));
        }
        let bvh = Bvh::build(&tri_aabbs);
        Self {
            vertices,
            indices,
            face_normals,
            double_sided,
            bvh,
        }
    }

    pub fn aabb(&self) -> Aabb {
        self.bvh.root_aabb().unwrap_or(Aabb::EMPTY)
    }

    /// Queries the earliest swept hit across all candidate triangles, plus optionally collects
    /// overlapping (`toi == 0`) contacts for multi-contact resolution.
    pub fn swept_sphere(
        &self,
        p0: Vec3,
        p1: Vec3,
        radius: f64,
        tri_scratch: &mut Vec<u32>,
    ) -> Option<SweptHit> {
        tri_scratch.clear();
        self.bvh.query_swept_sphere(p0, p1, radius, tri_scratch);
        let mut best: Option<SweptHit> = None;
        for &tri_idx in tri_scratch.iter() {
            let [i0, i1, i2] = self.indices[tri_idx as usize];
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                self.vertices.get(i0 as usize),
                self.vertices.get(i1 as usize),
                self.vertices.get(i2 as usize),
            ) else {
                continue;
            };
            let n = self.face_normals[tri_idx as usize];
            if let Some(hit) =
                swept_sphere_vs_triangle(p0, p1, radius, v0, v1, v2, n, self.double_sided)
            {
                best = match best {
                    None => Some(hit),
                    Some(prev) => {
                        if hit.toi < prev.toi - 1e-9
                            || ((hit.toi - prev.toi).abs() <= 1e-9
                                && hit.penetration > prev.penetration)
                        {
                            Some(hit)
                        } else {
                            Some(prev)
                        }
                    }
                };
            }
        }
        best
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WireSegment {
    pub a: Vec3,
    pub b: Vec3,
    pub rail: u8, // 0 = path_a, 1 = path_b
}

#[derive(Debug, Clone)]
pub struct CompiledWireform {
    pub segments: Vec<WireSegment>,
    pub wire_radius: f64,
    pub bvh: Bvh,
}

impl CompiledWireform {
    pub fn new(path_a: &[Vec3], path_b: &[Vec3], wire_radius: f64) -> Self {
        let mut segments =
            Vec::with_capacity(path_a.len().saturating_sub(1) + path_b.len().saturating_sub(1));
        let mut aabbs = Vec::with_capacity(segments.capacity());

        for w in path_a.windows(2) {
            segments.push(WireSegment {
                a: w[0],
                b: w[1],
                rail: 0,
            });
            aabbs.push(Aabb::from_swept_sphere(w[0], w[1], wire_radius));
        }
        for w in path_b.windows(2) {
            segments.push(WireSegment {
                a: w[0],
                b: w[1],
                rail: 1,
            });
            aabbs.push(Aabb::from_swept_sphere(w[0], w[1], wire_radius));
        }
        let bvh = Bvh::build(&aabbs);
        Self {
            segments,
            wire_radius,
            bvh,
        }
    }

    pub fn aabb(&self) -> Aabb {
        self.bvh.root_aabb().unwrap_or(Aabb::EMPTY)
    }

    /// Returns the earliest swept hits for rail A and rail B independently so a ball riding
    /// a dual-wire track naturally establishes simultaneous 2-point contact (MC-19).
    pub fn swept_rails(
        &self,
        p0: Vec3,
        p1: Vec3,
        ball_radius: f64,
        seg_scratch: &mut Vec<u32>,
    ) -> [Option<SweptHit>; 2] {
        seg_scratch.clear();
        self.bvh
            .query_swept_sphere(p0, p1, ball_radius, seg_scratch);
        let mut best: [Option<SweptHit>; 2] = [None, None];
        for &seg_idx in seg_scratch.iter() {
            let seg = self.segments[seg_idx as usize];
            if let Some(hit) = swept_sphere_vs_capsule(p0, p1, ball_radius, seg.a, seg.b, self.wire_radius)
            {
                let slot = &mut best[seg.rail as usize];
                *slot = match *slot {
                    None => Some(hit),
                    Some(prev) => {
                        if hit.toi < prev.toi - 1e-9
                            || ((hit.toi - prev.toi).abs() <= 1e-9
                                && hit.penetration > prev.penetration)
                        {
                            Some(hit)
                        } else {
                            Some(prev)
                        }
                    }
                };
            }
        }
        best
    }
}

#[derive(Debug, Clone)]
pub enum CompiledShape {
    Plane {
        point: Vec3,
        normal: Vec3,
        bounds_min: Option<Vec3>,
        bounds_max: Option<Vec3>,
    },
    Box {
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
    },
    Capsule {
        a: Vec3,
        b: Vec3,
        radius: f64,
    },
    Cylinder {
        base: Vec3,
        axis: Vec3,
        height: f64,
        radius: f64,
    },
    Disk {
        center: Vec3,
        normal: Vec3,
        radius: f64,
        thickness: f64,
    },
    TriangleMesh(CompiledMesh),
    WireformRail(CompiledWireform),
}

#[derive(Debug, Clone)]
pub struct CompiledCollider {
    pub id: String,
    pub material_idx: usize,
    pub role: ColliderRole,
    pub is_sensor: bool,
    pub switch_idx: Option<usize>,
    pub layer_mask: u32,
    pub shape: CompiledShape,
    pub aabb: Option<Aabb>,
}

impl CompiledCollider {
    pub fn compile(def: &ColliderDef, material_idx: usize, switch_idx: Option<usize>) -> Self {
        let (shape, aabb) = match &def.shape {
            ColliderShape::Plane {
                point,
                normal,
                bounds_min,
                bounds_max,
            } => {
                let n = normal.normalize_or(Vec3::UNIT_Z);
                let aabb = match (bounds_min, bounds_max) {
                    (Some(bmin), Some(bmax)) => Some(Aabb::new(*bmin, *bmax).expand(0.002)),
                    _ => None,
                };
                (
                    CompiledShape::Plane {
                        point: *point,
                        normal: n,
                        bounds_min: *bounds_min,
                        bounds_max: *bounds_max,
                    },
                    aabb,
                )
            }
            ColliderShape::Box {
                center,
                half_extents,
                rotation,
            } => {
                let rot = rotation.normalize();
                let aabb = box_world_aabb(*center, *half_extents, rot);
                (
                    CompiledShape::Box {
                        center: *center,
                        half_extents: *half_extents,
                        rotation: rot,
                    },
                    Some(aabb),
                )
            }
            ColliderShape::Capsule { a, b, radius } => (
                CompiledShape::Capsule {
                    a: *a,
                    b: *b,
                    radius: *radius,
                },
                Some(Aabb::from_swept_sphere(*a, *b, *radius)),
            ),
            ColliderShape::Cylinder {
                base,
                axis,
                height,
                radius,
            } => {
                let axis_hat = axis.normalize_or(Vec3::UNIT_Z);
                let top = *base + axis_hat * *height;
                (
                    CompiledShape::Cylinder {
                        base: *base,
                        axis: axis_hat,
                        height: *height,
                        radius: *radius,
                    },
                    Some(Aabb::from_swept_sphere(*base, top, *radius)),
                )
            }
            ColliderShape::Disk {
                center,
                normal,
                radius,
                thickness,
            } => {
                let n = normal.normalize_or(Vec3::UNIT_Z);
                let half_t = 0.5 * thickness.max(0.0);
                let base = *center - n * half_t;
                let top = *center + n * half_t;
                (
                    CompiledShape::Disk {
                        center: *center,
                        normal: n,
                        radius: *radius,
                        thickness: *thickness,
                    },
                    Some(Aabb::from_swept_sphere(base, top, *radius)),
                )
            }
            ColliderShape::TriangleMesh {
                vertices,
                indices,
                double_sided,
            } => {
                let mesh = CompiledMesh::new(vertices.clone(), indices.clone(), *double_sided);
                let aabb = mesh.aabb();
                (
                    CompiledShape::TriangleMesh(mesh),
                    aabb.is_valid().then_some(aabb),
                )
            }
            ColliderShape::WireformRail {
                path_a,
                path_b,
                wire_radius,
            } => {
                let wf = CompiledWireform::new(path_a, path_b, *wire_radius);
                let aabb = wf.aabb();
                (
                    CompiledShape::WireformRail(wf),
                    aabb.is_valid().then_some(aabb),
                )
            }
        };

        Self {
            id: def.id.clone(),
            material_idx,
            role: def.role,
            is_sensor: def.is_sensor,
            switch_idx,
            layer_mask: def.layer_mask,
            shape,
            aabb,
        }
    }

    pub fn swept_sphere(
        &self,
        p0: Vec3,
        p1: Vec3,
        ball_radius: f64,
        tri_scratch: &mut Vec<u32>,
    ) -> [Option<SweptHit>; 2] {
        match &self.shape {
            CompiledShape::Plane {
                point,
                normal,
                bounds_min,
                bounds_max,
            } => [
                swept_sphere_vs_plane(p0, p1, ball_radius, *point, *normal, *bounds_min, *bounds_max),
                None,
            ],
            CompiledShape::Box {
                center,
                half_extents,
                rotation,
            } => [
                swept_sphere_vs_box(p0, p1, ball_radius, *center, *half_extents, *rotation),
                None,
            ],
            CompiledShape::Capsule { a, b, radius } => [
                swept_sphere_vs_capsule(p0, p1, ball_radius, *a, *b, *radius),
                None,
            ],
            CompiledShape::Cylinder {
                base,
                axis,
                height,
                radius,
            } => [
                swept_sphere_vs_cylinder(p0, p1, ball_radius, *base, *axis, *height, *radius),
                None,
            ],
            CompiledShape::Disk {
                center,
                normal,
                radius,
                thickness,
            } => [
                swept_sphere_vs_disk(p0, p1, ball_radius, *center, *normal, *radius, *thickness),
                None,
            ],
            CompiledShape::TriangleMesh(mesh) => {
                [mesh.swept_sphere(p0, p1, ball_radius, tri_scratch), None]
            }
            CompiledShape::WireformRail(wf) => wf.swept_rails(p0, p1, ball_radius, tri_scratch),
        }
    }
}

/// Computes world-space AABB of an oriented box.
#[inline]
pub fn box_world_aabb(center: Vec3, half_extents: Vec3, rotation: Quat) -> Aabb {
    let ax = rotation * Vec3::UNIT_X;
    let ay = rotation * Vec3::UNIT_Y;
    let az = rotation * Vec3::UNIT_Z;
    let ex = ax.x.abs() * half_extents.x + ay.x.abs() * half_extents.y + az.x.abs() * half_extents.z;
    let ey = ax.y.abs() * half_extents.x + ay.y.abs() * half_extents.y + az.y.abs() * half_extents.z;
    let ez = ax.z.abs() * half_extents.x + ay.z.abs() * half_extents.y + az.z.abs() * half_extents.z;
    let ext = Vec3::new(ex, ey, ez);
    Aabb::new(center - ext, center + ext)
}

/// Swept sphere `p0 -> p1` (radius `r`) against a stationary sphere `(center, sphere_r)`.
#[inline]
pub fn swept_sphere_vs_sphere(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    center: Vec3,
    sphere_r: f64,
) -> Option<SweptHit> {
    let r_sum = r + sphere_r;
    let m = p0 - center;
    let d2 = m.norm_sq();
    if d2 <= r_sum * r_sum {
        let dist = d2.sqrt();
        let n = if dist > 1e-12 {
            m / dist
        } else {
            Vec3::UNIT_Z
        };
        return Some(SweptHit {
            toi: 0.0,
            point: center + n * sphere_r,
            normal: n,
            penetration: r_sum - dist,
        });
    }

    let d = p1 - p0;
    let a = d.norm_sq();
    if a <= 1e-24 {
        return None;
    }
    let b = m.dot(d);
    if b >= 0.0 {
        return None;
    }
    let c = d2 - r_sum * r_sum;
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let t = (-b - disc.sqrt()) / a;
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let p_hit = p0 + d * t;
    let n = (p_hit - center).normalize_or(Vec3::UNIT_Z);
    Some(SweptHit {
        toi: t,
        point: center + n * sphere_r,
        normal: n,
        penetration: 0.0,
    })
}

/// Swept sphere `p0 -> p1` (radius `r_a`) vs moving sphere `q0 -> q1` (radius `r_b`).
#[inline]
pub fn swept_sphere_vs_moving_sphere(
    p0: Vec3,
    p1: Vec3,
    r_a: f64,
    q0: Vec3,
    q1: Vec3,
    r_b: f64,
) -> Option<SweptHit> {
    let rel_p0 = p0 - q0;
    let rel_d = (p1 - p0) - (q1 - q0);
    let hit = swept_sphere_vs_sphere(rel_p0, rel_p0 + rel_d, r_a, Vec3::ZERO, r_b)?;
    let q_hit = q0 + (q1 - q0) * hit.toi;
    Some(SweptHit {
        toi: hit.toi,
        point: q_hit + hit.normal * r_b,
        normal: hit.normal,
        penetration: hit.penetration,
    })
}

/// Swept sphere `p0 -> p1` (radius `r`) against a stationary capsule `(a, b, cap_r)`.
pub fn swept_sphere_vs_capsule(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    a: Vec3,
    b: Vec3,
    cap_r: f64,
) -> Option<SweptHit> {
    let ab = b - a;
    let ab_len_sq = ab.norm_sq();
    if ab_len_sq <= 1e-18 {
        return swept_sphere_vs_sphere(p0, p1, r, a, cap_r);
    }

    let r_sum = r + cap_r;

    // Check overlap at t = 0
    let s0 = ((p0 - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0);
    let q0 = a + ab * s0;
    let diff0 = p0 - q0;
    let dist_sq0 = diff0.norm_sq();
    if dist_sq0 <= r_sum * r_sum {
        let dist = dist_sq0.sqrt();
        let n = if dist > 1e-12 {
            diff0 / dist
        } else {
            // Pick arbitrary vector perpendicular to ab if dead-center
            any_perp(ab)
        };
        return Some(SweptHit {
            toi: 0.0,
            point: q0 + n * cap_r,
            normal: n,
            penetration: r_sum - dist,
        });
    }

    let d = p1 - p0;
    let ab_len = ab_len_sq.sqrt();
    let u = ab / ab_len;

    let mut best_t = f64::INFINITY;
    let mut best_hit: Option<SweptHit> = None;

    // 1) Infinite cylinder body around line `a + s * u`, restricted to `0 <= s <= ab_len`.
    let m = p0 - a;
    let m_perp = m - u * m.dot(u);
    let d_perp = d - u * d.dot(u);
    let qa = d_perp.norm_sq();
    if qa > 1e-24 {
        let qb = m_perp.dot(d_perp);
        let qc = m_perp.norm_sq() - r_sum * r_sum;
        let disc = qb * qb - qa * qc;
        if disc >= 0.0 && qb < 0.0 {
            let t = (-qb - disc.sqrt()) / qa;
            if (0.0..=1.0).contains(&t) {
                let p_hit = p0 + d * t;
                let s = (p_hit - a).dot(u);
                if s >= 0.0 && s <= ab_len {
                    let axis_pt = a + u * s;
                    let n = (p_hit - axis_pt).normalize_or(Vec3::UNIT_Z);
                    best_t = t;
                    best_hit = Some(SweptHit {
                        toi: t,
                        point: axis_pt + n * cap_r,
                        normal: n,
                        penetration: 0.0,
                    });
                }
            }
        }
    }

    // 2) Endpoint spheres at `a` and `b`
    if let Some(ha) = swept_sphere_vs_sphere(p0, p1, r, a, cap_r) {
        if ha.toi < best_t {
            best_t = ha.toi;
            best_hit = Some(ha);
        }
    }
    if let Some(hb) = swept_sphere_vs_sphere(p0, p1, r, b, cap_r) {
        if hb.toi < best_t {
            best_hit = Some(hb);
        }
    }

    best_hit
}

/// Swept sphere `p0 -> p1` against a plane (optional AABB bounds `bounds_min..bounds_max`).
pub fn swept_sphere_vs_plane(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    point: Vec3,
    normal: Vec3,
    bounds_min: Option<Vec3>,
    bounds_max: Option<Vec3>,
) -> Option<SweptHit> {
    let n = normal.normalize_or(Vec3::UNIT_Z);
    let d0 = (p0 - point).dot(n);
    let d1 = (p1 - point).dot(n);

    // Ignore deep backside positions (e.g. ball underneath an upper deck)
    if d0 < -0.75 * r {
        return None;
    }

    let check_bounds = |p_on_plane: Vec3| -> bool {
        if let (Some(bmin), Some(bmax)) = (bounds_min, bounds_max) {
            let tol = r;
            p_on_plane.x >= bmin.x - tol
                && p_on_plane.x <= bmax.x + tol
                && p_on_plane.y >= bmin.y - tol
                && p_on_plane.y <= bmax.y + tol
                && p_on_plane.z >= bmin.z - tol
                && p_on_plane.z <= bmax.z + tol
        } else {
            true
        }
    };

    if d0 <= r {
        let p_plane = p0 - n * d0;
        if !check_bounds(p_plane) {
            return None;
        }
        return Some(SweptHit {
            toi: 0.0,
            point: p_plane,
            normal: n,
            penetration: r - d0,
        });
    }

    if d1 < r && d0 > d1 {
        let toi = ((d0 - r) / (d0 - d1)).clamp(0.0, 1.0);
        let p_hit = p0 + (p1 - p0) * toi;
        let p_plane = p_hit - n * r;
        if !check_bounds(p_plane) {
            return None;
        }
        return Some(SweptHit {
            toi,
            point: p_plane,
            normal: n,
            penetration: 0.0,
        });
    }

    None
}

/// Swept sphere `p0 -> p1` against playfield wood surface with optional `HeightMap` (PH-13).
pub fn swept_sphere_vs_playfield(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    width: f64,
    length: f64,
    playfield_z: f64,
    height_map: Option<&HeightMap>,
) -> Option<SweptHit> {
    // Allow ball center slightly inside/at edges while allowing drain drop past y < -0.005
    let in_bounds = |p: Vec3| -> bool {
        p.x >= -r && p.x <= width + r && p.y >= -0.005 && p.y <= length + r
    };

    let Some(hm) = height_map else {
        let d0 = p0.z - playfield_z;
        let d1 = p1.z - playfield_z;
        if d0 < -0.75 * r {
            return None;
        }
        if d0 <= r {
            if !in_bounds(p0) {
                return None;
            }
            return Some(SweptHit {
                toi: 0.0,
                point: Vec3::new(p0.x, p0.y, playfield_z),
                normal: Vec3::UNIT_Z,
                penetration: r - d0,
            });
        }
        if d1 < r && d0 > d1 {
            let toi = ((d0 - r) / (d0 - d1)).clamp(0.0, 1.0);
            let p_hit = p0 + (p1 - p0) * toi;
            if !in_bounds(p_hit) {
                return None;
            }
            return Some(SweptHit {
                toi,
                point: Vec3::new(p_hit.x, p_hit.y, playfield_z),
                normal: Vec3::UNIT_Z,
                penetration: 0.0,
            });
        }
        return None;
    };

    let sample_surface = |x: f64, y: f64| -> (f64, Vec3) {
        let h = playfield_z + hm.sample(x, y);
        let eps = 0.002_f64.min(0.25 * hm.cell_size_x.min(hm.cell_size_y));
        let hx0 = hm.sample(x - eps, y);
        let hx1 = hm.sample(x + eps, y);
        let hy0 = hm.sample(x, y - eps);
        let hy1 = hm.sample(x, y + eps);
        let dhdx = (hx1 - hx0) / (2.0 * eps);
        let dhdy = (hy1 - hy0) / (2.0 * eps);
        let n = Vec3::new(-dhdx, -dhdy, 1.0).normalize_or(Vec3::UNIT_Z);
        (h, n)
    };

    let (h0, n0) = sample_surface(p0.x, p0.y);
    let d0 = (p0.z - h0) * n0.z;
    if d0 < -0.75 * r {
        return None;
    }
    if d0 <= r {
        if !in_bounds(p0) {
            return None;
        }
        return Some(SweptHit {
            toi: 0.0,
            point: Vec3::new(p0.x, p0.y, h0),
            normal: n0,
            penetration: r - d0,
        });
    }

    let (h1, n1) = sample_surface(p1.x, p1.y);
    let d1 = (p1.z - h1) * n1.z;
    if d1 < r {
        // Refine TOI via bisection
        let mut lo = 0.0;
        let mut hi = 1.0;
        for _ in 0..8 {
            let mid = 0.5 * (lo + hi);
            let pm = p0 + (p1 - p0) * mid;
            let (hm_val, nm) = sample_surface(pm.x, pm.y);
            let dm = (pm.z - hm_val) * nm.z;
            if dm > r {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let toi = 0.5 * (lo + hi);
        let p_hit = p0 + (p1 - p0) * toi;
        if !in_bounds(p_hit) {
            return None;
        }
        let (hh, nh) = sample_surface(p_hit.x, p_hit.y);
        return Some(SweptHit {
            toi,
            point: Vec3::new(p_hit.x, p_hit.y, hh),
            normal: nh,
            penetration: 0.0,
        });
    }
    None
}

/// Swept sphere `p0 -> p1` against an oriented `Box` (`center`, `half_extents`, `rotation`).
pub fn swept_sphere_vs_box(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    center: Vec3,
    half_extents: Vec3,
    rotation: Quat,
) -> Option<SweptHit> {
    let q_inv = rotation.conjugate();
    let lp0 = q_inv * (p0 - center);
    let lp1 = q_inv * (p1 - center);
    let h = half_extents;

    // 1. Check overlap at t = 0
    let clamped = Vec3::new(
        lp0.x.clamp(-h.x, h.x),
        lp0.y.clamp(-h.y, h.y),
        lp0.z.clamp(-h.z, h.z),
    );
    let diff = lp0 - clamped;
    let dist_sq = diff.norm_sq();
    if dist_sq <= r * r {
        let (local_pt, local_n, pen) = if dist_sq > 1e-20 {
            let dist = dist_sq.sqrt();
            (clamped, diff / dist, r - dist)
        } else {
            // Center is inside box: push out along nearest face
            let dx = h.x - lp0.x.abs();
            let dy = h.y - lp0.y.abs();
            let dz = h.z - lp0.z.abs();
            if dx <= dy && dx <= dz {
                let s = if lp0.x >= 0.0 { 1.0 } else { -1.0 };
                (
                    Vec3::new(s * h.x, lp0.y, lp0.z),
                    Vec3::new(s, 0.0, 0.0),
                    r + dx,
                )
            } else if dy <= dz {
                let s = if lp0.y >= 0.0 { 1.0 } else { -1.0 };
                (
                    Vec3::new(lp0.x, s * h.y, lp0.z),
                    Vec3::new(0.0, s, 0.0),
                    r + dy,
                )
            } else {
                let s = if lp0.z >= 0.0 { 1.0 } else { -1.0 };
                (
                    Vec3::new(lp0.x, lp0.y, s * h.z),
                    Vec3::new(0.0, 0.0, s),
                    r + dz,
                )
            }
        };
        return Some(SweptHit {
            toi: 0.0,
            point: center + rotation * local_pt,
            normal: (rotation * local_n).normalize_or(Vec3::UNIT_Z),
            penetration: pen,
        });
    }

    // 2. Quick reject against expanded AABB `[-h - r, +h + r]`
    let expanded = Aabb::new(-h, h);
    if !expanded.intersects_swept_sphere(lp0, lp1, r) {
        return None;
    }

    let d = lp1 - lp0;
    let mut best: Option<SweptHit> = None;
    let mut update_best = |cand: SweptHit| {
        best = match best {
            None => Some(cand),
            Some(prev) if cand.toi < prev.toi => Some(cand),
            Some(prev) => Some(prev),
        };
    };

    // 3. Test 6 offset face rectangles
    // +X / -X faces
    if d.x.abs() > 1e-15 {
        for s in [-1.0_f64, 1.0_f64] {
            let target_x = s * (h.x + r);
            let t = (target_x - lp0.x) / d.x;
            if (0.0..=1.0).contains(&t) && (lp0.x - s * h.x) * s >= r {
                let pt = lp0 + d * t;
                if pt.y.abs() <= h.y && pt.z.abs() <= h.z {
                    update_best(SweptHit {
                        toi: t,
                        point: Vec3::new(s * h.x, pt.y, pt.z),
                        normal: Vec3::new(s, 0.0, 0.0),
                        penetration: 0.0,
                    });
                }
            }
        }
    }
    // +Y / -Y faces
    if d.y.abs() > 1e-15 {
        for s in [-1.0_f64, 1.0_f64] {
            let target_y = s * (h.y + r);
            let t = (target_y - lp0.y) / d.y;
            if (0.0..=1.0).contains(&t) && (lp0.y - s * h.y) * s >= r {
                let pt = lp0 + d * t;
                if pt.x.abs() <= h.x && pt.z.abs() <= h.z {
                    update_best(SweptHit {
                        toi: t,
                        point: Vec3::new(pt.x, s * h.y, pt.z),
                        normal: Vec3::new(0.0, s, 0.0),
                        penetration: 0.0,
                    });
                }
            }
        }
    }
    // +Z / -Z faces
    if d.z.abs() > 1e-15 {
        for s in [-1.0_f64, 1.0_f64] {
            let target_z = s * (h.z + r);
            let t = (target_z - lp0.z) / d.z;
            if (0.0..=1.0).contains(&t) && (lp0.z - s * h.z) * s >= r {
                let pt = lp0 + d * t;
                if pt.x.abs() <= h.x && pt.y.abs() <= h.y {
                    update_best(SweptHit {
                        toi: t,
                        point: Vec3::new(pt.x, pt.y, s * h.z),
                        normal: Vec3::new(0.0, 0.0, s),
                        penetration: 0.0,
                    });
                }
            }
        }
    }

    // 4. Test 12 edge capsules (includes all 8 corners automatically)
    let edges: [(Vec3, Vec3); 12] = [
        // 4 along X
        (Vec3::new(-h.x, -h.y, -h.z), Vec3::new(h.x, -h.y, -h.z)),
        (Vec3::new(-h.x, h.y, -h.z), Vec3::new(h.x, h.y, -h.z)),
        (Vec3::new(-h.x, -h.y, h.z), Vec3::new(h.x, -h.y, h.z)),
        (Vec3::new(-h.x, h.y, h.z), Vec3::new(h.x, h.y, h.z)),
        // 4 along Y
        (Vec3::new(-h.x, -h.y, -h.z), Vec3::new(-h.x, h.y, -h.z)),
        (Vec3::new(h.x, -h.y, -h.z), Vec3::new(h.x, h.y, -h.z)),
        (Vec3::new(-h.x, -h.y, h.z), Vec3::new(-h.x, h.y, h.z)),
        (Vec3::new(h.x, -h.y, h.z), Vec3::new(h.x, h.y, h.z)),
        // 4 along Z
        (Vec3::new(-h.x, -h.y, -h.z), Vec3::new(-h.x, -h.y, h.z)),
        (Vec3::new(h.x, -h.y, -h.z), Vec3::new(h.x, -h.y, h.z)),
        (Vec3::new(-h.x, h.y, -h.z), Vec3::new(-h.x, h.y, h.z)),
        (Vec3::new(h.x, h.y, -h.z), Vec3::new(h.x, h.y, h.z)),
    ];
    for (ea, eb) in edges {
        if let Some(edge_hit) = swept_sphere_vs_capsule(lp0, lp1, r, ea, eb, 0.0) {
            update_best(edge_hit);
        }
    }

    best.map(|hit| SweptHit {
        toi: hit.toi,
        point: center + rotation * hit.point,
        normal: (rotation * hit.normal).normalize_or(Vec3::UNIT_Z),
        penetration: hit.penetration,
    })
}

/// Exact SDF `(signed_dist_to_surface - ball_r, outward_normal, closest_surface_point)` for a cylinder.
#[inline]
fn cylinder_sdf(
    p: Vec3,
    base: Vec3,
    axis: Vec3,
    height: f64,
    radius: f64,
    ball_r: f64,
) -> (f64, Vec3, Vec3) {
    let rel = p - base;
    let s = rel.dot(axis);
    let perp = rel - axis * s;
    let rho = perp.norm();
    let perp_dir = if rho > 1e-12 {
        perp / rho
    } else {
        any_perp(axis)
    };

    let dr = rho - radius;
    let dz = if s < 0.0 {
        -s
    } else if s > height {
        s - height
    } else {
        0.0
    };

    if dr <= 0.0 && dz == 0.0 {
        // Ball center is inside the cylinder volume
        let dist_top = height - s;
        let dist_bot = s;
        let dist_side = radius - rho;
        if dist_side <= dist_top && dist_side <= dist_bot {
            let surf_pt = base + axis * s + perp_dir * radius;
            return (-dist_side - ball_r, perp_dir, surf_pt);
        } else if dist_top <= dist_bot {
            let surf_pt = base + axis * height + perp;
            return (-dist_top - ball_r, axis, surf_pt);
        } else {
            let surf_pt = base + perp;
            return (-dist_bot - ball_r, -axis, surf_pt);
        }
    }

    if dr > 0.0 && dz > 0.0 {
        // Rim region
        let dist = (dr * dr + dz * dz).sqrt();
        let cap_z = if s > height { height } else { 0.0 };
        let rim_pt = base + axis * cap_z + perp_dir * radius;
        let n = (p - rim_pt).normalize_or(axis);
        (dist - ball_r, n, rim_pt)
    } else if dr > 0.0 {
        // Side barrel region
        let surf_pt = base + axis * s + perp_dir * radius;
        (dr - ball_r, perp_dir, surf_pt)
    } else {
        // Flat top/bottom cap region
        let (cap_z, n) = if s >= height * 0.5 {
            (height, axis)
        } else {
            (0.0, -axis)
        };
        let surf_pt = base + axis * cap_z + perp;
        (dz - ball_r, n, surf_pt)
    }
}

/// Swept sphere `p0 -> p1` against a `Cylinder { base, axis, height, radius }`.
pub fn swept_sphere_vs_cylinder(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    base: Vec3,
    axis: Vec3,
    height: f64,
    radius: f64,
) -> Option<SweptHit> {
    let u = axis.normalize_or(Vec3::UNIT_Z);
    let h = height.max(0.0);

    let (sdf0, n0, pt0) = cylinder_sdf(p0, base, u, h, radius, r);
    if sdf0 <= 0.0 {
        return Some(SweptHit {
            toi: 0.0,
            point: pt0,
            normal: n0,
            penetration: -sdf0,
        });
    }

    let d = p1 - p0;
    let seg_len = d.norm();
    if seg_len <= 1e-15 {
        return None;
    }

    // Quick bounding AABB reject
    let top = base + u * h;
    let bound = Aabb::from_swept_sphere(base, top, radius);
    if !bound.intersects_swept_sphere(p0, p1, r) {
        return None;
    }

    // Lipschitz conservative advancement (`|d(sdf)/dt| <= seg_len`)
    let mut tau = 0.0_f64;
    let mut best: Option<SweptHit> = None;
    for _ in 0..24 {
        let p = p0 + d * tau;
        let (sdf, n, pt) = cylinder_sdf(p, base, u, h, radius, r);
        if sdf <= 1e-7 {
            best = Some(SweptHit {
                toi: tau,
                point: pt,
                normal: n,
                penetration: 0.0,
            });
            break;
        }
        let dtau = sdf / seg_len;
        if tau + dtau > 1.0 {
            break;
        }
        tau += dtau.max(1e-4);
        if tau >= 1.0 {
            let (sdf_end, n_end, pt_end) = cylinder_sdf(p1, base, u, h, radius, r);
            if sdf_end <= 0.0 {
                best = Some(SweptHit {
                    toi: 1.0,
                    point: pt_end,
                    normal: n_end,
                    penetration: 0.0,
                });
            }
            break;
        }
    }
    best
}

/// Swept sphere against a `Disk { center, normal, radius, thickness }`.
#[inline]
pub fn swept_sphere_vs_disk(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    center: Vec3,
    normal: Vec3,
    radius: f64,
    thickness: f64,
) -> Option<SweptHit> {
    let n = normal.normalize_or(Vec3::UNIT_Z);
    let h = thickness.max(0.0);
    let base = center - n * (0.5 * h);
    swept_sphere_vs_cylinder(p0, p1, r, base, n, h, radius)
}

/// Ericson's exact closest point on triangle `(a, b, c)` to point `p`.
#[inline]
pub fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

#[inline]
fn point_in_triangle_projected(p: Vec3, a: Vec3, b: Vec3, c: Vec3, n: Vec3) -> bool {
    let e0 = b - a;
    let e1 = c - b;
    let e2 = a - c;
    e0.cross(p - a).dot(n) >= -1e-9
        && e1.cross(p - b).dot(n) >= -1e-9
        && e2.cross(p - c).dot(n) >= -1e-9
}

/// Swept sphere `p0 -> p1` against triangle `(v0, v1, v2)` with unit face normal `n`.
pub fn swept_sphere_vs_triangle(
    p0: Vec3,
    p1: Vec3,
    r: f64,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    n: Vec3,
    double_sided: bool,
) -> Option<SweptHit> {
    let q0 = closest_point_on_triangle(p0, v0, v1, v2);
    let diff0 = p0 - q0;
    let dist_sq0 = diff0.norm_sq();
    let signed_d0 = (p0 - v0).dot(n);

    if dist_sq0 <= r * r {
        if !double_sided && signed_d0 < -0.75 * r {
            return None;
        }
        let dist = dist_sq0.sqrt();
        let hit_n = if !double_sided && signed_d0 < 0.0 {
            n
        } else if dist > 1e-12 {
            diff0 / dist
        } else if signed_d0 >= 0.0 {
            n
        } else {
            -n
        };
        return Some(SweptHit {
            toi: 0.0,
            point: q0,
            normal: hit_n,
            penetration: r - dist,
        });
    }

    let d = p1 - p0;
    let mut best: Option<SweptHit> = None;
    let mut update_best = |cand: SweptHit| {
        best = match best {
            None => Some(cand),
            Some(prev) if cand.toi < prev.toi => Some(cand),
            Some(prev) => Some(prev),
        };
    };

    // 1. Face planes (`+n` and optionally `-n`)
    let signed_d1 = (p1 - v0).dot(n);
    if signed_d0 >= r && signed_d1 < r && signed_d0 > signed_d1 {
        let t = ((signed_d0 - r) / (signed_d0 - signed_d1)).clamp(0.0, 1.0);
        let p_hit = p0 + d * t;
        let p_tri = p_hit - n * r;
        if point_in_triangle_projected(p_tri, v0, v1, v2, n) {
            update_best(SweptHit {
                toi: t,
                point: p_tri,
                normal: n,
                penetration: 0.0,
            });
        }
    }
    if double_sided && signed_d0 <= -r && signed_d1 > -r && signed_d1 > signed_d0 {
        let t = ((-signed_d0 - r) / (signed_d1 - signed_d0)).clamp(0.0, 1.0);
        let p_hit = p0 + d * t;
        let p_tri = p_hit + n * r;
        if point_in_triangle_projected(p_tri, v0, v1, v2, n) {
            update_best(SweptHit {
                toi: t,
                point: p_tri,
                normal: -n,
                penetration: 0.0,
            });
        }
    }

    // 2. Three edge capsules (also covers all 3 vertices)
    for (ea, eb) in [(v0, v1), (v1, v2), (v2, v0)] {
        if let Some(edge_hit) = swept_sphere_vs_capsule(p0, p1, r, ea, eb, 0.0) {
            if double_sided || edge_hit.normal.dot(n) >= -0.25 {
                update_best(edge_hit);
            }
        }
    }

    best
}

/// Exact 3D SDF for a rotating tapered-capsule flipper extruded along Z (`[pivot.z, pivot.z + height]`).
#[inline]
pub fn flipper_sdf(
    p: Vec3,
    pivot: Vec3,
    angle_rad: f64,
    length: f64,
    base_radius: f64,
    tip_radius: f64,
    height: f64,
    ball_r: f64,
) -> (f64, Vec3, Vec3) {
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let u = Vec3::new(cos_a, sin_a, 0.0);
    let perp = Vec3::new(-sin_a, cos_a, 0.0);

    let rel_xy = Vec3::new(p.x - pivot.x, p.y - pivot.y, 0.0);
    let px = rel_xy.dot(u);
    let py_signed = rel_xy.dot(perp);
    let py = py_signed.abs();
    let side_sign = if py_signed >= 0.0 { 1.0 } else { -1.0 };

    let l = length.max(1e-6);
    let a = base_radius - tip_radius;
    let b_len = (l * l - a * a).max(1e-12).sqrt();
    let y_proj = px * b_len - py * a;

    let (d2d, n2d, surf_xy) = if y_proj < 0.0 {
        let dist_c = (px * px + py * py).sqrt();
        let n = if dist_c > 1e-12 {
            rel_xy / dist_c
        } else {
            perp * side_sign
        };
        (
            dist_c - base_radius,
            n,
            Vec3::new(pivot.x, pivot.y, 0.0) + n * base_radius,
        )
    } else if y_proj > l * b_len {
        let tip = Vec3::new(pivot.x, pivot.y, 0.0) + u * l;
        let dt = Vec3::new(p.x - tip.x, p.y - tip.y, 0.0);
        let dist_c = dt.norm();
        let n = if dist_c > 1e-12 {
            dt / dist_c
        } else {
            u
        };
        (dist_c - tip_radius, n, tip + n * tip_radius)
    } else {
        let d_side = (px * a + py * b_len) / l - base_radius;
        let n = (u * (a / l) + perp * (side_sign * b_len / l)).normalize_or(perp * side_sign);
        let s_clamp = px.clamp(0.0, l);
        let r_at_s = base_radius + (tip_radius - base_radius) * (s_clamp / l);
        let center_pt = Vec3::new(pivot.x, pivot.y, 0.0) + u * s_clamp;
        (d_side, n, center_pt + n * r_at_s)
    };

    let z_min = pivot.z;
    let z_max = pivot.z + height;
    let dz = if p.z < z_min {
        z_min - p.z
    } else if p.z > z_max {
        p.z - z_max
    } else {
        0.0
    };

    if d2d <= 0.0 && dz == 0.0 {
        let z_top = z_max - p.z;
        let z_bot = p.z - z_min;
        if -d2d <= z_top && -d2d <= z_bot {
            return (
                d2d - ball_r,
                n2d,
                Vec3::new(surf_xy.x, surf_xy.y, p.z),
            );
        } else if z_top <= z_bot {
            return (
                -z_top - ball_r,
                Vec3::UNIT_Z,
                Vec3::new(p.x, p.y, z_max),
            );
        } else {
            return (
                -z_bot - ball_r,
                -Vec3::UNIT_Z,
                Vec3::new(p.x, p.y, z_min),
            );
        }
    }

    if d2d > 0.0 && dz > 0.0 {
        let dist = (d2d * d2d + dz * dz).sqrt();
        let z_edge = if p.z > z_max { z_max } else { z_min };
        let edge_pt = Vec3::new(surf_xy.x, surf_xy.y, z_edge);
        let n = (p - edge_pt).normalize_or(Vec3::UNIT_Z);
        (dist - ball_r, n, edge_pt)
    } else if d2d > 0.0 {
        (d2d - ball_r, n2d, Vec3::new(surf_xy.x, surf_xy.y, p.z))
    } else {
        let (z_cap, nz) = if p.z >= 0.5 * (z_min + z_max) {
            (z_max, Vec3::UNIT_Z)
        } else {
            (z_min, -Vec3::UNIT_Z)
        };
        (dz - ball_r, nz, Vec3::new(p.x, p.y, z_cap))
    }
}

/// Swept sphere `p0 -> p1` against a rotating flipper `angle0 -> angle1` via Lipschitz conservative advancement.
#[allow(clippy::too_many_arguments)]
pub fn swept_sphere_vs_flipper(
    p0: Vec3,
    p1: Vec3,
    ball_r: f64,
    pivot: Vec3,
    angle0: f64,
    angle1: f64,
    length: f64,
    base_radius: f64,
    tip_radius: f64,
    height: f64,
) -> Option<SweptHit> {
    let reach = length + base_radius.max(tip_radius) + ball_r + 0.002;
    let fl_aabb = Aabb::new(
        Vec3::new(pivot.x - reach, pivot.y - reach, pivot.z - ball_r - 0.002),
        Vec3::new(
            pivot.x + reach,
            pivot.y + reach,
            pivot.z + height + ball_r + 0.002,
        ),
    );
    if !fl_aabb.intersects(&Aabb::from_swept_sphere(p0, p1, ball_r)) {
        return None;
    }

    let (sdf0, n0, pt0) = flipper_sdf(
        p0,
        pivot,
        angle0,
        length,
        base_radius,
        tip_radius,
        height,
        ball_r,
    );
    if sdf0 <= 0.0 {
        return Some(SweptHit {
            toi: 0.0,
            point: pt0,
            normal: n0,
            penetration: -sdf0,
        });
    }

    let dp = p1 - p0;
    let d_angle = angle1 - angle0;
    let max_rel_disp = dp.norm() + (length + base_radius.max(tip_radius)) * d_angle.abs();
    if max_rel_disp <= 1e-12 {
        return None;
    }

    let mut tau = 0.0_f64;
    for _ in 0..24 {
        let p = p0 + dp * tau;
        let a = angle0 + d_angle * tau;
        let (sdf, n, pt) =
            flipper_sdf(p, pivot, a, length, base_radius, tip_radius, height, ball_r);
        if sdf <= 1e-7 {
            return Some(SweptHit {
                toi: tau,
                point: pt,
                normal: n,
                penetration: 0.0,
            });
        }
        let dtau = sdf / max_rel_disp;
        if tau + dtau > 1.0 {
            break;
        }
        tau += dtau.max(1e-4);
        if tau >= 1.0 {
            let (sdf1, n1, pt1) = flipper_sdf(
                p1,
                pivot,
                angle1,
                length,
                base_radius,
                tip_radius,
                height,
                ball_r,
            );
            if sdf1 <= 0.0 {
                return Some(SweptHit {
                    toi: 1.0,
                    point: pt1,
                    normal: n1,
                    penetration: 0.0,
                });
            }
            return None;
        }
    }
    None
}

/// Swept sphere `p0 -> p1` against a linearly moving oriented `Box` (`center0 -> center1`).
pub fn swept_sphere_vs_moving_box(
    p0: Vec3,
    p1: Vec3,
    ball_r: f64,
    center0: Vec3,
    center1: Vec3,
    half_extents: Vec3,
    rotation: Quat,
) -> Option<SweptHit> {
    let rel_p0 = p0 - center0;
    let rel_p1 = p1 - center1;
    let hit = swept_sphere_vs_box(rel_p0, rel_p1, ball_r, Vec3::ZERO, half_extents, rotation)?;
    let c_hit = center0 + (center1 - center0) * hit.toi;
    Some(SweptHit {
        toi: hit.toi,
        point: c_hit + hit.point,
        normal: hit.normal,
        penetration: hit.penetration,
    })
}

/// Checks if a swept sphere `p0 -> p1` intersects a segment `(a, b)` of radius `seg_r`.
#[inline]
pub fn swept_sphere_intersects_segment(
    p0: Vec3,
    p1: Vec3,
    ball_r: f64,
    a: Vec3,
    b: Vec3,
    seg_r: f64,
) -> bool {
    swept_sphere_vs_capsule(p0, p1, ball_r, a, b, seg_r).is_some()
}

#[inline]
fn any_perp(v: Vec3) -> Vec3 {
    let ref_v = if v.x.abs() < 0.8 {
        Vec3::UNIT_X
    } else {
        Vec3::UNIT_Y
    };
    v.cross(ref_v).normalize_or(Vec3::UNIT_Z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swept_sphere_hits_zero_thickness_wall() {
        // Ball at 20 m/s for 1 ms (`20 mm` travel > ball radius `13.5 mm`) against thin wall at x=0.10.
        let p0 = Vec3::new(0.080, 0.50, 0.0135);
        let p1 = Vec3::new(0.100, 0.50, 0.0135);
        let hit = swept_sphere_vs_box(
            p0,
            p1,
            0.0135,
            Vec3::new(0.10, 0.50, 0.02),
            Vec3::new(0.0005, 0.20, 0.03),
            Quat::IDENTITY,
        )
        .expect("must not tunnel through 1mm wall at 20 m/s");
        assert!(hit.toi > 0.0 && hit.toi < 0.5);
        assert!((hit.normal.x + 1.0).abs() < 1e-6);
    }

    #[test]
    fn swept_sphere_hits_rotating_flipper() {
        let hit = swept_sphere_vs_flipper(
            Vec3::new(0.20, 0.165, 0.0135),
            Vec3::new(0.20, 0.135, 0.0135),
            0.0135,
            Vec3::new(0.155, 0.145, 0.0),
            -0.2,
            0.35,
            0.076,
            0.011,
            0.006,
            0.025,
        )
        .expect("must hit rotating flipper without tunneling");
        assert!(hit.toi >= 0.0 && hit.toi <= 1.0);
        assert!(hit.normal.y > 0.0);
    }
}
