# Table Package Format (`schema_version = 1`)

Every pinball machine simulated by the engine is represented purely as a data-driven `TablePackage` defined in `crates/pinball-schema/src/table.rs`.

## Versioning & Migration

- `CURRENT_SCHEMA_VERSION = 1`.
- Every `TablePackage` must declare `"schema_version": 1`.
- `TablePackage::from_json_str(s)` parses in memory (WASM-safe, zero filesystem access) and invokes `migrate_to_latest()`, which upgrades older supported versions or rejects `0` / unsupported future versions.

## File Layouts

`TablePackage::load_from_dir(dir)` (native targets only) supports both single-file bundles and modular directories:

1. **Single-file**: `table.json` or `bundle.json` containing the entire `TablePackage`.
2. **Modular directory**: `table.json` acts as a manifest referencing separate JSON files:
   - `geometry.json`: `{ "dimensions": ..., "materials": [...], "colliders": [...] }`
   - `mechanisms.json`: `[...]` or `{ "mechanisms": [...] }`
   - `wiring.json`: `{ "switches": [...], "coils": [...], "lamps": [...], "motors": [...], "shaker": ... }`
   - `rules.json`: `RulesDef` object or `{ "rules": ... }`

Example modular `table.json` manifest:

```json
{
  "schema_version": 1,
  "meta": {
    "id": "showcase_demo",
    "name": "Showcase Pinball",
    "version": "1.0.0",
    "is_showcase": true
  },
  "files": {
    "geometry": "geometry.json",
    "mechanisms": "mechanisms.json",
    "wiring": "wiring.json",
    "rules": "rules.json"
  }
}
```

## Coordinate System

- Playfield local frame in SI meters (`f64`):
  - `(0, 0, 0)` at bottom-left corner of the main playfield wood surface.
  - `+X` across width (`0.0 .. 0.51435`), `+Y` up toward backwall (`0.0 .. 1.0668`), `+Z` upward toward glass (`0.165`).
  - Shooter lane: `x in [0.470, 0.514]`.
- `Vec3` deserializes from either `{ "x": 0.1, "y": 0.2, "z": 0.0135 }` or `[0.1, 0.2, 0.0135]`.
- `Quat` deserializes from either `{ "x": 0.0, "y": 0.0, "z": 0.0, "w": 1.0 }` or `[0.0, 0.0, 0.0, 1.0]`.
- Optional `dimensions.height_map` models localized surface undulations (inserts, wear tracks) via row-major `heights_m` grid.

## Materials & Colliders

### `MaterialDef`
Defines contact restitution $e(v_n) = \frac{e_0}{1 + k |v_n|}$, Coulomb friction `mu`, angular dispersion `dispersion`, optional `rolling_resistance`, and `surface_kind`:
- `Wood | Rubber | Metal | Plastic | Glass | Wireform`

### `ColliderDef`
Each static collider references a `material_id`, optional `switch_id`, `is_sensor`, `visible`, `role`, `color_hint` (`[r, g, b, a]` in `0..1`), `layer_mask`, and tagged `shape` (`"type"`):
- `Plane` (`point`, `normal`, optional `bounds_min`/`bounds_max`)
- `Box` (`center`, `half_extents`, `rotation`)
- `Capsule` (`a`, `b`, `radius`)
- `Cylinder` (`base`, `axis`, `height`, `radius`)
- `Disk` (`center`, `normal`, `radius`, `thickness`)
- `TriangleMesh` (`vertices`, `indices`, `double_sided`)
- `WireformRail` (`path_a`, `path_b`, `wire_radius` — dual-wire contact)

## Mechanisms (`MechanismDef`, tagged by `"type"`)

All 17 physical mechanism types are simulated from physical causes (coils, springs, inertia, motors):
- `Flipper`: pivot, length, radii, rest/active angles, inertia, `max_torque`, `torque_curve`, return spring, damping, stop restitution/stiffness, EOS fraction, `hold_lock_max_s`
- `Slingshot`: 3 post vertices, `kick_dir`, deflection threshold, kick impulse, switch->coil delay
- `PopBumper`: center, radius, radial `impulse_min..impulse_max`, `dispersion_rad`
- `Kicker`: saucer / scoop / VUK / lane kicker with capture radius, hold time, 3D `eject_vel`
- `DropPost`: retractable inlane post with real `travel_speed_mps`
- `StandupTarget`: flex stiffness & impulse threshold
- `DropTarget`: falls on impulse threshold, reset via coil (`bank_id` grouping)
- `OpticalTarget`: beam segment (`beam_start`, `beam_end`), optional rotation speed
- `MotorizedTarget`: path/axis, `speed_mps`, `accel_mps2`, `jam_force_threshold`, low/high/hit switches
- `VerticalSpinner`: horizontal pivot axis, inertia, pivot friction
- `HorizontalSpinner`: spinning disc driven by tangential friction, `ticks_per_rev`
- `OneWayGate`: `allow_dir`, spring & inertia
- `Diverter`: inactive/active angles, transition time, coil
- `CaptiveBall`: `Lane` (`start`, `end`) or `Pendulum` (`anchor`, `length`, `swing_axis`, `max_angle_rad`)
- `Plunger`: spring constant `spring_k`, `max_pull_m`, tip mass, damping, noise std, optional auto-plunge coil
- `Trough`: capacity, drain capture AABB, eject pos/vel, eject coil, slot & jam switches
- `Magnet`: position, radius, `max_force`, `falloff_power`, coil

## Wiring (`WiringDef`)

- `switches`: `id`, `number`, `name`, `debounce_ms`, `latency_ms`, `normally_closed`
- `coils`: `id`, `number`, `name`, `pulse_ms`, `hold_pwm`, `max_force`, `min_off_ms`
- `lamps`: `id`, `number`, `name`, `pos`, `kind` (`Insert | Gi | Flasher | Accent`), `rise_ms`, `default_color`
- `motors`: `id`, `number`, `name`, `max_speed`, `max_force`
- `shaker`: optional `id`, `number`, `name`, `max_amplitude`, `frequency_hz`

## Rules, Drills & Scenarios (`RulesDef`)

- `general` & `presets`: default 1..5 balls, 1..4 players, ball save, extra balls, tilt warnings, match probability, plus Factory / Tournament overrides.
- `multipliers`: permanent/temporary multipliers with `excluded_modes` and `excluded_scoring_tags`.
- `switch_events`, `shots`, `sequences`: switch-to-event mappings, timed multi-switch shots, and ordered combos.
- `modes`: stacked modes with `priority`, `start_events`, `stop_events`, `block_events`, `timers`, `counters` (with optional `drain_per_sec` & `regen_per_sec`), `state_machines`, `rules` (`RuleCondition` -> `RuleAction`), `scoring`, and `light_shows`.
  - `RuleAction::Hardware` serializes as `{"type": "Hardware", "command": {"type": "...", ...}}` wrapping a tagged `HardwareCommand`.
- `multiballs`, `flip_lock`, `video_modes`, `wizard_requirements`: data-driven multiball, timed action-button flip-lock hold, flipper-controlled video mode, and wizard qualification rules.
- `workshop_drills`: guided technique drills (`Cradle`, `DeadFlip`, `PostPass`, `TapPass`, `LiveCatch`, `DropCatch`, `NudgePass`, `BackhandShot`) with spawn state and success criteria.
- `scenarios`: automated switch/input test scripts (`ScenarioStep`s + `ScenarioExpectations`) verified by `pinball-cli run-scenarios`.
