"""End-to-end AC-5 calibration CLI and held-out realism validation pipeline."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Mapping, Sequence

import numpy as np

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parents[2]))

from tools.calibration.optimizer import (
    CliTrajectoryEvaluator,
    EvaluatorFn,
    OptimizationResult,
    compute_trajectory_loss,
    optimize_parameters,
)
from tools.calibration.surrogate import (
    BALL_RADIUS_M,
    DEFAULT_PARAMS,
    PLAYFIELD_LENGTH_M,
    PLAYFIELD_WIDTH_M,
    SurrogateEvaluator,
    simulate_shots,
)
from tools.calibration.tracker import (
    DEFAULT_FPS,
    BallSample,
    compute_homography,
    detect_fiducial_corners,
    segment_trajectories,
    track_ball_video,
)

REPORT_SCHEMA_VERSION: int = 1
MAX_MEDIAN_POS_ERROR_0_5S_M: float = 0.015
MAX_EXIT_VELOCITY_ERROR_PCT: float = 5.0
MAX_RUBBER_RESTITUTION_ERROR: float = 0.05


def compute_file_sha256(path: str | Path) -> str:
    """Compute SHA-256 hex digest of a file."""
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(65536)
            if not chunk:
                break
            h.update(chunk)
    return h.hexdigest()


def _samples_to_dict_list(samples: Sequence[BallSample]) -> list[dict[str, Any]]:
    return [
        {
            "t": round(float(s.t), 9),
            "pos": [float(s.x), float(s.y), BALL_RADIUS_M],
            "vel": [float(s.vx), float(s.vy), 0.0],
        }
        for s in samples
    ]


def _segments_to_shots(
    segments: Sequence[Sequence[BallSample]],
    fps: float,
    initial_spin: str = "zero",
) -> list[dict[str, Any]]:
    shots: list[dict[str, Any]] = []
    for idx, seg in enumerate(segments):
        if len(seg) < 3:
            continue
        s0 = seg[0]
        # Average first 2 frames for initial velocity robustness if needed
        vx0 = float(s0.vx)
        vy0 = float(s0.vy)
        if initial_spin == "rolling":
            omega0 = [-vy0 / BALL_RADIUS_M, vx0 / BALL_RADIUS_M, 0.0]
        else:
            omega0 = [0.0, 0.0, 0.0]
        duration_s = max(float(seg[-1].t), (len(seg) - 1) / fps)
        shots.append(
            {
                "id": f"video_shot_{idx}",
                "kind": "video_tracked",
                "initial_pos": [float(s0.x), float(s0.y), BALL_RADIUS_M],
                "initial_vel": [vx0, vy0, 0.0],
                "initial_omega": omega0,
                "duration_s": duration_s,
                "sample_hz": float(fps),
                "inputs": [],
                "observed_samples": _samples_to_dict_list(seg),
            }
        )
    return shots


def _split_single_shot_temporally(
    shot: Mapping[str, Any], val_fraction: float = 0.3
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Split a single continuous shot into an early train sub-shot and a late val sub-shot."""
    obs = shot.get("observed_samples", shot.get("samples", []))
    n = len(obs)
    if n < 10:
        return [dict(shot)], [dict(shot)]

    split_idx = max(5, min(n - 5, int(round((1.0 - val_fraction) * n))))
    sample_hz = float(shot.get("sample_hz", DEFAULT_FPS))

    train_obs = obs[:split_idx]
    val_raw = obs[split_idx:]
    t0_val = float(val_raw[0]["t"])
    val_obs = [
        {
            "t": round(float(s["t"]) - t0_val, 9),
            "pos": list(s["pos"]),
            "vel": list(s.get("vel", [0.0, 0.0, 0.0])),
        }
        for s in val_raw
    ]

    train_shot = dict(shot)
    train_shot["id"] = f"{shot.get('id', 's0')}_train"
    train_shot["duration_s"] = max(float(train_obs[-1]["t"]), (len(train_obs) - 1) / sample_hz)
    train_shot["observed_samples"] = train_obs

    val_shot = dict(shot)
    val_shot["id"] = f"{shot.get('id', 's0')}_val"
    val_shot["initial_pos"] = list(val_obs[0]["pos"])
    val_shot["initial_vel"] = list(val_obs[0].get("vel", [0.0, 0.0, 0.0]))
    val_shot["initial_omega"] = [0.0, 0.0, 0.0]
    val_shot["duration_s"] = max(float(val_obs[-1]["t"]), (len(val_obs) - 1) / sample_hz)
    val_shot["inputs"] = []
    val_shot["observed_samples"] = val_obs

    return [train_shot], [val_shot]


def split_train_val_shots(
    shots: Sequence[Mapping[str, Any]],
    val_fraction: float = 0.3,
    seed: int = 42,
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """Deterministically partition shots into train and held-out validation corpora.

    Preserves shot category diversity (`kind`) via stratified selection when present so
    both train and validation cover rolling, bounce, and flipper shots.
    """
    n = len(shots)
    if n == 0:
        raise ValueError("Corpus contains zero shots")
    if n == 1:
        return _split_single_shot_temporally(shots[0], val_fraction=val_fraction)

    rng = np.random.Generator(np.random.PCG64(seed))
    n_val = max(1, min(n - 1, int(round(val_fraction * n))))

    # Group indices by shot kind for stratified split
    groups: dict[str, list[int]] = {}
    for idx, s in enumerate(shots):
        has_flipper = bool(s.get("inputs"))
        kind = str(s.get("kind", "flipper" if has_flipper else "trajectory"))
        groups.setdefault(kind, []).append(idx)

    val_indices: list[int] = []
    train_indices: list[int] = []

    if len(groups) > 1:
        # Allocate proportionally across kinds, keeping >=1 in train per kind when size >= 2
        for kind in sorted(groups.keys()):
            idxs = list(groups[kind])
            rng.shuffle(idxs)
            if len(idxs) >= 2 and len(val_indices) < n_val:
                k_val = max(1, min(len(idxs) - 1, int(round(val_fraction * len(idxs)))))
                val_indices.extend(idxs[:k_val])
                train_indices.extend(idxs[k_val:])
            else:
                train_indices.extend(idxs)
        # Rebalance if count differs from n_val
        while len(val_indices) > n_val and len(val_indices) > 1:
            train_indices.append(val_indices.pop())
        while len(val_indices) < n_val and len(train_indices) > 1:
            val_indices.append(train_indices.pop())
    else:
        idxs = list(range(n))
        rng.shuffle(idxs)
        val_indices = idxs[:n_val]
        train_indices = idxs[n_val:]

    train_indices.sort()
    val_indices.sort()
    return [dict(shots[i]) for i in train_indices], [dict(shots[i]) for i in val_indices]


def _extract_xy_vxy(shot: Mapping[str, Any]) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    raw = shot.get("observed_samples", shot.get("samples", []))
    t = np.array([float(s["t"]) for s in raw], dtype=np.float64)
    xy = np.array([[float(s["pos"][0]), float(s["pos"][1])] for s in raw], dtype=np.float64)
    vxy = np.array(
        [
            [
                float(s.get("vel", [0.0, 0.0, 0.0])[0]),
                float(s.get("vel", [0.0, 0.0, 0.0])[1]),
            ]
            for s in raw
        ],
        dtype=np.float64,
    )
    return t, xy, vxy


def _detect_bounce_restitutions(
    t: np.ndarray, vxy: np.ndarray
) -> list[tuple[float, float, float]]:
    """Detect bounce discontinuities from velocity series.

    Returns list of (t_bounce, impact_speed_n, restitution_e).
    """
    n = len(t)
    if n < 10:
        return []
    dv = np.linalg.norm(np.diff(vxy, axis=0), axis=1)
    # Candidate step jumps above threshold
    thresh = 0.35
    bounces: list[tuple[float, float, float]] = []
    k = 2
    while k < n - 4:
        if dv[k] > thresh:
            # Find local peak within +/- 3 frames
            win_end = min(n - 3, k + 4)
            peak_idx = k + int(np.argmax(dv[k:win_end]))
            i_pre0 = max(0, peak_idx - 5)
            i_pre1 = max(i_pre0 + 1, peak_idx - 1)
            i_post0 = min(n - 1, peak_idx + 2)
            i_post1 = min(n, peak_idx + 6)
            v_in = np.mean(vxy[i_pre0:i_pre1], axis=0)
            v_out = np.mean(vxy[i_post0:i_post1], axis=0)
            delta_v = v_out - v_in
            dn = float(np.linalg.norm(delta_v))
            if dn > 0.35:
                n_hat = delta_v / dn
                vn_in = float(np.dot(v_in, n_hat))
                vn_out = float(np.dot(v_out, n_hat))
                if vn_in < -0.15 and vn_out > 0.02:
                    e_est = -vn_out / vn_in
                    if 0.05 <= e_est <= 1.1:
                        bounces.append((float(t[peak_idx]), -vn_in, e_est))
            k = peak_idx + 8
        else:
            k += 1
    return bounces


def evaluate_validation_metrics(
    fitted_params: Mapping[str, float],
    val_shots: Sequence[Mapping[str, Any]],
    evaluator: EvaluatorFn,
    seed: int = 42,
    reference_params: Mapping[str, float] | None = None,
) -> dict[str, Any]:
    """Evaluate fitted parameters on held-out validation shots against acceptance criteria."""
    shots_payload = {
        "seed": seed,
        "shots": [
            {
                "id": s.get("id", f"val_{i}"),
                "initial_pos": s["initial_pos"],
                "initial_vel": s["initial_vel"],
                "initial_omega": s.get("initial_omega", [0.0, 0.0, 0.0]),
                "duration_s": s["duration_s"],
                "sample_hz": s.get("sample_hz", DEFAULT_FPS),
                "inputs": _normalize_inputs(s.get("inputs")),
                **({"posts": s["posts"]} if "posts" in s else {}),
                **({"bottom_wall": s["bottom_wall"]} if "bottom_wall" in s else {}),
            }
            for i, s in enumerate(val_shots)
        ],
    }
    sim_out = evaluator(fitted_params, shots_payload)
    sim_shots = sim_out.get("shots", [])

    pos_errors_0_5s: list[float] = []
    all_sq_errors: list[np.ndarray] = []
    exit_vel_errors_pct: list[float] = []
    restitution_errors: list[float] = []

    for obs, sim in zip(val_shots, sim_shots):
        t_obs, xy_obs, vxy_obs = _extract_xy_vxy(obs)
        t_sim, xy_sim, vxy_sim = _extract_xy_vxy(sim)
        if len(t_obs) == 0 or len(t_sim) == 0:
            continue

        # Interpolate sim onto obs timestamps
        sx = np.interp(t_obs, t_sim, xy_sim[:, 0])
        sy = np.interp(t_obs, t_sim, xy_sim[:, 1])
        svx = np.interp(t_obs, t_sim, vxy_sim[:, 0])
        svy = np.interp(t_obs, t_sim, vxy_sim[:, 1])

        dist = np.hypot(sx - xy_obs[:, 0], sy - xy_obs[:, 1])
        all_sq_errors.append(dist ** 2)

        # 1. Position error at t = 0.5 s (or end of shot if shorter than 0.5 s)
        t_target = 0.5 if t_obs[-1] >= 0.5 - 1e-4 else float(t_obs[-1])
        idx_05 = int(np.argmin(np.abs(t_obs - t_target)))
        pos_errors_0_5s.append(float(dist[idx_05]))

        # 2. Exit velocity error (%)
        inputs = obs.get("inputs", [])
        if inputs:
            # Measure post-kick exit speed window
            ev = inputs[0]
            t_in = (
                float(ev["time_us"]) * 1e-6
                if "time_us" in ev
                else float(ev["t_us"]) * 1e-6
                if "t_us" in ev
                else float(ev.get("t", 0.0))
            )
            mask_win = (t_obs >= t_in + 0.025) & (t_obs <= min(t_obs[-1], t_in + 0.14))
            if np.any(mask_win):
                sp_obs = float(np.max(np.hypot(vxy_obs[mask_win, 0], vxy_obs[mask_win, 1])))
                sp_sim = float(np.max(np.hypot(svx[mask_win], svy[mask_win])))
            else:
                sp_obs = float(np.hypot(vxy_obs[-1, 0], vxy_obs[-1, 1]))
                sp_sim = float(np.hypot(svx[-1], svy[-1]))
        else:
            # Measure speed at mid/late evaluation point (t = min(0.5s, 0.75*duration))
            t_v = min(0.5, 0.75 * float(t_obs[-1]))
            idx_v = int(np.argmin(np.abs(t_obs - t_v)))
            sp_obs = float(np.hypot(vxy_obs[idx_v, 0], vxy_obs[idx_v, 1]))
            sp_sim = float(np.hypot(svx[idx_v], svy[idx_v]))

        denom = max(sp_obs, 0.25)
        vel_err_pct = 100.0 * abs(sp_sim - sp_obs) / denom
        exit_vel_errors_pct.append(vel_err_pct)

        # 3. Rubber restitution error from bounce events
        bounces_obs = _detect_bounce_restitutions(t_obs, vxy_obs)
        bounces_sim = _detect_bounce_restitutions(t_sim, vxy_sim)
        for tb_o, _, e_o in bounces_obs:
            if not bounces_sim:
                continue
            best_sim = min(bounces_sim, key=lambda b: abs(b[0] - tb_o))
            if abs(best_sim[0] - tb_o) <= 0.04:
                restitution_errors.append(abs(best_sim[2] - e_o))

    # Fallback curve restitution comparison if corpus provides reference_params & no bounces hit
    ref_curve_err: float | None = None
    if reference_params is not None:
        e0_fit = float(fitted_params["rubber_e0"])
        k_fit = float(fitted_params["rubber_k"])
        e0_ref = float(reference_params["rubber_e0"])
        k_ref = float(reference_params["rubber_k"])
        curve_diffs = [
            abs(e0_fit / (1.0 + k_fit * vn) - e0_ref / (1.0 + k_ref * vn))
            for vn in (0.5, 1.0, 2.0, 3.5, 5.0)
        ]
        ref_curve_err = float(max(curve_diffs))

    median_pos_err = float(np.median(pos_errors_0_5s)) if pos_errors_0_5s else 1.0
    rms_pos_err = (
        float(np.sqrt(np.mean(np.concatenate(all_sq_errors))))
        if all_sq_errors
        else 1.0
    )
    max_vel_err_pct = float(np.max(exit_vel_errors_pct)) if exit_vel_errors_pct else 100.0
    mean_vel_err_pct = float(np.mean(exit_vel_errors_pct)) if exit_vel_errors_pct else 100.0
    mean_rest_err = (
        float(np.mean(restitution_errors))
        if restitution_errors
        else (ref_curve_err if ref_curve_err is not None else 0.0)
    )
    max_rest_err = (
        float(np.max(restitution_errors))
        if restitution_errors
        else (ref_curve_err if ref_curve_err is not None else 0.0)
    )

    crit_pos = median_pos_err < MAX_MEDIAN_POS_ERROR_0_5S_M
    crit_vel = max_vel_err_pct < MAX_EXIT_VELOCITY_ERROR_PCT
    crit_rest = max_rest_err < MAX_RUBBER_RESTITUTION_ERROR

    metrics = {
        "median_pos_error_0_5s_m": median_pos_err,
        "rms_pos_error_m": rms_pos_err,
        "mean_exit_velocity_error_pct": mean_vel_err_pct,
        "max_exit_velocity_error_pct": max_vel_err_pct,
        "rubber_restitution_error": max_rest_err,
        "mean_rubber_restitution_error": mean_rest_err,
        "bounce_events_evaluated": len(restitution_errors),
    }
    if ref_curve_err is not None:
        metrics["analytical_restitution_curve_max_error"] = ref_curve_err

    return {
        "validation_metrics": metrics,
        "acceptance_criteria": {
            "median_pos_error_0_5s_lt_0_015m": crit_pos,
            "exit_velocity_error_lt_5pct": crit_vel,
            "rubber_restitution_error_lt_0_05": crit_rest,
        },
        "passed": bool(crit_pos and crit_vel and crit_rest),
    }


def _normalize_inputs(inputs: Sequence[Mapping[str, Any]] | None) -> list[dict[str, Any]]:
    """Normalize input events to canonical TimestampedInput (`tick`, `time_us`, `input`)."""
    if not inputs:
        return []
    out: list[dict[str, Any]] = []
    for item in inputs:
        if "time_us" in item:
            time_us = int(item["time_us"])
        elif "t_us" in item:
            time_us = int(item["t_us"])
        else:
            time_us = int(round(float(item.get("t", 0.0)) * 1e6))
        tick = int(item.get("tick", time_us // 100))
        ev = item.get("input", item.get("event", item))
        out.append({"tick": tick, "time_us": time_us, "input": ev})
    return out


def _shots_to_eval_payload(
    shots: Sequence[Mapping[str, Any]], seed: int
) -> dict[str, Any]:
    return {
        "seed": int(seed),
        "shots": [
            {
                "id": str(s.get("id", f"shot_{i}")),
                "initial_pos": s["initial_pos"],
                "initial_vel": s["initial_vel"],
                "initial_omega": s.get("initial_omega", [0.0, 0.0, 0.0]),
                "duration_s": float(s["duration_s"]),
                "sample_hz": float(s.get("sample_hz", DEFAULT_FPS)),
                "inputs": _normalize_inputs(s.get("inputs")),
                **({"posts": s["posts"]} if "posts" in s else {}),
                **({"bottom_wall": s["bottom_wall"]} if "bottom_wall" in s else {}),
            }
            for i, s in enumerate(shots)
        ],
    }


def run_calibration(
    video_path: str | Path | None = None,
    corpus_path: str | Path | None = None,
    cli_bin: str | Path | None = None,
    table_path: str | Path | None = None,
    out_report_path: str | Path = "calibration_report.json",
    rubber_state: str = "factory",
    wax_level: str = "medium",
    seed: int = 42,
    fps: float = DEFAULT_FPS,
    corners_px: Sequence[Sequence[float]] | None = None,
    roi: Any = None,
    val_fraction: float = 0.3,
    max_generations: int = 55,
    max_evals: int | None = None,
    popsize: int | None = None,
    slope_deg: float = DEFAULT_PARAMS["slope_deg"],
    optimize_slope: bool = False,
    out_params_path: str | Path | None = None,
) -> dict[str, Any]:
    """Run the full AC-5 calibration pipeline and persist a versioned JSON report."""
    if video_path is None and corpus_path is None:
        raise ValueError("Either video_path or corpus_path must be provided")

    video_sha256: str | None = None
    corpus_sha256: str | None = None
    table_sha256: str | None = None

    if table_path is not None and Path(table_path).exists():
        table_sha256 = compute_file_sha256(table_path)

    corpus_shots: list[dict[str, Any]] = []
    reference_params: dict[str, float] | None = None

    if corpus_path is not None:
        c_path = Path(corpus_path)
        corpus_sha256 = compute_file_sha256(c_path)
        corpus_raw = json.loads(c_path.read_text(encoding="utf-8"))
        if isinstance(corpus_raw, list):
            corpus_shots = [dict(s) for s in corpus_raw]
        else:
            corpus_shots = [dict(s) for s in corpus_raw.get("shots", [])]
            if "reference_params" in corpus_raw:
                reference_params = {
                    k: float(v) for k, v in corpus_raw["reference_params"].items()
                }

    video_segments: list[list[BallSample]] = []
    detected_corners: list[list[float]] | None = None
    if video_path is not None:
        v_path = Path(video_path)
        video_sha256 = compute_file_sha256(v_path)
        if corners_px is None:
            corners_arr = detect_fiducial_corners(v_path)
        else:
            corners_arr = np.asarray(corners_px, dtype=np.float64)
        detected_corners = corners_arr.tolist()
        homography = compute_homography(corners_arr)
        tracked = track_ball_video(v_path, homography, fps=fps, roi=roi)
        video_segments = segment_trajectories(tracked)

    # Combine or convert tracked segments into calibration shots
    if video_segments and corpus_shots:
        if len(video_segments) != len(corpus_shots):
            raise ValueError(
                f"Video yielded {len(video_segments)} shot segments, "
                f"but corpus JSON has {len(corpus_shots)} shots"
            )
        shots: list[dict[str, Any]] = []
        for seg, c_shot in zip(video_segments, corpus_shots):
            merged = dict(c_shot)
            merged["observed_samples"] = _samples_to_dict_list(seg)
            shots.append(merged)
        input_mode = "video+corpus"
    elif video_segments:
        shots = _segments_to_shots(video_segments, fps=fps)
        input_mode = "video"
    elif corpus_shots:
        shots = corpus_shots
        input_mode = "corpus"
    else:
        raise RuntimeError("No valid trajectories extracted from inputs")

    # Ensure every shot has observed_samples
    for s in shots:
        if "observed_samples" not in s and "samples" in s:
            s["observed_samples"] = s["samples"]
        if "observed_samples" not in s or not s["observed_samples"]:
            raise ValueError(f"Shot {s.get('id')} has no observed trajectory samples")

    # Step 5 & 6: Split into train & held-out validation corpora
    train_shots, val_shots = split_train_val_shots(
        shots, val_fraction=val_fraction, seed=seed
    )

    evaluator: EvaluatorFn
    evaluator_name: str
    if cli_bin is not None:
        if table_path is None:
            raise ValueError("--table must be provided when using --cli-bin")
        evaluator = CliTrajectoryEvaluator(cli_bin=cli_bin, table_path=table_path)
        evaluator_name = "pinball-cli"
    else:
        evaluator = SurrogateEvaluator(table_path=table_path)
        evaluator_name = "surrogate"

    train_payload = _shots_to_eval_payload(train_shots, seed=seed)
    opt_res: OptimizationResult = optimize_parameters(
        observed_shots=train_shots,
        shots_payload=train_payload,
        evaluator=evaluator,
        optimize_slope=optimize_slope,
        fixed_slope_deg=slope_deg,
        seed=seed,
        max_generations=max_generations,
        max_evals=max_evals,
        popsize=popsize,
    )

    val_eval = evaluate_validation_metrics(
        fitted_params=opt_res.best_params,
        val_shots=val_shots,
        evaluator=evaluator,
        seed=seed,
        reference_params=reference_params,
    )

    report = {
        "schema_version": REPORT_SCHEMA_VERSION,
        "timestamp_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "input_sources": {
            "mode": input_mode,
            "video_path": str(video_path) if video_path is not None else None,
            "video_sha256": video_sha256,
            "corpus_path": str(corpus_path) if corpus_path is not None else None,
            "corpus_sha256": corpus_sha256,
            "table_path": str(table_path) if table_path is not None else None,
            "table_sha256": table_sha256,
            "detected_corners_px": detected_corners,
        },
        "machine_metadata": {
            "rubber_state": rubber_state,
            "wax_level": wax_level,
            "slope_deg": float(opt_res.best_params["slope_deg"]),
        },
        "optimization": {
            "algorithm": "CMA-ES",
            "seed": int(seed),
            "evaluator": evaluator_name,
            "num_total_shots": len(shots),
            "num_train_shots": len(train_shots),
            "num_val_shots": len(val_shots),
            "generations": opt_res.generations,
            "evaluations": opt_res.evaluations,
            "converged": opt_res.converged,
            "train_loss": opt_res.best_loss,
        },
        "fitted_params": opt_res.best_params,
        "validation_metrics": val_eval["validation_metrics"],
        "acceptance_criteria": val_eval["acceptance_criteria"],
        "passed": val_eval["passed"],
    }

    report_path = Path(out_report_path)
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2), encoding="utf-8")

    if out_params_path is not None:
        p_path = Path(out_params_path)
        p_path.parent.mkdir(parents=True, exist_ok=True)
        p_path.write_text(json.dumps(opt_res.best_params, indent=2), encoding="utf-8")

    return report


def generate_benchmark_corpus(
    true_params: Mapping[str, float] | None = None,
    sample_hz: float = DEFAULT_FPS,
    noise_std_m: float = 0.0,
    seed: int = 42,
) -> dict[str, Any]:
    """Generate a diverse 9-shot synthetic corpus exercising all 5 calibration parameters.

    Includes:
    - 3 rolling/sliding shots across the playfield (exercises playfield_mu & rolling_resistance)
    - 3 rubber bounce shots at low, medium, and high impact speeds (exercises rubber_e0 & rubber_k)
    - 3 flipper shots from left/right flippers (exercises flipper_force_scale & rubber_e0/k)
    """
    params = dict(DEFAULT_PARAMS)
    if true_params:
        params.update({k: float(v) for k, v in true_params.items()})

    r = BALL_RADIUS_M
    w = PLAYFIELD_WIDTH_M
    l = PLAYFIELD_LENGTH_M
    cx = 0.5 * w

    shot_defs: list[dict[str, Any]] = [
        # 1-3: Playfield friction & rolling resistance shots
        {
            "id": "roll_1",
            "kind": "rolling",
            "initial_pos": [0.10, 0.88, r],
            "initial_vel": [0.22, -0.15, 0.0],
            "initial_omega": [0.15 / r, 0.22 / r, 0.0],  # pure rolling
            "duration_s": 1.15,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        {
            "id": "slide_2",
            "kind": "rolling",
            "initial_pos": [0.20, 0.20, r],
            "initial_vel": [0.35, 2.45, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],  # sliding launch -> 5/7 rule
            "duration_s": 0.80,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        {
            "id": "slide_3",
            "kind": "rolling",
            "initial_pos": [0.38, 0.22, r],
            "initial_vel": [-0.30, 2.20, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.85,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        # 4-6: Multi-speed rubber bounce shots (low, medium, high speed)
        {
            "id": "bounce_low_4",
            "kind": "bounce",
            "initial_pos": [0.18, 0.60, r],
            "initial_vel": [-1.25, 0.45, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.70,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        {
            "id": "bounce_med_5",
            "kind": "bounce",
            "initial_pos": [0.32, 0.65, r],
            "initial_vel": [2.60, 0.80, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.70,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        {
            "id": "bounce_high_6",
            "kind": "bounce",
            "initial_pos": [0.25, 0.55, r],
            "initial_vel": [-4.40, 2.30, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.65,
            "sample_hz": sample_hz,
            "inputs": [],
        },
        # 7-9: Driven flipper shots from cradled resting position on flipper face
        {
            "id": "flipper_left_7",
            "kind": "flipper",
            "initial_pos": [cx - 0.036, 0.122, r],
            "initial_vel": [0.0, 0.0, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.60,
            "sample_hz": sample_hz,
            "inputs": [{"tick": 100, "time_us": 10000, "input": {"LeftFlipper": True}}],
        },
        {
            "id": "flipper_right_8",
            "kind": "flipper",
            "initial_pos": [cx + 0.036, 0.122, r],
            "initial_vel": [0.0, 0.0, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.60,
            "sample_hz": sample_hz,
            "inputs": [{"tick": 100, "time_us": 10000, "input": {"RightFlipper": True}}],
        },
        {
            "id": "flipper_left_late_9",
            "kind": "flipper",
            "initial_pos": [cx - 0.035, 0.122, r],
            "initial_vel": [0.0, 0.0, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.60,
            "sample_hz": sample_hz,
            "inputs": [{"tick": 120, "time_us": 12000, "input": {"LeftFlipper": True}}],
        },
    ]

    sim_out = simulate_shots({"seed": seed, "shots": shot_defs}, params)
    rng = np.random.Generator(np.random.PCG64(seed))

    corpus_shots: list[dict[str, Any]] = []
    for s_def, s_res in zip(shot_defs, sim_out["shots"]):
        samples = []
        for pt in s_res["samples"]:
            px, py, pz = pt["pos"]
            if noise_std_m > 0.0:
                px += float(rng.normal(0.0, noise_std_m))
                py += float(rng.normal(0.0, noise_std_m))
            samples.append(
                {
                    "t": pt["t"],
                    "pos": [px, py, pz],
                    "vel": list(pt["vel"]),
                }
            )
        entry = dict(s_def)
        entry["observed_samples"] = samples
        entry["switches"] = list(s_res.get("switches", []))
        corpus_shots.append(entry)

    return {
        "seed": seed,
        "reference_params": params,
        "shots": corpus_shots,
    }


def _parse_corners_arg(corners_str: str) -> list[list[float]]:
    parts = [float(x.strip()) for x in corners_str.split(",") if x.strip()]
    if len(parts) != 8:
        raise ValueError("--corners requires 8 comma-separated numbers: u0,v0,u1,v1,u2,v2,u3,v3")
    return [[parts[0], parts[1]], [parts[2], parts[3]], [parts[4], parts[5]], [parts[6], parts[7]]]


def _parse_roi_arg(roi_str: str) -> tuple[int, int, int, int]:
    parts = [int(x.strip()) for x in roi_str.split(",") if x.strip()]
    if len(parts) != 4:
        raise ValueError("--roi requires 4 comma-separated integers: x,y,w,h")
    return (parts[0], parts[1], parts[2], parts[3])


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Calibrate pinball physics parameters from 240fps video or shot corpus."
    )
    parser.add_argument("--video", type=str, default=None, help="Path to 240fps MP4/AVI capture.")
    parser.add_argument("--corpus", type=str, default=None, help="Path to JSON calibration corpus.")
    parser.add_argument("--cli-bin", type=str, default=None, help="Path to pinball-cli binary.")
    parser.add_argument("--table", type=str, default=None, help="Path to table.json package.")
    parser.add_argument(
        "--out-report",
        type=str,
        default="calibration_report.json",
        help="Output path for versioned JSON calibration report.",
    )
    parser.add_argument(
        "--out-params",
        type=str,
        default=None,
        help="Optional output path for fitted params.json.",
    )
    parser.add_argument(
        "--rubber-state",
        type=str,
        default="factory",
        help="Rubber wear metadata (e.g., new, factory, worn).",
    )
    parser.add_argument(
        "--wax-level",
        type=str,
        default="medium",
        help="Playfield wax condition metadata (e.g., fresh, medium, dry).",
    )
    parser.add_argument("--seed", type=int, default=42, help="Deterministic PRNG seed.")
    parser.add_argument("--fps", type=float, default=DEFAULT_FPS, help="Video capture frame rate.")
    parser.add_argument(
        "--corners",
        type=str,
        default=None,
        help="Manual corner pixels u0,v0,u1,v1,u2,v2,u3,v3 for [BL,BR,TR,TL].",
    )
    parser.add_argument(
        "--roi",
        type=str,
        default=None,
        help="Optional tracking pixel ROI x,y,w,h.",
    )
    parser.add_argument(
        "--val-fraction",
        type=float,
        default=0.3,
        help="Fraction of shots held out for validation.",
    )
    parser.add_argument(
        "--max-generations",
        type=int,
        default=55,
        help="Maximum CMA-ES generations.",
    )
    parser.add_argument("--max-evals", type=int, default=None, help="Optional evaluation budget.")
    parser.add_argument("--popsize", type=int, default=None, help="Optional CMA-ES population size.")
    parser.add_argument(
        "--slope-deg",
        type=float,
        default=DEFAULT_PARAMS["slope_deg"],
        help="Playfield slope in degrees (default 6.5).",
    )
    parser.add_argument(
        "--optimize-slope",
        action="store_true",
        help="Jointly optimize slope_deg instead of holding it fixed.",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    if args.video is None and args.corpus is None:
        parser.error("At least one of --video or --corpus is required.")

    corners = _parse_corners_arg(args.corners) if args.corners else None
    roi = _parse_roi_arg(args.roi) if args.roi else None

    report = run_calibration(
        video_path=args.video,
        corpus_path=args.corpus,
        cli_bin=args.cli_bin,
        table_path=args.table,
        out_report_path=args.out_report,
        rubber_state=args.rubber_state,
        wax_level=args.wax_level,
        seed=args.seed,
        fps=args.fps,
        corners_px=corners,
        roi=roi,
        val_fraction=args.val_fraction,
        max_generations=args.max_generations,
        max_evals=args.max_evals,
        popsize=args.popsize,
        slope_deg=args.slope_deg,
        optimize_slope=args.optimize_slope,
        out_params_path=args.out_params,
    )

    m = report["validation_metrics"]
    print(
        f"Calibration complete | passed={report['passed']} | "
        f"pos@0.5s={m['median_pos_error_0_5s_m']*1000:.2f} mm (<15 mm) | "
        f"max_vel_err={m['max_exit_velocity_error_pct']:.2f}% (<5%) | "
        f"rest_err={m['rubber_restitution_error']:.4f} (<0.05)"
    )
    print(f"Report saved to {args.out_report}")
    return 0 if report["passed"] else 2


if __name__ == "__main__":
    raise SystemExit(main())
