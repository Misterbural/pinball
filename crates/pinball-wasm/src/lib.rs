use core::alloc::Layout;
use pinball_rules::PinballMachine;
use pinball_schema::{
    Dimensions, InputEvent, MachineTuning, SimCommand, TableMeta, TablePackage,
    CURRENT_SCHEMA_VERSION,
};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

struct SimInstance {
    machine: PinballMachine,
    out_buf: Vec<u8>,
    err_buf: Vec<u8>,
}

struct Registry {
    next_id: u32,
    instances: BTreeMap<u32, SimInstance>,
    global_err: Vec<u8>,
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();

fn registry() -> &'static Mutex<Registry> {
    REGISTRY.get_or_init(|| {
        Mutex::new(Registry {
            next_id: 1,
            instances: BTreeMap::new(),
            global_err: Vec::new(),
        })
    })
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

unsafe fn read_utf8_slice<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    if len == 0 {
        return Ok("");
    }
    if ptr.is_null() {
        return Err("null buffer pointer".to_string());
    }
    let bytes = core::slice::from_raw_parts(ptr, len);
    core::str::from_utf8(bytes).map_err(|e| format!("invalid UTF-8: {e}"))
}

#[no_mangle]
pub extern "C" fn wasm_alloc(size: usize) -> *mut u8 {
    if size == 0 {
        return core::ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(size, 8) else {
        return core::ptr::null_mut();
    };
    unsafe { std::alloc::alloc(layout) }
}

/// # Safety
/// `ptr` must have been allocated by `wasm_alloc(size)` with the exact same `size`.
#[no_mangle]
pub unsafe extern "C" fn wasm_free(ptr: *mut u8, size: usize) {
    if ptr.is_null() || size == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(size, 8) {
        std::alloc::dealloc(ptr, layout);
    }
}

#[no_mangle]
pub extern "C" fn sim_create(seed: u64) -> u32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    let mut id = reg.next_id.max(1);
    while id == 0 || reg.instances.contains_key(&id) {
        id = id.wrapping_add(1).max(1);
    }
    reg.next_id = id.wrapping_add(1).max(1);

    let table = empty_table();
    let machine = PinballMachine::new(table, seed, MachineTuning::default());
    reg.instances.insert(
        id,
        SimInstance {
            machine,
            out_buf: Vec::with_capacity(8192),
            err_buf: Vec::new(),
        },
    );
    reg.global_err.clear();
    id
}

#[no_mangle]
pub extern "C" fn sim_destroy(handle: u32) {
    if let Ok(mut reg) = registry().lock() {
        reg.instances.remove(&handle);
    }
}

/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes of a `TablePackage` JSON document.
#[no_mangle]
pub unsafe extern "C" fn sim_load_table_json(handle: u32, ptr: *const u8, len: usize) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let json = match read_utf8_slice(ptr, len) {
        Ok(s) => s,
        Err(err) => {
            reg.global_err = err.into_bytes();
            return -2;
        }
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    match TablePackage::from_json_str(json) {
        Ok(table) => {
            if let Err(err) = table.validate() {
                inst.err_buf = err.to_string().into_bytes();
                return -4;
            }
            let seed = inst.machine.world().seed();
            let tuning = inst.machine.world().tuning();
            inst.machine = PinballMachine::new(table, seed, tuning);
            inst.out_buf.clear();
            inst.err_buf.clear();
            0
        }
        Err(err) => {
            inst.err_buf = err.to_string().into_bytes();
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn sim_start_game(handle: u32, num_players: u32, tournament: u32) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    let players = num_players.clamp(1, 4) as u8;
    inst.machine.start_game(players, tournament != 0);
    inst.err_buf.clear();
    0
}

/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes of a serialized `InputEvent`.
#[no_mangle]
pub unsafe extern "C" fn sim_push_input_json(handle: u32, ptr: *const u8, len: usize) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let json = match read_utf8_slice(ptr, len) {
        Ok(s) => s,
        Err(err) => {
            reg.global_err = err.into_bytes();
            return -2;
        }
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    match serde_json::from_str::<InputEvent>(json) {
        Ok(ev) => {
            inst.machine.push_input(ev);
            inst.err_buf.clear();
            0
        }
        Err(err) => {
            inst.err_buf = format!("invalid InputEvent JSON: {err}").into_bytes();
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn sim_step_us(handle: u32, dt_us: u64) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    let ticks = inst.machine.step_us(dt_us);
    inst.err_buf.clear();
    ticks.min(i32::MAX as u64) as i32
}

#[no_mangle]
pub extern "C" fn sim_get_snapshot_json(handle: u32, interp_alpha: f64) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    let snap = inst.machine.snapshot(interp_alpha);
    inst.out_buf.clear();
    match serde_json::to_writer(&mut inst.out_buf, &snap) {
        Ok(()) => {
            inst.err_buf.clear();
            0
        }
        Err(err) => {
            inst.err_buf = format!("snapshot serialization failed: {err}").into_bytes();
            -2
        }
    }
}

/// # Safety
/// `ptr` must point to `len` valid UTF-8 bytes of a serialized `SimCommand`.
#[no_mangle]
pub unsafe extern "C" fn sim_command_json(handle: u32, ptr: *const u8, len: usize) -> i32 {
    let mut reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };
    let json = match read_utf8_slice(ptr, len) {
        Ok(s) => s,
        Err(err) => {
            reg.global_err = err.into_bytes();
            return -2;
        }
    };
    let Some(inst) = reg.instances.get_mut(&handle) else {
        reg.global_err = format!("unknown simulator handle {handle}").into_bytes();
        return -1;
    };
    match serde_json::from_str::<SimCommand>(json) {
        Ok(cmd) => match inst.machine.apply_command(cmd) {
            Ok(Some(payload)) => {
                inst.out_buf.clear();
                inst.out_buf.extend_from_slice(payload.as_bytes());
                inst.err_buf.clear();
                0
            }
            Ok(None) => {
                inst.out_buf.clear();
                inst.out_buf.extend_from_slice(b"{}");
                inst.err_buf.clear();
                0
            }
            Err(err) => {
                inst.err_buf = err.into_bytes();
                -4
            }
        },
        Err(err) => {
            inst.err_buf = format!("invalid SimCommand JSON: {err}").into_bytes();
            -3
        }
    }
}

#[no_mangle]
pub extern "C" fn sim_out_ptr(handle: u32) -> *const u8 {
    let reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return core::ptr::null(),
    };
    reg.instances
        .get(&handle)
        .map(|i| {
            if i.out_buf.is_empty() {
                core::ptr::null()
            } else {
                i.out_buf.as_ptr()
            }
        })
        .unwrap_or(core::ptr::null())
}

#[no_mangle]
pub extern "C" fn sim_out_len(handle: u32) -> usize {
    let reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    reg.instances
        .get(&handle)
        .map(|i| i.out_buf.len())
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn sim_last_error_ptr(handle: u32) -> *const u8 {
    let reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return core::ptr::null(),
    };
    if let Some(inst) = reg.instances.get(&handle) {
        if !inst.err_buf.is_empty() {
            return inst.err_buf.as_ptr();
        }
    }
    if reg.global_err.is_empty() {
        core::ptr::null()
    } else {
        reg.global_err.as_ptr()
    }
}

#[no_mangle]
pub extern "C" fn sim_last_error_len(handle: u32) -> usize {
    let reg = match registry().lock() {
        Ok(g) => g,
        Err(_) => return 0,
    };
    if let Some(inst) = reg.instances.get(&handle) {
        if !inst.err_buf.is_empty() {
            return inst.err_buf.len();
        }
    }
    reg.global_err.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinball_schema::{FrameSnapshot, GamePhase, ReplayLog};
    use std::path::PathBuf;

    unsafe fn push_str_call(
        handle: u32,
        s: &str,
        f: unsafe extern "C" fn(u32, *const u8, usize) -> i32,
    ) -> i32 {
        let bytes = s.as_bytes();
        let ptr = wasm_alloc(bytes.len());
        assert!(!ptr.is_null());
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let rc = f(handle, ptr, bytes.len());
        wasm_free(ptr, bytes.len());
        rc
    }

    unsafe fn read_out_str(handle: u32) -> String {
        let ptr = sim_out_ptr(handle);
        let len = sim_out_len(handle);
        assert!(!ptr.is_null() && len > 0);
        let slice = core::slice::from_raw_parts(ptr, len);
        String::from_utf8(slice.to_vec()).unwrap()
    }

    #[test]
    fn wasm_abi_full_machine_flow() {
        let bundle_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tables/showcase-reef/bundle.json");
        let bundle_json = std::fs::read_to_string(&bundle_path).unwrap();

        unsafe {
            let h = sim_create(42);
            assert!(h >= 1);

            assert_eq!(push_str_call(h, &bundle_json, sim_load_table_json), 0);
            assert_eq!(sim_start_game(h, 2, 0), 0);

            assert_eq!(
                push_str_call(h, r#"{"PlungerPull":0.9}"#, sim_push_input_json),
                0
            );
            assert_eq!(sim_step_us(h, 20_000), 200);
            assert_eq!(
                push_str_call(h, r#""PlungerRelease""#, sim_push_input_json),
                0
            );
            assert_eq!(sim_step_us(h, 30_000), 300);

            assert_eq!(sim_get_snapshot_json(h, 0.25), 0);
            let snap: FrameSnapshot = serde_json::from_str(&read_out_str(h)).unwrap();
            assert_eq!(snap.tick, 500);
            assert_eq!(snap.lcd.game_state, GamePhase::InProgress);
            assert_eq!(snap.lcd.num_players, 2);
            assert_eq!(snap.balls.len(), 1);

            // Pause + StepFrames + ExportReplay
            assert_eq!(
                push_str_call(h, r#"{"type":"SetPaused","paused":true}"#, sim_command_json),
                0
            );
            assert_eq!(sim_step_us(h, 10_000), 0);
            assert_eq!(
                push_str_call(h, r#"{"type":"StepFrames","steps":7}"#, sim_command_json),
                0
            );
            assert_eq!(sim_get_snapshot_json(h, 0.0), 0);
            let snap_paused: FrameSnapshot = serde_json::from_str(&read_out_str(h)).unwrap();
            assert_eq!(snap_paused.tick, 507);
            assert!(snap_paused.paused);

            assert_eq!(
                push_str_call(h, r#"{"type":"ExportReplay"}"#, sim_command_json),
                0
            );
            let replay = ReplayLog::from_json_str(&read_out_str(h)).unwrap();
            assert_eq!(replay.table_id, "showcase_reef");
            assert_eq!(replay.num_players, 2);

            // Invalid input error reporting
            assert!(push_str_call(h, "not_json", sim_push_input_json) < 0);
            let err_ptr = sim_last_error_ptr(h);
            let err_len = sim_last_error_len(h);
            assert!(!err_ptr.is_null() && err_len > 0);

            sim_destroy(h);
        }
    }
}
