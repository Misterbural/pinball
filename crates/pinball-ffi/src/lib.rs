pub mod runtime;

use core::cell::RefCell;
use core::ffi::{c_char, c_void, CStr};
use pinball_rules::PinballMachine;
use pinball_schema::{
    Dimensions, InputEvent, MachineTuning, SimCommand, TableMeta, TablePackage,
    CURRENT_SCHEMA_VERSION, DT_MICROSECONDS,
};
use runtime::{
    CommandReply, DofEventRecord, DofSink, DofTracker, PinballRuntime, RuntimeMsg,
};
use std::ffi::CString;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

pub use runtime::{PinballDofCallback, PinballDofDeviceKind, PinballDofEvent};

thread_local! {
    static TLS_ERROR_CSTR: RefCell<CString> = RefCell::new(CString::new("").unwrap());
}

fn sanitize_cstring(msg: &str) -> CString {
    if !msg.as_bytes().contains(&0) {
        if let Ok(cs) = CString::new(msg) {
            return cs;
        }
    }
    let clean: String = msg.chars().map(|c| if c == '\0' { ' ' } else { c }).collect();
    CString::new(clean).unwrap_or_else(|_| CString::new("error").unwrap())
}

fn set_tls_error(msg: &str) {
    let cs = sanitize_cstring(msg);
    TLS_ERROR_CSTR.with(|cell| {
        *cell.borrow_mut() = cs;
    });
}

struct SyncState {
    machine: Option<PinballMachine>,
    dof_tracker: DofTracker,
    dof_scratch: Vec<DofEventRecord>,
    snap_out_buf: Vec<u8>,
    cmd_out_buf: Vec<u8>,
}

/// Opaque simulator handle exposed over the C99 FFI (`AR-3`).
pub struct PinballHandle {
    sync: Mutex<SyncState>,
    runtime: RwLock<Option<PinballRuntime>>,
    dof_sink: Arc<DofSink>,
    last_error: Mutex<String>,
    rt_snap_out_buf: Mutex<Vec<u8>>,
    rt_audio_out_buf: Mutex<Vec<u8>>,
}

impl PinballHandle {
    fn set_error(&self, msg: impl Into<String>) {
        let s = msg.into();
        set_tls_error(&s);
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = s;
        }
    }

    fn clear_error(&self) {
        set_tls_error("");
        if let Ok(mut guard) = self.last_error.lock() {
            guard.clear();
        }
    }
}

fn empty_table() -> TablePackage {
    TablePackage {
        schema_version: CURRENT_SCHEMA_VERSION,
        meta: TableMeta {
            id: "unloaded".to_string(),
            name: "Unloaded Table".to_string(),
            version: "0.1.0".to_string(),
            description: String::new(),
            is_showcase: false,
            author: String::new(),
            reference_code_version: String::new(),
            legal_notice: String::new(),
        },
        dimensions: Dimensions::default(),
        materials: Vec::new(),
        colliders: Vec::new(),
        mechanisms: Vec::new(),
        wiring: Default::default(),
        rules: Default::default(),
        calibration: None,
        assets: None,
    }
}

unsafe fn read_cstr<'a>(ptr: *const c_char, name: &str) -> Result<&'a str, String> {
    if ptr.is_null() {
        return Err(format!("null pointer passed for {name}"));
    }
    CStr::from_ptr(ptr)
        .to_str()
        .map_err(|e| format!("invalid UTF-8 in {name}: {e}"))
}

fn stop_runtime_into_sync(h: &PinballHandle) -> Result<(), String> {
    let mut rt_guard = h
        .runtime
        .write()
        .map_err(|_| "runtime lock poisoned".to_string())?;
    if let Some(rt) = rt_guard.take() {
        let machine = rt.stop()?;
        let mut sync_guard = h
            .sync
            .lock()
            .map_err(|_| "sync state lock poisoned".to_string())?;
        sync_guard.dof_tracker.sync_layout(&machine);
        sync_guard.machine = Some(machine);
    }
    Ok(())
}

/// Creates a new deterministic simulator handle with the given 64-bit PRNG seed.
#[no_mangle]
pub extern "C" fn pinball_create(seed: u64) -> *mut PinballHandle {
    let table = empty_table();
    let machine = PinballMachine::new(table, seed, MachineTuning::default());
    let mut dof_tracker = DofTracker::default();
    dof_tracker.sync_layout(&machine);
    set_tls_error("");
    Box::into_raw(Box::new(PinballHandle {
        sync: Mutex::new(SyncState {
            machine: Some(machine),
            dof_tracker,
            dof_scratch: Vec::with_capacity(16),
            snap_out_buf: b"{}\0".to_vec(),
            cmd_out_buf: b"{}\0".to_vec(),
        }),
        runtime: RwLock::new(None),
        dof_sink: Arc::new(DofSink::default()),
        last_error: Mutex::new(String::new()),
        rt_snap_out_buf: Mutex::new(Vec::with_capacity(8192)),
        rt_audio_out_buf: Mutex::new(Vec::with_capacity(2048)),
    }))
}

/// Destroys a simulator handle, stopping any active 10 kHz runtime threads first.
///
/// # Safety
/// `handle` must be null or a pointer previously returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_destroy(handle: *mut PinballHandle) {
    if handle.is_null() {
        return;
    }
    let h = Box::from_raw(handle);
    let _ = stop_runtime_into_sync(&h);
    drop(h);
}

fn install_table(h: &PinballHandle, table: TablePackage) -> Result<(), String> {
    table.validate().map_err(|e| e.to_string())?;
    stop_runtime_into_sync(h)?;
    let mut sync = h
        .sync
        .lock()
        .map_err(|_| "sync state lock poisoned".to_string())?;
    let (seed, tuning) = sync
        .machine
        .as_ref()
        .map_or((42, MachineTuning::default()), |m| {
            (m.world().seed(), m.world().tuning())
        });
    let machine = PinballMachine::new(table, seed, tuning);
    sync.dof_tracker.sync_layout(&machine);
    sync.machine = Some(machine);
    Ok(())
}

/// Loads a complete `TablePackage` JSON string into the simulator handle.
///
/// # Safety
/// `handle` must be valid and `table_json` must be a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn pinball_load_table_json(
    handle: *mut PinballHandle,
    table_json: *const c_char,
) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_load_table_json");
        return -1;
    }
    let h = &*handle;
    let json = match read_cstr(table_json, "table_json") {
        Ok(s) => s,
        Err(err) => {
            h.set_error(err);
            return -2;
        }
    };
    let table = match TablePackage::from_json_str(json) {
        Ok(t) => t,
        Err(err) => {
            h.set_error(err.to_string());
            return -3;
        }
    };
    if let Err(err) = install_table(h, table) {
        h.set_error(err);
        return -4;
    }
    h.clear_error();
    0
}

/// Loads a table directory (modular `table.json` + split files or `bundle.json`).
///
/// # Safety
/// `handle` must be valid and `dir_path` must be a valid NUL-terminated UTF-8 path string.
#[no_mangle]
pub unsafe extern "C" fn pinball_load_table_dir(
    handle: *mut PinballHandle,
    dir_path: *const c_char,
) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_load_table_dir");
        return -1;
    }
    let h = &*handle;
    let path_str = match read_cstr(dir_path, "dir_path") {
        Ok(s) => s,
        Err(err) => {
            h.set_error(err);
            return -2;
        }
    };
    let table = match TablePackage::load_from_dir(Path::new(path_str)) {
        Ok(t) => t,
        Err(err) => {
            h.set_error(err.to_string());
            return -3;
        }
    };
    if let Err(err) = install_table(h, table) {
        h.set_error(err);
        return -4;
    }
    h.clear_error();
    0
}

/// Starts a new game (`num_players` clamped to `1..=4`).
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_start_game(
    handle: *mut PinballHandle,
    num_players: u8,
    tournament: bool,
) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_start_game");
        return -1;
    }
    let h = &*handle;
    let players = num_players.clamp(1, 4);

    if let Ok(rt_guard) = h.runtime.read() {
        if let Some(rt) = rt_guard.as_ref() {
            return match rt.push_msg(RuntimeMsg::StartGame {
                num_players: players,
                tournament,
            }) {
                Ok(()) => {
                    h.clear_error();
                    0
                }
                Err(err) => {
                    h.set_error(err);
                    -2
                }
            };
        }
    }

    let dof_events = {
        let Ok(mut sync) = h.sync.lock() else {
            h.set_error("sync state lock poisoned");
            return -1;
        };
        let sync_ref = &mut *sync;
        let Some(machine) = sync_ref.machine.as_mut() else {
            h.set_error("simulator machine missing");
            return -2;
        };
        machine.start_game(players, tournament);
        sync_ref.dof_tracker.sync_layout(machine);
        sync_ref.dof_scratch.clear();
        if h.dof_sink.has_callback() {
            let scratch = &mut sync_ref.dof_scratch;
            sync_ref.dof_tracker.poll(machine, |ev| scratch.push(ev));
        }
        core::mem::take(&mut sync_ref.dof_scratch)
    };
    h.dof_sink.dispatch_slice(&dof_events);
    if let Ok(mut sync) = h.sync.lock() {
        sync.dof_scratch = dof_events;
        sync.dof_scratch.clear();
    }
    h.clear_error();
    0
}

/// Pushes a JSON-encoded `InputEvent` into the simulation.
///
/// # Safety
/// `handle` must be valid and `input_json` must be a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn pinball_push_input_json(
    handle: *mut PinballHandle,
    input_json: *const c_char,
) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_push_input_json");
        return -1;
    }
    let h = &*handle;
    let json = match read_cstr(input_json, "input_json") {
        Ok(s) => s,
        Err(err) => {
            h.set_error(err);
            return -2;
        }
    };
    let ev: InputEvent = match serde_json::from_str(json) {
        Ok(v) => v,
        Err(err) => {
            h.set_error(format!("invalid InputEvent JSON: {err}"));
            return -3;
        }
    };

    if let Ok(rt_guard) = h.runtime.read() {
        if let Some(rt) = rt_guard.as_ref() {
            return match rt.push_msg(RuntimeMsg::Input(ev)) {
                Ok(()) => {
                    h.clear_error();
                    0
                }
                Err(err) => {
                    h.set_error(err);
                    -4
                }
            };
        }
    }

    let Ok(mut sync) = h.sync.lock() else {
        h.set_error("sync state lock poisoned");
        return -1;
    };
    let Some(machine) = sync.machine.as_mut() else {
        h.set_error("simulator machine missing");
        return -4;
    };
    machine.push_input(ev);
    h.clear_error();
    0
}

/// Steps the simulation synchronously by `dt_us` microseconds in fixed 100 us (10 kHz) ticks.
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_step_us(handle: *mut PinballHandle, dt_us: u64) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_step_us");
        return -1;
    }
    let h = &*handle;
    if let Ok(rt_guard) = h.runtime.read() {
        if rt_guard.is_some() {
            h.set_error("cannot call pinball_step_us while 10 kHz runtime is active");
            return -4;
        }
    }

    let has_dof = h.dof_sink.has_callback();
    let (ticks_executed, dof_events) = {
        let Ok(mut sync) = h.sync.lock() else {
            h.set_error("sync state lock poisoned");
            return -1;
        };
        let sync_ref = &mut *sync;
        let Some(machine) = sync_ref.machine.as_mut() else {
            h.set_error("simulator machine missing");
            return -2;
        };
        sync_ref.dof_scratch.clear();
        let total = if !has_dof {
            machine.step_us(dt_us)
        } else {
            let full = dt_us / DT_MICROSECONDS;
            let rem = dt_us % DT_MICROSECONDS;
            let mut sum = 0u64;
            let scratch = &mut sync_ref.dof_scratch;
            for _ in 0..full {
                let n = machine.step_us(DT_MICROSECONDS);
                sum = sum.saturating_add(n);
                if n > 0 {
                    sync_ref.dof_tracker.poll(machine, |ev| scratch.push(ev));
                }
            }
            if rem > 0 {
                let n = machine.step_us(rem);
                sum = sum.saturating_add(n);
                if n > 0 {
                    sync_ref.dof_tracker.poll(machine, |ev| scratch.push(ev));
                }
            }
            sum
        };
        (total, core::mem::take(&mut sync_ref.dof_scratch))
    };

    if !dof_events.is_empty() {
        h.dof_sink.dispatch_slice(&dof_events);
        if let Ok(mut sync) = h.sync.lock() {
            sync.dof_scratch = dof_events;
            sync.dof_scratch.clear();
        }
    }

    h.clear_error();
    ticks_executed.min(i32::MAX as u64) as i32
}

/// Serializes an interpolated `FrameSnapshot` JSON string into a handle-owned buffer.
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_get_snapshot_json(
    handle: *mut PinballHandle,
    interp_alpha: f64,
) -> *const c_char {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_get_snapshot_json");
        return core::ptr::null();
    }
    let h = &*handle;
    if let Ok(rt_guard) = h.runtime.read() {
        if let Some(rt) = rt_guard.as_ref() {
            let Ok(mut out_buf) = h.rt_snap_out_buf.lock() else {
                h.set_error("snapshot buffer lock poisoned");
                return core::ptr::null();
            };
            rt.copy_latest_snapshot_into(&mut out_buf);
            h.clear_error();
            return out_buf.as_ptr().cast::<c_char>();
        }
    }

    let Ok(mut sync) = h.sync.lock() else {
        h.set_error("sync state lock poisoned");
        return core::ptr::null();
    };
    let sync_ref = &mut *sync;
    let Some(machine) = sync_ref.machine.as_mut() else {
        h.set_error("simulator machine missing");
        return core::ptr::null();
    };
    let snap = machine.snapshot(interp_alpha);
    sync_ref.snap_out_buf.clear();
    if let Err(err) = serde_json::to_writer(&mut sync_ref.snap_out_buf, &snap) {
        h.set_error(format!("snapshot serialization failed: {err}"));
        return core::ptr::null();
    }
    sync_ref.snap_out_buf.push(0);
    h.clear_error();
    sync_ref.snap_out_buf.as_ptr().cast::<c_char>()
}

/// Executes a tagged `SimCommand` JSON payload and returns the JSON response (`"{}"` if empty).
///
/// # Safety
/// `handle` must be valid and `command_json` must be a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn pinball_command_json(
    handle: *mut PinballHandle,
    command_json: *const c_char,
) -> *const c_char {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_command_json");
        return core::ptr::null();
    }
    let h = &*handle;
    let json = match read_cstr(command_json, "command_json") {
        Ok(s) => s,
        Err(err) => {
            h.set_error(err);
            return core::ptr::null();
        }
    };
    let cmd: SimCommand = match serde_json::from_str(json) {
        Ok(c) => c,
        Err(err) => {
            h.set_error(format!("invalid SimCommand JSON: {err}"));
            return core::ptr::null();
        }
    };

    if let Ok(rt_guard) = h.runtime.read() {
        if let Some(rt) = rt_guard.as_ref() {
            let reply = CommandReply::new();
            if let Err(err) = rt.push_msg(RuntimeMsg::Command {
                cmd,
                reply: Some(Arc::clone(&reply)),
            }) {
                h.set_error(err);
                return core::ptr::null();
            }
            return match reply.wait_timeout(Duration::from_millis(1000)) {
                Ok(out_opt) => store_cmd_out(h, out_opt),
                Err(err) => {
                    h.set_error(err);
                    core::ptr::null()
                }
            };
        }
    }

    let (cmd_res, dof_events) = {
        let Ok(mut sync) = h.sync.lock() else {
            h.set_error("sync state lock poisoned");
            return core::ptr::null();
        };
        let sync_ref = &mut *sync;
        let Some(machine) = sync_ref.machine.as_mut() else {
            h.set_error("simulator machine missing");
            return core::ptr::null();
        };
        let res = machine.apply_command(cmd);
        sync_ref.dof_scratch.clear();
        if res.is_ok() && h.dof_sink.has_callback() {
            let scratch = &mut sync_ref.dof_scratch;
            sync_ref.dof_tracker.poll(machine, |ev| scratch.push(ev));
        }
        (res, core::mem::take(&mut sync_ref.dof_scratch))
    };

    if !dof_events.is_empty() {
        h.dof_sink.dispatch_slice(&dof_events);
        if let Ok(mut sync) = h.sync.lock() {
            sync.dof_scratch = dof_events;
            sync.dof_scratch.clear();
        }
    }

    match cmd_res {
        Ok(out_opt) => store_cmd_out(h, out_opt),
        Err(err) => {
            h.set_error(err);
            core::ptr::null()
        }
    }
}

fn store_cmd_out(h: &PinballHandle, out_opt: Option<String>) -> *const c_char {
    let Ok(mut sync) = h.sync.lock() else {
        h.set_error("sync state lock poisoned");
        return core::ptr::null();
    };
    sync.cmd_out_buf.clear();
    if let Some(s) = out_opt {
        for &b in s.as_bytes() {
            sync.cmd_out_buf.push(if b == 0 { b' ' } else { b });
        }
    } else {
        sync.cmd_out_buf.extend_from_slice(b"{}");
    }
    sync.cmd_out_buf.push(0);
    h.clear_error();
    sync.cmd_out_buf.as_ptr().cast::<c_char>()
}

/// Returns the latest UTF-8 error message for `handle` (or thread-local error if `handle` is NULL).
///
/// # Safety
/// `handle` must be null or a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_last_error(handle: *const PinballHandle) -> *const c_char {
    if !handle.is_null() {
        let h = &*handle;
        if let Ok(guard) = h.last_error.lock() {
            set_tls_error(&guard);
        }
    }
    TLS_ERROR_CSTR.with(|cell| cell.borrow().as_ptr())
}

/// Registers (or clears with `None`/`NULL`) the DirectOutput Framework event callback (`HP-2`).
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
/// `callback` and `user_data` must remain valid until cleared or `pinball_destroy`.
#[no_mangle]
pub unsafe extern "C" fn pinball_set_dof_callback(
    handle: *mut PinballHandle,
    callback: PinballDofCallback,
    user_data: *mut c_void,
) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_set_dof_callback");
        return -1;
    }
    let h = &*handle;
    h.dof_sink.set(callback, user_data);
    h.clear_error();
    0
}

/// Starts the 3-thread 10 kHz simulation runtime (`AR-1`).
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_runtime_start_10khz(handle: *mut PinballHandle) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_runtime_start_10khz");
        return -1;
    }
    let h = &*handle;
    let Ok(mut rt_guard) = h.runtime.write() else {
        h.set_error("runtime lock poisoned");
        return -1;
    };
    if rt_guard.is_some() {
        h.set_error("10 kHz runtime is already active");
        return -2;
    }
    let machine = {
        let Ok(mut sync) = h.sync.lock() else {
            h.set_error("sync state lock poisoned");
            return -1;
        };
        let Some(m) = sync.machine.take() else {
            h.set_error("simulator machine missing");
            return -3;
        };
        m
    };

    match PinballRuntime::start(machine, Arc::clone(&h.dof_sink)) {
        Ok(rt) => {
            *rt_guard = Some(rt);
            h.clear_error();
            0
        }
        Err(err) => {
            h.set_error(err);
            -4
        }
    }
}

/// Stops the 3-thread 10 kHz simulation runtime and joins all worker threads cleanly.
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_runtime_stop_10khz(handle: *mut PinballHandle) -> i32 {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_runtime_stop_10khz");
        return -1;
    }
    let h = &*handle;
    match stop_runtime_into_sync(h) {
        Ok(()) => {
            h.clear_error();
            0
        }
        Err(err) => {
            h.set_error(err);
            -2
        }
    }
}

/// Pushes an `InputEvent` JSON payload into the lock-free SPSC input ring buffer (`< 1 ms` latency).
///
/// # Safety
/// `handle` must be valid and `input_json` must be a valid NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn pinball_runtime_push_input_json(
    handle: *mut PinballHandle,
    input_json: *const c_char,
) -> i32 {
    pinball_push_input_json(handle, input_json)
}

/// Wait-free presentation-thread read of the latest published `FrameSnapshot` JSON string (`AR-1`).
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_runtime_latest_snapshot_json(
    handle: *mut PinballHandle,
) -> *const c_char {
    pinball_get_snapshot_json(handle, 0.0)
}

/// Lock-free audio-thread drain of queued `AudioEvent`s serialized as a JSON array (`AR-1`).
///
/// # Safety
/// `handle` must be a valid pointer returned by `pinball_create`.
#[no_mangle]
pub unsafe extern "C" fn pinball_runtime_drain_audio_json(
    handle: *mut PinballHandle,
) -> *const c_char {
    if handle.is_null() {
        set_tls_error("null handle passed to pinball_runtime_drain_audio_json");
        return core::ptr::null();
    }
    let h = &*handle;
    if let Ok(rt_guard) = h.runtime.read() {
        if let Some(rt) = rt_guard.as_ref() {
            let Ok(mut out_buf) = h.rt_audio_out_buf.lock() else {
                h.set_error("audio buffer lock poisoned");
                return core::ptr::null();
            };
            rt.drain_audio_into(&mut out_buf);
            h.clear_error();
            return out_buf.as_ptr().cast::<c_char>();
        }
    }
    h.clear_error();
    c"[]".as_ptr()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinball_schema::FrameSnapshot;
    use std::ffi::CString;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn showcase_dir() -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tables/showcase-reef")
            .to_string_lossy()
            .into_owned()
    }

    #[derive(Default)]
    struct DofLog {
        coil_events: AtomicUsize,
        flasher_events: AtomicUsize,
        shaker_events: AtomicUsize,
        last_id: Mutex<String>,
    }

    unsafe extern "C" fn test_dof_cb(ev: *const PinballDofEvent, user_data: *mut c_void) {
        let ev = &*ev;
        let log = &*(user_data as *const DofLog);
        match ev.kind {
            0 => {
                log.coil_events.fetch_add(1, Ordering::Relaxed);
            }
            1 => {
                log.flasher_events.fetch_add(1, Ordering::Relaxed);
            }
            2 => {
                log.shaker_events.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
        if !ev.id.is_null() {
            let s = CStr::from_ptr(ev.id).to_string_lossy().into_owned();
            *log.last_id.lock().unwrap() = s;
        }
    }

    #[test]
    fn ffi_sync_lifecycle_dof_and_commands() {
        unsafe {
            let handle = pinball_create(42);
            assert!(!handle.is_null());

            let dir_c = CString::new(showcase_dir()).unwrap();
            assert_eq!(pinball_load_table_dir(handle, dir_c.as_ptr()), 0);

            let log = Box::new(DofLog::default());
            let log_ptr = &*log as *const DofLog as *mut c_void;
            assert_eq!(pinball_set_dof_callback(handle, Some(test_dof_cb), log_ptr), 0);

            assert_eq!(pinball_start_game(handle, 1, false), 0);

            // Flip left flipper to fire coil_flip_l -> DOF coil event.
            let flip_on = CString::new(r#"{"LeftFlipper":true}"#).unwrap();
            assert_eq!(pinball_push_input_json(handle, flip_on.as_ptr()), 0);
            assert_eq!(pinball_step_us(handle, 50_000), 500);

            let flip_off = CString::new(r#"{"LeftFlipper":false}"#).unwrap();
            assert_eq!(pinball_push_input_json(handle, flip_off.as_ptr()), 0);
            assert_eq!(pinball_step_us(handle, 50_000), 500);

            assert!(
                log.coil_events.load(Ordering::Relaxed) >= 2,
                "expected coil fire + release DOF events"
            );

            // Flasher toggle via SimCommand -> DOF flasher event after rise_ms ramp.
            let flash_cmd = CString::new(
                r#"{"type":"ServiceToggleLamp","lamp_id":"lamp_flash_lagoon","on":true,"color":[0.2,1.0,1.0]}"#,
            )
            .unwrap();
            assert!(!pinball_command_json(handle, flash_cmd.as_ptr()).is_null());
            assert_eq!(pinball_step_us(handle, 10_000), 100);
            assert!(log.flasher_events.load(Ordering::Relaxed) >= 1);

            // ExportReplay returns valid JSON containing table_id.
            let export_cmd = CString::new(r#"{"type":"ExportReplay"}"#).unwrap();
            let replay_ptr = pinball_command_json(handle, export_cmd.as_ptr());
            assert!(!replay_ptr.is_null());
            let replay_str = CStr::from_ptr(replay_ptr).to_str().unwrap();
            assert!(replay_str.contains("showcase_reef"));

            // Snapshot parses cleanly into FrameSnapshot.
            let snap_ptr = pinball_get_snapshot_json(handle, 0.5);
            assert!(!snap_ptr.is_null());
            let snap_str = CStr::from_ptr(snap_ptr).to_str().unwrap();
            let snap: FrameSnapshot = serde_json::from_str(snap_str).unwrap();
            assert_eq!(snap.tick, 1100);
            assert_eq!(snap.balls.len(), 1);

            // Error handling sets pinball_last_error.
            let bad_input = CString::new("{not_valid").unwrap();
            assert!(pinball_push_input_json(handle, bad_input.as_ptr()) < 0);
            let err_str = CStr::from_ptr(pinball_last_error(handle)).to_str().unwrap();
            assert!(!err_str.is_empty());

            pinball_destroy(handle);
        }
    }

    #[test]
    fn ffi_three_thread_10khz_runtime() {
        unsafe {
            let handle = pinball_create(99);
            assert!(!handle.is_null());
            let dir_c = CString::new(showcase_dir()).unwrap();
            assert_eq!(pinball_load_table_dir(handle, dir_c.as_ptr()), 0);
            assert_eq!(pinball_start_game(handle, 1, false), 0);

            let log = Box::new(DofLog::default());
            let log_ptr = &*log as *const DofLog as *mut c_void;
            assert_eq!(pinball_set_dof_callback(handle, Some(test_dof_cb), log_ptr), 0);

            assert_eq!(pinball_runtime_start_10khz(handle), 0);

            let flip_on = CString::new(r#"{"RightFlipper":true}"#).unwrap();
            assert_eq!(pinball_runtime_push_input_json(handle, flip_on.as_ptr()), 0);

            std::thread::sleep(Duration::from_millis(60));

            let flip_off = CString::new(r#"{"RightFlipper":false}"#).unwrap();
            assert_eq!(pinball_runtime_push_input_json(handle, flip_off.as_ptr()), 0);

            std::thread::sleep(Duration::from_millis(60));

            let snap_ptr = pinball_runtime_latest_snapshot_json(handle);
            assert!(!snap_ptr.is_null());
            let snap_str = CStr::from_ptr(snap_ptr).to_str().unwrap();
            let snap: FrameSnapshot = serde_json::from_str(snap_str).unwrap();
            assert!(
                snap.tick >= 300,
                "expected 10 kHz runtime to advance >= 300 ticks in 120 ms, got {}",
                snap.tick
            );

            let audio_ptr = pinball_runtime_drain_audio_json(handle);
            assert!(!audio_ptr.is_null());
            let audio_str = CStr::from_ptr(audio_ptr).to_str().unwrap();
            let audio_events: Vec<pinball_schema::AudioEvent> =
                serde_json::from_str(audio_str).unwrap();
            assert!(
                !audio_events.is_empty(),
                "expected lock-free audio ring to receive coil/switch events"
            );

            assert_eq!(pinball_runtime_stop_10khz(handle), 0);
            assert!(
                log.coil_events.load(Ordering::Relaxed) >= 2,
                "expected DOF thread to dispatch coil fire + release events"
            );

            pinball_destroy(handle);
        }
    }

    #[test]
    fn spsc_and_triple_buffer_stress() {
        let ring = runtime::SpscRingBuffer::<u64>::with_capacity_pow2(64);
        for i in 0..64 {
            assert!(ring.push(i).is_ok());
        }
        assert!(ring.push(999).is_err());
        for i in 0..64 {
            assert_eq!(ring.pop(), Some(i));
        }
        assert!(ring.is_empty());

        let buf = runtime::SnapshotDoubleBuffer::new(b"{\"tick\":0}".to_vec());
        for t in 1..=20u64 {
            buf.publish_with(|dst| {
                dst.extend_from_slice(format!("{{\"tick\":{t}}}").as_bytes());
            });
        }
        let mut out = Vec::new();
        buf.read_latest_into(&mut out);
        let latest = unsafe { CStr::from_ptr(out.as_ptr().cast::<c_char>()).to_str().unwrap() };
        assert_eq!(latest, "{\"tick\":20}");
    }
}
