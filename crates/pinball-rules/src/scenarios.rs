use crate::RulesEngine;
use pinball_schema::{
    HardwareCommand, ScenarioAction, ScenarioDef, SwitchEvent, TablePackage, DT_MICROSECONDS,
    DT_SECONDS,
};
use serde::{Deserialize, Serialize};

/// Result of executing a single scripted `ScenarioDef` headlessly through `RulesEngine` (`LM-13`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScenarioReport {
    pub scenario_id: String,
    pub scenario_name: String,
    pub passed: bool,
    pub failures: Vec<String>,
    pub final_score: u64,
    pub scores: Vec<u64>,
    pub active_modes: Vec<String>,
    pub emitted_events: Vec<String>,
    pub hardware_commands: Vec<HardwareCommand>,
}

/// Runs a single scripted switch/input scenario headlessly without physics (`LM-13`).
pub fn run_scenario(table: &TablePackage, scenario: &ScenarioDef) -> ScenarioReport {
    let mut engine = RulesEngine::new(table, scenario.num_players, scenario.tournament);
    engine.start_game(scenario.num_players, scenario.tournament);

    let mut all_cmds = engine.drain_pending_commands();
    let mut time_us: u64 = 0;

    for step in &scenario.steps {
        if step.dt_ms > 0 {
            advance_ms(&mut engine, &mut time_us, step.dt_ms, &mut all_cmds);
        }
        match &step.action {
            ScenarioAction::Switch { switch_id, closed } => {
                let sw = SwitchEvent {
                    tick: time_us / DT_MICROSECONDS,
                    time_us,
                    switch_id: switch_id.clone(),
                    closed: *closed,
                };
                all_cmds.extend(engine.process_switch_events(&[sw], time_us));
            }
            ScenarioAction::Input { input } => {
                all_cmds.extend(engine.process_input_event(*input, time_us));
            }
            ScenarioAction::WaitMs { ms } => {
                if *ms > 0 {
                    advance_ms(&mut engine, &mut time_us, *ms, &mut all_cmds);
                }
            }
        }
    }

    let lcd = engine.lcd_snapshot();
    let active_modes = engine.active_modes();
    let final_score = engine.current_player_score();
    let exp = &scenario.expectations;
    let mut failures = Vec::new();

    if let Some(min_score) = exp.min_score {
        if final_score < min_score {
            failures.push(format!(
                "expected min_score >= {min_score}, got {final_score}"
            ));
        }
    }
    if let Some(exact_score) = exp.exact_score {
        if final_score != exact_score {
            failures.push(format!(
                "expected exact_score == {exact_score}, got {final_score}"
            ));
        }
    }
    for mode_id in &exp.active_modes {
        if !active_modes.iter().any(|m| m == mode_id) {
            failures.push(format!(
                "expected active mode '{mode_id}', active modes were {:?}",
                active_modes
            ));
        }
    }
    for mode_id in &exp.inactive_modes {
        if active_modes.iter().any(|m| m == mode_id) {
            failures.push(format!("expected mode '{mode_id}' to be inactive"));
        }
    }
    for flag in &exp.flags_set {
        if !engine.is_flag_set(flag) {
            failures.push(format!("expected flag '{flag}' to be set"));
        }
    }
    for (counter_id, expected_val) in &exp.counters {
        match engine.counter_value(counter_id) {
            Some(actual) => {
                if (actual - expected_val).abs() > 1e-3 {
                    failures.push(format!(
                        "expected counter '{counter_id}' == {expected_val}, got {actual}"
                    ));
                }
            }
            None => {
                failures.push(format!("expected counter '{counter_id}' to exist"));
            }
        }
    }
    if let Some(bip) = exp.balls_in_play {
        if engine.balls_in_play() != bip {
            failures.push(format!(
                "expected balls_in_play == {bip}, got {}",
                engine.balls_in_play()
            ));
        }
    }
    if let Some(ball) = exp.current_ball {
        if lcd.current_ball != ball {
            failures.push(format!(
                "expected current_ball == {ball}, got {}",
                lcd.current_ball
            ));
        }
    }
    if let Some(player) = exp.current_player {
        if lcd.current_player != player {
            failures.push(format!(
                "expected current_player == {player}, got {}",
                lcd.current_player
            ));
        }
    }

    ScenarioReport {
        scenario_id: scenario.id.clone(),
        scenario_name: scenario.name.clone(),
        passed: failures.is_empty(),
        failures,
        final_score,
        scores: lcd.scores,
        active_modes,
        emitted_events: engine.journal().emitted_event_names(),
        hardware_commands: all_cmds,
    }
}

/// Runs every `ScenarioDef` declared in `table.rules.scenarios` (`LM-13`).
pub fn run_all_scenarios(table: &TablePackage) -> Vec<ScenarioReport> {
    table
        .rules
        .scenarios
        .iter()
        .map(|s| run_scenario(table, s))
        .collect()
}

fn advance_ms(
    engine: &mut RulesEngine,
    time_us: &mut u64,
    ms: u64,
    out_cmds: &mut Vec<HardwareCommand>,
) {
    let ticks = ms.saturating_mul(10); // 10 ticks per ms at 10 kHz
    for _ in 0..ticks {
        *time_us = time_us.saturating_add(DT_MICROSECONDS);
        out_cmds.extend(engine.tick(DT_SECONDS, *time_us));
    }
}
