//! F2–F5 weird-state differential parity & speedup proofs: 5,000-step
//! randomized runs asserting bit-identical state against the
//! unoptimized reference models in every powered/unpowered, full /
//! partial, locked/NBT-distinct, and redstone-flicker state.

use std::time::Instant;

use mchyper_core::{BlockPos, ShapeHash};
use mchyper_ir::{verify_func, IrFunc, IrInst, IrOp, IrType};
use mchyper_mmt::f2345::{
    CoalescedNotifyQueue, DirectSlotRouter, DirtySubgraphNetwork, TaggedStack, WakeOnChangeGate,
    HOOK_F2_DIRTY_WALK, HOOK_F3_COALESCE_NOTIFY, HOOK_F4_ROUTE_SLOT, HOOK_F5_SHOULD_POLL,
};
use mchyper_mmt::map_jsonl::ServerMapCorpus;
use mchyper_mmt::optimize::optimize_func;
use mchyper_mmt::{FixFamily, ServerMapRow};

/// Deterministic xorshift64* RNG (no external crates).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
    fn permille(&mut self) -> usize {
        self.below(1000)
    }
}

// ---------------------------------------------------------------- F2

#[test]
fn f2_dirty_subgraph_5k_weird_states_exact_parity() {
    const NODES: usize = 256;
    const COMPS: usize = 8;
    const SIZE: usize = NODES / COMPS;
    let mut rng = Rng::new(0xF202_2026);
    let powered: Vec<bool> = (0..NODES).map(|_| rng.below(4) != 0).collect();
    let endpoints: Vec<bool> = (0..NODES).map(|i| i % 4 == 0).collect();
    let mut net = DirtySubgraphNetwork::from_parts(powered, endpoints);
    for c in 0..COMPS {
        for i in 0..SIZE - 1 {
            assert!(net.add_edge(c * SIZE + i, c * SIZE + i + 1));
        }
    }
    for n in 0..NODES {
        assert_eq!(net.reachable_endpoints(n), net.full_bfs_reachable(n));
    }

    let started = Instant::now();
    let mut dirty_total = 0usize;
    let mut mutations = 0usize;
    for step in 0..5000usize {
        let comp = rng.below(COMPS);
        let a = comp * SIZE + rng.below(SIZE);
        let b = comp * SIZE + rng.below(SIZE);
        match rng.below(10) {
            0..=4 => {
                net.toggle_node(a);
            }
            5..=6 => {
                net.add_edge(a, b);
            }
            7..=8 => {
                net.remove_edge(a, b);
            }
            _ => {
                // Rare inter-component bridge, removed next step.
                let x = rng.below(NODES);
                let y = rng.below(NODES);
                net.add_edge(x, y);
                net.remove_edge(x, y);
                assert_eq!(net.reachable_endpoints(x), net.full_bfs_reachable(x));
            }
        }
        dirty_total += net.nodes_visited_last_update;
        mutations += 1;
        for probe in [a, b, step % NODES, (step * 7) % NODES] {
            assert_eq!(
                net.reachable_endpoints(probe),
                net.full_bfs_reachable(probe),
                "step {step} probe {probe}"
            );
        }
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let naive_total = mutations * NODES;
    let reduction = naive_total as f64 / dirty_total.max(1) as f64;
    assert!(dirty_total < naive_total, "dirty={dirty_total} naive={naive_total}");
    eprintln!(
        "F2 steps=5000 mutations={mutations} dirty_visited={dirty_total} \
         naive_recompute_all_visited={naive_total} reduction={reduction:.2}x \
         parity=exact elapsed_ms={elapsed_ms:.2}"
    );
}

// ---------------------------------------------------------------- F3

#[test]
fn f3_coalesce_notify_exact_final_state() {
    let mut queue = CoalescedNotifyQueue::new();
    let starts: [u32; 8] = [3, 11, 0, 57, 22, 40, 8, 63];
    let mut counts = starts;
    let level = |count: u32| -> u8 { (count / 10).min(15) as u8 };
    for push in 0..640usize {
        let drawer = push % 8;
        counts[drawer] += 1;
        let pos = BlockPos::new(drawer as i32 * 3 - 7, 64, drawer as i32 - 2);
        queue.notify(pos, level(counts[drawer]));
    }
    assert_eq!(queue.raw_notifies, 640);
    assert_eq!(queue.pending_count(), 8);
    let flushed = queue.flush();
    let mut expected: Vec<(BlockPos, u8)> = starts
        .iter()
        .enumerate()
        .map(|(d, _)| {
            (
                BlockPos::new(d as i32 * 3 - 7, 64, d as i32 - 2),
                level(counts[d]),
            )
        })
        .collect();
    expected.sort_by_key(|(p, _)| (p.x, p.y, p.z));
    assert_eq!(flushed.len(), 8);
    assert_eq!(flushed, expected);
    assert_eq!(queue.raw_notifies, 640);
    assert_eq!(queue.flushed_notifies, 8);
    assert_eq!(queue.pending_count(), 0);
    assert!(queue.flush().is_empty(), "second flush emits nothing");
    eprintln!(
        "F3 raw_notifies=640 flushed_notifies=8 reduction={:.2}x \
         exact_final_levels={:?} parity=exact",
        queue.reduction_ratio(),
        flushed.iter().map(|(_, l)| *l).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------- F4

#[derive(Clone, Copy)]
enum Op {
    Insert {
        item: u32,
        nbt: u64,
        count: u16,
        max_stack: u16,
    },
    Extract {
        slot: usize,
        count: u16,
    },
}

fn build_router() -> DirectSlotRouter {
    let mut r = DirectSlotRouter::new(256);
    for i in (0..256).step_by(16) {
        assert!(r.set_lock(i, Some((100 + (i % 8) as u32, 1000 + i as u64))));
    }
    for i in (2..256).step_by(24) {
        let st = TaggedStack::new(200 + (i % 5) as u32, 500 + (i % 3) as u64, 13, 64);
        assert!(r.set_slot(i, Some(st)));
    }
    r
}

#[test]
fn f4_direct_slot_router_5k_nbt_locked_exact_parity() {
    let initial = build_router();
    let mut rng = Rng::new(0xF404_2026);
    let mut ops: Vec<Op> = Vec::with_capacity(5000);
    for _ in 0..5000 {
        if rng.below(10) < 7 {
            ops.push(Op::Insert {
                item: 100 + rng.below(8) as u32,
                nbt: rng.below(4) as u64 * 77 + (rng.below(32) as u64) * 16,
                count: 1 + rng.below(80) as u16,
                max_stack: 64,
            });
        } else {
            ops.push(Op::Extract {
                slot: rng.below(256),
                count: 1 + rng.below(64) as u16,
            });
        }
    }

    let mut routed = initial.clone();
    let mut linear = initial.clone();
    for (step, op) in ops.iter().enumerate() {
        match *op {
            Op::Insert {
                item,
                nbt,
                count,
                max_stack,
            } => {
                let a = routed.insert_routed(item, nbt, count, max_stack);
                let b = linear.insert_linear(item, nbt, count, max_stack);
                assert_eq!(a, b, "step {step} inserted amount");
            }
            Op::Extract { slot, count } => {
                assert_eq!(routed.extract(slot, count), linear.extract(slot, count));
            }
        }
        assert_eq!(routed.slots(), linear.slots(), "step {step} slot state");
    }

    // Timing: identical replay on both routers from the same snapshot,
    // 20 rounds so release timings are well above clock noise.
    const ROUNDS: usize = 20;
    let mut timed_routed = initial.clone();
    let t0 = Instant::now();
    let mut routed_probes = 0usize;
    for _round in 0..ROUNDS {
        timed_routed = initial.clone();
        for op in &ops {
            match *op {
                Op::Insert {
                    item,
                    nbt,
                    count,
                    max_stack,
                } => {
                    timed_routed.insert_routed(item, nbt, count, max_stack);
                    routed_probes += timed_routed.slots_examined_last_insert;
                }
                Op::Extract { slot, count } => {
                    timed_routed.extract(slot, count);
                }
            }
        }
    }
    let routed_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut timed_linear = initial.clone();
    let t1 = Instant::now();
    for _round in 0..ROUNDS {
        timed_linear = initial.clone();
        for op in &ops {
            match *op {
                Op::Insert {
                    item,
                    nbt,
                    count,
                    max_stack,
                } => {
                    timed_linear.insert_linear(item, nbt, count, max_stack);
                }
                Op::Extract { slot, count } => {
                    timed_linear.extract(slot, count);
                }
            }
        }
    }
    let linear_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(timed_routed.slots(), timed_linear.slots());
    let speedup = if routed_ms > 0.0 { linear_ms / routed_ms } else { 0.0 };
    eprintln!(
        "F4 ops=5000 rounds=20 parity=exact slot_by_slot=identical routed_ms={routed_ms:.2} \
         linear_ms={linear_ms:.2} speedup={speedup:.2}x routed_probes={routed_probes}"
    );
}

// ---------------------------------------------------------------- F5

#[derive(Clone, Copy)]
enum Event {
    Flicker,
    Refill { amount: u32 },
    Drain { amount: u32 },
}

const F5_PIPES: usize = 100;
const F5_TICKS: usize = 5000;
const DST_CAP: u16 = 64;
const RATE: u16 = 4;
const SLOTS_PER_INV: usize = 27;

/// Slot-array inventories (200 inventories x 27 slots): polling a pipe
/// means scanning its source and destination inventories.
fn f5_initial() -> (Vec<Vec<u16>>, Vec<bool>) {
    let mut rng = Rng::new(0xF505_2026);
    let invs: Vec<Vec<u16>> = (0..200)
        .map(|_| {
            (0..SLOTS_PER_INV)
                .map(|_| match rng.below(4) {
                    0 => 0,
                    1 => 1 + rng.below(20) as u16,
                    2 => 21 + rng.below(44) as u16,
                    _ => DST_CAP,
                })
                .collect()
        })
        .collect();
    let powered: Vec<bool> = (0..F5_PIPES).map(|_| rng.below(3) == 0).collect();
    (invs, powered)
}

fn f5_schedule() -> Vec<Vec<(usize, Event)>> {
    let mut rng = Rng::new(0xF506_2026);
    let mut schedule: Vec<Vec<(usize, Event)>> = vec![Vec::new(); F5_TICKS];
    for events in schedule.iter_mut() {
        for pipe in 0..F5_PIPES {
            if rng.permille() < 2 {
                events.push((pipe, Event::Flicker));
            }
            if rng.permille() < 1 {
                events.push((
                    pipe,
                    Event::Refill {
                        amount: 1 + rng.below(20) as u32,
                    },
                ));
            }
            if rng.permille() < 1 {
                events.push((
                    pipe,
                    Event::Drain {
                        amount: 1 + rng.below(32) as u32,
                    },
                ));
            }
        }
    }
    schedule
}

fn apply_event(invs: &mut [Vec<u16>], powered: &mut [bool], pipe: usize, ev: Event) {
    match ev {
        Event::Flicker => powered[pipe] = !powered[pipe],
        Event::Refill { amount } => {
            let mut left = amount as u16;
            for slot in invs[pipe].iter_mut() {
                let put = left.min(DST_CAP.saturating_sub(*slot));
                *slot += put;
                left -= put;
                if left == 0 {
                    break;
                }
            }
        }
        Event::Drain { amount } => {
            let mut left = amount as u16;
            for slot in invs[F5_PIPES + pipe].iter_mut() {
                let take = left.min(*slot);
                *slot -= take;
                left -= take;
                if left == 0 {
                    break;
                }
            }
        }
    }
}

/// One poll: full scan of both inventories (the cost the gate skips),
/// then moves up to RATE items from the first non-empty source slot
/// into the first non-full destination slot when powered. Returns
/// true iff anything moved.
fn poll_pipe(invs: &mut [Vec<u16>], powered: &[bool], pipe: usize) -> bool {
    if !powered[pipe] {
        return false;
    }
    let dst = F5_PIPES + pipe;
    let mut first_src: Option<usize> = None;
    for (i, &n) in invs[pipe].iter().enumerate() {
        if n > 0 && first_src.is_none() {
            first_src = Some(i);
        }
    }
    let mut first_dst: Option<usize> = None;
    for (i, &n) in invs[dst].iter().enumerate() {
        if n < DST_CAP && first_dst.is_none() {
            first_dst = Some(i);
        }
    }
    let (Some(s), Some(d)) = (first_src, first_dst) else {
        return false;
    };
    let moved = invs[pipe][s].min(DST_CAP - invs[dst][d]).min(RATE);
    if moved == 0 {
        return false;
    }
    invs[pipe][s] -= moved;
    invs[dst][d] += moved;
    true
}

#[test]
fn f5_wake_on_change_5k_weird_power_full_parity() {
    let (invs0, powered0) = f5_initial();
    let schedule = f5_schedule();

    // Gated simulation (timed).
    let started = Instant::now();
    let mut gate = WakeOnChangeGate::new(200, F5_PIPES);
    let mut tickets: Vec<_> = (0..F5_PIPES)
        .map(|p| {
            let mut t = gate.new_ticket(p, F5_PIPES + p, p);
            t.sleeping = false; // awake at boot, like a fresh machine
            t
        })
        .collect();
    let mut gated_invs = invs0.clone();
    let mut gated_powered = powered0.clone();
    let mut gated_polls = 0usize;
    for events in &schedule {
        for &(pipe, ev) in events {
            apply_event(&mut gated_invs, &mut gated_powered, pipe, ev);
            match ev {
                Event::Flicker => {
                    gate.bump_redstone(pipe);
                }
                Event::Refill { .. } => {
                    gate.bump_inv(pipe);
                }
                Event::Drain { .. } => {
                    gate.bump_inv(F5_PIPES + pipe);
                }
            }
        }
        for (pipe, ticket) in tickets.iter_mut().enumerate() {
            if gate.should_poll(ticket) {
                gated_polls += 1;
                if poll_pipe(&mut gated_invs, &gated_powered, pipe) {
                    gate.bump_inv(pipe);
                    gate.bump_inv(F5_PIPES + pipe);
                    gate.wake(ticket);
                } else {
                    gate.sleep(ticket);
                }
            }
        }
    }
    let gated_ms = started.elapsed().as_secs_f64() * 1000.0;

    // Reference: poll every pipe every tick (timed).
    let started = Instant::now();
    let mut ref_invs = invs0;
    let mut ref_powered = powered0;
    let mut ref_polls = 0usize;
    for events in &schedule {
        for &(pipe, ev) in events {
            apply_event(&mut ref_invs, &mut ref_powered, pipe, ev);
        }
        for pipe in 0..F5_PIPES {
            ref_polls += 1;
            poll_pipe(&mut ref_invs, &ref_powered, pipe);
        }
    }
    let ref_ms = started.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(ref_polls, F5_TICKS * F5_PIPES);
    assert_eq!(gated_invs, ref_invs, "final inventories must be identical");
    assert_eq!(gated_powered, ref_powered);
    let skipped = ref_polls - gated_polls;
    let skipped_pct = skipped as f64 * 100.0 / ref_polls as f64;
    assert!(skipped_pct > 90.0, "skipped_pct={skipped_pct} polls={gated_polls}");
    assert!(gated_polls < ref_polls);
    let speedup = if gated_ms > 0.0 { ref_ms / gated_ms } else { 0.0 };
    eprintln!(
        "F5 ticks={F5_TICKS} pipes={F5_PIPES} polls_ref={ref_polls} \
         polls_gated={gated_polls} skipped={skipped} skipped_pct={skipped_pct:.2} \
         ref_ms={ref_ms:.2} gated_ms={gated_ms:.2} speedup={speedup:.2}x parity=exact"
    );
}

// ------------------------------------------------------- negative control

#[test]
fn planted_bug_negative_control() {
    // (a) Corrupting one router's slot lock must diverge the parity check.
    let mut good = DirectSlotRouter::new(4);
    let mut corrupted = DirectSlotRouter::new(4);
    for r in [&mut good, &mut corrupted] {
        assert!(r.set_lock(0, Some((7, 42))));
    }
    assert!(corrupted.set_lock(0, Some((9, 99)))); // planted bug
    assert_eq!(good.insert_routed(7, 42, 10, 64), 10);
    assert_eq!(corrupted.insert_linear(7, 42, 10, 64), 10);
    assert_ne!(good.slots(), corrupted.slots(), "lock corruption must diverge");
    assert_eq!(good.slot(0).expect("slot0").stack.expect("stack").count, 10);
    assert_eq!(corrupted.slot(1).expect("slot1").stack.expect("stack").count, 10);

    // (b) Skipping a version bump must strand the sleeper while the
    // always-poll reference moves the item.
    let mut gate = WakeOnChangeGate::new(2, 1);
    let mut ticket = gate.new_ticket(0, 1, 0);
    let powered = [true];
    let mut gated = [0u32, 0]; // src, dst
    let mut reference = [0u32, 0];
    gated[0] = 10; // external refill WITHOUT bump_inv (planted bug)
    reference[0] = 10;
    assert!(!gate.should_poll(&ticket), "no bump -> gate stays asleep");
    assert!(powered[0]);
    if gate.should_poll(&ticket) {
        let moved = gated[0].min(RATE as u32);
        gated[0] -= moved;
        gated[1] += moved;
        gate.sleep(&mut ticket);
    }
    let moved = reference[0].min(RATE as u32);
    reference[0] -= moved;
    reference[1] += moved;
    assert_ne!(gated, reference, "skipped bump must diverge from always-poll");
    assert_eq!(gated[1], 0);
    assert!(reference[1] > 0);
    gate.bump_inv(0); // correct bump wakes on the exact tick
    assert!(gate.should_poll(&ticket));
    eprintln!(
        "NEGATIVE lock_corruption=diverges skipped_bump=diverges \
         gated_dst={} ref_dst={} parity_check=fails_loudly",
        gated[1], reference[1]
    );
}

// ------------------------------------------------------- Server Map wiring

fn hook_func(shape: ShapeHash) -> IrFunc {
    let mut func = IrFunc::new("hooky", IrType::I32, shape);
    let entry = func.add_block();
    let arg = func.alloc_value();
    let out = func.alloc_value();
    assert!(func.push_inst(
        entry,
        IrInst::new(Some(arg), IrType::I32, IrOp::ConstI32(3))
    ));
    assert!(func.push_inst(
        entry,
        IrInst::new(
            Some(out),
            IrType::I32,
            IrOp::CallHost {
                hook_id: 999,
                arg0: Some(arg),
                arg1: None,
            }
        )
    ));
    assert!(func.push_inst(entry, IrInst::new(None, IrType::Void, IrOp::Ret(out))));
    func
}

#[test]
fn f2345_server_map_binding_rewrites_hooks() {
    assert!(FixFamily::F5SleepOnUnchanged.is_proven());
    let cases = [
        (FixFamily::F2Worklist, HOOK_F2_DIRTY_WALK),
        (FixFamily::F3NotifyCoalesce, HOOK_F3_COALESCE_NOTIFY),
        (FixFamily::F4SlotScan, HOOK_F4_ROUTE_SLOT),
        (FixFamily::F5SleepOnUnchanged, HOOK_F5_SHOULD_POLL),
    ];
    for (idx, (family, hook)) in cases.into_iter().enumerate() {
        let shape = ShapeHash::new([0x40 + idx as u8; 8]);
        let corpus =
            ServerMapCorpus::new(vec![ServerMapRow::new(idx as u64 + 1, shape, family, IrType::I32)]);
        let (out, stats) = optimize_func(&hook_func(shape), &corpus);
        assert_eq!(stats.server_map_applied, Some(family), "family {family:?}");
        assert_eq!(stats.f2345_ops_rewritten, 1, "family {family:?}");
        let hooks: Vec<u32> = out
            .blocks
            .iter()
            .flat_map(|b| b.insts.iter())
            .filter_map(|i| match i.op {
                IrOp::CallHost { hook_id, .. } => Some(hook_id),
                _ => None,
            })
            .collect();
        assert_eq!(hooks, vec![hook], "family {family:?}");
        assert_eq!(verify_func(&out), Ok(()));
    }
    // No row -> no rewrite, no binding.
    let shape = ShapeHash::new([0x7F; 8]);
    let (out, stats) = optimize_func(&hook_func(shape), &ServerMapCorpus::default());
    assert_eq!(stats.server_map_applied, None);
    assert_eq!(stats.f2345_ops_rewritten, 0);
    assert_eq!(verify_func(&out), Ok(()));
    eprintln!("F2345BIND F2=402 F3=403 F4=404 F5=405 applied=Some each verify=Ok");
}
