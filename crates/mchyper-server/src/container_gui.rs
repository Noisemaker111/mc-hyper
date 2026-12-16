//! Conservation-checked interactive 27-slot container GUI (`0x33`
//! `OpenScreenS2C`, `0x15` `ContainerSetSlotS2C`, `0x0E`
//! `ClickContainerC2S`, `0x0F` `CloseContainerC2S`).
//!
//! Every click enforces exact item conservation (`total_items` before
//! == `total_items` after, `dupes == 0`, `losses == 0`) and rejects
//! out-of-range slots, mismatched windows, or unsupported click modes
//! fail-closed without mutating container state.

use std::fmt;

use mchyper_proto::modded_sync::{ClickContainerC2S, ContainerSetSlotS2C, OpenScreenS2C};
use mchyper_proto::vanilla_1_21_1::SystemChatMessageS2C;

/// Slot count for a standard 9x3 chest/drawer container.
pub const CHEST_SLOT_COUNT: usize = 27;
/// Protocol 1.21.1 window type id for `minecraft:generic_9x3`.
pub const CHEST_WINDOW_TYPE: i32 = 2;
/// Standard stack cap enforced during merges and shift-transfers.
pub const MAX_STACK_SIZE: i32 = 64;

/// Failure returned fail-closed by [`ContainerWindow`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerError {
    /// Packet `window_id` did not match the open window.
    WindowMismatch {
        /// Open window id.
        expected: u8,
        /// Incoming packet window id.
        got: u8,
    },
    /// Slot index was negative or outside `0..27`.
    InvalidSlot(i16),
    /// Item id was negative when seeding a slot.
    InvalidItem {
        /// Supplied item id.
        item_id: i32,
        /// Supplied count.
        count: i32,
    },
    /// Click mode or button is outside supported pickup/place/shift ops.
    UnsupportedClick {
        /// Click mode (`0` or `1` supported).
        mode: i32,
        /// Mouse button (`0` or `1` supported).
        button: i8,
    },
    /// Internal guard: post-click item total differed from pre-click total.
    ConservationViolation {
        /// Total items before the click.
        before: i64,
        /// Total items computed after the click.
        after: i64,
    },
}

impl fmt::Display for ContainerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WindowMismatch { expected, got } => {
                write!(f, "window_id mismatch: expected {expected}, got {got}")
            }
            Self::InvalidSlot(slot) => write!(f, "container slot out of range: {slot}"),
            Self::InvalidItem { item_id, count } => {
                write!(f, "invalid item ({item_id}, count={count})")
            }
            Self::UnsupportedClick { mode, button } => {
                write!(f, "unsupported container click mode={mode} button={button}")
            }
            Self::ConservationViolation { before, after } => {
                write!(f, "item conservation violated: before={before} after={after}")
            }
        }
    }
}

impl std::error::Error for ContainerError {}

/// Interactive 27-slot chest/drawer container with strict conservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerWindow {
    /// Positive wire window id (`0..=127` for signed `ContainerSetSlotS2C`).
    pub window_id: u8,
    /// Monotonic container state id echoed on slot updates.
    pub state_id: i32,
    /// Plain-text window title encoded as anonymous network NBT.
    pub title: String,
    /// 27 container slots: `Some((item_id, count))` or `None`.
    pub slots: Vec<Option<(i32, i32)>>,
    /// Cursor-held stack: `Some((item_id, count))` or `None`.
    pub carried: Option<(i32, i32)>,
}

impl ContainerWindow {
    /// Creates an empty 27-slot chest window with `state_id = 1`.
    /// `window_id` is masked to `0..=127` so `ContainerSetSlotS2C`'s
    /// signed byte window id is always non-negative.
    pub fn new(window_id: u8, title: impl Into<String>) -> Self {
        Self {
            window_id: window_id & 0x7F,
            state_id: 1,
            title: title.into(),
            slots: vec![None; CHEST_SLOT_COUNT],
            carried: None,
        }
    }

    /// Seeds `slot` with `(item_id, count)` with `count` clamped to `1..=64`.
    pub fn seed_slot(&mut self, slot: usize, item_id: i32, count: i32) -> Result<(), ContainerError> {
        if slot >= self.slots.len() {
            return Err(ContainerError::InvalidSlot(
                i16::try_from(slot).unwrap_or(i16::MAX),
            ));
        }
        if item_id < 0 {
            return Err(ContainerError::InvalidItem { item_id, count });
        }
        let clamped = count.clamp(1, MAX_STACK_SIZE);
        self.slots[slot] = Some((item_id, clamped));
        Ok(())
    }

    /// Total items across all container slots plus the carried cursor stack.
    pub fn total_items(&self) -> i64 {
        let slots_sum: i64 = self
            .slots
            .iter()
            .flatten()
            .map(|&(_, count)| i64::from(count))
            .sum();
        let carried_sum: i64 = self.carried.map_or(0, |(_, count)| i64::from(count));
        slots_sum + carried_sum
    }

    /// Applies one `ClickContainerC2S` (`mode == 0` left/right pickup,
    /// place, merge, swap; `mode == 1` shift-click transfer) while
    /// enforcing exact item conservation and fail-closed validation.
    pub fn handle_click(
        &mut self,
        click: &ClickContainerC2S,
    ) -> Result<Vec<ContainerSetSlotS2C>, ContainerError> {
        if click.window_id != self.window_id {
            return Err(ContainerError::WindowMismatch {
                expected: self.window_id,
                got: click.window_id,
            });
        }
        let Ok(slot_idx) = usize::try_from(click.slot) else {
            return Err(ContainerError::InvalidSlot(click.slot));
        };
        if slot_idx >= self.slots.len() {
            return Err(ContainerError::InvalidSlot(click.slot));
        }

        let before_total = self.total_items();
        let mut next_slots = self.slots.clone();
        let mut next_carried = self.carried;

        match (click.mode, click.button) {
            (0, 0) => apply_left_click(&mut next_slots[slot_idx], &mut next_carried),
            (0, 1) => apply_right_click(&mut next_slots[slot_idx], &mut next_carried),
            (1, 0 | 1) => apply_shift_click(&mut next_slots, slot_idx),
            _ => {
                return Err(ContainerError::UnsupportedClick {
                    mode: click.mode,
                    button: click.button,
                });
            }
        }

        let after_total = sum_items(&next_slots, next_carried);
        if after_total != before_total {
            return Err(ContainerError::ConservationViolation {
                before: before_total,
                after: after_total,
            });
        }

        let next_state_id = if self.state_id == i32::MAX {
            1
        } else {
            self.state_id + 1
        };
        let win_i8 = i8::try_from(self.window_id).unwrap_or(0);
        let mut updates = Vec::new();
        for (idx, (old, new)) in self.slots.iter().zip(next_slots.iter()).enumerate() {
            if old != new {
                let (item_count, item_id) = match *new {
                    Some((id, count)) => (count, Some(id)),
                    None => (0, None),
                };
                updates.push(ContainerSetSlotS2C {
                    window_id: win_i8,
                    state_id: next_state_id,
                    slot: i16::try_from(idx).unwrap_or(0),
                    item_count,
                    item_id,
                });
            }
        }
        self.slots = next_slots;
        self.carried = next_carried;
        self.state_id = next_state_id;
        Ok(updates)
    }

    /// Produces the initial `OpenScreenS2C` (`0x33`) with a valid
    /// anonymous-NBT title plus one `ContainerSetSlotS2C` (`0x15`) for
    /// every populated slot.
    pub fn to_open_packets(&self) -> (OpenScreenS2C, Vec<ContainerSetSlotS2C>) {
        let title_nbt = SystemChatMessageS2C::from_plain_text(&self.title, false).content_nbt;
        let open = OpenScreenS2C {
            window_id: i32::from(self.window_id),
            window_type: CHEST_WINDOW_TYPE,
            title_nbt,
        };
        let win_i8 = i8::try_from(self.window_id).unwrap_or(0);
        let slots = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(idx, stack)| {
                let (item_id, item_count) = (*stack)?;
                Some(ContainerSetSlotS2C {
                    window_id: win_i8,
                    state_id: self.state_id,
                    slot: i16::try_from(idx).unwrap_or(0),
                    item_count,
                    item_id: Some(item_id),
                })
            })
            .collect();
        (open, slots)
    }
}

fn sum_items(slots: &[Option<(i32, i32)>], carried: Option<(i32, i32)>) -> i64 {
    let slots_sum: i64 = slots
        .iter()
        .flatten()
        .map(|&(_, count)| i64::from(count))
        .sum();
    let carried_sum: i64 = carried.map_or(0, |(_, count)| i64::from(count));
    slots_sum + carried_sum
}

fn apply_left_click(slot: &mut Option<(i32, i32)>, carried: &mut Option<(i32, i32)>) {
    match (*carried, *slot) {
        (None, Some(stack)) => {
            *carried = Some(stack);
            *slot = None;
        }
        (Some(carried_stack), None) => {
            *slot = Some(carried_stack);
            *carried = None;
        }
        (Some((cid, ccount)), Some((sid, scount))) if cid == sid => {
            let space = (MAX_STACK_SIZE - scount).max(0);
            let transfer = ccount.min(space);
            *slot = Some((sid, scount + transfer));
            let rem = ccount - transfer;
            *carried = if rem > 0 { Some((cid, rem)) } else { None };
        }
        (Some(carried_stack), Some(slot_stack)) => {
            *slot = Some(carried_stack);
            *carried = Some(slot_stack);
        }
        (None, None) => {}
    }
}

fn apply_right_click(slot: &mut Option<(i32, i32)>, carried: &mut Option<(i32, i32)>) {
    match (*carried, *slot) {
        (None, Some((id, count))) => {
            let take = (count + 1) / 2;
            let keep = count - take;
            *carried = if take > 0 { Some((id, take)) } else { None };
            *slot = if keep > 0 { Some((id, keep)) } else { None };
        }
        (Some((cid, ccount)), None) => {
            if ccount > 0 {
                *slot = Some((cid, 1));
                *carried = if ccount > 1 {
                    Some((cid, ccount - 1))
                } else {
                    None
                };
            }
        }
        (Some((cid, ccount)), Some((sid, scount))) if cid == sid => {
            if scount < MAX_STACK_SIZE && ccount > 0 {
                *slot = Some((sid, scount + 1));
                *carried = if ccount > 1 {
                    Some((cid, ccount - 1))
                } else {
                    None
                };
            }
        }
        (Some(carried_stack), Some(slot_stack)) => {
            *slot = Some(carried_stack);
            *carried = Some(slot_stack);
        }
        (None, None) => {}
    }
}

fn apply_shift_click(slots: &mut [Option<(i32, i32)>], src: usize) {
    let Some((id, mut rem)) = slots[src] else {
        return;
    };
    slots[src] = None;
    for (idx, entry) in slots.iter_mut().enumerate() {
        if idx == src || rem == 0 {
            continue;
        }
        if let Some((sid, scount)) = *entry
            && sid == id
            && scount < MAX_STACK_SIZE
        {
            let transfer = rem.min(MAX_STACK_SIZE - scount);
            *entry = Some((sid, scount + transfer));
            rem -= transfer;
        }
    }
    for (idx, entry) in slots.iter_mut().enumerate() {
        if idx == src || rem == 0 {
            continue;
        }
        if entry.is_none() {
            let transfer = rem.min(MAX_STACK_SIZE);
            *entry = Some((id, transfer));
            rem -= transfer;
        }
    }
    if rem > 0 {
        slots[src] = Some((id, rem));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mchyper_proto::packets::Packet;

    fn click(window_id: u8, state_id: i32, slot: i16, button: i8, mode: i32) -> ClickContainerC2S {
        ClickContainerC2S {
            window_id,
            state_id,
            slot,
            button,
            mode,
            changed_slots: Vec::new(),
            carried_count: 0,
            carried_item_id: None,
        }
    }

    #[test]
    fn pickup_place_merge_swap_right_click_and_shift_conserve_items() {
        let mut win = ContainerWindow::new(1, "Test Chest");
        win.seed_slot(0, 100, 16).expect("seed slot 0");
        win.seed_slot(1, 100, 56).expect("seed slot 1");
        win.seed_slot(2, 200, 7).expect("seed slot 2");
        assert_eq!(win.total_items(), 79);

        let (open, slots) = win.to_open_packets();
        assert_eq!(open.window_id, 1);
        assert_eq!(open.window_type, CHEST_WINDOW_TYPE);
        assert!(OpenScreenS2C::decode(&open.encode()).is_ok());
        assert_eq!(slots.len(), 3);
        for pkt in &slots {
            assert!(ContainerSetSlotS2C::decode(&pkt.encode()).is_ok());
        }

        // Left-click pickup slot 0 -> carried=(100, 16), slot 0 empty.
        let upd = win.handle_click(&click(1, win.state_id, 0, 0, 0)).expect("pickup");
        assert_eq!(upd.len(), 1);
        assert_eq!((upd[0].slot, upd[0].item_count, upd[0].item_id), (0, 0, None));
        assert_eq!(win.carried, Some((100, 16)));
        assert_eq!(win.total_items(), 79);

        // Left-click merge onto slot 1 (56 + 16 -> 64 in slot 1, 8 left carried).
        let upd = win.handle_click(&click(1, win.state_id, 1, 0, 0)).expect("merge");
        assert_eq!(upd.len(), 1);
        assert_eq!((upd[0].slot, upd[0].item_count, upd[0].item_id), (1, 64, Some(100)));
        assert_eq!(win.carried, Some((100, 8)));
        assert_eq!(win.total_items(), 79);

        // Right-click places 1 into empty slot 5 -> 7 left carried.
        let upd = win.handle_click(&click(1, win.state_id, 5, 1, 0)).expect("place 1");
        assert_eq!(upd.len(), 1);
        assert_eq!((upd[0].slot, upd[0].item_count, upd[0].item_id), (5, 1, Some(100)));
        assert_eq!(win.carried, Some((100, 7)));
        assert_eq!(win.total_items(), 79);

        // Left-click swaps carried (100, 7) with slot 2 (200, 7).
        let upd = win.handle_click(&click(1, win.state_id, 2, 0, 0)).expect("swap");
        assert_eq!((upd[0].slot, upd[0].item_count, upd[0].item_id), (2, 7, Some(100)));
        assert_eq!(win.carried, Some((200, 7)));
        assert_eq!(win.total_items(), 79);

        // Place carried into empty slot 6.
        win.handle_click(&click(1, win.state_id, 6, 0, 0)).expect("place");
        assert_eq!(win.carried, None);
        assert_eq!(win.total_items(), 79);

        // Right-click half pickup on slot 6 (7 -> take 4, leave 3).
        win.handle_click(&click(1, win.state_id, 6, 1, 0)).expect("half pickup");
        assert_eq!(win.carried, Some((200, 4)));
        assert_eq!(win.slots[6], Some((200, 3)));
        assert_eq!(win.total_items(), 79);

        // Put back into slot 6.
        win.handle_click(&click(1, win.state_id, 6, 0, 0)).expect("put back");
        assert_eq!(win.carried, None);
        assert_eq!(win.slots[6], Some((200, 7)));
        assert_eq!(win.total_items(), 79);

        // Shift-click slot 2 (100, 7) -> merges into slot 5 (100, 1) -> slot 5 becomes 8!
        let upd = win.handle_click(&click(1, win.state_id, 2, 0, 1)).expect("shift merge");
        assert_eq!(win.slots[2], None);
        assert_eq!(win.slots[5], Some((100, 8)));
        assert_eq!(upd.len(), 2);
        assert_eq!(win.total_items(), 79);
    }

    #[test]
    fn rejects_bad_slot_and_window_fail_closed_without_mutation() {
        let mut win = ContainerWindow::new(3, "Locked");
        win.seed_slot(0, 42, 999).expect("clamped");
        assert_eq!(win.slots[0], Some((42, 64)));
        let snapshot = win.clone();

        assert!(matches!(
            win.handle_click(&click(3, 1, -1, 0, 0)),
            Err(ContainerError::InvalidSlot(-1))
        ));
        assert!(matches!(
            win.handle_click(&click(3, 1, 27, 0, 0)),
            Err(ContainerError::InvalidSlot(27))
        ));
        assert!(matches!(
            win.handle_click(&click(9, 1, 0, 0, 0)),
            Err(ContainerError::WindowMismatch { expected: 3, got: 9 })
        ));
        assert!(matches!(
            win.handle_click(&click(3, 1, 0, 0, 4)),
            Err(ContainerError::UnsupportedClick { mode: 4, button: 0 })
        ));
        assert_eq!(win, snapshot, "errors must leave state untouched");
    }
}
