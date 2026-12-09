use pinball_schema::{InputEvent, VideoModeConfig, VideoModeSnapshot, VideoTargetSnapshot};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct VideoTarget {
    id: u32,
    lane: u32,
    y: f64,
    speed_y: f64,
    active: bool,
}

#[derive(Debug, Clone)]
struct ActiveVideoMode {
    config: VideoModeConfig,
    lanes: u32,
    player_lane: u32,
    score: u64,
    time_remaining_s: f64,
    targets: Vec<VideoTarget>,
    next_target_id: u32,
    spawn_accum_s: f64,
    rng_state: u64,
    left_held: bool,
    right_held: bool,
    hold_repeat_s: f64,
    wave_cleared_bonus_awarded: bool,
}

#[derive(Debug, Clone, Default)]
pub struct VideoTickResult {
    pub score_delta: u64,
    pub ended_event: Option<String>,
    pub ended_title: Option<String>,
    pub reenable_coils: bool,
}

/// Playable arcade mini-game executed from `VideoModeConfig` (`RD-8`, `PI-1`).
///
/// Emits normalized `[0.0, 1.0]` coordinates in `VideoModeSnapshot` (`y = 0.0` top -> `1.0` bottom).
#[derive(Debug, Clone)]
pub struct VideoModeRunner {
    configs: BTreeMap<String, VideoModeConfig>,
    order: Vec<String>,
    active: Option<ActiveVideoMode>,
}

impl VideoModeRunner {
    pub fn new(configs: &[VideoModeConfig]) -> Self {
        let mut map = BTreeMap::new();
        let mut order = Vec::new();
        for c in configs {
            order.push(c.id.clone());
            map.insert(c.id.clone(), c.clone());
        }
        Self {
            configs: map,
            order,
            active: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn pauses_physical_coils(&self) -> bool {
        self.active
            .as_ref()
            .map(|a| a.config.pause_physical_coils)
            .unwrap_or(false)
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active.as_ref().map(|a| a.config.id.as_str())
    }

    pub fn active_title(&self) -> Option<&str> {
        self.active.as_ref().map(|a| a.config.title.as_str())
    }

    pub fn start(&mut self, video_mode_id: &str, seed_hint: u64) -> Option<bool> {
        let cfg = self.configs.get(video_mode_id)?.clone();
        let lanes = cfg.lanes_or_width.max(3);
        let center_lane = lanes / 2;
        let mut rng_state = seed_hint ^ 0xA076_1D64_78BD_642F;
        for b in cfg.id.as_bytes() {
            rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(*b as u64);
        }
        if rng_state == 0 {
            rng_state = 1;
        }

        let mut vm = ActiveVideoMode {
            lanes,
            player_lane: center_lane,
            score: 0,
            time_remaining_s: cfg.duration_s.max(1.0),
            targets: Vec::new(),
            next_target_id: 1,
            spawn_accum_s: 0.0,
            rng_state,
            left_held: false,
            right_held: false,
            hold_repeat_s: 0.0,
            wave_cleared_bonus_awarded: false,
            config: cfg,
        };
        Self::spawn_wave(&mut vm);
        let pause_coils = vm.config.pause_physical_coils;
        self.active = Some(vm);
        Some(pause_coils)
    }

    pub fn start_for_event(&mut self, event_name: &str, seed_hint: u64) -> Option<(String, bool)> {
        if self.active.is_some() {
            return None;
        }
        for id in &self.order {
            if let Some(cfg) = self.configs.get(id) {
                if cfg.start_events.iter().any(|ev| ev == event_name) {
                    let id_clone = cfg.id.clone();
                    let pause_coils = self.start(&id_clone, seed_hint)?;
                    return Some((id_clone, pause_coils));
                }
            }
        }
        None
    }

    /// Cancels an active video mode (e.g., on tilt or drain). Returns `true` if coils should be re-enabled.
    pub fn cancel(&mut self) -> bool {
        if let Some(vm) = self.active.take() {
            vm.config.pause_physical_coils
        } else {
            false
        }
    }

    /// Processes a player input while video mode is active; returns points scored immediately.
    pub fn handle_input(&mut self, input: InputEvent) -> u64 {
        let Some(vm) = self.active.as_mut() else {
            return 0;
        };
        match input {
            InputEvent::LeftFlipper(pressed) | InputEvent::VideoLeft(pressed) => {
                let rising = pressed && !vm.left_held;
                vm.left_held = pressed;
                if rising {
                    vm.player_lane = vm.player_lane.saturating_sub(1);
                    vm.hold_repeat_s = 0.18;
                }
                0
            }
            InputEvent::RightFlipper(pressed) | InputEvent::VideoRight(pressed) => {
                let rising = pressed && !vm.right_held;
                vm.right_held = pressed;
                if rising {
                    vm.player_lane = (vm.player_lane + 1).min(vm.lanes - 1);
                    vm.hold_repeat_s = 0.18;
                }
                0
            }
            InputEvent::ActionButton(true) | InputEvent::VideoFire(true) => {
                // Fire down the player's current lane and hit the closest active target.
                let lane = vm.player_lane;
                let mut best_idx: Option<usize> = None;
                let mut best_y = -1.0_f64;
                for (idx, t) in vm.targets.iter().enumerate() {
                    if t.active && t.lane == lane && t.y > best_y {
                        best_y = t.y;
                        best_idx = Some(idx);
                    }
                }
                if let Some(idx) = best_idx {
                    vm.targets[idx].active = false;
                    let mut awarded = vm.config.points_per_hit;
                    let all_cleared = vm.targets.iter().all(|t| !t.active);
                    if all_cleared && !vm.wave_cleared_bonus_awarded {
                        awarded = awarded.saturating_add(vm.config.completion_bonus);
                        vm.wave_cleared_bonus_awarded = true;
                        Self::spawn_wave(vm);
                    }
                    vm.score = vm.score.saturating_add(awarded);
                    awarded
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    pub fn tick(&mut self, dt_s: f64) -> VideoTickResult {
        let Some(vm) = self.active.as_mut() else {
            return VideoTickResult::default();
        };

        vm.time_remaining_s = (vm.time_remaining_s - dt_s).max(0.0);

        // Held flipper auto-repeat for smooth continuous lane traversal.
        if vm.left_held ^ vm.right_held {
            vm.hold_repeat_s -= dt_s;
            if vm.hold_repeat_s <= 0.0 {
                if vm.left_held {
                    vm.player_lane = vm.player_lane.saturating_sub(1);
                } else if vm.right_held {
                    vm.player_lane = (vm.player_lane + 1).min(vm.lanes - 1);
                }
                vm.hold_repeat_s = 0.14;
            }
        }

        // Advance active targets smoothly toward bottom and recycle missed ones.
        for t in &mut vm.targets {
            if !t.active {
                continue;
            }
            t.y += t.speed_y * dt_s;
            if t.y >= 0.96 {
                t.active = false;
            }
        }
        vm.targets.retain(|t| t.active);

        vm.spawn_accum_s += dt_s;
        if vm.targets.is_empty() || vm.spawn_accum_s >= 1.25 {
            vm.spawn_accum_s = 0.0;
            Self::spawn_target(vm);
        }

        if vm.time_remaining_s <= 0.0 {
            let finished = self.active.take().unwrap();
            return VideoTickResult {
                score_delta: 0,
                ended_event: (!finished.config.end_event.is_empty())
                    .then_some(finished.config.end_event),
                ended_title: Some(finished.config.title),
                reenable_coils: finished.config.pause_physical_coils,
            };
        }

        VideoTickResult::default()
    }

    pub fn snapshot(&self) -> Option<VideoModeSnapshot> {
        let vm = self.active.as_ref()?;
        let lanes_f = vm.lanes as f64;
        Some(VideoModeSnapshot {
            active: true,
            title: vm.config.title.clone(),
            score: vm.score,
            time_remaining_s: vm.time_remaining_s,
            player_x: (vm.player_lane as f64 + 0.5) / lanes_f,
            targets: vm
                .targets
                .iter()
                .map(|t| VideoTargetSnapshot {
                    id: t.id,
                    lane_or_x: (t.lane as f64 + 0.5) / lanes_f,
                    y: t.y,
                    active: t.active,
                })
                .collect(),
        })
    }

    fn next_rand(rng_state: &mut u64) -> u64 {
        *rng_state = rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn spawn_wave(vm: &mut ActiveVideoMode) {
        vm.wave_cleared_bonus_awarded = false;
        let count = vm.lanes.min(4);
        for i in 0..count {
            let r = Self::next_rand(&mut vm.rng_state);
            let lane = ((r as u32).wrapping_add(i)) % vm.lanes;
            let id = vm.next_target_id;
            vm.next_target_id = vm.next_target_id.saturating_add(1);
            vm.targets.push(VideoTarget {
                id,
                lane,
                y: 0.10 + 0.10 * (i as f64),
                speed_y: 0.10 + 0.02 * ((r >> 8) % 4) as f64,
                active: true,
            });
        }
    }

    fn spawn_target(vm: &mut ActiveVideoMode) {
        if vm.targets.len() >= (vm.lanes as usize).saturating_mul(2) {
            return;
        }
        let r = Self::next_rand(&mut vm.rng_state);
        let lane = (r as u32) % vm.lanes;
        let id = vm.next_target_id;
        vm.next_target_id = vm.next_target_id.saturating_add(1);
        vm.targets.push(VideoTarget {
            id,
            lane,
            y: 0.08,
            speed_y: 0.11 + 0.02 * ((r >> 8) % 4) as f64,
            active: true,
        });
    }
}
