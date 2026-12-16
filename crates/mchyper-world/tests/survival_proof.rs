//! End-to-end Survival progression proof: break blocks -> gravity drops ->
//! magnet pickup -> craft -> smelt -> combat/eat/death/respawn, with exact
//! item accounting at every step (zero dupes, zero losses).

use mchyper_core::BlockPos;
use mchyper_world::survival::{
    block_break_drop, craft_shaped_or_shapeless, fuel_burn_ticks, smelt_result, FurnaceState,
    ItemStack, SurvivalPlayer, SurvivalWorld, WorldClock,
};

fn solid_below_64(_x: i32, y: i32, _z: i32) -> bool {
    y < 64
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.001
}

#[test]
fn full_survival_progression_with_exact_conservation() {
    let mut world = SurvivalWorld::new();
    world.add_player(SurvivalPlayer::new(1, [10.0, 64.0, 10.0]));

    // --- Break 8 stone + 4 oak_log + 2 iron_ore: 14 drop entities. ---
    for _ in 0..8 {
        assert!(world.break_block(BlockPos::new(0, 64, 0), "minecraft:stone").is_some());
    }
    for _ in 0..4 {
        assert!(world
            .break_block(BlockPos::new(1, 64, 0), "minecraft:oak_log")
            .is_some());
    }
    for _ in 0..2 {
        assert!(world
            .break_block(BlockPos::new(2, 64, 0), "minecraft:iron_ore")
            .is_some());
    }
    assert_eq!(world.drops.len(), 14);
    assert_eq!(world.total_conserved_items(), 14);

    // --- Tick gravity (player far away) until every drop lands. ---
    for _ in 0..20 {
        world.tick(solid_below_64);
    }
    assert_eq!(world.drops.len(), 14);
    assert!(world.drops.iter().all(|d| d.on_ground));
    assert!(world.drops.iter().all(|d| approx(d.pos[1] as f32, 64.0)));

    // --- Walk over the drops: magnet pickup, exact conservation. ---
    world.players.get_mut(&1).expect("player").pos = [1.5, 64.0, 0.5];
    let events = world.tick(solid_below_64);
    assert_eq!(events.picked_up_items, 14);
    assert!(world.drops.is_empty());
    let player = world.players.get(&1).expect("player");
    assert_eq!(player.count_of("minecraft:cobblestone"), 8);
    assert_eq!(player.count_of("minecraft:oak_log"), 4);
    assert_eq!(player.count_of("minecraft:raw_iron"), 2);
    assert_eq!(world.total_conserved_items(), 14);

    // --- Craft: oak_log -> oak_planks -> crafting_table; 8 cobble -> furnace. ---
    let player = world.players.get_mut(&1).expect("player");
    let planks = craft_shaped_or_shapeless(player, "oak_planks").expect("planks");
    assert_eq!(planks.count, 4);
    assert_eq!(player.count_of("minecraft:oak_log"), 3);
    assert_eq!(player.count_of("minecraft:oak_planks"), 4);
    let table = craft_shaped_or_shapeless(player, "crafting_table").expect("table");
    assert_eq!(table.item_id, "minecraft:crafting_table");
    assert_eq!(player.count_of("minecraft:oak_planks"), 0);
    let furnace_item = craft_shaped_or_shapeless(player, "furnace").expect("furnace");
    assert_eq!(furnace_item.item_id, "minecraft:furnace");
    assert_eq!(player.count_of("minecraft:cobblestone"), 0);
    // 17 - 4 planks -> table... exact ledger: 14 +3 (log->planks) -3 (table) -7 (furnace)
    assert_eq!(world.total_conserved_items(), 7);

    // --- Smelt: 2 raw_iron + 2 oak_planks fuel -> 2 iron_ingot in 400 ticks. ---
    assert_eq!(fuel_burn_ticks("minecraft:coal"), 1600);
    assert_eq!(fuel_burn_ticks("minecraft:oak_planks"), 300);
    assert_eq!(fuel_burn_ticks("minecraft:oak_log"), 300);
    assert_eq!(smelt_result("minecraft:raw_iron"), Some("minecraft:iron_ingot"));
    let player = world.players.get_mut(&1).expect("player");
    // Two more logs -> planks for fuel (ledger +3 each).
    assert!(craft_shaped_or_shapeless(player, "oak_planks").is_some());
    assert!(craft_shaped_or_shapeless(player, "oak_planks").is_some());
    assert_eq!(player.count_of("minecraft:oak_log"), 1);
    assert_eq!(player.count_of("minecraft:oak_planks"), 8);
    let raw = player.take_item_by_id("minecraft:raw_iron", 2);
    assert_eq!(raw.iter().map(|s| s.count).sum::<u32>(), 2);
    let fuel = player.take_item_by_id("minecraft:oak_planks", 2);
    assert_eq!(fuel.iter().map(|s| s.count).sum::<u32>(), 2);
    let player = world.players.get_mut(&1).expect("player");
    player.pos = [10.0, 64.0, 10.0];
    let furnace_pos = BlockPos::new(5, 64, 5);
    {
        let furnace = world.furnace_or_insert(furnace_pos);
        furnace.input = Some(ItemStack::new("minecraft:raw_iron", 2));
        furnace.fuel = Some(ItemStack::new("minecraft:oak_planks", 2));
    }
    assert_eq!(world.total_conserved_items(), 13);
    let mut smelted = 0_u32;
    for _ in 0..400 {
        smelted += world.tick(solid_below_64).smelted_items;
    }
    assert_eq!(smelted, 2);
    {
        let furnace = world.furnaces.get(&furnace_pos).expect("furnace");
        assert!(furnace.input.is_none());
        assert!(furnace.fuel.is_none());
        let out = furnace.output.as_ref().expect("ingots");
        assert_eq!(out.item_id, "minecraft:iron_ingot");
        assert_eq!(out.count, 2);
    }
    // Ledger: 13 - 2 fuel consumed = 11 (2 raw -> 2 ingots is count-neutral).
    assert_eq!(world.total_conserved_items(), 11);
    let ingots = world
        .furnaces
        .get_mut(&furnace_pos)
        .expect("furnace")
        .output
        .take()
        .expect("ingots");
    let player = world.players.get_mut(&1).expect("player");
    assert!(player.add_item(ingots).is_none());
    assert_eq!(player.count_of("minecraft:iron_ingot"), 2);

    // --- Eat cooked_beef from the held slot. ---
    let player = world.players.get_mut(&1).expect("player");
    assert!(player
        .add_item(ItemStack::new("minecraft:cooked_beef", 1))
        .is_none());
    player.held_slot = player
        .inventory
        .iter()
        .position(|s| {
            s.as_ref()
                .is_some_and(|s| s.item_id == "minecraft:cooked_beef")
        })
        .expect("beef slot");
    player.food = 10;
    player.saturation = 2.0;
    assert!(player.eat_held_food());
    assert_eq!(player.food, 18);
    assert!(approx(player.saturation, 14.8));
    assert!(player.held_stack().is_none());
    assert!(!player.eat_held_food(), "empty hand cannot eat");
    assert_eq!(world.total_conserved_items(), 11); // beef +1 created, -1 eaten

    // --- Combat: damage, invulnerability window, regen, starvation. ---
    let player = world.players.get_mut(&1).expect("player");
    player.food = 10;
    player.health = 20.0;
    player.hurt_ticks = 0;
    let hit = player.apply_damage(6.0);
    assert!(approx(hit.applied, 6.0) && !hit.killed);
    assert!(approx(player.health, 14.0));
    // Negative control: damage during invulnerability is rejected.
    let blocked = player.apply_damage(5.0);
    assert!(approx(blocked.applied, 0.0));
    assert!(approx(player.health, 14.0));
    for _ in 0..10 {
        player.tick_vitals();
    }
    assert_eq!(player.hurt_ticks, 0);
    let hit2 = player.apply_damage(6.0);
    assert!(approx(hit2.applied, 6.0));
    assert!(approx(player.health, 8.0));
    // Regen at full hunger: +0.05/tick.
    player.food = 20;
    player.saturation = 5.0;
    player.exhaustion = 0.0;
    for _ in 0..20 {
        player.tick_vitals();
    }
    assert!(approx(player.health, 9.0));
    // Starvation at food == 0 drains health.
    player.food = 0;
    player.saturation = 0.0;
    for _ in 0..10 {
        player.tick_vitals();
    }
    assert!(approx(player.health, 8.5));

    // --- Fatal damage drops the whole inventory; respawn loses nothing. ---
    let player = world.players.get_mut(&1).expect("player");
    player.pos = [1.5, 64.0, 0.5];
    player.hurt_ticks = 0;
    let fatal = player.apply_damage(100.0);
    assert!(fatal.killed && approx(fatal.applied, 8.5));
    let total_before_death = world.total_conserved_items();
    assert_eq!(total_before_death, 11);
    let drop_ids = world.respawn_player(1, [20.0, 64.0, 20.0]);
    assert_eq!(drop_ids.len(), 5); // log, planks, table, furnace, ingots
    {
        let player = world.players.get(&1).expect("player");
        assert!(approx(player.health, 20.0));
        assert_eq!(player.food, 20);
        assert!(approx(player.saturation, 5.0));
        assert!(!player.dead);
        assert_eq!(player.total_item_count(), 0);
    }
    assert_eq!(world.drops.len(), 5);
    assert_eq!(world.total_conserved_items(), 11); // zero lost on death
    // Land, walk over, re-collect everything.
    for _ in 0..15 {
        world.tick(solid_below_64);
    }
    world.players.get_mut(&1).expect("player").pos = [1.5, 64.0, 0.5];
    let events = world.tick(solid_below_64);
    assert_eq!(events.picked_up_items, 5);
    let player = world.players.get(&1).expect("player");
    assert_eq!(player.count_of("minecraft:oak_log"), 1);
    assert_eq!(player.count_of("minecraft:oak_planks"), 6);
    assert_eq!(player.count_of("minecraft:crafting_table"), 1);
    assert_eq!(player.count_of("minecraft:furnace"), 1);
    assert_eq!(player.count_of("minecraft:iron_ingot"), 2);
    assert_eq!(world.total_conserved_items(), 11);
}

#[test]
fn block_break_drop_table() {
    let cases: [(&str, Option<&str>); 11] = [
        ("minecraft:stone", Some("minecraft:cobblestone")),
        ("minecraft:grass_block", Some("minecraft:dirt")),
        ("minecraft:dirt", Some("minecraft:dirt")),
        ("minecraft:coal_ore", Some("minecraft:coal")),
        ("minecraft:iron_ore", Some("minecraft:raw_iron")),
        ("minecraft:diamond_ore", Some("minecraft:diamond")),
        ("minecraft:oak_log", Some("minecraft:oak_log")),
        ("minecraft:sand", Some("minecraft:sand")),
        ("minecraft:chest", Some("minecraft:chest")),
        ("minecraft:air", None),
        ("minecraft:bedrock", None),
    ];
    for (block, expected) in cases {
        let drop = block_break_drop(block);
        match expected {
            Some(item) => {
                let drop = drop.expect("drop");
                assert_eq!(drop.item_id, item, "block {block}");
                assert_eq!(drop.count, 1);
            }
            None => assert!(drop.is_none(), "block {block} must drop nothing"),
        }
    }
    // Unknown solid drops itself; unprefixed names work too.
    assert_eq!(
        block_break_drop("minecraft:obsidian").expect("self").item_id,
        "minecraft:obsidian"
    );
    assert_eq!(
        block_break_drop("stone").expect("self").item_id,
        "minecraft:cobblestone"
    );
}

#[test]
fn day_night_clock_and_sleep_to_dawn() {
    let mut clock = WorldClock::new();
    assert_eq!(clock.world_age, 0);
    assert_eq!(clock.time_of_day, 0);
    assert!(!clock.is_night());
    for _ in 0..6_000 {
        clock.tick();
    }
    assert!(!clock.is_night(), "midday");
    for _ in 0..12_000 {
        clock.tick();
    }
    assert_eq!(clock.time_of_day, 18_000);
    assert!(clock.is_night());
    clock.sleep_to_dawn();
    assert_eq!(clock.time_of_day, 0);
    assert_eq!(clock.world_age, 24_000);
    assert!(!clock.is_night());
    // A full extra day wraps cleanly.
    for _ in 0..24_000 {
        clock.tick();
    }
    assert_eq!(clock.time_of_day, 0);
    assert_eq!(clock.world_age, 48_000);
}

#[test]
fn crafting_insufficient_ingredients_consumes_nothing() {
    let mut player = SurvivalPlayer::new(7, [0.0, 64.0, 0.0]);
    assert!(player.add_item(ItemStack::new("minecraft:oak_log", 1)).is_none());
    assert!(player
        .add_item(ItemStack::new("minecraft:oak_planks", 3))
        .is_none());
    // Furnace needs 8 cobblestone: rejected, nothing consumed.
    assert!(craft_shaped_or_shapeless(&mut player, "furnace").is_none());
    // Crafting table needs 4 planks: rejected, nothing consumed.
    assert!(craft_shaped_or_shapeless(&mut player, "crafting_table").is_none());
    assert_eq!(player.count_of("minecraft:oak_log"), 1);
    assert_eq!(player.count_of("minecraft:oak_planks"), 3);
    // Torch needs coal + stick: rejected, nothing consumed.
    assert!(craft_shaped_or_shapeless(&mut player, "torch").is_none());
    assert_eq!(player.total_item_count(), 4);
}

#[test]
fn crafting_sticks_chest_and_torch() {
    let mut player = SurvivalPlayer::new(8, [0.0, 64.0, 0.0]);
    assert!(player
        .add_item(ItemStack::new("minecraft:oak_planks", 16))
        .is_none());
    assert!(player.add_item(ItemStack::new("minecraft:coal", 1)).is_none());
    let sticks = craft_shaped_or_shapeless(&mut player, "stick").expect("sticks");
    assert_eq!((sticks.item_id.as_str(), sticks.count), ("minecraft:stick", 4));
    let chest = craft_shaped_or_shapeless(&mut player, "chest").expect("chest");
    assert_eq!(chest.item_id, "minecraft:chest");
    assert_eq!(player.count_of("minecraft:oak_planks"), 6); // 16 - 2 - 8
    let torches = craft_shaped_or_shapeless(&mut player, "torch").expect("torches");
    assert_eq!((torches.item_id.as_str(), torches.count), ("minecraft:torch", 4));
    assert_eq!(player.count_of("minecraft:coal"), 0);
    assert_eq!(player.count_of("minecraft:stick"), 3);
}

#[test]
fn stack_merge_leftover_and_remove() {
    let mut player = SurvivalPlayer::new(9, [0.0, 64.0, 0.0]);
    assert!(player
        .add_item(ItemStack::new("minecraft:dirt", 60))
        .is_none());
    // Merges 4 into the partial stack, 6 spilled to a new slot.
    assert!(player
        .add_item(ItemStack::new("minecraft:dirt", 10))
        .is_none());
    assert_eq!(player.count_of("minecraft:dirt"), 70);
    assert_eq!(player.inventory[0].as_ref().expect("slot").count, 64);
    assert_eq!(player.remove_item("minecraft:dirt", 65), 65);
    assert_eq!(player.count_of("minecraft:dirt"), 5);
    assert_eq!(player.remove_item("minecraft:dirt", 99), 5);
    assert_eq!(player.total_item_count(), 0);

    // Full inventory: everything comes back as leftover.
    let mut full = SurvivalPlayer::new(10, [0.0, 64.0, 0.0]);
    for slot in &mut full.inventory {
        *slot = Some(ItemStack::new("minecraft:stone", 64));
    }
    let leftover = full
        .add_item(ItemStack::new("minecraft:dirt", 3))
        .expect("leftover");
    assert_eq!(leftover.count, 3);
}

#[test]
fn furnace_burn_values_and_despawn() {
    assert_eq!(smelt_result("minecraft:cobblestone"), Some("minecraft:stone"));
    assert_eq!(smelt_result("minecraft:sand"), Some("minecraft:glass"));
    assert_eq!(smelt_result("minecraft:beef"), Some("minecraft:cooked_beef"));
    assert_eq!(smelt_result("minecraft:dirt"), None);
    let mut furnace = FurnaceState::new();
    furnace.input = Some(ItemStack::new("minecraft:sand", 1));
    furnace.fuel = Some(ItemStack::new("minecraft:oak_log", 1));
    let mut smelted = 0;
    for _ in 0..200 {
        smelted += furnace.tick();
    }
    assert_eq!(smelted, 1);
    assert_eq!(
        furnace.output.as_ref().expect("glass").item_id,
        "minecraft:glass"
    );

    // Dropped items despawn at exactly 6,000 ticks.
    let mut world = SurvivalWorld::new();
    world.add_player(SurvivalPlayer::new(3, [100.0, 64.0, 100.0]));
    world.spawn_drop([0.5, 64.0, 0.5], ItemStack::new("minecraft:dirt", 1));
    world.drops[0].age_ticks = 5_999;
    let events = world.tick(solid_below_64);
    assert_eq!(events.despawned_drops, 1);
    assert!(world.drops.is_empty());
    assert_eq!(world.total_conserved_items(), 0);
}
