# WebAssembly C-ABI (`pinball-wasm`)

`crates/pinball-wasm` compiles to `wasm32-unknown-unknown` (`crate-type = ["cdylib", "rlib"]`) and exports a dependency-free C-ABI (no `wasm-bindgen` required) for browser clients such as Three.js + TypeScript.

## Type Mapping (`wasm32`)

| Rust Type | WASM Value Type | JavaScript Type |
| --- | --- | --- |
| `u32`, `i32`, `usize`, `*const u8`, `*mut u8` | `i32` | `number` |
| `u64` | `i64` | `BigInt` (`42n`) |
| `f64` | `f64` | `number` |

All string/JSON payloads are UTF-8 encoded without NUL terminators. Return values `>= 0` indicate success; negative `i32` values indicate an error whose message is available via `sim_last_error_ptr` / `sim_last_error_len`.

## Exported Functions

### Memory Management

- `wasm_alloc(size: usize) -> *mut u8`
  Allocates `size` bytes (8-byte aligned) in WASM linear memory. Returns `0` (`null`) if `size == 0` or allocation fails.
- `wasm_free(ptr: *mut u8, size: usize)`
  Frees a buffer previously returned by `wasm_alloc(size)` with the exact same `size`.

### Simulator Lifecycle

- `sim_create(seed: u64) -> u32`
  Creates a deterministic simulator instance with RNG seed `seed` (JS `BigInt`). Returns an opaque handle `>= 1`, or `0` on failure.
- `sim_destroy(handle: u32)`
  Destroys the simulator instance and frees its buffers.
- `sim_load_table_json(handle: u32, ptr: *const u8, len: usize) -> i32`
  Parses a complete `TablePackage` JSON string from `[ptr, ptr + len)` purely in memory (`TablePackage::from_json_str`). Returns `0` on success, `< 0` on error.
- `sim_start_game(handle: u32, num_players: u32, tournament: u32) -> i32`
  Starts a new game (`num_players` in `1..=4`, `tournament != 0` selects Tournament preset). Returns `0` on success.

### Stepping, Input & Commands

- `sim_push_input_json(handle: u32, ptr: *const u8, len: usize) -> i32`
  Pushes a JSON-encoded `InputEvent` into the simulation input queue.
  Examples:
  - `{"LeftFlipper":true}`
  - `{"RightFlipper":false}`
  - `{"ActionButton":true}`
  - `{"PlungerPull":0.75}`
  - `"PlungerRelease"`
  - `{"Nudge":{"fx":1.2,"fy":0.4}}`
  - `"Start"`, `"ExtraBall"`, `"ServiceKey"`
  - `{"VideoLeft":true}`, `{"VideoRight":false}`, `{"VideoFire":true}`
- `sim_step_us(handle: u32, dt_us: u64) -> i32`
  Advances fixed `100 µs` ticks up to `dt_us` microseconds (JS `BigInt`, e.g. `BigInt(Math.round(dtMs * 1000))`). Returns the number of ticks executed (`>= 0`), or `< 0` on error.
- `sim_command_json(handle: u32, ptr: *const u8, len: usize) -> i32`
  Executes a tagged `SimCommand` JSON payload (`{"type": "..."}`), optionally writing a JSON result (e.g. `ExportReplay`) into the output buffer (`sim_out_ptr` / `sim_out_len`).
  Examples:
  - `{"type":"PlaceBall","pos":{"x":0.25,"y":0.40,"z":0.0135},"vel":{"x":0,"y":-1.5,"z":0}}`
  - `{"type":"SetSlowMo","scale":0.25}`
  - `{"type":"SetPaused","paused":true}`
  - `{"type":"StartWorkshopDrill","drill_id":"drill_cradle"}`
  - `{"type":"ExportReplay"}`

### Snapshot & Output / Error Buffers

- `sim_get_snapshot_json(handle: u32, interp_alpha: f64) -> i32`
  Serializes an interpolated `FrameSnapshot` into the instance output buffer. Returns `0` on success, `< 0` on error.
- `sim_out_ptr(handle: u32) -> *const u8`
  Pointer in WASM linear memory to the latest output buffer (`FrameSnapshot` or `SimCommand` response).
- `sim_out_len(handle: u32) -> usize`
  Byte length of the latest output buffer.
- `sim_last_error_ptr(handle: u32) -> *const u8`
  Pointer to the UTF-8 error string from the last failed call (falls back to global error buffer if `handle` is invalid).
- `sim_last_error_len(handle: u32) -> usize`
  Byte length of the last error string.

> Note: `sim_out_ptr` and `sim_last_error_ptr` point into WASM-owned buffers valid until the next `sim_*` call on that handle (or `sim_destroy`). Always read the bytes synchronously before calling another WASM export that might grow `memory.buffer`.

## JavaScript Host Usage Pattern

```ts
const encoder = new TextEncoder();
const decoder = new TextDecoder();

function writeUtf8(exports: WebAssembly.Exports, str: string): [number, number] {
  const bytes = encoder.encode(str);
  const ptr = (exports.wasm_alloc as (n: number) => number)(bytes.length);
  new Uint8Array((exports.memory as WebAssembly.Memory).buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
}

function readOutString(exports: WebAssembly.Exports, handle: number): string {
  const ptr = (exports.sim_out_ptr as (h: number) => number)(handle);
  const len = (exports.sim_out_len as (h: number) => number)(handle);
  const view = new Uint8Array((exports.memory as WebAssembly.Memory).buffer, ptr, len);
  return decoder.decode(view);
}
```
