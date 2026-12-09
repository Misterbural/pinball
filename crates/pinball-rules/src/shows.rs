use pinball_schema::{
    HardwareCommand, LampDef, LampKind, LampSnapshot, LampStateTarget, LightShowDef,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct LampRuntime {
    def: LampDef,
    current_color: [f32; 3],
    current_intensity: f32,
    start_color: [f32; 3],
    start_intensity: f32,
    target_color: [f32; 3],
    target_intensity: f32,
    fade_elapsed_s: f64,
    fade_total_s: f64,
    service_override: Option<([f32; 3], f32)>,
}

impl LampRuntime {
    fn new(def: LampDef) -> Self {
        let initial_intensity = match def.kind {
            LampKind::Gi => 0.65,
            _ => 0.0,
        };
        Self {
            current_color: def.default_color,
            current_intensity: initial_intensity,
            start_color: def.default_color,
            start_intensity: initial_intensity,
            target_color: def.default_color,
            target_intensity: initial_intensity,
            fade_elapsed_s: 0.0,
            fade_total_s: (def.rise_ms / 1000.0).max(0.0),
            def,
            service_override: None,
        }
    }

    fn base_idle(&self) -> ([f32; 3], f32, f64) {
        match self.def.kind {
            LampKind::Gi => (self.def.default_color, 0.75, self.def.rise_ms),
            _ => (self.def.default_color, 0.0, self.def.rise_ms),
        }
    }

    fn set_target(&mut self, color: [f32; 3], intensity: f32, fade_ms: f64) -> bool {
        let changed = (self.target_color[0] - color[0]).abs() > 1e-4
            || (self.target_color[1] - color[1]).abs() > 1e-4
            || (self.target_color[2] - color[2]).abs() > 1e-4
            || (self.target_intensity - intensity).abs() > 1e-4;
        if !changed {
            return false;
        }
        self.start_color = self.current_color;
        self.start_intensity = self.current_intensity;
        self.target_color = color;
        self.target_intensity = intensity.clamp(0.0, 2.0);
        let eff_fade_ms = if fade_ms > 0.0 {
            fade_ms
        } else {
            self.def.rise_ms
        };
        self.fade_total_s = (eff_fade_ms / 1000.0).max(0.0);
        self.fade_elapsed_s = 0.0;
        if self.fade_total_s <= 1e-6 {
            self.current_color = self.target_color;
            self.current_intensity = self.target_intensity;
        }
        true
    }

    fn tick(&mut self, dt_s: f64) {
        if self.fade_total_s <= 1e-6 {
            self.current_color = self.target_color;
            self.current_intensity = self.target_intensity;
            return;
        }
        if self.fade_elapsed_s < self.fade_total_s {
            self.fade_elapsed_s = (self.fade_elapsed_s + dt_s).min(self.fade_total_s);
            let t = (self.fade_elapsed_s / self.fade_total_s) as f32;
            for i in 0..3 {
                self.current_color[i] =
                    self.start_color[i] + (self.target_color[i] - self.start_color[i]) * t;
            }
            self.current_intensity =
                self.start_intensity + (self.target_intensity - self.start_intensity) * t;
        } else {
            self.current_color = self.target_color;
            self.current_intensity = self.target_intensity;
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveShow {
    def: LightShowDef,
    elapsed_s: f64,
    next_step_idx: usize,
    start_order: u64,
    lamp_targets: BTreeMap<String, LampStateTarget>,
}

impl ActiveShow {
    fn new(mut def: LightShowDef, start_order: u64) -> Self {
        def.steps
            .sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
        Self {
            def,
            elapsed_s: 0.0,
            next_step_idx: 0,
            start_order,
            lamp_targets: BTreeMap::new(),
        }
    }

    fn effective_duration_s(&self) -> f64 {
        if self.def.duration_s > 0.0 {
            self.def.duration_s
        } else {
            self.def
                .steps
                .last()
                .map(|s| s.time_s.max(0.05))
                .unwrap_or(0.05)
        }
    }
}

/// Declarative RGB LED, GI, flasher, and accent light show sequencer (`LM-4`, `RD-6`).
#[derive(Debug, Clone)]
pub struct LightShowSequencer {
    lamps: BTreeMap<String, LampRuntime>,
    lamp_order: Vec<String>,
    shows: BTreeMap<String, LightShowDef>,
    active_shows: Vec<ActiveShow>,
    next_order: u64,
    direct_targets: BTreeMap<String, LampStateTarget>,
    dirty: bool,
}

impl LightShowSequencer {
    pub fn new(lamp_defs: &[LampDef], show_defs: &[LightShowDef]) -> Self {
        let mut lamps = BTreeMap::new();
        let mut lamp_order = Vec::with_capacity(lamp_defs.len());
        for l in lamp_defs {
            lamp_order.push(l.id.clone());
            lamps.insert(l.id.clone(), LampRuntime::new(l.clone()));
        }
        let mut shows = BTreeMap::new();
        for s in show_defs {
            shows.insert(s.id.clone(), s.clone());
        }
        Self {
            lamps,
            lamp_order,
            shows,
            active_shows: Vec::new(),
            next_order: 1,
            direct_targets: BTreeMap::new(),
            dirty: false,
        }
    }

    pub fn start_show(&mut self, show_id: &str) -> bool {
        let Some(def) = self.shows.get(show_id).cloned() else {
            return false;
        };
        // Restart cleanly if already active.
        self.active_shows.retain(|s| s.def.id != show_id);
        let order = self.next_order;
        self.next_order = self.next_order.saturating_add(1);
        let mut show = ActiveShow::new(def, order);
        // Immediately apply time_s == 0 steps so t=0 shows take effect right away.
        Self::advance_show_steps(&mut show);
        self.active_shows.push(show);
        self.sort_active_shows();
        self.dirty = true;
        true
    }

    pub fn stop_show(&mut self, show_id: &str) -> bool {
        let before = self.active_shows.len();
        self.active_shows.retain(|s| s.def.id != show_id);
        let removed = self.active_shows.len() != before;
        if removed {
            self.dirty = true;
        }
        removed
    }

    pub fn stop_all_shows(&mut self) {
        if !self.active_shows.is_empty() {
            self.active_shows.clear();
            self.dirty = true;
        }
    }

    pub fn active_show_ids(&self) -> Vec<String> {
        self.active_shows
            .iter()
            .map(|s| s.def.id.clone())
            .collect()
    }

    pub fn set_lamp_direct(
        &mut self,
        lamp_id: &str,
        color: [f32; 3],
        intensity: f32,
        fade_ms: f64,
    ) {
        self.direct_targets.insert(
            lamp_id.to_string(),
            LampStateTarget {
                lamp_id: lamp_id.to_string(),
                color,
                intensity,
                fade_ms,
            },
        );
        self.dirty = true;
    }

    pub fn toggle_lamp_service(
        &mut self,
        lamp_id: &str,
        on: Option<bool>,
        color: Option<[f32; 3]>,
    ) -> HardwareCommand {
        let default_color = self
            .lamps
            .get(lamp_id)
            .map(|l| l.def.default_color)
            .unwrap_or([1.0, 1.0, 1.0]);
        let current_on = self
            .lamps
            .get(lamp_id)
            .map(|l| l.current_intensity > 0.05)
            .unwrap_or(false);
        let next_on = on.unwrap_or(!current_on);
        let resolved_color = color.unwrap_or(default_color);
        let intensity = if next_on { 1.0 } else { 0.0 };
        if let Some(lamp) = self.lamps.get_mut(lamp_id) {
            lamp.service_override = Some((resolved_color, intensity));
            lamp.set_target(resolved_color, intensity, 0.0);
        }
        HardwareCommand::LampSet {
            lamp_id: lamp_id.to_string(),
            color: resolved_color,
            intensity,
            fade_ms: 0.0,
        }
    }

    pub fn clear_service_overrides(&mut self) {
        for lamp in self.lamps.values_mut() {
            lamp.service_override = None;
        }
        self.dirty = true;
    }

    pub fn tick(&mut self, dt_s: f64) -> Vec<HardwareCommand> {
        let mut show_changed = self.dirty;
        self.dirty = false;

        let mut i = 0;
        while i < self.active_shows.len() {
            let show = &mut self.active_shows[i];
            show.elapsed_s += dt_s;
            if Self::advance_show_steps(show) {
                show_changed = true;
            }
            let dur = show.effective_duration_s();
            if show.elapsed_s >= dur {
                if show.def.looping && dur > 0.0 {
                    show.elapsed_s %= dur;
                    show.next_step_idx = 0;
                    if Self::advance_show_steps(show) {
                        show_changed = true;
                    }
                    i += 1;
                } else {
                    self.active_shows.remove(i);
                    show_changed = true;
                }
            } else {
                i += 1;
            }
        }

        let mut cmds = Vec::new();
        if show_changed {
            for lamp_id in &self.lamp_order {
                let Some(lamp) = self.lamps.get_mut(lamp_id) else {
                    continue;
                };
                if let Some((col, inten)) = lamp.service_override {
                    if lamp.set_target(col, inten, 0.0) {
                        cmds.push(HardwareCommand::LampSet {
                            lamp_id: lamp_id.clone(),
                            color: col,
                            intensity: inten,
                            fade_ms: 0.0,
                        });
                    }
                    continue;
                }

                // Highest-priority active show controlling this lamp wins.
                let mut chosen: Option<&LampStateTarget> = None;
                for show in &self.active_shows {
                    if let Some(target) = show.lamp_targets.get(lamp_id) {
                        chosen = Some(target);
                        break;
                    }
                }
                if chosen.is_none() {
                    chosen = self.direct_targets.get(lamp_id);
                }

                let (col, inten, fade_ms) = if let Some(t) = chosen {
                    (t.color, t.intensity, t.fade_ms)
                } else {
                    lamp.base_idle()
                };

                if lamp.set_target(col, inten, fade_ms) {
                    cmds.push(HardwareCommand::LampSet {
                        lamp_id: lamp_id.clone(),
                        color: col,
                        intensity: inten,
                        fade_ms,
                    });
                }
            }

            // Also forward direct lamp targets for lamp IDs not listed in wiring.lamps.
            for (lamp_id, target) in &self.direct_targets {
                if !self.lamps.contains_key(lamp_id) {
                    cmds.push(HardwareCommand::LampSet {
                        lamp_id: lamp_id.clone(),
                        color: target.color,
                        intensity: target.intensity,
                        fade_ms: target.fade_ms,
                    });
                }
            }
        }

        for lamp in self.lamps.values_mut() {
            lamp.tick(dt_s);
        }

        cmds
    }

    pub fn lamp_snapshots(&self) -> Vec<LampSnapshot> {
        self.lamp_order
            .iter()
            .filter_map(|id| self.lamps.get(id))
            .map(|l| LampSnapshot {
                id: l.def.id.clone(),
                color: l.current_color,
                intensity: l.current_intensity,
            })
            .collect()
    }

    fn sort_active_shows(&mut self) {
        self.active_shows.sort_by(|a, b| {
            b.def
                .priority
                .cmp(&a.def.priority)
                .then_with(|| b.start_order.cmp(&a.start_order))
        });
    }

    fn advance_show_steps(show: &mut ActiveShow) -> bool {
        let mut changed = false;
        while show.next_step_idx < show.def.steps.len() {
            let step = &show.def.steps[show.next_step_idx];
            if step.time_s <= show.elapsed_s + 1e-9 {
                for l in &step.lamps {
                    show.lamp_targets.insert(l.lamp_id.clone(), l.clone());
                }
                show.next_step_idx += 1;
                changed = true;
            } else {
                break;
            }
        }
        changed
    }
}
