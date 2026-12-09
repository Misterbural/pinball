use core::cell::{Cell, UnsafeCell};
use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use pinball_rules::PinballMachine;
use pinball_schema::{
    AudioEvent, InputEvent, LampKind, SimCommand, DT_MICROSECONDS,
};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const INPUT_RING_CAP: usize = 1024;
const AUDIO_RING_CAP: usize = 4096;
const DOF_RING_CAP: usize = 1024;
const TICK_NS: u128 = 100_000; // 100 µs = 10 kHz
const SNAPSHOT_PUBLISH_INTERVAL_TICKS: u64 = 5; // 500 µs = 2 kHz wait-free snapshot publish
const MAX_CATCHUP_TICKS: u64 = 500; // 50 ms cap against OS suspension spikes

/// DirectOutput Framework (DOF) device classification (`HP-2`).
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinballDofDeviceKind {
    Coil = 0,
    Flasher = 1,
    Shaker = 2,
    Motor = 3,
    DropTarget = 4,
}

/// C-ABI event struct passed to `PinballDofCallback` (`HP-2`).
#[repr(C)]
pub struct PinballDofEvent {
    pub tick: u64,
    pub time_us: u64,
    pub kind: u32,
    pub number: u16,
    pub state: u8,
    pub intensity: f32,
    pub duration_ms: u32,
    pub id: *const c_char,
}

pub type PinballDofCallback =
    Option<unsafe extern "C" fn(event: *const PinballDofEvent, user_data: *mut c_void)>;

/// Fixed-size allocation-free DOF event record for lock-free ring transport.
#[derive(Clone, Copy)]
pub struct DofEventRecord {
    pub tick: u64,
    pub time_us: u64,
    pub kind: u32,
    pub number: u16,
    pub state: u8,
    pub intensity: f32,
    pub duration_ms: u32,
    pub id_buf: [u8; 64],
}

impl DofEventRecord {
    pub fn new(
        tick: u64,
        time_us: u64,
        kind: PinballDofDeviceKind,
        number: u16,
        state: u8,
        intensity: f32,
        duration_ms: u32,
        id: &str,
    ) -> Self {
        let mut id_buf = [0u8; 64];
        let bytes = id.as_bytes();
        let copy_len = bytes.len().min(63);
        id_buf[..copy_len].copy_from_slice(&bytes[..copy_len]);
        id_buf[copy_len] = 0;
        Self {
            tick,
            time_us,
            kind: kind as u32,
            number,
            state,
            intensity,
            duration_ms,
            id_buf,
        }
    }
}

/// Shared DOF callback slot safe across synchronous and 3-thread dispatch modes.
pub struct DofSink {
    cb: Mutex<Option<(unsafe extern "C" fn(*const PinballDofEvent, *mut c_void), usize)>>,
}

impl Default for DofSink {
    fn default() -> Self {
        Self {
            cb: Mutex::new(None),
        }
    }
}

impl DofSink {
    pub fn set(&self, callback: PinballDofCallback, user_data: *mut c_void) {
        if let Ok(mut guard) = self.cb.lock() {
            *guard = callback.map(|f| (f, user_data as usize));
        }
    }

    pub fn has_callback(&self) -> bool {
        self.cb.lock().map_or(false, |g| g.is_some())
    }

    pub fn dispatch_one(&self, rec: &DofEventRecord) {
        let guard = match self.cb.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some((func, user_data)) = *guard else {
            return;
        };
        let ev = PinballDofEvent {
            tick: rec.tick,
            time_us: rec.time_us,
            kind: rec.kind,
            number: rec.number,
            state: rec.state,
            intensity: rec.intensity,
            duration_ms: rec.duration_ms,
            id: rec.id_buf.as_ptr().cast::<c_char>(),
        };
        unsafe {
            func(&ev as *const PinballDofEvent, user_data as *mut c_void);
        }
    }

    pub fn dispatch_slice(&self, events: &[DofEventRecord]) {
        if events.is_empty() {
            return;
        }
        let guard = match self.cb.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some((func, user_data)) = *guard else {
            return;
        };
        for rec in events {
            let ev = PinballDofEvent {
                tick: rec.tick,
                time_us: rec.time_us,
                kind: rec.kind,
                number: rec.number,
                state: rec.state,
                intensity: rec.intensity,
                duration_ms: rec.duration_ms,
                id: rec.id_buf.as_ptr().cast::<c_char>(),
            };
            unsafe {
                func(&ev as *const PinballDofEvent, user_data as *mut c_void);
            }
        }
    }
}

/// Edge-detects coil pulses/holds/releases, flashers, and shaker bursts from `PinballMachine`.
pub struct DofTracker {
    coils: Vec<(f64, bool)>,
    flashers: Vec<(usize, f32)>,
    prev_shaker_active: bool,
    prev_shaker_intensity: f64,
}

impl Default for DofTracker {
    fn default() -> Self {
        Self {
            coils: Vec::new(),
            flashers: Vec::new(),
            prev_shaker_active: false,
            prev_shaker_intensity: 0.0,
        }
    }
}

impl DofTracker {
    pub fn sync_layout(&mut self, machine: &PinballMachine) {
        let hw = machine.world().hardware();
        self.coils.clear();
        self.coils.resize(hw.coils().len(), (0.0, false));

        self.flashers.clear();
        for (idx, lamp) in hw.lamps().iter().enumerate() {
            if lamp.def.kind == LampKind::Flasher {
                self.flashers.push((idx, 0.0));
            }
        }
        self.prev_shaker_active = false;
        self.prev_shaker_intensity = 0.0;
    }

    pub fn poll(&mut self, machine: &PinballMachine, mut emit: impl FnMut(DofEventRecord)) {
        let hw = machine.world().hardware();
        if self.coils.len() != hw.coils().len() {
            self.sync_layout(machine);
        }
        let tick = machine.world().tick();
        let time_us = machine.world().time_us();

        // 1. Coils (flippers, slings, pop bumpers, trough, auto-plunge, drop reset)
        for (i, coil) in hw.coils().iter().enumerate() {
            let drive = coil.effective_drive();
            let pulsing = coil.is_pulsing();
            let (prev_drive, prev_pulsing) = self.coils[i];

            if coil.pulsed_this_tick {
                let dur_ms = (coil.pulse_remaining_s * 1000.0).round().max(1.0) as u32;
                emit(DofEventRecord::new(
                    tick,
                    time_us,
                    PinballDofDeviceKind::Coil,
                    coil.def.number,
                    quantize_state(coil.pulse_power, true),
                    coil.pulse_power as f32,
                    dur_ms,
                    &coil.def.id,
                ));
            } else if prev_pulsing && !pulsing && coil.hold_pwm > 0.0 {
                emit(DofEventRecord::new(
                    tick,
                    time_us,
                    PinballDofDeviceKind::Coil,
                    coil.def.number,
                    quantize_state(coil.hold_pwm, true),
                    coil.hold_pwm as f32,
                    0,
                    &coil.def.id,
                ));
            } else if prev_drive > 1e-4 && drive <= 1e-4 {
                emit(DofEventRecord::new(
                    tick,
                    time_us,
                    PinballDofDeviceKind::Coil,
                    coil.def.number,
                    0,
                    0.0,
                    0,
                    &coil.def.id,
                ));
            }

            self.coils[i] = (drive, pulsing);
        }

        // 2. Flashers (LampKind::Flasher)
        let lamps = hw.lamps();
        for (lamp_idx, prev_tgt) in &mut self.flashers {
            if let Some(lamp) = lamps.get(*lamp_idx) {
                let tgt = lamp
                    .service_override
                    .map_or(lamp.target_intensity, |(_, int)| int);
                let was_on = *prev_tgt > 0.05;
                let is_on = tgt > 0.05;
                if was_on != is_on || (is_on && (tgt - *prev_tgt).abs() >= 0.1) {
                    *prev_tgt = tgt;
                    emit(DofEventRecord::new(
                        tick,
                        time_us,
                        PinballDofDeviceKind::Flasher,
                        lamp.def.number,
                        quantize_state(tgt as f64, is_on),
                        if is_on { tgt } else { 0.0 },
                        0,
                        &lamp.def.id,
                    ));
                }
            }
        }

        // 3. Shaker motor
        let cab = machine.world().cabinet();
        let active = cab.shaker_remaining_s > 0.0 && cab.shaker_intensity > 0.01;
        let (shaker_id, shaker_num) = machine
            .table()
            .wiring
            .shaker
            .as_ref()
            .map_or(("shaker_main", 1u16), |s| (s.id.as_str(), s.number));

        if active
            && (!self.prev_shaker_active
                || (cab.shaker_intensity - self.prev_shaker_intensity).abs() >= 0.08)
        {
            self.prev_shaker_active = true;
            self.prev_shaker_intensity = cab.shaker_intensity;
            let dur_ms = (cab.shaker_remaining_s * 1000.0).round().max(1.0) as u32;
            emit(DofEventRecord::new(
                tick,
                time_us,
                PinballDofDeviceKind::Shaker,
                shaker_num,
                quantize_state(cab.shaker_intensity, true),
                cab.shaker_intensity as f32,
                dur_ms,
                shaker_id,
            ));
        } else if !active && self.prev_shaker_active {
            self.prev_shaker_active = false;
            self.prev_shaker_intensity = 0.0;
            emit(DofEventRecord::new(
                tick,
                time_us,
                PinballDofDeviceKind::Shaker,
                shaker_num,
                0,
                0.0,
                0,
                shaker_id,
            ));
        }
    }
}

#[inline]
fn quantize_state(level: f64, on: bool) -> u8 {
    if !on || level <= 0.0 {
        0
    } else {
        let scaled = (level.clamp(0.0, 1.0) * 255.0).round() as u8;
        scaled.max(1)
    }
}

#[repr(align(64))]
struct CachePadded<T>(T);

/// Lock-free / wait-free single-producer single-consumer ring buffer (`AR-1`).
pub struct SpscRingBuffer<T> {
    head: CachePadded<AtomicUsize>,
    tail: CachePadded<AtomicUsize>,
    mask: usize,
    buf: Box<[UnsafeCell<MaybeUninit<T>>]>,
}

unsafe impl<T: Send> Send for SpscRingBuffer<T> {}
unsafe impl<T: Send> Sync for SpscRingBuffer<T> {}

impl<T> SpscRingBuffer<T> {
    pub fn with_capacity_pow2(capacity: usize) -> Self {
        let cap = capacity.next_power_of_two().max(2);
        let mut vec = Vec::with_capacity(cap);
        for _ in 0..cap {
            vec.push(UnsafeCell::new(MaybeUninit::uninit()));
        }
        Self {
            head: CachePadded(AtomicUsize::new(0)),
            tail: CachePadded(AtomicUsize::new(0)),
            mask: cap - 1,
            buf: vec.into_boxed_slice(),
        }
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        let h = self.head.0.load(Ordering::Acquire);
        let t = self.tail.0.load(Ordering::Acquire);
        h == t
    }

    #[inline]
    pub fn push(&self, value: T) -> Result<(), T> {
        let tail = self.tail.0.load(Ordering::Relaxed);
        let head = self.head.0.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= self.capacity() {
            return Err(value);
        }
        let idx = tail & self.mask;
        unsafe {
            (*self.buf[idx].get()).write(value);
        }
        self.tail.0.store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    #[inline]
    pub fn pop(&self) -> Option<T> {
        let head = self.head.0.load(Ordering::Relaxed);
        let tail = self.tail.0.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let idx = head & self.mask;
        let val = unsafe { (*self.buf[idx].get()).assume_init_read() };
        self.head.0.store(head.wrapping_add(1), Ordering::Release);
        Some(val)
    }
}

impl<T> Drop for SpscRingBuffer<T> {
    fn drop(&mut self) {
        let mut head = *self.head.0.get_mut();
        let tail = *self.tail.0.get_mut();
        while head != tail {
            let idx = head & self.mask;
            unsafe {
                (*self.buf[idx].get()).assume_init_drop();
            }
            head = head.wrapping_add(1);
        }
    }
}

const DIRTY_BIT: usize = 0b100;
const IDX_MASK: usize = 0b011;

/// Wait-free double/triple-buffer publishing serialized `FrameSnapshot` JSON (`AR-1`).
///
/// The three slot indices `{write_idx, published & 0b11, read_idx}` are always a strict
/// permutation of `{0, 1, 2}`, ensuring the 10 kHz simulation producer and presentation
/// consumer never block or collide.
pub struct SnapshotDoubleBuffer {
    slots: [UnsafeCell<Vec<u8>>; 3],
    published: AtomicUsize,
    write_idx: Cell<usize>,
    read_idx: Mutex<usize>,
}

unsafe impl Send for SnapshotDoubleBuffer {}
unsafe impl Sync for SnapshotDoubleBuffer {}

impl SnapshotDoubleBuffer {
    pub fn new(initial_json: Vec<u8>) -> Self {
        let mut s2 = initial_json;
        if !s2.ends_with(&[0]) {
            s2.push(0);
        }
        Self {
            slots: [
                UnsafeCell::new(b"{}\0".to_vec()),
                UnsafeCell::new(b"{}\0".to_vec()),
                UnsafeCell::new(s2),
            ],
            published: AtomicUsize::new(2),
            write_idx: Cell::new(0),
            read_idx: Mutex::new(1),
        }
    }

    /// Producer-only wait-free write & publish (reuses backing buffer capacity).
    pub fn publish_with<F>(&self, writer: F)
    where
        F: FnOnce(&mut Vec<u8>),
    {
        let w = self.write_idx.get();
        let slot = unsafe { &mut *self.slots[w].get() };
        slot.clear();
        writer(slot);
        if !slot.ends_with(&[0]) {
            slot.push(0);
        }
        let prev = self.published.swap(w | DIRTY_BIT, Ordering::AcqRel);
        self.write_idx.set(prev & IDX_MASK);
    }

    /// Consumer-only wait-free acquire copying the latest NUL-terminated snapshot JSON into `dst`.
    pub fn read_latest_into(&self, dst: &mut Vec<u8>) {
        let Ok(mut r_guard) = self.read_idx.lock() else {
            dst.clear();
            dst.extend_from_slice(b"{}\0");
            return;
        };
        if (self.published.load(Ordering::Acquire) & DIRTY_BIT) != 0 {
            let prev = self.published.swap(*r_guard, Ordering::AcqRel);
            *r_guard = prev & IDX_MASK;
        }
        let slot = unsafe { &*self.slots[*r_guard].get() };
        dst.clear();
        if slot.is_empty() {
            dst.extend_from_slice(b"{}\0");
        } else {
            dst.extend_from_slice(slot);
            if !dst.ends_with(&[0]) {
                dst.push(0);
            }
        }
    }
}

pub struct CommandReply {
    result: Mutex<Option<Result<Option<String>, String>>>,
    cv: Condvar,
}

impl CommandReply {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            result: Mutex::new(None),
            cv: Condvar::new(),
        })
    }

    pub fn complete(&self, res: Result<Option<String>, String>) {
        if let Ok(mut guard) = self.result.lock() {
            *guard = Some(res);
            self.cv.notify_one();
        }
    }

    pub fn wait_timeout(&self, timeout: Duration) -> Result<Option<String>, String> {
        let mut guard = self
            .result
            .lock()
            .map_err(|_| "command reply mutex poisoned".to_string())?;
        let deadline = Instant::now() + timeout;
        while guard.is_none() {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err("timed out waiting for 10 kHz simulation command".to_string());
            }
            let (next_g, wait_res) = self
                .cv
                .wait_timeout(guard, rem)
                .map_err(|_| "command reply condvar failed".to_string())?;
            guard = next_g;
            if wait_res.timed_out() && guard.is_none() {
                return Err("timed out waiting for 10 kHz simulation command".to_string());
            }
        }
        guard.take().unwrap()
    }
}

pub enum RuntimeMsg {
    Input(InputEvent),
    StartGame {
        num_players: u8,
        tournament: bool,
    },
    Command {
        cmd: SimCommand,
        reply: Option<Arc<CommandReply>>,
    },
}

/// Active 3-thread 10 kHz runtime coordinating simulation, presentation double-buffer,
/// and lock-free audio + DOF dispatch threads (`AR-1`).
pub struct PinballRuntime {
    stop_sim: Arc<AtomicBool>,
    stop_dof: Arc<AtomicBool>,
    input_ring: Arc<SpscRingBuffer<RuntimeMsg>>,
    input_push_lock: Mutex<()>,
    snapshot_buf: Arc<SnapshotDoubleBuffer>,
    audio_ring: Arc<SpscRingBuffer<AudioEvent>>,
    audio_scratch: Mutex<Vec<AudioEvent>>,
    sim_thread: Option<JoinHandle<PinballMachine>>,
    dof_thread: Option<JoinHandle<()>>,
}

impl PinballRuntime {
    pub fn start(mut machine: PinballMachine, dof_sink: Arc<DofSink>) -> Result<Self, String> {
        let initial_snap = machine.snapshot(0.0);
        let initial_json = serde_json::to_vec(&initial_snap)
            .map_err(|e| format!("initial snapshot serialization failed: {e}"))?;

        let stop_sim = Arc::new(AtomicBool::new(false));
        let stop_dof = Arc::new(AtomicBool::new(false));
        let input_ring = Arc::new(SpscRingBuffer::with_capacity_pow2(INPUT_RING_CAP));
        let snapshot_buf = Arc::new(SnapshotDoubleBuffer::new(initial_json));
        let audio_ring = Arc::new(SpscRingBuffer::with_capacity_pow2(AUDIO_RING_CAP));
        let dof_ring = Arc::new(SpscRingBuffer::with_capacity_pow2(DOF_RING_CAP));

        // Thread 3: Dedicated DOF hardware dispatch thread draining the lock-free DOF SPSC ring.
        let dof_stop_flag = Arc::clone(&stop_dof);
        let dof_ring_consumer = Arc::clone(&dof_ring);
        let dof_sink_clone = Arc::clone(&dof_sink);
        let dof_handle = thread::Builder::new()
            .name("pinball-dof-dispatch".to_string())
            .spawn(move || {
                run_dof_thread(dof_stop_flag, dof_ring_consumer, dof_sink_clone);
            })
            .map_err(|e| format!("failed to spawn DOF dispatch thread: {e}"))?;

        let dof_thread_handle = dof_handle.thread().clone();

        // Thread 1: High-priority 10 kHz simulation loop.
        let sim_stop_flag = Arc::clone(&stop_sim);
        let sim_input_ring = Arc::clone(&input_ring);
        let sim_snap_buf = Arc::clone(&snapshot_buf);
        let sim_audio_ring = Arc::clone(&audio_ring);
        let sim_dof_ring = Arc::clone(&dof_ring);
        let sim_thread = match thread::Builder::new()
            .name("pinball-sim-10khz".to_string())
            .spawn(move || {
                raise_sim_thread_priority();
                run_sim_10khz_loop(
                    machine,
                    sim_stop_flag,
                    sim_input_ring,
                    sim_snap_buf,
                    sim_audio_ring,
                    sim_dof_ring,
                    dof_thread_handle,
                )
            }) {
            Ok(jh) => jh,
            Err(e) => {
                stop_dof.store(true, Ordering::Release);
                dof_handle.thread().unpark();
                let _ = dof_handle.join();
                return Err(format!("failed to spawn 10 kHz sim thread: {e}"));
            }
        };

        Ok(Self {
            stop_sim,
            stop_dof,
            input_ring,
            input_push_lock: Mutex::new(()),
            snapshot_buf,
            audio_ring,
            audio_scratch: Mutex::new(Vec::with_capacity(64)),
            sim_thread: Some(sim_thread),
            dof_thread: Some(dof_handle),
        })
    }

    pub fn push_msg(&self, msg: RuntimeMsg) -> Result<(), &'static str> {
        let _guard = self
            .input_push_lock
            .lock()
            .map_err(|_| "input producer mutex poisoned")?;
        self.input_ring
            .push(msg)
            .map_err(|_| "10 kHz input SPSC ring buffer full")
    }

    pub fn copy_latest_snapshot_into(&self, dst: &mut Vec<u8>) {
        self.snapshot_buf.read_latest_into(dst);
    }

    pub fn drain_audio_into(&self, dst: &mut Vec<u8>) {
        let Ok(mut scratch) = self.audio_scratch.lock() else {
            dst.clear();
            dst.extend_from_slice(b"[]\0");
            return;
        };
        scratch.clear();
        while let Some(ev) = self.audio_ring.pop() {
            scratch.push(ev);
            if scratch.len() >= 512 {
                break;
            }
        }
        dst.clear();
        if scratch.is_empty() {
            dst.extend_from_slice(b"[]\0");
        } else {
            if serde_json::to_writer(&mut *dst, &*scratch).is_err() {
                dst.clear();
                dst.extend_from_slice(b"[]");
            }
            dst.push(0);
        }
    }

    pub fn stop(mut self) -> Result<PinballMachine, String> {
        self.stop_inner()
    }

    fn stop_inner(&mut self) -> Result<PinballMachine, String> {
        self.stop_sim.store(true, Ordering::Release);
        let machine = if let Some(sim_jh) = self.sim_thread.take() {
            sim_jh
                .join()
                .map_err(|_| "10 kHz simulation thread panicked".to_string())?
        } else {
            return Err("simulation thread already stopped".to_string());
        };

        self.stop_dof.store(true, Ordering::Release);
        if let Some(dof_jh) = self.dof_thread.take() {
            dof_jh.thread().unpark();
            let _ = dof_jh.join();
        }
        Ok(machine)
    }
}

impl Drop for PinballRuntime {
    fn drop(&mut self) {
        if self.sim_thread.is_some() {
            let _ = self.stop_inner();
        }
    }
}

#[cfg(unix)]
fn raise_sim_thread_priority() {
    extern "C" {
        fn nice(inc: core::ffi::c_int) -> core::ffi::c_int;
    }
    // Best-effort elevated scheduling priority; EPERM when unprivileged is ignored.
    unsafe {
        let _ = nice(-5);
    }
}

#[cfg(not(unix))]
fn raise_sim_thread_priority() {}

fn run_dof_thread(
    stop: Arc<AtomicBool>,
    dof_ring: Arc<SpscRingBuffer<DofEventRecord>>,
    dof_sink: Arc<DofSink>,
) {
    loop {
        let mut drained = false;
        while let Some(ev) = dof_ring.pop() {
            dof_sink.dispatch_one(&ev);
            drained = true;
        }
        if stop.load(Ordering::Acquire) && dof_ring.is_empty() {
            break;
        }
        if !drained {
            thread::park_timeout(Duration::from_millis(2));
        }
    }
}

fn push_dof_events(
    tracker: &mut DofTracker,
    machine: &PinballMachine,
    dof_ring: &SpscRingBuffer<DofEventRecord>,
    dof_thread: &thread::Thread,
) {
    let mut pushed = false;
    tracker.poll(machine, |ev| {
        if dof_ring.push(ev).is_ok() {
            pushed = true;
        }
    });
    if pushed {
        dof_thread.unpark();
    }
}

fn drain_input_messages(
    machine: &mut PinballMachine,
    input_ring: &SpscRingBuffer<RuntimeMsg>,
    dof_tracker: &mut DofTracker,
    dof_ring: &SpscRingBuffer<DofEventRecord>,
    dof_thread: &thread::Thread,
) -> bool {
    let mut saw_any = false;
    while let Some(msg) = input_ring.pop() {
        saw_any = true;
        match msg {
            RuntimeMsg::Input(ev) => {
                machine.push_input(ev);
            }
            RuntimeMsg::StartGame {
                num_players,
                tournament,
            } => {
                machine.start_game(num_players, tournament);
                dof_tracker.sync_layout(machine);
                push_dof_events(dof_tracker, machine, dof_ring, dof_thread);
            }
            RuntimeMsg::Command { cmd, reply } => {
                let res = machine.apply_command(cmd);
                push_dof_events(dof_tracker, machine, dof_ring, dof_thread);
                if let Some(r) = reply {
                    r.complete(res);
                }
            }
        }
    }
    saw_any
}

fn publish_snapshot_and_audio(
    machine: &mut PinballMachine,
    interp_alpha: f64,
    snapshot_buf: &SnapshotDoubleBuffer,
    audio_ring: &SpscRingBuffer<AudioEvent>,
) {
    let mut snap = machine.snapshot(interp_alpha);
    for ev in snap.audio_events.drain(..) {
        let _ = audio_ring.push(ev);
    }
    snapshot_buf.publish_with(|buf| {
        let _ = serde_json::to_writer(buf, &snap);
    });
}

fn run_sim_10khz_loop(
    mut machine: PinballMachine,
    stop: Arc<AtomicBool>,
    input_ring: Arc<SpscRingBuffer<RuntimeMsg>>,
    snapshot_buf: Arc<SnapshotDoubleBuffer>,
    audio_ring: Arc<SpscRingBuffer<AudioEvent>>,
    dof_ring: Arc<SpscRingBuffer<DofEventRecord>>,
    dof_thread: thread::Thread,
) -> PinballMachine {
    let mut dof_tracker = DofTracker::default();
    dof_tracker.sync_layout(&machine);

    let start_instant = Instant::now();
    let mut wall_ticks: u64 = 0;
    let mut ticks_since_publish: u64 = 0;

    while !stop.load(Ordering::Acquire) {
        let had_msgs = drain_input_messages(
            &mut machine,
            &input_ring,
            &mut dof_tracker,
            &dof_ring,
            &dof_thread,
        );

        let elapsed_ns = start_instant.elapsed().as_nanos();
        let target_ticks = (elapsed_ns / TICK_NS) as u64;
        let mut due = target_ticks.saturating_sub(wall_ticks);
        if due > MAX_CATCHUP_TICKS {
            wall_ticks = target_ticks - MAX_CATCHUP_TICKS;
            due = MAX_CATCHUP_TICKS;
        }

        if due > 0 {
            for _ in 0..due {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                drain_input_messages(
                    &mut machine,
                    &input_ring,
                    &mut dof_tracker,
                    &dof_ring,
                    &dof_thread,
                );
                let executed = machine.step_us(DT_MICROSECONDS);
                wall_ticks = wall_ticks.saturating_add(1);
                if executed > 0 {
                    push_dof_events(&mut dof_tracker, &machine, &dof_ring, &dof_thread);
                }
                ticks_since_publish = ticks_since_publish.saturating_add(1);
                if ticks_since_publish >= SNAPSHOT_PUBLISH_INTERVAL_TICKS {
                    ticks_since_publish = 0;
                    publish_snapshot_and_audio(&mut machine, 1.0, &snapshot_buf, &audio_ring);
                }
            }
        } else {
            if had_msgs && ticks_since_publish > 0 {
                ticks_since_publish = 0;
                publish_snapshot_and_audio(&mut machine, 1.0, &snapshot_buf, &audio_ring);
            }
            let next_tick_ns = (wall_ticks as u128 + 1) * TICK_NS;
            let now_ns = start_instant.elapsed().as_nanos();
            if next_tick_ns > now_ns {
                let rem_ns = next_tick_ns - now_ns;
                if rem_ns > 70_000 {
                    thread::sleep(Duration::from_nanos(25_000));
                } else {
                    core::hint::spin_loop();
                }
            }
        }
    }

    // Flush any final queued inputs/commands and snapshot on clean shutdown.
    drain_input_messages(
        &mut machine,
        &input_ring,
        &mut dof_tracker,
        &dof_ring,
        &dof_thread,
    );
    publish_snapshot_and_audio(&mut machine, 1.0, &snapshot_buf, &audio_ring);
    machine
}
