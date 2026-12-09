# Deterministic 10 kHz Pinball Simulator

**EN —** A deterministic, data-driven 3D pinball simulation engine written in Rust (`10 kHz` / `100 µs` fixed timestep, IEEE-754 `f64`), strictly separated from table data packages, rendering clients (Three.js/WebAssembly & Godot 4/C-FFI), and an automated 240 fps OpenCV + CMA-ES calibration pipeline.

**FR —** Moteur de simulation de flipper 3D déterministe à `10 kHz` (`dt = 100 µs`, arithmétique `f64`), piloté entièrement par données (`TablePackage`), avec séparation stricte matériel virtuel / règles de jeu, clients 3D Web (Three.js + WASM) et Godot 4 (GDExtension + FFI C99), et calibration automatique par vidéo `240 fps` (OpenCV + CMA-ES).

---

## Architecture

- **10 kHz Deterministic Physics (`pinball-core`)**: Fixed `100 µs` step (`tick: u64`, `time_us = tick * 100`), swept continuous collision detection (BVH + triangle meshes + dual-rail wireforms + rotating tapered-capsule flippers), 8-iteration sequential impulse solver with Coulomb friction, `5/7` slip-to-roll transition, velocity-dependent restitution $e(v_n) = e_0 / (1 + k |v_n|)$, rolling resistance, quadratic aerodynamic drag, 3D cabinet mass-spring & tilt pendulum, and 17 data-driven physical mechanism types.
- **Strict Virtual Hardware Boundary (`pinball-rules`)**: `RulesEngine` and `PinballMachine` never read ball positions/velocities directly; rules react exclusively to debounced `SwitchEvent`s and `InputEvent`s and emit `HardwareCommand`s (`CoilPulse`, `CoilHold`, `MotorMoveTo`, `LampSet`, `ShakerPulse`, etc.). Supports stacked modes, timers, draining/regenerating counters, state machines, light shows, multiball, video mode, workshop technique drills, and bit-exact `ReplayLog` playback.
- **3-Thread Native Runtime (`pinball-ffi`, `AR-1`)**: C99 ABI (`include/pinball_ffi.h`) with wait-free input ring buffer (`< 1 ms` latency), `10 kHz` simulation thread, double-buffered snapshot publication for `60..144+ Hz` presentation, audio/DOF (`HP-2`) ring buffer, plus Godot 4 GDExtension (`clients/godot`).
- **Browser Portable Core (`pinball-wasm`, `clients/web`)**: Zero-dependency `wasm32-unknown-unknown` C-ABI powering a Three.js procedural PBR workbench, pop-out backbox LCD (`?view=lcd`), WebAudio synthesizer, switch/coil/lamp service matrix, and interactive workshop drills.

| Crate / Directory | Role |
| --- | --- |
| `crates/pinball-schema` | Canonical SI coordinates (`f64`), `TablePackage`, `FrameSnapshot`, `ReplayLog`, `EvalTrajectory*` contracts |
| `crates/pinball-core` | `10 kHz` rigid-body physics, BVH swept CCD, virtual hardware, 17 mechanisms, cabinet tilt/shaker |
| `crates/pinball-rules` | Event-driven `RulesEngine`, `PinballMachine`, `WorkshopEvaluator`, headless `bot` soak runner, `scenarios` |
| `crates/pinball-ffi` | C99 `cdylib`/`rlib` + 3-thread lock-free runtime + DOF callback (`pinball_ffi.h`) |
| `crates/pinball-wasm` | `wasm32-unknown-unknown` C-ABI for browser clients (`docs/WASM_ABI.md`) |
| `crates/pinball-cli` | Headless CLI (`verify-physics`, `verify-techniques`, `bench-10khz`, `test-rules`, `run-bot`, `replay-check`, `eval-trajectory`) |
| `clients/web` | Three.js + Vite WebAssembly 3D workbench & pop-out LCD display |
| `clients/godot` | Godot 4.2+ desktop project & C++ GDExtension bridging `pinball_ffi.h` |
| `tools/calibration` | OpenCV `240 fps` ball tracker + CMA-ES optimizer + held-out validation |
| `tables/test-bench` | Canonical `0.51435 x 1.0668 m` calibration & technique-drill physics bench |
| `tables/showcase-reef` | *Coral Drift* — original public showcase table (`is_showcase: true`, `PI-3`) |

---

## Intellectual Property & Asset Policy (`PI-1 .. PI-4`)

See [`docs/IP_POLICY.md`](docs/IP_POLICY.md) for the full policy:
- **PI-1 (Zero Engine Coupling)**: All Rust crates (`crates/**`), client renderers (`clients/**`), and calibration tooling (`tools/**`) contain zero third-party machine names, assets, or table-specific hardcoded rules. Every layout, mechanism, lamp show, and rule is loaded dynamically from `TablePackage`.
- **PI-2 (No Protected Assets)**: Copyrighted artwork scans, 3D sculpture meshes, music, callouts, and proprietary ROM dumps must never be committed to public repositories.
- **PI-3 (Original Public Showcase)**: Public tests, previews, and benchmarks use original tables (`tables/showcase-reef`, `tables/test-bench`).
- **PI-4 (Licensing Gate)**: Any third-party themed distribution requires formal licensing agreements prior to art/audio integration.

---

## Build & Test Commands

### Workspace & CLI (Release)
```bash
# Run all Rust unit & integration tests in release mode
cargo test --workspace --release

# Build the headless CLI binary
cargo build --release -p pinball-cli
```

### `pinball-cli` Subcommands (All 7 Tools)
```bash
# 1. Quantitative physics verification (5/7 roll, e(v_n), 18 m/s CCD, flipper rise/EOS flex, bit-exact replay)
./target/release/pinball-cli verify-physics

# 2. Physical pinball technique validation using TablePackage geometry (10 techniques)
./target/release/pinball-cli verify-techniques --table tables/test-bench

# 3. 10 kHz 6-ball stress benchmark (< 2.0 ms per 144 Hz frame)
./target/release/pinball-cli bench-10khz --table tables/showcase-reef --seconds 2.0

# 4. Scripted switch/mode rules scenario runner
./target/release/pinball-cli test-rules --table tables/showcase-reef

# 5. Automated headless bot soak test (checks throughput, scores, zero tunnel escapes / NaNs)
./target/release/pinball-cli run-bot --table tables/showcase-reef --games 500 --seed 1

# 6. Bit-exact ReplayLog verification from clean PinballMachine instances
./target/release/pinball-cli replay-check --table tables/showcase-reef --seed 777

# 7. Headless trajectory evaluator (frozen ABI for tools/calibration)
./target/release/pinball-cli eval-trajectory \
  --table tables/test-bench \
  --params params.json \
  --shots shots.json \
  --out out.json
```
*(Pass any modular directory or single-file `bundle.json` / `table.json` to `--table <dir|file>`.)*

---

## Web 3D Client (Three.js + WebAssembly)

```bash
# 1. Build the wasm32 target (requires rustup target add wasm32-unknown-unknown)
cargo build -p pinball-wasm --target wasm32-unknown-unknown --release

# 2. Copy the compiled WASM module and table bundles into clients/web/public/
mkdir -p clients/web/public/wasm clients/web/public/tables/test-bench clients/web/public/tables/showcase-reef
cp target/wasm32-unknown-unknown/release/pinball_wasm.wasm clients/web/public/wasm/pinball_wasm.wasm
cp tables/test-bench/bundle.json clients/web/public/tables/test-bench/bundle.json
cp tables/showcase-reef/bundle.json clients/web/public/tables/showcase-reef/bundle.json

# 3. Install frontend dependencies and start Vite dev server (or production build)
cd clients/web
npm install
npm run dev      # http://localhost:5173 (COOP/COEP headers preconfigured; pop-out LCD at /?view=lcd)
npm run build    # outputs to clients/web/dist/
```

---

## Godot 4 Desktop Client (GDExtension + `pinball_ffi`)

```bash
# 1. Build the native C99 FFI shared library
cargo build -p pinball-ffi --release

# 2. Build the C++ GDExtension (Godot 4.2+, using local godot-cpp or auto-fetch)
cd clients/godot/gdextension
cmake -B build -DGODOT_CPP_DIR=/path/to/godot-cpp -DCMAKE_BUILD_TYPE=Release
# Or automatically fetch godot-cpp 4.2:
# cmake -B build -DPINBALL_FETCH_GODOT_CPP=ON -DCMAKE_BUILD_TYPE=Release
cmake --build build --parallel

# 3. Open clients/godot/project.godot in Godot 4.2+ and run scenes/main.tscn
```

---

## Automated Calibration Pipeline (`240 fps` OpenCV + CMA-ES)

```bash
# Run automated calibration test suite (homography < 1mm, synthetic 240fps tracking < 3mm, CMA-ES recovery)
python3 -m pytest tools/calibration/test_calibration.py -v

# Calibrate from a 240 fps smartphone capture against the Rust simulator
python3 tools/calibration/calibrate.py \
  --video captures/pinball_240fps.mp4 \
  --fps 240 \
  --cli-bin target/release/pinball-cli \
  --table tables/test-bench/table.json \
  --out-report reports/calibration_report.json \
  --out-params reports/fitted_params.json \
  --rubber-state new \
  --wax-level fresh \
  --seed 42
```

---

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — 3-thread execution model, canonical coordinates, `eval-trajectory` JSON ABI
- [`docs/TABLE_FORMAT.md`](docs/TABLE_FORMAT.md) — `TablePackage` schema (`schema_version = 1`), colliders, 17 mechanisms, rules, drills
- [`docs/WASM_ABI.md`](docs/WASM_ABI.md) — 14-function `wasm32` C-ABI specification
- [`docs/CALIBRATION.md`](docs/CALIBRATION.md) — `240 fps` capture protocol, `AC-1..AC-5`, held-out acceptance criteria
- [`docs/IP_POLICY.md`](docs/IP_POLICY.md) — Intellectual property & asset separation rules (`PI-1..PI-4`)
