use pinball_schema::{
    AudioChannel, AudioEvent, AudioEventKind, CoilDef, FaultAlert, HardwareCommand, LampDef,
    LampSnapshot, MotorDef, SwitchDef, SwitchEvent, SwitchSnapshot, Vec3, WiringDef,
    DT_MICROSECONDS,
};
use std::collections::BTreeMap;

/// Runtime switch state with configurable debounce, scan latency, and service override (LM-1, LM-6).
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchState {
    pub def: SwitchDef,
    /// Current logical activation from physics (`true` = actuated).
    pub raw_active: bool,
    /// Auto-release timestamp in µs for momentary physical hits (`pulse_switch`).
    pulse_until_us: Option<u64>,
    /// Candidate debounced state (after XOR with `normally_closed`) and when it started.
    candidate_closed: bool,
    candidate_since_us: u64,
    /// Debounced electrical state.
    pub debounced_closed: bool,
    /// Pending latency delivery `(deliver_at_us, closed)`.
    pending_delivery: Option<(u64, bool)>,
    /// Latest state reported to rules/UI.
    pub reported_closed: bool,
    pub last_change_us: u64,
    /// Optional manual service test override.
    pub service_override: Option<bool>,
}

impl SwitchState {
    pub fn from_def(def: SwitchDef) -> Self {
        let idle = def.normally_closed;
        Self {
            def,
            raw_active: false,
            pulse_until_us: None,
            candidate_closed: idle,
            candidate_since_us: 0,
            debounced_closed: idle,
            pending_delivery: None,
            reported_closed: idle,
            last_change_us: 0,
            service_override: None,
        }
    }

    #[inline]
    fn effective_target_closed(&self) -> bool {
        if let Some(ov) = self.service_override {
            ov
        } else {
            self.raw_active ^ self.def.normally_closed
        }
    }
}

/// Runtime coil driver supporting pulse duration, PWM hold, min-off cooling, and service fire (LM-2).
#[derive(Debug, Clone, PartialEq)]
pub struct CoilDriverState {
    pub def: CoilDef,
    pub pulse_remaining_s: f64,
    pub pulse_power: f64,
    pub hold_pwm: f64,
    pub min_off_remaining_s: f64,
    pub pulsed_this_tick: bool,
}

impl CoilDriverState {
    pub fn from_def(def: CoilDef) -> Self {
        Self {
            def,
            pulse_remaining_s: 0.0,
            pulse_power: 0.0,
            hold_pwm: 0.0,
            min_off_remaining_s: 0.0,
            pulsed_this_tick: false,
        }
    }

    #[inline]
    pub fn is_pulsing(&self) -> bool {
        self.pulse_remaining_s > 0.0
    }

    #[inline]
    pub fn is_energized(&self) -> bool {
        self.pulse_remaining_s > 0.0 || self.hold_pwm > 0.0
    }

    /// Normalized drive level `[0.0, 1.0+]` (pulse power takes precedence over PWM hold).
    #[inline]
    pub fn effective_drive(&self) -> f64 {
        if self.pulse_remaining_s > 0.0 {
            self.pulse_power
        } else {
            self.hold_pwm
        }
    }
}

/// Runtime RGB LED / GI / flasher state with smooth rise/fall interpolation (LM-4).
#[derive(Debug, Clone, PartialEq)]
pub struct LampState {
    pub def: LampDef,
    pub current_color: [f32; 3],
    pub current_intensity: f32,
    pub target_color: [f32; 3],
    pub target_intensity: f32,
    pub fade_rate_per_s: f32,
    pub service_override: Option<([f32; 3], f32)>,
}

impl LampState {
    pub fn from_def(def: LampDef) -> Self {
        let rate = 1000.0 / (def.rise_ms.max(4.0) as f32);
        let default_color = def.default_color;
        Self {
            def,
            current_color: default_color,
            current_intensity: 0.0,
            target_color: default_color,
            target_intensity: 0.0,
            fade_rate_per_s: rate,
            service_override: None,
        }
    }
}

/// Runtime motor command channel (LM-5).
#[derive(Debug, Clone, PartialEq)]
pub struct MotorDriverState {
    pub def: MotorDef,
    pub target_pos: f64,
}

impl MotorDriverState {
    pub fn from_def(def: MotorDef) -> Self {
        Self {
            def,
            target_pos: 0.0,
        }
    }
}

/// Virtual hardware abstraction layer separating physics from game rules (LM-1 .. LM-6).
///
/// The rules engine interacts exclusively through timestamped `SwitchEvent`s and
/// `HardwareCommand`s while local hardware rules (flippers, slingshots, pop bumpers)
/// run directly at 10 kHz inside `PhysicsWorld` (LM-3).
#[derive(Debug, Clone)]
pub struct VirtualHardware {
    wiring: WiringDef,
    switches: Vec<SwitchState>,
    coils: Vec<CoilDriverState>,
    lamps: Vec<LampState>,
    motors: Vec<MotorDriverState>,
    switch_idx: BTreeMap<String, usize>,
    coil_idx: BTreeMap<String, usize>,
    lamp_idx: BTreeMap<String, usize>,
    motor_idx: BTreeMap<String, usize>,
    pub flippers_enabled: bool,
    pending_switches: Vec<SwitchEvent>,
    pending_audio: Vec<AudioEvent>,
    pending_faults: Vec<FaultAlert>,
}

impl VirtualHardware {
    pub fn from_wiring(wiring: &WiringDef) -> Self {
        let mut switch_idx = BTreeMap::new();
        let mut switches = Vec::with_capacity(wiring.switches.len());
        for (i, sw) in wiring.switches.iter().enumerate() {
            switch_idx.insert(sw.id.clone(), i);
            switches.push(SwitchState::from_def(sw.clone()));
        }

        let mut coil_idx = BTreeMap::new();
        let mut coils = Vec::with_capacity(wiring.coils.len());
        for (i, c) in wiring.coils.iter().enumerate() {
            coil_idx.insert(c.id.clone(), i);
            coils.push(CoilDriverState::from_def(c.clone()));
        }

        let mut lamp_idx = BTreeMap::new();
        let mut lamps = Vec::with_capacity(wiring.lamps.len());
        for (i, l) in wiring.lamps.iter().enumerate() {
            lamp_idx.insert(l.id.clone(), i);
            lamps.push(LampState::from_def(l.clone()));
        }

        let mut motor_idx = BTreeMap::new();
        let mut motors = Vec::with_capacity(wiring.motors.len());
        for (i, m) in wiring.motors.iter().enumerate() {
            motor_idx.insert(m.id.clone(), i);
            motors.push(MotorDriverState::from_def(m.clone()));
        }

        Self {
            wiring: wiring.clone(),
            switches,
            coils,
            lamps,
            motors,
            switch_idx,
            coil_idx,
            lamp_idx,
            motor_idx,
            flippers_enabled: true,
            pending_switches: Vec::new(),
            pending_audio: Vec::new(),
            pending_faults: Vec::new(),
        }
    }

    pub fn wiring(&self) -> &WiringDef {
        &self.wiring
    }

    #[inline]
    pub fn switch_index(&self, id: &str) -> Option<usize> {
        self.switch_idx.get(id).copied()
    }

    #[inline]
    pub fn coil_index(&self, id: &str) -> Option<usize> {
        self.coil_idx.get(id).copied()
    }

    #[inline]
    pub fn lamp_index(&self, id: &str) -> Option<usize> {
        self.lamp_idx.get(id).copied()
    }

    #[inline]
    pub fn motor_index(&self, id: &str) -> Option<usize> {
        self.motor_idx.get(id).copied()
    }

    #[inline]
    pub fn switches(&self) -> &[SwitchState] {
        &self.switches
    }

    #[inline]
    pub fn coils(&self) -> &[CoilDriverState] {
        &self.coils
    }

    #[inline]
    pub fn coil(&self, idx: usize) -> Option<&CoilDriverState> {
        self.coils.get(idx)
    }

    #[inline]
    pub fn lamps(&self) -> &[LampState] {
        &self.lamps
    }

    #[inline]
    pub fn motors(&self) -> &[MotorDriverState] {
        &self.motors
    }

    pub fn motor_target(&self, idx: usize) -> f64 {
        self.motors.get(idx).map_or(0.0, |m| m.target_pos)
    }

    pub fn set_motor_target(&mut self, idx: usize, target_pos: f64) {
        if let Some(m) = self.motors.get_mut(idx) {
            m.target_pos = target_pos.clamp(0.0, 1.0);
        }
    }

    /// Sets raw physical activation state of a switch (`active = true` means physically actuated).
    #[inline]
    pub fn set_raw_switch(&mut self, idx: usize, active: bool) {
        if let Some(sw) = self.switches.get_mut(idx) {
            if sw.pulse_until_us.is_none() {
                sw.raw_active = active;
            }
        }
    }

    /// Latches a momentary physical switch hit long enough to cleanly clear `debounce_ms` (LM-1).
    #[inline]
    pub fn pulse_switch(&mut self, idx: usize, tick: u64, min_hold_us: u64) {
        if let Some(sw) = self.switches.get_mut(idx) {
            let now_us = tick.saturating_mul(DT_MICROSECONDS);
            let debounce_us = (sw.def.debounce_ms.max(0.0) * 1000.0) as u64;
            let hold = min_hold_us.max(debounce_us + 2_000);
            sw.raw_active = true;
            sw.pulse_until_us = Some(now_us.saturating_add(hold));
        }
    }

    /// Fires a coil pulse respecting `min_off_ms` protection. Returns `true` if fired.
    pub fn fire_coil_idx(
        &mut self,
        idx: usize,
        duration_ms: Option<f64>,
        power: f64,
        pos: Vec3,
    ) -> bool {
        let Some(c) = self.coils.get_mut(idx) else {
            return false;
        };
        if c.min_off_remaining_s > 0.0 && !c.is_pulsing() {
            return false;
        }
        let dur_ms = duration_ms.unwrap_or(c.def.pulse_ms).max(0.5);
        c.pulse_remaining_s = dur_ms * 0.001;
        c.pulse_power = power.clamp(0.0, 2.0);
        c.pulsed_this_tick = true;
        self.pending_audio.push(AudioEvent {
            kind: AudioEventKind::Coil,
            surface: None,
            pos,
            impulse: c.def.max_force * c.pulse_power * 0.02,
            speed: 0.0,
            cue_id: Some(c.def.id.clone()),
            channel: AudioChannel::Mechanical,
        });
        true
    }

    pub fn hold_coil_idx(&mut self, idx: usize, pwm: f64) {
        if let Some(c) = self.coils.get_mut(idx) {
            c.hold_pwm = pwm.clamp(0.0, 1.0);
        }
    }

    pub fn end_coil_pulse_idx(&mut self, idx: usize) {
        if let Some(c) = self.coils.get_mut(idx) {
            c.pulse_remaining_s = 0.0;
        }
    }

    pub fn release_coil_idx(&mut self, idx: usize) {
        if let Some(c) = self.coils.get_mut(idx) {
            if c.pulse_remaining_s > 0.0 || c.hold_pwm > 0.0 {
                c.min_off_remaining_s = (c.def.min_off_ms.max(0.0)) * 0.001;
            }
            c.pulse_remaining_s = 0.0;
            c.hold_pwm = 0.0;
            c.pulse_power = 0.0;
        }
    }

    pub fn push_audio(&mut self, ev: AudioEvent) {
        if self.pending_audio.len() >= 256 {
            self.pending_audio.drain(0..128);
        }
        self.pending_audio.push(ev);
    }

    pub fn push_fault(&mut self, alert: FaultAlert) {
        if self.pending_faults.len() >= 64 {
            self.pending_faults.remove(0);
        }
        self.pending_faults.push(alert);
    }

    /// Processes hardware-level commands (lamps, coils, motors, audio cues, flipper enable).
    pub fn apply_command(&mut self, cmd: &HardwareCommand, _tick: u64) {
        match cmd {
            HardwareCommand::CoilPulse {
                coil_id,
                duration_ms,
                power,
            } => {
                if let Some(idx) = self.coil_index(coil_id) {
                    self.fire_coil_idx(idx, Some(*duration_ms), *power, Vec3::ZERO);
                }
            }
            HardwareCommand::CoilHold { coil_id, pwm } => {
                if let Some(idx) = self.coil_index(coil_id) {
                    self.hold_coil_idx(idx, *pwm);
                }
            }
            HardwareCommand::CoilRelease { coil_id } => {
                if let Some(idx) = self.coil_index(coil_id) {
                    self.release_coil_idx(idx);
                }
            }
            HardwareCommand::MotorMoveTo {
                motor_id,
                target_pos,
            } => {
                if let Some(idx) = self.motor_index(motor_id) {
                    self.set_motor_target(idx, *target_pos);
                }
            }
            HardwareCommand::LampSet {
                lamp_id,
                color,
                intensity,
                fade_ms,
            } => {
                if let Some(idx) = self.lamp_index(lamp_id) {
                    let l = &mut self.lamps[idx];
                    l.target_color = *color;
                    l.target_intensity = intensity.clamp(0.0, 2.0);
                    let ms = if *fade_ms > 0.0 {
                        *fade_ms
                    } else {
                        l.def.rise_ms.max(4.0)
                    };
                    l.fade_rate_per_s = 1000.0 / (ms as f32);
                }
            }
            HardwareCommand::FlippersEnable { enabled } => {
                self.flippers_enabled = *enabled;
            }
            HardwareCommand::AudioTrigger {
                cue_id,
                channel,
                gain,
                ..
            } => {
                self.pending_audio.push(AudioEvent {
                    kind: AudioEventKind::Cue,
                    surface: None,
                    pos: Vec3::ZERO,
                    impulse: *gain as f64,
                    speed: 0.0,
                    cue_id: Some(cue_id.clone()),
                    channel: *channel,
                });
            }
            // Handled at PhysicsWorld / Mechanisms level:
            HardwareCommand::DropTargetReset { .. }
            | HardwareCommand::DropPostSet { .. }
            | HardwareCommand::ShakerPulse { .. }
            | HardwareCommand::LaunchBall { .. }
            | HardwareCommand::KickTrough { .. } => {}
        }
    }

    /// Steps switch debounce/latency queues, coil pulse timers, and lamp fades for 1 tick (`dt`).
    pub fn step(&mut self, dt: f64, tick: u64) {
        let now_us = tick.saturating_mul(DT_MICROSECONDS);

        // 1. Switch debounce + scan latency (LM-1)
        for sw in &mut self.switches {
            if let Some(until) = sw.pulse_until_us {
                if now_us >= until {
                    sw.raw_active = false;
                    sw.pulse_until_us = None;
                }
            }

            let target_closed = sw.effective_target_closed();
            if target_closed == sw.candidate_closed
                && sw.candidate_closed == sw.debounced_closed
                && sw.pending_delivery.is_none()
            {
                continue;
            }
            if target_closed != sw.candidate_closed {
                sw.candidate_closed = target_closed;
                sw.candidate_since_us = now_us;
            }

            let debounce_us = (sw.def.debounce_ms.max(0.0) * 1000.0) as u64;
            if sw.candidate_closed != sw.debounced_closed
                && now_us.saturating_sub(sw.candidate_since_us) >= debounce_us
            {
                sw.debounced_closed = sw.candidate_closed;
                let latency_us = (sw.def.latency_ms.max(0.0) * 1000.0) as u64;
                sw.pending_delivery =
                    Some((now_us.saturating_add(latency_us), sw.debounced_closed));
            }

            if let Some((deliver_at, new_closed)) = sw.pending_delivery {
                if now_us >= deliver_at {
                    sw.pending_delivery = None;
                    if new_closed != sw.reported_closed {
                        sw.reported_closed = new_closed;
                        sw.last_change_us = now_us;
                        self.pending_switches.push(SwitchEvent {
                            tick,
                            time_us: now_us,
                            switch_id: sw.def.id.clone(),
                            closed: new_closed,
                        });
                        if self.pending_audio.len() >= 256 {
                            self.pending_audio.drain(0..128);
                        }
                        self.pending_audio.push(AudioEvent {
                            kind: AudioEventKind::Switch,
                            surface: None,
                            pos: Vec3::ZERO,
                            impulse: if new_closed { 0.3 } else { 0.1 },
                            speed: 0.0,
                            cue_id: Some(sw.def.id.clone()),
                            channel: AudioChannel::Mechanical,
                        });
                    }
                }
            }
        }

        // 2. Coil timers
        for c in &mut self.coils {
            c.pulsed_this_tick = false;
            if c.pulse_remaining_s > 0.0 {
                c.pulse_remaining_s = (c.pulse_remaining_s - dt).max(0.0);
                if c.pulse_remaining_s <= 0.0 && c.hold_pwm <= 0.0 {
                    c.min_off_remaining_s = (c.def.min_off_ms.max(0.0)) * 0.001;
                }
            } else if c.min_off_remaining_s > 0.0 {
                c.min_off_remaining_s = (c.min_off_remaining_s - dt).max(0.0);
            }
        }

        // 3. Lamp rise/fall fades (LM-4)
        let dt_f32 = dt as f32;
        for l in &mut self.lamps {
            let (tgt_col, tgt_int) = l
                .service_override
                .unwrap_or((l.target_color, l.target_intensity));
            if l.current_intensity == tgt_int && l.current_color == tgt_col {
                continue;
            }
            let step = l.fade_rate_per_s * dt_f32;
            for ch in 0..3 {
                let diff = tgt_col[ch] - l.current_color[ch];
                if diff.abs() <= step {
                    l.current_color[ch] = tgt_col[ch];
                } else {
                    l.current_color[ch] += diff.signum() * step;
                }
            }
            let diff_i = tgt_int - l.current_intensity;
            if diff_i.abs() <= step {
                l.current_intensity = tgt_int;
            } else {
                l.current_intensity += diff_i.signum() * step;
            }
        }
    }

    pub fn drain_switch_events(&mut self) -> Vec<SwitchEvent> {
        core::mem::take(&mut self.pending_switches)
    }

    pub fn pending_audio_events(&self) -> &[AudioEvent] {
        &self.pending_audio
    }

    pub fn drain_audio_events(&mut self) -> Vec<AudioEvent> {
        core::mem::take(&mut self.pending_audio)
    }

    pub fn drain_fault_alerts(&mut self) -> Vec<FaultAlert> {
        core::mem::take(&mut self.pending_faults)
    }

    pub fn switch_is_closed(&self, id: &str) -> bool {
        self.switch_index(id)
            .and_then(|i| self.switches.get(i))
            .is_some_and(|s| s.reported_closed)
    }

    pub fn switch_snapshots(&self) -> Vec<SwitchSnapshot> {
        self.switches
            .iter()
            .map(|s| SwitchSnapshot {
                id: s.def.id.clone(),
                closed: s.reported_closed,
                last_change_us: s.last_change_us,
            })
            .collect()
    }

    pub fn lamp_snapshots(&self) -> Vec<LampSnapshot> {
        self.lamps
            .iter()
            .map(|l| LampSnapshot {
                id: l.def.id.clone(),
                color: l.current_color,
                intensity: l.current_intensity,
            })
            .collect()
    }

    pub fn active_coils(&self) -> Vec<String> {
        self.coils
            .iter()
            .filter(|c| c.is_energized())
            .map(|c| c.def.id.clone())
            .collect()
    }

    /// Service menu helper: manually fires a coil pulse (LM-6, UX-13).
    pub fn service_fire_coil(
        &mut self,
        coil_id: &str,
        duration_ms: Option<f64>,
        _tick: u64,
    ) -> bool {
        if let Some(idx) = self.coil_index(coil_id) {
            self.coils[idx].min_off_remaining_s = 0.0;
            self.fire_coil_idx(idx, duration_ms, 1.0, Vec3::ZERO)
        } else {
            false
        }
    }

    /// Service menu helper: toggles or sets a lamp color/intensity override (LM-6, UX-13).
    pub fn service_toggle_lamp(
        &mut self,
        lamp_id: &str,
        on: Option<bool>,
        color: Option<[f32; 3]>,
    ) -> bool {
        let Some(idx) = self.lamp_index(lamp_id) else {
            return false;
        };
        let l = &mut self.lamps[idx];
        let next_on = match on {
            Some(b) => b,
            None => l
                .service_override
                .map_or(l.target_intensity < 0.5, |(_, i)| i < 0.5),
        };
        if next_on {
            let col = color.unwrap_or(l.def.default_color);
            l.service_override = Some((col, 1.0));
        } else {
            l.service_override = None;
        }
        true
    }

    /// Service menu helper: overrides a physical switch state and emits `SwitchEvent` (LM-6, UX-13).
    pub fn service_trigger_switch(&mut self, switch_id: &str, closed: bool, tick: u64) -> bool {
        let Some(idx) = self.switch_index(switch_id) else {
            return false;
        };
        let now_us = tick.saturating_mul(DT_MICROSECONDS);
        let sw = &mut self.switches[idx];
        sw.service_override = Some(closed);
        sw.debounced_closed = closed;
        sw.candidate_closed = closed;
        sw.pending_delivery = None;
        if sw.reported_closed != closed {
            sw.reported_closed = closed;
            sw.last_change_us = now_us;
            self.pending_switches.push(SwitchEvent {
                tick,
                time_us: now_us,
                switch_id: sw.def.id.clone(),
                closed,
            });
        }
        true
    }

    /// Clears a manual service switch override so physics controls the switch again.
    pub fn service_clear_switch_override(&mut self, switch_id: &str) -> bool {
        let Some(idx) = self.switch_index(switch_id) else {
            return false;
        };
        self.switches[idx].service_override = None;
        true
    }
}
