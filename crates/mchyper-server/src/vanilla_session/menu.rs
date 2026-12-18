use super::{
    ClickContainerC2S, PackContentRegistry, SurvivalItemStack as Stack, SurvivalPlayer,
    apply_stack_click,
};

type Slot = Option<Stack>;

#[derive(Clone, Default)]
pub(super) struct Menu {
    grid: [Slot; 9],
    cursor: Slot,
    revision: i32,
    pub(super) drops: Vec<Stack>,
}

fn accepts(registry: &PackContentRegistry, choices: &[String], item: &str) -> bool {
    choices.iter().any(|key| {
        key == item
            || (key.starts_with('#')
                && registry
                    .resolve_ingredient_items(key)
                    .iter()
                    .any(|id| id == item))
    })
}

// Match alternatives one-to-one. A greedy assignment fails for overlapping tags.
fn assign(options: &[u16], used: u16) -> bool {
    let Some((first, rest)) = options.split_first() else {
        return true;
    };
    let mut available = *first & !used;
    while available != 0 {
        let bit = available & available.wrapping_neg();
        if assign(rest, used | bit) {
            return true;
        }
        available ^= bit;
    }
    false
}

impl Menu {
    fn result(&self, registry: &PackContentRegistry, size: usize) -> Slot {
        let grid = &self.grid[..size * size];
        let occupied: Vec<_> = grid
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s)))
            .collect();
        if occupied.is_empty() {
            return None;
        }
        let x = occupied.iter().map(|(i, _)| i % size).min()?;
        let y = occupied[0].0 / size;
        let width = occupied.iter().map(|(i, _)| i % size).max()? + 1 - x;
        let height = occupied.last()?.0 / size + 1 - y;
        for recipe in &registry.recipes {
            let Some(pattern) = registry.shaped_patterns.get(&recipe.id) else {
                continue;
            };
            if recipe.result_item.is_empty() || recipe.result_count == 0 {
                continue;
            }
            let matches = match recipe.recipe_type.as_str() {
                "minecraft:crafting_shaped"
                    if usize::from(pattern.width) == width
                        && usize::from(pattern.height) == height
                        && pattern.cells.len() == width * height =>
                {
                    [false, true].into_iter().any(|mirror| {
                        pattern.cells.iter().enumerate().all(|(i, choices)| {
                            let col = if mirror {
                                width - 1 - i % width
                            } else {
                                i % width
                            };
                            let cell = &grid[(y + i / width) * size + x + col];
                            cell.as_ref().map_or_else(
                                || choices.is_empty(),
                                |s| accepts(registry, choices, &s.item_id),
                            )
                        })
                    })
                }
                "minecraft:crafting_shapeless" if pattern.cells.len() == occupied.len() => {
                    let mut masks = Vec::new();
                    for choices in &pattern.cells {
                        let mut mask = 0u16;
                        for (index, (_, stack)) in occupied.iter().enumerate() {
                            if accepts(registry, choices, &stack.item_id) {
                                mask |= 1 << index;
                            }
                        }
                        masks.push(mask);
                    }
                    masks.sort_by_key(|mask| mask.count_ones());
                    assign(&masks, 0)
                }
                _ => false,
            };
            if matches {
                return Some(Stack::new(&recipe.result_item, recipe.result_count));
            }
        }
        None
    }

    pub(super) fn returned(&self, player: &SurvivalPlayer) -> (SurvivalPlayer, Vec<Stack>) {
        let mut copy = player.clone();
        let overflow = self
            .cursor
            .iter()
            .chain(self.grid.iter().flatten())
            .filter_map(|stack| copy.add_item(stack.clone()))
            .collect();
        (copy, overflow)
    }

    fn take_result(
        &mut self,
        result: Stack,
        player: &mut SurvivalPlayer,
        limits: &super::ItemLimits,
    ) -> bool {
        if let Some(held) = &mut self.cursor {
            if held.item_id != result.item_id
                || held.max_stack.saturating_sub(held.count) < result.count
            {
                return false;
            }
            held.count += result.count;
        } else {
            self.cursor = Some(result);
        }
        self.consume(player, limits);
        true
    }

    fn consume(&mut self, player: &mut SurvivalPlayer, limits: &super::ItemLimits) {
        for slot in &mut self.grid {
            let Some(input) = slot else { continue };
            let residue = limits.remainder(&input.item_id).map(|id| {
                let mut item = Stack::new(id, 1);
                item.max_stack = limits.get(id);
                item
            });
            input.count -= 1;
            self.revision = (self.revision + 1) & 32767;
            if input.count == 0 {
                if residue.is_some() {
                    self.revision = (self.revision + 1) & 32767;
                }
                *slot = residue;
            } else if let Some(item) = residue {
                // ResultSlot.onTake tries the inventory before dropping the remainder.
                if let Some(extra) = player.add_item(item) {
                    self.drops.push(extra);
                }
            }
        }
    }

    fn quick_result(
        &mut self,
        player: &mut SurvivalPlayer,
        registry: &PackContentRegistry,
        size: usize,
        limits: &super::ItemLimits,
        first: Stack,
    ) -> bool {
        // Result clicks traverse hotbar 8..0, then main storage 35..9.
        let order = (0..9).rev().chain((9..36).rev());
        let mut changed = false;
        let mut next = Some(first.clone());
        while let Some(mut output) = next {
            if output.item_id != first.item_id || output.damage != first.damage {
                break;
            }
            output.max_stack = limits.get(&output.item_id);
            let before = output.count;
            for i in order.clone() {
                if let Some(dest) = &mut player.inventory[i] {
                    if dest.item_id == output.item_id && dest.damage == output.damage {
                        let moved = output
                            .count
                            .min(output.max_stack.saturating_sub(dest.count));
                        dest.count += moved;
                        output.count -= moved;
                    }
                }
                if output.count == 0 {
                    break;
                }
            }
            if output.count > 0
                && let Some(i) = order.clone().find(|&i| player.inventory[i].is_none())
            {
                let mut placed = output.clone();
                placed.count = placed.count.min(placed.max_stack);
                output.count -= placed.count;
                player.inventory[i] = Some(placed);
            }
            if output.count == before {
                break;
            }
            changed = true;
            if output.count > 0 {
                self.drops.push(output);
            }
            self.consume(player, limits);
            next = self.result(registry, size);
        }
        changed
    }

    fn table_slot<'a>(&'a mut self, player: &'a mut SurvivalPlayer, wire: usize) -> &'a mut Slot {
        match wire {
            1..=9 => &mut self.grid[wire - 1],
            10..=45 => &mut player.inventory[(wire - 1) % 36],
            _ => unreachable!("invalid crafting table input"),
        }
    }

    fn table_quick_move(
        &mut self,
        player: &mut SurvivalPlayer,
        source: usize,
        limits: &super::ItemLimits,
    ) -> bool {
        let Some(mut held) = self.table_slot(player, source).take() else {
            return false;
        };
        held.max_stack = limits.get(&held.item_id);
        let before = held.count;
        let targets = match source {
            1..=9 => [10..46, 0..0],
            10..=36 => [1..10, 37..46],
            _ => [1..10, 10..37],
        };
        for range in targets {
            // moveItemStackTo merges before considering any empty slot.
            for wire in range.clone() {
                if let Some(existing) = self.table_slot(player, wire) {
                    if existing.item_id != held.item_id || existing.damage != held.damage {
                        continue;
                    }
                    let moved = held
                        .count
                        .min(held.max_stack.saturating_sub(existing.count));
                    existing.count += moved;
                    held.count -= moved;
                    if held.count == 0 {
                        return true;
                    }
                }
            }
            for wire in range {
                let slot = self.table_slot(player, wire);
                if slot.is_none() {
                    let mut placed = held.clone();
                    placed.count = held.count.min(held.max_stack);
                    held.count -= placed.count;
                    *slot = Some(placed);
                    break;
                }
            }
            if held.count != before {
                break;
            }
        }
        let changed = held.count != before;
        *self.table_slot(player, source) = (held.count > 0).then_some(held);
        changed
    }

    pub(super) fn stale(&self, click: &ClickContainerC2S) -> bool {
        self.revision != click.state_id
    }

    // A stale click is still applied. The server replies with the entire
    // authoritative menu, including the cursor, in a single state revision.
    pub(super) fn content(
        &self,
        player: &SurvivalPlayer,
        registry: Option<&PackContentRegistry>,
        table: &super::ItemProtocolTable,
        window_id: u8,
    ) -> Option<super::ContainerSetContentS2C> {
        use super::WireSlot;
        let wire = |slot: &Slot| match slot {
            None => Some(WireSlot::EMPTY),
            Some(s) => Some(WireSlot::new(
                i32::try_from(s.count).ok()?,
                table.lookup(&s.item_id)?,
            )),
        };
        let size = if window_id == 0 { 2 } else { 3 };
        let mut slots = vec![wire(&registry.and_then(|r| self.result(r, size)))?];
        for slot in &self.grid[..size * size] {
            slots.push(wire(slot)?);
        }
        if window_id == 0 {
            for slot in player.armor.iter().rev() {
                slots.push(wire(slot)?);
            }
        }
        for i in (9..36).chain(0..9) {
            slots.push(wire(&player.inventory[i])?);
        }
        if window_id == 0 {
            slots.push(wire(&player.offhand)?);
        }
        Some(super::ContainerSetContentS2C {
            window_id,
            state_id: self.revision,
            slots,
            carried: wire(&self.cursor)?,
        })
    }

    pub(super) fn click(
        &mut self,
        player: &mut SurvivalPlayer,
        registry: Option<&PackContentRegistry>,
        limits: &super::ItemLimits,
        click: &ClickContainerC2S,
    ) -> Vec<(i16, Slot, i32)> {
        let size = if click.window_id == 0 { 2 } else { 3 };
        let start = if size == 2 { 9 } else { 10 };
        let wire = |i: usize| start + (i + 27) % 36;
        let stale = self.stale(click);
        let before = player.inventory.clone();
        let old = self.grid.clone();
        let mut result = registry.and_then(|r| self.result(r, size));
        if let Some(stack) = &mut result {
            stack.max_stack = limits.get(&stack.item_id);
        }
        let selected = usize::try_from(click.slot).ok();
        let mut accepted = false;
        if click.mode == 1 && selected == Some(0) && matches!(click.button, 0 | 1) {
            if let (Some(reg), Some(first)) = (registry, result.clone()) {
                accepted = self.quick_result(player, reg, size, limits, first);
            }
        } else if size == 3 && click.mode == 1 && matches!(click.button, 0 | 1) {
            if let Some(source @ 1..=45) = selected {
                accepted = self.table_quick_move(player, source, limits);
            }
        } else if click.mode == 0 && matches!(click.button, 0 | 1) {
            if let Some(index) = selected {
                if index == 0 {
                    if let Some(stack) = result.clone() {
                        accepted = self.take_result(stack, player, limits);
                    }
                } else if index <= size * size {
                    accepted = apply_stack_click(
                        &mut self.grid[index - 1],
                        &mut self.cursor,
                        click.button,
                    );
                } else if (start..start + 36).contains(&index) {
                    let slot = &mut player.inventory[(index - start + 9) % 36];
                    if let Some(stack) = slot {
                        stack.max_stack = limits.get(&stack.item_id);
                    }
                    accepted = apply_stack_click(slot, &mut self.cursor, click.button);
                }
            }
        }
        // Predictions are never authoritative. Correct stale or unsupported operations.
        let reset = !accepted || stale;
        if self.grid != old && selected != Some(0) {
            self.revision = (self.revision + 1) & 32767;
        }
        let mut changes = Vec::new();
        for (i, slot) in player.inventory.iter().enumerate() {
            if reset || before[i] != *slot {
                changes.push((wire(i) as i16, slot.clone()));
            }
        }
        for (i, slot) in self.grid[..size * size].iter().enumerate() {
            if reset || old[i] != *slot {
                changes.push(((i + 1) as i16, slot.clone()));
            }
        }
        if reset || self.grid != old {
            changes.push((0, registry.and_then(|r| self.result(r, size))));
        }
        changes.push((-1, self.cursor.clone()));
        if stale {
            self.revision = (self.revision + 1) & 32767;
            return changes
                .into_iter()
                .map(|(slot, stack)| (slot, stack, self.revision))
                .collect();
        }
        changes
            .into_iter()
            .map(|(slot, stack)| {
                self.revision = (self.revision + 1) & 32767;
                (slot, stack, self.revision)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mchyper_mmt::content_registry::{RecipeEntry, ShapedRecipePattern};
    use mchyper_proto::packets::Packet;

    fn registry(shaped: bool) -> PackContentRegistry {
        let mut reg = PackContentRegistry::default();
        let a = vec!["a".to_owned()];
        let b = vec!["b".to_owned()];
        let (kind, cells) = if shaped {
            ("minecraft:crafting_shaped", vec![a.clone(), b, a, vec![]])
        } else {
            (
                "minecraft:crafting_shapeless",
                vec![vec!["a".into(), "b".into()], a.clone(), a],
            )
        };
        reg.shaped_patterns.insert(
            "recipe".into(),
            ShapedRecipePattern {
                width: if shaped { 2 } else { 3 },
                height: if shaped { 2 } else { 1 },
                cells,
            },
        );
        reg.recipes.push(RecipeEntry {
            id: "recipe".into(),
            recipe_type: kind.into(),
            result_item: "output".into(),
            result_count: 4,
            ingredient_keys: vec!["a".into(), "b".into()],
        });
        reg
    }

    #[test]
    #[ignore = "generated by bun tools/product.ts api"]
    fn stock_recipe_grids() {
        let cases = std::fs::read_to_string(std::env::var("MCHYPER_GRIDS").unwrap()).unwrap();
        let registries = [registry(true), registry(false)];
        let mut seen = std::collections::BTreeSet::new();
        let mut hits = [0; 2];
        for line in cases.lines() {
            let mut fields = line.split_whitespace();
            let size: usize = fields.next().unwrap().parse().unwrap();
            let mut code: usize = fields.next().unwrap().parse().unwrap();
            assert!(matches!(size, 2 | 3) && seen.insert((size, code)));
            let mut menu = Menu::default();
            for slot in &mut menu.grid[..size * size] {
                *slot = match code % 3 {
                    0 => None,
                    1 => Some(Stack::new("a", 1)),
                    _ => Some(Stack::new("b", 1)),
                };
                code /= 3;
            }
            assert_eq!(code, 0);
            for (index, reg) in registries.iter().enumerate() {
                let expected = fields.next().unwrap().parse::<bool>().unwrap();
                let result = menu.result(reg, size);
                assert_eq!(result.is_some(), expected, "{index} {line}");
                if let Some(stack) = result {
                    let mut copy = menu.clone();
                    assert!(copy.take_result(
                        stack,
                        &mut SurvivalPlayer::new(1, [0.; 3]),
                        &Default::default()
                    ));
                    assert!(copy.grid.iter().all(Option::is_none));
                    assert_eq!(copy.cursor, Some(Stack::new("output", 4)));
                    hits[index] += 1;
                }
            }
        }
        assert_eq!(seen.len(), 81 + 19683);
        assert!(hits.iter().all(|count| *count > 0));
    }

    #[test]
    #[ignore = "generated by bun tools/menu-proof.ts with a verified API directory"]
    fn stock_live_clicks() {
        use super::super::{ContainerSetContentS2C, ItemProtocolTable, WireSlot};
        let root = std::path::PathBuf::from(std::env::var("MCHYPER_API").unwrap());
        let file = std::path::PathBuf::from(std::env::var("MCHYPER_CLICKS").unwrap());
        let limits =
            super::super::ItemLimits::load(&root.join("generated/reports/items.json")).unwrap();
        let registry = mchyper_mmt::content_registry::extract_pack_content_registry_with_base_jars(
            file.parent().unwrap(),
            &[root.join("META-INF/versions/1.21.1/server-1.21.1.jar")],
        )
        .unwrap();
        let table = ItemProtocolTable::vanilla();
        let wire = |s: &Slot| {
            s.as_ref().map_or(WireSlot::EMPTY, |s| {
                WireSlot::new(
                    i32::try_from(s.count).unwrap(),
                    table.lookup(&s.item_id).unwrap(),
                )
            })
        };
        let bytes = |hex: &str| {
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect::<Vec<_>>()
        };
        let mut menu = Menu::default();
        let mut player = SurvivalPlayer::new(1, [0.; 3]);
        let mut rows = 0;
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            let [item, count, step, request, reply] = fields[..] else {
                panic!("{line}")
            };
            if step == "0" {
                menu = Menu::default();
                player = SurvivalPlayer::new(1, [0.; 3]);
                player.inventory[0] = Some(Stack::new(
                    format!("minecraft:{item}"),
                    count.parse().unwrap(),
                ));
            }
            let click = ClickContainerC2S::decode(&bytes(request)).unwrap();
            let expected = ContainerSetContentS2C::decode(&bytes(reply)).unwrap();
            assert_eq!(expected.encode(), bytes(reply));
            if step == "0" {
                // The initial revision includes stock setup commands outside this replay.
                menu.revision = expected.state_id - 1;
            }
            assert!(menu.stale(&click));
            menu.click(&mut player, Some(&registry), &limits, &click);
            let sent = menu
                .content(&player, Some(&registry), &table, click.window_id)
                .unwrap();
            assert_eq!(sent.encode(), bytes(reply), "{line}");
            assert_eq!(wire(&menu.cursor), expected.carried, "{line}");
            assert_eq!(
                wire(&menu.result(&registry, 2)),
                expected.slots[0],
                "{line}"
            );
            for i in 0..4 {
                assert_eq!(wire(&menu.grid[i]), expected.slots[i + 1], "{line}");
            }
            for i in 0..36 {
                assert_eq!(
                    wire(&player.inventory[i]),
                    expected.slots[9 + (i + 27) % 36],
                    "{line}"
                );
            }
            rows += 1;
        }
        assert_eq!(rows, 12);
    }

    #[test]
    #[ignore = "requires stock vectors generated by bun tools/product.ts api"]
    fn stock_table_quick_moves() {
        let file = std::env::var("MCHYPER_QUICK").unwrap();
        let mut rows = 0;
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let v: Vec<i16> = line
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
            assert_eq!(v.len(), 92);
            let mut menu = Menu::default();
            let mut player = SurvivalPlayer::new(1, [0.; 3]);
            let stack = |n: i16| {
                (n != 0)
                    .then(|| Stack::new(if n > 0 { "a" } else { "b" }, u32::from(n.unsigned_abs())))
            };
            let (before, after) = v[2..].split_at(45);
            for (i, &n) in before.iter().enumerate() {
                if i < 9 {
                    menu.grid[i] = stack(n);
                } else {
                    player.inventory[i % 36] = stack(n);
                }
            }
            let click = ClickContainerC2S {
                window_id: 1,
                state_id: 0,
                slot: v[0],
                button: 0,
                mode: 1,
                changed_slots: vec![],
                carried_item_id: None,
                carried_count: 0,
            };
            let incoming = ClickContainerC2S::decode(&click.encode()).unwrap();
            let changes = menu.click(&mut player, None, &Default::default(), &incoming);
            assert_eq!(v[1] != 0, before != after);
            for (i, &n) in after.iter().enumerate() {
                let actual = if i < 9 {
                    &menu.grid[i]
                } else {
                    &player.inventory[i % 36]
                };
                assert_eq!(
                    actual,
                    &stack(n),
                    "case {rows}, source {}, slot {}",
                    v[0],
                    i + 1
                );
                if before[i] != n {
                    assert!(
                        changes
                            .iter()
                            .any(|(slot, s, _)| usize::try_from(*slot).ok() == Some(i + 1)
                                && s == actual)
                    );
                }
            }
            assert!(menu.cursor.is_none());
            rows += 1;
        }
        assert_eq!(rows, 1350);
    }

    #[test]
    #[ignore = "requires stock vectors generated by bun tools/product.ts api"]
    fn stock_remainders() {
        let path = std::path::PathBuf::from(std::env::var("MCHYPER_REMAINDERS").unwrap());
        let limits = super::super::ItemLimits::load(
            &path.with_file_name("generated").join("reports/items.json"),
        )
        .unwrap();
        let mut matched = 0;
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            let [item, residue, count] = fields[..] else {
                panic!("{line}")
            };
            if item == "minecraft:air" {
                continue;
            }
            let mut player = SurvivalPlayer::new(1, [0.; 3]);
            let mut menu = Menu::default();
            menu.grid[3] = Some(Stack::new(item, 1));
            assert!(menu.take_result(Stack::new("output", 1), &mut player, &limits));
            let expected = count.parse::<u32>().unwrap();
            assert_eq!(
                menu.grid[3].as_ref().map(|s| (s.item_id.as_str(), s.count)),
                (expected > 0).then_some((residue, expected)),
                "{line}"
            );
            let (saved, extra) = menu.returned(&player);
            assert!(extra.is_empty());
            assert_eq!(saved.count_of("output"), 1);
            assert_eq!(saved.count_of(residue), u64::from(expected));
            if expected > 0 && limits.get(item) > 1 {
                let mut menu = Menu::default();
                menu.grid[0] = Some(Stack::new(item, 2));
                assert!(menu.take_result(Stack::new("output", 1), &mut player, &limits));
                assert_eq!(player.count_of(residue), 1);
                assert_eq!(menu.grid[0], Some(Stack::new(item, 1)));
                player.inventory.fill(Some(Stack::new("full", 64)));
                menu.grid[0] = Some(Stack::new(item, 2));
                let before = menu.clone();
                assert!(!menu.take_result(Stack::new("different", 1), &mut player, &limits));
                assert_eq!(menu.grid, before.grid);
                assert_eq!(menu.cursor, before.cursor);
                assert!(menu.drops.is_empty());
                assert!(menu.take_result(Stack::new("output", 1), &mut player, &limits));
                assert_eq!(menu.drops.len(), 1);
                assert_eq!(menu.drops[0].item_id, residue);
                assert_eq!(menu.drops[0].count, 1);
                assert_eq!(menu.grid[0], Some(Stack::new(item, 1)));
                assert_eq!(menu.cursor, Some(Stack::new("output", 2)));
            }
            matched += 1;
        }
        assert_eq!(matched, 1332);
    }

    #[test]
    fn player_and_table_clicks_ignore_forged_predictions_and_return_transient_items() {
        for window_id in [0, 1] {
            let reg = registry(true);
            let mut player = SurvivalPlayer::new(1, [0.; 3]);
            player.inventory[0] = Some(Stack::new("a", 2));
            player.inventory[1] = Some(Stack::new("b", 1));
            let mut menu = Menu::default();
            let hotbar = if window_id == 0 { 36 } else { 37 };
            let lower = if window_id == 0 { 3 } else { 4 };
            for (step, (slot, button)) in [
                (hotbar, 0),
                (1, 1),
                (lower, 0),
                (hotbar + 1, 0),
                (2, 0),
                (0, 0),
                (hotbar, 0),
            ]
            .into_iter()
            .enumerate()
            {
                let click = ClickContainerC2S {
                    window_id,
                    state_id: 0,
                    slot,
                    button,
                    mode: 0,
                    changed_slots: vec![(9, 64, Some(20))],
                    carried_item_id: Some(20),
                    carried_count: 64,
                };
                let bytes = click.encode();

                let click = ClickContainerC2S::decode(&bytes).unwrap();
                let changes = menu.click(&mut player, Some(&reg), &Default::default(), &click);
                let (saved, extra) = menu.returned(&player);
                assert!(extra.is_empty());
                if step < 5 {
                    assert_eq!(saved.count_of("a"), 2);
                    assert_eq!(saved.count_of("b"), 1);
                } else {
                    assert_eq!(saved.count_of("output"), 4);
                    assert_eq!(saved.total_item_count(), 4);
                }
                if step == 4 {
                    assert!(changes.iter().any(
                        |(slot, item, _)| *slot == 0 && *item == Some(Stack::new("output", 4))
                    ));
                }
            }
            assert_eq!(player.inventory[0], Some(Stack::new("output", 4)));
            assert_eq!(player.total_item_count(), 4);
            assert!(menu.cursor.is_none());
        }
    }
}
