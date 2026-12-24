//! Synthetic and real-pack proofs for the pure-Rust Access Transformer
//! (Forge/NeoForge) and Access Widener (Fabric) parser and monotonic
//! pack merger.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::DeflateEncoder;
use mchyper_mmt::access_widener::{
    AccessFlags, AccessFormat, AccessTargetKind, merge_access_rules, parse_access_transformer_cfg,
    parse_access_widener, scan_pack_access_rules,
};

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

fn crc32(data: &[u8]) -> u32 {
    let table = crc_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

fn build_zip_jar(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data, deflate) in entries {
        let crc = crc32(data);
        let (method, payload): (u16, Vec<u8>) = if *deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(data).expect("deflate entry");
            (8, enc.finish().expect("finish deflate"))
        } else {
            (0, data.to_vec())
        };

        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&payload);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("mchyper-aw-{tag}-{}-{nanos}", std::process::id()))
}

#[test]
fn synthetic_forge_at_and_fabric_aw_monotonic_merge() {
    let root = unique_temp_dir("synthetic");
    let mods_dir = root.join("mods");
    fs::create_dir_all(&mods_dir).expect("create temp mods dir");

    // Mod A (Forge/NeoForge AT): makes Entity.f_19796_ public, plus class, method, wildcards, and comments.
    let at_mod_a = "\u{feff}# Full-line comment\n\
        \n\
        public net.minecraft.server.level.ServerLevel # inline comment\n\
        public net.minecraft.world.entity.Entity f_19796_\n\
        public net.minecraft.world.level.Level getBlockState(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;\n\
        protected-f net.minecraft.world.level.Level *\n\
        public net.minecraft.world.level.Level *()\n";

    // Mod B (Forge/NeoForge *_at.cfg, deflated): removes final from Entity.f_19796_, plus public+f non-narrowing check.
    let at_mod_b = "\
        private-f net.minecraft.world.entity.Entity f_19796_\n\
        public+f net.minecraft.world.entity.Entity f_19796_\n\
        default-f net.minecraft.world.item.ItemStack count\n";

    // Mod C (Fabric AW v2, deflated): widens a class, a mutable field, and an extendable method (plus transitive-*).
    let aw_mod_c = "\
        accessWidener v2 named\n\
        # Fabric AW comment\n\
        accessible class net.minecraft.server.level.ServerLevel\n\
        transitive-accessible field net/minecraft/world/entity/Entity health F\n\
        mutable field net/minecraft/world/entity/Entity health F\n\
        transitive-extendable method net/minecraft/world/level/Level tick ()V\n";

    // Mod D (Fabric AW v1): adds accessible to the same method to verify v1+v2 monotonic merge.
    let aw_mod_d = "\
        accessWidener v1 intermediary\n\
        accessible method net/minecraft/world/level/Level tick ()V\n";

    fs::write(
        mods_dir.join("mod-a.jar"),
        build_zip_jar(&[("META-INF/accesstransformer.cfg", at_mod_a.as_bytes(), false)]),
    )
    .expect("write mod-a.jar");
    fs::write(
        mods_dir.join("mod-b.jar"),
        build_zip_jar(&[("META-INF/modb_at.cfg", at_mod_b.as_bytes(), true)]),
    )
    .expect("write mod-b.jar");
    fs::write(
        mods_dir.join("mod-c.jar"),
        build_zip_jar(&[("modc.accesswidener", aw_mod_c.as_bytes(), true)]),
    )
    .expect("write mod-c.jar");
    fs::write(
        mods_dir.join("mod-d.jar"),
        build_zip_jar(&[("META-INF/modd.accesswidener", aw_mod_d.as_bytes(), false)]),
    )
    .expect("write mod-d.jar");
    // Corrupt jar must be ignored gracefully without panicking.
    fs::write(mods_dir.join("broken.jar"), b"not-a-valid-zip").expect("write broken.jar");

    let plan = scan_pack_access_rules(&root).expect("scan synthetic pack");
    assert_eq!(plan.jars_scanned, 5);
    assert_eq!(plan.at_files_found, 2);
    assert_eq!(plan.aw_files_found, 2);
    assert_eq!(plan.raw_rule_count, 13);

    // Monotonic field merge: Mod A made it public, Mod B removed final (and public+f did NOT narrow it).
    let entity_field = plan
        .get(
            AccessTargetKind::Field,
            "net.minecraft.world.entity.Entity",
            Some("f_19796_"),
            None,
        )
        .expect("merged Entity.f_19796_ rule");
    assert!(entity_field.flags.make_public);
    assert!(entity_field.flags.remove_final);
    assert!(!entity_field.flags.make_protected);
    assert_eq!(entity_field.sources.len(), 2);

    // Fabric AW v2 field merge: transitive-accessible + mutable -> public AND remove_final.
    let health_field = plan
        .get_flags(
            AccessTargetKind::Field,
            "net/minecraft/world/entity/Entity",
            Some("health"),
            Some("F"),
        )
        .expect("merged Entity.health field");
    assert!(health_field.make_public);
    assert!(health_field.remove_final);

    // Fabric AW v1 + v2 method merge: extendable + accessible -> public, extendable, remove_final.
    let tick_method = plan
        .get(
            AccessTargetKind::Method,
            "net/minecraft/world/level/Level",
            Some("tick"),
            Some("()V"),
        )
        .expect("merged Level.tick method");
    assert!(tick_method.flags.make_public);
    assert!(tick_method.flags.extendable);
    assert!(tick_method.flags.remove_final);
    assert!(tick_method.formats.contains(&AccessFormat::FabricAccessWidenerV1));
    assert!(tick_method.formats.contains(&AccessFormat::FabricAccessWidenerV2));

    // Forge AT class + Fabric AW class merged on normalized slash name.
    let server_level = plan
        .get(
            AccessTargetKind::Class,
            "net/minecraft/server/level/ServerLevel",
            None,
            None,
        )
        .expect("merged ServerLevel class");
    assert!(server_level.flags.make_public);
    assert!(
        server_level
            .formats
            .contains(&AccessFormat::ForgeAccessTransformer)
    );
    assert!(
        server_level
            .formats
            .contains(&AccessFormat::FabricAccessWidenerV2)
    );

    // Wildcard field & method support in Forge AT.
    let field_wildcard = plan
        .get_flags(
            AccessTargetKind::Field,
            "net/minecraft/world/level/Level",
            Some("*"),
            None,
        )
        .expect("Level.* wildcard field rule");
    assert!(field_wildcard.make_protected);
    assert!(field_wildcard.remove_final);

    let method_wildcard = plan
        .get_flags(
            AccessTargetKind::Method,
            "net/minecraft/world/level/Level",
            Some("*"),
            Some("()"),
        )
        .expect("Level.*() wildcard method rule");
    assert!(method_wildcard.make_public);

    // Method with full descriptor normalized cleanly.
    let get_block_state = plan
        .get_flags(
            AccessTargetKind::Method,
            "net/minecraft/world/level/Level",
            Some("getBlockState"),
            Some("(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/state/BlockState;"),
        )
        .expect("Level.getBlockState rule");
    assert!(get_block_state.make_public);

    // default-f removes final without making public/protected.
    let item_stack_count = plan
        .get_flags(
            AccessTargetKind::Field,
            "net/minecraft/world/item/ItemStack",
            Some("count"),
            None,
        )
        .expect("ItemStack.count default-f rule");
    assert!(!item_stack_count.make_public);
    assert!(!item_stack_count.make_protected);
    assert!(item_stack_count.remove_final);

    fs::remove_dir_all(&root).expect("clean up temp dir");
}

#[test]
fn parser_negative_controls_and_monotonic_flags() {
    // Missing Fabric AW header must fail closed.
    assert!(
        parse_access_widener("accessible class net/minecraft/Foo", "missing-hdr.jar").is_err(),
        "missing accessWidener header must fail closed"
    );
    // Unsupported Fabric AW version must fail closed.
    assert!(
        parse_access_widener(
            "accessWidener v3 named\naccessible class net/minecraft/Foo",
            "v3.jar"
        )
        .is_err(),
        "unsupported v3 header must fail closed"
    );
    // Missing namespace must fail closed.
    assert!(
        parse_access_widener("accessWidener v2\naccessible class net/minecraft/Foo", "no-ns.jar")
            .is_err(),
        "header without namespace must fail closed"
    );
    // Empty file must fail closed.
    assert!(
        parse_access_widener("", "empty.jar").is_err(),
        "empty accessWidener must fail closed"
    );
    // Transitive accessors are v2-only.
    assert!(
        parse_access_widener(
            "accessWidener v1 named\ntransitive-accessible class net/minecraft/Foo",
            "v1-trans.jar"
        )
        .is_err(),
        "transitive-* in v1 must fail closed"
    );
    // Unknown AT modifier fails closed.
    assert!(
        parse_access_transformer_cfg("bogus net.minecraft.Foo", "bad-at.jar").is_err(),
        "unknown AT modifier must fail closed"
    );

    // Direct merge order independence (commutativity & monotonicity).
    let a = parse_access_transformer_cfg("public net.example.Target fieldA", "a.jar").unwrap();
    let b = parse_access_transformer_cfg("private-f net.example.Target fieldA", "b.jar").unwrap();
    let c = parse_access_transformer_cfg("public+f net.example.Target fieldA", "c.jar").unwrap();
    let m1 = merge_access_rules([a[0].clone(), b[0].clone(), c[0].clone()]);
    let m2 = merge_access_rules([c[0].clone(), b[0].clone(), a[0].clone()]);
    assert_eq!(m1.len(), 1);
    let key = (
        AccessTargetKind::Field,
        "net/example/Target".to_string(),
        Some("fieldA".to_string()),
        None,
    );
    assert_eq!(m1[&key].flags, m2[&key].flags);
    assert_eq!(
        m1[&key].flags,
        AccessFlags {
            make_public: true,
            make_protected: false,
            remove_final: true,
            extendable: false,
        }
    );
}

#[test]
fn real_atm10_and_fabric_pack_access_widener_proof() {
    let atm10 = Path::new(concat!(env!("HOME"), "/.mmt/packs/atm10-8.7/server"));
    let fabric = Path::new(concat!(env!("HOME"), "/.mmt/exposure/jars/fabric-1.21.1"));

    if !atm10.is_dir() {
        eprintln!("skipping ATM10 access proof: {} absent", atm10.display());
    } else {
        let plan = scan_pack_access_rules(atm10).expect("ATM10 access scan");
        println!(
            "pack_access_plan: pack=atm10-8.7 jars={} at_files={} aw_files={} raw_rules={} merged={} classes={} elapsed_ms={}",
            plan.jars_scanned,
            plan.at_files_found,
            plan.aw_files_found,
            plan.raw_rule_count,
            plan.merged_rules.len(),
            plan.unique_target_classes,
            plan.elapsed_ms,
        );
        assert!(
            plan.at_files_found >= 100,
            "expected >=100 AT files in ATM10, got {}",
            plan.at_files_found
        );
        assert!(
            plan.merged_rules.len() >= 500,
            "expected >=500 merged rules in ATM10, got {}",
            plan.merged_rules.len()
        );
        assert!(
            plan.unique_target_classes >= 100,
            "expected >=100 target classes in ATM10, got {}",
            plan.unique_target_classes
        );
    }

    if !fabric.is_dir() {
        eprintln!(
            "skipping Fabric 1.21.1 access proof: {} absent",
            fabric.display()
        );
    } else {
        let plan = scan_pack_access_rules(fabric).expect("Fabric 1.21.1 access scan");
        println!(
            "pack_access_plan: pack=fabric-1.21.1 jars={} at_files={} aw_files={} raw_rules={} merged={} classes={} elapsed_ms={}",
            plan.jars_scanned,
            plan.at_files_found,
            plan.aw_files_found,
            plan.raw_rule_count,
            plan.merged_rules.len(),
            plan.unique_target_classes,
            plan.elapsed_ms,
        );
        assert!(
            plan.aw_files_found >= 1,
            "expected >=1 AW file in Fabric 1.21.1 corpus, got {}",
            plan.aw_files_found
        );
    }
}
