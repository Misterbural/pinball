#ifndef PINBALL_FFI_H
#define PINBALL_FFI_H

/*
 * Clean C99 ABI for the deterministic 10 kHz pinball simulation engine (AR-1, AR-3, HP-2).
 *
 * Coordinate convention (playfield local frame, SI units):
 *   +X: right across playfield width (0.0 .. width m)
 *   +Y: up playfield from drain toward backwall (0.0 .. length m)
 *   +Z: perpendicular upward from wood surface toward glass (m)
 *
 * Right-handed 3D client mapping (det = +1, Godot / Three.js):
 *   X_3d = px - W / 2
 *   Y_3d = pz
 *   Z_3d = L / 2 - py
 */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque simulator instance handle. */
typedef struct PinballHandle PinballHandle;

/** DirectOutput Framework (DOF) device classification (HP-2). */
typedef enum PinballDofDeviceKind {
    PINBALL_DOF_COIL = 0,
    PINBALL_DOF_FLASHER = 1,
    PINBALL_DOF_SHAKER = 2,
    PINBALL_DOF_MOTOR = 3,
    PINBALL_DOF_DROP_TARGET = 4
} PinballDofDeviceKind;

/** DirectOutput Framework hardware event emitted on coil/flasher/shaker state changes (HP-2). */
typedef struct PinballDofEvent {
    uint64_t tick;
    uint64_t time_us;
    uint32_t kind;        /**< PinballDofDeviceKind value. */
    uint16_t number;      /**< Logical output port number from table wiring. */
    uint8_t state;        /**< 0 = off, 1..255 = pulse/PWM/shaker drive level. */
    float intensity;      /**< Normalized drive level [0.0, 1.0+]. */
    uint32_t duration_ms; /**< Pulse duration in ms (0 for hold/off/continuous). */
    const char *id;       /**< NUL-terminated UTF-8 wiring ID (valid for callback duration). */
} PinballDofEvent;

/**
 * Callback invoked when DOF hardware outputs change state.
 * In synchronous mode (`pinball_step_us`), called on the stepping thread.
 * In 3-thread runtime mode (`pinball_runtime_start_10khz`), called on the dedicated DOF dispatch thread.
 */
typedef void (*PinballDofCallback)(const PinballDofEvent *event, void *user_data);

/* --------------------------------------------------------------------------
 * Lifecycle & Table Loading
 * -------------------------------------------------------------------------- */

/** Creates a new deterministic simulator handle with the given 64-bit PRNG seed. Returns NULL on failure. */
PinballHandle *pinball_create(uint64_t seed);

/** Destroys a simulator handle, stopping any active 10 kHz runtime threads first. Safe on NULL. */
void pinball_destroy(PinballHandle *handle);

/** Loads a complete TablePackage JSON string in memory. Returns 0 on success, < 0 on error. */
int32_t pinball_load_table_json(PinballHandle *handle, const char *table_json);

/** Loads a table directory (modular table.json + split files or bundle.json). Returns 0 on success, < 0 on error. */
int32_t pinball_load_table_dir(PinballHandle *handle, const char *dir_path);

/** Starts a new game (num_players in 1..=4, tournament preset flag). Returns 0 on success, < 0 on error. */
int32_t pinball_start_game(PinballHandle *handle, uint8_t num_players, bool tournament);

/* --------------------------------------------------------------------------
 * Synchronous Simulation Stepping, Input, Commands & Diagnostics
 * -------------------------------------------------------------------------- */

/** Pushes a JSON-encoded InputEvent (e.g. `{"LeftFlipper":true}`). Returns 0 on success, < 0 on error. */
int32_t pinball_push_input_json(PinballHandle *handle, const char *input_json);

/**
 * Steps the simulation by `dt_us` microseconds in fixed 100 us (10 kHz) ticks.
 * Returns the number of ticks executed (>= 0), or < 0 on error.
 */
int32_t pinball_step_us(PinballHandle *handle, uint64_t dt_us);

/**
 * Serializes an interpolated FrameSnapshot JSON string.
 * Returned pointer is owned by `handle` and valid until the next snapshot/destroy call on `handle`.
 * Returns NULL on error (see `pinball_last_error`).
 */
const char *pinball_get_snapshot_json(PinballHandle *handle, double interp_alpha);

/**
 * Executes a tagged SimCommand JSON payload (e.g. `{"type":"ExportReplay"}`).
 * Returned pointer is owned by `handle` and contains JSON (`"{}"` when no response payload).
 * Returns NULL on error (see `pinball_last_error`).
 */
const char *pinball_command_json(PinballHandle *handle, const char *command_json);

/**
 * Returns the latest NUL-terminated UTF-8 error message for `handle` (or calling thread if `handle` is NULL).
 * Returns `""` if no error has occurred.
 */
const char *pinball_last_error(const PinballHandle *handle);

/** Registers (or clears with NULL) the DirectOutput Framework event callback (HP-2). Returns 0 on success. */
int32_t pinball_set_dof_callback(
    PinballHandle *handle,
    PinballDofCallback callback,
    void *user_data
);

/* --------------------------------------------------------------------------
 * 3-Thread Real-Time 10 kHz Runtime (AR-1)
 * -------------------------------------------------------------------------- */

/**
 * Starts the 3-thread execution model:
 *   1. High-priority 10 kHz simulation thread polling a lock-free SPSC input ring buffer.
 *   2. Wait-free double/triple-buffered FrameSnapshot JSON publisher for the presentation thread.
 *   3. Lock-free SPSC AudioEvent and DOF ring buffers + dedicated DOF dispatch thread.
 * Returns 0 on success, < 0 on error.
 */
int32_t pinball_runtime_start_10khz(PinballHandle *handle);

/** Stops the 10 kHz simulation and DOF threads, flushing pending DOF events and joining cleanly. */
int32_t pinball_runtime_stop_10khz(PinballHandle *handle);

/**
 * Pushes a JSON-encoded InputEvent into the lock-free SPSC input ring buffer (< 1 ms latency).
 * Falls back to direct push if the 10 kHz runtime is not active. Returns 0 on success, < 0 on error.
 */
int32_t pinball_runtime_push_input_json(PinballHandle *handle, const char *input_json);

/**
 * Presentation-thread wait-free read of the latest published FrameSnapshot JSON string.
 * Returned pointer is valid until the next call to `pinball_runtime_latest_snapshot_json` or `pinball_destroy`.
 * Returns NULL on invalid handle.
 */
const char *pinball_runtime_latest_snapshot_json(PinballHandle *handle);

/**
 * Audio-thread lock-free drain of queued AudioEvent objects serialized as a JSON array (`[...]`).
 * Returns `"[]"` when empty. Returned pointer is valid until the next call to
 * `pinball_runtime_drain_audio_json` or `pinball_destroy`. Returns NULL on invalid handle.
 */
const char *pinball_runtime_drain_audio_json(PinballHandle *handle);

#ifdef __cplusplus
}
#endif

#endif /* PINBALL_FFI_H */
