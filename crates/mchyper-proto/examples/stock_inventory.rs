//! Decode stock vectors, mutate server-side state, and compare to a second stock encoding.
use mchyper_proto::interaction_1_21_1::{ContainerSetContentS2C, WireSlot};
use mchyper_proto::modded_sync::{ClickContainerC2S, ContainerSetSlotS2C};
use mchyper_proto::packets::Packet;
use std::collections::BTreeMap;

fn bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    hex.as_bytes()
        .chunks_exact(2)
        .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
        .collect()
}

fn main() {
    let path = std::env::args_os().nth(1).expect("stock vectors");
    let input = std::fs::read_to_string(path).unwrap();
    let mut errors = BTreeMap::new();
    let mut cases = 0;
    for row in input.lines() {
        let fields = row.split_ascii_whitespace().collect::<Vec<_>>();
        let [kind, variant, index, item, source, expected] = fields.as_slice() else {
            panic!("bad vector")
        };
        let variant: i32 = variant.parse().unwrap();
        let index: i16 = index.parse().unwrap();
        let item: i32 = item.parse().unwrap();
        let source = bytes(source);
        let expected = bytes(expected);
        let matches = match *kind {
            "slot" => ContainerSetSlotS2C::decode(&source).is_ok_and(|mut slot| {
                if slot.item_id != Some(item)
                    || slot.item_count != 1
                    || slot.slot != index
                    || i32::from(slot.window_id) != variant
                    || slot.state_id != 127
                {
                    return false;
                }
                slot.item_count = 0;
                slot.item_id = None;
                slot.state_id += 1;
                slot.encode() == expected
            }),
            "content" => ContainerSetContentS2C::decode(&source).is_ok_and(|mut packet| {
                if packet.state_id != 127
                    || i32::from(packet.window_id) != variant
                    || packet.slots.len() != 46
                    || index != 36
                    || packet.slots[36] != WireSlot::new(1, item)
                    || packet.carried != WireSlot::EMPTY
                {
                    return false;
                }
                std::mem::swap(&mut packet.carried, &mut packet.slots[36]);
                packet.state_id += 1;
                packet.encode() == expected
            }),
            "click" => ClickContainerC2S::decode(&source).is_ok_and(|mut click| {
                if click.mode != variant
                    || click.slot != index
                    || click.carried_item_id != Some(item)
                    || click.carried_count != 1
                    || click.state_id != 127
                    || click.changed_slots != [(index, 0, None)]
                {
                    return false;
                }
                click.state_id += 1;
                click.encode() == expected
            }),
            _ => panic!("unknown vector"),
        };
        cases += 1;
        if !matches {
            let failures = errors.entry((*kind, variant)).or_insert(0);
            if *failures == 0 {
                eprintln!("first mismatch: {row}");
            }
            *failures += 1;
        }
    }
    println!("{cases} stock cases, mismatches by operation and variant: {errors:?}");
    assert!(cases > 0 && errors.is_empty());
}
