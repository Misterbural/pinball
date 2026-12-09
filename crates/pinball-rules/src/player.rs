use pinball_schema::{GeneralRulesSettings, MultiplierDef, RulePresetDef, RulesDef};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Operator service overrides configurable via Factory/Tournament presets or Service Menu (`RG-4`, `UX-7`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OperatorSettingsOverride {
    pub balls_per_game: Option<u8>,
    pub max_players: Option<u8>,
    pub ball_save_s: Option<f64>,
    pub extra_balls_enabled: Option<bool>,
    pub max_extra_balls_per_ball: Option<u8>,
    pub tilt_warnings: Option<u8>,
    pub tilt_bob_sensitivity: Option<f64>,
    pub match_feature_enabled: Option<bool>,
    pub match_probability: Option<f64>,
    pub bonus_base: Option<u64>,
    pub tournament: Option<bool>,
}

/// Effective game settings resolved from `RulesDef.general`, preset, and operator overrides (`RG-1 .. RG-4`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    pub preset_id: String,
    pub tournament: bool,
    pub balls_per_game: u8,
    pub max_players: u8,
    pub ball_save_s: f64,
    pub extra_balls_enabled: bool,
    pub max_extra_balls_per_ball: u8,
    pub tilt_warnings: u8,
    pub tilt_bob_sensitivity: f64,
    pub match_feature_enabled: bool,
    pub match_probability: f64,
    pub bonus_base: u64,
}

impl EffectiveSettings {
    pub fn from_rules(rules: &RulesDef, tournament: bool) -> Self {
        let g = &rules.general;
        let mut eff = Self {
            preset_id: if tournament {
                "tournament".to_string()
            } else {
                "factory".to_string()
            },
            tournament,
            balls_per_game: g.balls_per_game.clamp(1, 5),
            max_players: g.max_players.clamp(1, 4),
            ball_save_s: g.ball_save_s.max(0.0),
            extra_balls_enabled: g.extra_balls_enabled,
            max_extra_balls_per_ball: g.max_extra_balls_per_ball,
            tilt_warnings: g.tilt_warnings,
            tilt_bob_sensitivity: g.tilt_bob_sensitivity.max(0.01),
            match_feature_enabled: g.match_feature_enabled,
            match_probability: g.match_probability.clamp(0.0, 1.0),
            bonus_base: g.bonus_base,
        };

        if let Some(preset) = select_preset(&rules.presets, tournament) {
            eff.apply_preset(preset);
        } else if tournament {
            // Sensible tournament fallback if table omitted an explicit tournament preset (UX-7).
            eff.extra_balls_enabled = false;
            eff.match_feature_enabled = false;
            eff.ball_save_s = eff.ball_save_s.min(4.0);
        }

        eff
    }

    pub fn apply_preset(&mut self, preset: &RulePresetDef) {
        self.preset_id = preset.id.clone();
        self.tournament = preset.is_tournament;
        let ov = &preset.overrides;
        if let Some(b) = ov.balls_per_game {
            self.balls_per_game = b.clamp(1, 5);
        }
        if let Some(bs) = ov.ball_save_s {
            self.ball_save_s = bs.max(0.0);
        }
        if let Some(eb) = ov.extra_balls_enabled {
            self.extra_balls_enabled = eb;
        }
        if let Some(tw) = ov.tilt_warnings {
            self.tilt_warnings = tw;
        }
        if let Some(mf) = ov.match_feature_enabled {
            self.match_feature_enabled = mf;
        }
    }

    pub fn apply_operator_overrides(&mut self, ov: &OperatorSettingsOverride) {
        if let Some(b) = ov.balls_per_game {
            self.balls_per_game = b.clamp(1, 5);
        }
        if let Some(mp) = ov.max_players {
            self.max_players = mp.clamp(1, 4);
        }
        if let Some(bs) = ov.ball_save_s {
            self.ball_save_s = bs.max(0.0);
        }
        if let Some(eb) = ov.extra_balls_enabled {
            self.extra_balls_enabled = eb;
        }
        if let Some(meb) = ov.max_extra_balls_per_ball {
            self.max_extra_balls_per_ball = meb;
        }
        if let Some(tw) = ov.tilt_warnings {
            self.tilt_warnings = tw;
        }
        if let Some(tbs) = ov.tilt_bob_sensitivity {
            self.tilt_bob_sensitivity = tbs.max(0.01);
        }
        if let Some(mf) = ov.match_feature_enabled {
            self.match_feature_enabled = mf;
        }
        if let Some(mp) = ov.match_probability {
            self.match_probability = mp.clamp(0.0, 1.0);
        }
        if let Some(bb) = ov.bonus_base {
            self.bonus_base = bb;
        }
        if let Some(t) = ov.tournament {
            self.tournament = t;
        }
    }

    pub fn from_general(g: &GeneralRulesSettings, tournament: bool) -> Self {
        Self {
            preset_id: if tournament {
                "tournament".to_string()
            } else {
                "factory".to_string()
            },
            tournament,
            balls_per_game: g.balls_per_game.clamp(1, 5),
            max_players: g.max_players.clamp(1, 4),
            ball_save_s: g.ball_save_s.max(0.0),
            extra_balls_enabled: g.extra_balls_enabled,
            max_extra_balls_per_ball: g.max_extra_balls_per_ball,
            tilt_warnings: g.tilt_warnings,
            tilt_bob_sensitivity: g.tilt_bob_sensitivity.max(0.01),
            match_feature_enabled: g.match_feature_enabled,
            match_probability: g.match_probability.clamp(0.0, 1.0),
            bonus_base: g.bonus_base,
        }
    }
}

fn select_preset(presets: &[RulePresetDef], tournament: bool) -> Option<&RulePresetDef> {
    let target_id = if tournament { "tournament" } else { "factory" };
    presets
        .iter()
        .find(|p| p.id == target_id && p.is_tournament == tournament)
        .or_else(|| presets.iter().find(|p| p.is_tournament == tournament))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempMultiplierBoost {
    pub delta: f64,
    pub remaining_s: f64,
}

/// Runtime state for a configurable multiplier (`RG-5 .. RG-7`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiplierRuntime {
    pub def: MultiplierDef,
    pub base_value: f64,
    pub temp_boosts: Vec<TempMultiplierBoost>,
}

impl MultiplierRuntime {
    pub fn new(def: MultiplierDef) -> Self {
        let clamped = def.initial_value.clamp(def.min_value, def.max_value);
        Self {
            def,
            base_value: clamped,
            temp_boosts: Vec::new(),
        }
    }

    pub fn effective_value(&self) -> f64 {
        let temp_sum: f64 = self.temp_boosts.iter().map(|b| b.delta).sum();
        (self.base_value + temp_sum).clamp(self.def.min_value, self.def.max_value)
    }

    pub fn adjust(&mut self, delta: f64, temporary_s: Option<f64>) {
        if let Some(dur) = temporary_s {
            if dur > 0.0 {
                self.temp_boosts.push(TempMultiplierBoost {
                    delta,
                    remaining_s: dur,
                });
                return;
            }
        }
        self.base_value = (self.base_value + delta).clamp(self.def.min_value, self.def.max_value);
    }

    pub fn set_value(&mut self, value: f64) {
        self.temp_boosts.clear();
        self.base_value = value.clamp(self.def.min_value, self.def.max_value);
    }

    pub fn tick(&mut self, dt_s: f64) {
        if self.temp_boosts.is_empty() {
            return;
        }
        for boost in &mut self.temp_boosts {
            boost.remaining_s -= dt_s;
        }
        self.temp_boosts.retain(|b| b.remaining_s > 0.0);
    }

    pub fn on_ball_end(&mut self) {
        self.temp_boosts.clear();
        if self.def.reset_on_ball_end || !self.def.permanent_persistent_across_balls {
            self.base_value = self
                .def
                .initial_value
                .clamp(self.def.min_value, self.def.max_value);
        }
    }

    pub fn on_mode_fail(&mut self) {
        self.temp_boosts.clear();
        if self.def.reset_on_mode_fail {
            self.base_value = self
                .def
                .initial_value
                .clamp(self.def.min_value, self.def.max_value);
        }
    }

    pub fn is_excluded(&self, source_mode: Option<&str>, active_modes: &[String], tags: &[String]) -> bool {
        if let Some(src) = source_mode {
            if self.def.excluded_modes.iter().any(|m| m == src) {
                return true;
            }
        }
        if active_modes
            .iter()
            .any(|am| self.def.excluded_modes.iter().any(|em| em == am))
        {
            return true;
        }
        if tags
            .iter()
            .any(|t| self.def.excluded_scoring_tags.iter().any(|et| et == t))
        {
            return true;
        }
        false
    }
}

/// End-of-ball bonus breakdown (`RG-3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BonusBreakdown {
    pub base: u64,
    pub multiplier: u64,
    pub total: u64,
    pub forfeited_by_tilt: bool,
}

/// End-of-game match draw result (`RG-2`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchResult {
    pub drawn_digits: u8,
    pub winning_players: Vec<u8>,
}

/// Saved per-player persistent mode state across balls and alternating turns (`LM-10`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PersistentModeSnapshot {
    pub state_machines: BTreeMap<String, String>,
    pub counters: BTreeMap<String, f64>,
}

/// Per-player state preserved across balls and player turns (`RG-1 .. RG-7`, `LM-10`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub player_number: u8,
    pub score: u64,
    pub extra_balls: u8,
    pub extra_balls_earned_this_ball: u8,
    pub bonus_value: u64,
    pub bonus_multiplier: u64,
    pub last_bonus: Option<BonusBreakdown>,
    pub flags: BTreeSet<String>,
    pub persistent_active_modes: BTreeSet<String>,
    pub persistent_mode_data: BTreeMap<String, PersistentModeSnapshot>,
    pub persistent_counters: BTreeMap<String, f64>,
    pub mode_completions: BTreeMap<String, u32>,
    pub unlocked_wizards: BTreeSet<String>,
    pub multipliers: BTreeMap<String, MultiplierRuntime>,
    pub shots_made: u64,
}

impl PlayerState {
    pub fn new(player_number: u8, defs: &[MultiplierDef], bonus_base: u64) -> Self {
        let mut multipliers = BTreeMap::new();
        for def in defs {
            multipliers.insert(def.id.clone(), MultiplierRuntime::new(def.clone()));
        }
        Self {
            player_number,
            score: 0,
            extra_balls: 0,
            extra_balls_earned_this_ball: 0,
            bonus_value: bonus_base,
            bonus_multiplier: 1,
            last_bonus: None,
            flags: BTreeSet::new(),
            persistent_active_modes: BTreeSet::new(),
            persistent_mode_data: BTreeMap::new(),
            persistent_counters: BTreeMap::new(),
            mode_completions: BTreeMap::new(),
            unlocked_wizards: BTreeSet::new(),
            multipliers,
            shots_made: 0,
        }
    }

    pub fn effective_multiplier(
        &self,
        multiplier_ids: &[String],
        tags: &[String],
        source_mode: Option<&str>,
        active_modes: &[String],
    ) -> f64 {
        if multiplier_ids.is_empty() {
            return 1.0;
        }
        let mut factor = 1.0_f64;
        let apply_all = multiplier_ids.iter().any(|id| id == "*" || id == "all");
        if apply_all {
            for mult in self.multipliers.values() {
                if !mult.is_excluded(source_mode, active_modes, tags) {
                    factor *= mult.effective_value();
                }
            }
            return factor;
        }

        for id in multiplier_ids {
            if let Some(mult) = self.multipliers.get(id) {
                if !mult.is_excluded(source_mode, active_modes, tags) {
                    factor *= mult.effective_value();
                }
            }
        }
        factor
    }

    pub fn add_score(
        &mut self,
        base_points: u64,
        multiplier_ids: &[String],
        tags: &[String],
        source_mode: Option<&str>,
        active_modes: &[String],
    ) -> u64 {
        let factor = self.effective_multiplier(multiplier_ids, tags, source_mode, active_modes);
        let awarded = ((base_points as f64) * factor).round().max(0.0) as u64;
        self.score = self.score.saturating_add(awarded);
        awarded
    }

    pub fn finalize_ball_bonus(&mut self, tilted: bool, base_reset: u64) -> BonusBreakdown {
        let breakdown = if tilted {
            BonusBreakdown {
                base: self.bonus_value,
                multiplier: self.bonus_multiplier,
                total: 0,
                forfeited_by_tilt: true,
            }
        } else {
            let total = self.bonus_value.saturating_mul(self.bonus_multiplier.max(1));
            self.score = self.score.saturating_add(total);
            BonusBreakdown {
                base: self.bonus_value,
                multiplier: self.bonus_multiplier.max(1),
                total,
                forfeited_by_tilt: false,
            }
        };

        self.last_bonus = Some(breakdown.clone());
        self.bonus_value = base_reset;
        self.bonus_multiplier = 1;
        self.extra_balls_earned_this_ball = 0;

        for mult in self.multipliers.values_mut() {
            mult.on_ball_end();
        }
        breakdown
    }

    pub fn tick_multipliers(&mut self, dt_s: f64) {
        for mult in self.multipliers.values_mut() {
            mult.tick(dt_s);
        }
    }
}

/// Manages 1–4 alternating players, 1–5 balls, ball save, tilt, bonus, and match (`RG-1 .. RG-7`).
#[derive(Debug, Clone)]
pub struct PlayerManager {
    pub settings: EffectiveSettings,
    pub players: Vec<PlayerState>,
    pub current_player_idx: usize,
    pub current_ball: u8,
    pub balls_in_play: u8,
    pub ball_save_remaining_s: f64,
    pub ball_save_counting: bool,
    pub tilt_warnings: u8,
    pub tilted: bool,
    pub match_result: Option<MatchResult>,
    multiplier_defs: Vec<MultiplierDef>,
}

impl PlayerManager {
    pub fn new(rules: &RulesDef, num_players: u8, tournament: bool) -> Self {
        let settings = EffectiveSettings::from_rules(rules, tournament);
        let count = num_players.clamp(1, settings.max_players.clamp(1, 4));
        let players = (1..=count)
            .map(|n| PlayerState::new(n, &rules.multipliers, settings.bonus_base))
            .collect();
        Self {
            settings,
            players,
            current_player_idx: 0,
            current_ball: 1,
            balls_in_play: 0,
            ball_save_remaining_s: 0.0,
            ball_save_counting: false,
            tilt_warnings: 0,
            tilted: false,
            match_result: None,
            multiplier_defs: rules.multipliers.clone(),
        }
    }

    pub fn reset_for_new_game(&mut self, rules: &RulesDef, num_players: u8, tournament: bool) {
        self.settings = EffectiveSettings::from_rules(rules, tournament);
        self.multiplier_defs = rules.multipliers.clone();
        let count = num_players.clamp(1, self.settings.max_players.clamp(1, 4));
        self.players = (1..=count)
            .map(|n| PlayerState::new(n, &self.multiplier_defs, self.settings.bonus_base))
            .collect();
        self.current_player_idx = 0;
        self.current_ball = 1;
        self.balls_in_play = 1;
        self.ball_save_remaining_s = self.settings.ball_save_s;
        self.ball_save_counting = false;
        self.tilt_warnings = 0;
        self.tilted = false;
        self.match_result = None;
    }

    pub fn add_player_if_allowed(&mut self) -> bool {
        let max_p = self.settings.max_players.clamp(1, 4) as usize;
        if self.current_ball == 1 && self.players.len() < max_p {
            let next_num = (self.players.len() + 1) as u8;
            self.players.push(PlayerState::new(
                next_num,
                &self.multiplier_defs,
                self.settings.bonus_base,
            ));
            true
        } else {
            false
        }
    }

    pub fn num_players(&self) -> u8 {
        self.players.len() as u8
    }

    pub fn current_player_number(&self) -> u8 {
        (self.current_player_idx + 1) as u8
    }

    pub fn current_player(&self) -> &PlayerState {
        &self.players[self.current_player_idx]
    }

    pub fn current_player_mut(&mut self) -> &mut PlayerState {
        &mut self.players[self.current_player_idx]
    }

    pub fn scores(&self) -> Vec<u64> {
        self.players.iter().map(|p| p.score).collect()
    }

    pub fn award_extra_ball(&mut self, count: u8) -> u8 {
        if !self.settings.extra_balls_enabled || count == 0 {
            return 0;
        }
        let max_eb = self.settings.max_extra_balls_per_ball;
        let player = self.current_player_mut();
        let available = max_eb.saturating_sub(player.extra_balls_earned_this_ball);
        let granted = count.min(available);
        player.extra_balls = player.extra_balls.saturating_add(granted);
        player.extra_balls_earned_this_ball =
            player.extra_balls_earned_this_ball.saturating_add(granted);
        granted
    }

    pub fn extend_ball_save(&mut self, seconds: f64) {
        if seconds > 0.0 {
            self.ball_save_remaining_s += seconds;
        }
    }

    pub fn start_ball_save_countdown(&mut self) {
        if self.ball_save_remaining_s > 0.0 {
            self.ball_save_counting = true;
        }
    }

    pub fn tick(&mut self, dt_s: f64) {
        if self.ball_save_counting && self.ball_save_remaining_s > 0.0 {
            self.ball_save_remaining_s = (self.ball_save_remaining_s - dt_s).max(0.0);
        }
        self.current_player_mut().tick_multipliers(dt_s);
    }

    /// Registers a tilt warning; returns `(new_warnings, newly_tilted)`.
    pub fn register_tilt_warning(&mut self) -> (u8, bool) {
        if self.tilted {
            return (self.tilt_warnings, false);
        }
        self.tilt_warnings = self.tilt_warnings.saturating_add(1);
        if self.tilt_warnings > self.settings.tilt_warnings {
            self.tilted = true;
            self.ball_save_remaining_s = 0.0;
            self.ball_save_counting = false;
            (self.tilt_warnings, true)
        } else {
            (self.tilt_warnings, false)
        }
    }

    pub fn force_tilt(&mut self) -> bool {
        if self.tilted {
            return false;
        }
        self.tilted = true;
        self.tilt_warnings = self.settings.tilt_warnings.saturating_add(1);
        self.ball_save_remaining_s = 0.0;
        self.ball_save_counting = false;
        true
    }

    /// Computes deterministic end-of-game match draw (`00, 10, .., 90`) without OS RNG (`RG-2`).
    pub fn compute_match(&mut self, time_us: u64) -> Option<MatchResult> {
        if !self.settings.match_feature_enabled || self.settings.tournament {
            self.match_result = None;
            return None;
        }
        // Deterministic SplitMix64 hash over scores, ball count, and timestamp.
        let mut x = time_us ^ (self.players.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        for p in &self.players {
            x = x.wrapping_add(p.score).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^= x >> 30;
        }
        x ^= x >> 27;
        x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;

        let drawn_digits = ((x % 10) * 10) as u8;
        let winning_players: Vec<u8> = self
            .players
            .iter()
            .filter(|p| (p.score % 100) as u8 == drawn_digits)
            .map(|p| p.player_number)
            .collect();

        let res = MatchResult {
            drawn_digits,
            winning_players,
        };
        self.match_result = Some(res.clone());
        Some(res)
    }

    /// Advances turn to shoot-again / next player / next ball / game over after ball drains to 0.
    pub fn advance_after_ball_end(&mut self, time_us: u64) -> BallAdvanceOutcome {
        let base_reset = self.settings.bonus_base;
        let tilted = self.tilted;
        let bonus = self.current_player_mut().finalize_ball_bonus(tilted, base_reset);

        let used_extra_ball = if self.current_player().extra_balls > 0 {
            self.current_player_mut().extra_balls -= 1;
            true
        } else {
            false
        };

        if used_extra_ball {
            self.prepare_ball_start();
            return BallAdvanceOutcome::ExtraBall {
                bonus,
                player: self.current_player_number(),
                ball: self.current_ball,
            };
        }

        let next_idx = self.current_player_idx + 1;
        if next_idx < self.players.len() {
            self.current_player_idx = next_idx;
            self.prepare_ball_start();
            return BallAdvanceOutcome::NextPlayer {
                bonus,
                player: self.current_player_number(),
                ball: self.current_ball,
            };
        }

        self.current_player_idx = 0;
        if self.current_ball < self.settings.balls_per_game {
            self.current_ball += 1;
            self.prepare_ball_start();
            BallAdvanceOutcome::NextBall {
                bonus,
                player: self.current_player_number(),
                ball: self.current_ball,
            }
        } else {
            self.balls_in_play = 0;
            self.tilted = false;
            self.tilt_warnings = 0;
            self.ball_save_remaining_s = 0.0;
            self.ball_save_counting = false;
            let match_res = self.compute_match(time_us);
            BallAdvanceOutcome::GameOver {
                bonus,
                match_result: match_res,
            }
        }
    }

    fn prepare_ball_start(&mut self) {
        self.balls_in_play = 1;
        self.tilt_warnings = 0;
        self.tilted = false;
        self.ball_save_remaining_s = self.settings.ball_save_s;
        self.ball_save_counting = false;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BallAdvanceOutcome {
    ExtraBall {
        bonus: BonusBreakdown,
        player: u8,
        ball: u8,
    },
    NextPlayer {
        bonus: BonusBreakdown,
        player: u8,
        ball: u8,
    },
    NextBall {
        bonus: BonusBreakdown,
        player: u8,
        ball: u8,
    },
    GameOver {
        bonus: BonusBreakdown,
        match_result: Option<MatchResult>,
    },
}
