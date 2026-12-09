"""Fast built-in analytical/rigid-body physics surrogate for pinball calibration.

Implements the canonical Stern-dimension playfield coordinates and ball dynamics:
- Playfield width = 0.51435 m, length = 1.0668 m, origin (0, 0, 0) bottom-left
- +X right, +Y up toward backwall, +Z up toward glass
- Ball diameter = 0.027 m (r = 0.0135 m), mass = 0.080 kg, I = 2/5 m r^2
- Rolling/sliding transition (5/7 rule), rolling resistance, quadratic aero drag
- Velocity-dependent rubber restitution: e(v_n) = e0 / (1 + k * |v_n|)
- Driven left/right lower flippers scaled by flipper_force_scale

Matches the frozen `pinball-cli eval-trajectory` JSON request/response contract.
"""

from __future__ import annotations

import json
import math

TYPE_CHECKING = False
if TYPE_CHECKING:
    from pathlib import Path
    from typing import Any, Mapping, Sequence

PLAYFIELD_WIDTH_M: float = 0.51435
PLAYFIELD_LENGTH_M: float = 1.0668
BALL_DIAMETER_M: float = 0.027
BALL_RADIUS_M: float = 0.0135
BALL_MASS_KG: float = 0.080
BALL_INERTIA: float = 0.4 * BALL_MASS_KG * (BALL_RADIUS_M ** 2)  # 5.832e-6 kg*m^2
GRAVITY: float = 9.80665
AIR_RHO: float = 1.225
BALL_CD: float = 0.47
BALL_AREA: float = math.pi * (BALL_RADIUS_M ** 2)
DEFAULT_SLOPE_DEG: float = 6.5

DEFAULT_PARAMS: dict[str, float] = {
    "slope_deg": 6.5,
    "playfield_mu": 0.14,
    "rolling_resistance": 0.003,
    "rubber_e0": 0.72,
    "rubber_k": 0.14,
    "flipper_force_scale": 1.0,
}


class RubberPost:
    __slots__ = ("x", "y", "radius")

    def __init__(self, x: float, y: float, radius: float) -> None:
        self.x = x
        self.y = y
        self.radius = radius


class FlipperState:
    __slots__ = (
        "side",
        "pivot_x",
        "pivot_y",
        "length",
        "base_radius",
        "tip_radius",
        "rest_angle",
        "active_angle",
        "angle",
        "omega",
        "pressed",
    )

    def __init__(
        self,
        side: str,
        pivot_x: float,
        pivot_y: float,
        length: float,
        base_radius: float,
        tip_radius: float,
        rest_angle: float,
        active_angle: float,
        angle: float,
        omega: float,
        pressed: bool = False,
    ) -> None:
        self.side = side
        self.pivot_x = pivot_x
        self.pivot_y = pivot_y
        self.length = length
        self.base_radius = base_radius
        self.tip_radius = tip_radius
        self.rest_angle = rest_angle
        self.active_angle = active_angle
        self.angle = angle
        self.omega = omega
        self.pressed = pressed


def _default_flippers(width: float) -> tuple[FlipperState, FlipperState]:
    cx = 0.5 * width
    # Canonical 3" flippers near lower apron
    left = FlipperState(
        side="left",
        pivot_x=cx - 0.092,
        pivot_y=0.125,
        length=0.0762,
        base_radius=0.013,
        tip_radius=0.007,
        rest_angle=math.radians(-28.0),
        active_angle=math.radians(26.0),
        angle=math.radians(-28.0),
        omega=0.0,
    )
    right = FlipperState(
        side="right",
        pivot_x=cx + 0.092,
        pivot_y=0.125,
        length=0.0762,
        base_radius=0.013,
        tip_radius=0.007,
        rest_angle=math.radians(180.0 + 28.0),
        active_angle=math.radians(180.0 - 26.0),
        angle=math.radians(180.0 + 28.0),
        omega=0.0,
    )
    return left, right


def _parse_inputs(inputs: Sequence[Mapping[str, Any]] | None) -> list[tuple[float, str, bool]]:
    """Normalize input events into sorted (t_s, side, pressed) tuples."""
    parsed: list[tuple[float, str, bool]] = []
    if not inputs:
        return parsed
    for item in inputs:
        if "t_us" in item:
            t_s = float(item["t_us"]) * 1e-6
        elif "time_us" in item:
            t_s = float(item["time_us"]) * 1e-6
        elif "t" in item:
            t_s = float(item["t"])
        else:
            t_s = 0.0

        ev = item.get("input", item.get("event", item))
        if isinstance(ev, dict):
            if "LeftFlipper" in ev:
                parsed.append((t_s, "left", bool(ev["LeftFlipper"])))
            elif "RightFlipper" in ev:
                parsed.append((t_s, "right", bool(ev["RightFlipper"])))
            elif "flipper" in ev:
                side = str(ev["flipper"]).lower()
                pressed = bool(ev.get("pressed", ev.get("state", True)))
                parsed.append((t_s, side, pressed))
    parsed.sort(key=lambda x: x[0])
    return parsed


def _rubber_restitution(v_n_abs: float, e0: float, k: float) -> float:
    return max(0.05, min(0.99, e0 / (1.0 + max(0.0, k) * v_n_abs)))


def _closest_point_on_segment(
    px: float, py: float, ax: float, ay: float, bx: float, by: float
) -> tuple[float, float, float]:
    abx = bx - ax
    aby = by - ay
    ab2 = abx * abx + aby * aby
    if ab2 <= 1e-18:
        return ax, ay, 0.0
    t = ((px - ax) * abx + (py - ay) * aby) / ab2
    if t < 0.0:
        t = 0.0
    elif t > 1.0:
        t = 1.0
    return ax + t * abx, ay + t * aby, t


def _collide_ball_static_normal(
    vx: float,
    vy: float,
    wx: float,
    wy: float,
    wz: float,
    nx: float,
    ny: float,
    e0: float,
    k: float,
    mu_wall: float,
) -> tuple[float, float, float, float, float]:
    """Apply normal restitution + tangential spin impulse against a static wall/post."""
    vn = vx * nx + vy * ny
    if vn >= 0.0:
        return vx, vy, wx, wy, wz

    r = BALL_RADIUS_M
    e = _rubber_restitution(-vn, e0, k)
    jn = -(1.0 + e) * vn  # per unit mass

    tx = -ny
    ty = nx
    # Contact point relative to ball center is r_c = -r * n
    # v_c_t = (v + omega x (-r * n)) . t = v.t - r * wz
    vt_contact = (vx * tx + vy * ty) - r * wz
    # Effective mass denominator for tangential impulse on a solid sphere:
    # 1/m + r^2 / I = (1 + 5/2)/m = 3.5 / m
    jt = -vt_contact / 3.5
    max_jt = mu_wall * jn
    if jt > max_jt:
        jt = max_jt
    elif jt < -max_jt:
        jt = -max_jt

    vx_new = vx + jn * nx + jt * tx
    vy_new = vy + jn * ny + jt * ty
    # Torque around +Z: (r_c x J)_z = (-r * n) x (jt * t) = -r * jt * (n x t)_z = -r * jt
    # d(wz)/dt * dt = (-r * jt * m) / I = -2.5 * jt / r
    wz_new = wz - 2.5 * jt / r
    return vx_new, vy_new, wx, wy, wz_new


def _step_flipper(fl: FlipperState, dt: float, force_scale: float) -> None:
    """Update flipper angle and angular velocity under coil or return spring."""
    # Torque scaled by flipper_force_scale when energized; return spring otherwise
    if fl.side == "left":
        dir_up = 1.0
        min_a, max_a = fl.rest_angle, fl.active_angle
    else:
        dir_up = -1.0
        min_a, max_a = fl.active_angle, fl.rest_angle

    if fl.pressed:
        # Coil torque proportional to force_scale; damped near active stop
        alpha = dir_up * 2200.0 * max(0.2, force_scale)
        fl.omega += alpha * dt
        max_w = 85.0 * math.sqrt(max(0.2, force_scale))
        if abs(fl.omega) > max_w:
            fl.omega = math.copysign(max_w, fl.omega)
    else:
        # Return spring
        alpha = -dir_up * 900.0 - 12.0 * fl.omega
        fl.omega += alpha * dt

    fl.angle += fl.omega * dt
    if fl.angle <= min_a:
        fl.angle = min_a
        if fl.omega < 0.0:
            fl.omega = 0.0
    elif fl.angle >= max_a:
        fl.angle = max_a
        if fl.omega > 0.0:
            fl.omega = 0.0


def _collide_ball_flipper(
    x: float,
    y: float,
    vx: float,
    vy: float,
    wx: float,
    wy: float,
    wz: float,
    fl: FlipperState,
    e0: float,
    k: float,
    mu_rubber: float,
) -> tuple[float, float, float, float, float, float, float, bool]:
    """Resolve ball collision against a tapered capsule flipper arm."""
    tip_x = fl.pivot_x + fl.length * math.cos(fl.angle)
    tip_y = fl.pivot_y + fl.length * math.sin(fl.angle)
    cx, cy, t = _closest_point_on_segment(x, y, fl.pivot_x, fl.pivot_y, tip_x, tip_y)
    fl_rad = fl.base_radius + t * (fl.tip_radius - fl.base_radius)
    min_dist = BALL_RADIUS_M + fl_rad
    dx = x - cx
    dy = y - cy
    dist2 = dx * dx + dy * dy
    if dist2 >= min_dist * min_dist:
        return x, y, vx, vy, wx, wy, wz, False

    dist = math.sqrt(dist2)
    if dist < 1e-12:
        nx, ny = 0.0, 1.0
    else:
        nx, ny = dx / dist, dy / dist

    # Positional separation
    penetration = min_dist - dist
    x += penetration * nx
    y += penetration * ny

    # Surface velocity at contact point (cx, cy) due to flipper rotation
    rx = cx - fl.pivot_x
    ry = cy - fl.pivot_y
    v_surf_x = -fl.omega * ry
    v_surf_y = fl.omega * rx

    rel_vx = vx - v_surf_x
    rel_vy = vy - v_surf_y
    vn = rel_vx * nx + rel_vy * ny
    if vn >= 0.0:
        return x, y, vx, vy, wx, wy, wz, False

    e = _rubber_restitution(-vn, e0, k)
    jn = -(1.0 + e) * vn
    tx, ty = -ny, nx
    vt_contact = (rel_vx * tx + rel_vy * ty) - BALL_RADIUS_M * wz
    jt = -vt_contact / 3.5
    max_jt = mu_rubber * jn
    if jt > max_jt:
        jt = max_jt
    elif jt < -max_jt:
        jt = -max_jt

    vx += jn * nx + jt * tx
    vy += jn * ny + jt * ty
    wz -= 2.5 * jt / BALL_RADIUS_M
    return x, y, vx, vy, wx, wy, wz, True


def _parse_table_spec(
    table_spec: Mapping[str, Any] | None,
) -> tuple[float, float, list[tuple[float, float, float]]]:
    width = PLAYFIELD_WIDTH_M
    length = PLAYFIELD_LENGTH_M
    posts: list[tuple[float, float, float]] = []
    if table_spec:
        dims = table_spec.get("dimensions", {})
        width = float(dims.get("width", width))
        length = float(dims.get("length", length))
        for col in table_spec.get("colliders", []):
            shape = col.get("shape", {})
            if isinstance(shape, dict) and "Cylinder" in shape:
                cyl = shape["Cylinder"]
                center = cyl.get("center", [0.0, 0.0, 0.0])
                posts.append(
                    (
                        float(center[0]),
                        float(center[1]),
                        float(cyl.get("radius", 0.016)),
                    )
                )
    return width, length, posts


def simulate_single_shot(
    shot: Mapping[str, Any],
    params: Mapping[str, float],
    table_spec: Mapping[str, Any] | None = None,
    dt: float = 0.0005,
    _parsed_table: tuple[float, float, list[tuple[float, float, float]]] | None = None,
    as_arrays: bool = False,
) -> dict[str, Any]:
    """Simulate a single shot using the built-in rigid-body physics surrogate."""
    p = dict(DEFAULT_PARAMS)
    if params:
        for k_p, v_p in params.items():
            p[k_p] = float(v_p)

    if _parsed_table is not None:
        width, length, posts_list = _parsed_table
    else:
        width, length, posts_list = _parse_table_spec(table_spec)

    slope_rad = math.radians(p["slope_deg"])
    g_y = -GRAVITY * math.sin(slope_rad)
    g_n = GRAVITY * math.cos(slope_rad)

    mu = max(0.0, p["playfield_mu"])
    c_rr = max(0.0, p["rolling_resistance"])
    e0 = p["rubber_e0"]
    k = max(0.0, p["rubber_k"])
    flipper_scale = p["flipper_force_scale"]
    mu_wall = max(0.05, 1.5 * mu)

    pos0 = shot.get("initial_pos", [width * 0.5, length * 0.7, BALL_RADIUS_M])
    vel0 = shot.get("initial_vel", [0.0, 0.0, 0.0])
    omega0 = shot.get("initial_omega", [0.0, 0.0, 0.0])
    duration_s = float(shot.get("duration_s", 0.8))
    sample_hz = float(shot.get("sample_hz", 240.0))

    x = float(pos0[0])
    y = float(pos0[1])
    z = float(pos0[2]) if len(pos0) > 2 else BALL_RADIUS_M
    vx = float(vel0[0])
    vy = float(vel0[1])
    vz = float(vel0[2]) if len(vel0) > 2 else 0.0
    wx = float(omega0[0])
    wy = float(omega0[1])
    wz = float(omega0[2]) if len(omega0) > 2 else 0.0

    if "posts" in shot:
        posts_list = [
            (float(pt[0]), float(pt[1]), float(pt[2]))
            for pt in shot["posts"]
        ]

    r = BALL_RADIUS_M
    inv_r = 1.0 / r
    k25_r = 2.5 * inv_r
    inv_35 = 1.0 / 3.5

    posts = [(px, py, r + pr, (r + pr) * (r + pr)) for px, py, pr in posts_list]
    has_posts = bool(posts)
    has_bottom_wall = bool(shot.get("bottom_wall", False))

    use_flippers = bool(shot.get("inputs")) or bool(shot.get("enable_flippers", False))
    if use_flippers:
        left_fl, right_fl = _default_flippers(width)
        l_px = left_fl.pivot_x
        l_py = left_fl.pivot_y
        l_len = left_fl.length
        l_br = left_fl.base_radius
        l_tr = left_fl.tip_radius
        l_rest = left_fl.rest_angle
        l_act = left_fl.active_angle
        l_ang = left_fl.angle
        l_omg = left_fl.omega
        l_prs = False
        l_dr = l_tr - l_br

        r_px = right_fl.pivot_x
        r_py = right_fl.pivot_y
        r_len = right_fl.length
        r_br = right_fl.base_radius
        r_tr = right_fl.tip_radius
        r_rest = right_fl.rest_angle
        r_act = right_fl.active_angle
        r_ang = right_fl.angle
        r_omg = right_fl.omega
        r_prs = False
        r_dr = r_tr - r_br

        fl_eff_scale = max(0.2, flipper_scale)
        fl_alpha_on = 2200.0 * fl_eff_scale
        fl_max_w = 85.0 * math.sqrt(fl_eff_scale)
        flipper_y_max = max(l_py, r_py) + max(l_len, r_len) + max(l_br, l_tr, r_br, r_tr) + r + 0.005
    else:
        l_px = l_py = l_len = l_br = l_rest = l_act = l_ang = l_omg = l_dr = 0.0
        r_px = r_py = r_len = r_br = r_rest = r_act = r_ang = r_omg = r_dr = 0.0
        l_prs = r_prs = False
        fl_alpha_on = fl_max_w = flipper_y_max = 0.0

    input_events = _parse_inputs(shot.get("inputs"))
    n_ev = len(input_events)
    ev_idx = 0

    aero_k = 0.5 * AIR_RHO * BALL_CD * BALL_AREA / BALL_MASS_KG
    spin_z_damp = 1.2  # 1/s vertical spin damping
    a_fric = mu * g_n
    rr_dec = c_rr * g_n

    dt_1 = dt
    dt_5 = dt * 0.2
    exp_spin_1 = math.exp(-spin_z_damp * dt_1)
    exp_spin_5 = math.exp(-spin_z_damp * dt_5)
    slip_th_1 = max(1e-6, 3.5 * a_fric * dt_1)
    slip_th_5 = max(1e-6, 3.5 * a_fric * dt_5)
    slip_th_1_sq = slip_th_1 * slip_th_1
    slip_th_5_sq = slip_th_5 * slip_th_5

    w_minus_r = width - r
    l_minus_r = length - r
    half_w = 0.5 * width
    mid_y = 0.5 * length

    sample_period = 1.0 / sample_hz
    total_steps = max(1, int(math.ceil(duration_s / dt)))

    if as_arrays:
        t_list: list[float] = [0.0]
        x_list: list[float] = [x]
        y_list: list[float] = [y]
        vx_list: list[float] = [vx]
        vy_list: list[float] = [vy]
        samples: list[dict[str, Any]] = []
    else:
        t_list = x_list = y_list = vx_list = vy_list = []
        samples = [{"t": 0.0, "pos": [x, y, z], "vel": [vx, vy, vz]}]
    next_sample_idx = 1
    t_target = sample_period
    dur_lim = duration_s + 1e-9

    switches: list[dict[str, Any]] = []
    prev_y = y
    prev_x = x
    t = 0.0

    for step in range(1, total_steps + 1):
        t_next = step * dt
        while ev_idx < n_ev and input_events[ev_idx][0] <= t + 0.5 * dt:
            _, side, pressed = input_events[ev_idx]
            if side == "left":
                l_prs = pressed
            elif side == "right":
                r_prs = pressed
            ev_idx += 1

        if use_flippers:
            left_moving = (
                abs(l_omg) > 1e-6
                or (l_prs and l_ang < l_act - 1e-6)
                or (not l_prs and l_ang > l_rest + 1e-6)
            )
            right_moving = (
                abs(r_omg) > 1e-6
                or (r_prs and r_ang > r_act + 1e-6)
                or (not r_prs and r_ang < r_rest - 1e-6)
            )
            if left_moving or right_moving:
                n_sub = 5
                sub_dt = dt_5
                exp_spin = exp_spin_5
                slip_th_sq = slip_th_5_sq
            else:
                n_sub = 1
                sub_dt = dt_1
                exp_spin = exp_spin_1
                slip_th_sq = slip_th_1_sq
        else:
            left_moving = right_moving = False
            n_sub = 1
            sub_dt = dt_1
            exp_spin = exp_spin_1
            slip_th_sq = slip_th_1_sq

        for _ in range(n_sub):
            if left_moving or right_moving:
                if l_prs:
                    l_omg += fl_alpha_on * sub_dt
                    if l_omg > fl_max_w:
                        l_omg = fl_max_w
                else:
                    l_omg += (-900.0 - 12.0 * l_omg) * sub_dt
                l_ang += l_omg * sub_dt
                if l_ang <= l_rest:
                    l_ang = l_rest
                    if l_omg < 0.0:
                        l_omg = 0.0
                elif l_ang >= l_act:
                    l_ang = l_act
                    if l_omg > 0.0:
                        l_omg = 0.0

                if r_prs:
                    r_omg += -fl_alpha_on * sub_dt
                    if r_omg < -fl_max_w:
                        r_omg = -fl_max_w
                else:
                    r_omg += (900.0 - 12.0 * r_omg) * sub_dt
                r_ang += r_omg * sub_dt
                if r_ang <= r_act:
                    r_ang = r_act
                    if r_omg < 0.0:
                        r_omg = 0.0
                elif r_ang >= r_rest:
                    r_ang = r_rest
                    if r_omg > 0.0:
                        r_omg = 0.0

            # Playfield contact: sliding friction vs pure rolling (PH-9)
            v_slip_x = vx - wy * r
            v_slip_y = vy + wx * r
            slip_sq = v_slip_x * v_slip_x + v_slip_y * v_slip_y

            speed_sq = vx * vx + vy * vy
            if speed_sq > 1e-18:
                speed = math.sqrt(speed_sq)
                drag = aero_k * speed
                ax_ext = -drag * vx
                ay_ext = g_y - drag * vy
            else:
                speed = 0.0
                ax_ext = 0.0
                ay_ext = g_y

            if slip_sq > slip_th_sq:
                inv_slip = 1.0 / math.sqrt(slip_sq)
                ax_fric = -a_fric * (v_slip_x * inv_slip)
                ay_fric = -a_fric * (v_slip_y * inv_slip)
                vx += (ax_ext + ax_fric) * sub_dt
                vy += (ay_ext + ay_fric) * sub_dt
                wx += (-k25_r * ay_fric) * sub_dt
                wy += (k25_r * ax_fric) * sub_dt
            else:
                if speed > 1e-6:
                    inv_sp = 1.0 / speed
                    vx_cand = vx + (5.0 / 7.0) * (ax_ext - rr_dec * (vx * inv_sp)) * sub_dt
                    vy_cand = vy + (5.0 / 7.0) * (ay_ext - rr_dec * (vy * inv_sp)) * sub_dt
                    if speed <= rr_dec * sub_dt and abs(g_y) < rr_dec:
                        vx_cand = 0.0
                        vy_cand = 0.0
                else:
                    vx_cand = vx + (5.0 / 7.0) * ax_ext * sub_dt
                    vy_cand = vy + (5.0 / 7.0) * ay_ext * sub_dt
                vx = vx_cand
                vy = vy_cand
                wx = -vy * inv_r
                wy = vx * inv_r

            wz *= exp_spin

            x_prev, y_prev = x, y
            x += vx * sub_dt
            y += vy * sub_dt

            # Continuous time-of-impact correction for perimeter rubber walls
            if x < r and x < x_prev:
                frac = (x_prev - r) / (x_prev - x)
                if frac < 0.0:
                    frac = 0.0
                elif frac > 1.0:
                    frac = 1.0
                y_hit = y_prev + frac * (y - y_prev)
                if vx < 0.0:
                    e = e0 / (1.0 + k * (-vx))
                    if e < 0.05:
                        e = 0.05
                    elif e > 0.99:
                        e = 0.99
                    jn = -(1.0 + e) * vx
                    vt = vy - r * wz
                    jt = -vt * inv_35
                    mjt = mu_wall * jn
                    if jt > mjt:
                        jt = mjt
                    elif jt < -mjt:
                        jt = -mjt
                    vx += jn
                    vy += jt
                    wz -= k25_r * jt
                rem = (1.0 - frac) * sub_dt
                x = r + vx * rem
                y = y_hit + vy * rem
            elif x > w_minus_r and x > x_prev:
                frac = (w_minus_r - x_prev) / (x - x_prev)
                if frac < 0.0:
                    frac = 0.0
                elif frac > 1.0:
                    frac = 1.0
                y_hit = y_prev + frac * (y - y_prev)
                if vx > 0.0:
                    e = e0 / (1.0 + k * vx)
                    if e < 0.05:
                        e = 0.05
                    elif e > 0.99:
                        e = 0.99
                    jn = (1.0 + e) * vx
                    vt = -vy - r * wz
                    jt = -vt * inv_35
                    mjt = mu_wall * jn
                    if jt > mjt:
                        jt = mjt
                    elif jt < -mjt:
                        jt = -mjt
                    vx -= jn
                    vy -= jt
                    wz -= k25_r * jt
                rem = (1.0 - frac) * sub_dt
                x = w_minus_r + vx * rem
                y = y_hit + vy * rem

            if y > l_minus_r and y > y_prev:
                frac = (l_minus_r - y_prev) / (y - y_prev)
                if frac < 0.0:
                    frac = 0.0
                elif frac > 1.0:
                    frac = 1.0
                x_hit = x_prev + frac * (x - x_prev)
                if vy > 0.0:
                    e = e0 / (1.0 + k * vy)
                    if e < 0.05:
                        e = 0.05
                    elif e > 0.99:
                        e = 0.99
                    jn = (1.0 + e) * vy
                    vt = vx - r * wz
                    jt = -vt * inv_35
                    mjt = mu_wall * jn
                    if jt > mjt:
                        jt = mjt
                    elif jt < -mjt:
                        jt = -mjt
                    vx += jt
                    vy -= jn
                    wz -= k25_r * jt
                rem = (1.0 - frac) * sub_dt
                x = x_hit + vx * rem
                y = l_minus_r + vy * rem
            elif has_bottom_wall and y < r and y < y_prev:
                frac = (y_prev - r) / (y_prev - y)
                if frac < 0.0:
                    frac = 0.0
                elif frac > 1.0:
                    frac = 1.0
                x_hit = x_prev + frac * (x - x_prev)
                if vy < 0.0:
                    e = e0 / (1.0 + k * (-vy))
                    if e < 0.05:
                        e = 0.05
                    elif e > 0.99:
                        e = 0.99
                    jn = -(1.0 + e) * vy
                    vt = -vx - r * wz
                    jt = -vt * inv_35
                    mjt = mu_wall * jn
                    if jt > mjt:
                        jt = mjt
                    elif jt < -mjt:
                        jt = -mjt
                    vx -= jt
                    vy += jn
                    wz -= k25_r * jt
                rem = (1.0 - frac) * sub_dt
                x = x_hit + vx * rem
                y = r + vy * rem

            # Collide with cylindrical rubber posts
            if has_posts:
                for px, py, min_d, min_d2 in posts:
                    dx = x - px
                    dy = y - py
                    d2 = dx * dx + dy * dy
                    if d2 < min_d2:
                        d = math.sqrt(d2)
                        if d < 1e-12:
                            nx, ny = 0.0, 1.0
                        else:
                            inv_d = 1.0 / d
                            nx, ny = dx * inv_d, dy * inv_d
                        x = px + min_d * nx
                        y = py + min_d * ny
                        vn = vx * nx + vy * ny
                        if vn < 0.0:
                            e = e0 / (1.0 + k * (-vn))
                            if e < 0.05:
                                e = 0.05
                            elif e > 0.99:
                                e = 0.99
                            jn = -(1.0 + e) * vn
                            tx, ty = -ny, nx
                            vt = (vx * tx + vy * ty) - r * wz
                            jt = -vt * inv_35
                            mjt = mu_wall * jn
                            if jt > mjt:
                                jt = mjt
                            elif jt < -mjt:
                                jt = -mjt
                            vx += jn * nx + jt * tx
                            vy += jn * ny + jt * ty
                            wz -= k25_r * jt

            # Collide with flippers if ball is in lower flipper region
            if use_flippers and y <= flipper_y_max:
                # Left flipper
                tip_x = l_px + l_len * math.cos(l_ang)
                tip_y = l_py + l_len * math.sin(l_ang)
                abx = tip_x - l_px
                aby = tip_y - l_py
                ab2 = abx * abx + aby * aby
                ft = ((x - l_px) * abx + (y - l_py) * aby) / ab2 if ab2 > 1e-18 else 0.0
                if ft < 0.0:
                    ft = 0.0
                elif ft > 1.0:
                    ft = 1.0
                cx = l_px + ft * abx
                cy = l_py + ft * aby
                min_dist = r + l_br + ft * l_dr
                dx = x - cx
                dy = y - cy
                dist2 = dx * dx + dy * dy
                if dist2 < min_dist * min_dist:
                    dist = math.sqrt(dist2)
                    if dist < 1e-12:
                        nx, ny = 0.0, 1.0
                    else:
                        inv_d = 1.0 / dist
                        nx, ny = dx * inv_d, dy * inv_d
                    pen = min_dist - dist
                    x += pen * nx
                    y += pen * ny
                    rel_vx = vx - (-l_omg * (cy - l_py))
                    rel_vy = vy - (l_omg * (cx - l_px))
                    vn = rel_vx * nx + rel_vy * ny
                    if vn < 0.0:
                        e = e0 / (1.0 + k * (-vn))
                        if e < 0.05:
                            e = 0.05
                        elif e > 0.99:
                            e = 0.99
                        jn = -(1.0 + e) * vn
                        tx, ty = -ny, nx
                        vt = (rel_vx * tx + rel_vy * ty) - r * wz
                        jt = -vt * inv_35
                        mjt = mu_wall * jn
                        if jt > mjt:
                            jt = mjt
                        elif jt < -mjt:
                            jt = -mjt
                        vx += jn * nx + jt * tx
                        vy += jn * ny + jt * ty
                        wz -= k25_r * jt

                # Right flipper
                tip_x = r_px + r_len * math.cos(r_ang)
                tip_y = r_py + r_len * math.sin(r_ang)
                abx = tip_x - r_px
                aby = tip_y - r_py
                ab2 = abx * abx + aby * aby
                ft = ((x - r_px) * abx + (y - r_py) * aby) / ab2 if ab2 > 1e-18 else 0.0
                if ft < 0.0:
                    ft = 0.0
                elif ft > 1.0:
                    ft = 1.0
                cx = r_px + ft * abx
                cy = r_py + ft * aby
                min_dist = r + r_br + ft * r_dr
                dx = x - cx
                dy = y - cy
                dist2 = dx * dx + dy * dy
                if dist2 < min_dist * min_dist:
                    dist = math.sqrt(dist2)
                    if dist < 1e-12:
                        nx, ny = 0.0, 1.0
                    else:
                        inv_d = 1.0 / dist
                        nx, ny = dx * inv_d, dy * inv_d
                    pen = min_dist - dist
                    x += pen * nx
                    y += pen * ny
                    rel_vx = vx - (-r_omg * (cy - r_py))
                    rel_vy = vy - (r_omg * (cx - r_px))
                    vn = rel_vx * nx + rel_vy * ny
                    if vn < 0.0:
                        e = e0 / (1.0 + k * (-vn))
                        if e < 0.05:
                            e = 0.05
                        elif e > 0.99:
                            e = 0.99
                        jn = -(1.0 + e) * vn
                        tx, ty = -ny, nx
                        vt = (rel_vx * tx + rel_vy * ty) - r * wz
                        jt = -vt * inv_35
                        mjt = mu_wall * jn
                        if jt > mjt:
                            jt = mjt
                        elif jt < -mjt:
                            jt = -mjt
                        vx += jn * nx + jt * tx
                        vy += jn * ny + jt * ty
                        wz -= k25_r * jt

        # Virtual switch triggers for trajectory timing checks
        if prev_y < mid_y <= y:
            sw_id = "sw_left_mid" if x < half_w else "sw_right_mid"
            switches.append({"t_us": int(round(t_next * 1e6)), "switch_id": sw_id})
        if prev_x < half_w <= x or prev_x > half_w >= x:
            switches.append({"t_us": int(round(t_next * 1e6)), "switch_id": "sw_centerline"})
        prev_x, prev_y = x, y

        t = t_next

        # Emit samples at target sample_hz
        while t_target <= dur_lim and t + 1e-12 >= t_target:
            if as_arrays:
                t_list.append(t_target)
                x_list.append(x)
                y_list.append(y)
                vx_list.append(vx)
                vy_list.append(vy)
            else:
                samples.append(
                    {
                        "t": round(t_target, 9),
                        "pos": [x, y, z],
                        "vel": [vx, vy, vz],
                    }
                )
            next_sample_idx += 1
            t_target = next_sample_idx * sample_period

    if as_arrays:
        import numpy as np

        return {
            "id": str(shot.get("id", "shot")),
            "_t": np.asarray(t_list, dtype=np.float64),
            "_xy": np.column_stack(
                (np.asarray(x_list, dtype=np.float64), np.asarray(y_list, dtype=np.float64))
            ),
            "_vxy": np.column_stack(
                (np.asarray(vx_list, dtype=np.float64), np.asarray(vy_list, dtype=np.float64))
            ),
            "switches": switches,
        }

    return {
        "id": str(shot.get("id", "shot")),
        "samples": samples,
        "switches": switches,
    }


def simulate_shots(
    shots_payload: Mapping[str, Any],
    params: Mapping[str, float],
    table_spec: Mapping[str, Any] | None = None,
    dt: float = 0.0005,
    _parsed_table: tuple[float, float, list[tuple[float, float, float]]] | None = None,
    as_arrays: bool = False,
) -> dict[str, Any]:
    """Evaluate a full `shots.json` payload and return an `out.json` dict."""
    parsed_tbl = _parsed_table if _parsed_table is not None else _parse_table_spec(table_spec)
    shots = shots_payload.get("shots", [])
    results = [
        simulate_single_shot(
            shot, params, table_spec=None, dt=dt, _parsed_table=parsed_tbl, as_arrays=as_arrays
        )
        for shot in shots
    ]
    return {"shots": results}


class SurrogateEvaluator:
    """Built-in Python physics evaluator implementing the frozen eval-trajectory contract."""

    def __init__(self, table_path: str | Path | None = None, dt: float = 0.0005) -> None:
        self.table_spec: dict[str, Any] | None = None
        self.dt = dt
        if table_path is not None:
            import os

            if os.path.exists(table_path):
                with open(table_path, encoding="utf-8") as f:
                    self.table_spec = json.load(f)
        self._parsed_table = _parse_table_spec(self.table_spec)

    def evaluate_fast(
        self, params: Mapping[str, float], shots_payload: Mapping[str, Any]
    ) -> dict[str, Any]:
        return simulate_shots(
            shots_payload=shots_payload,
            params=params,
            table_spec=self.table_spec,
            dt=self.dt,
            _parsed_table=self._parsed_table,
            as_arrays=True,
        )

    def __call__(
        self, params: Mapping[str, float], shots_payload: Mapping[str, Any]
    ) -> dict[str, Any]:
        return simulate_shots(
            shots_payload=shots_payload,
            params=params,
            table_spec=self.table_spec,
            dt=self.dt,
            _parsed_table=self._parsed_table,
        )
