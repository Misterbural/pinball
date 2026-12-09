# Calibration & Realism Validation Guide

This document describes the physical data acquisition, 240 fps video tracking, CMA-ES parameter calibration pipeline, and quantitative realism acceptance criteria for the pinball simulator (`tools/calibration/`).

---

## 1. Canonical Playfield Coordinate System & Constants

All calibration tools and simulator interfaces operate strictly in SI units (`m`, `kg`, `s`, `rad`):

| Constant | Value | Notes |
| --- | --- | --- |
| Playfield width (`W`) | `0.51435 m` (20.25") | Stern standard playfield width |
| Playfield length (`L`) | `1.06680 m` (42.00") | Drain bottom edge to backwall |
| Origin | `(0.0, 0.0, 0.0)` | Bottom-left corner of main playfield wood surface |
| Axes | `+X` right, `+Y` up toward backwall, `+Z` up toward glass | Right-handed playfield local frame |
| Default slope (`theta`) | `6.5°` (adjustable `6.0°–7.5°`) | Gravity `(0, -9.80665 * sin(theta), -9.80665 * cos(theta))` |
| Ball diameter / radius | `0.027 m` / `0.0135 m` (1-1/16") | Resting center `z = 0.0135 m` |
| Ball mass / inertia | `0.080 kg` / `5.832e-6 kg·m²` | Solid steel sphere (`I = 2/5 m r²`) |

---

## 2. Geometry Acquisition & Versioning (`AC-1` .. `AC-5`)

Calibration proceeds in two stages: first on generic test-bench mechanics (ball, playfield wood, rubber posts, single flipper), then on the target machine table package.

- **AC-1 (Parts & Manual)**: Reference Stern parts catalog and manual for coil part numbers, rubber ring durometer/sizes, post diameters, and standard lane widths.
- **AC-2 (Machine Measurements)**: Rectified overhead playfield photography combined with digital caliper measurements of critical elements (flipper pivots/lengths, slingshot posts, inlane/outlane guides, ramp entry lips).
- **AC-3 (3D Scanning)**: Photogrammetry or LiDAR scan of elevated ramps, wireforms, upper mini-playfields, and sculpted toys, decimated into simplified collision meshes.
- **AC-4 (Geometric Tolerance)**:
  - `± 0.5 mm` on critical contact points (flippers, slingshot posts, ramp entry lips).
  - `± 2.0 mm` on general decorative rails and outer walls.
- **AC-5 (Parameter Provenance & Versioning)**: Every fitted parameter set is stored in a versioned JSON report (`schema_version: 1`) containing:
  - UTC timestamp (`timestamp_utc`)
  - SHA-256 checksums of the source video, shot corpus, and table package
  - Machine condition metadata (`rubber_state`, `wax_level`, `slope_deg`)
  - Optimization provenance (algorithm, PRNG seed, train/validation split counts, train loss)
  - Held-out validation metrics and boolean pass/fail acceptance flags.

---

## 3. Dynamic Measurements Reference Table

| Measurement | Acquisition Method | Deduced Parameters |
| --- | --- | --- |
| Ball mass & diameter | Precision scale, digital calipers | `m`, `r` (`0.080 kg`, `0.0135 m`) |
| Playfield slope | Digital inclinometer on playfield wood | `slope_deg` (`theta`, nominal `6.5°`) |
| Rubber restitution | Known drop heights / multi-speed bounces at `240–1000 fps` | `rubber_e0`, `rubber_k` in `e(v_n) = e0 / (1 + k |v_n|)` |
| Free-rolling deceleration | Rolling and sliding launches across flat playfield zones | `playfield_mu`, `rolling_resistance` (`c_rr`), aero drag |
| Flipper kinematics | High-speed video (`240–1000 fps`), unloaded and cradling ball | `flipper_force_scale`, coil force curve, rise time |
| Exit velocity | Full shots from cradle measured over first `20 cm` | End-to-end flipper validation (`± 5%`) |
| Slingshots & pop bumpers | High-speed video across multiple entry angles | Impulse magnitude & angular dispersion |
| Manual plunger | Pull stroke distance vs shooter lane exit speed | Plunger spring stiffness `k_spring` |

---

## 4. 240 fps Smartphone Capture Protocol

A modern smartphone capable of `240 fps` slow-motion capture (`720x1280` or `1080x1920`) is sufficient for end-to-end trajectory calibration.

### Camera Setup & Lighting
1. **Rigid Mounting**: Mount the phone on a tripod/boom looking down at the full playfield from a fixed position above the glass. Avoid handheld recording so the homography stays constant across all shots.
2. **Glass & Glare**: Remove the playfield glass if safe/permitted, or use anti-glare positioning and diffuse overhead room lighting to avoid bright specular reflections that mimic the chrome steel ball.
3. **Shutter & Exposure**: Lock exposure and use a fast shutter speed (`<= 1/1000 s`) so fast flipper shots (`4–6 m/s`) produce crisp circular silhouettes without severe motion blur.
4. **Corner Calibration Fiducials**: Place 4 high-contrast corner fiducial markers at the exact canonical playfield corners in counter-clockwise order:
   1. Bottom-left `(0.0, 0.0)`
   2. Bottom-right `(0.51435, 0.0)`
   3. Top-right `(0.51435, 1.06680)`
   4. Top-left `(0.0, 1.06680)`
   *(Color-coded synthetic videos use Red/Green/Blue/Yellow circular targets for automatic subpixel detection via `detect_fiducial_corners`; real machine captures can supply manual pixel coordinates via `--corners`.)*

### Recommended Shot Corpus
Record at least 6–9 distinct shots spanning all physical regimes before running calibration:
1. **Playfield friction & rolling** (2–3 shots): slow downward rolls and medium-speed sliding launches to separate `playfield_mu` (5/7 slip-to-roll transition) from `rolling_resistance`.
2. **Multi-speed rubber bounces** (3 shots): low (`~1.2 m/s`), medium (`~2.5 m/s`), and high (`~4.5 m/s`) impacts against side rails/rubber posts to separate `rubber_e0` from velocity-damping `rubber_k`.
3. **Flipper shots** (2–3 shots): cradled or rolling balls struck with timed flipper activations to calibrate `flipper_force_scale`.

---

## 5. Calibration Pipeline (`AC-5` Steps 1–6) & Acceptance Criteria

The pipeline in `tools/calibration/` implements the 6-step AC-5 workflow:

1. **Capture**: Record 240 fps video (`tracker.generate_synthetic_video` for automated testing or real smartphone capture).
2. **Vision Tracking (`tracker.py`)**:
   - Compute `3x3` projective homography (`compute_homography`) mapping pixels `(u, v)` to playfield `(x, y)` meters (`< 1 mm` geometric error).
   - Detect the chrome steel ball frame-by-frame (`track_ball_video`) using temporal median background subtraction, saturation filtering, geometric silhouette subpixel centroiding, and a bounce-aware Kalman + segmented RTS smoother returning `(t, x, y, vx, vy)`.
3. **Headless Simulation (`surrogate.py` / `pinball-cli`)**: Replay initial states and timestamped inputs deterministically without rendering.
4. **Trajectory Discrepancy (`optimizer.py`)**: Measure combined position MSE, velocity MSE, and switch timestamp error across the training split.
5. **CMA-ES Optimization (`optimizer.py`)**: Optimize `(playfield_mu, rolling_resistance, rubber_e0, rubber_k, flipper_force_scale)` (with optional `slope_deg`) using deterministic pure-NumPy CMA-ES (full covariance matrix adaptation, step-size control, `np.random.Generator` seeding, box constraints).
6. **Held-Out Validation (`calibrate.py`)**: Evaluate fitted parameters on held-out validation shots never seen during optimization against quantitative thresholds:

| Acceptance Criterion | Threshold |
| --- | --- |
| Median position error at `t = 0.5 s` | `< 0.015 m` (`15 mm`) |
| Exit velocity error | `< 5.0 %` |
| Rubber restitution error | `< 0.05` |

---

## 6. CLI Usage & `pinball-cli eval-trajectory` Contract

### Running Calibration on a Corpus JSON (Built-in Surrogate)
```bash
python3 tools/calibration/calibrate.py \
  --corpus path/to/corpus.json \
  --out-report reports/calibration_report.json \
  --out-params reports/fitted_params.json \
  --rubber-state new \
  --wax-level fresh \
  --seed 42
```

### Running Calibration on a 240 fps Video
```bash
python3 tools/calibration/calibrate.py \
  --video captures/pinball_240fps.mp4 \
  --fps 240 \
  --corners 68,1205,658,1192,582,74,132,82 \
  --out-report reports/video_calibration.json \
  --rubber-state factory \
  --wax-level medium
```
*(Omit `--corners` when using color-coded calibration fiducials produced by `generate_synthetic_video`.)*

### Running Calibration Against `pinball-cli`
When `--cli-bin` and `--table` are specified, CMA-ES and validation invoke the external deterministic Rust simulator:
```bash
python3 tools/calibration/calibrate.py \
  --corpus path/to/corpus.json \
  --cli-bin target/release/pinball-cli \
  --table tables/showcase/table.json \
  --out-report reports/cli_calibration.json
```

Exact subprocess ABI invoked per evaluation:
```bash
pinball-cli eval-trajectory --table <table.json> --params <params.json> --shots <shots.json> --out <out.json>
```
- `params.json`: `{"slope_deg": 6.5, "playfield_mu": 0.14, "rolling_resistance": 0.003, "rubber_e0": 0.72, "rubber_k": 0.14, "flipper_force_scale": 1.0}`
- `shots.json`: `{"seed": 42, "shots": [{"id": "s1", "initial_pos": [x,y,z], "initial_vel": [vx,vy,vz], "initial_omega": [0,0,0], "duration_s": 0.8, "sample_hz": 240, "inputs": []}]}`
- `out.json`: `{"shots": [{"id": "s1", "samples": [{"t": 0.0, "pos": [x,y,z], "vel": [vx,vy,vz]}], "switches": [{"t_us": 10000, "switch_id": "sw_..."}]}]}`

### Automated Verification
```bash
python3 -m pytest tools/calibration/test_calibration.py -v
```
