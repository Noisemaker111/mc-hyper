fn main() -> Result<(), Box<dyn std::error::Error>> {
    let key = "minecraft:crafting_table";
    let layer = mchyper_mmt::load_server_layer(None)?;
    let protocol = mchyper_proto::era_anchors::PROTOCOL_1_21_1;
    let wire = mchyper_proto::recipe_1_21_1::vanilla_item_id(key).ok_or("unknown item")?;
    let version = "1.21.1";
    assert!(layer.changes.versions.is_indexed(version));
    let input = std::fs::read(
        std::env::args_os()
            .nth(1)
            .ok_or("missing registry fixture")?,
    )?;
    let fixture: serde_json::Value = serde_json::from_slice(&input)?;
    if fixture["version"] != version
        || fixture["loader"] != "vanilla"
        || fixture["protocol"] != protocol
        || fixture["minecraft:item"][key] != wire
    {
        return Err("registry mismatch".into());
    }
    println!(
        "{}",
        serde_json::json!({
            "mmt": layer.fingerprint.sha256_hex,
            "fixture": mmt_layer::sha256::sha256_hex(&input),
            "protocol": protocol, "item": key, "wire": wire
        })
    );
    Ok(())
}
