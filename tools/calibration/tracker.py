"""OpenCV homography calibration, 240fps chrome ball tracking, and synthetic video generator."""

from __future__ import annotations

import math
from pathlib import Path
from typing import Any, Mapping, NamedTuple, Sequence

import cv2
import numpy as np

from .surrogate import (
    BALL_DIAMETER_M,
    BALL_MASS_KG,
    BALL_RADIUS_M,
    DEFAULT_SLOPE_DEG,
    PLAYFIELD_LENGTH_M,
    PLAYFIELD_WIDTH_M,
    simulate_single_shot,
)

DEFAULT_FPS: float = 240.0


class BallSample(NamedTuple):
    """Single timestamped 2D playfield ball state sample."""

    t: float
    x: float
    y: float
    vx: float
    vy: float


def compute_homography(
    src_corners_px: Sequence[Sequence[float]] | np.ndarray,
    dst_width_m: float = PLAYFIELD_WIDTH_M,
    dst_length_m: float = PLAYFIELD_LENGTH_M,
    dst_corners_m: Sequence[Sequence[float]] | np.ndarray | None = None,
) -> np.ndarray:
    """Compute a 3x3 float64 homography mapping video pixels (u, v) to playfield (x, y) meters.

    Default corner order for `src_corners_px` matches canonical playfield corners
    starting at origin (0, 0) counter-clockwise:
        [bottom_left (0, 0), bottom_right (W, 0), top_right (W, L), top_left (0, L)]
    """
    src = np.asarray(src_corners_px, dtype=np.float64)
    if src.ndim != 2 or src.shape[0] < 4 or src.shape[1] != 2:
        raise ValueError(
            f"src_corners_px must have shape (N >= 4, 2), got {src.shape}"
        )

    if dst_corners_m is None:
        if src.shape[0] != 4:
            raise ValueError(
                "dst_corners_m must be provided when more than 4 source points are given"
            )
        dst = np.array(
            [
                [0.0, 0.0],
                [dst_width_m, 0.0],
                [dst_width_m, dst_length_m],
                [0.0, dst_length_m],
            ],
            dtype=np.float64,
        )
    else:
        dst = np.asarray(dst_corners_m, dtype=np.float64)
        if dst.shape != src.shape:
            raise ValueError(
                f"dst_corners_m shape {dst.shape} must match src_corners_px shape {src.shape}"
            )

    if src.shape[0] == 4:
        # getPerspectiveTransform gives exact analytical 4-point projective mapping;
        # refine with float64 findHomography(method=0) for full double precision.
        H, _ = cv2.findHomography(src, dst, method=0)
        if H is None:
            H = cv2.getPerspectiveTransform(
                src.astype(np.float32), dst.astype(np.float32)
            ).astype(np.float64)
    else:
        H, _ = cv2.findHomography(src, dst, method=cv2.RANSAC, ransacReprojThreshold=0.005)
        if H is None:
            H, _ = cv2.findHomography(src, dst, method=0)

    if H is None:
        raise RuntimeError("OpenCV failed to compute homography from provided corners")

    H = H.astype(np.float64)
    if abs(H[2, 2]) > 1e-12:
        H = H / H[2, 2]
    return H


def pixel_to_playfield(
    points_px: Sequence[Sequence[float]] | np.ndarray,
    homography: np.ndarray,
) -> np.ndarray:
    """Project (N, 2) pixel coordinates (u, v) to (N, 2) playfield meters (x, y)."""
    pts = np.asarray(points_px, dtype=np.float64)
    single = pts.ndim == 1
    if single:
        pts = pts[None, :]
    hom = np.concatenate([pts, np.ones((pts.shape[0], 1), dtype=np.float64)], axis=1)
    proj = hom @ homography.T
    out = proj[:, :2] / proj[:, 2:3]
    return out[0] if single else out


def playfield_to_pixel(
    points_m: Sequence[Sequence[float]] | np.ndarray,
    homography: np.ndarray,
) -> np.ndarray:
    """Project (N, 2) playfield coordinates (x, y) to (N, 2) pixel coordinates (u, v)."""
    H_inv = np.linalg.inv(homography)
    return pixel_to_playfield(points_m, H_inv)


def _subpixel_peak_centroid(score_map: np.ndarray, half_win: int = 10) -> tuple[float, float]:
    """Locate maximum response in score_map and compute subpixel weighted centroid."""
    h, w = score_map.shape
    idx_flat = int(np.argmax(score_map))
    vy, ux = divmod(idx_flat, w)
    peak = float(score_map[vy, ux])
    if peak <= 35.0:
        raise RuntimeError(f"Calibration fiducial peak too weak ({peak:.1f})")

    y0 = max(0, vy - half_win)
    y1 = min(h, vy + half_win + 1)
    x0 = max(0, ux - half_win)
    x1 = min(w, ux + half_win + 1)
    patch = score_map[y0:y1, x0:x1]
    thresh = 0.45 * peak
    weights = np.maximum(0.0, patch - thresh)
    total_w = float(weights.sum())
    if total_w <= 1e-9:
        return float(ux), float(vy)

    yy = np.arange(y0, y1, dtype=np.float64)[:, None]
    xx = np.arange(x0, x1, dtype=np.float64)[None, :]
    u_sub = float((weights * xx).sum() / total_w)
    v_sub = float((weights * yy).sum() / total_w)
    return u_sub, v_sub


def detect_fiducial_corners(video_or_frame: str | Path | np.ndarray) -> np.ndarray:
    """Detect the 4 color-coded corner fiducials [BL, BR, TR, TL] to subpixel accuracy.

    Accepts either a BGR image array or a path to a video file (taking the temporal
    median across sampled frames so any moving ball disappears completely).
    """
    if isinstance(video_or_frame, np.ndarray):
        frame = video_or_frame
    else:
        cap = cv2.VideoCapture(str(video_or_frame))
        if not cap.isOpened():
            raise FileNotFoundError(f"Unable to open video: {video_or_frame}")
        total = int(cap.get(cv2.CAP_PROP_FRAME_COUNT))
        sample_indices = (
            np.linspace(0, max(0, total - 1), num=min(5, max(1, total)), dtype=int)
            if total > 0
            else [0]
        )
        frames: list[np.ndarray] = []
        for idx in sample_indices:
            cap.set(cv2.CAP_PROP_POS_FRAMES, int(idx))
            ok, f = cap.read()
            if ok and f is not None:
                frames.append(f)
        if not frames:
            cap.set(cv2.CAP_PROP_POS_FRAMES, 0)
            ok, f = cap.read()
            if ok and f is not None:
                frames.append(f)
        cap.release()
        if not frames:
            raise RuntimeError(f"Video contains no readable frames: {video_or_frame}")
        if len(frames) == 1:
            frame = frames[0]
        else:
            stack = np.stack(frames, axis=0)
            frame = np.partition(stack, stack.shape[0] // 2, axis=0)[stack.shape[0] // 2]

    b = frame[:, :, 0].astype(np.float32)
    g = frame[:, :, 1].astype(np.float32)
    r = frame[:, :, 2].astype(np.float32)

    # Corner 0: BL (0,0) = Red, 1: BR (W,0) = Green, 2: TR (W,L) = Blue, 3: TL (0,L) = Yellow
    score_bl = r - np.maximum(g, b)
    score_br = g - np.maximum(r, b)
    score_tr = b - np.maximum(g, r)
    score_tl = np.minimum(r, g) - b

    corners = np.array(
        [
            _subpixel_peak_centroid(score_bl),
            _subpixel_peak_centroid(score_br),
            _subpixel_peak_centroid(score_tr),
            _subpixel_peak_centroid(score_tl),
        ],
        dtype=np.float64,
    )
    return corners


def _build_playfield_mask(
    width_px: int,
    height_px: int,
    homography: np.ndarray,
    roi: Any = None,
    margin_m: float = 0.025,
) -> np.ndarray:
    poly_m = np.array(
        [
            [-margin_m, -margin_m],
            [PLAYFIELD_WIDTH_M + margin_m, -margin_m],
            [PLAYFIELD_WIDTH_M + margin_m, PLAYFIELD_LENGTH_M + margin_m],
            [-margin_m, PLAYFIELD_LENGTH_M + margin_m],
        ],
        dtype=np.float64,
    )
    poly_px = playfield_to_pixel(poly_m, homography)
    mask = np.zeros((height_px, width_px), dtype=np.uint8)
    cv2.fillPoly(mask, [np.round(poly_px).astype(np.int32)], 255)

    if roi is not None:
        roi_mask = np.zeros((height_px, width_px), dtype=np.uint8)
        if isinstance(roi, Mapping):
            rx = int(roi["x"])
            ry = int(roi["y"])
            rw = int(roi["w"])
            rh = int(roi["h"])
            cv2.rectangle(roi_mask, (rx, ry), (rx + rw, ry + rh), 255, -1)
        else:
            arr = np.asarray(roi)
            if arr.shape == (4,):
                rx, ry, rw, rh = [int(v) for v in arr]
                cv2.rectangle(roi_mask, (rx, ry), (rx + rw, ry + rh), 255, -1)
            else:
                cv2.fillPoly(roi_mask, [np.round(arr).astype(np.int32)], 255)
        mask = cv2.bitwise_and(mask, roi_mask)
    return mask


def _estimate_ball_radius_px(homography: np.ndarray) -> float:
    cx = 0.5 * PLAYFIELD_WIDTH_M
    cy = 0.5 * PLAYFIELD_LENGTH_M
    pts = playfield_to_pixel(
        [
            [cx, cy],
            [cx + BALL_RADIUS_M, cy],
            [cx, cy + BALL_RADIUS_M],
        ],
        homography,
    )
    rx = float(np.linalg.norm(pts[1] - pts[0]))
    ry = float(np.linalg.norm(pts[2] - pts[0]))
    return max(3.0, 0.5 * (rx + ry))


def _extract_subpixel_ball(
    gray: np.ndarray,
    bg_gray: np.ndarray,
    sat: np.ndarray,
    pf_mask: np.ndarray,
    r_px_nom: float,
    pred_px: np.ndarray | None,
) -> tuple[float, float] | None:
    """Detect bright chrome steel ball in a single frame and return subpixel (u, v)."""
    h, w = gray.shape
    expected_area = math.pi * r_px_nom * r_px_nom
    min_area = max(12.0, 0.22 * expected_area)
    max_area = max(min_area + 20.0, 3.2 * expected_area)

    diff = cv2.subtract(gray, bg_gray)
    sat_ok = sat < 95

    # Primary: moving bright low-saturation object over background
    fg_mask = ((diff > 26) & (gray > 95) & sat_ok & (pf_mask > 0)).astype(np.uint8) * 255

    def _best_component(mask_bin: np.ndarray, strict_bright: bool) -> tuple[int, int, int, int, float] | None:
        num_labels, labels, stats, centroids = cv2.connectedComponentsWithStats(mask_bin, connectivity=8)
        best_score = -1e18
        best_box: tuple[int, int, int, int, float] | None = None
        for lbl in range(1, num_labels):
            area = float(stats[lbl, cv2.CC_STAT_AREA])
            if area < min_area or area > max_area:
                continue
            bx = int(stats[lbl, cv2.CC_STAT_LEFT])
            by = int(stats[lbl, cv2.CC_STAT_TOP])
            bw = int(stats[lbl, cv2.CC_STAT_WIDTH])
            bh = int(stats[lbl, cv2.CC_STAT_HEIGHT])
            if bw <= 1 or bh <= 1:
                continue
            aspect = max(bw, bh) / min(bw, bh)
            if aspect > 1.85:
                continue
            fill = area / float(bw * bh)
            if fill < (0.50 if strict_bright else 0.40):
                continue

            comp_mask = labels[by : by + bh, bx : bx + bw] == lbl
            mean_gray = float(gray[by : by + bh, bx : bx + bw][comp_mask].mean())
            if mean_gray < (155.0 if strict_bright else 120.0):
                continue

            # Circularity proxy: compare area to expected pi*r^2 and fill ratio (~pi/4 = 0.785)
            area_err = abs(math.log(max(area, 1.0) / expected_area))
            fill_err = abs(fill - 0.785)
            score = 0.015 * mean_gray - 1.5 * area_err - 2.0 * fill_err
            if pred_px is not None:
                cu, cv = float(centroids[lbl, 0]), float(centroids[lbl, 1])
                dist = math.hypot(cu - float(pred_px[0]), cv - float(pred_px[1]))
                score -= 0.02 * dist
            if score > best_score:
                best_score = score
                best_box = (bx, by, bw, bh, area)
        return best_box

    cand = _best_component(fg_mask, strict_bright=False)
    if cand is None:
        # Fallback for stationary or very slowly moving balls
        bright_mask = ((gray > 165) & sat_ok & (pf_mask > 0)).astype(np.uint8) * 255
        kernel = np.ones((3, 3), dtype=np.uint8)
        bright_mask = cv2.morphologyEx(bright_mask, cv2.MORPH_OPEN, kernel)
        cand = _best_component(bright_mask, strict_bright=True)

    if cand is None:
        return None

    bx, by, bw, bh, _ = cand
    pad = max(3, int(round(0.35 * r_px_nom)))
    x0 = max(0, bx - pad)
    y0 = max(0, by - pad)
    x1 = min(w, bx + bw + pad)
    y1 = min(h, by + bh + pad)

    patch_gray = gray[y0:y1, x0:x1].astype(np.float64)
    patch_sat = sat[y0:y1, x0:x1]
    patch_bg = bg_gray[y0:y1, x0:x1].astype(np.float64)

    # Use clamped geometric silhouette weights to avoid specular-highlight bias
    bg_val = float(np.percentile(patch_gray, 12))
    peak_val = float(np.percentile(patch_gray, 92))
    span = peak_val - bg_val
    if span < 25.0:
        # Try against static background if patch was tight
        bg_val = float(np.percentile(patch_bg, 50))
        span = peak_val - bg_val
    if span < 15.0:
        return bx + 0.5 * bw, by + 0.5 * bh

    low = bg_val + 0.30 * span
    high = bg_val + 0.58 * span
    weights = np.clip((patch_gray - low) / max(1.0, high - low), 0.0, 1.0)
    weights[patch_sat > 110] = 0.0

    # Restrict weights to a neighborhood slightly larger than candidate bbox
    yy = np.arange(y0, y1, dtype=np.float64)[:, None]
    xx = np.arange(x0, x1, dtype=np.float64)[None, :]
    cx0 = bx + 0.5 * (bw - 1)
    cy0 = by + 0.5 * (bh - 1)
    rx_lim = max(r_px_nom * 1.45, 0.75 * bw + 2.0)
    ry_lim = max(r_px_nom * 1.45, 0.75 * bh + 2.0)
    in_ell = ((xx - cx0) / rx_lim) ** 2 + ((yy - cy0) / ry_lim) ** 2 <= 1.0
    weights *= in_ell

    total_w = float(weights.sum())
    if total_w <= 1e-6:
        return float(cx0), float(cy0)

    u_sub = float((weights * xx).sum() / total_w)
    v_sub = float((weights * yy).sum() / total_w)
    return u_sub, v_sub


def _kalman_rts_smooth_segment(
    times: np.ndarray,
    meas_xy: np.ndarray,
    valid_mask: np.ndarray,
) -> tuple[np.ndarray, np.ndarray]:
    """Run bounce-aware Kalman filter + segmented RTS backward smoother in (x, y) meters.

    Detects sudden velocity discontinuities (rubber/post/flipper bounces) via
    Normalized Innovation Squared (NIS) gating and cuts backward RTS smoothing across
    bounce steps so bounces remain razor-sharp while smooth arcs get sub-mm denoising.
    """
    n = len(times)
    if n == 0:
        return np.zeros((0, 2)), np.zeros((0, 2))
    if n == 1:
        return meas_xy.copy(), np.zeros((1, 2))

    # Find initial valid detections for velocity seed
    valid_idx = np.flatnonzero(valid_mask)
    if len(valid_idx) == 0:
        return np.zeros((n, 2)), np.zeros((n, 2))

    i0 = int(valid_idx[0])
    if len(valid_idx) >= 2:
        i1 = int(valid_idx[1])
        dt_init = max(1e-6, float(times[i1] - times[i0]))
        v0 = (meas_xy[i1] - meas_xy[i0]) / dt_init
    else:
        v0 = np.zeros(2, dtype=np.float64)

    sigma_meas = 0.00065  # ~0.65 mm pixel noise in playfield meters
    R = (sigma_meas ** 2) * np.eye(2, dtype=np.float64)
    H = np.array([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]], dtype=np.float64)
    I4 = np.eye(4, dtype=np.float64)
    sigma_accel = 4.0  # m/s^2 process noise covering gravity + friction

    x_filt = np.zeros((n, 4), dtype=np.float64)
    P_filt = np.zeros((n, 4, 4), dtype=np.float64)
    x_pred_arr = np.zeros((n, 4), dtype=np.float64)
    P_pred_arr = np.zeros((n, 4, 4), dtype=np.float64)
    F_arr = np.zeros((n, 4, 4), dtype=np.float64)
    bounce_cut = np.zeros(n, dtype=bool)

    state = np.array([meas_xy[i0, 0], meas_xy[i0, 1], v0[0], v0[1]], dtype=np.float64)
    P = np.diag([0.002 ** 2, 0.002 ** 2, 0.5 ** 2, 0.5 ** 2])

    x_filt[0] = state
    P_filt[0] = P

    k = 1
    while k < n:
        dt = max(1e-6, float(times[k] - times[k - 1]))
        F = np.array(
            [
                [1.0, 0.0, dt, 0.0],
                [0.0, 1.0, 0.0, dt],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            dtype=np.float64,
        )
        dt2 = dt * dt
        dt3 = dt2 * dt
        dt4 = dt3 * dt
        q_var = sigma_accel ** 2
        Q_1d = q_var * np.array([[0.25 * dt4, 0.5 * dt3], [0.5 * dt3, dt2]], dtype=np.float64)
        Q = np.zeros((4, 4), dtype=np.float64)
        Q[0:2, 0:2] = np.diag([Q_1d[0, 0], Q_1d[0, 0]])
        Q[0:2, 2:4] = np.diag([Q_1d[0, 1], Q_1d[0, 1]])
        Q[2:4, 0:2] = np.diag([Q_1d[1, 0], Q_1d[1, 0]])
        Q[2:4, 2:4] = np.diag([Q_1d[1, 1], Q_1d[1, 1]])

        x_pred = F @ state
        P_pred = F @ P @ F.T + Q

        F_arr[k] = F
        x_pred_arr[k] = x_pred
        P_pred_arr[k] = P_pred

        if valid_mask[k]:
            z = meas_xy[k]
            innov = z - H @ x_pred
            S = H @ P_pred @ H.T + R
            nis = float(innov.T @ np.linalg.solve(S, innov))
            if nis > 12.0:
                # Bounce / sharp direction change detected: cut RTS pass and re-seed cleanly at z_k
                bounce_cut[k] = True
                # Look ahead to next valid sample for clean post-bounce velocity seed
                v_seed = state[2:4].copy()
                for k_next in range(k + 1, min(n, k + 4)):
                    if valid_mask[k_next]:
                        dt_ahead = max(1e-6, float(times[k_next] - times[k]))
                        v_seed = (meas_xy[k_next] - z) / dt_ahead
                        break
                state = np.array([z[0], z[1], v_seed[0], v_seed[1]], dtype=np.float64)
                P = np.diag([sigma_meas ** 2, sigma_meas ** 2, 1.5 ** 2, 1.5 ** 2])
                x_filt[k] = state
                P_filt[k] = P
                k += 1
                continue

            K = P_pred @ H.T @ np.linalg.inv(S)
            state = x_pred + K @ innov
            IKH = I4 - K @ H
            P = IKH @ P_pred @ IKH.T + K @ R @ K.T
        else:
            state = x_pred
            P = P_pred

        x_filt[k] = state
        P_filt[k] = P
        k += 1

    # Segmented RTS backward pass (never smooths velocity across bounce_cut[k+1])
    x_smooth = x_filt.copy()
    P_smooth = P_filt.copy()
    for k in range(n - 2, -1, -1):
        if bounce_cut[k + 1]:
            continue
        P_next_pred = P_pred_arr[k + 1]
        F_next = F_arr[k + 1]
        G = P_filt[k] @ F_next.T @ np.linalg.pinv(P_next_pred)
        x_smooth[k] = x_filt[k] + G @ (x_smooth[k + 1] - x_pred_arr[k + 1])
        P_smooth[k] = P_filt[k] + G @ (P_smooth[k + 1] - P_next_pred) @ G.T

    return x_smooth[:, :2], x_smooth[:, 2:4]


def track_ball_video(
    video_path: str | Path,
    homography: np.ndarray,
    fps: float = DEFAULT_FPS,
    roi: Any = None,
) -> list[BallSample]:
    """Track bright chrome steel ball frame-by-frame in a 240fps video.

    Returns timestamped playfield trajectory samples `(t, x, y, vx, vy)` in SI units.
    """
    H = np.asarray(homography, dtype=np.float64)
    if H.shape != (3, 3):
        raise ValueError(f"homography must have shape (3, 3), got {H.shape}")

    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        raise FileNotFoundError(f"Unable to open video: {video_path}")

    video_fps = float(cap.get(cv2.CAP_PROP_FPS))
    eff_fps = float(fps) if fps and fps > 0 else (video_fps if video_fps > 0 else DEFAULT_FPS)
    dt_frame = 1.0 / eff_fps

    frames: list[np.ndarray] = []
    while True:
        ok, frame = cap.read()
        if not ok or frame is None:
            break
        frames.append(frame)
    cap.release()

    if not frames:
        return []

    height_px, width_px = frames[0].shape[:2]
    pf_mask = _build_playfield_mask(width_px, height_px, H, roi=roi)
    r_px_nom = _estimate_ball_radius_px(H)

    # Temporal median background (sampled evenly up to 9 frames, pure uint8)
    bg_indices = np.linspace(0, len(frames) - 1, num=min(9, len(frames)), dtype=int)
    bg_stack = np.stack([cv2.cvtColor(frames[int(i)], cv2.COLOR_BGR2GRAY) for i in bg_indices], axis=0)
    bg_gray = np.partition(bg_stack, bg_stack.shape[0] // 2, axis=0)[bg_stack.shape[0] // 2]

    raw_px: list[tuple[float, float] | None] = []
    raw_m: list[np.ndarray | None] = []
    prev_px: np.ndarray | None = None
    half_win = max(96, int(round(8.0 * r_px_nom)))
    edge_margin = max(8, int(round(1.5 * r_px_nom)))

    for frame in frames:
        det: tuple[float, float] | None = None
        if prev_px is not None:
            pu, pv = int(round(prev_px[0])), int(round(prev_px[1]))
            rx0 = max(0, pu - half_win)
            rx1 = min(width_px, pu + half_win + 1)
            ry0 = max(0, pv - half_win)
            ry1 = min(height_px, pv + half_win + 1)
            if (rx1 - rx0) > 2 * edge_margin and (ry1 - ry0) > 2 * edge_margin:
                sub_frame = frame[ry0:ry1, rx0:rx1]
                sub_gray = cv2.cvtColor(sub_frame, cv2.COLOR_BGR2GRAY)
                sub_sat = cv2.cvtColor(sub_frame, cv2.COLOR_BGR2HSV)[:, :, 1]
                sub_det = _extract_subpixel_ball(
                    gray=sub_gray,
                    bg_gray=bg_gray[ry0:ry1, rx0:rx1],
                    sat=sub_sat,
                    pf_mask=pf_mask[ry0:ry1, rx0:rx1],
                    r_px_nom=r_px_nom,
                    pred_px=np.array([prev_px[0] - rx0, prev_px[1] - ry0], dtype=np.float64),
                )
                if sub_det is not None:
                    lu, lv = sub_det
                    if (
                        (rx0 == 0 or lu >= edge_margin)
                        and (rx1 == width_px or lu <= (rx1 - rx0) - edge_margin)
                        and (ry0 == 0 or lv >= edge_margin)
                        and (ry1 == height_px or lv <= (ry1 - ry0) - edge_margin)
                    ):
                        det = (lu + rx0, lv + ry0)

        if det is None:
            gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
            sat = cv2.cvtColor(frame, cv2.COLOR_BGR2HSV)[:, :, 1]
            det = _extract_subpixel_ball(
                gray=gray,
                bg_gray=bg_gray,
                sat=sat,
                pf_mask=pf_mask,
                r_px_nom=r_px_nom,
                pred_px=prev_px,
            )

        raw_px.append(det)
        if det is not None:
            det_arr = np.array(det, dtype=np.float64)
            pos_m = pixel_to_playfield(det_arr, H)
            raw_m.append(pos_m)
            prev_px = det_arr
        else:
            raw_m.append(None)

    # Partition frames into continuous shot segments (split on gaps >= 3 frames or jumps > 0.12 m)
    segments: list[list[int]] = []
    current_seg: list[int] = []
    last_valid_idx: int | None = None
    last_valid_pos: np.ndarray | None = None

    for idx, pos_m in enumerate(raw_m):
        if pos_m is None:
            if current_seg and last_valid_idx is not None and (idx - last_valid_idx) >= 3:
                # Trim trailing missing frames from previous segment
                while current_seg and raw_m[current_seg[-1]] is None:
                    current_seg.pop()
                if current_seg:
                    segments.append(current_seg)
                current_seg = []
                last_valid_idx = None
                last_valid_pos = None
            elif current_seg:
                current_seg.append(idx)
            continue

        if (
            current_seg
            and last_valid_pos is not None
            and float(np.linalg.norm(pos_m - last_valid_pos)) > 0.12
        ):
            while current_seg and raw_m[current_seg[-1]] is None:
                current_seg.pop()
            if current_seg:
                segments.append(current_seg)
            current_seg = []

        current_seg.append(idx)
        last_valid_idx = idx
        last_valid_pos = pos_m

    if current_seg:
        while current_seg and raw_m[current_seg[-1]] is None:
            current_seg.pop()
        if current_seg:
            segments.append(current_seg)

    samples: list[BallSample] = []
    for seg in segments:
        times = np.array([i * dt_frame for i in seg], dtype=np.float64)
        meas_xy = np.zeros((len(seg), 2), dtype=np.float64)
        valid_mask = np.zeros(len(seg), dtype=bool)
        for j, frame_idx in enumerate(seg):
            p = raw_m[frame_idx]
            if p is not None:
                meas_xy[j] = p
                valid_mask[j] = True

        pos_smooth, vel_smooth = _kalman_rts_smooth_segment(times, meas_xy, valid_mask)
        for j in range(len(seg)):
            samples.append(
                BallSample(
                    t=float(times[j]),
                    x=float(pos_smooth[j, 0]),
                    y=float(pos_smooth[j, 1]),
                    vx=float(vel_smooth[j, 0]),
                    vy=float(vel_smooth[j, 1]),
                )
            )

    return samples


def segment_trajectories(
    samples: Sequence[BallSample],
    max_gap_s: float = 0.015,
    max_jump_m: float = 0.12,
) -> list[list[BallSample]]:
    """Split a continuous list of BallSamples into distinct shot segments, re-zeroing t per shot."""
    if not samples:
        return []
    groups: list[list[BallSample]] = []
    cur: list[BallSample] = [samples[0]]
    for prev, nxt in zip(samples, samples[1:]):
        dt = nxt.t - prev.t
        jump = math.hypot(nxt.x - prev.x, nxt.y - prev.y)
        if dt > max_gap_s or jump > max_jump_m:
            groups.append(cur)
            cur = [nxt]
        else:
            cur.append(nxt)
    if cur:
        groups.append(cur)

    normalized: list[list[BallSample]] = []
    for grp in groups:
        t0 = grp[0].t
        normalized.append(
            [BallSample(t=s.t - t0, x=s.x, y=s.y, vx=s.vx, vy=s.vy) for s in grp]
        )
    return normalized


def _draw_subpixel_fiducial(
    img: np.ndarray,
    u: float,
    v: float,
    bgr_color: tuple[int, int, int],
    outer_r: float = 11.0,
    inner_r: float = 6.0,
) -> None:
    h, w = img.shape[:2]
    pad = int(math.ceil(outer_r + 2.0))
    x0 = max(0, int(math.floor(u)) - pad)
    x1 = min(w, int(math.ceil(u)) + pad + 1)
    y0 = max(0, int(math.floor(v)) - pad)
    y1 = min(h, int(math.ceil(v)) + pad + 1)
    if x0 >= x1 or y0 >= y1:
        return

    yy = np.arange(y0, y1, dtype=np.float64)[:, None]
    xx = np.arange(x0, x1, dtype=np.float64)[None, :]
    dist = np.sqrt((xx - u) ** 2 + (yy - v) ** 2)
    outer_alpha = np.clip(outer_r + 0.5 - dist, 0.0, 1.0)
    inner_alpha = np.clip(inner_r + 0.5 - dist, 0.0, 1.0)

    patch = img[y0:y1, x0:x1].astype(np.float64)
    # Dark backing ring for crisp separation
    dark = np.array([14.0, 14.0, 14.0], dtype=np.float64)
    patch = patch * (1.0 - outer_alpha[..., None]) + dark * outer_alpha[..., None]
    # Saturated colored inner target
    fg = np.array(bgr_color, dtype=np.float64)
    patch = patch * (1.0 - inner_alpha[..., None]) + fg * inner_alpha[..., None]
    img[y0:y1, x0:x1] = np.clip(patch, 0.0, 255.0).astype(np.uint8)


def _draw_subpixel_chrome_ball(
    img: np.ndarray,
    u: float,
    v: float,
    radius_px: float,
) -> None:
    h, w = img.shape[:2]
    pad = int(math.ceil(radius_px + 6.0))
    x0 = max(0, int(math.floor(u)) - pad)
    x1 = min(w, int(math.ceil(u)) + pad + 1)
    y0 = max(0, int(math.floor(v)) - pad)
    y1 = min(h, int(math.ceil(v)) + pad + 1)
    if x0 >= x1 or y0 >= y1:
        return

    yy = np.arange(y0, y1, dtype=np.float64)[:, None]
    xx = np.arange(x0, x1, dtype=np.float64)[None, :]
    patch = img[y0:y1, x0:x1].astype(np.float64)

    # Subtle drop shadow offset down-right
    s_dist = np.sqrt((xx - (u + 3.0)) ** 2 + (yy - (v + 4.0)) ** 2)
    shadow_alpha = 0.40 * np.clip(radius_px + 1.5 - s_dist, 0.0, 1.0)
    patch *= 1.0 - shadow_alpha[..., None]

    # Chrome sphere with metallic radial shading + specular highlight
    dist = np.sqrt((xx - u) ** 2 + (yy - v) ** 2)
    alpha = np.clip(radius_px + 0.5 - dist, 0.0, 1.0)
    inv_r = 1.0 / max(1.0, radius_px)
    nx = (xx - u) * inv_r
    ny = (yy - v) * inv_r
    r2 = np.clip(nx * nx + ny * ny, 0.0, 1.0)
    nz = np.sqrt(1.0 - r2)

    # Diffuse + soft metallic specular highlight slightly upper-left
    spec = np.exp(-((nx + 0.25) ** 2 + (ny + 0.25) ** 2) * 5.0)
    lum = np.clip(175.0 + 55.0 * nz + 35.0 * spec, 0.0, 255.0)
    ball_rgb = np.stack([lum * 0.99, lum, lum], axis=-1)

    patch = patch * (1.0 - alpha[..., None]) + ball_rgb * alpha[..., None]
    img[y0:y1, x0:x1] = np.clip(patch, 0.0, 255.0).astype(np.uint8)


def _create_playfield_background(
    width_px: int,
    height_px: int,
    H_m_to_px: np.ndarray,
    corners_px: np.ndarray,
) -> np.ndarray:
    """Create a realistic subdued dark-wood & lane playfield background with 4 corner fiducials."""
    bg = np.full((height_px, width_px, 3), (22, 24, 28), dtype=np.uint8)

    # Playfield wood surface polygon
    pf_poly = np.round(corners_px).astype(np.int32)
    cv2.fillPoly(bg, [pf_poly], (36, 44, 58))
    cv2.polylines(bg, [pf_poly], isClosed=True, color=(75, 82, 92), thickness=2, lineType=cv2.LINE_AA)

    # Subtle lane markings & dark inserts (low saturation, well below ball luminance)
    def _proj(pts_m: list[list[float]]) -> np.ndarray:
        arr = np.asarray(pts_m, dtype=np.float64)
        hom = np.concatenate([arr, np.ones((arr.shape[0], 1))], axis=1)
        p = hom @ H_m_to_px.T
        return p[:, :2] / p[:, 2:3]

    # Shooter lane divider & center lane guide lines
    shooter_line = np.round(_proj([[0.470, 0.04], [0.470, 0.92]])).astype(np.int32)
    cv2.line(bg, tuple(shooter_line[0]), tuple(shooter_line[1]), (60, 68, 80), 2, cv2.LINE_AA)
    inlane_l = np.round(_proj([[0.055, 0.14], [0.055, 0.32]])).astype(np.int32)
    inlane_r = np.round(_proj([[0.415, 0.14], [0.415, 0.32]])).astype(np.int32)
    cv2.line(bg, tuple(inlane_l[0]), tuple(inlane_l[1]), (65, 72, 84), 2, cv2.LINE_AA)
    cv2.line(bg, tuple(inlane_r[0]), tuple(inlane_r[1]), (65, 72, 84), 2, cv2.LINE_AA)

    # Subtle subdued inserts on playfield
    insert_pts = _proj([[0.257, 0.45], [0.18, 0.62], [0.33, 0.62], [0.257, 0.78]])
    for pt in insert_pts:
        cv2.circle(bg, (int(round(pt[0])), int(round(pt[1]))), 14, (52, 62, 74), -1, cv2.LINE_AA)

    # Draw 4 color-coded calibration fiducials right at playfield corners:
    # BL=Red, BR=Green, TR=Blue, TL=Yellow
    fid_colors = [
        (10, 20, 240),   # BL (0, 0) Red
        (10, 240, 20),   # BR (W, 0) Green
        (240, 30, 10),   # TR (W, L) Blue
        (10, 235, 240),  # TL (0, L) Yellow
    ]
    for (u, v), col in zip(corners_px, fid_colors):
        _draw_subpixel_fiducial(bg, float(u), float(v), col)

    return bg


def _extract_shot_positions_xy(
    shot: Mapping[str, Any], fps: float
) -> list[tuple[float, float]]:
    if "samples" in shot and shot["samples"]:
        return [(float(s["pos"][0]), float(s["pos"][1])) for s in shot["samples"]]
    if "observed_samples" in shot and shot["observed_samples"]:
        return [(float(s["pos"][0]), float(s["pos"][1])) for s in shot["observed_samples"]]
    if "trajectory" in shot and shot["trajectory"]:
        return [(float(pt[1]), float(pt[2])) for pt in shot["trajectory"]]
    if "initial_pos" in shot:
        sim_shot = dict(shot)
        sim_shot.setdefault("sample_hz", fps)
        res = simulate_single_shot(sim_shot, params={})
        return [(float(s["pos"][0]), float(s["pos"][1])) for s in res["samples"]]
    raise ValueError(f"Unsupported shot representation: keys={list(shot.keys())}")


def generate_synthetic_video(
    out_video_path: str | Path,
    ground_truth_shots: Sequence[Mapping[str, Any]] | Mapping[str, Any],
    width_px: int = 720,
    height_px: int = 1280,
    fps: float = DEFAULT_FPS,
    perspective_skew: bool = True,
    noise_std_px: float = 0.5,
    seed: int = 42,
) -> dict[str, Any]:
    """Generate a synthetic 240fps MP4/AVI video with 4 corner fiducials and a rolling/bouncing steel ball.

    Returns calibration ground-truth metadata (`corners_px`, `homography`, `shot_frame_ranges`).
    """
    out_path = Path(out_video_path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    shots_list = (
        ground_truth_shots["shots"]
        if isinstance(ground_truth_shots, Mapping)
        else list(ground_truth_shots)
    )
    if not shots_list:
        raise ValueError("ground_truth_shots must contain at least one shot")

    if perspective_skew:
        # Realistic overhead/angled smartphone trapezoid inside 720x1280
        sx = width_px / 720.0
        sy = height_px / 1280.0
        corners_px = np.array(
            [
                [68.0 * sx, 1205.0 * sy],   # BL (0, 0)
                [658.0 * sx, 1192.0 * sy],  # BR (W, 0)
                [582.0 * sx, 74.0 * sy],    # TR (W, L)
                [132.0 * sx, 82.0 * sy],    # TL (0, L)
            ],
            dtype=np.float64,
        )
    else:
        margin_x = 0.09 * width_px
        margin_y = 0.05 * height_px
        scale = min(
            (width_px - 2.0 * margin_x) / PLAYFIELD_WIDTH_M,
            (height_px - 2.0 * margin_y) / PLAYFIELD_LENGTH_M,
        )
        pw = PLAYFIELD_WIDTH_M * scale
        pl = PLAYFIELD_LENGTH_M * scale
        ox = 0.5 * (width_px - pw)
        oy = 0.5 * (height_px - pl)
        corners_px = np.array(
            [
                [ox, oy + pl],       # BL (0, 0)
                [ox + pw, oy + pl],  # BR (W, 0)
                [ox + pw, oy],       # TR (W, L)
                [ox, oy],            # TL (0, L)
            ],
            dtype=np.float64,
        )

    H_px_to_m = compute_homography(corners_px)
    H_m_to_px = np.linalg.inv(H_px_to_m)

    bg = _create_playfield_background(width_px, height_px, H_m_to_px, corners_px)

    ext = out_path.suffix.lower()
    fourcc_str = "MJPG" if ext == ".avi" else "mp4v"
    writer = cv2.VideoWriter(
        str(out_path),
        cv2.VideoWriter_fourcc(*fourcc_str),
        float(fps),
        (int(width_px), int(height_px)),
    )
    if not writer.isOpened():
        raise RuntimeError(f"Failed to open VideoWriter for {out_path} ({fourcc_str})")

    rng = np.random.Generator(np.random.PCG64(seed))
    shot_frame_ranges: list[dict[str, Any]] = []
    frame_idx = 0
    gap_frames = 6 if len(shots_list) > 1 else 0

    try:
        for s_idx, shot in enumerate(shots_list):
            positions_xy = _extract_shot_positions_xy(shot, fps=fps)
            start_frame = frame_idx
            n_pos = len(positions_xy)
            if n_pos > 0:
                xy_arr = np.asarray(positions_xy, dtype=np.float64)
                ones = np.ones((n_pos, 1), dtype=np.float64)
                hom_c = np.concatenate([xy_arr, ones], axis=1)
                hom_dx = np.column_stack([xy_arr[:, 0] + BALL_RADIUS_M, xy_arr[:, 1], ones[:, 0]])
                hom_dy = np.column_stack([xy_arr[:, 0], xy_arr[:, 1] + BALL_RADIUS_M, ones[:, 0]])

                pc = hom_c @ H_m_to_px.T
                px_dx = hom_dx @ H_m_to_px.T
                px_dy = hom_dy @ H_m_to_px.T
                uv_c = pc[:, :2] / pc[:, 2:3]
                uv_dx = px_dx[:, :2] / px_dx[:, 2:3]
                uv_dy = px_dy[:, :2] / px_dy[:, 2:3]
                r_locals = 0.5 * (
                    np.hypot(uv_dx[:, 0] - uv_c[:, 0], uv_dx[:, 1] - uv_c[:, 1])
                    + np.hypot(uv_dy[:, 0] - uv_c[:, 0], uv_dy[:, 1] - uv_c[:, 1])
                )
                noise_uv = (
                    rng.normal(0.0, noise_std_px, size=(n_pos, 2))
                    if noise_std_px > 0.0
                    else np.zeros((n_pos, 2), dtype=np.float64)
                )

                for k_pt in range(n_pos):
                    u_draw = float(uv_c[k_pt, 0] + noise_uv[k_pt, 0])
                    v_draw = float(uv_c[k_pt, 1] + noise_uv[k_pt, 1])
                    r_draw = max(4.0, float(r_locals[k_pt]))
                    pad = int(math.ceil(r_draw + 6.0))
                    bx0 = max(0, int(math.floor(u_draw)) - pad)
                    bx1 = min(width_px, int(math.ceil(u_draw)) + pad + 1)
                    by0 = max(0, int(math.floor(v_draw)) - pad)
                    by1 = min(height_px, int(math.ceil(v_draw)) + pad + 1)
                    if bx0 < bx1 and by0 < by1:
                        saved_patch = bg[by0:by1, bx0:bx1].copy()
                        _draw_subpixel_chrome_ball(bg, u_draw, v_draw, r_draw)
                        writer.write(bg)
                        bg[by0:by1, bx0:bx1] = saved_patch
                    else:
                        writer.write(bg)
                    frame_idx += 1

            shot_frame_ranges.append(
                {
                    "id": str(shot.get("id", f"shot_{s_idx}")),
                    "start_frame": start_frame,
                    "end_frame": frame_idx - 1,
                    "num_frames": n_pos,
                }
            )

            if gap_frames > 0 and s_idx < len(shots_list) - 1:
                for _ in range(gap_frames):
                    writer.write(bg)
                    frame_idx += 1
    finally:
        writer.release()

    return {
        "video_path": str(out_path),
        "fps": float(fps),
        "width_px": int(width_px),
        "height_px": int(height_px),
        "corners_px": corners_px.tolist(),
        "homography": H_px_to_m.tolist(),
        "shot_frame_ranges": shot_frame_ranges,
        "total_frames": frame_idx,
    }
