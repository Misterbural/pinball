"""Automated pytest suite for pinball calibration pipeline (tracker, CMA-ES, CLI)."""

from __future__ import annotations

import json
import os
import stat
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest

from tools.calibration.calibrate import (
    compute_file_sha256,
    evaluate_validation_metrics,
    generate_benchmark_corpus,
    main as calibrate_main,
    run_calibration,
    split_train_val_shots,
)
from tools.calibration.optimizer import (
    CliTrajectoryEvaluator,
    PARAM_BOUNDS,
    PARAM_NAMES,
    optimize_parameters,
)
from tools.calibration.surrogate import (
    BALL_RADIUS_M,
    DEFAULT_PARAMS,
    PLAYFIELD_LENGTH_M,
    PLAYFIELD_WIDTH_M,
    SurrogateEvaluator,
    simulate_shots,
    simulate_single_shot,
)
from tools.calibration.tracker import (
    compute_homography,
    detect_fiducial_corners,
    generate_synthetic_video,
    pixel_to_playfield,
    playfield_to_pixel,
    segment_trajectories,
    track_ball_video,
)


def test_homography_accuracy_under_1mm(tmp_path: Path) -> None:
    """Homography reprojection accuracy on skewed perspective corners must be < 1 mm."""
    # Skewed trapezoid corners [BL, BR, TR, TL] inside 720x1280
    src_corners = np.array(
        [
            [64.0, 1212.0],
            [662.0, 1188.0],
            [578.0, 72.0],
            [138.0, 86.0],
        ],
        dtype=np.float64,
    )
    H = compute_homography(src_corners)
    assert H.shape == (3, 3)

    # Check dense 6x10 grid inside playfield
    xs = np.linspace(0.02, PLAYFIELD_WIDTH_M - 0.02, 6)
    ys = np.linspace(0.02, PLAYFIELD_LENGTH_M - 0.02, 10)
    grid_m = np.array([[x, y] for x in xs for y in ys], dtype=np.float64)

    pts_px = playfield_to_pixel(grid_m, H)
    recovered_m = pixel_to_playfield(pts_px, H)
    errors_m = np.linalg.norm(recovered_m - grid_m, axis=1)
    assert float(np.max(errors_m)) < 1e-4  # < 0.1 mm (target < 1 mm)

    # Verify fiducial auto-detection on a synthetic video also achieves < 1 mm corner accuracy
    shot = simulate_single_shot(
        {
            "id": "fid_test",
            "initial_pos": [0.25, 0.70, BALL_RADIUS_M],
            "initial_vel": [0.15, -0.3, 0.0],
            "initial_omega": [0.0, 0.0, 0.0],
            "duration_s": 0.12,
            "sample_hz": 240.0,
        },
        DEFAULT_PARAMS,
    )
    vid_path = tmp_path / "fiducials.mp4"
    meta = generate_synthetic_video(
        vid_path,
        [shot],
        width_px=720,
        height_px=1280,
        fps=240.0,
        perspective_skew=True,
        noise_std_px=0.5,
    )
    detected_corners = detect_fiducial_corners(vid_path)
    true_corners = np.asarray(meta["corners_px"], dtype=np.float64)
    corner_px_err = np.linalg.norm(detected_corners - true_corners, axis=1)
    assert float(np.max(corner_px_err)) < 1.0  # sub-pixel fiducial accuracy

    H_det = compute_homography(detected_corners)
    H_true = np.asarray(meta["homography"], dtype=np.float64)
    grid_px_true = playfield_to_pixel(grid_m, H_true)
    grid_m_det = pixel_to_playfield(grid_px_true, H_det)
    det_errors_m = np.linalg.norm(grid_m_det - grid_m, axis=1)
    assert float(np.max(det_errors_m)) < 0.001  # < 1.0 mm everywhere


@pytest.mark.parametrize("ext", [".mp4", ".avi"])
def test_synthetic_240fps_video_ball_tracking_under_3mm_rms(tmp_path: Path, ext: str) -> None:
    """OpenCV 240fps tracking on skewed noisy synthetic video must achieve < 3 mm RMS error."""
    gt_shots = [
        simulate_single_shot(
            {
                "id": "roll_arc",
                "initial_pos": [0.16, 0.85, BALL_RADIUS_M],
                "initial_vel": [0.35, -0.45, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.32,
                "sample_hz": 240.0,
            },
            DEFAULT_PARAMS,
        ),
        simulate_single_shot(
            {
                "id": "multi_bounce",
                "initial_pos": [0.26, 0.55, BALL_RADIUS_M],
                "initial_vel": [-2.85, 1.40, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.34,
                "sample_hz": 240.0,
            },
            DEFAULT_PARAMS,
        ),
    ]

    video_path = tmp_path / f"synth_240fps{ext}"
    generate_synthetic_video(
        video_path,
        gt_shots,
        width_px=540,
        height_px=960,
        fps=240.0,
        perspective_skew=True,
        noise_std_px=0.5,
        seed=7,
    )

    corners = detect_fiducial_corners(video_path)
    H = compute_homography(corners)
    tracked = track_ball_video(video_path, H, fps=240.0)
    segments = segment_trajectories(tracked)
    assert len(segments) == 2

    all_pos_errs: list[float] = []
    for gt, seg in zip(gt_shots, segments):
        gt_samples = gt["samples"]
        assert abs(len(seg) - len(gt_samples)) <= 1
        n = min(len(seg), len(gt_samples))
        for k in range(n):
            gx, gy = gt_samples[k]["pos"][0], gt_samples[k]["pos"][1]
            dx = seg[k].x - gx
            dy = seg[k].y - gy
            all_pos_errs.append(dx * dx + dy * dy)

    rms_m = float(np.sqrt(np.mean(all_pos_errs)))
    assert rms_m < 0.003, f"Expected RMS tracking error < 3.0 mm, got {rms_m*1000:.2f} mm"

    # Also test explicit ROI clamping works on single shot
    roi_shot = dict(gt_shots[0], samples=gt_shots[0]["samples"][:45])
    roi_vid = tmp_path / f"roi_check{ext}"
    generate_synthetic_video(
        roi_vid,
        [roi_shot],
        width_px=540,
        height_px=960,
        perspective_skew=False,
        noise_std_px=0.3,
    )
    H_rect = compute_homography(detect_fiducial_corners(roi_vid))
    roi_tracked = track_ball_video(roi_vid, H_rect, fps=240.0, roi=(25, 15, 490, 930))
    assert len(roi_tracked) >= len(roi_shot["samples"]) - 1


def test_cmaes_parameter_recovery_and_heldout_validation() -> None:
    """CMA-ES must recover physics params and satisfy all held-out realism thresholds."""
    true_params = {
        "slope_deg": 6.5,
        "playfield_mu": 0.21,
        "rolling_resistance": 0.0068,
        "rubber_e0": 0.81,
        "rubber_k": 0.22,
        "flipper_force_scale": 1.18,
    }
    corpus = generate_benchmark_corpus(
        true_params=true_params,
        sample_hz=240.0,
        noise_std_m=0.0004,
        seed=101,
    )
    train_shots, val_shots = split_train_val_shots(corpus["shots"], val_fraction=0.33, seed=42)
    assert len(train_shots) == 6
    assert len(val_shots) == 3

    train_payload = {
        "seed": 42,
        "shots": [
            {
                "id": s["id"],
                "initial_pos": s["initial_pos"],
                "initial_vel": s["initial_vel"],
                "initial_omega": s["initial_omega"],
                "duration_s": s["duration_s"],
                "sample_hz": s["sample_hz"],
                "inputs": s["inputs"],
            }
            for s in train_shots
        ],
    }

    evaluator = SurrogateEvaluator()
    res1 = optimize_parameters(
        observed_shots=train_shots,
        shots_payload=train_payload,
        evaluator=evaluator,
        seed=42,
        max_generations=22,
    )
    # Verify determinism with identical seed
    res2 = optimize_parameters(
        observed_shots=train_shots,
        shots_payload=train_payload,
        evaluator=evaluator,
        seed=42,
        max_generations=10,
        polish=False,
    )
    assert res1.history[:10] == res2.history[:10]

    # Verify parameter bounds respected
    for name in PARAM_NAMES:
        lo, hi = PARAM_BOUNDS[name]
        assert lo <= res1.best_params[name] <= hi

    # Verify close parameter recovery
    assert abs(res1.best_params["playfield_mu"] - true_params["playfield_mu"]) < 0.025
    assert abs(res1.best_params["rubber_e0"] - true_params["rubber_e0"]) < 0.04
    assert abs(res1.best_params["flipper_force_scale"] - true_params["flipper_force_scale"]) < 0.06

    # Evaluate on held-out validation corpus
    val_report = evaluate_validation_metrics(
        fitted_params=res1.best_params,
        val_shots=val_shots,
        evaluator=evaluator,
        seed=42,
        reference_params=true_params,
    )
    m = val_report["validation_metrics"]
    assert val_report["passed"] is True
    assert m["median_pos_error_0_5s_m"] < 0.015
    assert m["max_exit_velocity_error_pct"] < 5.0
    assert m["rubber_restitution_error"] < 0.05


def test_cli_end_to_end_corpus_and_video(tmp_path: Path) -> None:
    """Run calibrate.py end-to-end on both JSON corpus and 240fps synthetic MP4 video."""
    true_params = {
        "slope_deg": 6.5,
        "playfield_mu": 0.18,
        "rolling_resistance": 0.0045,
        "rubber_e0": 0.78,
        "rubber_k": 0.18,
        "flipper_force_scale": 1.12,
    }
    corpus = generate_benchmark_corpus(true_params=true_params, noise_std_m=0.0003, seed=77)
    corpus_path = tmp_path / "corpus.json"
    corpus_path.write_text(json.dumps(corpus), encoding="utf-8")

    report_path = tmp_path / "corpus_report.json"
    params_path = tmp_path / "fitted_params.json"
    exit_code = calibrate_main(
        [
            "--corpus",
            str(corpus_path),
            "--out-report",
            str(report_path),
            "--out-params",
            str(params_path),
            "--rubber-state",
            "new",
            "--wax-level",
            "fresh",
            "--seed",
            "42",
            "--max-generations",
            "20",
        ]
    )
    assert exit_code == 0
    report = json.loads(report_path.read_text(encoding="utf-8"))
    assert report["schema_version"] == 1
    assert report["passed"] is True
    assert report["machine_metadata"]["rubber_state"] == "new"
    assert report["machine_metadata"]["wax_level"] == "fresh"
    assert report["input_sources"]["corpus_sha256"] == compute_file_sha256(corpus_path)
    assert report["validation_metrics"]["median_pos_error_0_5s_m"] < 0.015
    assert report["validation_metrics"]["max_exit_velocity_error_pct"] < 5.0
    assert report["validation_metrics"]["rubber_restitution_error"] < 0.05
    assert params_path.exists()

    # Now test video-only end-to-end pipeline (4 synthetic shots rendered to 240fps MP4)
    vid_shots = [
        simulate_single_shot(
            {
                "id": "v_roll",
                "initial_pos": [0.14, 0.88, BALL_RADIUS_M],
                "initial_vel": [0.25, -0.50, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.55,
                "sample_hz": 240.0,
            },
            true_params,
        ),
        simulate_single_shot(
            {
                "id": "v_bounce_low",
                "initial_pos": [0.16, 0.64, BALL_RADIUS_M],
                "initial_vel": [-1.25, 0.45, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.55,
                "sample_hz": 240.0,
            },
            true_params,
        ),
        simulate_single_shot(
            {
                "id": "v_bounce_med",
                "initial_pos": [0.32, 0.62, BALL_RADIUS_M],
                "initial_vel": [2.45, 0.90, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.55,
                "sample_hz": 240.0,
            },
            true_params,
        ),
        simulate_single_shot(
            {
                "id": "v_bounce_high",
                "initial_pos": [0.24, 0.52, BALL_RADIUS_M],
                "initial_vel": [-3.80, 1.40, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.50,
                "sample_hz": 240.0,
            },
            true_params,
        ),
    ]
    video_path = tmp_path / "capture_240fps.mp4"
    generate_synthetic_video(
        video_path,
        vid_shots,
        width_px=640,
        height_px=1136,
        fps=240.0,
        perspective_skew=True,
        noise_std_px=0.4,
        seed=99,
    )
    vid_report_path = tmp_path / "video_report.json"
    vid_report = run_calibration(
        video_path=video_path,
        out_report_path=vid_report_path,
        rubber_state="factory",
        wax_level="medium",
        seed=42,
        max_generations=10,
    )
    assert vid_report["input_sources"]["mode"] == "video"
    assert vid_report["input_sources"]["video_sha256"] == compute_file_sha256(video_path)
    assert vid_report["passed"] is True
    assert vid_report["validation_metrics"]["median_pos_error_0_5s_m"] < 0.015
    assert vid_report["validation_metrics"]["max_exit_velocity_error_pct"] < 5.0
    assert vid_report["validation_metrics"]["rubber_restitution_error"] < 0.05


def test_external_pinball_cli_subprocess_contract(tmp_path: Path) -> None:
    """Verify CliTrajectoryEvaluator invokes the exact frozen `pinball-cli eval-trajectory` ABI."""
    table_path = tmp_path / "table.json"
    table_path.write_text(
        json.dumps({"schema_version": 1, "dimensions": {"width": PLAYFIELD_WIDTH_M, "length": PLAYFIELD_LENGTH_M}}),
        encoding="utf-8",
    )

    repo_root = Path(__file__).resolve().parents[2]
    surrogate_dir = repo_root / "tools" / "calibration"
    mock_cli = tmp_path / "pinball-cli"
    mock_cli.write_text(
        f"""#!{sys.executable}
import json, sys

sys.path.insert(0, {str(surrogate_dir)!r})
import surrogate as surr

args = sys.argv[1:]
assert args[0] == "eval-trajectory"
kv = {{args[i]: args[i + 1] for i in range(1, len(args), 2)}}
with open(kv["--table"], encoding="utf-8") as f:
    table_spec = json.load(f)
with open(kv["--params"], encoding="utf-8") as f:
    params = json.load(f)
with open(kv["--shots"], encoding="utf-8") as f:
    shots = json.load(f)
assert set(params.keys()) >= {{"slope_deg", "playfield_mu", "rolling_resistance", "rubber_e0", "rubber_k", "flipper_force_scale"}}
out = surr.simulate_shots(shots, params, table_spec=table_spec)
with open(kv["--out"], "w", encoding="utf-8") as f:
    json.dump(out, f)
""",
        encoding="utf-8",
    )
    os.chmod(mock_cli, os.stat(mock_cli).st_mode | stat.S_IEXEC)

    # Test direct CliTrajectoryEvaluator
    cli_eval = CliTrajectoryEvaluator(mock_cli, table_path)
    shots_payload = {
        "seed": 42,
        "shots": [
            {
                "id": "s1",
                "initial_pos": [0.25, 0.45, BALL_RADIUS_M],
                "initial_vel": [-1.8, 1.2, 0.0],
                "initial_omega": [0.0, 0.0, 0.0],
                "duration_s": 0.6,
                "sample_hz": 240,
                "inputs": [],
            }
        ],
    }
    out = cli_eval(DEFAULT_PARAMS, shots_payload)
    assert "shots" in out and len(out["shots"]) == 1
    assert out["shots"][0]["id"] == "s1"
    assert len(out["shots"][0]["samples"]) > 100
    assert "switches" in out["shots"][0]

    # Also test running calibrate.py CLI directly with --cli-bin and --table
    full_corpus = generate_benchmark_corpus(
        true_params={
            "slope_deg": 6.5,
            "playfield_mu": 0.16,
            "rolling_resistance": 0.004,
            "rubber_e0": 0.75,
            "rubber_k": 0.16,
            "flipper_force_scale": 1.05,
        },
        seed=55,
    )
    # Use a compact 4-shot subset for fast subprocess integration check
    compact_shots = [
        full_corpus["shots"][1],  # slide_2
        full_corpus["shots"][3],  # bounce_low_4
        full_corpus["shots"][4],  # bounce_med_5
        full_corpus["shots"][6],  # flipper_left_7
    ]
    corpus = {
        "seed": 55,
        "reference_params": full_corpus["reference_params"],
        "shots": compact_shots,
    }
    corpus_path = tmp_path / "cli_corpus.json"
    corpus_path.write_text(json.dumps(corpus), encoding="utf-8")
    report_path = tmp_path / "cli_report.json"

    proc = subprocess.run(
        [
            sys.executable,
            str(repo_root / "tools" / "calibration" / "calibrate.py"),
            "--corpus",
            str(corpus_path),
            "--cli-bin",
            str(mock_cli),
            "--table",
            str(table_path),
            "--out-report",
            str(report_path),
            "--max-generations",
            "10",
            "--popsize",
            "10",
            "--seed",
            "42",
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    assert "Calibration complete" in proc.stdout
    rep = json.loads(report_path.read_text(encoding="utf-8"))
    assert rep["optimization"]["evaluator"] == "pinball-cli"
    assert rep["passed"] is True
