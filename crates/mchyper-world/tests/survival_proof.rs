//! End-to-end Survival progression proof: break blocks -> gravity drops ->
//! magnet pickup -> craft -> smelt -> combat/eat/death/respawn, with exact
//! item accounting at every step (zero dupes, zero losses).

use mchyper_core::BlockPos;
use mchyper_world::survival::{
    block_break_drop, can_harvest, craft_shaped_or_shapeless, fuel_burn_ticks,
    max_item_durability, smelt_result, FurnaceState, ItemStack, SurvivalPlayer, SurvivalWorld,
    WorldClock,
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

#[test]
fn furnace_live_smelt_coal_stacking_and_pause() {
    // One coal (1,600 ticks) smelts exactly 8 items (8 * 200 ticks).
    let mut world = SurvivalWorld::new();
    let pos = BlockPos::new(3, 64, 3);
    {
        let furnace = world.furnace_or_insert(pos);
        assert_eq!(furnace.cook_ticks_total, 200);
        furnace.input = Some(ItemStack::new("minecraft:cobblestone", 10));
        furnace.fuel = Some(ItemStack::new("minecraft:coal", 1));
    }
    let mut smelted = 0_u32;
    for tick in 0..1_600 {
        let produced = world.tick_furnaces();
        smelted += produced;
        let furnace = world.furnaces.get(&pos).expect("furnace");
        if tick < 199 {
            assert_eq!(produced, 0, "no output before 200 ticks");
            assert_eq!(furnace.burn_ticks_total, 1_600);
            assert_eq!(furnace.cook_ticks, tick + 1);
        }
    }
    assert_eq!(smelted, 8);
    {
        let furnace = world.furnaces.get(&pos).expect("furnace");
        assert_eq!(furnace.burn_ticks_remaining, 0);
        assert_eq!(furnace.burn_ticks_total, 1_600);
        assert_eq!(furnace.fuel, None);
        assert_eq!(furnace.input.as_ref().expect("input").count, 2);
        assert_eq!(furnace.output.as_ref().expect("output").item_id, "minecraft:stone");
        assert_eq!(furnace.output.as_ref().expect("output").count, 8);
    }

    // Output mismatch pauses smelting without consuming fuel or input.
    let mismatch = BlockPos::new(4, 64, 3);
    {
        let furnace = world.furnace_or_insert(mismatch);
        furnace.input = Some(ItemStack::new("minecraft:sand", 1));
        furnace.fuel = Some(ItemStack::new("minecraft:coal", 1));
        furnace.output = Some(ItemStack::new("minecraft:raw_iron", 1));
    }
    for _ in 0..300 {
        assert_eq!(world.tick_furnaces(), 0);
    }
    {
        let furnace = world.furnaces.get(&mismatch).expect("furnace");
        assert_eq!(furnace.cook_ticks, 0);
        assert_eq!(furnace.fuel.as_ref().expect("fuel").count, 1);
        assert_eq!(furnace.input.as_ref().expect("input").count, 1);
        assert_eq!(furnace.output.as_ref().expect("out").item_id, "minecraft:raw_iron");
    }

    // Full matching output stack (64) also pauses.
    let full = BlockPos::new(5, 64, 3);
    {
        let furnace = world.furnace_or_insert(full);
        furnace.input = Some(ItemStack::new("minecraft:cobblestone", 1));
        furnace.fuel = Some(ItemStack::new("minecraft:oak_planks", 1));
        furnace.output = Some(ItemStack::new("minecraft:stone", 64));
    }
    for _ in 0..300 {
        assert_eq!(world.tick_furnaces(), 0);
    }
    assert_eq!(
        world.furnaces.get(&full).expect("furnace").output.as_ref().expect("out").count,
        64
    );

    // World::tick drives furnaces too; smelting a sand -> glass.
    let glass_pos = BlockPos::new(6, 64, 3);
    {
        let furnace = world.furnace_or_insert(glass_pos);
        furnace.input = Some(ItemStack::new("minecraft:sand", 1));
        furnace.fuel = Some(ItemStack::new("minecraft:oak_planks", 1));
    }
    let mut produced = 0;
    for _ in 0..200 {
        produced += world.tick(solid_below_64).smelted_items;
    }
    assert_eq!(produced, 1);
    let glass = world.furnaces.get(&glass_pos).expect("furnace");
    assert_eq!(glass.output.as_ref().expect("glass").item_id, "minecraft:glass");
    assert!(glass.input.is_none());
    assert!(glass.fuel.is_none());
}

#[test]
fn eat_food_and_natural_regen_and_starvation() {
    let mut world = SurvivalWorld::new();
    let mut player = SurvivalPlayer::new(21, [0.0, 64.0, 0.0]);
    player.food = 10;
    player.saturation = 2.0;
    assert!(player.add_item(ItemStack::new("minecraft:apple", 2)).is_none());
    assert!(player.add_item(ItemStack::new("minecraft:bread", 1)).is_none());
    assert!(player.add_item(ItemStack::new("minecraft:golden_apple", 1)).is_none());
    assert!(player.add_item(ItemStack::new("minecraft:dirt", 1)).is_none());
    world.add_player(player);

    // Eat apple (held slot 0): +4 food, saturation updated, stack decremented.
    let eaten = world.eat_food(21).expect("eat apple");
    assert_eq!(eaten.item_id, "minecraft:apple");
    assert_eq!(eaten.hunger_restored, 4);
    assert_eq!(eaten.food, 14);
    assert!(approx(eaten.saturation_restored, 2.4));
    {
        let player = world.players.get(&21).expect("player");
        assert_eq!(player.food, 14);
        assert!(approx(player.saturation, 4.4));
        assert_eq!(player.inventory[0].as_ref().expect("apple").count, 1);
    }
    // Second apple brings food to 18; saturates at 6.8.
    let eaten = world.eat_food(21).expect("eat second apple");
    assert_eq!(eaten.food, 18);
    assert!(world.players.get(&21).expect("player").inventory[0].is_none());

    // Non-food refused.
    {
        let player = world.players.get_mut(&21).expect("player");
        player.held_slot = player
            .inventory
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.item_id == "minecraft:dirt"))
            .expect("dirt slot");
    }
    assert!(world.eat_food(21).is_err());
    // Refused at full hunger for normal food (bread)...
    {
        let player = world.players.get_mut(&21).expect("player");
        player.food = 20;
        player.held_slot = player
            .inventory
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.item_id == "minecraft:bread"))
            .expect("bread slot");
    }
    assert!(world.eat_food(21).is_err());
    assert_eq!(
        world.players.get(&21).expect("player").count_of("minecraft:bread"),
        1
    );
    // ...but golden_apple is allowed at food == 20 and consumes one.
    {
        let player = world.players.get_mut(&21).expect("player");
        player.held_slot = player
            .inventory
            .iter()
            .position(|s| s.as_ref().is_some_and(|s| s.item_id == "minecraft:golden_apple"))
            .expect("golden apple slot");
    }
    let golden = world.eat_food(21).expect("golden apple at full");
    assert_eq!(golden.item_id, "minecraft:golden_apple");
    assert_eq!(golden.hunger_restored, 0);
    assert_eq!(
        world.players.get(&21).expect("player").count_of("minecraft:golden_apple"),
        0
    );
    // Unknown player errors.
    assert!(world.eat_food(999).is_err());

    // Natural regen: +1.0 every 80 ticks at food >= 18, increasing exhaustion.
    {
        let player = world.players.get_mut(&21).expect("player");
        player.health = 10.0;
        player.food = 20;
        player.saturation = 5.0;
        player.exhaustion = 0.0;
        player.regen_ticks = 0;
        player.hurt_ticks = 0;
    }
    for _ in 0..79 {
        world.tick_hunger_and_regen();
    }
    assert!(approx(world.players.get(&21).expect("player").health, 10.0));
    world.tick_hunger_and_regen();
    {
        let player = world.players.get(&21).expect("player");
        assert!(approx(player.health, 11.0));
        assert!(player.exhaustion > 0.0);
    }
    for _ in 0..80 {
        world.tick_hunger_and_regen();
    }
    assert!(approx(world.players.get(&21).expect("player").health, 12.0));

    // Starvation: 1.0 damage every 80 ticks at food == 0, floored at 1.0.
    {
        let player = world.players.get_mut(&21).expect("player");
        player.food = 0;
        player.saturation = 0.0;
        player.health = 3.0;
        player.starvation_ticks = 0;
    }
    for _ in 0..79 {
        world.tick_hunger_and_regen();
    }
    assert!(approx(world.players.get(&21).expect("player").health, 3.0));
    world.tick_hunger_and_regen();
    assert!(approx(world.players.get(&21).expect("player").health, 2.0));
    for _ in 0..80 {
        world.tick_hunger_and_regen();
    }
    assert!(approx(world.players.get(&21).expect("player").health, 1.0));
    for _ in 0..400 {
        world.tick_hunger_and_regen();
    }
    {
        let player = world.players.get(&21).expect("player");
        assert!(approx(player.health, 1.0), "starvation never kills");
        assert!(!player.dead);
    }
    // World::tick also advances starvation and reports damaged players.
    let events = world.tick(solid_below_64);
    assert_eq!(events.damaged_players, 0);
    for _ in 0..80 {
        world.tick(solid_below_64);
    }
    // Still at 1.0 floor: no damage reported.
    let mut starving = SurvivalWorld::new();
    let mut p = SurvivalPlayer::new(22, [0.0, 64.0, 0.0]);
    p.food = 0;
    p.health = 10.0;
    starving.add_player(p);
    let mut damaged_ticks = 0;
    for _ in 0..80 {
        damaged_ticks += starving.tick(solid_below_64).damaged_players;
    }
    assert_eq!(damaged_ticks, 1);
    assert!(approx(starving.players.get(&22).expect("player").health, 9.0));
}

#[test]
fn tool_harvest_tiers_and_durability() {
    // Negative controls: bare hands and under-tiered pickaxes fail.
    assert!(!can_harvest(None, "minecraft:iron_ore"));
    assert!(!can_harvest(Some("minecraft:wooden_pickaxe"), "minecraft:iron_ore"));
    assert!(!can_harvest(Some("minecraft:stone_pickaxe"), "minecraft:gold_ore"));
    assert!(!can_harvest(Some("minecraft:stone_pickaxe"), "minecraft:diamond_ore"));
    assert!(!can_harvest(None, "minecraft:stone"));
    assert!(!can_harvest(Some("minecraft:wooden_sword"), "minecraft:stone"));

    // Positive tiers.
    assert!(can_harvest(Some("minecraft:wooden_pickaxe"), "minecraft:stone"));
    assert!(can_harvest(Some("minecraft:wooden_pickaxe"), "minecraft:cobblestone"));
    assert!(can_harvest(Some("minecraft:wooden_pickaxe"), "minecraft:coal_ore"));
    assert!(can_harvest(Some("minecraft:wooden_pickaxe"), "minecraft:furnace"));
    assert!(can_harvest(Some("minecraft:stone_pickaxe"), "minecraft:iron_ore"));
    assert!(can_harvest(Some("minecraft:stone_pickaxe"), "minecraft:raw_iron_block"));
    assert!(can_harvest(Some("minecraft:iron_pickaxe"), "minecraft:gold_ore"));
    assert!(can_harvest(Some("minecraft:iron_pickaxe"), "minecraft:diamond_ore"));
    assert!(can_harvest(Some("minecraft:iron_pickaxe"), "minecraft:redstone_ore"));
    assert!(can_harvest(Some("minecraft:diamond_pickaxe"), "minecraft:diamond_ore"));
    assert!(can_harvest(Some("minecraft:netherite_pickaxe"), "minecraft:diamond_ore"));

    // Hand-harvestable blocks accept any tool or bare hands.
    for block in [
        "minecraft:dirt",
        "minecraft:grass_block",
        "minecraft:oak_log",
        "minecraft:oak_planks",
        "minecraft:sand",
        "minecraft:gravel",
        "minecraft:crafting_table",
    ] {
        assert!(can_harvest(None, block), "{block} should be hand-harvestable");
    }

    assert_eq!(max_item_durability("minecraft:wooden_pickaxe"), Some(59));
    assert_eq!(max_item_durability("minecraft:stone_pickaxe"), Some(131));
    assert_eq!(max_item_durability("minecraft:iron_pickaxe"), Some(250));
    assert_eq!(max_item_durability("minecraft:diamond_pickaxe"), Some(1561));
    assert_eq!(max_item_durability("minecraft:dirt"), None);

    let mut world = SurvivalWorld::new();
    let mut player = SurvivalPlayer::new(31, [0.0, 64.0, 0.0]);
    assert!(player
        .add_item(ItemStack::new("minecraft:wooden_pickaxe", 1))
        .is_none());
    assert!(player.add_item(ItemStack::new("minecraft:dirt", 4)).is_none());
    player.held_slot = 0;
    world.add_player(player);

    for i in 1..=58_u32 {
        assert_eq!(world.damage_held_tool(31), None);
        assert_eq!(
            world
                .players
                .get(&31)
                .expect("player")
                .held_stack()
                .expect("pickaxe")
                .damage,
            i
        );
    }
    // 59th use breaks the pickaxe and clears the slot; dirt in slot 1 survives.
    assert_eq!(
        world.damage_held_tool(31),
        Some("minecraft:wooden_pickaxe".to_string())
    );
    {
        let player = world.players.get(&31).expect("player");
        assert!(player.held_stack().is_none());
        assert_eq!(player.count_of("minecraft:dirt"), 4);
    }
    assert_eq!(world.damage_held_tool(31), None, "empty hand is a no-op");

    // Non-damageable held item is untouched and never breaks.
    {
        let player = world.players.get_mut(&31).expect("player");
        player.held_slot = 1;
    }
    for _ in 0..100 {
        assert_eq!(world.damage_held_tool(31), None);
    }
    assert_eq!(world.players.get(&31).expect("player").count_of("minecraft:dirt"), 4);
}
