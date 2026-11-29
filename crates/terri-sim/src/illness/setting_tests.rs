//! The common illness setting ([IL-settings] in
//! `docs/specs/2026-11-28-illness.md`) and its command.
use super::tests::{kind, set_clock, world_with, DAY, ROLL};
use super::*;
use crate::activity_log::LogKind;
use crate::Sim;
use terri_core::{CommandQueue, SimCommand};

fn push(sim: &mut Sim, command: SimCommand) {
    sim.world_mut().resource_mut::<CommandQueue>().push(command);
}

fn ended(sim: &Sim) -> Vec<(u32, i32)> {
    sim.activity_log()
        .records()
        .filter(|record| record.kind() == Some(LogKind::IllnessEnded))
        .map(|record| (record.actor(), record.value(1)))
        .collect()
}

/// [IL-settings] item 3: switching off ends every common illness in the
/// minute the command applies, and no roll happens while it is off.
#[test]
fn switching_common_illness_off_ends_current_illnesses_and_stops_rolls() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 0.0)], 3);
    super::start(sim.world_mut(), people[0], 1, 0, 6);
    super::start(sim.world_mut(), people[2], 1, 0, 6);
    set_clock(&mut sim, DAY + 60);
    push(&mut sim, SimCommand::SetCommonIllness { enabled: false });
    sim.tick();
    assert!(!sim.common_illness_enabled());
    assert!(sim.world().resource::<Illnesses>().rows().next().is_none());
    assert_eq!(
        ended(&sim),
        vec![
            (people[0].0, EndReason::SettingOff as i32),
            (people[2].0, EndReason::SettingOff as i32)
        ]
    );
    let rolls = sim.illness_diagnostics().origin_rolls;
    set_clock(&mut sim, DAY + ROLL - 1);
    sim.tick();
    assert_eq!(
        sim.illness_diagnostics().origin_rolls,
        rolls,
        "no roll while off"
    );
}

/// [IL-settings] item 4: switching on rolls nothing until the next roll
/// minute, then once per well housemate and kind.
#[test]
fn switching_it_on_resumes_at_the_next_roll_minute() {
    let (mut sim, _) = world_with(vec![kind(1, 3, 6, 0.0), kind(2, 7, 14, 0.0)], 3);
    push(&mut sim, SimCommand::SetCommonIllness { enabled: false });
    sim.tick();
    for day in 0..2 {
        set_clock(&mut sim, day * DAY + ROLL - 1);
        sim.tick();
    }
    assert_eq!(
        sim.illness_diagnostics().origin_rolls,
        0,
        "off for two days"
    );
    set_clock(&mut sim, 2 * DAY + 720);
    push(&mut sim, SimCommand::SetCommonIllness { enabled: true });
    sim.tick();
    assert!(sim.common_illness_enabled());
    assert_eq!(sim.illness_diagnostics().origin_rolls, 0, "nothing at noon");
    set_clock(&mut sim, 2 * DAY + ROLL - 1);
    sim.tick();
    assert_eq!(sim.illness_diagnostics().origin_rolls, 6);
}

/// Review focus 2: "off, then on" in one drain applies in queue order, so
/// it ends every common illness and the next roll still happens.
#[test]
fn off_then_on_in_one_drain_applies_in_queue_order() {
    let (mut sim, people) = world_with(vec![kind(1, 3, 6, 0.0)], 2);
    super::start(sim.world_mut(), people[1], 1, 0, 6);
    set_clock(&mut sim, ROLL - 2);
    push(&mut sim, SimCommand::SetCommonIllness { enabled: false });
    push(&mut sim, SimCommand::SetCommonIllness { enabled: true });
    sim.tick();
    assert!(sim.common_illness_enabled());
    assert_eq!(
        ended(&sim),
        vec![(people[1].0, EndReason::SettingOff as i32)]
    );
    sim.tick();
    assert_eq!(sim.illness_diagnostics().origin_rolls, 2, "both now well");
}
