# Architecture Overview

This workspace implements a deterministic, data-driven pinball simulator whose physics engine is completely decoupled from rendering, audio, and table-specific game rules.

## Design Principles

1. **Physics-First Determinism (PH-1 .. PH-3)**: Fixed `100 µs` timestep (`DT = 0.0001 s`, `10 kHz`), IEEE-754 `f64` arithmetic, integer simulation clock (`tick: u64`, `time_us = tick * 100`), explicit seed PRNG, bit-identical replays on a given platform.
2. **Strict Virtual Hardware Boundary (LM-1 .. LM-7)**: The rules engine never reads ball positions/velocities and never teleports or applies forces directly. Rules subscribe only to timestamped `SwitchEvent`s and emit `HardwareCommand`s (`CoilPulse`, `CoilHold`, `CoilRelease`, `MotorMoveTo`, `LampSet`, etc.).
3. **Zero Hardcoded Table Logic (PI-1)**: All geometry, materials, mechanisms, wiring, scoring, modes, light shows, drills, and test scenarios are loaded purely from `TablePackage`.
4. **Browser & Native Portability**: `pinball-schema`, `pinball-core`, and `pinball-rules` are pure Rust `std` crates without `std::time::Instant`, `std::thread`, OS-random crates, or unguarded `std::fs` calls, enabling identical execution natively and on `wasm32-unknown-unknown`.

## Three-Thread Execution Model (AR-1)

Native hosts run three decoupled execution loops communicating via lock-free single-producer/single-consumer (SPSC) ring buffers:

1. **Simulation Thread (`10 kHz`, high priority)**
   - Reads timestamped `InputEvent`s and `SimCommand`s directly (achieving `< 1 ms` input-to-physics latency).
   - Executes local hardware rules (flippers, slingshots, pop bumpers) at `10 kHz`.
   - Advances rigid-body ball physics (swept continuous collision detection, sequential impulse contact solver, spin/English, aerodynamic drag, cabinet mass-spring & tilt pendulum, mechanisms).
   - Emits `SwitchEvent`s to `RulesEngine`, receives `HardwareCommand`s, and publishes double-buffered / SPSC snapshots + `AudioEvent` batches.
2. **Presentation Thread (Display refresh rate: `60..144+ Hz` / VRR)**
   - Interpolates between the two latest physics states using `interp_alpha in [0.0, 1.0]` (positions via `lerp`, ball orientations via `Quat::slerp`).
   - Never blocks or mutates simulation state.
   - Browser/WASM hosts drive the same stepping cadence via `sim_step_us` + `sim_get_snapshot_json` on `requestAnimationFrame`.
3. **Audio Thread**
   - Consumes `AudioEvent`s (`Impact`, `Roll`, `Mechanism`, `Coil`, `Switch`, `Cue`) lock-free.
   - Scales impact volume/timbre by impulse magnitude and synthesizes continuous rolling audio from ball speed and `SurfaceKind`.

## Crate & Component Graph

```mermaid
flowchart TD
    SCHEMA["pinball-schema<br/>(math, table, hardware, state, replay)"]
    CORE["pinball-core<br/>(10 kHz physics + virtual hardware)"]
    RULES["pinball-rules<br/>(events, stacked modes, shots, light shows)"]
    FFI["pinball-ffi<br/>(cdylib/rlib C-ABI for Godot/native)"]
    WASM["pinball-wasm<br/>(cdylib C-ABI for Web/Three.js)"]
    CLI["pinball-cli<br/>(eval-trajectory, run-scenarios, bot-test, replay)"]
    GODOT["clients/godot<br/>(Godot 4 renderer)"]
    WEB["clients/web<br/>(Three.js + TypeScript)"]
    CAL["tools/calibration<br/>(OpenCV tracker + CMA-ES)"]

    SCHEMA --> CORE
    SCHEMA --> RULES
    CORE --> RULES
    SCHEMA --> FFI
    CORE --> FFI
    RULES --> FFI
    SCHEMA --> WASM
    CORE --> WASM
    RULES --> WASM
    SCHEMA --> CLI
    CORE --> CLI
    RULES --> CLI
    FFI --> GODOT
    WASM --> WEB
    CLI --> CAL
```

## Canonical Coordinates & Physical Constants

- **Units**: SI (`f64`) everywhere — meters (`m`), kilograms (`kg`), seconds (`s`), radians (`rad`).
- **Playfield Local Frame**:
  - Origin `(0, 0, 0)` = bottom-left corner of main playfield wood surface.
  - `+X` = right across width (`0.0 .. 0.51435 m`, Stern standard `20.25"` ; shooter lane `x in [0.470, 0.514]`).
  - `+Y` = up the playfield from drain (`0.0`) toward backwall (`1.0668 m`, Stern `42"`).
  - `+Z` = perpendicular upward from wood surface toward glass (`z = 0.0` wood, ball rest center `z = 0.0135 m`, glass `z = 0.165 m`).
  - Gravity vector for pitch `theta` (default `6.5°`): `(0, -9.80665 * sin(theta), -9.80665 * cos(theta))`.
- **Right-Handed 3D Client Mapping (`det = +1`)**:
  - `X_3d = px - W / 2`
  - `Y_3d = pz`
  - `Z_3d = L / 2 - py`
- **Ball Constants**:
  - Diameter = `0.027 m`, Radius = `0.0135 m`, Mass = `0.080 kg`, Moment of inertia `I = 0.4 * m * r^2 = 5.832e-6 kg·m^2`.
  - Aerodynamic drag: air density `rho = 1.225 kg/m^3`, drag coefficient `Cd = 0.47`.

## Frozen `pinball-cli eval-trajectory` JSON Contract

Used by the automated calibration pipeline (`tools/calibration`) to evaluate candidate physics parameters headlessly:

```bash
pinball-cli eval-trajectory \
  --table <table.json|dir> \
  --params <params.json> \
  --shots <shots.json> \
  --out <out.json>
```

### `params.json` (`CalibrationParams`)

```json
{
  "slope_deg": 6.5,
  "playfield_mu": 0.14,
  "rolling_resistance": 0.003,
  "rubber_e0": 0.72,
  "rubber_k": 0.14,
  "flipper_force_scale": 1.0
}
```

### `shots.json` (`EvalTrajectoryRequest`)

```json
{
  "seed": 42,
  "shots": [
    {
      "id": "s1",
      "initial_pos": [0.25, 0.30, 0.0135],
      "initial_vel": [0.5, 2.4, 0.0],
      "initial_omega": [0.0, 0.0, 0.0],
      "duration_s": 0.8,
      "sample_hz": 240,
      "inputs": []
    }
  ]
}
```

### `out.json` (`EvalTrajectoryResult`)

```json
{
  "shots": [
    {
      "id": "s1",
      "samples": [
        { "t": 0.0, "pos": [0.25, 0.30, 0.0135], "vel": [0.5, 2.4, 0.0] }
      ],
      "switches": [
        { "t_us": 10000, "switch_id": "sw_standup_1" }
      ]
    }
  ]
}
```
