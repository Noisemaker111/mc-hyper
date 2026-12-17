//! Exact-byte proofs for the generic JSON -> Minecraft 1.21.1
//! anonymous Network NBT encoder.

use mchyper_proto::json_nbt::{encode_json_bytes_to_network_nbt, encode_json_to_network_nbt};
use mchyper_proto::vanilla_1_21_1::validate_anonymous_nbt;

fn named(tag: u8, name: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&(name.len() as u16).to_be_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(payload);
    out
}

fn string_payload(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(text.len() as u16).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

#[test]
fn empty_object_is_bare_compound() {
    let nbt = encode_json_bytes_to_network_nbt(b"{}").expect("empty object");
    assert_eq!(nbt, vec![0x0A, 0x00]);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn compound_keys_sorted_and_null_fields_skipped() {
    let nbt =
        encode_json_to_network_nbt(r#"{"b":1,"a":"x","gone":null,"c":true}"#).expect("compound");
    let mut expected = vec![0x0A];
    expected.extend(named(0x08, "a", &string_payload("x")));
    expected.extend(named(0x03, "b", &1i32.to_be_bytes()));
    expected.extend(named(0x01, "c", &[1]));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
    // The null key must not appear anywhere in the wire bytes.
    assert!(!nbt.windows(4).any(|w| w == b"gone"));
}

#[test]
fn nested_compound_and_bool_false() {
    let nbt = encode_json_bytes_to_network_nbt(br#"{"outer":{"off":false}}"#).expect("nested");
    let mut inner = named(0x01, "off", &[0]);
    inner.push(0x00);
    let mut expected = vec![0x0A];
    expected.extend(named(0x0A, "outer", &inner));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn numbers_pick_int_long_and_double() {
    let nbt = encode_json_bytes_to_network_nbt(
        br#"{"i":-7,"big":3000000000,"huge":1.5,"exp":2e3,"max":2147483647}"#,
    )
    .expect("numbers");
    let mut expected = vec![0x0A];
    expected.extend(named(0x04, "big", &3_000_000_000i64.to_be_bytes()));
    expected.extend(named(0x06, "exp", &2000.0f64.to_be_bytes()));
    expected.extend(named(0x06, "huge", &1.5f64.to_be_bytes()));
    expected.extend(named(0x03, "i", &(-7i32).to_be_bytes()));
    expected.extend(named(0x03, "max", &i32::MAX.to_be_bytes()));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn empty_and_homogeneous_lists() {
    let nbt = encode_json_bytes_to_network_nbt(
        br#"{"empty":[],"ints":[1,2],"words":["a","bb"],"bools":[true,false]}"#,
    )
    .expect("lists");
    let list = |tag: u8, payloads: &[u8], len: i32| {
        let mut out = vec![tag];
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(payloads);
        out
    };
    let mut ints = Vec::new();
    ints.extend_from_slice(&1i32.to_be_bytes());
    ints.extend_from_slice(&2i32.to_be_bytes());
    let mut words = Vec::new();
    words.extend_from_slice(&string_payload("a"));
    words.extend_from_slice(&string_payload("bb"));
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "bools", &list(0x01, &[1, 0], 2)));
    expected.extend(named(0x09, "empty", &{
        let mut p = vec![0x00];
        p.extend_from_slice(&0i32.to_be_bytes());
        p
    }));
    expected.extend(named(0x09, "ints", &list(0x03, &ints, 2)));
    expected.extend(named(0x09, "words", &list(0x08, &words, 2)));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn compound_list_is_homogeneous() {
    let nbt = encode_json_bytes_to_network_nbt(br#"{"items":[{"x":1},{"x":2}]}"#).expect("list");
    let one = |v: i32| {
        let mut p = named(0x03, "x", &v.to_be_bytes());
        p.push(0x00);
        p
    };
    let mut payload = vec![0x0A];
    payload.extend_from_slice(&2i32.to_be_bytes());
    payload.extend_from_slice(&one(1));
    payload.extend_from_slice(&one(2));
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "items", &payload));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn mixed_numeric_lists_widen() {
    // int + long -> TAG_Long list.
    let nbt = encode_json_bytes_to_network_nbt(br#"{"v":[1,3000000000]}"#).expect("widen long");
    let mut payload = vec![0x04];
    payload.extend_from_slice(&2i32.to_be_bytes());
    payload.extend_from_slice(&1i64.to_be_bytes());
    payload.extend_from_slice(&3_000_000_000i64.to_be_bytes());
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "v", &payload));
    expected.push(0x00);
    assert_eq!(nbt, expected);

    // long + double -> TAG_Double list.
    let nbt = encode_json_bytes_to_network_nbt(br#"{"v":[3000000000,0.5]}"#).expect("widen double");
    let mut payload = vec![0x06];
    payload.extend_from_slice(&2i32.to_be_bytes());
    payload.extend_from_slice(&3_000_000_000f64.to_be_bytes());
    payload.extend_from_slice(&0.5f64.to_be_bytes());
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "v", &payload));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn heterogeneous_list_wraps_elements_in_empty_key_compounds() {
    let nbt =
        encode_json_bytes_to_network_nbt(br#"{"v":[1,"two",{"three":3}]}"#).expect("heterogeneous");
    let wrap = |tag: u8, payload: &[u8]| {
        let mut out = vec![tag, 0, 0];
        out.extend_from_slice(payload);
        out.push(0x00);
        out
    };
    let mut compound_inner = named(0x03, "three", &3i32.to_be_bytes());
    compound_inner.push(0x00);
    let mut payload = vec![0x0A];
    payload.extend_from_slice(&3i32.to_be_bytes());
    payload.extend_from_slice(&wrap(0x03, &1i32.to_be_bytes()));
    payload.extend_from_slice(&wrap(0x08, &string_payload("two")));
    payload.extend_from_slice(&wrap(0x0A, &compound_inner));
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "v", &payload));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn nested_lists_round_trip() {
    let nbt = encode_json_bytes_to_network_nbt(br#"{"v":[[1,2],[3]]}"#).expect("nested lists");
    let inner = |vals: &[i32]| {
        let mut out = vec![0x03];
        out.extend_from_slice(&(vals.len() as i32).to_be_bytes());
        for v in vals {
            out.extend_from_slice(&v.to_be_bytes());
        }
        out
    };
    let mut payload = vec![0x09];
    payload.extend_from_slice(&2i32.to_be_bytes());
    payload.extend_from_slice(&inner(&[1, 2]));
    payload.extend_from_slice(&inner(&[3]));
    let mut expected = vec![0x0A];
    expected.extend(named(0x09, "v", &payload));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn unicode_escapes_and_surrogate_pairs_decode() {
    let nbt = encode_json_bytes_to_network_nbt("{\"s\":\"é😀\\n\"}".as_bytes()).expect("unicode");
    let text = "é😀\n";
    let mut expected = vec![0x0A];
    expected.extend(named(0x08, "s", &string_payload(text)));
    expected.push(0x00);
    assert_eq!(nbt, expected);
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}

#[test]
fn non_object_roots_are_rejected() {
    for bad in [
        b"[1,2]".as_slice(),
        b"\"x\"".as_slice(),
        b"42".as_slice(),
        b"null".as_slice(),
        b"true".as_slice(),
    ] {
        assert!(
            encode_json_bytes_to_network_nbt(bad).is_err(),
            "root {} must be rejected",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn malformed_json_is_rejected_fail_closed() {
    for bad in [
        b"" as &[u8],
        b"{",
        b"{\"a\":}",
        b"{\"a\":1,}",
        b"{\"a\":01}",
        b"{\"a\":1} trailing",
        b"{\"a\":\"unterminated}",
        b"{\"a\":\"bad\\q\"}",
        b"{\"a\":tru}",
        b"{\"a\" 1}",
        b"[1,2",
        b"{\"a\":1e}",
        b"{\"a\":.5}",
        b"{\"a\":\"\x01control\"}",
    ] {
        assert!(
            encode_json_bytes_to_network_nbt(bad).is_err(),
            "malformed {} must be rejected",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn realistic_damage_type_payload_shape() {
    // A structural datapack damage_type shape: strings, numbers, nested object.
    let json = br#"{"message_id":"plasma","scaling":"when_caused_by_living_non_player","exhaustion":0.25,"death":{"message_id":"plasma_kill"}}"#;
    let nbt = encode_json_bytes_to_network_nbt(json).expect("damage payload");
    assert_eq!(nbt.first(), Some(&0x0A));
    assert_eq!(nbt.last(), Some(&0x00));
    validate_anonymous_nbt(&nbt).expect("valid anonymous nbt");
}
