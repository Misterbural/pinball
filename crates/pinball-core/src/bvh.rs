use pinball_schema::Vec3;

/// Axis-aligned bounding box in playfield local coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f64::INFINITY),
        max: Vec3::splat(f64::NEG_INFINITY),
    };

    #[inline]
    pub const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn from_point(p: Vec3) -> Self {
        Self { min: p, max: p }
    }

    #[inline]
    pub fn from_sphere(center: Vec3, radius: f64) -> Self {
        let r = Vec3::splat(radius);
        Self {
            min: center - r,
            max: center + r,
        }
    }

    #[inline]
    pub fn from_swept_sphere(p0: Vec3, p1: Vec3, radius: f64) -> Self {
        let r = Vec3::splat(radius);
        Self {
            min: p0.min(p1) - r,
            max: p0.max(p1) + r,
        }
    }

    #[inline]
    pub fn from_points(points: &[Vec3]) -> Self {
        let mut out = Self::EMPTY;
        for &p in points {
            out.min = out.min.min(p);
            out.max = out.max.max(p);
        }
        out
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y && self.min.z <= self.max.z
    }

    #[inline]
    pub fn expand(&self, margin: f64) -> Self {
        let m = Vec3::splat(margin);
        Self {
            min: self.min - m,
            max: self.max + m,
        }
    }

    #[inline]
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    #[inline]
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    #[inline]
    pub fn extents(&self) -> Vec3 {
        self.max - self.min
    }

    #[inline]
    pub fn surface_area(&self) -> f64 {
        if !self.is_valid() {
            return 0.0;
        }
        let d = self.max - self.min;
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }

    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
            && self.min.z <= other.max.z
            && self.max.z >= other.min.z
    }

    /// Slab intersection test for segment `p0 -> p1` against this AABB expanded by `radius`.
    #[inline]
    pub fn intersects_swept_sphere(&self, p0: Vec3, p1: Vec3, radius: f64) -> bool {
        let bmin = self.min - Vec3::splat(radius);
        let bmax = self.max + Vec3::splat(radius);
        let d = p1 - p0;

        let mut tmin = 0.0_f64;
        let mut tmax = 1.0_f64;

        // X slab
        if d.x.abs() < 1e-15 {
            if p0.x < bmin.x || p0.x > bmax.x {
                return false;
            }
        } else {
            let inv = 1.0 / d.x;
            let mut t1 = (bmin.x - p0.x) * inv;
            let mut t2 = (bmax.x - p0.x) * inv;
            if t1 > t2 {
                core::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return false;
            }
        }

        // Y slab
        if d.y.abs() < 1e-15 {
            if p0.y < bmin.y || p0.y > bmax.y {
                return false;
            }
        } else {
            let inv = 1.0 / d.y;
            let mut t1 = (bmin.y - p0.y) * inv;
            let mut t2 = (bmax.y - p0.y) * inv;
            if t1 > t2 {
                core::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return false;
            }
        }

        // Z slab
        if d.z.abs() < 1e-15 {
            if p0.z < bmin.z || p0.z > bmax.z {
                return false;
            }
        } else {
            let inv = 1.0 / d.z;
            let mut t1 = (bmin.z - p0.z) * inv;
            let mut t2 = (bmax.z - p0.z) * inv;
            if t1 > t2 {
                core::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return false;
            }
        }

        true
    }
}

#[derive(Debug, Clone)]
pub struct BvhNode {
    pub aabb: Aabb,
    pub left: u32,
    pub right: u32,
    pub first_prim: u32,
    pub prim_count: u32,
}

/// Flat-array Bounding Volume Hierarchy over indexed primitives (PH-4).
#[derive(Debug, Clone, Default)]
pub struct Bvh {
    nodes: Vec<BvhNode>,
    prim_indices: Vec<u32>,
}

impl Bvh {
    const LEAF_MAX_PRIMS: usize = 4;

    pub fn build(aabbs: &[Aabb]) -> Self {
        if aabbs.is_empty() {
            return Self::default();
        }
        let mut prim_indices: Vec<u32> = (0..aabbs.len() as u32).collect();
        let mut nodes = Vec::with_capacity(aabbs.len() * 2);
        let len = prim_indices.len();
        build_recursive(aabbs, &mut prim_indices, &mut nodes, 0, len);
        Self {
            nodes,
            prim_indices,
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[inline]
    pub fn root_aabb(&self) -> Option<Aabb> {
        self.nodes.first().map(|n| n.aabb)
    }

    /// Appends indices of all primitives whose AABB intersects `query` into `out` (caller clears `out`).
    pub fn query_aabb(&self, query: &Aabb, out: &mut Vec<u32>) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; 128];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if !node.aabb.intersects(query) {
                continue;
            }
            if node.prim_count > 0 {
                let start = node.first_prim as usize;
                let end = start + node.prim_count as usize;
                out.extend_from_slice(&self.prim_indices[start..end]);
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left;
                stack[sp + 1] = node.right;
                sp += 2;
            }
        }
    }

    /// Appends indices of all primitives potentially intersected by a swept sphere `p0 -> p1` of `radius`.
    pub fn query_swept_sphere(&self, p0: Vec3, p1: Vec3, radius: f64, out: &mut Vec<u32>) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; 128];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if !node.aabb.intersects_swept_sphere(p0, p1, radius) {
                continue;
            }
            if node.prim_count > 0 {
                let start = node.first_prim as usize;
                let end = start + node.prim_count as usize;
                out.extend_from_slice(&self.prim_indices[start..end]);
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.left;
                stack[sp + 1] = node.right;
                sp += 2;
            }
        }
    }
}

fn build_recursive(
    aabbs: &[Aabb],
    prim_indices: &mut [u32],
    nodes: &mut Vec<BvhNode>,
    offset: usize,
    count: usize,
) -> u32 {
    let mut node_aabb = Aabb::EMPTY;
    let mut centroid_aabb = Aabb::EMPTY;
    for &idx in &prim_indices[offset..offset + count] {
        let b = aabbs[idx as usize];
        node_aabb = node_aabb.union(&b);
        centroid_aabb = centroid_aabb.union(&Aabb::from_point(b.center()));
    }

    let node_idx = nodes.len() as u32;
    if count <= Bvh::LEAF_MAX_PRIMS {
        nodes.push(BvhNode {
            aabb: node_aabb,
            left: 0,
            right: 0,
            first_prim: offset as u32,
            prim_count: count as u32,
        });
        return node_idx;
    }

    let ext = centroid_aabb.extents();
    let axis = if ext.x >= ext.y && ext.x >= ext.z {
        0
    } else if ext.y >= ext.z {
        1
    } else {
        2
    };

    let axis_val = |p: Vec3| match axis {
        0 => p.x,
        1 => p.y,
        _ => p.z,
    };

    let span = axis_val(ext);
    if span <= 1e-12 {
        nodes.push(BvhNode {
            aabb: node_aabb,
            left: 0,
            right: 0,
            first_prim: offset as u32,
            prim_count: count as u32,
        });
        return node_idx;
    }

    // Binned SAH (8 bins) for fast, high-quality split without O(N log N) sorting overhead.
    const NUM_BINS: usize = 8;
    #[derive(Clone, Copy)]
    struct Bin {
        aabb: Aabb,
        count: usize,
    }
    let mut bins = [Bin {
        aabb: Aabb::EMPTY,
        count: 0,
    }; NUM_BINS];

    let min_c = axis_val(centroid_aabb.min);
    let scale = (NUM_BINS as f64) / span;
    for &idx in &prim_indices[offset..offset + count] {
        let c = axis_val(aabbs[idx as usize].center());
        let bin = (((c - min_c) * scale) as usize).min(NUM_BINS - 1);
        bins[bin].count += 1;
        bins[bin].aabb = bins[bin].aabb.union(&aabbs[idx as usize]);
    }

    let mut left_area = [0.0f64; NUM_BINS - 1];
    let mut left_count = [0usize; NUM_BINS - 1];
    let mut cur_box = Aabb::EMPTY;
    let mut cur_sum = 0usize;
    for i in 0..(NUM_BINS - 1) {
        cur_sum += bins[i].count;
        cur_box = cur_box.union(&bins[i].aabb);
        left_count[i] = cur_sum;
        left_area[i] = cur_box.surface_area();
    }

    let mut right_area = [0.0f64; NUM_BINS - 1];
    let mut right_count = [0usize; NUM_BINS - 1];
    cur_box = Aabb::EMPTY;
    cur_sum = 0;
    for i in (1..NUM_BINS).rev() {
        cur_sum += bins[i].count;
        cur_box = cur_box.union(&bins[i].aabb);
        right_count[i - 1] = cur_sum;
        right_area[i - 1] = cur_box.surface_area();
    }

    let mut best_bin = None;
    let mut best_cost = f64::INFINITY;
    for i in 0..(NUM_BINS - 1) {
        if left_count[i] > 0 && right_count[i] > 0 {
            let cost =
                (left_count[i] as f64) * left_area[i] + (right_count[i] as f64) * right_area[i];
            if cost < best_cost {
                best_cost = cost;
                best_bin = Some(i);
            }
        }
    }

    let mid_rel = if let Some(split_bin) = best_bin {
        let slice = &mut prim_indices[offset..offset + count];
        let mut left = 0usize;
        let mut right = slice.len();
        while left < right {
            let c = axis_val(aabbs[slice[left] as usize].center());
            let bin = (((c - min_c) * scale) as usize).min(NUM_BINS - 1);
            if bin <= split_bin {
                left += 1;
            } else {
                right -= 1;
                slice.swap(left, right);
            }
        }
        left
    } else {
        count / 2
    };

    let mid_rel = if mid_rel == 0 || mid_rel == count {
        count / 2
    } else {
        mid_rel
    };

    nodes.push(BvhNode {
        aabb: node_aabb,
        left: 0,
        right: 0,
        first_prim: 0,
        prim_count: 0,
    });

    let left_child = build_recursive(aabbs, prim_indices, nodes, offset, mid_rel);
    let right_child = build_recursive(aabbs, prim_indices, nodes, offset + mid_rel, count - mid_rel);
    nodes[node_idx as usize].left = left_child;
    nodes[node_idx as usize].right = right_child;
    node_idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bvh_queries_match_brute_force() {
        let mut boxes = Vec::new();
        for i in 0..100 {
            let x = (i % 10) as f64 * 0.05;
            let y = (i / 10) as f64 * 0.10;
            boxes.push(Aabb::new(
                Vec3::new(x, y, 0.0),
                Vec3::new(x + 0.03, y + 0.03, 0.04),
            ));
        }
        let bvh = Bvh::build(&boxes);
        let p0 = Vec3::new(0.02, 0.02, 0.02);
        let p1 = Vec3::new(0.42, 0.85, 0.02);
        let r = 0.0135;

        let mut hits = Vec::new();
        bvh.query_swept_sphere(p0, p1, r, &mut hits);
        hits.sort_unstable();
        hits.dedup();

        let mut expected = Vec::new();
        for (i, b) in boxes.iter().enumerate() {
            if b.intersects_swept_sphere(p0, p1, r) {
                expected.push(i as u32);
            }
        }
        for e in &expected {
            assert!(hits.contains(e), "BVH missed primitive {e}");
        }
        assert!(hits.len() < boxes.len() / 2);
    }
}
