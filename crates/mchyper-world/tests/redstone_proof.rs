use std::time::Instant;

use mchyper_core::BlockPos;
use mchyper_world::redstone::{Facing, RedstoneKind, RedstoneNetwork};
use mchyper_world::sim::pos_key;

#[test]
fn wire_attenuation_lever_off_zero_ghost_power_and_f5_sleep() {
    let mut net = RedstoneNetwork::new();
    let lever = BlockPos::new(0, 64, 0);
    net.place(lever, RedstoneKind::Lever { on: false });

    for x in 1..=16 {
        net.place(BlockPos::new(x, 64, 0), RedstoneKind::Wire);
    }
    // Lamp beside wire 15 (power 1) lights when lever is ON; lamp past wire 16 (power 0) stays dark.
    let lit_lamp = BlockPos::new(15, 64, 1);
    let far_lamp = BlockPos::new(17, 64, 0);
    net.place(lit_lamp, RedstoneKind::Lamp);
    net.place(far_lamp, RedstoneKind::Lamp);

    // Flip Lever ON: exact 15, 14, ..., 1, 0 attenuation and Lamp lit.
    net.set_lever(lever, true);
    for (idx, x) in (1..=16).enumerate() {
        let expected = 15u8.saturating_sub(idx as u8);
        assert_eq!(
            net.power_at(BlockPos::new(x, 64, 0)),
            expected,
            "wire at x={x} should have power {expected}"
        );
    }
    assert!(net.is_lamp_lit(lit_lamp));
    assert!(!net.is_lamp_lit(far_lamp));
    assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());

    // 50 idle ticks must all sleep in O(1) via F5 sleep with zero wire scans.
    for _ in 0..50 {
        let report = net.tick();
        assert!(report.slept_f5, "expected F5 sleep on idle tick {}", report.tick);
        assert_eq!(report.wires_evaluated, 0);
        assert_eq!(report.scheduled_fired, 0);
        assert_eq!(report.active_components, 0);
    }

    // Flip Lever OFF: zero ghost power, bit-exact match with scratch oracle, Lamp turns OFF.
    net.set_lever(lever, false);
    for x in 1..=16 {
        assert_eq!(
            net.power_at(BlockPos::new(x, 64, 0)),
            0,
            "ghost power remained at x={x}"
        );
    }
    assert!(!net.is_lamp_lit(lit_lamp));
    let scratch = net.recompute_wire_power_from_scratch();
    assert_eq!(net.wire_power_map(), scratch);
    for x in 1..=16 {
        assert_eq!(scratch.get(&pos_key(BlockPos::new(x, 64, 0))), Some(&0));
    }
}

#[test]
fn repeater_chain_signal_boost_and_exact_tick_delay() {
    let mut net = RedstoneNetwork::new();
    let lever = BlockPos::new(0, 64, 0);
    net.place(lever, RedstoneKind::Lever { on: false });

    // Span 1: x = 1..=12, Repeater 1 (1 tick) at x = 13
    for x in 1..=12 {
        net.place(BlockPos::new(x, 64, 0), RedstoneKind::Wire);
    }
    let rep1 = BlockPos::new(13, 64, 0);
    net.place(
        rep1,
        RedstoneKind::Repeater {
            facing: Facing::East,
            delay_ticks: 1,
        },
    );

    // Span 2: x = 14..=25, Repeater 2 (2 ticks) at x = 26
    for x in 14..=25 {
        net.place(BlockPos::new(x, 64, 0), RedstoneKind::Wire);
    }
    let rep2 = BlockPos::new(26, 64, 0);
    net.place(
        rep2,
        RedstoneKind::Repeater {
            facing: Facing::East,
            delay_ticks: 2,
        },
    );

    // Span 3: x = 27..=38, Repeater 3 (4 ticks) at x = 39
    for x in 27..=38 {
        net.place(BlockPos::new(x, 64, 0), RedstoneKind::Wire);
    }
    let rep3 = BlockPos::new(39, 64, 0);
    net.place(
        rep3,
        RedstoneKind::Repeater {
            facing: Facing::East,
            delay_ticks: 4,
        },
    );

    // Output wire at x = 40 feeding Lamp at x = 41
    let end_wire = BlockPos::new(40, 64, 0);
    let end_lamp = BlockPos::new(41, 64, 0);
    net.place(end_wire, RedstoneKind::Wire);
    net.place(end_lamp, RedstoneKind::Lamp);

    // Flip Lever ON at tick 0: span 1 powers immediately, repeaters have not fired yet.
    net.set_lever(lever, true);
    assert_eq!(net.power_at(BlockPos::new(1, 64, 0)), 15);
    assert_eq!(net.power_at(BlockPos::new(12, 64, 0)), 4);
    assert_eq!(net.power_at(BlockPos::new(14, 64, 0)), 0);
    assert!(!net.is_lamp_lit(end_lamp));

    // Tick 1: Repeater 1 fires -> Span 2 boosts back to 15.
    let r1 = net.tick();
    assert_eq!(r1.tick, 1);
    assert!(!r1.slept_f5);
    assert_eq!(r1.scheduled_fired, 1);
    assert_eq!(net.power_at(BlockPos::new(14, 64, 0)), 15);
    assert_eq!(net.power_at(BlockPos::new(25, 64, 0)), 4);
    assert!(!net.is_lamp_lit(end_lamp));

    // Tick 2: waiting on Repeater 2 (delay 2 -> due at tick 3).
    let r2 = net.tick();
    assert_eq!(r2.tick, 2);
    assert!(r2.slept_f5);
    assert!(!net.is_lamp_lit(end_lamp));

    // Tick 3 (1 + 2): Repeater 2 fires -> Span 3 boosts back to 15.
    let r3 = net.tick();
    assert_eq!(r3.tick, 3);
    assert!(!r3.slept_f5);
    assert_eq!(r3.scheduled_fired, 1);
    assert_eq!(net.power_at(BlockPos::new(27, 64, 0)), 15);
    assert_eq!(net.power_at(BlockPos::new(38, 64, 0)), 4);
    assert!(!net.is_lamp_lit(end_lamp));

    // Ticks 4..=6: waiting on Repeater 3 (delay 4 -> due at tick 7).
    for expected_tick in 4..=6 {
        let r = net.tick();
        assert_eq!(r.tick, expected_tick);
        assert!(r.slept_f5);
        assert!(!net.is_lamp_lit(end_lamp));
    }

    // Tick 7 (1 + 2 + 4): Repeater 3 fires -> boosts end wire to 15 and lights Lamp on EXACT tick 7.
    let r7 = net.tick();
    assert_eq!(r7.tick, 7);
    assert!(!r7.slept_f5);
    assert_eq!(r7.scheduled_fired, 1);
    assert_eq!(net.power_at(end_wire), 15);
    assert!(net.is_lamp_lit(end_lamp));
    assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());
}

#[test]
fn torch_inverter_and_1000_idle_network_bench() {
    // Part A: Torch inverter (0 -> 15, 15 -> 0) with 1-tick delay.
    let mut inv_net = RedstoneNetwork::new();
    let lever = BlockPos::new(0, 64, 0);
    let torch = BlockPos::new(1, 64, 0);
    let out_wire = BlockPos::new(2, 64, 0);
    let lamp = BlockPos::new(3, 64, 0);

    inv_net.place(lever, RedstoneKind::Lever { on: false });
    inv_net.place(
        torch,
        RedstoneKind::Torch {
            facing: Facing::East,
        },
    );
    inv_net.place(out_wire, RedstoneKind::Wire);
    inv_net.place(lamp, RedstoneKind::Lamp);

    // Input == 0 -> Torch outputs 15.
    assert_eq!(inv_net.power_at(torch), 15);
    assert_eq!(inv_net.power_at(out_wire), 15);
    assert!(inv_net.is_lamp_lit(lamp));

    // Flip input to 15 -> 1-tick delay -> Torch outputs 0.
    inv_net.set_lever(lever, true);
    assert_eq!(inv_net.power_at(torch), 15);
    let t1 = inv_net.tick();
    assert!(!t1.slept_f5);
    assert_eq!(t1.scheduled_fired, 1);
    assert_eq!(inv_net.power_at(torch), 0);
    assert_eq!(inv_net.power_at(out_wire), 0);
    assert!(!inv_net.is_lamp_lit(lamp));

    // Flip input back to 0 -> 1-tick delay -> Torch outputs 15.
    inv_net.set_lever(lever, false);
    let t2 = inv_net.tick();
    assert!(!t2.slept_f5);
    assert_eq!(t2.scheduled_fired, 1);
    assert_eq!(inv_net.power_at(torch), 15);
    assert_eq!(inv_net.power_at(out_wire), 15);
    assert!(inv_net.is_lamp_lit(lamp));

    // Part B: 100 independent 16-block wire circuits (1,600 wires) -> 200 idle ticks in < 1 ms.
    let mut bench_net = RedstoneNetwork::new();
    for circuit in 0..100 {
        let z = circuit * 3;
        let on = circuit % 2 == 0;
        bench_net.place(BlockPos::new(0, 64, z), RedstoneKind::Lever { on });
        for x in 1..=16 {
            bench_net.place(BlockPos::new(x, 64, z), RedstoneKind::Wire);
        }
        bench_net.place(BlockPos::new(15, 64, z + 1), RedstoneKind::Lamp);
    }

    let start = Instant::now();
    for _ in 0..200 {
        let report = bench_net.tick();
        assert!(report.slept_f5);
        assert_eq!(report.wires_evaluated, 0);
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_micros() < 1_000,
        "200 idle ticks over 1,600 wires took {:?} (>= 1 ms)",
        elapsed
    );
}

#[test]
fn dual_source_partial_turn_off_and_wire_removal_matches_scratch_oracle() {
    let mut net = RedstoneNetwork::new();
    let lever_a = BlockPos::new(0, 64, 0);
    let lever_b = BlockPos::new(10, 64, 2);
    net.place(lever_a, RedstoneKind::Lever { on: true });
    net.place(lever_b, RedstoneKind::Lever { on: true });

    // Diamond/branch topology joining at (5, 64, 0) -> (5, 64, 2) -> (10, 64, 2)
    for x in 1..=8 {
        net.place(BlockPos::new(x, 64, 0), RedstoneKind::Wire);
    }
    for z in 1..=2 {
        net.place(BlockPos::new(5, 64, z), RedstoneKind::Wire);
    }
    for x in 6..=9 {
        net.place(BlockPos::new(x, 64, 2), RedstoneKind::Wire);
    }
    assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());

    // Turn off Lever A: Lever B must cleanly re-seed the shared junction without ghost power.
    net.set_lever(lever_a, false);
    assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());
    assert_eq!(net.power_at(BlockPos::new(1, 64, 0)), 5);

    // Cut the middle bridge wire at (5, 64, 1): north branch drops to 0 cleanly.
    net.remove(BlockPos::new(5, 64, 1));
    assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());
    for x in 1..=8 {
        assert_eq!(net.power_at(BlockPos::new(x, 64, 0)), 0);
    }
    assert_eq!(net.power_at(BlockPos::new(9, 64, 2)), 15);
}

#[test]
fn repeater_torch_clock_oscillator_determinism() {
    let mut net = RedstoneNetwork::new();
    // Loop: Torch(East) at (1,64,0) -> Wire (2,64,0) -> Wire (2,64,1)
    //       -> Repeater(West, delay 2) at (1,64,1) -> Wire (0,64,1) -> Wire (0,64,0) [Torch back input]
    let torch = BlockPos::new(1, 64, 0);
    net.place(
        torch,
        RedstoneKind::Torch {
            facing: Facing::East,
        },
    );
    net.place(BlockPos::new(2, 64, 0), RedstoneKind::Wire);
    net.place(BlockPos::new(2, 64, 1), RedstoneKind::Wire);
    net.place(
        BlockPos::new(1, 64, 1),
        RedstoneKind::Repeater {
            facing: Facing::West,
            delay_ticks: 2,
        },
    );
    net.place(BlockPos::new(0, 64, 1), RedstoneKind::Wire);
    net.place(BlockPos::new(0, 64, 0), RedstoneKind::Wire);

    let mut torch_history = Vec::new();
    for _ in 0..12 {
        net.tick();
        torch_history.push(net.power_at(torch) > 0);
        assert_eq!(net.wire_power_map(), net.recompute_wire_power_from_scratch());
    }
    // Period = 2 * (1 torch tick + 2 repeater ticks) = 6 ticks: 3 true, 3 false, repeating.
    assert_eq!(
        torch_history,
        vec![
            true, true, false, false, false, true, true, true, false, false, false, true
        ]
    );
}
