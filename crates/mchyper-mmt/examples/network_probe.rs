use mchyper_proto::neoforge_1_21_1::{FrozenRegistryPayload, ModdedNetworkQueryPayload, KnownRegistryDataMapsPayload, KnownRegistryDataMapsReplyPayload};
use serde_json::Value;
fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}
fn main() {
    let input = std::fs::read(std::env::args_os().nth(1).unwrap()).unwrap();
    let capture: Value = serde_json::from_slice(&input).unwrap();
    let network = mchyper_mmt::network::Network::load().unwrap();
    let query = bytes(capture["query"].as_str().unwrap());
    let parsed = ModdedNetworkQueryPayload::decode(&query).unwrap();
    assert_eq!(parsed.encode(), query);
    use mchyper_proto::neoforge_1_21_1::{setup_failure_packet,SetupFailure,PacketFlow};
    let mut rejected=std::collections::BTreeMap::new();
    let mut matched = 0;
    let mut failures = Vec::new();
    for (phase, entries) in parsed.by_protocol {
        for c in entries {
            if c.id=="probe:required" && !c.optional {
                rejected.insert(c.id.clone(),SetupFailure::Missing);
            }
            if !c.id.starts_with("neoforge:") {
                continue;
            }
            match network.validate(
                phase.ordinal(),
                &c.id,
                &c.version,
                c.flow.map(|f| f.ordinal()),
            ) {
                Ok(()) => matched += 1,
                Err(reason) => {
                    let rule=network.channels[&phase.ordinal()].iter().find(|r|r.id==c.id).unwrap();
                    let error=if reason=="version.mismatch" {SetupFailure::Version(c.version.clone(),rule.version.clone())}
                        else {SetupFailure::Flow(rule.flow.map(|f|if f==1 {PacketFlow::Clientbound}else{PacketFlow::Serverbound}),c.flow)};
                    rejected.insert(c.id.clone(),error);
                    failures.push(format!("{reason} {}", c.id));
                },
            }
        }
    }
    if !rejected.is_empty() {
        let packet=setup_failure_packet(&rejected).unwrap();
        let reference=capture["packets"].as_array().unwrap().iter().find(|p|p["channel"]==packet.channel).unwrap();
        assert_eq!(packet.data,bytes(reference["hex"].as_str().unwrap()));
    }
    let outcome = capture["outcome"].as_str().unwrap();
    if outcome.contains("mismatch") {
        assert_eq!(failures.len(), 1);
        assert!(outcome.contains(&failures[0]));
    } else {
        assert!(failures.is_empty());
    }
    let mut ids = 0;
    if outcome == "spawn" {
        let packet = capture["packets"].as_array().unwrap().iter().find(|p|p["channel"] == "neoforge:known_registry_data_maps").unwrap();
        let raw = bytes(packet["hex"].as_str().unwrap());
        let offered = KnownRegistryDataMapsPayload::decode(&raw).unwrap();
        assert_eq!(offered.encode(),raw);
        assert_eq!(KnownRegistryDataMapsReplyPayload::mirror(&offered).encode(),bytes(capture["dataMapReply"].as_str().unwrap()));
    }
    for p in capture["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["channel"] == "neoforge:frozen_registry")
    {
        let raw = bytes(p["hex"].as_str().unwrap());
        let frozen = FrozenRegistryPayload::decode(&raw).unwrap();
        assert_eq!(frozen.encode(), raw);
        if let Some(stock) = capture.get("oracle") {
            let registry = &stock[&frozen.registry_name];
            let expected = registry["ids"].as_array().unwrap();
            assert_eq!(expected.len(),frozen.ids.len());
            for (row,(id,name)) in expected.iter().zip(&frozen.ids) {
                assert_eq!(row["id"],*id);
                assert_eq!(row["name"],*name);
            }
            assert_eq!(registry["aliases"].as_object().unwrap().len(),frozen.aliases.len());
            for (alias,target) in &frozen.aliases {assert_eq!(registry["aliases"][alias],*target);}
        }
        ids += frozen.ids.len();
    }
    if outcome == "spawn" {
        assert!(ids > 0);
    }
    println!(
        "{}",
        serde_json::json!({"digest":network.digest,"ids":ids,"matched":matched,"failures":failures})
    );
}
