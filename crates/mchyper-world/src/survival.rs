//! Deterministic pure-Rust Survival gameplay state: player inventories and
//! vitals, dropped-item entities, block-break loot, smelting/crafting, and
//! the day/night world clock. Zero JVM, item-conserving by construction:
//! every transfer moves an existing stack, never copies or drops count.

use std::collections::{BTreeMap, HashMap};

use mchyper_core::BlockPos;

/// One stack of identical items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemStack {
    /// Namespaced item id, e.g. `minecraft:cobblestone`.
    pub item_id: String,
    /// Items in this stack; `0` means empty.
    pub count: u32,
    /// Maximum stack size for this item.
    pub max_stack: u32,
    /// Accumulated durability damage for tools/armor (`0` = undamaged).
    pub damage: u32,
}

impl ItemStack {
    /// A stack of `count` items with the default maximum stack size of 64.
    pub fn new(item_id: impl Into<String>, count: u32) -> Self {
        Self {
            item_id: item_id.into(),
            count,
            max_stack: 64,
            damage: 0,
        }
    }

    /// A stack with an explicit maximum stack size.
    pub fn with_max_stack(item_id: impl Into<String>, count: u32, max_stack: u32) -> Self {
        Self {
            item_id: item_id.into(),
            count,
            max_stack: if max_stack == 0 { 64 } else { max_stack },
            damage: 0,
        }
    }

    /// Maximum durability for this item, or `None` if it is not damageable.
    pub fn max_durability(&self) -> Option<u32> {
        max_item_durability(&self.item_id)
    }

    /// Applies durability damage. Returns `true` when the item breaks.
    pub fn damage_item(&mut self, amount: u32) -> bool {
        let Some(max) = self.max_durability() else {
            return false;
        };
        self.damage = self.damage.saturating_add(amount);
        self.damage >= max
    }

    /// Whether this stack holds no items.
    pub fn is_empty(&self) -> bool {
        self.count == 0 || self.item_id.is_empty()
    }

    /// Whether `other` can (at least partially) merge into this stack.
    pub fn can_merge(&self, other: &Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.item_id == other.item_id
            && self.count < self.max_stack
    }
}

/// Hunger/saturation restored by eating one unit of a food item.
fn food_value(item_id: &str) -> Option<(i32, f32)> {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    Some(match id {
        "cooked_beef" | "cooked_porkchop" | "cooked_mutton" | "cooked_chicken"
        | "cooked_rabbit" | "cooked_cod" | "cooked_salmon" => (8, 12.8),
        "beef" | "porkchop" | "mutton" | "rabbit" => (3, 1.8),
        "chicken" | "cod" | "salmon" => (2, 0.4),
        "bread" | "baked_potato" => (5, 6.0),
        "golden_carrot" => (6, 14.4),
        "apple" | "golden_apple" => (4, 2.4),
        "carrot" | "potato" => (3, 3.6),
        "melon_slice" | "sweet_berries" => (2, 1.6),
        "cookie" => (2, 0.4),
        "mushroom_stew" | "rabbit_stew" | "beetroot_soup" => (6, 7.2),
        "pumpkin_pie" => (8, 4.8),
        "enchanted_golden_apple" => (4, 9.6),
        _ => return None,
    })
}

/// Maximum durability for a damageable item id (`None` for normal items).
pub fn max_item_durability(item_id: &str) -> Option<u32> {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    match id {
        "wooden_pickaxe" | "wooden_axe" | "wooden_shovel" | "wooden_hoe" | "wooden_sword" => {
            Some(59)
        }
        "stone_pickaxe" | "stone_axe" | "stone_shovel" | "stone_hoe" | "stone_sword" => {
            Some(131)
        }
        "iron_pickaxe" | "iron_axe" | "iron_shovel" | "iron_hoe" | "iron_sword" => Some(250),
        "golden_pickaxe" | "golden_axe" | "golden_shovel" | "golden_hoe" | "golden_sword" => {
            Some(32)
        }
        "diamond_pickaxe" | "diamond_axe" | "diamond_shovel" | "diamond_hoe" | "diamond_sword" => {
            Some(1561)
        }
        "netherite_pickaxe"
        | "netherite_axe"
        | "netherite_shovel"
        | "netherite_hoe"
        | "netherite_sword" => Some(2031),
        "shears" => Some(238),
        "flint_and_steel" | "fishing_rod" | "carrot_on_a_stick" | "warped_fungus_on_a_stick" => {
            Some(64)
        }
        "bow" => Some(384),
        "crossbow" | "trident" => Some(465),
        "elytra" => Some(432),
        _ => None,
    }
}

/// Pickaxe harvest tier (`0` = not a pickaxe).
fn pickaxe_tier(tool_item: Option<&str>) -> u32 {
    let Some(tool) = tool_item else {
        return 0;
    };
    let id = tool.strip_prefix("minecraft:").unwrap_or(tool);
    match id {
        "wooden_pickaxe" | "golden_pickaxe" => 1,
        "stone_pickaxe" => 2,
        "iron_pickaxe" => 3,
        "diamond_pickaxe" => 4,
        "netherite_pickaxe" => 5,
        _ => 0,
    }
}

/// Minimum pickaxe tier required to harvest `block_id` (`0` = hand-harvestable).
fn required_harvest_tier(block_id: &str) -> u32 {
    let id = block_id.strip_prefix("minecraft:").unwrap_or(block_id);
    match id {
        "stone" | "cobblestone" | "coal_ore" | "deepslate_coal_ore" | "furnace"
        | "stone_bricks" | "deepslate" | "cobbled_deepslate" => 1,
        "iron_ore" | "deepslate_iron_ore" | "raw_iron_block" => 2,
        "gold_ore" | "deepslate_gold_ore" | "diamond_ore" | "deepslate_diamond_ore"
        | "redstone_ore" | "deepslate_redstone_ore" | "emerald_ore" | "deepslate_emerald_ore"
        | "lapis_ore" | "deepslate_lapis_ore" | "gold_block" | "diamond_block"
        | "redstone_block" | "emerald_block" | "lapis_block" => 3,
        _ => 0,
    }
}

/// Whether `tool_item` (the held item, `None` for bare hands) can harvest
/// `block_id` under vanilla tool-tier rules.
pub fn can_harvest(tool_item: Option<&str>, block_id: &str) -> bool {
    let required = required_harvest_tier(block_id);
    required == 0 || pickaxe_tier(tool_item) >= required
}

/// Result of [`SurvivalWorld::eat_food`].
#[derive(Debug, Clone, PartialEq)]
pub struct EatResult {
    /// Item id that was consumed.
    pub item_id: String,
    /// Food points actually restored.
    pub hunger_restored: i32,
    /// Saturation actually restored.
    pub saturation_restored: f32,
    /// Food level after eating.
    pub food: i32,
    /// Saturation after eating.
    pub saturation: f32,
}

/// Result of [`SurvivalPlayer::apply_damage`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DamageOutcome {
    /// Health actually removed (`0.0` while invulnerable or already dead).
    pub applied: f32,
    /// Whether this damage killed the player.
    pub killed: bool,
}

/// A Survival player: 36-slot inventory, offhand, armor, and vitals.
#[derive(Debug, Clone)]
pub struct SurvivalPlayer {
    /// Stable entity id.
    pub entity_id: i32,
    /// Feet position in world coordinates.
    pub pos: [f64; 3],
    /// Current health, `0.0..=max_health`.
    pub health: f32,
    /// Maximum health.
    pub max_health: f32,
    /// Hunger level, `0..=20`.
    pub food: i32,
    /// Saturation, `0.0..=food`.
    pub saturation: f32,
    /// Accumulated exhaustion; every 4.0 drains saturation, then food.
    pub exhaustion: f32,
    /// Remaining invulnerability ticks after taking damage.
    pub hurt_ticks: u32,
    /// Whether the player is dead (until respawn).
    pub dead: bool,
    /// Selected hotbar slot index into `inventory` (`0..9`).
    pub held_slot: usize,
    /// Main inventory: slots `0..9` hotbar, `9..36` storage.
    pub inventory: [Option<ItemStack>; 36],
    /// Offhand slot.
    pub offhand: Option<ItemStack>,
    /// Armor slots (feet, legs, chest, head).
    pub armor: [Option<ItemStack>; 4],
    /// Ticks accumulated toward the next 80-tick natural regeneration heal.
    pub regen_ticks: u32,
    /// Ticks accumulated toward the next 80-tick starvation hit.
    pub starvation_ticks: u32,
}

impl SurvivalPlayer {
    /// A fresh player at full health/hunger with an empty inventory.
    pub fn new(entity_id: i32, pos: [f64; 3]) -> Self {
        Self {
            entity_id,
            pos,
            health: 20.0,
            max_health: 20.0,
            food: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            hurt_ticks: 0,
            dead: false,
            held_slot: 0,
            inventory: std::array::from_fn(|_| None),
            offhand: None,
            armor: [None, None, None, None],
            regen_ticks: 0,
            starvation_ticks: 0,
        }
    }

    /// The stack in the held hotbar slot, if any.
    pub fn held_stack(&self) -> Option<&ItemStack> {
        self.inventory.get(self.held_slot).and_then(Option::as_ref)
    }

    /// Adds a stack: merges into matching partial stacks first, then empty
    /// slots. Returns the leftover that did not fit, if any.
    pub fn add_item(&mut self, stack: ItemStack) -> Option<ItemStack> {
        if stack.is_empty() {
            return None;
        }
        let mut remaining = stack.count;
        for slot in &mut self.inventory {
            if remaining == 0 {
                break;
            }
            if let Some(existing) = slot.as_mut() {
                let space = existing.max_stack.saturating_sub(existing.count);
                let moved = space.min(remaining);
                if moved > 0 && existing.item_id == stack.item_id {
                    existing.count += moved;
                    remaining -= moved;
                }
            }
        }
        for slot in &mut self.inventory {
            if remaining == 0 {
                break;
            }
            if slot.is_none() {
                let moved = remaining.min(if stack.max_stack == 0 {
                    64
                } else {
                    stack.max_stack
                });
                *slot = Some(ItemStack {
                    item_id: stack.item_id.clone(),
                    count: moved,
                    max_stack: stack.max_stack,
                    damage: stack.damage,
                });
                remaining -= moved;
            }
        }
        if remaining == 0 {
            None
        } else {
            Some(ItemStack {
                item_id: stack.item_id,
                count: remaining,
                max_stack: stack.max_stack,
                damage: stack.damage,
            })
        }
    }

    /// Removes up to `count` of `item_id` (main inventory first, then
    /// offhand/armor). Returns how many were actually removed.
    pub fn remove_item(&mut self, item_id: &str, count: u32) -> u32 {
        self.drain_matching(&|id| id == item_id, count)
            .iter()
            .map(|s| s.count)
            .sum()
    }

    /// Removes up to `count` matching items and returns the drained stacks.
    pub fn take_item_by_id(&mut self, item_id: &str, count: u32) -> Vec<ItemStack> {
        self.drain_matching(&|id| id == item_id, count)
    }

    /// Total number of items across inventory, offhand, and armor.
    pub fn total_item_count(&self) -> u64 {
        let in_slots = |slots: &[Option<ItemStack>]| -> u64 {
            slots
                .iter()
                .flatten()
                .map(|s| u64::from(s.count))
                .sum::<u64>()
        };
        in_slots(&self.inventory)
            + self.offhand.as_ref().map_or(0, |s| u64::from(s.count))
            + in_slots(&self.armor)
    }

    /// Alias for [`Self::total_item_count`].
    pub fn total_items(&self) -> u64 {
        self.total_item_count()
    }

    /// Number of `item_id` items across inventory, offhand, and armor.
    pub fn count_of(&self, item_id: &str) -> u64 {
        let mut total = 0_u64;
        let mut tally = |slot: &Option<ItemStack>| {
            if let Some(stack) = slot
                && stack.item_id == item_id
            {
                total += u64::from(stack.count);
            }
        };
        for slot in &self.inventory {
            tally(slot);
        }
        tally(&self.offhand);
        for slot in &self.armor {
            tally(slot);
        }
        total
    }

    /// Applies damage unless dead or inside the invulnerability window.
    pub fn apply_damage(&mut self, amount: f32) -> DamageOutcome {
        if self.dead || self.hurt_ticks > 0 || amount <= 0.0 {
            return DamageOutcome::default();
        }
        let applied = amount.min(self.health).max(0.0);
        self.health -= applied;
        self.hurt_ticks = 10;
        let killed = self.health <= 0.0;
        if killed {
            self.health = 0.0;
            self.dead = true;
        }
        DamageOutcome { applied, killed }
    }

    /// One tick of vitals: invulnerability decay, natural regen at
    /// `food >= 18`, and starvation damage at `food == 0`.
    pub fn tick_vitals(&mut self) {
        if self.hurt_ticks > 0 {
            self.hurt_ticks -= 1;
        }
        if self.dead {
            return;
        }
        if self.food <= 0 {
            self.health = (self.health - 0.05).max(0.0);
            if self.health <= 0.0 {
                self.dead = true;
            }
        } else if self.food >= 18 && self.health < self.max_health {
            self.health = (self.health + 0.05).min(self.max_health);
            self.exhaustion += 0.1;
            if self.exhaustion >= 4.0 {
                self.exhaustion -= 4.0;
                if self.saturation > 0.0 {
                    self.saturation = (self.saturation - 1.0).max(0.0);
                } else if self.food > 0 {
                    self.food -= 1;
                }
            }
        }
        self.food = self.food.clamp(0, 20);
        self.saturation = self.saturation.clamp(0.0, self.food as f32);
    }

    /// One hunger/regen tick: 80-tick natural regeneration while
    /// `food >= 18` and 80-tick starvation damage (floored at 1.0 health)
    /// while `food == 0`. Returns `true` if starvation damaged the player.
    pub fn tick_hunger_and_regen(&mut self) -> bool {
        if self.hurt_ticks > 0 {
            self.hurt_ticks -= 1;
        }
        if self.dead {
            return false;
        }
        let mut damaged = false;
        if self.food <= 0 {
            self.regen_ticks = 0;
            self.starvation_ticks += 1;
            if self.starvation_ticks >= 80 {
                self.starvation_ticks = 0;
                if self.health > 1.0 {
                    let before = self.health;
                    self.health = (self.health - 1.0).max(1.0);
                    damaged = self.health < before;
                }
            }
        } else {
            self.starvation_ticks = 0;
            if self.food >= 18 && self.health < self.max_health {
                self.regen_ticks += 1;
                if self.regen_ticks >= 80 {
                    self.regen_ticks = 0;
                    self.health = (self.health + 1.0).min(self.max_health);
                    self.exhaustion += 6.0;
                    while self.exhaustion >= 4.0 {
                        self.exhaustion -= 4.0;
                        if self.saturation > 0.0 {
                            self.saturation = (self.saturation - 1.0).max(0.0);
                        } else if self.food > 0 {
                            self.food -= 1;
                        }
                    }
                }
            } else {
                self.regen_ticks = 0;
            }
        }
        self.food = self.food.clamp(0, 20);
        self.saturation = self.saturation.clamp(0.0, self.food as f32);
        damaged
    }

    /// Eats one food item from the held slot. Returns whether food was eaten.
    pub fn eat_held_food(&mut self) -> bool {
        self.consume_held_food(false).is_some()
    }

    /// Consumes one held food item. When `allow_at_full` is set (golden
    /// apple), eating is permitted at `food == 20`.
    pub fn consume_held_food(&mut self, allow_at_full: bool) -> Option<EatResult> {
        if self.dead || (self.food >= 20 && !allow_at_full) {
            return None;
        }
        let stack = self.held_stack().cloned()?;
        let (hunger, saturation) = food_value(&stack.item_id)?;
        let food_before = self.food;
        let saturation_before = self.saturation;
        self.food = (self.food + hunger).min(20);
        self.saturation = (self.saturation + saturation).min(self.food as f32);
        if let Some(slot) = self.inventory.get_mut(self.held_slot) {
            match slot {
                Some(s) if s.count > 1 => s.count -= 1,
                _ => *slot = None,
            }
        }
        Some(EatResult {
            item_id: stack.item_id,
            hunger_restored: self.food - food_before,
            saturation_restored: self.saturation - saturation_before,
            food: self.food,
            saturation: self.saturation,
        })
    }

    /// Respawns at `spawn_pos` at full health/hunger, clearing the
    /// inventory. Returns the dropped inventory stacks (uneaten loot).
    pub fn respawn(&mut self, spawn_pos: [f64; 3]) -> Vec<ItemStack> {
        let mut dropped: Vec<ItemStack> = Vec::new();
        for slot in self.inventory.iter_mut() {
            if let Some(stack) = slot.take()
                && !stack.is_empty()
            {
                dropped.push(stack);
            }
        }
        if let Some(stack) = self.offhand.take()
            && !stack.is_empty()
        {
            dropped.push(stack);
        }
        for slot in &mut self.armor {
            if let Some(stack) = slot.take()
                && !stack.is_empty()
            {
                dropped.push(stack);
            }
        }
        self.pos = spawn_pos;
        self.health = self.max_health;
        self.food = 20;
        self.saturation = 5.0;
        self.exhaustion = 0.0;
        self.hurt_ticks = 0;
        self.dead = false;
        self.regen_ticks = 0;
        self.starvation_ticks = 0;
        dropped
    }

    /// Crafts by recipe name; see [`craft_shaped_or_shapeless`].
    pub fn craft_shaped_or_shapeless(&mut self, recipe: &str) -> Option<ItemStack> {
        craft_shaped_or_shapeless(self, recipe)
    }

    fn drain_matching<F: Fn(&str) -> bool>(
        &mut self,
        matches: &F,
        count: u32,
    ) -> Vec<ItemStack> {
        let mut removed: Vec<ItemStack> = Vec::new();
        let mut remaining = count;
        let mut slots: Vec<&mut Option<ItemStack>> = self
            .inventory
            .iter_mut()
            .chain(std::iter::once(&mut self.offhand))
            .chain(self.armor.iter_mut())
            .collect();
        for slot in slots.iter_mut() {
            if remaining == 0 {
                break;
            }
            if let Some(stack) = slot.as_mut()
                && matches(&stack.item_id)
                && stack.count > 0
            {
                let moved = stack.count.min(remaining);
                removed.push(ItemStack {
                    item_id: stack.item_id.clone(),
                    count: moved,
                    max_stack: stack.max_stack,
                    damage: stack.damage,
                });
                stack.count -= moved;
                remaining -= moved;
                if stack.count == 0 {
                    **slot = None;
                }
            }
        }
        removed
    }
}

/// A dropped item entity with gravity, ground collision, pickup delay,
/// magnet pickup, and a 6,000-tick despawn lifetime.
#[derive(Debug, Clone)]
pub struct DroppedItem {
    /// Stable entity id.
    pub entity_id: i32,
    /// World position.
    pub pos: [f64; 3],
    /// Velocity per tick.
    pub vel: [f64; 3],
    /// The dropped stack.
    pub stack: ItemStack,
    /// Ticks since spawn; despawns at 6,000.
    pub age_ticks: u32,
    /// Ticks remaining before pickup is allowed.
    pub pickup_delay: u32,
    /// Whether the entity is resting on a solid block.
    pub on_ground: bool,
}

impl DroppedItem {
    /// A newly spawned drop with the standard 10-tick pickup delay.
    pub fn new(entity_id: i32, pos: [f64; 3], stack: ItemStack) -> Self {
        Self {
            entity_id,
            pos,
            vel: [0.0, 0.0, 0.0],
            stack,
            age_ticks: 0,
            pickup_delay: 10,
            on_ground: false,
        }
    }
}

/// Day/night world clock: `time_of_day` wraps every 24,000 ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldClock {
    /// Total ticks since world creation.
    pub world_age: u64,
    /// Ticks into the current day, `0..24_000` (0 = dawn).
    pub time_of_day: u64,
}

impl WorldClock {
    /// A clock at age/day-time zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances one tick.
    pub fn tick(&mut self) {
        self.world_age += 1;
        self.time_of_day = (self.time_of_day + 1) % 24_000;
    }

    /// Whether it is night (`13_000..23_000`).
    pub fn is_night(&self) -> bool {
        (13_000..23_000).contains(&self.time_of_day)
    }

    /// Sleeps until the next dawn (`time_of_day == 0` of the next day).
    pub fn sleep_to_dawn(&mut self) {
        let delta = 24_000 - self.time_of_day % 24_000;
        self.world_age += delta;
        self.time_of_day = 0;
    }
}

/// Vanilla Survival drop for breaking `block_name`, or `None` for
/// air/bedrock. Unknown solid blocks drop themselves.
pub fn block_break_drop(block_name: &str) -> Option<ItemStack> {
    let id = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    if matches!(id, "air" | "bedrock" | "cave_air" | "void_air") {
        return None;
    }
    let item = match id {
        "stone" => "minecraft:cobblestone",
        "grass_block" | "dirt" => "minecraft:dirt",
        "coal_ore" | "deepslate_coal_ore" => "minecraft:coal",
        "iron_ore" | "deepslate_iron_ore" => "minecraft:raw_iron",
        "diamond_ore" | "deepslate_diamond_ore" => "minecraft:diamond",
        "gold_ore" | "deepslate_gold_ore" => "minecraft:raw_gold",
        "copper_ore" | "deepslate_copper_ore" => "minecraft:raw_copper",
        _ => return Some(ItemStack::new(block_name, 1)),
    };
    Some(ItemStack::new(item, 1))
}

/// Ticks of burn time provided by one fuel item (`0` = not fuel).
pub fn fuel_burn_ticks(item_id: &str) -> u32 {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    match id {
        "coal" | "charcoal" => 1600,
        "coal_block" => 16_000,
        "lava_bucket" => 20_000,
        "stick" => 100,
        "dried_kelp_block" => 4000,
        "blaze_rod" => 2400,
        _ if id.ends_with("_planks") => 300,
        _ if id.ends_with("_log") || id.ends_with("_stem") => 300,
        _ if id.ends_with("_wood") || id.ends_with("_hyphae") => 300,
        _ => 0,
    }
}

/// Smelting result for an input item, or `None` if it does not smelt.
pub fn smelt_result(item_id: &str) -> Option<&'static str> {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    Some(match id {
        "raw_iron" => "minecraft:iron_ingot",
        "raw_gold" => "minecraft:gold_ingot",
        "raw_copper" => "minecraft:copper_ingot",
        "cobblestone" => "minecraft:stone",
        "cobbled_deepslate" => "minecraft:deepslate",
        "sand" => "minecraft:glass",
        "red_sand" => "minecraft:red_stained_glass",
        "beef" => "minecraft:cooked_beef",
        "porkchop" => "minecraft:cooked_porkchop",
        "chicken" => "minecraft:cooked_chicken",
        "mutton" => "minecraft:cooked_mutton",
        "cod" => "minecraft:cooked_cod",
        "salmon" => "minecraft:cooked_salmon",
        "potato" => "minecraft:baked_potato",
        "wet_sponge" => "minecraft:sponge",
        "clay_ball" => "minecraft:terracotta",
        "netherrack" => "minecraft:nether_bricks",
        _ if id.ends_with("_log") || id.ends_with("_stem") => "minecraft:charcoal",
        _ => return None,
    })
}

/// Furnaces indexed by block position.
pub type FurnaceMap = HashMap<BlockPos, FurnaceState>;

/// A smelting furnace with input/fuel/output slots and burn/cook progress.
#[derive(Debug, Clone)]
pub struct FurnaceState {
    /// Item being cooked.
    pub input: Option<ItemStack>,
    /// Fuel stack; one unit is consumed when the burn runs out.
    pub fuel: Option<ItemStack>,
    /// Smelted output.
    pub output: Option<ItemStack>,
    /// Ticks of burn time remaining.
    pub burn_ticks_remaining: u32,
    /// Total burn time granted by the current fuel unit.
    pub burn_ticks_total: u32,
    /// Progress toward the 200-tick cook time for the current item.
    pub cook_ticks: u32,
    /// Total cook time required per item (vanilla 200 ticks / 10s).
    pub cook_ticks_total: u32,
}

impl Default for FurnaceState {
    fn default() -> Self {
        Self {
            input: None,
            fuel: None,
            output: None,
            burn_ticks_remaining: 0,
            burn_ticks_total: 0,
            cook_ticks: 0,
            cook_ticks_total: 200,
        }
    }
}

impl FurnaceState {
    /// An empty furnace.
    pub fn new() -> Self {
        Self::default()
    }

    /// Total items across input, fuel, and output slots.
    pub fn total_items(&self) -> u64 {
        let count = |slot: &Option<ItemStack>| -> u64 {
            slot.as_ref().map_or(0, |s| u64::from(s.count))
        };
        count(&self.input) + count(&self.fuel) + count(&self.output)
    }

    fn can_accept_output(&self, result: &str) -> bool {
        match &self.output {
            None => true,
            Some(out) => out.item_id == result && out.count < out.max_stack,
        }
    }

    /// One furnace tick. Returns the number of items smelted this tick (0/1).
    pub fn tick(&mut self) -> u32 {
        let Some(input) = self.input.as_ref() else {
            self.cook_ticks = 0;
            if self.burn_ticks_remaining > 0 {
                self.burn_ticks_remaining -= 1;
            }
            return 0;
        };
        let Some(result) = smelt_result(&input.item_id) else {
            self.cook_ticks = 0;
            if self.burn_ticks_remaining > 0 {
                self.burn_ticks_remaining -= 1;
            }
            return 0;
        };
        if !self.can_accept_output(result) {
            return 0;
        }
        if self.burn_ticks_remaining == 0 {
            let Some(fuel) = self.fuel.as_mut() else {
                self.cook_ticks = 0;
                return 0;
            };
            let burn = fuel_burn_ticks(&fuel.item_id);
            if burn == 0 {
                self.cook_ticks = 0;
                return 0;
            }
            fuel.count -= 1;
            if fuel.count == 0 {
                self.fuel = None;
            }
            self.burn_ticks_remaining = burn;
            self.burn_ticks_total = burn;
        }
        self.burn_ticks_remaining -= 1;
        self.cook_ticks += 1;
        if self.cook_ticks < self.cook_ticks_total.max(1) {
            return 0;
        }
        self.cook_ticks = 0;
        if let Some(inp) = self.input.as_mut() {
            inp.count -= 1;
            if inp.count == 0 {
                self.input = None;
            }
        }
        match self.output.as_mut() {
            Some(out) => out.count += 1,
            None => {
                self.output = Some(ItemStack::new(result, 1));
            }
        }
        1
    }
}

fn normalize_recipe(recipe: &str) -> &str {
    let id = recipe.strip_prefix("minecraft:").unwrap_or(recipe);
    match id {
        "planks" => "oak_planks",
        "sticks" => "stick",
        "torches" => "torch",
        other => other,
    }
}

fn is_planks(item_id: &str) -> bool {
    item_id
        .strip_prefix("minecraft:")
        .unwrap_or(item_id)
        .ends_with("_planks")
}

fn is_log(item_id: &str) -> bool {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    id.ends_with("_log") || id.ends_with("_stem")
}

fn planks_for_log(item_id: &str) -> String {
    let id = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
    let base = id
        .strip_suffix("_log")
        .or_else(|| id.strip_suffix("_stem"))
        .unwrap_or(id);
    format!("minecraft:{base}_planks")
}

/// Crafts by recipe name (`oak_planks`, `stick`, `crafting_table`,
/// `furnace`, `chest`, `torch`, optionally `minecraft:`-prefixed). Shapeless
/// matching: ingredients are consumed from the inventory and the output is
/// added. If any ingredient is missing, returns `None` and consumes nothing.
pub fn craft_shaped_or_shapeless(
    player: &mut SurvivalPlayer,
    recipe: &str,
) -> Option<ItemStack> {
    let name = normalize_recipe(recipe);
    enum Ingredient {
        Exact(&'static str),
        Planks,
        Log,
    }
    let (ingredients, output): (Vec<(Ingredient, u32)>, ItemStack) = match name {
        "oak_planks" => (
            vec![(Ingredient::Log, 1)],
            ItemStack::new("minecraft:oak_planks", 4),
        ),
        "stick" => (
            vec![(Ingredient::Planks, 2)],
            ItemStack::new("minecraft:stick", 4),
        ),
        "crafting_table" => (
            vec![(Ingredient::Planks, 4)],
            ItemStack::new("minecraft:crafting_table", 1),
        ),
        "furnace" => (
            vec![(Ingredient::Exact("minecraft:cobblestone"), 8)],
            ItemStack::new("minecraft:furnace", 1),
        ),
        "chest" => (
            vec![(Ingredient::Planks, 8)],
            ItemStack::new("minecraft:chest", 1),
        ),
        "torch" => (
            vec![
                (Ingredient::Exact("minecraft:coal"), 1),
                (Ingredient::Exact("minecraft:stick"), 1),
            ],
            ItemStack::new("minecraft:torch", 4),
        ),
        _ => return None,
    };

    // Output id for the generic log->planks recipe depends on the log used,
    // resolved at consume time below.
    let count_matching = |player: &SurvivalPlayer, ing: &Ingredient| -> u64 {
        match ing {
            Ingredient::Exact(id) => player.count_of(id),
            Ingredient::Planks => player
                .inventory
                .iter()
                .flatten()
                .filter(|s| is_planks(&s.item_id))
                .map(|s| u64::from(s.count))
                .sum(),
            Ingredient::Log => player
                .inventory
                .iter()
                .flatten()
                .filter(|s| is_log(&s.item_id))
                .map(|s| u64::from(s.count))
                .sum(),
        }
    };
    for (ing, need) in &ingredients {
        if count_matching(player, ing) < u64::from(*need) {
            return None;
        }
    }

    // Resolve the log-derived output id from the log that will be consumed.
    let mut actual_output = output.clone();
    if name == "oak_planks"
        && let Some(log) = player
            .inventory
            .iter()
            .flatten()
            .find(|s| is_log(&s.item_id))
    {
        actual_output = ItemStack::new(planks_for_log(&log.item_id), 4);
    }

    // Simulate on a clone first: if the output would not fit after consuming
    // the ingredients, fail without touching the real inventory.
    let mut simulated = player.clone();
    for (ing, need) in &ingredients {
        match ing {
            Ingredient::Exact(id) => {
                simulated.take_item_by_id(id, *need);
            }
            Ingredient::Planks => {
                simulated.drain_matching(&|id| is_planks(id), *need);
            }
            Ingredient::Log => {
                simulated.drain_matching(&|id| is_log(id), *need);
            }
        }
    }
    if simulated.add_item(actual_output.clone()).is_some() {
        return None;
    }

    for (ing, need) in &ingredients {
        match ing {
            Ingredient::Exact(id) => {
                player.take_item_by_id(id, *need);
            }
            Ingredient::Planks => {
                player.drain_matching(&|id| is_planks(id), *need);
            }
            Ingredient::Log => {
                player.drain_matching(&|id| is_log(id), *need);
            }
        }
    }
    match player.add_item(actual_output.clone()) {
        None => Some(actual_output),
        Some(leftover) => {
            // Unreachable after the simulation above; keep the output safe
            // in the offhand rather than losing it.
            if player.offhand.is_none() {
                player.offhand = Some(leftover);
                Some(actual_output)
            } else {
                None
            }
        }
    }
}

/// Events produced by one [`SurvivalWorld::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurvivalTickEvents {
    /// Dropped-item entities fully collected into player inventories.
    pub picked_up_items: u32,
    /// Items smelted by furnaces this tick.
    pub smelted_items: u32,
    /// Dropped items removed by the 6,000-tick despawn.
    pub despawned_drops: u32,
    /// Players whose health decreased (starvation) this tick.
    pub damaged_players: u32,
}

/// The Survival world state: clock, players, drops, and furnaces.
#[derive(Debug, Clone, Default)]
pub struct SurvivalWorld {
    /// Day/night clock.
    pub clock: WorldClock,
    /// Players by entity id.
    pub players: BTreeMap<i32, SurvivalPlayer>,
    /// Live dropped-item entities.
    pub drops: Vec<DroppedItem>,
    /// Furnaces by block position. (`BlockPos` has no `Ord`, so a hash map.)
    pub furnaces: FurnaceMap,
    /// Next dropped-item entity id to assign.
    pub next_drop_entity_id: i32,
}

impl SurvivalWorld {
    /// An empty world at dawn.
    pub fn new() -> Self {
        Self {
            clock: WorldClock::new(),
            players: BTreeMap::new(),
            drops: Vec::new(),
            furnaces: HashMap::new(),
            next_drop_entity_id: 1,
        }
    }

    /// Adds a player and returns its entity id.
    pub fn add_player(&mut self, player: SurvivalPlayer) -> i32 {
        let id = player.entity_id;
        self.players.insert(id, player);
        id
    }

    /// Spawns a dropped item entity. Returns its entity id.
    pub fn spawn_drop(&mut self, pos: [f64; 3], stack: ItemStack) -> i32 {
        let entity_id = self.next_drop_entity_id;
        self.next_drop_entity_id += 1;
        self.drops.push(DroppedItem::new(entity_id, pos, stack));
        entity_id
    }

    /// Breaks a block: spawns its Survival drop as a dropped-item entity at
    /// the block center. Returns the drop entity id, if any.
    pub fn break_block(&mut self, pos: BlockPos, block_name: &str) -> Option<i32> {
        let stack = block_break_drop(block_name)?;
        Some(self.break_block_with_drop(pos, stack))
    }

    /// Spawns an explicit loot-table drop stack at the broken block's center.
    pub fn break_block_with_drop(&mut self, pos: BlockPos, stack: ItemStack) -> i32 {
        let center = [
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
        ];
        self.spawn_drop(center, stack)
    }

    /// Gets (creating if absent) the furnace at `pos`.
    pub fn furnace_or_insert(&mut self, pos: BlockPos) -> &mut FurnaceState {
        self.furnaces.entry(pos).or_default()
    }

    /// Advances every furnace by one tick. Returns the number of items
    /// smelted this tick.
    pub fn tick_furnaces(&mut self) -> u32 {
        let mut smelted = 0;
        for furnace in self.furnaces.values_mut() {
            smelted += furnace.tick();
        }
        smelted
    }

    /// Eats one edible item from `entity_id`'s held slot. Refuses when the
    /// player is dead, holds no food, or is already at `food == 20` (except
    /// for golden apples).
    pub fn eat_food(&mut self, entity_id: i32) -> Result<EatResult, String> {
        let player = self
            .players
            .get_mut(&entity_id)
            .ok_or_else(|| format!("unknown player {entity_id}"))?;
        if player.dead {
            return Err("player is dead".to_string());
        }
        let stack = player
            .held_stack()
            .cloned()
            .ok_or_else(|| "no held item".to_string())?;
        if food_value(&stack.item_id).is_none() {
            return Err(format!("{} is not edible", stack.item_id));
        }
        let bare = stack.item_id.strip_prefix("minecraft:").unwrap_or(&stack.item_id);
        let allow_full = bare == "golden_apple";
        if player.food >= 20 && !allow_full {
            return Err("food is already full".to_string());
        }
        player
            .consume_held_food(allow_full)
            .ok_or_else(|| "cannot eat".to_string())
    }

    /// Damages the held tool of `entity_id` by one point. Returns the broken
    /// item id when the tool reaches its maximum durability and is removed.
    pub fn damage_held_tool(&mut self, entity_id: i32) -> Option<String> {
        let player = self.players.get_mut(&entity_id)?;
        if player.dead {
            return None;
        }
        let slot = player.held_slot;
        let broken = {
            let stack = player.inventory.get_mut(slot)?.as_mut()?;
            let max = stack.max_durability()?;
            stack.damage = stack.damage.saturating_add(1);
            if stack.damage >= max {
                Some(stack.item_id.clone())
            } else {
                None
            }
        };
        if broken.is_some() {
            player.inventory[slot] = None;
        }
        broken
    }

    /// Advances hunger, natural regeneration, and starvation for every
    /// player by one tick.
    pub fn tick_hunger_and_regen(&mut self) {
        for player in self.players.values_mut() {
            player.tick_hunger_and_regen();
        }
    }

    /// Respawns a player: its inventory becomes dropped entities at the
    /// death position, then vitals reset at `spawn_pos`. Returns the new
    /// drop entity ids.
    pub fn respawn_player(&mut self, entity_id: i32, spawn_pos: [f64; 3]) -> Vec<i32> {
        let Some(player) = self.players.get_mut(&entity_id) else {
            return Vec::new();
        };
        let death_pos = player.pos;
        let dropped = player.respawn(spawn_pos);
        let mut ids = Vec::new();
        for stack in dropped {
            ids.push(self.spawn_drop(death_pos, stack));
        }
        ids
    }

    /// Advances the world one tick: clock, player vitals, drop physics /
    /// pickup / despawn, and furnaces. `is_solid(x, y, z)` reports solid
    /// blocks for ground collision.
    pub fn tick<F: Fn(i32, i32, i32) -> bool>(
        &mut self,
        is_solid: F,
    ) -> SurvivalTickEvents {
        let mut events = SurvivalTickEvents::default();
        self.clock.tick();

        for player in self.players.values_mut() {
            let health_before = player.health;
            let dead_before = player.dead;
            let damaged = player.tick_hunger_and_regen();
            if damaged || player.health < health_before || (player.dead && !dead_before) {
                events.damaged_players += 1;
            }
        }

        events.smelted_items += self.tick_furnaces();

        let mut index = 0;
        while index < self.drops.len() {
            let mut despawned = false;
            let mut collected = false;
            {
                let drop = &mut self.drops[index];
                drop.age_ticks += 1;
                if drop.pickup_delay > 0 {
                    drop.pickup_delay -= 1;
                }
                // Gravity and ground landing: snap when the feet cross the
                // top surface of the solid block they just entered.
                drop.vel[1] = (drop.vel[1] - 0.04).max(-3.0);
                let prev_y = drop.pos[1];
                drop.pos[1] += drop.vel[1];
                let bx = drop.pos[0].floor() as i32;
                let bz = drop.pos[2].floor() as i32;
                let feet_y = drop.pos[1].floor() as i32;
                drop.on_ground = false;
                if is_solid(bx, feet_y, bz) {
                    let ground_top = f64::from(feet_y + 1);
                    if prev_y >= ground_top && drop.pos[1] <= ground_top {
                        drop.pos[1] = ground_top;
                        drop.vel[1] = 0.0;
                        drop.on_ground = true;
                    }
                }
                if drop.age_ticks >= 6000 {
                    despawned = true;
                }
            }
            if despawned {
                self.drops.remove(index);
                events.despawned_drops += 1;
                continue;
            }
            // Magnet pickup into the nearest living player in range.
            if self.drops[index].pickup_delay == 0 {
                let drop = &self.drops[index];
                let mut best: Option<i32> = None;
                let mut best_dist_sq = f64::MAX;
                for player in self.players.values() {
                    if player.dead {
                        continue;
                    }
                    let dx = player.pos[0] - drop.pos[0];
                    let dy = player.pos[1] - drop.pos[1];
                    let dz = player.pos[2] - drop.pos[2];
                    let dist_sq = dx * dx + dy * dy + dz * dz;
                    if dist_sq <= 2.25 && dist_sq < best_dist_sq {
                        best_dist_sq = dist_sq;
                        best = Some(player.entity_id);
                    }
                }
                if let Some(player_id) = best {
                    let stack = self.drops[index].stack.clone();
                    if let Some(player) = self.players.get_mut(&player_id) {
                        match player.add_item(stack) {
                            None => collected = true,
                            Some(leftover) => {
                                self.drops[index].stack = leftover;
                            }
                        }
                    }
                }
            }
            if collected {
                self.drops.remove(index);
                events.picked_up_items += 1;
            } else {
                index += 1;
            }
        }

        events
    }

    /// Every item in the world: player inventories/offhand/armor, live
    /// drops, and furnace input/fuel/output slots.
    pub fn total_conserved_items(&self) -> u64 {
        let players: u64 = self
            .players
            .values()
            .map(SurvivalPlayer::total_item_count)
            .sum();
        let drops: u64 = self
            .drops
            .iter()
            .map(|d| u64::from(d.stack.count))
            .sum();
        let furnaces: u64 = self.furnaces.values().map(FurnaceState::total_items).sum();
        players + drops + furnaces
    }
}

/// Alias: the world also acts as the dropped-item manager.
pub type ItemDropManager = SurvivalWorld;
